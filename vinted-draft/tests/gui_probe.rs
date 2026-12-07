use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageReader, Rgb, RgbImage};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command, thread, time::Duration};
use typesafe::{Client, RetryPolicy};
use vinted_draft::gui_probe::{ScreenStatus, classify_screen_state, probe_screen};

#[test]
fn truth_table_blocks_challenges_and_login_before_accepting_form() {
    assert_eq!(
        classify_screen_state(0.35, 0.05, 0.95),
        ScreenStatus::ChallengeBlocked
    );
    assert_eq!(
        classify_screen_state(0.05, 0.85, 0.90),
        ScreenStatus::LoginRequired
    );
    assert_eq!(
        classify_screen_state(0.05, 0.10, 0.92),
        ScreenStatus::FormReady
    );
    assert_eq!(
        classify_screen_state(0.05, 0.10, 0.45),
        ScreenStatus::UnexpectedScreen
    );
}

fn run_mock_probe(
    challenge_p: f64,
    login_p: f64,
    form_p: f64,
    target_probs: &[(&str, f64)],
    write_overlay: bool,
) -> (Value, Option<PathBuf>, tempfile::TempDir) {
    let dir = tempfile::Builder::new()
        .prefix("gui-probe-")
        .tempdir_in(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let screenshot = dir.path().join("screen.png");
    RgbImage::from_pixel(1600, 1000, Rgb([245, 245, 245]))
        .save(&screenshot)
        .unwrap();
    let overlay = write_overlay.then(|| {
        let p = dir.path().join("overlay.png");
        // Pre-create file to verify dry-run overlays cleanly overwrite previous runs.
        fs::write(&p, b"previous-run").unwrap();
        p
    });

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("offline-only")
        .retry(RetryPolicy::none())
        .build_blocking()
        .unwrap();

    let expected_targets: Vec<(String, f64)> = target_probs
        .iter()
        .map(|(label, p)| ((*label).to_owned(), *p))
        .collect();
    let handle = thread::spawn(move || {
        // Must bundle all safety checks and target localizations into ONE single request.
        let mut req = server
            .recv_timeout(Duration::from_secs(8))
            .unwrap()
            .expect("missing SDK request");
        assert_eq!(req.url(), "/v1/systemone");
        let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
        assert_eq!(body["model"], "jev-1.14.0");

        let asset = body["state"]["screen"].as_str().unwrap();
        let data = body["assets"][asset]["data_base64"].as_str().unwrap();
        let bytes = STANDARD.decode(data).unwrap();
        assert!(bytes.starts_with(&[255, 216]));

        let questions = body["questions"].as_object().unwrap();
        assert_eq!(questions["challenge_visible"]["type"], "noul");
        assert_eq!(questions["login_visible"]["type"], "noul");
        assert_eq!(questions["form_visible"]["type"], "noul");
        assert_eq!(questions.len(), 3 + expected_targets.len() * 2);

        let mut answers = json!({
            "challenge_visible": {"type": "noul", "noul": challenge_p},
            "login_visible": {"type": "noul", "noul": login_p},
            "form_visible": {"type": "noul", "noul": form_p},
        });
        for (i, (_, p)) in expected_targets.iter().enumerate() {
            let pid = format!("target_{i}_present");
            let bid = format!("target_{i}");
            assert_eq!(questions[&pid]["type"], "noul");
            assert_eq!(questions[&bid]["type"], "box");
            answers[pid] = json!({"type": "noul", "noul": p});
            answers[bid] = json!({
                "type": "box",
                "confidence": 0.9,
                "box": {"left": 0.2, "top": 0.2 + 0.1 * (i as f64), "right": 0.6, "bottom": 0.25 + 0.1 * (i as f64)}
            });
        }

        req.respond(tiny_http::Response::from_string(
            json!({"model": "jev-1.14.0", "usage": {"input_tokens": 30, "output_tokens": 12}, "answers": answers})
                .to_string(),
        ))
        .unwrap();
    });

    let labels: Vec<String> = target_probs.iter().map(|(l, _)| (*l).to_owned()).collect();
    let report = probe_screen(&client, &screenshot, &labels, overlay.as_deref()).unwrap();
    handle.join().unwrap();
    (serde_json::to_value(report).unwrap(), overlay, dir)
}

#[test]
fn ready_form_bundles_all_targets_in_one_call_and_renders_overlay() {
    let (v, overlay, _dir) = run_mock_probe(
        0.02,
        0.03,
        0.96,
        &[("Titel", 0.95), ("Kategorie", 0.91), ("Material", 0.15)],
        true,
    );
    assert_eq!(v["status"], "form_ready");
    assert_eq!(v["image_size"], json!([1600, 1000]));

    let targets = v["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 3);

    // Titel: left=0.2*1600=320, top=0.2*1000=200, right=960, bottom=250 -> center=[640, 225]
    assert_eq!(targets[0]["label"], "Titel");
    assert_eq!(targets[0]["bbox"], json!([320, 200, 960, 250]));
    assert_eq!(targets[0]["center"], json!([640, 225]));

    // Material had low presence probability -> box must be suppressed.
    assert_eq!(targets[2]["label"], "Material");
    assert!(targets[2]["bbox"].is_null());
    assert!(targets[2]["center"].is_null());
    assert_eq!(targets[2]["warning"], "target_not_detected");

    let overlay_path = overlay.unwrap();
    let rendered = ImageReader::open(&overlay_path).unwrap().decode().unwrap();
    assert_eq!((rendered.width(), rendered.height()), (1600, 1000));
}

#[test]
fn challenge_screen_suppresses_all_target_boxes() {
    let (v, _, _dir) = run_mock_probe(0.85, 0.05, 0.10, &[("Titel", 0.95)], false);
    assert_eq!(v["status"], "challenge_blocked");
    assert!(v["targets"][0]["bbox"].is_null());
    assert!(
        v["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("challenge_blocked"))
    );
}

#[test]
fn cli_gui_probe_without_credentials_fails_before_any_network_call() {
    let dir = tempfile::Builder::new()
        .prefix("gui-probe-cli-")
        .tempdir_in(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let screenshot = dir.path().join("screen.png");
    fs::write(&screenshot, b"not-even-read").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_vinted-draft"))
        .current_dir(dir.path())
        .args(["gui-probe", "--image", screenshot.to_str().unwrap()])
        .env_clear()
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("API_KEY"));
}
