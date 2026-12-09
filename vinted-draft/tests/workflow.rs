use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
};
use vinted_draft::bridge::DomSnapshot;
use vinted_draft::workflow::{
    WorkflowBridge, extract_package_sizes, extract_uploaded_photo_count, save_draft_on_bridge,
    select_package_size_on_bridge, upload_photos_to_bridge,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

struct FakeWorkflowBridge {
    states: VecDeque<DomSnapshot>,
    actions: Vec<String>,
}

impl FakeWorkflowBridge {
    fn new(states: Vec<DomSnapshot>) -> Self {
        Self {
            states: states.into(),
            actions: Vec::new(),
        }
    }
}

impl WorkflowBridge for FakeWorkflowBridge {
    fn inspect(&mut self, _note: &str) -> Result<DomSnapshot, Error> {
        self.states
            .pop_front()
            .ok_or_else(|| "Keine weiteren FakeWorkflowBridge-Snapshots".into())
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

    fn attach_photo(&mut self, path: &Path) -> Result<DomSnapshot, Error> {
        self.actions.push(format!(
            "photo:{}",
            path.file_name().unwrap().to_string_lossy()
        ));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Foto-Upload".into())
    }
}

fn snap_with_buttons(url: &str, buttons: Value) -> DomSnapshot {
    serde_json::from_value(json!({
        "url": url,
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-09T11:00:00Z",
        "buttons": buttons,
        "fields": [],
        "overlays": [],
    }))
    .unwrap()
}

#[test]
fn extracts_uploaded_photo_count_and_package_size_cells_from_live_dom() {
    let dom = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([
            {"data_testid": "media-select-grid-delete-button-0", "label": "Ausgewähltes Foto entfernen"},
            {"data_testid": "media-select-grid-delete-button-1", "label": "Ausgewähltes Foto entfernen"},
            {"data_testid": "2-package-size--cell", "id": "package-size-2", "label": "MittelFür Artikel, die in einen Schuhkarton passen."},
            {"data_testid": "3-package-size--cell", "id": "package-size-3", "label": "GroßFür Artikel, die in einen Umzugskarton passen."}
        ]),
    );

    assert_eq!(extract_uploaded_photo_count(&dom), 2);
    let pkgs = extract_package_sizes(&dom);
    assert_eq!(pkgs.len(), 2);
    assert_eq!(pkgs[0].target_id, "2-package-size--cell");
    assert_eq!(pkgs[0].label, "Mittel");
    assert_eq!(pkgs[1].target_id, "3-package-size--cell");
    assert_eq!(pkgs[1].label, "Groß");
}

#[test]
fn upload_photos_verifies_thumbnail_count_increments_and_fails_if_missing() {
    let empty = snap_with_buttons("https://www.vinted.de/items/new", json!([]));
    let one = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([{"data_testid": "media-select-grid-delete-button-0", "label": "Entfernen"}]),
    );
    let two = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([
            {"data_testid": "media-select-grid-delete-button-0", "label": "Entfernen"},
            {"data_testid": "media-select-grid-delete-button-1", "label": "Entfernen"}
        ]),
    );

    let mut bridge = FakeWorkflowBridge::new(vec![empty, one.clone(), two]);
    let count = upload_photos_to_bridge(
        &mut bridge,
        &[PathBuf::from("a.jpg"), PathBuf::from("b.jpg")],
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(bridge.actions, vec!["photo:a.jpg", "photo:b.jpg"]);

    // If Vinted did not accept the photo (count stayed at 1), must fail explicitly.
    let mut stuck = FakeWorkflowBridge::new(vec![one.clone(), one]);
    let err = upload_photos_to_bridge(&mut stuck, &[PathBuf::from("bad.jpg")]).unwrap_err();
    assert!(err.to_string().contains("bad.jpg"));
}

#[test]
fn selects_package_size_and_saves_draft_without_ever_touching_publish() {
    let before = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([
            {"data_testid": "2-package-size--cell", "label": "MittelFür Artikel, die in einen Schuhkarton passen."},
            {"data_testid": "upload-form-save-draft-button", "label": "Entwurf speichern"},
            {"data_testid": "upload-form-save-button", "label": "Hochladen"}
        ]),
    );
    let after_pkg = before.clone();
    let after_draft = snap_with_buttons("https://www.vinted.de/member/12345", json!([]));

    let mut bridge = FakeWorkflowBridge::new(vec![before.clone(), after_pkg, before, after_draft]);
    let chosen = select_package_size_on_bridge(&mut bridge, "Mittel").unwrap();
    assert_eq!(chosen, "Mittel");

    save_draft_on_bridge(&mut bridge).unwrap();
    assert_eq!(
        bridge.actions,
        vec![
            "click:2-package-size--cell",
            "click:upload-form-save-draft-button"
        ]
    );
    assert!(
        !bridge
            .actions
            .iter()
            .any(|a| a.contains("upload-form-save-button"))
    );
    let _unused: BTreeMap<String, f64> = BTreeMap::new();
}
