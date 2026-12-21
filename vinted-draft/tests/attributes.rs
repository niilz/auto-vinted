mod common;

use common::QueueBridge;
use image::{Rgb, RgbImage};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use typesafe::{Client, RetryPolicy};
use vinted_draft::attributes::{
    AttributeRequest, ColorChooser, ColorPick, ConditionChooser, ConditionPick, DomOption,
    JevColorChooser, JevConditionChooser, apply_attributes_to_bridge, extract_brand_options,
    extract_color_options, extract_condition_options, extract_size_options,
};
use vinted_draft::bridge::DomSnapshot;

type Error = Box<dyn std::error::Error + Send + Sync>;

struct FakeColorChooser(Vec<ColorPick>);

impl ColorChooser for FakeColorChooser {
    fn choose_colors(&mut self, _options: &[DomOption]) -> Result<Vec<ColorPick>, Error> {
        Ok(self.0.clone())
    }
}

struct FakeConditionChooser(Option<ConditionPick>);

impl ConditionChooser for FakeConditionChooser {
    fn choose_condition(&mut self, _options: &[DomOption]) -> Result<Option<ConditionPick>, Error> {
        Ok(self.0.clone())
    }
}

fn dom(buttons: Value, fields: Value, overlays: Value) -> DomSnapshot {
    serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-09T09:55:00Z",
        "buttons": buttons,
        "fields": fields,
        "overlays": overlays,
    }))
    .unwrap()
}

#[test]
fn extracts_color_condition_size_and_brand_controls_from_live_dom_shapes() {
    let color_dom = dom(
        json!([]),
        json!([
            {"role": "checkbox", "data_testid": "filter-grid-option-16", "label": "Khaki", "checked": "false"},
            {"role": "checkbox", "data_testid": "filter-grid-option-10", "label": "Grün", "checked": "true"},
            {"role": "checkbox", "data_testid": "material-44", "label": "Baumwolle", "checked": "false"}
        ]),
        json!([{"text": "Khaki Grün"}]),
    );
    let colors = extract_color_options(&color_dom);
    assert_eq!(colors.len(), 2);
    assert_eq!(colors[0].target_id, "filter-grid-option-16");
    assert_eq!(colors[0].label, "Khaki");
    assert!(!colors[0].checked);
    assert!(colors[1].checked);

    let cond_dom = dom(
        json!([]),
        json!([
            {"role": "radio", "id": "condition-2", "data_testid": "condition-2", "label": "Sehr gut"},
            {"role": "radio", "id": "condition-3", "data_testid": "condition-3", "label": "Gut"}
        ]),
        json!([{"text": "Sehr gut Gut"}]),
    );
    let conds = extract_condition_options(&cond_dom);
    assert_eq!(conds.len(), 2);
    assert_eq!(conds[0].target_id, "condition-2");

    let size_dom = dom(
        json!([]),
        json!([
            {"role": "checkbox", "data_testid": "size-group-14-grid-option-208", "label": "M", "checked": "false"},
            {"role": "checkbox", "data_testid": "size-group-14-grid-option-209", "label": "L", "checked": "false"}
        ]),
        json!([{"text": "M L"}]),
    );
    let sizes = extract_size_options(&size_dom);
    assert_eq!(sizes.len(), 2);
    assert_eq!(sizes[0].target_id, "size-group-14-grid-option-208");

    let brand_dom = dom(
        json!([]),
        json!([
            {"id": "brand-search-input", "data_testid": "brand-search--input", "label": "Marke suchen"},
            {"role": "radio", "id": "brand-55", "label": "COS"}
        ]),
        json!([{"text": "COS"}]),
    );
    let brands = extract_brand_options(&brand_dom);
    assert_eq!(brands.len(), 1);
    assert_eq!(brands[0].target_id, "brand-55");
    assert_eq!(brands[0].label, "COS");
}

#[test]
fn applies_brand_size_condition_and_colors_with_verification_and_leaves_omitted_fields_open() {
    let closed_start = dom(
        json!([
            {"data_testid": "brand-select-dropdown-input", "label": "Wähle eine Marke"},
            {"data_testid": "category-size-single-grid-input", "label": "Wähle eine Größe"},
            {"data_testid": "category-condition-single-list-input", "label": "Wähle einen Zustand"},
            {"data_testid": "color-select-dropdown-input", "label": "Wähle bis zu 2 Farben"}
        ]),
        json!([]),
        json!([]),
    );
    let brand_open = dom(
        json!([{"data_testid": "brand-select-dropdown-input", "label": "Wähle eine Marke"}]),
        json!([{"id": "brand-search-input", "data_testid": "brand-search--input", "label": "Marke suchen"}]),
        json!([{"text": "Marke suchen"}]),
    );
    let brand_filtered = dom(
        json!([{"data_testid": "brand-select-dropdown-input", "label": "Wähle eine Marke"}]),
        json!([
            {"id": "brand-search-input", "data_testid": "brand-search--input", "label": "Marke suchen"},
            {"role": "radio", "id": "brand-55", "label": "COS"}
        ]),
        json!([{"text": "COS"}]),
    );
    let brand_done = dom(
        json!([{"data_testid": "brand-select-dropdown-input", "label": "COS"}]),
        json!([]),
        json!([]),
    );
    let color_open = dom(
        json!([{"data_testid": "color-select-dropdown-input", "label": "Wähle bis zu 2 Farben"}]),
        json!([
            {"role": "checkbox", "data_testid": "filter-grid-option-16", "label": "Khaki", "checked": "false"},
            {"role": "checkbox", "data_testid": "filter-grid-option-10", "label": "Grün", "checked": "false"}
        ]),
        json!([{"text": "Khaki Grün"}]),
    );
    let color_checked = dom(
        json!([{"data_testid": "color-select-dropdown-input", "label": "Khaki"}]),
        json!([
            {"role": "checkbox", "data_testid": "filter-grid-option-16", "label": "Khaki", "checked": "true"},
            {"role": "checkbox", "data_testid": "filter-grid-option-10", "label": "Grün", "checked": "false"}
        ]),
        json!([{"text": "Khaki Grün"}]),
    );
    let color_closed = dom(
        json!([{"data_testid": "color-select-dropdown-input", "label": "Khaki"}]),
        json!([]),
        json!([]),
    );

    let mut bridge = QueueBridge::new(vec![
        closed_start,
        brand_open,
        brand_filtered,
        brand_done,
        color_open.clone(),
        color_open,
        color_checked,
        color_closed,
    ]);
    let mut chooser = FakeColorChooser(vec![ColorPick {
        target_id: "filter-grid-option-16".into(),
        label: "Khaki".into(),
        probability: 0.94,
    }]);

    // Size and condition intentionally omitted -> must stay open and appear in `skipped`.
    let report = apply_attributes_to_bridge(
        &mut bridge,
        Some(&mut chooser),
        None,
        &AttributeRequest {
            brand: Some("COS".into()),
            size: None,
            condition: None,
        },
    )
    .unwrap();

    assert_eq!(report.brand.as_deref(), Some("COS"));
    assert_eq!(report.colors, vec!["Khaki"]);
    assert!(report.size.is_none());
    assert!(report.condition.is_none());
    assert!(report.skipped.iter().any(|s| s.contains("Größe")));
    assert!(report.skipped.iter().any(|s| s.contains("Zustand")));
    assert_eq!(
        bridge.actions,
        vec![
            "click:brand-select-dropdown-input",
            "text:brand-search--input=COS",
            "click:brand-55",
            "click:color-select-dropdown-input",
            "click:filter-grid-option-16",
            "key:Escape",
        ]
    );
}

#[test]
fn jev_only_asks_for_a_second_color_after_positive_listing_relevance() {
    for (relevance, expected) in [(0.699, 1), (0.70, 2)] {
        check_secondary_color(relevance, expected);
    }
}

fn check_secondary_color(relevance: f64, expected: usize) {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("attr-jev-color-")
        .tempdir_in(base)
        .unwrap();
    let photo = dir.path().join("olive.jpg");
    RgbImage::from_fn(400, 400, |_, _| Rgb([85, 100, 60]))
        .save(&photo)
        .unwrap();

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("offline-only")
        .retry(RetryPolicy::none())
        .build_blocking()
        .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = Arc::clone(&calls);

    let handle = thread::spawn(move || {
        let mut req = server
            .recv_timeout(Duration::from_secs(8))
            .unwrap()
            .expect("missing SDK request");
        calls_srv.fetch_add(1, Ordering::SeqCst);
        let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
        let q = &body["questions"];
        assert_eq!(q["fits"]["type"], "noul");
        assert_eq!(q["primary_color"]["type"], "choice");
        assert_eq!(q["has_secondary_color"]["type"], "noul");
        let secondary = q["has_secondary_color"].to_string();
        assert!(secondary.contains("worth listing") && secondary.contains("logos"));
        assert!(q.get("secondary_color").is_none());
        let resp = json!({
            "model": "jev-1.14.0",
            "usage": {"input_tokens": 20, "output_tokens": 10},
            "answers": {
                "fits": {"type": "noul", "noul": 0.96},
                "primary_color": {
                    "type": "choice",
                    "choice": "Khaki",
                    "probabilities": {"Khaki": 0.88, "Grün": 0.10, "Schwarz": 0.02},
                    "confidence": 0.88
                },
                "has_secondary_color": {"type": "noul", "noul": relevance}
            }
        })
        .to_string();
        let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
        req.respond(tiny_http::Response::from_string(resp).with_header(header.clone()))
            .unwrap();
        if expected == 2 {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .unwrap();
            calls_srv.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            assert_eq!(body["questions"]["secondary_color"]["type"], "choice");
            let resp = json!({"model":"jev-1.14.0", "usage":{"input_tokens":20,"output_tokens":10},
                "answers":{"secondary_color":{"type":"choice","choice":"Schwarz","confidence":0.91,
                "probabilities":{"Schwarz":0.91,"Grün":0.09}}}});
            req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(header))
                .unwrap();
        }
    });

    let mut chooser = JevColorChooser::new(&client, &photo).unwrap();
    let opts = vec![
        DomOption {
            target_id: "filter-grid-option-16".into(),
            label: "Khaki".into(),
            checked: false,
        },
        DomOption {
            target_id: "filter-grid-option-10".into(),
            label: "Grün".into(),
            checked: false,
        },
        DomOption {
            target_id: "filter-grid-option-1".into(),
            label: "Schwarz".into(),
            checked: false,
        },
    ];

    let picks = chooser.choose_colors(&opts).unwrap();
    handle.join().unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), expected);
    assert_eq!(picks.len(), expected);
    if expected == 2 {
        assert_eq!(picks[1].label, "Schwarz");
    }
    assert_eq!(picks[0].target_id, "filter-grid-option-16");
    assert_eq!(picks[0].label, "Khaki");
}

#[test]
fn applies_condition_chooser_with_auto_reopen_after_focus_loss() {
    let closed_start = dom(
        json!([
            {"data_testid": "category-condition-single-list-input", "label": "Wähle einen Zustand"}
        ]),
        json!([]),
        json!([]),
    );
    let cond_open = dom(
        json!([
            {"data_testid": "category-condition-single-list-input", "label": "Wähle einen Zustand"}
        ]),
        json!([
            {"role": "radio", "id": "condition-6", "label": "Neu, mit Etikett"},
            {"role": "radio", "id": "condition-2", "label": "Sehr gut"}
        ]),
        json!([{"text": "Neu, mit Etikett Sehr gut"}]),
    );
    let cond_selected = dom(
        json!([
            {"data_testid": "category-condition-single-list-input", "label": "Sehr gut"}
        ]),
        json!([]),
        json!([]),
    );

    // Simulate Radix popover auto-closing during Jev call, then reopening cleanly.
    let mut bridge = QueueBridge::new(vec![
        closed_start.clone(),
        cond_open.clone(),
        closed_start,
        cond_open,
        cond_selected,
    ]);
    let mut cond_chooser = FakeConditionChooser(Some(ConditionPick {
        target_id: "condition-2".into(),
        label: "Sehr gut".into(),
        probability: 0.91,
    }));

    let report = apply_attributes_to_bridge(
        &mut bridge,
        None,
        Some(&mut cond_chooser),
        &AttributeRequest::default(),
    )
    .unwrap();

    assert_eq!(report.condition.as_deref(), Some("Sehr gut"));
    assert_eq!(
        bridge.actions,
        vec![
            "click:category-condition-single-list-input",
            "click:category-condition-single-list-input",
            "click:condition-2",
        ]
    );
}

#[test]
fn jev_condition_chooser_selects_visible_condition_in_one_bundled_call() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("attr-jev-cond-")
        .tempdir_in(base)
        .unwrap();
    let photo = dir.path().join("shirt.jpg");
    RgbImage::from_fn(400, 400, |_, _| Rgb([60, 80, 60]))
        .save(&photo)
        .unwrap();

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("offline-only")
        .retry(RetryPolicy::none())
        .build_blocking()
        .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = Arc::clone(&calls);

    let handle = thread::spawn(move || {
        let mut req = server
            .recv_timeout(Duration::from_secs(8))
            .unwrap()
            .expect("missing SDK request");
        calls_srv.fetch_add(1, Ordering::SeqCst);
        let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
        assert_eq!(body["questions"]["fits"]["type"], "noul");
        assert_eq!(body["questions"]["condition"]["type"], "choice");
        let resp = json!({
            "model": "jev-1.14.0",
            "usage": {"input_tokens": 20, "output_tokens": 10},
            "answers": {
                "fits": {"type": "noul", "noul": 0.90},
                "condition": {
                    "type": "choice",
                    "choice": "Sehr gut",
                    "probabilities": {"Neu, mit Etikett": 0.03, "Sehr gut": 0.89, "Gut": 0.08},
                    "confidence": 0.89
                }
            }
        })
        .to_string();
        let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
        req.respond(tiny_http::Response::from_string(resp).with_header(header))
            .unwrap();
    });

    let mut chooser = JevConditionChooser::new(&client, &photo).unwrap();
    let opts = vec![
        DomOption {
            target_id: "condition-6".into(),
            label: "Neu, mit Etikett".into(),
            checked: false,
        },
        DomOption {
            target_id: "condition-2".into(),
            label: "Sehr gut".into(),
            checked: false,
        },
        DomOption {
            target_id: "condition-3".into(),
            label: "Gut".into(),
            checked: false,
        },
    ];

    let pick = chooser.choose_condition(&opts).unwrap().unwrap();
    handle.join().unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(pick.target_id, "condition-2");
    assert_eq!(pick.label, "Sehr gut");
}
