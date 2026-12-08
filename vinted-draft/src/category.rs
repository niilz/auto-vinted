//! A click acknowledgement alone does not prove that Vinted changed category levels.
use crate::bridge::DomSnapshot;
use std::collections::BTreeSet;

fn reload_button(dom: &DomSnapshot) -> Option<&serde_json::Value> {
    dom.buttons.iter().find(|b| b["label"] == "Seite neu laden")
}

fn generic_error(dom: &DomSnapshot) -> bool {
    dom.open_options.iter().any(|o| {
        o["text"]
            .as_str()
            .is_some_and(|s| s.contains("Sorry, etwas ist schiefgelaufen"))
    })
}

/// Stable stderr event: report observable UI evidence, never dump form values or raw HTML.
/// A null context means the installed userscript did not provide structural IDs.
pub fn snapshot_log(dom: &DomSnapshot, command_id: u64) -> serde_json::Value {
    let reload = reload_button(dom);
    serde_json::json!({"event":"bridge.dom_observed", "command_id":command_id, "captured_at":dom.captured_at,
        "reload_button_visible":reload.is_some(), "generic_error_visible":generic_error(dom),
        "context_testids":reload.and_then(|b| b.get("context_testids")),
        "field_count":dom.fields.len(), "menu_count":dom.overlays.len(), "option_count":dom.open_options.len()})
}

fn check_form(dom: &DomSnapshot) -> Result<(), &'static str> {
    if reload_button(dom).is_some() || generic_error(dom) {
        return Err(
            "Vinted zeigt einen Fehler. Keine weitere Auswahl, kein automatisches Neuladen.",
        );
    }
    Ok(())
}

// Read IDs from the current rendering: group rows are buttons, leaves are radios.
fn controls(dom: &DomSnapshot) -> BTreeSet<(&str, &str)> {
    dom.buttons
        .iter()
        .chain(dom.fields.iter().filter(|x| x["role"] == "radio"))
        .filter_map(|x| {
            let id = x["id"].as_str()?;
            let suffix = id.strip_prefix("catalog-")?;
            if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some((x["label"].as_str()?, id))
        })
        .collect()
}

pub fn category_target<'a>(dom: &'a DomSnapshot, label: &str) -> Result<&'a str, &'static str> {
    check_form(dom)?;
    if dom.overlays.is_empty() || !dom.open_options.iter().any(|x| x["text"] == label) {
        return Err("Option nicht im geöffneten Menü");
    }
    let mut matches = controls(dom).into_iter().filter(|(name, _)| *name == label);
    let (_, id) = matches
        .next()
        .ok_or("Kein Kategorie-Control mit dieser Bezeichnung")?;
    if matches.next().is_some() {
        return Err("Kategorie-Control nicht eindeutig");
    }
    Ok(id)
}

pub fn verify_category_step(
    before: &DomSnapshot,
    after: &DomSnapshot,
    label: &str,
) -> Result<(), &'static str> {
    check_form(after)?;
    if after
        .buttons
        .iter()
        .any(|b| b["data_testid"] == "catalog-select-dropdown-input" && b["label"] == label)
    {
        return Ok(());
    }
    let next = controls(after);
    if !after.overlays.is_empty() && !next.is_empty() && next.is_disjoint(&controls(before)) {
        return Ok(());
    }
    Err("Kategoriewechsel nicht bestätigt; Klick wird nicht wiederholt")
}
