use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use vinted_draft::attributes::AttributeBridge;
use vinted_draft::bridge::DomSnapshot;
use vinted_draft::measure::bridge::{
    apply_measurements_to_bridge, extract_measurement_fields, extract_measurement_guide,
    values_from_measure_report,
};
use vinted_draft::measure::{Measurement, MeasurementReport};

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

impl AttributeBridge for FakeBridge {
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
}

fn meas_dom(width_val: Option<&str>, length_val: Option<&str>) -> DomSnapshot {
    let mut fields = vec![json!({
        "data_testid": "title--input",
        "id": "title",
        "name": "title",
        "label": "Titel",
        "placeholder": "Teile Käufern mit"
    })];
    fields.push(json!({
        "data_testid": "measurement-width--input",
        "id": "measurement_width",
        "name": "measurement_width",
        "label": "Maße (empfohlen)",
        "placeholder": "Schulterweite (bspw. 20)",
        "value": width_val,
    }));
    fields.push(json!({
        "data_testid": "measurement-length--input",
        "id": "measurement_length",
        "name": "measurement_length",
        "label": "Länge (bspw. 20)",
        "placeholder": "Länge (bspw. 20)",
        "value": length_val,
    }));
    serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-09T10:50:00Z",
        "buttons": [],
        "fields": Value::Array(fields),
        "overlays": [],
    }))
    .unwrap()
}

#[test]
fn extracts_dynamic_measurement_inputs_with_placeholder_display_names() {
    let dom = meas_dom(None, Some("69"));
    let fields = extract_measurement_fields(&dom);
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].target_id, "measurement-width--input");
    assert_eq!(fields[0].key, "width");
    assert_eq!(fields[0].display_name, "Schulterweite");
    assert_eq!(fields[0].current_value, None);

    assert_eq!(fields[1].target_id, "measurement-length--input");
    assert_eq!(fields[1].key, "length");
    assert_eq!(fields[1].display_name, "Länge");
    assert_eq!(fields[1].current_value.as_deref(), Some("69"));
}

#[test]
fn fills_matching_measurements_verifies_values_and_reports_missing_without_guessing() {
    let mut bridge = FakeBridge::new(vec![
        meas_dom(None, None),       // initial
        meas_dom(None, Some("69")), // after setting length=69
    ]);

    // Report only has Brustweite (not Schulterweite!) + Länge -> must fill Länge=69 and warn about Schulterweite!
    let report = MeasurementReport {
        schema_version: 1,
        image_size: [4000, 3000],
        category: Some("Oberteil".into()),
        subtype: Some("Longsleeve".into()),
        px_per_cm: Some(20.0),
        measurements: vec![
            Measurement {
                label: "Brustweite".into(),
                value_cm: Some(50.0),
                value_px: 1000.0,
                from: [0, 0],
                to: [1000, 0],
            },
            Measurement {
                label: "Länge".into(),
                value_cm: Some(68.7),
                value_px: 1374.0,
                from: [0, 0],
                to: [0, 1374],
            },
        ],
        warnings: vec![],
    };
    let values = values_from_measure_report(&report);

    let applied = apply_measurements_to_bridge(&mut bridge, &values).unwrap();
    assert_eq!(bridge.actions, vec!["text:measurement-length--input=69"]);
    assert_eq!(applied.filled.len(), 1);
    assert_eq!(applied.filled[0].target_id, "measurement-length--input");
    assert_eq!(applied.filled[0].entered_value, "69");
    assert_eq!(applied.missing.len(), 1);
    assert_eq!(applied.missing[0].display_name, "Schulterweite");
    assert!(applied.warnings.iter().any(|w| w.contains("Schulterweite")));
}

#[test]
fn rejected_measurement_does_not_cancel_other_fields() {
    let mut bridge = FakeBridge::new(vec![
        meas_dom(None, None),
        meas_dom(None, None), // width rejected
        meas_dom(None, Some("69")),
    ]);
    let mut values = BTreeMap::new();
    values.insert("Schulterweite".into(), 46.0);

    values.insert("Länge".into(), 69.0);
    let report = apply_measurements_to_bridge(&mut bridge, &values).unwrap();
    assert_eq!(report.missing[0].display_name, "Schulterweite");
    assert_eq!(report.filled[0].entered_value, "69");
}

#[test]
fn never_overwrite_existing_measurements_or_enter_saturated_integers() {
    for invalid in [0.1, f64::MAX, f64::INFINITY, f64::NAN] {
        let mut bridge = FakeBridge::new(vec![meas_dom(Some("34"), None)]);
        let values = BTreeMap::from([("Schulterweite".into(), 46.0), ("Länge".into(), invalid)]);
        let report = apply_measurements_to_bridge(&mut bridge, &values).unwrap();
        assert_eq!(report.missing.len(), 2);
        assert!(bridge.actions.is_empty());
    }
}

#[test]
fn extracts_measurement_guide_instructions_and_modal_images() {
    let modal_dom: DomSnapshot = serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-12T16:45:00Z",
        "open_options": [
            {"text": "Schulterweite: Miss die Weite von Schulternaht zu Schulternaht an der Rückseite des Artikels."},
            {"text": "Länge: Miss deinen Artikel vom oberen Ende des Halsausschnitts bis zum unteren Saum."},
            {"text": "Länge: Miss deinen Artikel vom oberen Ende des Halsausschnitts bis zum unteren Saum."}
        ],
        "modal_images": [
            {"src": "https://static.vinted.com/assets/guide-top.svg", "alt": "Messanleitung"},
            {"src": "https://static.vinted.com/assets/guide-top.svg", "alt": "Messanleitung"}
        ]
    }))
    .unwrap();

    let guide = extract_measurement_guide(&modal_dom);
    assert_eq!(guide.instructions.len(), 2);
    assert!(guide.instructions[0].contains("Schulterweite"));
    assert!(guide.instructions[1].contains("Länge"));
    assert_eq!(guide.images.len(), 1);
    assert_eq!(
        guide.images[0].src,
        "https://static.vinted.com/assets/guide-top.svg"
    );
    assert_eq!(guide.images[0].alt, "Messanleitung");
}
