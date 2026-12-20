use serde_json::{Value, json};
use vinted_draft::bridge::DomSnapshot;
use vinted_draft::category::verify_category_step;
fn menu(rows: Value) -> DomSnapshot {
    serde_json::from_value(json!({"url":"https://www.vinted.de/items/new","title":"Artikel verkaufen","captured_at":"test","buttons":rows,"open_options":[{"text":"Herren"}],"overlays":[{"text":"Herren"}]})).unwrap()
}
#[test]
fn snapshot_log_reports_evidence_without_form_contents() {
    let mut dom =
        menu(json!([{"label":"Seite neu laden", "context_testids":["package-size-widget"]}]));
    dom.fields.push(json!({"value":"PRIVATE DESCRIPTION"}));
    dom.open_options
        .push(json!({"text":"Sorry, etwas ist schiefgelaufen"}));
    let event = vinted_draft::category::snapshot_log(&dom, 42);
    assert_eq!(event["command_id"], 42);
    assert_eq!(event["reload_button_visible"], true);
    assert_eq!(event["generic_error_visible"], true);
    assert_eq!(event["context_testids"], json!(["package-size-widget"]));
    assert!(!event.to_string().contains("PRIVATE DESCRIPTION"));
}
#[test]
fn checks_category_navigation_change() {
    let before = menu(json!([{"id":"catalog-5","label":"Herren"}]));
    assert!(verify_category_step(&before, &before, "Herren").is_err());
    let after = menu(json!([{"id":"catalog-17","label":"Kleidung"}]));
    assert!(verify_category_step(&before, &after, "Herren").is_ok());
}
#[test]
fn radio_leaf_is_confirmed_by_trigger_but_error_takes_precedence() {
    let mut before = menu(json!([]));
    before
        .fields
        .push(json!({"role":"radio","id":"catalog-1810","label":"Langärmelige T-Shirts"}));
    before.open_options = vec![json!({"text":"Langärmelige T-Shirts"})];
    let mut after = menu(
        json!([{"data_testid":"catalog-select-dropdown-input","label":"Langärmelige T-Shirts"}]),
    );
    assert!(verify_category_step(&before, &after, "Langärmelige T-Shirts").is_ok());
    after.buttons.push(json!({"label":"Seite neu laden"}));
    assert!(
        verify_category_step(&before, &after, "Langärmelige T-Shirts")
            .unwrap_err()
            .contains("Vinted")
    );
}
