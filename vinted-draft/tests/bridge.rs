use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};
use vinted_draft::bridge::{
    BridgeClient, BridgeConfig, BridgeServer, BrowserCommand, CommandOutcome,
};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        payload.len()
    );
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !extra_headers
        .iter()
        .any(|(key, _)| *key == "X-Vinted-Token")
    {
        req.push_str(&format!("X-Vinted-Token: {TOKEN}\r\n"));
    }
    if !extra_headers.iter().any(|(key, _)| *key == "X-Vinted-Tab") {
        req.push_str("X-Vinted-Tab: tab1\r\n");
    }
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
    }
    req.push_str("\r\n");
    req.push_str(payload);
    stream.write_all(req.as_bytes()).unwrap();

    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap();
    assert!(
        !head.to_ascii_lowercase().contains("access-control-allow"),
        "bridge must never emit CORS allow headers"
    );
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, resp_body.to_owned())
}

fn temp_out_dir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

#[test]
fn bridge_requires_session_token_and_rejects_foreign_origins() {
    let dir = temp_out_dir("bridge-test-");
    let server = BridgeServer::bind(BridgeConfig {
        debug_snapshots: true,
        token: TOKEN.parse().unwrap(),
        addr: "127.0.0.1:0".into(),
        out_dir: dir.path().to_path_buf(),
    })
    .unwrap();
    let addr = server.local_addr();

    let handle = thread::spawn(move || {
        for _ in 0..7 {
            server.serve_one().unwrap();
        }
    });

    let (status, _) = send_http(
        addr,
        "GET",
        "/commands/next",
        &[("X-Vinted-Bridge", "1"), ("X-Vinted-Token", "incorrect")],
        None,
    );
    assert_eq!(status, 403);
    let (status, _) = send_http(addr, "GET", "/commands/next", &[], None);
    assert_eq!(status, 403);

    let (status, _) = send_http(
        addr,
        "OPTIONS",
        "/commands/next",
        &[("Origin", "https://evil.example")],
        None,
    );
    assert_eq!(status, 403);

    let (status, _) = send_http(
        addr,
        "GET",
        "/commands/next",
        &[("X-Vinted-Bridge", "1"), ("Origin", "https://evil.example")],
        None,
    );
    assert_eq!(status, 403);

    let (status, _) = send_http(
        addr,
        "GET",
        "/commands/next",
        &[("X-Vinted-Bridge", "1")],
        None,
    );
    assert_eq!(status, 204);

    let (status, _) = send_http(
        addr,
        "POST",
        "/dom",
        &[("X-Vinted-Bridge", "1")],
        Some("{not-json"),
    );
    assert_eq!(status, 400);

    let dom_payload = json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-07T16:50:00Z",
        "note": "Herren / Oberteil & Materialien",
        "fields": [
            { "tag": "input", "label": "Titel", "name": "title", "placeholder": "Teile Käufern mit" }
        ],
        "open_options": ["Baumwolle", "Leinen", "Wolle"],
        "overlays": [{"text": "Baumwolle Leinen Wolle"}],
        "buttons": ["Entwurf speichern", "Hochladen"]
    })
    .to_string();
    let (status, body) = send_http(
        addr,
        "POST",
        "/dom",
        &[
            ("X-Vinted-Bridge", "1"),
            ("Origin", "https://www.vinted.de"),
        ],
        Some(&dom_payload),
    );
    assert_eq!(status, 200);
    let resp: Value = serde_json::from_str(&body).unwrap();
    let saved_name = resp["saved"].as_str().unwrap();
    assert!(saved_name.ends_with("-herren-oberteil-materialien.json"));
    assert_eq!(resp["fields"], 1);
    assert_eq!(resp["open_options"], 3);

    let saved_path = dir.path().join(saved_name);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            saved_path.metadata().unwrap().permissions().mode() & 0o077,
            0
        );
    }
    let saved_json: Value =
        serde_json::from_str(&fs::read_to_string(&saved_path).unwrap()).unwrap();
    assert_eq!(
        saved_json["overlays"],
        json!([{"text": "Baumwolle Leinen Wolle"}])
    );
    assert_eq!(
        saved_json["open_options"],
        json!(["Baumwolle", "Leinen", "Wolle"])
    );

    handle.join().unwrap();
}

#[test]
fn command_queue_binds_one_tab_and_keeps_snapshots_in_memory() {
    let dir = temp_out_dir("bridge-cmd-");
    let server = BridgeServer::bind(BridgeConfig {
        debug_snapshots: false,
        token: TOKEN.parse().unwrap(),
        addr: "127.0.0.1:0".into(),
        out_dir: dir.path().to_path_buf(),
    })
    .unwrap();
    let addr = server.local_addr();

    let handle = thread::spawn(move || {
        for _ in 0..11 {
            server.serve_one().unwrap();
        }
    });

    let hdr = &[("X-Vinted-Bridge", "1")];

    // 1. Empty queue -> 204 No Content
    let (status, body) = send_http(addr, "GET", "/commands/next", hdr, None);
    assert_eq!(status, 204);
    assert!(body.is_empty());

    assert_eq!(
        send_http(
            addr,
            "GET",
            "/commands/next",
            &[("X-Vinted-Bridge", "1"), ("X-Vinted-Tab", "other")],
            None
        )
        .0,
        409
    );
    // 2. Enqueue a click command -> 202 Accepted
    let enqueue_body = serde_json::to_string(&BrowserCommand::Click {
        target: "catalog-select-dropdown-input".into(),
        exact: true,
    })
    .unwrap();
    let (status, body) = send_http(addr, "POST", "/commands", hdr, Some(&enqueue_body));
    assert_eq!(status, 202);
    let enqueued: Value = serde_json::from_str(&body).unwrap();
    let cmd_id = enqueued["id"].as_u64().unwrap();
    assert_eq!(enqueued["status"], "queued");

    assert_eq!(
        send_http(addr, "POST", "/commands", hdr, Some(&enqueue_body)).0,
        429
    );
    // 3. Poll command status before execution -> queued
    let (status, body) = send_http(addr, "GET", &format!("/commands/{cmd_id}"), hdr, None);
    assert_eq!(status, 200);
    let queued: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(queued["status"], "queued");

    // 4. Userscript polls /commands/next -> gets command once
    let (status, body) = send_http(addr, "GET", "/commands/next", hdr, None);
    assert_eq!(status, 200);
    let popped: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(popped["id"], cmd_id);
    assert_eq!(popped["command"]["op"], "click");
    assert_eq!(popped["command"]["target"], "catalog-select-dropdown-input");

    // 4b. Poll command status after pop -> in_flight
    let (status, body) = send_http(addr, "GET", &format!("/commands/{cmd_id}"), hdr, None);
    assert_eq!(status, 200);
    let in_flight: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(in_flight["status"], "in_flight");

    // 5. Queue is now empty -> 204
    let (status, _) = send_http(addr, "GET", "/commands/next", hdr, None);
    assert_eq!(status, 204);

    // 6. A dispatched command may be acknowledged only once.
    let outcome = json!({
        "id": cmd_id,
        "ok": true,
        "detail": "clicked catalog-select-dropdown-input",
        "snapshot": {
            "url": "https://www.vinted.de/items/new",
            "title": "Artikel verkaufen | Vinted",
            "captured_at": "2026-12-07T18:40:00Z",
            "note": "after-catalog-open",
            "fields": [],
            "open_options": [{"text": "Damen"}, {"text": "Herren"}],
            "buttons": []
        }
    })
    .to_string();
    let (status, _) = send_http(addr, "POST", "/commands/result", hdr, Some(&outcome));
    assert_eq!(status, 200);

    assert_eq!(
        send_http(addr, "POST", "/commands/result", hdr, Some(&outcome)).0,
        409
    );
    // 7. Caller polls /commands/{id} -> done with result
    let (status, body) = send_http(addr, "GET", &format!("/commands/{cmd_id}"), hdr, None);
    assert_eq!(status, 200);
    let done: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(done["status"], "done");
    assert_eq!(done["result"]["ok"], true);
    assert_eq!(
        done["result"]["snapshot"]["open_options"][1]["text"],
        "Herren"
    );

    let saved_files: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(saved_files.is_empty(), "Unexpected files: {saved_files:?}");

    handle.join().unwrap();
}

#[test]
fn adapters_reject_navigation_and_report_typed_fields() {
    let mut dom: vinted_draft::bridge::DomSnapshot =serde_json::from_value(json!({"url":"https://www.vinted.de/items/new?locale=de","title":"Vinted","captured_at":"now","fields":[{"data_testid":"category-shoe-input","label":"Schuhe","value":"42"}]})).unwrap();
    assert!(dom.is_draft_page());
    let field = dom.controls().next().unwrap();
    assert_eq!(field.id, "category-shoe-input");
    assert_eq!(field.value, "42");
    dom.url = "https://www.vinted.de/items/new-other".into();
    assert!(!dom.is_draft_page());
}

#[test]
fn rejects_saving_publishing_and_unobserved_controls() {
    let dir = temp_out_dir("bridge-safety-");
    let server = BridgeServer::bind(BridgeConfig {
        debug_snapshots: false,
        addr: "127.0.0.1:0".into(),
        token: TOKEN.parse().unwrap(),
        out_dir: dir.path().to_path_buf(),
    })
    .unwrap();
    let addr = server.local_addr();

    let handle = thread::spawn(move || {
        for _ in 0..8 {
            server.serve_one().unwrap();
        }
    });

    let hdr = &[("X-Vinted-Bridge", "1")];

    for forbidden in [
        "upload-form-save-button",
        "Hochladen",
        "Veröffentlichen",
        "upload-form-save-draft-button",
        "Entwurf speichern",
    ] {
        let payload = serde_json::to_string(&BrowserCommand::Click {
            target: forbidden.into(),
            exact: false,
        })
        .unwrap();
        let (status, body) = send_http(addr, "POST", "/commands", hdr, Some(&payload));
        assert_eq!(status, 422, "must block publish target: {forbidden}");
        assert!(body.contains("publish_action_forbidden"));
    }

    for cmd in [
        BrowserCommand::PressKey {
            key: "Enter".into(),
        },
        BrowserCommand::Click {
            target: "other-button".into(),
            exact: true,
        },
    ] {
        let payload = serde_json::to_string(&cmd).unwrap();
        assert_eq!(
            send_http(addr, "POST", "/commands", hdr, Some(&payload)).0,
            422
        );
    }
    // Queue must still be empty.
    let (status, _) = send_http(addr, "GET", "/commands/next", hdr, None);
    assert_eq!(status, 204);

    handle.join().unwrap();
}

#[test]
fn bridge_client_executes_attach_photo_and_waits_for_outcome() {
    let dir = temp_out_dir("bridge-client-");
    let photo_path = dir.path().join("cos-cropped.jpg");
    image::RgbImage::new(32, 24).save(&photo_path).unwrap();
    let mut bytes = fs::read(&photo_path).unwrap();
    bytes.splice(2..2, *b"\xff\xfe\x00\x09private");
    fs::write(&photo_path, bytes).unwrap();

    let server = Arc::new(
        BridgeServer::bind(BridgeConfig {
            debug_snapshots: false,
            token: TOKEN.parse().unwrap(),
            addr: "127.0.0.1:0".into(),
            out_dir: dir.path().to_path_buf(),
        })
        .unwrap(),
    );
    let addr = server.local_addr();

    // Serve requests until the client finishes.
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);
    let srv = Arc::clone(&server);
    let srv_handle = thread::spawn(move || {
        while !stop_srv.load(std::sync::atomic::Ordering::Acquire) {
            srv.serve_timeout(Duration::from_millis(30)).unwrap();
        }
    });

    // Simulate Violentmonkey userscript polling /commands/next and posting /commands/result.
    let worker_handle = thread::spawn(move || {
        let hdr = &[("X-Vinted-Bridge", "1")];
        loop {
            let (status, body) = send_http(addr, "GET", "/commands/next", hdr, None);
            if status == 200 {
                let popped: Value = serde_json::from_str(&body).unwrap();
                let id = popped["id"].as_u64().unwrap();
                assert_eq!(popped["command"]["op"], "attach_photo");
                assert_eq!(popped["command"]["filename"], "photo.jpg");
                let decoded = BASE64
                    .decode(popped["command"]["jpeg_base64"].as_str().unwrap())
                    .unwrap();
                assert!(!decoded.windows(7).any(|s| s == b"private"));
                assert_eq!(image::load_from_memory(&decoded).unwrap().width(), 32);

                let outcome = serde_json::to_string(&CommandOutcome {
                    id,
                    ok: true,
                    detail: "attached 1 photo".into(),
                    snapshot: None,
                })
                .unwrap();
                let (res_status, _) =
                    send_http(addr, "POST", "/commands/result", hdr, Some(&outcome));
                assert_eq!(res_status, 200);
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
    });

    let client = BridgeClient::new(format!("http://{addr}"), TOKEN.parse().unwrap()).unwrap();
    assert!(BridgeClient::new("http://192.0.2.1:4720", TOKEN.parse().unwrap()).is_err());
    let outcome = client
        .attach_photo_file(&photo_path, Duration::from_secs(3))
        .unwrap();
    assert!(outcome.ok);
    assert_eq!(outcome.detail, "attached 1 photo");

    worker_handle.join().unwrap();
    stop.store(true, std::sync::atomic::Ordering::Release);
    srv_handle.join().unwrap();
}

#[test]
fn bridge_client_reports_timeout_instead_of_404_when_userscript_does_not_reply() {
    let dir = temp_out_dir("bridge-timeout-");
    let server = Arc::new(
        BridgeServer::bind(BridgeConfig {
            debug_snapshots: false,
            token: TOKEN.parse().unwrap(),
            addr: "127.0.0.1:0".into(),
            out_dir: dir.path().to_path_buf(),
        })
        .unwrap(),
    );
    let addr = server.local_addr();

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);
    let srv = Arc::clone(&server);
    let srv_handle = thread::spawn(move || {
        while !stop_srv.load(std::sync::atomic::Ordering::Acquire) {
            srv.serve_timeout(Duration::from_millis(20)).unwrap();
        }
    });

    let client = BridgeClient::new(format!("http://{addr}"), TOKEN.parse().unwrap()).unwrap();
    let err = client
        .exec(
            &BrowserCommand::InspectDom {
                note: "timeout-check".into(),
            },
            Duration::from_millis(120),
        )
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("Zeitüberschreitung"),
        "expected timeout error, got: {err}"
    );

    stop.store(true, std::sync::atomic::Ordering::Release);
    srv_handle.join().unwrap();
}

#[test]
fn live_workflow_bridge_recovers_after_pre_enqueue_422_but_latches_on_timeout() {
    use vinted_draft::bridge::DomSnapshot;
    use vinted_draft::workflow::{LiveWorkflowBridge, WorkflowBridge, WorkflowError};

    let dir = temp_out_dir("bridge-latch-");
    let server = Arc::new(
        BridgeServer::bind(BridgeConfig {
            debug_snapshots: false,
            token: TOKEN.parse().unwrap(),
            addr: "127.0.0.1:0".into(),
            out_dir: dir.path().to_path_buf(),
        })
        .unwrap(),
    );
    let addr = server.local_addr();

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);
    let srv = Arc::clone(&server);
    let srv_handle = thread::spawn(move || {
        while !stop_srv.load(std::sync::atomic::Ordering::Acquire) {
            srv.serve_timeout(Duration::from_millis(20)).unwrap();
        }
    });

    // Respond to exactly one `inspect_dom` command, then exit (so a later command times out).
    let worker_handle = thread::spawn(move || {
        let hdr = &[("X-Vinted-Bridge", "1")];
        loop {
            let (status, body) = send_http(addr, "GET", "/commands/next", hdr, None);
            if status == 200 {
                let popped: Value = serde_json::from_str(&body).unwrap();
                let id = popped["id"].as_u64().unwrap();
                let snapshot: DomSnapshot = serde_json::from_value(json!({
                    "url": "https://www.vinted.de/items/new",
                    "title": "Artikel verkaufen | Vinted",
                    "captured_at": "2026-12-20T11:40:00Z"
                }))
                .unwrap();
                let outcome = serde_json::to_string(&CommandOutcome {
                    id,
                    ok: true,
                    detail: "DOM ausgelesen (draft-v2)".into(),
                    snapshot: Some(snapshot),
                })
                .unwrap();
                let (res_status, _) =
                    send_http(addr, "POST", "/commands/result", hdr, Some(&outcome));
                assert_eq!(res_status, 200);
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
    });

    let client = BridgeClient::new(format!("http://{addr}"), TOKEN.parse().unwrap()).unwrap();
    let mut live = LiveWorkflowBridge::new(&client, Duration::from_secs(2));

    // 1. Pre-enqueue HTTP 422 rejection must NOT latch BridgeState::Interrupted.
    let err = live.click_id("unlisted-guide-button").unwrap_err();
    assert!(
        err.downcast_ref::<WorkflowError>().is_none(),
        "pre-enqueue 422 must not map to WorkflowError::Interrupted: {err}"
    );

    // 2. Subsequent inspect succeeds because the bridge returned to Ready.
    let dom = live.inspect("after-422").unwrap();
    assert!(dom.is_draft_page());
    worker_handle.join().unwrap();

    // 3. Post-enqueue timeout MUST latch BridgeState::Interrupted.
    let mut short_live = LiveWorkflowBridge::new(&client, Duration::from_millis(120));
    let timeout_err = short_live.inspect("will-timeout").unwrap_err();
    assert!(matches!(
        timeout_err.downcast_ref::<WorkflowError>(),
        Some(WorkflowError::Interrupted)
    ));
    let latched_err = short_live.inspect("after-timeout").unwrap_err();
    assert!(matches!(
        latched_err.downcast_ref::<WorkflowError>(),
        Some(WorkflowError::Interrupted)
    ));

    stop.store(true, std::sync::atomic::Ordering::Release);
    srv_handle.join().unwrap();
}

fn send_raw_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).unwrap();

    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    assert!(
        !head.to_ascii_lowercase().contains("access-control-allow"),
        "bridge must never emit CORS allow headers"
    );
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, head.to_owned(), body.to_owned())
}

#[test]
fn serves_userscript_for_violentmonkey_autoupdate_and_reports_expected_version() {
    let dir = temp_out_dir("bridge-userscript-");
    let server = BridgeServer::bind(BridgeConfig {
        debug_snapshots: false,
        token: TOKEN.parse().unwrap(),
        addr: "127.0.0.1:0".into(),
        out_dir: dir.path().to_path_buf(),
    })
    .unwrap();
    let addr = server.local_addr();

    let handle = thread::spawn(move || {
        for _ in 0..6 {
            server.serve_one().unwrap();
        }
    });

    // 1. Direct browser navigation / Violentmonkey install URL (no token, no Origin).
    let (status, head, body) = send_raw_http(addr, "GET", "/vinted-bridge.user.js", &[]);
    assert_eq!(status, 200);
    let head_lower = head.to_ascii_lowercase();
    assert!(head_lower.contains("content-type: text/javascript; charset=utf-8"));
    assert!(head_lower.contains("cache-control: no-store"));
    assert!(head_lower.contains("x-content-type-options: nosniff"));
    assert!(body.starts_with("// ==UserScript=="));
    assert!(body.contains("@downloadURL  http://127.0.0.1:4720/vinted-bridge.user.js"));
    assert!(body.contains("@updateURL    http://127.0.0.1:4720/vinted-bridge.user.js"));

    // 2. Violentmonkey cache-buster query string + extension background Origin.
    let (status, _, query_body) = send_raw_http(
        addr,
        "GET",
        "/vinted-bridge.user.js?_=1734700000",
        &[(
            "Origin",
            "moz-extension://11111111-2222-3333-4444-555555555555",
        )],
    );
    assert_eq!(status, 200);
    assert_eq!(query_body, body);

    // 3. Reject cross-origin web page requests and non-GET/HEAD methods.
    let (status, _, _) = send_raw_http(
        addr,
        "GET",
        "/vinted-bridge.user.js",
        &[("Origin", "https://evil.example")],
    );
    assert_eq!(status, 403);
    let (status, _, _) = send_raw_http(addr, "POST", "/vinted-bridge.user.js", &[]);
    assert_eq!(status, 403);
    let (status, _, head_body) = send_raw_http(addr, "HEAD", "/vinted-bridge.user.js", &[]);
    assert_eq!(status, 200);
    assert!(head_body.is_empty());

    // 4. Authenticated /commands/next advertises X-Vinted-Bridge-Version matching @version.
    let expected_version = body
        .lines()
        .find_map(|line| line.strip_prefix("// @version").map(str::trim))
        .expect("userscript @version header");
    let (status, poll_head, _) = send_raw_http(
        addr,
        "GET",
        "/commands/next",
        &[
            ("X-Vinted-Bridge", "1"),
            ("X-Vinted-Token", TOKEN),
            ("X-Vinted-Tab", "tab1"),
        ],
    );
    assert_eq!(status, 204);
    assert!(
        poll_head
            .to_ascii_lowercase()
            .contains(&format!("x-vinted-bridge-version: {expected_version}")),
        "missing version header in:\n{poll_head}"
    );

    handle.join().unwrap();
}
