//! Local HTTP bridge between `vinted-draft` (running in the devcontainer or on
//! the host) and the Violentmonkey userscript in the user's normal Firefox.
//!
//! Security & safety model:
//! - Every request must include the custom header `X-Vinted-Bridge: 1`.
//!   In any web browser, setting a non-CORS-safelisted header forces an
//!   `OPTIONS` preflight, which this server rejects with `403` and zero
//!   `Access-Control-Allow-*` headers — blocking arbitrary websites via SOP.
//!   Violentmonkey's privileged `GM_xmlhttpRequest` (restricted by `@match` and
//!   `@connect 127.0.0.1`) sends the header directly without a preflight.
//! - Requests carrying a non-Vinted `Origin` header are also rejected with `403`.
//! - Publishing actions (`upload-form-save-button`, `"Hochladen"`, `"Veröffentlichen"`)
//!   are rejected at validation time with `422` so the bridge can never publish an item.

mod auth;
use crate::gui_fill::DraftPlan;
pub use auth::SessionToken;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, VecDeque},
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
const BRIDGE_MARKER_HEADER: &str = "X-Vinted-Bridge";
const BRIDGE_MARKER_VALUE: &str = "1";
const ALLOWED_ORIGIN: &str = "https://www.vinted.de";
// 12 MiB accommodates base64-encoded garment photos while bounding memory usage.
const MAX_BODY_BYTES: usize = 12 * 1024 * 1024;
const MAX_COMPLETED_RESULTS: usize = 128;
const CLIENT_POLL_INTERVAL: Duration = Duration::from_millis(80);
const CLIENT_SOCKET_TIMEOUT: Duration = Duration::from_secs(10);

const FORBIDDEN_PUBLISH_TARGETS: &[&str] = &[
    "upload-form-save-button",
    "hochladen",
    "veröffentlichen",
    "veroeffentlichen",
];

pub struct BridgeConfig {
    pub token: SessionToken,
    pub addr: String,
    pub plan: DraftPlan,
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

/// Remote DOM operation executed by the Violentmonkey userscript in Firefox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BrowserCommand {
    /// Execute only text actions from the bridge's configured plan, without UI clicks.
    FillPlan,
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

struct CommandQueue {
    next_id: u64,
    pending: VecDeque<QueuedCommand>,
    active_ids: BTreeSet<u64>,
    completed: VecDeque<CommandOutcome>,
}

impl CommandQueue {
    fn new() -> Self {
        Self {
            next_id: 1,
            pending: VecDeque::new(),
            active_ids: BTreeSet::new(),
            completed: VecDeque::new(),
        }
    }

    fn enqueue(&mut self, command: BrowserCommand) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.active_ids.insert(id);
        self.pending.push_back(QueuedCommand { id, command });
        id
    }

    fn pop_next(&mut self) -> Option<QueuedCommand> {
        self.pending.pop_front()
    }

    fn record_result(&mut self, outcome: CommandOutcome) {
        self.active_ids.remove(&outcome.id);
        if self.completed.len() >= MAX_COMPLETED_RESULTS {
            self.completed.pop_front();
        }
        self.completed.push_back(outcome);
    }

    fn lookup(&self, id: u64) -> Option<Value> {
        if let Some(done) = self.completed.iter().find(|r| r.id == id) {
            return Some(json!({
                "id": id,
                "status": "done",
                "result": done,
            }));
        }
        if self.active_ids.contains(&id) {
            return Some(json!({
                "id": id,
                "status": "pending",
            }));
        }
        None
    }
}

pub fn validate_command(cmd: &BrowserCommand) -> Result<(), &'static str> {
    if let BrowserCommand::Click { target, .. } = cmd {
        let normalized = target.trim().to_lowercase();
        if FORBIDDEN_PUBLISH_TARGETS.contains(&normalized.as_str()) {
            return Err("publish_action_forbidden");
        }
    }
    Ok(())
}

pub struct BridgeServer {
    server: Server,
    local_addr: SocketAddr,
    config: BridgeConfig,
    queue: Mutex<CommandQueue>,
}

impl BridgeServer {
    pub fn bind(config: BridgeConfig) -> Result<Self, Error> {
        fs::create_dir_all(&config.out_dir)?;
        let server = Server::http(auth::local_addr(&config.addr)?)
            .map_err(|err| format!("Bridge konnte nicht auf {} starten: {err}", config.addr))?;
        let local_addr = server
            .server_addr()
            .to_ip()
            .ok_or("Konnte lokale Bridge-Adresse nicht ermitteln")?;
        Ok(Self {
            server,
            local_addr,
            config,
            queue: Mutex::new(CommandQueue::new()),
        })
    }

    pub fn install_token(&self) -> Result<PathBuf, Error> {
        self.config.token.install()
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
        if !is_allowed_bridge_request(&req, &self.config.token) {
            respond_json(req, 403, &json!({"error": "forbidden"}));
            return;
        }

        let url = req.url().to_owned();
        match (req.method(), url.as_str()) {
            (&Method::Get, "/health") => respond_json(
                req,
                200,
                &json!({"ok": true, "actions": self.config.plan.actions.len()}),
            ),
            (&Method::Get, "/plan") => respond_json(req, 200, &self.config.plan),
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
        let id = self
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .enqueue(cmd);
        respond_json(req, 202, &json!({"id": id, "status": "pending"}));
    }

    fn handle_pop_command(&self, req: Request) {
        let next = self
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_next();
        match next {
            Some(queued) => respond_json(req, 200, &queued),
            None => {
                let _ = req.respond(Response::empty(StatusCode(204)));
            }
        }
    }

    fn handle_command_result(&self, mut req: Request) {
        let outcome: CommandOutcome = match read_json_body(&mut req) {
            Ok(res) => res,
            Err((status, msg)) => {
                respond_json(req, status, &json!({"error": msg}));
                return;
            }
        };
        let saved = outcome
            .snapshot
            .as_ref()
            .and_then(|snap| save_snapshot_file(&self.config.out_dir, snap).ok());
        eprintln!(
            "command-result id={} ok={} detail={} saved={}",
            outcome.id,
            outcome.ok,
            outcome.detail,
            saved.as_deref().unwrap_or("-")
        );
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_result(outcome);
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

    pub fn exec(&self, cmd: &BrowserCommand, timeout: Duration) -> Result<CommandOutcome, Error> {
        validate_command(cmd)?;
        let payload = serde_json::to_string(cmd)?;
        let (status, body) = self.request("POST", "/commands", Some(&payload))?;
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
            BrowserCommand::FillPlan => "fill_plan",
            BrowserCommand::SetText { .. } => "set_text",
            BrowserCommand::Click { .. } => "click",
            BrowserCommand::PressKey { .. } => "press_key",
            BrowserCommand::AttachPhoto { .. } => "attach_photo",
        };
        let started = Instant::now();
        eprintln!(
            "{}",
            json!({"event":"bridge.enqueued", "command_id":id,"op":op})
        );
        let deadline = started + timeout;
        let poll_path = format!("/commands/{id}");
        while Instant::now() < deadline {
            let (poll_status, poll_body) = self.request("GET", &poll_path, None)?;
            if poll_status == 200 {
                let val: Value = serde_json::from_str(&poll_body)?;
                if val["status"] == "done" {
                    let outcome: CommandOutcome = serde_json::from_value(val["result"].clone())?;
                    eprintln!(
                        "{}",
                        json!({"event":"bridge.completed", "command_id":id,"op":op,"ok":outcome.ok,"elapsed_ms":started.elapsed().as_millis()})
                    );
                    if let Some(snapshot) = &outcome.snapshot {
                        eprintln!("{}", crate::category::snapshot_log(snapshot, id));
                    }
                    return Ok(outcome);
                }
            }
            thread::sleep(CLIENT_POLL_INTERVAL);
        }
        eprintln!(
            "{}",
            json!({"event":"bridge.timeout","command_id":id,"op":op,"elapsed_ms":started.elapsed().as_millis()})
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
        let raw_req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\n{BRIDGE_MARKER_HEADER}: {BRIDGE_MARKER_VALUE}\r\nX-Vinted-Token: {}\r\nConnection: close\r\n{content_type}Content-Length: {}\r\n\r\n{payload}",
            self.host_port,
            self.token.header(),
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
            v.is_empty() || v == "null" || v == ALLOWED_ORIGIN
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
    File::create_new(&target)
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
    let body = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    let mut response = Response::from_string(body).with_status_code(StatusCode(status));
    if let Ok(header) = Header::from_bytes(b"Content-Type", b"application/json; charset=utf-8") {
        response = response.with_header(header);
    }
    let _ = req.respond(response);
}
