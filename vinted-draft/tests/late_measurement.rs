use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
};
use vinted_draft::bridge::DomSnapshot;
use vinted_draft::category_tree::{CategoryChooser, CategoryOption, ChoicePick};
use vinted_draft::measure::bridge::MeasurementField;
use vinted_draft::measure::provider::{MeasurementProvider, ProvidedMeasurements};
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
