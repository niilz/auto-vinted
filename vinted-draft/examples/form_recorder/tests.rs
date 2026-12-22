use super::*;
#[path = "../../tests/common/mod.rs"]
mod common;
use common::QueueBridge;

fn form(buttons: Value, fields: Value) -> DomSnapshot {
    serde_json::from_value(json!({
        "url":"https://www.vinted.de/items/new#private-ticket", "title":"private-title",
        "captured_at":"2026-01-01T00:00:00Z", "buttons":buttons, "fields":fields
    }))
    .unwrap()
}

fn record(bridge: &mut dyn WorkflowBridge, path: &[String]) -> Result<Value, Error> {
    capture(bridge, path, false)
}

fn initial() -> DomSnapshot {
    form(json!([{"data_testid":CATALOG}]), json!([]))
}

fn menu(buttons: Value, fields: Value) -> DomSnapshot {
    let mut dom = form(buttons, fields);
    dom.overlays.push(json!({"text":"private-overlay"}));
    dom.open_options = dom
        .buttons
        .iter()
        .chain(&dom.fields)
        .map(|b| json!({"text":b["label"]}))
        .collect();
    dom
}

fn root() -> DomSnapshot {
    menu(
        json!([{"id":"catalog-12","label":"Schuhe"}, {"id":"catalog-23","label":"Hosen"}]),
        json!([]),
    )
}

fn leaves() -> DomSnapshot {
    menu(
        json!([]),
        json!([{"id":"catalog-34","role":"radio","label":"Boots"}]),
    )
}

fn selected(trigger: &str) -> DomSnapshot {
    form(
        json!([{"data_testid":CATALOG,"label":"Boots"},{"data_testid":trigger},
        {"data_testid":"category-future-input","label":"Neu"},{"data_testid":"publish"}]),
        json!([{"data_testid":"measurement-sole--input","placeholder":"Sohlenlänge (bspw. 20)"},
            {"id":"private","value":"private-value"}]),
    )
}

#[test]
fn records_only_the_observed_path_and_refetches_controls_after_escape() {
    let mut b = QueueBridge::new(vec![
        initial(),
        root(),
        leaves(),
        selected(MATERIAL_TRIGGER_TESTID),
        menu(
            json!([]),
            json!([{"role":"checkbox","id":"material-5","label":"Leder"}]),
        ),
        selected(COLOR_TRIGGER_TESTID),
        menu(
            json!([]),
            json!([{"role":"checkbox","data_testid":"filter-grid-option-1","label":"Blau"}]),
        ),
        selected(COLOR_TRIGGER_TESTID),
    ]);
    let result = record(&mut b, &["Schuhe".into(), "Boots".into()]).unwrap();
    assert_eq!(
        b.actions,
        [
            "click:catalog-select-dropdown-input",
            "click:catalog-12",
            "click:catalog-34",
            "click:category-material-multi-list-input",
            "key:Escape",
            "click:color-select-dropdown-input",
            "key:Escape"
        ]
    );
    assert_eq!(result["categories"][0]["options"][1]["label"], "Hosen");
    assert_eq!(result["categories"][1]["parent"], json!(["Schuhe"]));
    assert_eq!(
        result["selected"]["measurements"][0]["label"],
        "Sohlenlänge"
    );
    assert_eq!(result["menus"][0]["options"], json!(["Leder"]));
    assert_eq!(result["menus"][1]["options"], json!(["Blau"]));
    assert!(result.to_string().contains("category-future-input"));
    assert!(!result.to_string().contains("private"));
}

#[test]
fn waits_for_empty_menus_without_repeating_clicks() {
    let loading = menu(json!([]), json!([]));
    let mut b = QueueBridge::new(vec![
        initial(),
        loading.clone(),
        root(),
        loading,
        leaves(),
        initial(),
    ]);
    capture(&mut b, &["Schuhe".into()], true).unwrap();
    assert_eq!(b.clicks, [CATALOG, "catalog-12"]);
}

#[test]
fn submenu_only_never_selects_a_leaf() {
    let mut b = QueueBridge::new(vec![initial(), root(), leaves(), initial()]);
    let snapshot = capture(&mut b, &["Schuhe".into()], true).unwrap();
    assert_eq!(snapshot["kind"], "category-menu");
    assert_eq!(snapshot["categories"][1]["parent"], json!(["Schuhe"]));
    assert_eq!(snapshot["categories"][1]["options"][0]["label"], "Boots");
    assert_eq!(
        b.actions,
        [
            "click:catalog-select-dropdown-input",
            "click:catalog-12",
            "key:Escape"
        ]
    );
    let mut b = QueueBridge::new(vec![initial(), root(), leaves()]);
    assert!(capture(&mut b, &["Schuhe".into(), "Boots".into()], true).is_err());
    assert!(!b.clicks.iter().any(|id| id == "catalog-34"));
}

#[test]
fn never_uses_a_partial_path_or_probes_another_leaf() {
    for path in [
        vec!["Schuhe".into()],
        vec!["Hüte".into()],
        vec!["Schuhe".into(), "Boots".into(), "Extra".into()],
    ] {
        let mut b = QueueBridge::new(vec![initial(), root(), leaves()]);
        assert!(record(&mut b, &path).is_err());
        assert!(!b.clicks.iter().any(|id| id == "catalog-34"));
    }
}

#[test]
fn no_action_on_occupied_form_or_warning() {
    for bad in [
        form(
            json!([]),
            json!([{"data_testid":"title--input","value":"privat"}]),
        ),
        form(json!([{"label":"Seite neu laden"}]), json!([])),
        root(),
    ] {
        let mut b = QueueBridge::new(vec![bad]);
        assert!(record(&mut b, &["Schuhe".into()]).is_err());
        assert!(b.actions.is_empty());
    }
}

#[test]
fn inline_options_are_not_evidence_of_an_open_menu() {
    let mut b = QueueBridge::new(vec![
        initial(),
        root(),
        leaves(),
        selected(COLOR_TRIGGER_TESTID),
        form(
            json!([]),
            json!([{"role":"checkbox","data_testid":"filter-grid-option-1","label":"Blau"}]),
        ),
    ]);
    assert!(record(&mut b, &["Schuhe".into(), "Boots".into()]).is_err());
    assert!(b.keys.is_empty());
}

#[test]
fn different_category_can_have_no_measurement_fields() {
    let mut b = QueueBridge::new(vec![
        initial(),
        root(),
        menu(
            json!([]),
            json!([{"id":"catalog-45","role":"radio","label":"Jeans"}]),
        ),
        form(
            json!([{"data_testid":CATALOG,"label":"Jeans"},{"data_testid":SIZE_TRIGGER_TESTID}]),
            json!([]),
        ),
        menu(
            json!([]),
            json!([{"role":"checkbox","data_testid":"size-group-7-grid-option-2","label":"W32"}]),
        ),
        form(json!([{"data_testid":CATALOG,"label":"Jeans"}]), json!([])),
    ]);
    let result = record(&mut b, &["Hosen".into(), "Jeans".into()]).unwrap();
    assert_eq!(result["selected"]["measurements"], json!([]));
    assert_eq!(result["menus"][0]["options"], json!(["W32"]));
    assert_eq!(b.clicks[1], "catalog-23");
}

#[test]
fn stops_on_unconfirmed_leaf_and_unrelated_dialog() {
    for last in [initial(), selected(COLOR_TRIGGER_TESTID)] {
        let mut b = QueueBridge::new(vec![
            initial(),
            root(),
            leaves(),
            last,
            menu(json!([]), json!([])),
        ]);
        assert!(record(&mut b, &["Schuhe".into(), "Boots".into()]).is_err());
        assert!(b.keys.is_empty());
        assert_eq!(b.clicks.iter().filter(|s| *s == "catalog-34").count(), 1);
    }
}
