//! Dynamically discover Vinted measurement inputs unlocked by the chosen
//! category (`measurement-*--input`), populate matching measurements from a
//! `MeasureReport` or explicit map, verify every value in the live DOM, and
//! report any missing required measurements without guessing.

use crate::attributes::AttributeBridge;
use crate::bridge::DomSnapshot;
use crate::measure::MeasurementReport;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

type Error = Box<dyn std::error::Error + Send + Sync>;

pub const MEASUREMENT_GUIDE_LINK_TEXT: &str = "Ratgeber zum Ausmessen";
pub const MEASUREMENT_GUIDE_CLOSE_TEXT: &str = "Fertig";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeasurementGuideImage {
    pub src: String,
    pub alt: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeasurementGuide {
    pub instructions: Vec<String>,
    pub images: Vec<MeasurementGuideImage>,
}

impl MeasurementGuide {
    pub fn is_empty(&self) -> bool {
        self.instructions.is_empty() && self.images.is_empty()
    }
}

/// Extract Vinted's category-specific measurement instructions and diagram
/// image URLs from an open "Ratgeber zum Ausmessen" modal snapshot.
pub fn extract_measurement_guide(dom: &DomSnapshot) -> MeasurementGuide {
    let mut seen_instr = BTreeSet::new();
    let mut instructions = Vec::new();
    for opt in &dom.open_options {
        if let Some(text) = opt["text"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && seen_instr.insert(text.to_owned())
        {
            instructions.push(text.to_owned());
        }
    }

    let mut seen_imgs = BTreeSet::new();
    let mut images = Vec::new();
    for img in &dom.modal_images {
        if let Some(src) = img["src"].as_str().map(str::trim).filter(|s| !s.is_empty())
            && seen_imgs.insert(src.to_owned())
        {
            let alt = img["alt"].as_str().unwrap_or("").trim().to_owned();
            images.push(MeasurementGuideImage {
                src: src.to_owned(),
                alt,
            });
        }
    }

    MeasurementGuide {
        instructions,
        images,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeasurementField {
    pub target_id: String,
    pub key: String,
    pub display_name: String,
    pub current_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilledMeasurement {
    pub target_id: String,
    pub display_name: String,
    pub entered_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeasurementApplyReport {
    pub discovered: Vec<MeasurementField>,
    pub filled: Vec<FilledMeasurement>,
    pub missing: Vec<MeasurementField>,
    pub warnings: Vec<String>,
}

/// Extract all dynamic Vinted measurement inputs (`measurement-*--input`) from
/// the current live DOM snapshot.
pub fn extract_measurement_fields(dom: &DomSnapshot) -> Vec<MeasurementField> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for field in &dom.fields {
        let Some(testid) = field["data_testid"].as_str() else {
            continue;
        };
        let Some(key) = testid
            .strip_prefix("measurement-")
            .and_then(|s| s.strip_suffix("--input"))
            .filter(|k| !k.is_empty())
        else {
            continue;
        };
        if !seen.insert(testid.to_owned()) {
            continue;
        }
        let placeholder = field["placeholder"].as_str().unwrap_or("").trim();
        let label = field["label"].as_str().unwrap_or("").trim();
        let display_name = clean_display_name(placeholder, label, key);
        let current_value = field["value"]
            .as_str()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned);
        out.push(MeasurementField {
            target_id: testid.to_owned(),
            key: key.to_owned(),
            display_name,
            current_value,
        });
    }
    out
}

fn clean_display_name(placeholder: &str, label: &str, fallback_key: &str) -> String {
    let candidate = if !placeholder.is_empty() {
        placeholder
    } else if !label.is_empty() {
        label
    } else {
        fallback_key
    };
    // Strip Vinted's example hints like "Schulterweite (bspw. 20)" -> "Schulterweite".
    candidate
        .split('(')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_key)
        .to_owned()
}

/// Convert valid positive measurements from a `MeasureReport` into a lookup map.
pub fn values_from_measure_report(report: &MeasurementReport) -> BTreeMap<String, f64> {
    let mut map = BTreeMap::new();
    for entry in &report.measurements {
        if let Some(cm) = entry.value_cm
            && cm.is_finite()
            && cm > 0.0
        {
            map.insert(entry.label.clone(), cm);
        }
    }
    map
}

fn normalize_name(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('ß', "ss")
}

fn lookup_measurement_cm(field: &MeasurementField, values: &BTreeMap<String, f64>) -> Option<f64> {
    let candidates = [
        normalize_name(&field.target_id),
        normalize_name(&field.display_name),
        normalize_name(&field.key),
    ];
    for (k, &v) in values {
        if !v.is_finite() || v <= 0.0 {
            continue;
        }
        let nk = normalize_name(k);
        if candidates.contains(&nk) {
            return Some(v);
        }
    }
    None
}

fn ensure_no_vinted_error(dom: &DomSnapshot) -> Result<(), &'static str> {
    let has_reload = dom.buttons.iter().any(|b| b["label"] == "Seite neu laden");
    let has_banner = dom.open_options.iter().any(|o| {
        o["text"]
            .as_str()
            .is_some_and(|s| s.contains("Sorry, etwas ist schiefgelaufen"))
    });
    if has_reload || has_banner {
        return Err("Vinted zeigt einen Fehler. Keine Maß-Eingabe, kein automatisches Neuladen.");
    }
    Ok(())
}

/// Discover all live `measurement-*--input` fields, enter every matching value
/// rounded to whole centimeters (matching Vinted's input hint), verify each
/// entered value in the DOM, and report any unmeasured required fields.
pub fn apply_measurements_to_bridge(
    bridge: &mut dyn AttributeBridge,
    values: &BTreeMap<String, f64>,
) -> Result<MeasurementApplyReport, Error> {
    let mut current = bridge.inspect("auto-measurements-start")?;
    ensure_no_vinted_error(&current)?;

    let discovered = extract_measurement_fields(&current);
    let mut filled = Vec::new();
    let mut missing = Vec::new();
    let mut warnings = Vec::new();

    if discovered.is_empty() {
        warnings.push(
            "Keine dynamischen Maß-Felder (measurement-*--input) im Formular sichtbar.".into(),
        );
        return Ok(MeasurementApplyReport {
            discovered,
            filled,
            missing,
            warnings,
        });
    }

    for field in &discovered {
        let Some(cm) = lookup_measurement_cm(field, values) else {
            warnings.push(format!(
                "Benötigtes Maß \"{}\" ({}) fehlt im Messbericht und bleibt offen.",
                field.display_name, field.target_id
            ));
            missing.push(field.clone());
            continue;
        };

        if !(1.0..=f64::from(u32::MAX)).contains(&cm.round()) {
            warnings.push(format!("{}: ungültiges Maß", field.display_name));
            missing.push(field.clone());
            continue;
        }
        let formatted = format!("{}", cm.round() as u32);
        // A previous edit may have changed the meaning or value of this field.
        // Preserve manual input and skip already confirmed values on a resumed run.
        let lookup = |dom: &DomSnapshot| {
            extract_measurement_fields(dom)
                .into_iter()
                .find(|f| f.target_id == field.target_id && f.display_name == field.display_name)
        };
        if lookup(&current).is_some_and(|f| f.current_value.is_none()) {
            bridge.set_text(&field.target_id, &formatted)?;
            current = bridge.inspect(&format!("auto-measurements-after-{}", field.key))?;
            ensure_no_vinted_error(&current)?;
        }
        if !lookup(&current).is_some_and(|f| f.current_value.as_deref() == Some(&formatted)) {
            warnings.push(format!("{}: Maß nicht bestätigt", field.display_name));
            missing.push(field.clone());
            continue;
        }

        filled.push(FilledMeasurement {
            target_id: field.target_id.clone(),
            display_name: field.display_name.clone(),
            entered_value: formatted,
        });
    }
    Ok(MeasurementApplyReport {
        discovered,
        filled,
        missing,
        warnings,
    })
}
