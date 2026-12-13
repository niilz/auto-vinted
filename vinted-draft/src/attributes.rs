//! Dynamic Vinted attribute selection (Farben, Marke, Größe, Zustand) driven
//! by live DOM options, Jev color classification, and post-click verification.
//!
//! Unknown mandatory attributes (size, condition, brand when not supplied) are
//! intentionally left open and reported in `skipped` rather than guessed.

use crate::analysis::MODEL;
use crate::bridge::{BridgeClient, BrowserCommand, DomSnapshot};
use crate::images::prepare_upload_jpeg;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path, time::Duration};
use typesafe::{Choice, Image, Noul, Questions, blocking::Client, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

pub const BRAND_TRIGGER_TESTID: &str = "brand-select-dropdown-input";
pub const BRAND_SEARCH_TESTID: &str = "brand-search--input";
pub const SIZE_TRIGGER_TESTID: &str = "category-size-single-grid-input";
pub const CONDITION_TRIGGER_TESTID: &str = "category-condition-single-list-input";
pub const COLOR_TRIGGER_TESTID: &str = "color-select-dropdown-input";

const MAX_VINTED_COLORS: usize = 2;
const CONFIRMED_THRESHOLD: f64 = 0.7;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomOption {
    pub target_id: String,
    pub label: String,
    pub checked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorPick {
    pub target_id: String,
    pub label: String,
    pub probability: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConditionPick {
    pub target_id: String,
    pub label: String,
    pub probability: f64,
}

#[derive(Debug, Clone, Default)]
pub struct AttributeRequest {
    pub brand: Option<String>,
    pub size: Option<String>,
    pub condition: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttributeApplyReport {
    pub brand: Option<String>,
    pub size: Option<String>,
    pub condition: Option<String>,
    pub colors: Vec<String>,
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
}

pub trait AttributeBridge {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error>;
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error>;
    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error>;
    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error>;
}

pub struct LiveAttributeBridge<'a> {
    client: &'a BridgeClient,
    timeout: Duration,
}

impl<'a> LiveAttributeBridge<'a> {
    pub fn new(client: &'a BridgeClient, timeout: Duration) -> Self {
        Self { client, timeout }
    }

    fn exec_checked(&self, cmd: &BrowserCommand) -> Result<DomSnapshot, Error> {
        let outcome = self.client.exec(cmd, self.timeout)?;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        outcome.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
    }
}

impl AttributeBridge for LiveAttributeBridge<'_> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::InspectDom {
            note: note.to_owned(),
        })
    }

    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::Click {
            target: target.to_owned(),
            exact: true,
        })
    }

    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::SetText {
            target: target.to_owned(),
            value: value.to_owned(),
        })
    }

    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::PressKey {
            key: key.to_owned(),
        })
    }
}

pub trait ColorChooser {
    fn choose_colors(&mut self, options: &[DomOption]) -> Result<Vec<ColorPick>, Error>;
}

pub trait ConditionChooser {
    fn choose_condition(&mut self, options: &[DomOption]) -> Result<Option<ConditionPick>, Error>;
}

/// Jev-backed condition selector: 1 bundled request (`fits` Noul + `condition`
/// Choice) over Vinted's live condition radio options. Leaves condition open
/// when uncertain (`< 0.7`) rather than guessing.
pub struct JevConditionChooser<'a> {
    client: &'a Client,
    image: Image,
}

impl<'a> JevConditionChooser<'a> {
    pub fn new(client: &'a Client, photo: &Path) -> Result<Self, Error> {
        let prepared = prepare_upload_jpeg(photo)?;
        let image = Image::from_bytes(&prepared.jpeg_bytes)?;
        Ok(Self { client, image })
    }
}

impl ConditionChooser for JevConditionChooser<'_> {
    fn choose_condition(&mut self, options: &[DomOption]) -> Result<Option<ConditionPick>, Error> {
        if options.is_empty() {
            return Ok(None);
        }
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        let questions = Questions::new()
            .with(
                "fits",
                Noul::new(format!(
                    "Can the overall visual condition of the garment in `photo` be judged well enough to choose one of these Vinted condition levels: {}?",
                    labels.join(", ")
                )),
            )
            .with(
                "condition",
                Choice::from_labels(
                    "Which Vinted condition level best describes the visible condition of the garment in `photo`? Only choose 'Neu, mit Etikett' if an attached retail hangtag is clearly visible.",
                    labels.iter().copied(),
                ),
            );

        let response = self
            .client
            .system_one(json!({ "photo": "img-cond-01" }), questions)
            .model(MODEL)
            .image("img-cond-01", self.image.clone())
            .retry(typesafe::RetryPolicy::none())
            .send()
            .map_err(|err| format!("Jev-Zustand-Anfrage fehlgeschlagen: {err}"))?;

        let fits = response.noul("fits").ok_or("Antwort ohne fits")?.noul;
        let choice = response
            .choice("condition")
            .ok_or("Antwort ohne condition")?;
        let prob = choice
            .probabilities
            .get(&choice.choice)
            .copied()
            .unwrap_or(0.0);

        if fits < CONFIRMED_THRESHOLD || prob < CONFIRMED_THRESHOLD {
            return Ok(None);
        }
        let Some(opt) = options.iter().find(|o| o.label == choice.choice) else {
            return Ok(None);
        };
        Ok(Some(ConditionPick {
            target_id: opt.target_id.clone(),
            label: opt.label.clone(),
            probability: prob,
        }))
    }
}

/// Jev-backed color selector: 1 bundled request (`fits` Noul + `primary_color`
/// Choice + `has_secondary_color` Noul) for solid garments, and 1 optional
/// second Choice when a distinct second color is confirmed.
pub struct JevColorChooser<'a> {
    client: &'a Client,
    image: Image,
}

impl<'a> JevColorChooser<'a> {
    pub fn new(client: &'a Client, photo: &Path) -> Result<Self, Error> {
        let prepared = prepare_upload_jpeg(photo)?;
        let image = Image::from_bytes(&prepared.jpeg_bytes)?;
        Ok(Self { client, image })
    }
}

impl ColorChooser for JevColorChooser<'_> {
    fn choose_colors(&mut self, options: &[DomOption]) -> Result<Vec<ColorPick>, Error> {
        if options.is_empty() {
            return Ok(Vec::new());
        }
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        let questions = Questions::new()
            .with(
                "fits",
                Noul::new(format!(
                    "Does the main color of the garment in `photo` match one of these Vinted colors: {}?",
                    labels.join(", ")
                )),
            )
            .with(
                "primary_color",
                Choice::from_labels(
                    "Which single Vinted color best matches the main color of the garment in `photo`?",
                    labels.iter().copied(),
                ),
            )
            .with(
                "has_secondary_color",
                Noul::new(
                    "Does the garment in `photo` clearly feature a distinct second color (e.g. stripes, color-blocking, or a prominent pattern — not just a single solid color)?",
                ),
            );

        let response = self
            .client
            .system_one(json!({ "photo": "img-color-01" }), questions)
            .model(MODEL)
            .image("img-color-01", self.image.clone())
            .retry(typesafe::RetryPolicy::none())
            .send()
            .map_err(|err| format!("Jev-Farb-Anfrage fehlgeschlagen: {err}"))?;

        let fits = response.noul("fits").ok_or("Antwort ohne fits")?.noul;
        let primary = response
            .choice("primary_color")
            .ok_or("Antwort ohne primary_color")?;
        let primary_prob = primary
            .probabilities
            .get(&primary.choice)
            .copied()
            .unwrap_or(0.0);

        if fits < CONFIRMED_THRESHOLD || primary_prob < CONFIRMED_THRESHOLD {
            return Ok(Vec::new());
        }
        let Some(first_opt) = options.iter().find(|o| o.label == primary.choice) else {
            return Ok(Vec::new());
        };

        let mut picks = vec![ColorPick {
            target_id: first_opt.target_id.clone(),
            label: first_opt.label.clone(),
            probability: primary_prob,
        }];

        let has_second = response
            .noul("has_secondary_color")
            .ok_or("Antwort ohne has_secondary_color")?
            .noul;
        if has_second >= CONFIRMED_THRESHOLD && options.len() > 1 {
            let remaining: Vec<&DomOption> = options
                .iter()
                .filter(|o| o.target_id != first_opt.target_id)
                .collect();
            let rem_labels: Vec<&str> = remaining.iter().map(|o| o.label.as_str()).collect();
            let q2 = Questions::new().with(
                "secondary_color",
                Choice::from_labels(
                    format!(
                        "Besides \"{}\", which single Vinted color best matches the secondary color of the garment in `photo`?",
                        first_opt.label
                    ),
                    rem_labels.iter().copied(),
                ),
            );
            let resp2 = self
                .client
                .system_one(json!({ "photo": "img-color-02" }), q2)
                .model(MODEL)
                .image("img-color-02", self.image.clone())
                .retry(typesafe::RetryPolicy::none())
                .send()
                .map_err(|err| format!("Jev-Zweitfarb-Anfrage fehlgeschlagen: {err}"))?;
            let sec = resp2
                .choice("secondary_color")
                .ok_or("Antwort ohne secondary_color")?;
            let sec_prob = sec.probabilities.get(&sec.choice).copied().unwrap_or(0.0);
            if sec_prob >= CONFIRMED_THRESHOLD
                && let Some(sec_opt) = remaining.into_iter().find(|o| o.label == sec.choice)
            {
                picks.push(ColorPick {
                    target_id: sec_opt.target_id.clone(),
                    label: sec_opt.label.clone(),
                    probability: sec_prob,
                });
            }
        }

        picks.truncate(MAX_VINTED_COLORS);
        Ok(picks)
    }
}

fn is_checked(field: &serde_json::Value) -> bool {
    field["checked"].as_bool().unwrap_or_else(|| {
        field["checked"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    })
}

fn extract_fields_matching<F>(
    dom: &DomSnapshot,
    role: &str,
    key_field: &str,
    pred: F,
) -> Vec<DomOption>
where
    F: Fn(&str) -> bool,
{
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for field in &dom.fields {
        if field["role"].as_str() != Some(role) {
            continue;
        }
        let Some(target_id) = field[key_field].as_str().filter(|id| pred(id)) else {
            continue;
        };
        let Some(label) = field["label"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !seen.insert(target_id.to_owned()) {
            continue;
        }
        out.push(DomOption {
            target_id: target_id.to_owned(),
            label: label.to_owned(),
            checked: is_checked(field),
        });
    }
    out
}

pub fn extract_color_options(dom: &DomSnapshot) -> Vec<DomOption> {
    extract_fields_matching(dom, "checkbox", "data_testid", |id| {
        id.strip_prefix("filter-grid-option-")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    })
}

pub fn extract_condition_options(dom: &DomSnapshot) -> Vec<DomOption> {
    extract_fields_matching(dom, "radio", "id", |id| {
        id.strip_prefix("condition-")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    })
}

pub fn extract_size_options(dom: &DomSnapshot) -> Vec<DomOption> {
    extract_fields_matching(dom, "checkbox", "data_testid", |id| {
        id.starts_with("size-group-") && id.contains("-grid-option-")
    })
}

pub fn extract_brand_options(dom: &DomSnapshot) -> Vec<DomOption> {
    extract_fields_matching(dom, "radio", "id", |id| {
        id.strip_prefix("brand-")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn ensure_no_vinted_error(dom: &DomSnapshot) -> Result<(), &'static str> {
    let has_reload = dom.buttons.iter().any(|b| b["label"] == "Seite neu laden");
    let has_banner = dom.open_options.iter().any(|o| {
        o["text"]
            .as_str()
            .is_some_and(|s| s.contains("Sorry, etwas ist schiefgelaufen"))
    });
    if has_reload || has_banner {
        return Err(
            "Vinted zeigt einen Fehler. Keine Attributauswahl, kein automatisches Neuladen.",
        );
    }
    Ok(())
}

fn trigger_shows(dom: &DomSnapshot, trigger_testid: &str, expected: &str) -> bool {
    dom.buttons.iter().any(|b| {
        b["data_testid"] == trigger_testid
            && b["label"]
                .as_str()
                .is_some_and(|l| l.eq_ignore_ascii_case(expected))
    })
}

fn find_unique_ci<'a>(options: &'a [DomOption], wanted: &str) -> Result<&'a DomOption, Error> {
    let mut matches = options
        .iter()
        .filter(|o| o.label.eq_ignore_ascii_case(wanted));
    let first = matches
        .next()
        .ok_or_else(|| format!("Option \"{wanted}\" nicht im geöffneten Menü gefunden"))?;
    if matches.next().is_some() {
        return Err(format!("Option \"{wanted}\" ist im Menü nicht eindeutig").into());
    }
    Ok(first)
}

fn apply_brand(
    bridge: &mut dyn AttributeBridge,
    initial: &DomSnapshot,
    brand: &str,
) -> Result<String, Error> {
    // If Vinted already pre-selected the exact brand (e.g. from photo upload),
    // skip opening/searching the dropdown to avoid unnecessary debounce races.
    if trigger_shows(initial, BRAND_TRIGGER_TESTID, brand) {
        return Ok(brand.to_owned());
    }

    let _ = bridge.click_id(BRAND_TRIGGER_TESTID)?;
    let opened = bridge.inspect("attr-brand-open")?;
    ensure_no_vinted_error(&opened)?;

    let _ = bridge.set_text(BRAND_SEARCH_TESTID, brand)?;
    let mut filtered = bridge.inspect("attr-brand-filtered")?;
    ensure_no_vinted_error(&filtered)?;
    let mut options = extract_brand_options(&filtered);
    // Vinted's brand search debounces/fetches asynchronously; wait briefly if empty.
    for attempt in 0..6 {
        if !options.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(350));
        let Ok(polled) = bridge.inspect(&format!("attr-brand-wait-{attempt}")) else {
            break;
        };
        ensure_no_vinted_error(&polled)?;
        options = extract_brand_options(&polled);
        filtered = polled;
    }
    let _ = filtered;

    let chosen = find_unique_ci(&options, brand)?.clone();
    let _ = bridge.click_id(&chosen.target_id)?;
    let after = bridge.inspect("attr-brand-selected")?;
    ensure_no_vinted_error(&after)?;
    if !trigger_shows(&after, BRAND_TRIGGER_TESTID, &chosen.label) {
        return Err(format!(
            "Marke \"{}\" wurde nach Klick nicht am Feld bestätigt",
            chosen.label
        )
        .into());
    }
    Ok(chosen.label)
}

fn apply_size(bridge: &mut dyn AttributeBridge, size: &str) -> Result<String, Error> {
    let _ = bridge.click_id(SIZE_TRIGGER_TESTID)?;
    let opened = bridge.inspect("attr-size-open")?;
    ensure_no_vinted_error(&opened)?;

    let options = extract_size_options(&opened);
    let chosen = find_unique_ci(&options, size)?.clone();
    if !chosen.checked {
        let _ = bridge.click_id(&chosen.target_id)?;
    }
    let after = bridge.inspect("attr-size-selected")?;
    ensure_no_vinted_error(&after)?;
    let confirmed = trigger_shows(&after, SIZE_TRIGGER_TESTID, &chosen.label)
        || extract_size_options(&after)
            .into_iter()
            .any(|o| o.target_id == chosen.target_id && o.checked);
    if !confirmed {
        return Err(format!(
            "Größe \"{}\" wurde nach Klick nicht bestätigt",
            chosen.label
        )
        .into());
    }
    if !after.overlays.is_empty() {
        let _ = bridge.press_key("Escape")?;
        let _ = bridge.inspect("attr-size-closed")?;
    }
    Ok(chosen.label)
}

fn apply_condition(bridge: &mut dyn AttributeBridge, condition: &str) -> Result<String, Error> {
    let _ = bridge.click_id(CONDITION_TRIGGER_TESTID)?;
    let opened = bridge.inspect("attr-condition-open")?;
    ensure_no_vinted_error(&opened)?;

    let options = extract_condition_options(&opened);
    let chosen = find_unique_ci(&options, condition)?.clone();
    let _ = bridge.click_id(&chosen.target_id)?;
    let after = bridge.inspect("attr-condition-selected")?;
    ensure_no_vinted_error(&after)?;
    if !trigger_shows(&after, CONDITION_TRIGGER_TESTID, &chosen.label) {
        return Err(format!(
            "Zustand \"{}\" wurde nach Klick nicht am Feld bestätigt",
            chosen.label
        )
        .into());
    }
    Ok(chosen.label)
}

fn apply_colors(
    bridge: &mut dyn AttributeBridge,
    chooser: &mut dyn ColorChooser,
    warnings: &mut Vec<String>,
) -> Result<Vec<String>, Error> {
    let _ = bridge.click_id(COLOR_TRIGGER_TESTID)?;
    let mut current = bridge.inspect("attr-color-open")?;
    ensure_no_vinted_error(&current)?;

    let options = extract_color_options(&current);
    if options.is_empty() {
        return Err("Keine Farb-Optionen im geöffneten Menü gefunden".into());
    }
    let picks = chooser.choose_colors(&options)?;
    if picks.is_empty() {
        eprintln!(
            "workflow: 🎨 Farbe (Jev): unsicher ({} Optionen)",
            options.len()
        );
        warnings.push("Farberkennung unsicher; Farben bleiben offen.".into());
    } else {
        let summary: Vec<String> = picks
            .iter()
            .map(|p| format!("{} ({:.0}%)", p.label, p.probability * 100.0))
            .collect();
        eprintln!(
            "workflow: 🎨 Farbe (Jev): {} ({} Optionen)",
            summary.join(", "),
            options.len()
        );
        // Radix popovers can auto-close on focus loss while Jev runs; re-open if needed.
        current = bridge.inspect("attr-color-before-clicks")?;
        ensure_no_vinted_error(&current)?;
        if extract_color_options(&current).is_empty() {
            let _ = bridge.click_id(COLOR_TRIGGER_TESTID)?;
            current = bridge.inspect("attr-color-reopened")?;
            ensure_no_vinted_error(&current)?;
        }
    }

    let mut applied = Vec::new();
    for pick in picks.into_iter().take(MAX_VINTED_COLORS) {
        let live_now = extract_color_options(&current);
        let Some(opt) = live_now.iter().find(|o| o.target_id == pick.target_id) else {
            return Err(format!("Farb-Option {} nicht mehr im Menü", pick.target_id).into());
        };
        if !opt.checked {
            let _ = bridge.click_id(&pick.target_id)?;
            let after = bridge.inspect(&format!("attr-color-after-{}", pick.target_id))?;
            ensure_no_vinted_error(&after)?;
            let verified = extract_color_options(&after)
                .into_iter()
                .any(|o| o.target_id == pick.target_id && o.checked);
            if !verified {
                return Err(format!(
                    "Farbe \"{}\" ({}) blieb nach Klick deaktiviert",
                    pick.label, pick.target_id
                )
                .into());
            }
            current = after;
        }
        applied.push(pick.label);
    }

    if !current.overlays.is_empty() {
        let _ = bridge.press_key("Escape")?;
        let after_close = bridge.inspect("attr-color-closed")?;
        ensure_no_vinted_error(&after_close)?;
    }
    Ok(applied)
}

fn apply_condition_with_chooser(
    bridge: &mut dyn AttributeBridge,
    chooser: &mut dyn ConditionChooser,
    warnings: &mut Vec<String>,
) -> Result<Option<String>, Error> {
    let _ = bridge.click_id(CONDITION_TRIGGER_TESTID)?;
    let mut current = bridge.inspect("attr-condition-open")?;
    ensure_no_vinted_error(&current)?;

    let options = extract_condition_options(&current);
    if options.is_empty() {
        return Err("Keine Zustands-Optionen im geöffneten Menü gefunden".into());
    }
    let Some(pick) = chooser.choose_condition(&options)? else {
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        eprintln!(
            "workflow: 👌 Zustand (Jev): unsicher (Optionen: {})",
            labels.join(", ")
        );
        warnings.push("Zustandserkennung unsicher; Zustand bleibt offen.".into());
        if !current.overlays.is_empty() {
            let _ = bridge.press_key("Escape")?;
            let _ = bridge.inspect("attr-condition-closed")?;
        }
        return Ok(None);
    };
    let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
    eprintln!(
        "workflow: 👌 Zustand (Jev): {} ({:.0}% | Optionen: {})",
        pick.label,
        pick.probability * 100.0,
        labels.join(", ")
    );

    // Radix popovers can auto-close on focus loss while Jev runs; re-open if needed.
    current = bridge.inspect("attr-condition-before-click")?;
    ensure_no_vinted_error(&current)?;
    if extract_condition_options(&current).is_empty() {
        let _ = bridge.click_id(CONDITION_TRIGGER_TESTID)?;
        current = bridge.inspect("attr-condition-reopened")?;
        ensure_no_vinted_error(&current)?;
    }

    let _ = bridge.click_id(&pick.target_id)?;
    let after = bridge.inspect("attr-condition-selected")?;
    ensure_no_vinted_error(&after)?;
    if !trigger_shows(&after, CONDITION_TRIGGER_TESTID, &pick.label) {
        return Err(format!(
            "Zustand \"{}\" wurde nach Klick nicht am Feld bestätigt",
            pick.label
        )
        .into());
    }
    Ok(Some(pick.label))
}

/// Apply requested brand/size/condition and optional Jev-detected colors/condition
/// to the live Vinted form, verifying every state change and leaving omitted fields open.
pub fn apply_attributes_to_bridge(
    bridge: &mut dyn AttributeBridge,
    color_chooser: Option<&mut dyn ColorChooser>,
    condition_chooser: Option<&mut dyn ConditionChooser>,
    request: &AttributeRequest,
) -> Result<AttributeApplyReport, Error> {
    let initial = bridge.inspect("auto-attributes-start")?;
    ensure_no_vinted_error(&initial)?;

    let mut skipped = Vec::new();
    let mut warnings = Vec::new();

    let brand = match &request.brand {
        Some(b) => Some(apply_brand(bridge, &initial, b)?),
        None => {
            skipped.push("Marke nicht vorgegeben (bleibt offen).".into());
            None
        }
    };
    let size = match &request.size {
        Some(s) => Some(apply_size(bridge, s)?),
        None => {
            skipped.push("Größe nicht vorgegeben (bleibt offen).".into());
            None
        }
    };
    let condition = match (&request.condition, condition_chooser) {
        (Some(c), _) => Some(apply_condition(bridge, c)?),
        (None, Some(chooser)) => apply_condition_with_chooser(bridge, chooser, &mut warnings)?,
        (None, None) => {
            skipped.push("Zustand nicht vorgegeben (bleibt offen).".into());
            None
        }
    };
    let colors = match color_chooser {
        Some(chooser) => apply_colors(bridge, chooser, &mut warnings)?,
        None => {
            skipped.push("Kein Foto für Farberkennung übergeben (Farben bleiben offen).".into());
            Vec::new()
        }
    };

    Ok(AttributeApplyReport {
        brand,
        size,
        condition,
        colors,
        skipped,
        warnings,
    })
}
