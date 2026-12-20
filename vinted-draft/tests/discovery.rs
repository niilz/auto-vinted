use serde_json::json;
use vinted_draft::{bridge::DomSnapshot, workflow::discover_fields};

#[test]
fn discovers_new_controls_and_distinguishes_unknown_from_optional() {
    let mut dom:DomSnapshot=serde_json::from_value(json!({"url":"https://www.vinted.de/items/new","captured_at":"now","title":"Vinted","fields":[
 {"handle":"vd-1","tag":"select","label":"Schnitt","required":true,"options":["Gerade","Weit"]},
 {"id":"unused","disabled":true}, {"input_type":"file","id":"photos"},
 {"id":"new-field","value":"foo","invalid":true},
 {"id":"optional","required":false},
 {"id":"bool","input_type":"checkbox","value":"on","checked":false,"required":true},
 {"id":"radio-a","name":"fit","input_type":"radio","checked":false,"required":true},
 {"id":"radio-b","name":"fit","input_type":"radio","checked":true}
 ]})).unwrap();
    let open = discover_fields(&dom);
    assert_eq!(open.len(), 4);
    assert_eq!(open[0].target, "vd-1");
    assert_eq!(open[0].options, ["Gerade", "Weit"]);
    assert_eq!(open[0].required, Some(true));
    assert!(open[1].invalid);
    assert_eq!(open[1].required, None);
    assert_eq!(open[2].required, Some(false));
    dom.fields[0]["value"] = json!("Weit");
    dom.fields
        .push(json!({"id":"waist-height","required":true}));
    let open = discover_fields(&dom);
    assert_eq!(open.last().unwrap().target, "waist-height");
    assert!(!open.iter().any(|f| f.target == "vd-1"));
}

#[test]
fn ignores_vinted_price_suggestion_radios() {
    let dom: DomSnapshot = serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "captured_at": "now",
        "title": "Vinted",
        "fields": [
            {"handle": "vd-10", "input_type": "radio", "label": "4,00 €, Schnäppchen: Der Preis liegt unter dem Durchschnitt.", "checked": false},
            {"handle": "vd-11", "input_type": "radio", "label": "7,00 €, Optimal: Der Preis liegt im Rahmen ähnlicher Artikel.", "checked": false},
            {"handle": "vd-12", "input_type": "radio", "label": "10,00 €, Premium: Der Preis liegt über dem Durchschnitt.", "checked": false},
            {"handle":"vd-13", "role":"option", "label":"7,00 €, Optimal: Der Preis liegt im Rahmen ähnlicher Artikel."},
            {"id": "size-select", "tag": "select", "label": "Größe", "required": true}
        ]
    }))
    .unwrap();
    let open = discover_fields(&dom);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].target, "size-select");
}
