//! Local HTTP bridge between `vinted-draft` (running in the devcontainer or on
//! the host) and the Violentmonkey userscript in the user's normal Firefox.
//!
//! Security & safety model:
//! - Publish Docker ports on host loopback only. The container listener must
//!   accept forwarded traffic. All requests need the token and `X-Vinted-Bridge: 1`.
//!   In any web browser, setting a non-CORS-safelisted header forces an
//!   `OPTIONS` preflight, which this server rejects with `403` and zero
//!   `Access-Control-Allow-*` headers — blocking arbitrary websites via SOP.
//!   Violentmonkey's privileged `GM_xmlhttpRequest` (restricted by `@match` and
//!   `@connect 127.0.0.1`) sends the header directly without a preflight.
//! - Reject foreign web origins. Only the paired tab can acknowledge a dispatched job.
//! - Save and publish targets are denied. Dynamic fields must be observed in a
//!   recent snapshot and still be valid controls when the userscript executes.

mod auth;
pub use auth::SessionToken;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

type Error = Box<dyn std::error::Error + Send + Sync>;

pub const DEFAULT_BRIDGE_ADDR: &str = "127.0.0.1:4720";

fn in_docker_devcontainer() -> bool {
    Path::new("/.dockerenv").is_file() && Path::new("/usr/local/etc/vscode-dev-containers").is_dir()
}

pub fn default_listener_addr() -> &'static str {
    // Docker forwards to the container's network interface, not its loopback.
    if in_docker_devcontainer() {
        "0.0.0.0:4720"
    } else {
        DEFAULT_BRIDGE_ADDR
    }
}

const BRIDGE_MARKER_HEADER: &str = "X-Vinted-Bridge";
const BRIDGE_MARKER_VALUE: &str = "1";
const BRIDGE_VERSION_HEADER: &str = "X-Vinted-Bridge-Version";
const ALLOWED_ORIGIN: &str = "https://www.vinted.de";
const EMBEDDED_USERSCRIPT: &str = include_str!("../../vinted-bridge/vinted-bridge.user.js");
// 12 MiB accommodates base64-encoded garment photos while bounding memory usage.
const MAX_BODY_BYTES: usize = 12 * 1024 * 1024;
mod queue;
use queue::CommandQueue;
const CLIENT_POLL_INTERVAL: Duration = Duration::from_millis(80);
const CLIENT_SOCKET_TIMEOUT: Duration = Duration::from_secs(10);

const FORBIDDEN_PUBLISH_TARGETS: &[&str] = &[
    "upload-form-save-button",
    "upload-form-save-draft-button",
    "entwurf speichern",
    "hochladen",
    "veröffentlichen",
    "veroeffentlichen",
];

pub struct BridgeConfig {
    pub token: SessionToken,
    pub debug_snapshots: bool,
    pub addr: String,
    pub out_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomSnapshot {
    pub url: String,
    pub title: String,
    pub captured_at: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub fields: Vec<Value>,
    #[serde(default)]
    pub open_options: Vec<Value>,
    /// Visible portal text for diagnosing selectors, not a list of selectable targets.
    #[serde(default)]
    pub overlays: Vec<Value>,
    #[serde(default)]
    pub buttons: Vec<Value>,
    /// Visible `<img>` entries inside open modals (e.g. Vinted's measurement guide).
    #[serde(default)]
    pub modal_images: Vec<Value>,
}

/// Typed view of the live form. Keep unknown DOM fields in the transport for diagnostics.
#[derive(Debug)]
pub struct FormControl<'a> {
    pub id: &'a str,
    pub value: &'a str,
    pub input_type: &'a str,
}
impl DomSnapshot {
    pub fn is_draft_page(&self) -> bool {
        self.url.split(['?', '#']).next() == Some("https://www.vinted.de/items/new")
    }
    pub fn reload_button(&self) -> Option<&serde_json::Value> {
        self.buttons
            .iter()
            .find(|b| b["label"] == "Seite neu laden")
    }
    pub fn has_generic_error(&self) -> bool {
        self.open_options.iter().any(|o| {
            o["text"]
                .as_str()
                .is_some_and(|s| s.contains("Sorry, etwas ist schiefgelaufen"))
        })
    }
    pub fn ensure_no_vinted_error(&self) -> Result<(), &'static str> {
        if self.reload_button().is_some() || self.has_generic_error() {
            return Err(
                "Vinted zeigt einen Fehler. Keine weitere Aktion, kein automatisches Neuladen.",
            );
        }
        Ok(())
    }
    pub fn controls(&self) -> impl Iterator<Item = FormControl<'_>> {
        self.fields.iter().map(|field| FormControl {
            id: field["data_testid"]
                .as_str()
                .or_else(|| field["id"].as_str())
                .unwrap_or_default(),
            value: field["value"].as_str().unwrap_or_default().trim(),
            input_type: field["input_type"].as_str().unwrap_or_default(),
        })
    }
}

#[test]
fn diagnostic_fields_never_log_free_form_targets() {
    assert_eq!(
        BrowserCommand::Click {
            target: "catalog-suggestion-77".into(),
            exact: true
        }
        .diagnostic_field(),
        Some("category")
    );
    for (target, expected) in [
        ("price-input--input", Some("price")),
        ("private-text", None),
    ] {
        assert_eq!(
            BrowserCommand::SetText {
                target: target.into(),
                value: "private".into()
            }
            .diagnostic_field(),
            expected
        );
    }
}

/// Remote DOM operation executed by the Violentmonkey userscript in Firefox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BrowserCommand {
    InspectDom {
        #[serde(default)]
        note: String,
    },
    SetText {
        target: String,
        value: String,
    },
    Click {
        target: String,
        #[serde(default)]
        exact: bool,
    },
    PressKey {
        key: String,
    },
    AttachPhoto {
        filename: String,
        jpeg_base64: String,
    },
}

impl BrowserCommand {
    // Dynamic targets may contain private text. Only report stable field names.
    fn diagnostic_field(&self) -> Option<&'static str> {
        let (Self::SetText { target, .. } | Self::Click { target, .. }) = self else {
            return None;
        };
        match target.as_str() {
            "price-input--input" => Some("price"),
            "title--input" => Some("title"),
            "description--input" => Some("description"),
            id if id.starts_with("catalog-") => Some("category"),
            id if id.starts_with("material-") || id.starts_with("category-material-") => {
                Some("material")
            }
            id if id.ends_with("-package-size--cell") => Some("package"),
            id if id.starts_with("measurement") => Some("measurements"),
            id if ["brand-", "category-", "size-", "color-", "condition-"]
                .iter()
                .any(|prefix| id.starts_with(prefix)) =>
            {
                Some("attributes")
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueuedCommand {
    pub id: u64,
    pub command: BrowserCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandOutcome {
    pub id: u64,
    pub ok: bool,
    pub detail: String,
    #[serde(default)]
    pub snapshot: Option<DomSnapshot>,
}

pub fn validate_command(cmd: &BrowserCommand) -> Result<(), &'static str> {
    let identifier = |s: &str| {
        !s.is_empty()
            && s.len() <= 160
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_:".contains(&b))
    };
    match cmd {
        BrowserCommand::Click { target, .. }
            if FORBIDDEN_PUBLISH_TARGETS.contains(&target.trim().to_lowercase().as_str()) =>
        {
            Err("publish_action_forbidden")
        }
        // Dynamic option IDs are resolved against live form controls in the browser.
        BrowserCommand::Click { target, exact }
            if (*exact && identifier(target))
                || matches!(
                    target.as_str(),
                    "Infos zu Größen und Entschädigungen"
                        | "Ratgeber zum Ausmessen"
                        | "Fertig"
                        | "Schließen"
                        | "OK"
                ) =>
        {
            Ok(())
        }
        BrowserCommand::SetText { target, value }
            if identifier(target) && value.len() <= 16_384 =>
        {
            Ok(())
        }
        BrowserCommand::PressKey { key } if key == "Escape" => Ok(()),
        BrowserCommand::InspectDom { note } if note.len() <= 256 => Ok(()),
        BrowserCommand::AttachPhoto {
            filename,
            jpeg_base64,
        } if filename == "photo.jpg" && jpeg_base64.starts_with("/9j/") => Ok(()),
        _ => Err("unsupported_form_action"),
    }
}

struct CachedUserscript {
    modified: Option<SystemTime>,
    source: String,
    version: String,
}

impl CachedUserscript {
    fn load() -> Self {
        let mut cached = Self {
            modified: None,
            source: EMBEDDED_USERSCRIPT.to_owned(),
            version: parse_userscript_version(EMBEDDED_USERSCRIPT),
        };
        cached.refresh();
        cached
    }

    // Re-read the repository userscript only when its mtime changes so Violentmonkey's
    // "Track external edits" sees live edits immediately without 5 Hz disk reads.
    fn refresh(&mut self) {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../vinted-bridge/vinted-bridge.user.js");
        let Ok(mtime) = fs::metadata(&path).and_then(|meta| meta.modified()) else {
            return;
        };
        if self.modified == Some(mtime) {
            return;
        }
        if let Ok(source) = fs::read_to_string(&path) {
            self.version = parse_userscript_version(&source);
            self.source = source;
            self.modified = Some(mtime);
        }
    }
}

fn parse_userscript_version(source: &str) -> String {
    source
        .lines()
        .take_while(|line| !line.starts_with("// ==/UserScript=="))
        .find_map(|line| line.strip_prefix("// @version").map(str::trim))
        .filter(|ver| !ver.is_empty())
        .unwrap_or("0.0.0")
        .to_owned()
}

pub struct BridgeServer {
    server: Server,
    local_addr: SocketAddr,
    config: BridgeConfig,
    queue: Mutex<CommandQueue>,
    opener: SessionToken,
    userscript: Mutex<CachedUserscript>,
}

impl BridgeServer {
    pub fn bind(config: BridgeConfig) -> Result<Self, Error> {
        fs::create_dir_all(&config.out_dir)?;
        let server = Server::http(auth::listener_addr(&config.addr, in_docker_devcontainer())?)
            .map_err(|err| format!("Bridge konnte nicht auf {} starten: {err}", config.addr))?;
        let local_addr = server
            .server_addr()
            .to_ip()
            .ok_or("Konnte lokale Bridge-Adresse nicht ermitteln")?;
        Ok(Self {
            server,
            local_addr,
            config,
            queue: Mutex::new(CommandQueue::default()),
            opener: SessionToken::generate()?,
            userscript: Mutex::new(CachedUserscript::load()),
        })
    }

    pub fn install_token(&self) -> Result<PathBuf, Error> {
        // The extension only polls for launch tickets. It never needs the credential
        // that grants access to form contents, photos and browser commands.
        self.opener.install("tabs.token")?;
        self.config.token.install("bridge.token")
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Handle a single incoming HTTP request (used directly in deterministic tests).
    pub fn serve_one(&self) -> Result<(), Error> {
        let req = self.server.recv()?;
        self.handle_request(req);
        Ok(())
    }

    /// Handle at most one incoming HTTP request within `timeout`.
    pub fn serve_timeout(&self, timeout: Duration) -> Result<bool, Error> {
        if let Some(req) = self.server.recv_timeout(timeout)? {
            self.handle_request(req);
            return Ok(true);
        }
        Ok(false)
    }

    /// Run until the process is interrupted (Ctrl+C).
    pub fn serve_forever(&self) -> Result<(), Error> {
        for req in self.server.incoming_requests() {
            self.handle_request(req);
        }
        Ok(())
    }

    fn handle_request(&self, req: Request) {
        let raw_url = req.url().to_owned();
        let path = raw_url.split('?').next().unwrap_or(raw_url.as_str());
        if path == "/vinted-bridge.user.js" {
            self.handle_userscript_download(req);
            return;
        }

        let opener = req.url() == "/tabs/next" && req.method() == &Method::Post;
        let token = if opener {
            &self.opener
        } else {
            &self.config.token
        };
        if !is_allowed_bridge_request(&req, token) {
            respond_json(req, 403, &json!({"error": "forbidden"}));
            return;
        }

        let url = raw_url;
        if opener {
            let ticket = self
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take_ticket();
            if let Some(ticket) = ticket {
                respond_json(req, 200, &json!({"ticket":ticket}));
            } else {
                let _ = req.respond(Response::empty(StatusCode(204)));
            }
            return;
        }
        if req.method() == &Method::Post && matches!(url.as_str(), "/tabs/open" | "/tabs/finish") {
            let run = req
                .headers()
                .iter()
                .find(|h| h.field.equiv("X-Vinted-Run"))
                .map_or("", |h| h.value.as_str());
            let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            let ok = if url == "/tabs/open" {
                queue.open_tab(run)
            } else {
                queue.finish_tab(run)
            };
            drop(queue);
            respond_json(req, if ok { 200 } else { 409 }, &json!({"ok":ok}));
            return;
        }
        if url == "/commands"
            || (url.starts_with("/commands/")
                && !matches!(url.as_str(), "/commands/next" | "/commands/result"))
        {
            let run = req
                .headers()
                .iter()
                .find(|h| h.field.equiv("X-Vinted-Run"))
                .map_or("", |h| h.value.as_str());
            if !self
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .accepts_run(run)
            {
                respond_json(req, 409, &json!({"error":"wrong_run"}));
                return;
            }
        }
        if matches!(url.as_str(), "/commands/next" | "/commands/result" | "/dom") {
            let tab = req
                .headers()
                .iter()
                .find(|h| h.field.equiv("X-Vinted-Tab"))
                .map_or("", |h| h.value.as_str());
            if !self
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .accepts_tab(
                    tab,
                    req.headers()
                        .iter()
                        .find(|h| h.field.equiv("X-Vinted-Launch"))
                        .map_or("", |h| h.value.as_str()),
                )
            {
                respond_json(req, 409, &json!({"error":"wrong_tab"}));
                return;
            }
        }
        match (req.method(), url.as_str()) {
            (&Method::Get, "/health") => {
                let version = self.expected_userscript_version();
                respond_json_with_headers(
                    req,
                    200,
                    &json!({"ok": true}),
                    &[(BRIDGE_VERSION_HEADER, version.as_str())],
                );
            }
            (&Method::Post, "/dom") => self.handle_dom_upload(req),
            (&Method::Post, "/commands") => self.handle_enqueue_command(req),
            (&Method::Get, "/commands/next") => self.handle_pop_command(req),
            (&Method::Post, "/commands/result") => self.handle_command_result(req),
            (&Method::Get, path) if path.starts_with("/commands/") => {
                self.handle_command_status(req, &path["/commands/".len()..]);
            }
            _ => respond_json(req, 404, &json!({"error": "not_found"})),
        }
    }

    fn handle_dom_upload(&self, mut req: Request) {
        let snapshot: DomSnapshot = match read_json_body(&mut req) {
            Ok(snap) => snap,
            Err((status, msg)) => {
                respond_json(req, status, &json!({"error": msg}));
                return;
            }
        };
        if !self.config.debug_snapshots {
            respond_json(req, 200, &json!({"saved":null}));
            return;
        }
        match save_snapshot_file(&self.config.out_dir, &snapshot) {
            Ok(filename) => respond_json(
                req,
                200,
                &json!({
                    "saved": filename,
                    "fields": snapshot.fields.len(),
                    "open_options": snapshot.open_options.len(),
                    "buttons": snapshot.buttons.len(),
                }),
            ),
            Err(err) => respond_json(req, 500, &json!({"error": err})),
        }
    }

    fn handle_enqueue_command(&self, mut req: Request) {
        let cmd: BrowserCommand = match read_json_body(&mut req) {
            Ok(cmd) => cmd,
            Err((status, msg)) => {
                respond_json(req, status, &json!({"error": msg}));
                return;
            }
        };
        if let Err(code) = validate_command(&cmd) {
            respond_json(req, 422, &json!({"error": code}));
            return;
        }
        let ttl = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("X-Vinted-TTL-Ms"))
            .and_then(|h| h.value.as_str().parse().ok())
            .unwrap_or(15000);
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if !queue.permits_target(&cmd) {
            drop(queue);
            respond_json(req, 422, &json!({"error":"not_a_current_form_control"}));
            return;
        }
        let queued = queue.enqueue(cmd, Duration::from_millis(ttl));
        drop(queue);
        let Some(id) = queued else {
            respond_json(req, 429, &json!({"error":"busy"}));
            return;
        };
        respond_json(req, 202, &json!({"id": id, "status": "queued"}));
    }

    fn handle_pop_command(&self, req: Request) {
        let version = self.expected_userscript_version();
        let next = self
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_next();
        match next {
            Some(queued) => respond_json_with_headers(
                req,
                200,
                &queued,
                &[(BRIDGE_VERSION_HEADER, version.as_str())],
            ),
            None => {
                let mut resp = Response::empty(StatusCode(204));
                if let Ok(hdr) =
                    Header::from_bytes(BRIDGE_VERSION_HEADER.as_bytes(), version.as_bytes())
                {
                    resp = resp.with_header(hdr);
                }
                let _ = req.respond(resp);
            }
        }
    }

    fn expected_userscript_version(&self) -> String {
        let mut cached = self.userscript.lock().unwrap_or_else(|e| e.into_inner());
        cached.refresh();
        cached.version.clone()
    }

    fn handle_userscript_download(&self, req: Request) {
        let is_allowed_origin = req
            .headers()
            .iter()
            .filter(|h| h.field.equiv("Origin"))
            .all(|h| {
                let v = h.value.as_str();
                v.is_empty()
                    || v.starts_with("moz-extension://")
                    || v.starts_with("chrome-extension://")
            });
        if !matches!(req.method(), &Method::Get | &Method::Head) || !is_allowed_origin {
            respond_json(req, 403, &json!({"error": "forbidden"}));
            return;
        }

        let source = {
            let mut cached = self.userscript.lock().unwrap_or_else(|e| e.into_inner());
            cached.refresh();
            cached.source.clone()
        };
        let static_headers: &[(&[u8], &[u8])] = &[
            (b"Content-Type", b"text/javascript; charset=utf-8"),
            (b"Cache-Control", b"no-store"),
            (b"X-Content-Type-Options", b"nosniff"),
            (b"Cross-Origin-Resource-Policy", b"same-origin"),
        ];
        if req.method() == &Method::Head {
            let mut resp = Response::empty(StatusCode(200));
            for &(name, val) in static_headers {
                if let Ok(hdr) = Header::from_bytes(name, val) {
                    resp = resp.with_header(hdr);
                }
            }
            let _ = req.respond(resp);
            return;
        }
        let mut resp = Response::from_string(source)
            .with_status_code(StatusCode(200))
            .with_chunked_threshold(usize::MAX);
        for &(name, val) in static_headers {
            if let Ok(hdr) = Header::from_bytes(name, val) {
                resp = resp.with_header(hdr);
            }
        }
        let _ = req.respond(resp);
    }

    fn handle_command_result(&self, mut req: Request) {
        let outcome: CommandOutcome = match read_json_body(&mut req) {
            Ok(res) => res,
            Err((status, msg)) => {
                respond_json(req, status, &json!({"error": msg}));
                return;
            }
        };
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        let Some(done) = queue.record_result(outcome) else {
            respond_json(req, 409, &json!({"error":"not_in_flight"}));
            return;
        };
        let saved = done
            .snapshot
            .as_ref()
            .filter(|_| self.config.debug_snapshots)
            .and_then(|snap| save_snapshot_file(&self.config.out_dir, snap).ok());
        eprintln!("command-result id={} ok={}", done.id, done.ok);
        drop(queue);
        respond_json(req, 200, &json!({"ok": true, "saved": saved}));
    }

    fn handle_command_status(&self, req: Request, id_segment: &str) {
        let Ok(id) = id_segment.parse::<u64>() else {
            respond_json(req, 400, &json!({"error": "invalid_command_id"}));
            return;
        };
        let found = self
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lookup(id);
        match found {
            Some(payload) => respond_json(req, 200, &payload),
            None => respond_json(req, 404, &json!({"error": "unknown_command_id"})),
        }
    }
}

/// Synchronous local client used by `vinted-draft bridge-exec` to drive the open
/// Error classification for `BridgeClient::exec` distinguishing commands
/// rejected before entering the queue (browser untouched) from post-enqueue
/// transport/timeout failures (browser state unknown).
#[derive(Debug, thiserror::Error)]
pub enum BridgeExecError {
    #[error("{0}")]
    RejectedBeforeEnqueue(String),
}

/// Vinted browser tab through the running `BridgeServer`.
pub struct BridgeClient {
    host_port: SocketAddr,
    token: SessionToken,
}

impl BridgeClient {
    pub fn new(base_url: impl AsRef<str>, token: SessionToken) -> Result<Self, Error> {
        let raw = base_url.as_ref().trim_end_matches('/');
        let host_port = auth::local_addr(raw.strip_prefix("http://").unwrap_or(raw))?;
        Ok(Self { host_port, token })
    }

    pub fn open_tab(&self, timeout: Duration) -> Result<CommandOutcome, Error> {
        if self.request("POST", "/tabs/open", Some("{}"), timeout)?.0 != 200 {
            return Err(
                "Tab-Anforderung abgelehnt: Bridge-Version und laufende Sitzung prüfen.".into(),
            );
        }
        let outcome = self.exec(
            &BrowserCommand::InspectDom {
                note: "new-tab".into(),
            },
            timeout,
        )?;
        let dom = outcome
            .snapshot
            .as_ref()
            .filter(|_| outcome.ok)
            .ok_or("Neuer Tab nicht bereit")?;
        crate::workflow::check_empty_form(dom)?;
        if !["title--input", "description--input", "price-input--input"]
            .iter()
            .all(|id| dom.controls().any(|field| field.id == *id))
        {
            return Err("Neues Formular noch nicht vollständig geladen".into());
        }
        Ok(outcome)
    }

    pub fn finish_tab(&self) -> Result<(), Error> {
        if self
            .request("POST", "/tabs/finish", Some("{}"), Duration::ZERO)?
            .0
            != 200
        {
            return Err("Testtab konnte nicht freigegeben werden. Bridge prüfen.".into());
        }
        Ok(())
    }

    pub fn exec(&self, cmd: &BrowserCommand, timeout: Duration) -> Result<CommandOutcome, Error> {
        const SERVER_TTL_GRACE: Duration = Duration::from_secs(2);
        validate_command(cmd)
            .map_err(|msg| BridgeExecError::RejectedBeforeEnqueue(msg.to_owned()))?;
        let payload = serde_json::to_string(cmd)?;
        // Start the client clock before enqueueing and grant the server a small
        // TTL grace window so the client reports `bridge.timeout` instead of
        // racing into an HTTP 404 after server-side expiry.
        let started = Instant::now();
        let server_ttl = timeout.saturating_add(SERVER_TTL_GRACE);
        let (status, body) = self.request("POST", "/commands", Some(&payload), server_ttl)?;
        if matches!(status, 400 | 409 | 422) {
            return Err(BridgeExecError::RejectedBeforeEnqueue(format!(
                "Bridge lehnte Befehl ab (HTTP {status}): {body}"
            ))
            .into());
        }
        if status != 202 {
            return Err(format!("Bridge lehnte Befehl ab (HTTP {status}): {body}").into());
        }
        let enqueued: Value = serde_json::from_str(&body)?;
        let id = enqueued["id"]
            .as_u64()
            .ok_or("Antwort enthielt keine gültige Befehls-ID")?;

        // Keep payloads (photos, field values) out of operational logs.
        let op = match cmd {
            BrowserCommand::InspectDom { .. } => "inspect_dom",
            BrowserCommand::SetText { .. } => "set_text",
            BrowserCommand::Click { .. } => "click",
            BrowserCommand::PressKey { .. } => "press_key",
            BrowserCommand::AttachPhoto { .. } => "attach_photo",
        };
        eprintln!(
            "{}",
            json!({"event":"bridge.enqueued", "command_id":id,"op":op})
        );
        let deadline = started + timeout;
        let poll_path = format!("/commands/{id}");
        let mut last_status = "queued".to_owned();
        while Instant::now() < deadline {
            let (poll_status, poll_body) = self.request("GET", &poll_path, None, timeout)?;
            if poll_status != 200 {
                return Err(
                    format!("Sitzung oder Auftrag nicht mehr aktiv (HTTP {poll_status})").into(),
                );
            }
            {
                let val: Value = serde_json::from_str(&poll_body)?;
                if let Some(state) = val["status"].as_str() {
                    last_status = state.to_owned();
                }
                if val["status"] == "done" {
                    let outcome: CommandOutcome = serde_json::from_value(val["result"].clone())?;
                    if outcome.id != id {
                        return Err("Falsche Auftragskennung".into());
                    }
                    eprintln!(
                        "{}",
                        json!({"event":"bridge.completed", "command_id":id,"op":op,"field":cmd.diagnostic_field(),"ok":outcome.ok,"elapsed_ms":started.elapsed().as_millis()})
                    );
                    if let Some(snapshot) = &outcome.snapshot {
                        if !snapshot.is_draft_page() {
                            return Err("Browser hat das Entwurfsformular verlassen".into());
                        }
                        eprintln!("{}", crate::category::snapshot_log(snapshot, id));
                    }
                    return Ok(outcome);
                }
            }
            thread::sleep(CLIENT_POLL_INTERVAL);
        }
        eprintln!(
            "{}",
            json!({"event":"bridge.timeout","command_id":id,"op":op,"status":last_status,"elapsed_ms":started.elapsed().as_millis()})
        );
        Err(
            "Zeitüberschreitung beim Warten auf Firefox-Userscript (ist https://www.vinted.de/items/new geöffnet?)"
                .into(),
        )
    }

    pub fn attach_photo_file(
        &self,
        photo_path: &Path,
        timeout: Duration,
    ) -> Result<CommandOutcome, Error> {
        let bytes = crate::images::listing_jpeg(photo_path)?;
        let filename = "photo.jpg".to_owned();
        let cmd = BrowserCommand::AttachPhoto {
            filename,
            jpeg_base64: BASE64.encode(bytes),
        };
        self.exec(&cmd, timeout)
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
        timeout: Duration,
    ) -> Result<(u16, String), Error> {
        let mut stream = TcpStream::connect_timeout(&self.host_port, CLIENT_SOCKET_TIMEOUT)?;
        stream.set_read_timeout(Some(CLIENT_SOCKET_TIMEOUT))?;
        stream.set_write_timeout(Some(CLIENT_SOCKET_TIMEOUT))?;

        let payload = body.unwrap_or("");
        let content_type = if body.is_some() {
            "Content-Type: application/json\r\n"
        } else {
            ""
        };
        let run = std::env::var("VINTED_RUN_ID").unwrap_or_default();
        if run.len() > 64 || !run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err("Ungültige Sitzungskennung".into());
        }
        let raw_req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\n{BRIDGE_MARKER_HEADER}: {BRIDGE_MARKER_VALUE}\r\nX-Vinted-Token: {}\r\nX-Vinted-TTL-Ms: {}\r\nX-Vinted-Run: {run}\r\nConnection: close\r\n{content_type}Content-Length: {}\r\n\r\n{payload}",
            self.host_port,
            self.token.header(),
            timeout.as_millis(),
            payload.len()
        );
        stream.write_all(raw_req.as_bytes())?;

        let mut raw_resp = String::new();
        const MAX_RESPONSE: u64 = 4 * 1024 * 1024;
        stream
            .take(MAX_RESPONSE + 1)
            .read_to_string(&mut raw_resp)?;
        if raw_resp.len() as u64 > MAX_RESPONSE {
            return Err("Bridge-Antwort zu groß".into());
        }
        let (head, resp_body) = raw_resp
            .split_once("\r\n\r\n")
            .ok_or("Ungültige HTTP-Antwort von lokaler Bridge")?;
        let status: u16 = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .ok_or("Fehlende HTTP-Statuszeile")?
            .parse()?;
        Ok((status, resp_body.to_owned()))
    }
}

fn is_allowed_bridge_request(req: &Request, token: &SessionToken) -> bool {
    let mut keys = req
        .headers()
        .iter()
        .filter(|h| h.field.equiv("X-Vinted-Token"));
    if !keys.next().is_some_and(|h| token.matches(h.value.as_str())) || keys.next().is_some() {
        return false;
    }
    if req.method() == &Method::Options {
        return false;
    }
    let has_marker = req
        .headers()
        .iter()
        .any(|h| h.field.equiv(BRIDGE_MARKER_HEADER) && h.value.as_str() == BRIDGE_MARKER_VALUE);
    if !has_marker {
        return false;
    }
    req.headers()
        .iter()
        .filter(|h| h.field.equiv("Origin"))
        .all(|h| {
            let v = h.value.as_str();
            if req.url() == "/tabs/next" {
                v.is_empty()
                    || v == "null"
                    || v.strip_prefix("moz-extension://").is_some_and(|id| {
                        !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                    })
            } else {
                v.is_empty() || v == "null" || v == ALLOWED_ORIGIN
            }
        })
}

fn read_json_body<T: for<'de> Deserialize<'de>>(
    req: &mut Request,
) -> Result<T, (u16, &'static str)> {
    let bytes = read_bounded_body(req).map_err(|msg| (413, msg))?;
    serde_json::from_slice(&bytes).map_err(|_| (400, "invalid_json"))
}

fn read_bounded_body(req: &mut Request) -> Result<Vec<u8>, &'static str> {
    let mut buf = Vec::new();
    let mut limited = req.as_reader().take((MAX_BODY_BYTES + 1) as u64);
    limited
        .read_to_end(&mut buf)
        .map_err(|_| "body_read_failed")?;
    if buf.len() > MAX_BODY_BYTES {
        return Err("payload_too_large");
    }
    Ok(buf)
}

fn save_snapshot_file(out_dir: &Path, snapshot: &DomSnapshot) -> Result<String, String> {
    let filename = unique_snapshot_filename(out_dir, &snapshot.note);
    let target = out_dir.join(&filename);
    let serialized =
        serde_json::to_string_pretty(snapshot).map_err(|_| "serialize_failed".to_owned())?;
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(&target)
        .and_then(|mut f| {
            f.write_all(serialized.as_bytes())
                .and_then(|()| f.write_all(b"\n"))
        })
        .map_err(|err| format!("write_failed: {err}"))?;
    eprintln!(
        "dom-snapshot saved={} fields={} open_options={} buttons={}",
        target.display(),
        snapshot.fields.len(),
        snapshot.open_options.len(),
        snapshot.buttons.len()
    );
    Ok(filename)
}

fn unique_snapshot_filename(out_dir: &Path, note: &str) -> String {
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let slug = sanitize_slug(note);
    let candidate = format!("{unix_ms}-{slug}.json");
    if !out_dir.join(&candidate).exists() {
        return candidate;
    }
    for n in 1..1000u32 {
        let next = format!("{unix_ms}-{n}-{slug}.json");
        if !out_dir.join(&next).exists() {
            return next;
        }
    }
    format!("{unix_ms}-overflow-{slug}.json")
}

fn sanitize_slug(note: &str) -> String {
    let replaced = note
        .to_lowercase()
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss");
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in replaced.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "snapshot".into()
    } else {
        trimmed.to_owned()
    }
}

fn respond_json<T: Serialize>(req: Request, status: u16, payload: &T) {
    respond_json_with_headers(req, status, payload, &[]);
}

fn respond_json_with_headers<T: Serialize>(
    req: Request,
    status: u16,
    payload: &T,
    extra_headers: &[(&str, &str)],
) {
    let body = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    let mut response = Response::from_string(body).with_status_code(StatusCode(status));
    if let Ok(header) = Header::from_bytes(b"Content-Type", b"application/json; charset=utf-8") {
        response = response.with_header(header);
    }
    for &(name, value) in extra_headers {
        if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            response = response.with_header(header);
        }
    }
    let _ = req.respond(response);
}
