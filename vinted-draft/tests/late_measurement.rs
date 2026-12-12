use image::{Rgb, RgbImage};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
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
use vinted_draft::category_tree::{CategoryChooser, CategoryOption, ChoicePick};
use vinted_draft::measure::bridge::MeasurementField;
use vinted_draft::measure::provider::{
    JevMeasurementProvider, MeasurementProvider, ProvidedMeasurements,
};
use vinted_draft::workflow::{
    DraftWorkflowRequest, WorkflowBridge, WorkflowHooks, run_draft_workflow,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

struct FakeBridge {
    states: VecDeque<DomSnapshot>,
    actions: Vec<String>,
}

impl FakeBridge {
    fn new(states: Vec<DomSnapshot>) -> Self {
        Self {
            states: states.into(),
            actions: Vec::new(),
        }
    }
}

impl WorkflowBridge for FakeBridge {
    fn inspect(&mut self, _note: &str) -> Result<DomSnapshot, Error> {
        self.states
            .pop_front()
            .ok_or_else(|| "Keine weiteren FakeBridge-Snapshots".into())
    }

    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.actions.push(format!("click:{target}"));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Klick".into())
    }

    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error> {
        self.actions.push(format!("text:{target}={value}"));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Texteingabe".into())
    }

    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.actions.push(format!("key:{key}"));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Taste".into())
    }

    fn attach_photo(&mut self, _path: &Path) -> Result<DomSnapshot, Error> {
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Foto".into())
    }
}

struct FakeCatChooser;

impl CategoryChooser for FakeCatChooser {
    fn choose(
        &mut self,
        _path: &[String],
        _options: &[CategoryOption],
    ) -> Result<Option<ChoicePick>, Error> {
        Ok(Some(ChoicePick {
            label: "Langärmelige T-Shirts".into(),
            fits_probability: 0.95,
            choice_probability: 0.96,
        }))
    }
}

struct RecordingMeasureProvider {
    seen_fields: Vec<String>,
}

impl MeasurementProvider for RecordingMeasureProvider {
    fn measure_required(
        &mut self,
        required_fields: &[MeasurementField],
    ) -> Result<ProvidedMeasurements, Error> {
        self.seen_fields = required_fields
            .iter()
            .map(|f| f.display_name.clone())
            .collect();
        let mut values = BTreeMap::new();
        values.insert("Schulterweite".into(), 46.0);
        values.insert("Länge".into(), 69.0);
        Ok(ProvidedMeasurements {
            values_cm: values,
            warnings: Vec::new(),
        })
    }
}

fn dom(buttons: Value, fields: Value, open_options: Value, overlays: Value) -> DomSnapshot {
    serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-09T11:12:00Z",
        "buttons": buttons,
        "fields": fields,
        "open_options": open_options,
        "overlays": overlays,
    }))
    .unwrap()
}

fn post_cat_dom(width_val: Option<&str>, length_val: Option<&str>) -> DomSnapshot {
    dom(
        json!([{"data_testid": "catalog-select-dropdown-input", "label": "Langärmelige T-Shirts"}]),
        json!([
            {
                "data_testid": "measurement-width--input",
                "placeholder": "Schulterweite (bspw. 20)",
                "label": "Maße (empfohlen)",
                "value": width_val
            },
            {
                "data_testid": "measurement-length--input",
                "placeholder": "Länge (bspw. 20)",
                "label": "Länge (bspw. 20)",
                "value": length_val
            }
        ]),
        json!([]),
        json!([]),
    )
}

#[test]
fn workflow_measures_only_after_category_reveals_required_dom_fields() {
    let level_0 = dom(
        json!([{"id": "catalog-5", "label": "Herren"}]),
        json!([]),
        json!([{"text": "Herren"}]),
        json!([{"text": "Herren"}]),
    );
    let level_1_leaf = dom(
        json!([]),
        json!([{"role": "radio", "id": "catalog-1810", "label": "Langärmelige T-Shirts"}]),
        json!([{"text": "Langärmelige T-Shirts"}]),
        json!([{"text": "Langärmelige T-Shirts"}]),
    );

    let mut bridge = FakeBridge::new(vec![
        level_0,
        level_1_leaf,
        post_cat_dom(None, None),             // confirmed category leaf
        post_cat_dom(None, None),             // discover measurement fields before provider call
        post_cat_dom(None, None),             // apply_measurements initial inspect
        post_cat_dom(Some("46"), None),       // after setting Schulterweite=46
        post_cat_dom(Some("46"), Some("69")), // after setting Länge=69
    ]);
    let mut cat_chooser = FakeCatChooser;
    let mut provider = RecordingMeasureProvider {
        seen_fields: Vec::new(),
    };
    type NoMatFn = fn(
        &[vinted_draft::materials::MaterialOption],
    ) -> Result<vinted_draft::materials::MaterialAnalysis, Error>;

    let report = run_draft_workflow::<NoMatFn>(
        &mut bridge,
        WorkflowHooks {
            category_chooser: Some(&mut cat_chooser),
            measurement_provider: Some(&mut provider),
            ..WorkflowHooks::default()
        },
        None,
        &DraftWorkflowRequest {
            root_category: "Herren".into(),
            ..DraftWorkflowRequest::default()
        },
    )
    .unwrap();

    // Provider was called ONLY with the dynamic fields discovered AFTER category selection.
    assert_eq!(provider.seen_fields, vec!["Schulterweite", "Länge"]);
    let meas = report.measurements.unwrap();
    assert_eq!(meas.filled.len(), 2);
    assert_eq!(meas.filled[0].entered_value, "46");
    assert_eq!(meas.filled[1].entered_value, "69");
    assert_eq!(
        bridge.actions,
        vec![
            "click:catalog-5",
            "click:catalog-1810",
            "text:measurement-width--input=46",
            "text:measurement-length--input=69",
        ]
    );
}

#[test]
fn jev_measurement_provider_bundles_all_required_fields_in_one_call_and_renders_overlay() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("late-meas-jev-")
        .tempdir_in(base)
        .unwrap();
    let photo = dir.path().join("overview.jpg");
    let overlay = dir.path().join("overlay.png");
    RgbImage::from_fn(1000, 1000, |_, _| Rgb([70, 90, 60]))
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
        let q = body["questions"].as_object().unwrap();
        assert!(q.contains_key("width_visible"));
        assert!(q.contains_key("width_span"));
        assert!(q.contains_key("length_visible"));
        assert!(q.contains_key("length_span"));

        let resp = json!({
            "model": "jev-1.14.0",
            "usage": {"input_tokens": 20, "output_tokens": 10},
            "answers": {
                "width_visible": {"type": "noul", "noul": 0.91},
                "width_span": {"type": "box", "confidence": 0.9, "box": {"left": 0.25, "top": 0.20, "right": 0.71, "bottom": 0.35}},
                "length_visible": {"type": "noul", "noul": 0.95},
                "length_span": {"type": "box", "confidence": 0.9, "box": {"left": 0.30, "top": 0.15, "right": 0.70, "bottom": 0.84}},
            }
        })
        .to_string();
        let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
        req.respond(tiny_http::Response::from_string(resp).with_header(header))
            .unwrap();
    });

    let mut provider =
        JevMeasurementProvider::new(&client, &photo, 10.0, Some(overlay.clone())).unwrap();
    let required = vec![
        MeasurementField {
            target_id: "measurement-width--input".into(),
            key: "width".into(),
            display_name: "Schulterweite".into(),
            current_value: None,
        },
        MeasurementField {
            target_id: "measurement-length--input".into(),
            key: "length".into(),
            display_name: "Länge".into(),
            current_value: None,
        },
    ];

    let provided = provider.measure_required(&required).unwrap();
    handle.join().unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!((provided.values_cm["Schulterweite"] - 46.0).abs() < 0.5);
    assert!((provided.values_cm["Länge"] - 69.0).abs() < 0.5);
    assert!(
        overlay.exists(),
        "verification overlay PNG should be written"
    );
}
