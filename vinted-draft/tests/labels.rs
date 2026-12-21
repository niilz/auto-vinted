mod common;

use base64::{Engine, engine::general_purpose::STANDARD};
use common::mock_client;
use image::{ImageReader, Rgb, RgbImage};
use serde_json::{Value, json};
use std::{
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
use vinted_draft::labels::{LabelDetectConfig, analyze_brand_and_size};

fn temp_dir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

fn write_photo(path: &Path, w: u32, h: u32, rgb: [u8; 3]) {
    RgbImage::from_fn(w, h, |_, _| Rgb(rgb)).save(path).unwrap();
}

fn respond(req: tiny_http::Request, answers: Value) {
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

fn box_ans(left: f64, top: f64, right: f64, bottom: f64) -> Value {
    json!({
        "type": "box",
        "confidence": 0.9,
        "box": {"left": left, "top": top, "right": right, "bottom": bottom}
    })
}

#[test]
fn scans_brand_and_size_in_one_call_per_photo_crops_locally_and_matches_live_options() {
    let dir = temp_dir("labels-both-");
    let overview = dir.path().join("overview.jpg");
    let tag_photo = dir.path().join("neck-tag.jpg");
    let brand_crop = dir.path().join("brand-crop.jpg");
    let size_crop = dir.path().join("size-crop.jpg");
    write_photo(&overview, 600, 600, [50, 80, 50]);
    write_photo(&tag_photo, 800, 800, [20, 20, 20]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = Arc::clone(&calls);

    let handle = thread::spawn(move || {
        // 2 bundled scan calls (overview + tag_photo) + 1 brand match + 1 size match = 4 calls.
        for step in 0..4 {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            calls_srv.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            let q = body["questions"].as_object().unwrap();

            match step {
                0 => {
                    assert!(q.contains_key("brand_label_present"));
                    assert!(q.contains_key("brand_label_box"));
                    assert!(q.contains_key("size_label_present"));
                    assert!(q.contains_key("size_label_box"));
                    respond(
                        req,
                        json!({
                            "brand_label_present": {"type": "noul", "noul": 0.05},
                            "brand_label_box": box_ans(0.1, 0.1, 0.4, 0.4),
                            "size_label_present": {"type": "noul", "noul": 0.04},
                            "size_label_box": box_ans(0.1, 0.1, 0.4, 0.4),
                        }),
                    );
                }
                1 => {
                    respond(
                        req,
                        json!({
                            "brand_label_present": {"type": "noul", "noul": 0.95},
                            "brand_label_box": box_ans(0.2, 0.15, 0.7, 0.45),
                            "size_label_present": {"type": "noul", "noul": 0.93},
                            "size_label_box": box_ans(0.25, 0.5, 0.65, 0.8),
                        }),
                    );
                }
                2 | 3 => {
                    // Verify matching calls upload cropped images (< 800x800).
                    let asset = body["state"]["photo"].as_str().unwrap();
                    let bytes = STANDARD
                        .decode(body["assets"][asset]["data_base64"].as_str().unwrap())
                        .unwrap();
                    let img = ImageReader::new(Cursor::new(bytes))
                        .with_guessed_format()
                        .unwrap()
                        .decode()
                        .unwrap();
                    assert!(img.width() < 800 && img.height() < 800);

                    if q.contains_key("brand") {
                        respond(
                            req,
                            json!({
                                "brand_readable": {"type": "noul", "noul": 0.97},
                                "brand_fits": {"type": "noul", "noul": 0.95},
                                "brand": {
                                    "type": "choice",
                                    "choice": "COS",
                                    "probabilities": {"COS": 0.96, "Nike": 0.02, "Zara": 0.02},
                                    "confidence": 0.96
                                }
                            }),
                        );
                    } else {
                        assert!(q.contains_key("size"));
                        respond(
                            req,
                            json!({
                                "size_readable": {"type": "noul", "noul": 0.95},
                                "size_fits": {"type": "noul", "noul": 0.94},
                                "size": {
                                    "type": "choice",
                                    "choice": "M",
                                    "probabilities": {"S": 0.03, "M": 0.94, "L": 0.03},
                                    "confidence": 0.94
                                }
                            }),
                        );
                    }
                }
                _ => unreachable!(),
            }
        }
    });

    let report = analyze_brand_and_size(
        &client,
        &[overview, tag_photo],
        &["COS".into(), "Nike".into(), "Zara".into()],
        &["S".into(), "M".into(), "L".into()],
        &LabelDetectConfig {
            brand_crop_out: Some(brand_crop.clone()),
            size_crop_out: Some(size_crop.clone()),
        },
    )
    .unwrap();
    handle.join().unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 4);
    assert_eq!(report.brand.as_ref().map(|b| b.label.as_str()), Some("COS"));
    assert_eq!(report.size.as_ref().map(|s| s.label.as_str()), Some("M"));
    assert!(brand_crop.exists());
    assert!(size_crop.exists());
    assert!(report.warnings.is_empty());
}

#[test]
fn suppresses_brand_and_size_when_unreadable_or_not_in_candidate_list() {
    let dir = temp_dir("labels-uncertain-");
    let tag_photo = dir.path().join("tag.jpg");
    let brand_crop = dir.path().join("brand-crop.jpg");
    write_photo(&tag_photo, 600, 600, [40, 40, 40]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);

    let handle = thread::spawn(move || {
        for step in 0..3 {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            let q = body["questions"].as_object().unwrap();
            if step == 0 {
                respond(
                    req,
                    json!({
                        "brand_label_present": {"type": "noul", "noul": 0.92},
                        "brand_label_box": box_ans(0.2, 0.2, 0.8, 0.5),
                        "size_label_present": {"type": "noul", "noul": 0.91},
                        "size_label_box": box_ans(0.2, 0.5, 0.8, 0.8),
                    }),
                );
            } else if q.contains_key("brand") {
                respond(
                    req,
                    json!({
                        "brand_readable": {"type": "noul", "noul": 0.95},
                        "brand_fits": {"type": "noul", "noul": 0.12},
                        "brand": {
                            "type": "choice",
                            "choice": "Nike",
                            "probabilities": {"Nike": 0.60, "Zara": 0.40},
                            "confidence": 0.60
                        }
                    }),
                );
            } else {
                respond(
                    req,
                    json!({
                        "size_readable": {"type": "noul", "noul": 0.25},
                        "size_fits": {"type": "noul", "noul": 0.85},
                        "size": {
                            "type": "choice",
                            "choice": "M",
                            "probabilities": {"M": 0.90, "L": 0.10},
                            "confidence": 0.90
                        }
                    }),
                );
            }
        }
    });

    let report = analyze_brand_and_size(
        &client,
        &[tag_photo],
        &["Nike".into(), "Zara".into()],
        &["M".into(), "L".into()],
        &LabelDetectConfig {
            brand_crop_out: Some(brand_crop.clone()),
            size_crop_out: None,
        },
    )
    .unwrap();
    handle.join().unwrap();

    assert!(report.brand.is_none());
    assert!(report.size.is_none());
    assert!(brand_crop.exists(), "crop saved for optional OCR fallback");
    assert!(report.warnings.iter().any(|w| w.contains("Marke")));
    assert!(report.warnings.iter().any(|w| w.contains("Größe")));
}

#[test]
fn no_tags_found_skips_matching_calls_completely() {
    let dir = temp_dir("labels-none-");
    let photo = dir.path().join("front.jpg");
    write_photo(&photo, 500, 500, [80, 90, 60]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = Arc::clone(&calls);

    let handle = thread::spawn(move || {
        while let Ok(Some(req)) = server.recv_timeout(Duration::from_millis(400)) {
            calls_srv.fetch_add(1, Ordering::SeqCst);
            respond(
                req,
                json!({
                    "brand_label_present": {"type": "noul", "noul": 0.08},
                    "brand_label_box": box_ans(0.1, 0.1, 0.5, 0.5),
                    "size_label_present": {"type": "noul", "noul": 0.06},
                    "size_label_box": box_ans(0.1, 0.1, 0.5, 0.5),
                }),
            );
        }
    });

    let report = analyze_brand_and_size(
        &client,
        &[photo],
        &["COS".into()],
        &["M".into()],
        &LabelDetectConfig::default(),
    )
    .unwrap();
    handle.join().unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(report.brand.is_none());
    assert!(report.size.is_none());
    assert_eq!(report.warnings.len(), 2);
}

#[test]
fn bundled_scan_shares_one_call_per_photo_across_brand_size_and_materials() {
    use vinted_draft::labels::{analyze_brand_and_size_with_scan, scan_photos_for_all_labels};
    use vinted_draft::materials::{
        MaterialOption, MaterialOptionsConfig, analyze_materials_with_scan,
    };

    let dir = temp_dir("labels-bundled-");
    let overview = dir.path().join("overview.jpg");
    let tag_photo = dir.path().join("tag.jpg");
    write_photo(&overview, 600, 600, [100, 100, 100]);
    write_photo(&tag_photo, 600, 600, [40, 60, 80]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);
    let scan_calls = Arc::new(AtomicUsize::new(0));
    let scan_calls_srv = Arc::clone(&scan_calls);

    // Expect: 2 scan calls (6 questions each) + 1 brand match + 1 size match + 1 material batch = 5 calls total.
    let handle = thread::spawn(move || {
        for step in 0..5 {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            let q = body["questions"].as_object().unwrap();
            if q.contains_key("material_label_present") {
                assert_eq!(q.len(), 6, "all 6 label questions must be bundled");
                let idx = scan_calls_srv.fetch_add(1, Ordering::SeqCst);
                if idx == 0 {
                    respond(
                        req,
                        json!({
                            "brand_label_present": {"type": "noul", "noul": 0.05},
                            "brand_label_box": box_ans(0.1, 0.1, 0.2, 0.2),
                            "size_label_present": {"type": "noul", "noul": 0.05},
                            "size_label_box": box_ans(0.1, 0.1, 0.2, 0.2),
                            "material_label_present": {"type": "noul", "noul": 0.05},
                            "material_label_box": box_ans(0.1, 0.1, 0.2, 0.2),
                        }),
                    );
                } else {
                    respond(
                        req,
                        json!({
                            "brand_label_present": {"type": "noul", "noul": 0.94},
                            "brand_label_box": box_ans(0.1, 0.1, 0.5, 0.4),
                            "size_label_present": {"type": "noul", "noul": 0.91},
                            "size_label_box": box_ans(0.5, 0.1, 0.9, 0.4),
                            "material_label_present": {"type": "noul", "noul": 0.96},
                            "material_label_box": box_ans(0.1, 0.5, 0.9, 0.9),
                        }),
                    );
                }
            } else if q.contains_key("brand") {
                respond(
                    req,
                    json!({
                        "brand_readable": {"type": "noul", "noul": 0.96},
                        "brand_fits": {"type": "noul", "noul": 0.95},
                        "brand": {
                            "type": "choice",
                            "choice": "COS",
                            "probabilities": {"COS": 0.98, "Zara": 0.02},
                            "confidence": 0.98
                        }
                    }),
                );
            } else if q.contains_key("size") {
                respond(
                    req,
                    json!({
                        "size_readable": {"type": "noul", "noul": 0.95},
                        "size_fits": {"type": "noul", "noul": 0.94},
                        "size": {
                            "type": "choice",
                            "choice": "M",
                            "probabilities": {"M": 0.97, "L": 0.03},
                            "confidence": 0.97
                        }
                    }),
                );
            } else {
                assert_eq!(step, 4);
                respond(
                    req,
                    json!({
                        "label_readable": {"type": "noul", "noul": 0.95},
                        "mat_0": {"type": "noul", "noul": 0.96},
                    }),
                );
            }
        }
    });

    let scan = scan_photos_for_all_labels(&client, &[overview, tag_photo]).unwrap();
    let brand_size = analyze_brand_and_size_with_scan(
        &client,
        &scan,
        &["COS".into(), "Zara".into()],
        &["M".into(), "L".into()],
        &LabelDetectConfig::default(),
    )
    .unwrap();
    let materials = analyze_materials_with_scan(
        &client,
        &scan,
        &[MaterialOption {
            id: "material-44".into(),
            label: "Baumwolle".into(),
            checked: false,
        }],
        &MaterialOptionsConfig::default(),
    )
    .unwrap();
    handle.join().unwrap();

    assert_eq!(scan_calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        brand_size.brand.as_ref().map(|b| b.label.as_str()),
        Some("COS")
    );
    assert_eq!(
        brand_size.size.as_ref().map(|s| s.label.as_str()),
        Some("M")
    );
    assert_eq!(materials.selected.len(), 1);
    assert_eq!(materials.selected[0].label, "Baumwolle");
}

#[test]
fn bundled_scan_warns_on_uncertain_and_multiple_material_labels() {
    use vinted_draft::images::JevPhoto;

    let dir = temp_dir("labels-warnings-");
    let p1 = dir.path().join("p1.jpg");
    let p2 = dir.path().join("p2.jpg");
    let p3 = dir.path().join("p3.jpg");
    write_photo(&p1, 500, 500, [90, 90, 90]);
    write_photo(&p2, 500, 500, [80, 80, 80]);
    write_photo(&p3, 500, 500, [70, 70, 70]);

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = mock_client(&server);
    let handle = thread::spawn(move || {
        for prob in [0.52, 0.88, 0.95] {
            let req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            respond(
                req,
                json!({
                    "brand_label_present": {"type": "noul", "noul": 0.05},
                    "brand_label_box": box_ans(0.1, 0.1, 0.2, 0.2),
                    "size_label_present": {"type": "noul", "noul": 0.05},
                    "size_label_box": box_ans(0.1, 0.1, 0.2, 0.2),
                    "material_label_present": {"type": "noul", "noul": prob},
                    "material_label_box": box_ans(0.1, 0.1, 0.8, 0.8),
                }),
            );
        }
    });

    let overview = JevPhoto::new(&client, &p1).unwrap();
    // As with the four classifier roles, label detection must reuse the encoded
    // first photo, not reopen its file. Other photos must still be read in order.
    std::fs::remove_file(&p1).unwrap();
    let scan = overview.scan_listing_labels(&[p1, p2, p3.clone()]).unwrap();
    handle.join().unwrap();

    assert_eq!(
        scan.material.as_ref().map(|m| &m.photo_path),
        Some(&p3),
        "must pick highest-probability material label photo"
    );
    assert!(
        scan.warnings
            .iter()
            .any(|w| w.contains("Unsichere Material-Etikett-Erkennung") && w.contains("0.52")),
        "missing uncertain material warning: {:?}",
        scan.warnings
    );
    assert!(
        scan.warnings
            .iter()
            .any(|w| w.contains("Mehrere Fotos mit Material-Etikett erkannt (2)")),
        "missing multiple material labels warning: {:?}",
        scan.warnings
    );
}
