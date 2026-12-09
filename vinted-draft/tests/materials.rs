use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageReader, Rgb, RgbImage};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use typesafe::{Client, RetryPolicy};
use vinted_draft::bridge::DomSnapshot;
use vinted_draft::materials::{
    MaterialAnalysis, MaterialBridge, MaterialMatch, MaterialOptionsConfig, analyze_materials,
    apply_materials_to_bridge, extract_material_options,
};

fn temp_dir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

fn write_test_photo(path: &Path, width: u32, height: u32, color: [u8; 3]) {
    let img = RgbImage::from_fn(width, height, |_, _| Rgb(color));
    img.save(path).unwrap();
}

fn mock_client(server: &tiny_http::Server) -> typesafe::blocking::Client {
    Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("offline-only")
        .retry(RetryPolicy::none())
        .build_blocking()
        .unwrap()
}

fn respond_answers(req: tiny_http::Request, answers: Value) {
    let body = json!({
        "model": "jev-1.14.0",
        "usage": {"input_tokens": 20, "output_tokens": 10},
        "answers": answers
    })
    .to_string();
    let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
    req.respond(tiny_http::Response::from_string(body).with_header(header))
        .unwrap();
}

fn box_answer(left: f64, top: f64, right: f64, bottom: f64) -> Value {
    json!({
        "type": "box",
        "confidence": 0.9,
        "box": {"left": left, "top": top, "right": right, "bottom": bottom}
    })
}

fn sample_options(count: usize) -> Vec<vinted_draft::materials::MaterialOption> {
    let names = [
        "Acryl",
        "Alpaka",
        "Bambus",
        "Baumwolle",
        "Canvas",
        "Chiffon",
        "Cord",
        "Daunen",
        "Denim",
        "Elastan",
        "Filz",
        "Flanell",
        "Fleece",
        "Glas",
        "Gold",
        "Gummi",
        "Holz",
        "Jute",
        "Kaschmir",
        "Keramik",
        "Leinen",
        "Merino",
        "Polyester",
        "Wolle",
        "Seide",
    ];
    names
        .into_iter()
        .take(count)
        .enumerate()
        .map(|(idx, label)| vinted_draft::materials::MaterialOption {
            id: format!("material-{}", 100 + idx),
            label: label.into(),
            checked: false,
        })
        .collect()
}

#[test]
fn extracts_material_checkboxes_from_live_dom_snapshot_without_hardcoded_ids() {
    let dom: DomSnapshot = serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-08T16:20:00Z",
        "fields": [
            {"id": "title", "role": null, "label": "Titel"},
            {"id": "material-44", "role": "checkbox", "label": "Baumwolle", "checked": "false"},
            {"id": "material-53", "role": "checkbox", "label": "Elastan", "checked": "true"},
            {"id": "material-44", "role": "checkbox", "label": "Baumwolle", "checked": "false"},
            {"id": "material-abc", "role": "checkbox", "label": "Ungültig", "checked": "false"},
            {"id": "color-1", "role": "checkbox", "label": "Grün", "checked": "false"}
        ]
    }))
    .unwrap();

    let options = extract_material_options(&dom);
    assert_eq!(options.len(), 2);
    assert_eq!(options[0].id, "material-44");
    assert_eq!(options[0].label, "Baumwolle");
    assert!(!options[0].checked);
    assert_eq!(options[1].id, "material-53");
    assert_eq!(options[1].label, "Elastan");
    assert!(options[1].checked);
}

#[test]
fn detects_label_photo_crops_locally_and_selects_multiple_materials_in_batches() {
    let dir = temp_dir("materials-batch-");
    let overview = dir.path().join("overview.jpg");
    let label_photo = dir.path().join("label.jpg");
    let crop_out = dir.path().join("label-crop.jpg");
    write_test_photo(&overview, 600, 600, [40, 80, 40]);
    write_test_photo(&label_photo, 800, 800, [240, 240, 240]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);
    let options = sample_options(24);

    let handle = thread::spawn(move || {
        // 2 photo scan calls + 2 material matching batches (20 + 4 = 24 options) = 4 requests.
        for step in 0..4 {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            let questions = body["questions"].as_object().unwrap();

            match step {
                0 => {
                    assert!(questions.contains_key("label_present"));
                    assert!(questions.contains_key("label_box"));
                    respond_answers(
                        req,
                        json!({
                            "label_present": {"type": "noul", "noul": 0.05},
                            "label_box": box_answer(0.1, 0.1, 0.5, 0.5)
                        }),
                    );
                }
                1 => {
                    assert!(questions.contains_key("label_present"));
                    assert!(questions.contains_key("label_box"));
                    respond_answers(
                        req,
                        json!({
                            "label_present": {"type": "noul", "noul": 0.94},
                            "label_box": box_answer(0.25, 0.25, 0.75, 0.75)
                        }),
                    );
                }
                2 | 3 => {
                    // Verify the uploaded image for material matching is the local crop (smaller than 800x800).
                    let asset = body["state"]["photo"].as_str().unwrap();
                    let data = body["assets"][asset]["data_base64"].as_str().unwrap();
                    let bytes = STANDARD.decode(data).unwrap();
                    let decoded = ImageReader::new(Cursor::new(bytes))
                        .with_guessed_format()
                        .unwrap()
                        .decode()
                        .unwrap();
                    assert!(
                        decoded.width() < 800 && decoded.height() < 800,
                        "expected cropped label image, got {}x{}",
                        decoded.width(),
                        decoded.height()
                    );

                    let mut answers = serde_json::Map::new();
                    if step == 2 {
                        assert!(questions.contains_key("label_readable"));
                        answers.insert(
                            "label_readable".into(),
                            json!({"type": "noul", "noul": 0.96}),
                        );
                    }
                    for (qid, qval) in questions {
                        if qid == "label_readable" {
                            continue;
                        }
                        assert_eq!(qval["type"], "noul");
                        let prompt = qval.to_string();
                        let prob = if prompt.contains(r#"list \"Baumwolle\""#) {
                            0.95
                        } else if prompt.contains(r#"list \"Elastan\""#) {
                            0.88
                        } else if prompt.contains(r#"list \"Polyester\""#) {
                            0.50
                        } else {
                            0.04
                        };
                        answers.insert(qid.clone(), json!({"type": "noul", "noul": prob}));
                    }
                    respond_answers(req, Value::Object(answers));
                }
                _ => unreachable!(),
            }
        }
    });

    let report = analyze_materials(
        &client,
        &[overview, label_photo.clone()],
        &options,
        &MaterialOptionsConfig {
            max_selections: None,
            crop_out: Some(crop_out.clone()),
        },
    )
    .unwrap();
    handle.join().unwrap();

    assert_eq!(
        report.source_photo.as_deref(),
        Some(label_photo.to_string_lossy().as_ref())
    );
    assert_eq!(report.readable, Some(true));
    assert_eq!(report.readable_probability, Some(0.96));
    assert!(crop_out.exists(), "expected local label crop to be saved");
    let selected_labels: Vec<_> = report.selected.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(selected_labels, vec!["Baumwolle", "Elastan"]);
    let uncertain_labels: Vec<_> = report.uncertain.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(uncertain_labels, vec!["Polyester"]);
    assert!(report.warnings.iter().any(|w| w.contains("Polyester")));
}

#[test]
fn unreadable_label_aborts_immediately_without_extra_batches_or_guessing() {
    let dir = temp_dir("materials-unreadable-");
    let label_photo = dir.path().join("blurry.jpg");
    write_test_photo(&label_photo, 600, 600, [200, 200, 200]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);
    let options = sample_options(25);
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = Arc::clone(&calls);

    let handle = thread::spawn(move || {
        // Expect exactly 2 requests: 1 label detection + 1 first batch (which reports unreadable).
        // Batch 2 must NOT be sent.
        while let Ok(Some(mut req)) = server.recv_timeout(Duration::from_millis(500)) {
            let n = calls_srv.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            let questions = body["questions"].as_object().unwrap();
            if n == 0 {
                respond_answers(
                    req,
                    json!({
                        "label_present": {"type": "noul", "noul": 0.90},
                        "label_box": box_answer(0.2, 0.2, 0.8, 0.8)
                    }),
                );
            } else {
                let mut answers = serde_json::Map::new();
                for qid in questions.keys() {
                    let p = if qid == "label_readable" { 0.20 } else { 0.90 };
                    answers.insert(qid.clone(), json!({"type": "noul", "noul": p}));
                }
                respond_answers(req, Value::Object(answers));
            }
        }
    });

    let report = analyze_materials(
        &client,
        &[label_photo],
        &options,
        &MaterialOptionsConfig::default(),
    )
    .unwrap();
    handle.join().unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(report.readable, Some(false));
    assert_eq!(report.readable_probability, Some(0.20));
    assert!(report.selected.is_empty());
    assert!(report.warnings.iter().any(|w| w.contains("lesbar")));
}

#[test]
fn exceeding_dom_selection_limit_emits_warning_without_arbitrary_truncation() {
    let dir = temp_dir("materials-limit-");
    let label_photo = dir.path().join("blend.jpg");
    write_test_photo(&label_photo, 600, 600, [220, 220, 220]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);
    let options = sample_options(5);

    let handle = thread::spawn(move || {
        for step in 0..2 {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            let questions = body["questions"].as_object().unwrap();
            if step == 0 {
                respond_answers(
                    req,
                    json!({
                        "label_present": {"type": "noul", "noul": 0.92},
                        "label_box": box_answer(0.1, 0.1, 0.9, 0.9)
                    }),
                );
            } else {
                let mut answers = serde_json::Map::new();
                for (qid, qval) in questions {
                    let p = if qid == "label_readable" {
                        0.95
                    } else {
                        let prompt = qval.to_string();
                        if prompt.contains(r#"list \"Acryl\""#)
                            || prompt.contains(r#"list \"Baumwolle\""#)
                            || prompt.contains(r#"list \"Canvas\""#)
                        {
                            0.91
                        } else {
                            0.05
                        }
                    };
                    answers.insert(qid.clone(), json!({"type": "noul", "noul": p}));
                }
                respond_answers(req, Value::Object(answers));
            }
        }
    });

    let report = analyze_materials(
        &client,
        &[label_photo],
        &options,
        &MaterialOptionsConfig {
            max_selections: Some(2),
            crop_out: None,
        },
    )
    .unwrap();
    handle.join().unwrap();

    assert!(
        report.selected.is_empty(),
        "must not arbitrarily drop confirmed materials when exceeding form limit"
    );
    assert!(report.warnings.iter().any(|w| w.contains("Limit")));
}

#[test]
fn no_label_photo_found_skips_material_matching_cleanly() {
    let dir = temp_dir("materials-none-");
    let photo = dir.path().join("front.jpg");
    write_test_photo(&photo, 500, 500, [50, 90, 50]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);
    let options = sample_options(5);
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = Arc::clone(&calls);

    let handle = thread::spawn(move || {
        while let Ok(Some(req)) = server.recv_timeout(Duration::from_millis(400)) {
            calls_srv.fetch_add(1, Ordering::SeqCst);
            respond_answers(
                req,
                json!({
                    "label_present": {"type": "noul", "noul": 0.08},
                    "label_box": box_answer(0.0, 0.0, 1.0, 1.0)
                }),
            );
        }
    });

    let report = analyze_materials(
        &client,
        &[photo],
        &options,
        &MaterialOptionsConfig::default(),
    )
    .unwrap();
    handle.join().unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(report.source_photo.is_none());
    assert!(report.selected.is_empty());
    assert!(report.warnings.iter().any(|w| w.contains("Etikett")));
}

struct FakeMaterialBridge {
    states: VecDeque<DomSnapshot>,
    clicks: Vec<String>,
    keys: Vec<String>,
}

impl FakeMaterialBridge {
    fn new(states: Vec<DomSnapshot>) -> Self {
        Self {
            states: states.into(),
            clicks: Vec::new(),
            keys: Vec::new(),
        }
    }
}

impl MaterialBridge for FakeMaterialBridge {
    fn inspect(
        &mut self,
        _note: &str,
    ) -> Result<DomSnapshot, Box<dyn std::error::Error + Send + Sync>> {
        self.states
            .pop_front()
            .ok_or_else(|| "Keine weiteren FakeMaterialBridge-Snapshots".into())
    }

    fn click_id(
        &mut self,
        target_id: &str,
    ) -> Result<DomSnapshot, Box<dyn std::error::Error + Send + Sync>> {
        self.clicks.push(target_id.to_owned());
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Klick".into())
    }

    fn press_key(
        &mut self,
        key: &str,
    ) -> Result<DomSnapshot, Box<dyn std::error::Error + Send + Sync>> {
        self.keys.push(key.to_owned());
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Taste".into())
    }
}

fn mat_snap(cotton_checked: bool, elastane_checked: bool, open: bool) -> DomSnapshot {
    let fields = if open {
        json!([
            {"id": "material-44", "role": "checkbox", "label": "Baumwolle", "checked": if cotton_checked { "true" } else { "false" }},
            {"id": "material-53", "role": "checkbox", "label": "Elastan", "checked": if elastane_checked { "true" } else { "false" }}
        ])
    } else {
        json!([])
    };
    let overlays = if open {
        json!([{"text": "Baumwolle Elastan"}])
    } else {
        json!([])
    };
    serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-09T09:42:00Z",
        "buttons": [{"data_testid": "category-material-multi-list-input", "label": "Wähle ein Material"}],
        "fields": fields,
        "overlays": overlays,
    }))
    .unwrap()
}

fn fake_analysis(selected: Vec<(&str, &str)>) -> MaterialAnalysis {
    MaterialAnalysis {
        schema_version: 1,
        provider: "jev".into(),
        model: "jev-1.14.0".into(),
        source_photo: Some("label.jpg".into()),
        label_box: Some([10, 10, 100, 100]),
        label_crop_path: None,
        readable: Some(true),
        readable_probability: Some(0.97),
        selected: selected
            .into_iter()
            .map(|(id, label)| MaterialMatch {
                id: id.into(),
                label: label.into(),
                probability: 0.95,
            })
            .collect(),
        uncertain: Vec::new(),
        warnings: Vec::new(),
    }
}

#[test]
fn apply_materials_opens_dropdown_skips_already_checked_verifies_clicks_and_closes() {
    let mut bridge = FakeMaterialBridge::new(vec![
        mat_snap(false, false, false), // initial closed
        mat_snap(true, false, true),   // opened: Baumwolle already checked, Elastan unchecked
        mat_snap(true, false, true),   // post-Jev re-inspect: still open
        mat_snap(true, true, true),    // after clicking material-53
        mat_snap(true, true, false),   // after Escape close
    ]);

    let report = apply_materials_to_bridge(&mut bridge, |opts| {
        assert_eq!(opts.len(), 2);
        Ok(fake_analysis(vec![
            ("material-44", "Baumwolle"),
            ("material-53", "Elastan"),
        ]))
    })
    .unwrap();

    assert_eq!(
        bridge.clicks,
        vec!["category-material-multi-list-input", "material-53"]
    );
    assert_eq!(bridge.keys, vec!["Escape"]);
    assert_eq!(report.already_checked_ids, vec!["material-44"]);
    assert_eq!(report.clicked_ids, vec!["material-53"]);
    assert_eq!(report.verified_labels, vec!["Baumwolle", "Elastan"]);
}

#[test]
fn apply_materials_reopens_dropdown_if_radix_closed_during_jev_call() {
    let mut bridge = FakeMaterialBridge::new(vec![
        mat_snap(false, false, true),  // initial open
        mat_snap(false, false, false), // Radix closed menu while Jev ran
        mat_snap(false, false, true),  // re-opened before clicking
        mat_snap(true, false, true),   // after clicking material-44
        mat_snap(true, false, false),  // after Escape close
    ]);

    let report = apply_materials_to_bridge(&mut bridge, |_| {
        Ok(fake_analysis(vec![("material-44", "Baumwolle")]))
    })
    .unwrap();

    assert_eq!(
        bridge.clicks,
        vec!["category-material-multi-list-input", "material-44"]
    );
    assert_eq!(report.verified_labels, vec!["Baumwolle"]);
}

#[test]
fn apply_materials_fails_when_checkbox_remains_unchecked_after_click() {
    let mut bridge = FakeMaterialBridge::new(vec![
        mat_snap(false, false, true), // already open
        mat_snap(false, false, true), // post-Jev re-inspect: still open
        mat_snap(false, false, true), // still unchecked after click -> must fail!
    ]);

    let err = apply_materials_to_bridge(&mut bridge, |_| {
        Ok(fake_analysis(vec![("material-44", "Baumwolle")]))
    })
    .unwrap_err();

    assert!(err.to_string().contains("Baumwolle"));
    assert_eq!(bridge.clicks, vec!["material-44"]);
}
