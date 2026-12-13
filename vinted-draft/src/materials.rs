//! Detect garment material composition labels across listing photos, crop the
//! label locally from the upright original, and evaluate every live Vinted
//! material checkbox with bundled Jev `Noul` questions.

use crate::analysis::MODEL;
use crate::bridge::{BridgeClient, BrowserCommand, DomSnapshot};
use crate::images::{load_oriented, prepare_upload_jpeg};
use image::{DynamicImage, codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
use typesafe::{BoxQuestion, Image, Noul, Questions, blocking::Client, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

pub const MATERIAL_TRIGGER_TESTID: &str = "category-material-multi-list-input";
const SCHEMA_VERSION: u8 = 1;
const CONFIRMED_THRESHOLD: f64 = 0.7;
const ABSENT_THRESHOLD: f64 = 0.3;
const MAX_MATERIALS_PER_REQUEST: usize = 20;
const LABEL_CROP_PADDING_RATIO: f64 = 0.12;
const MIN_CROP_EDGE_PX: u32 = 280;
const MAX_CROP_EDGE_PX: u32 = 1568;
const CROP_JPEG_QUALITY: u8 = 90;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialOption {
    pub id: String,
    pub label: String,
    pub checked: bool,
}

#[derive(Debug, Clone, Default)]
pub struct MaterialOptionsConfig {
    /// Optional DOM selection cap read from the live Vinted form.
    /// When confirmed materials exceed this limit, Rust emits a warning instead
    /// of arbitrarily dropping materials.
    pub max_selections: Option<usize>,
    /// Optional path to persist the cropped label JPEG (`File::create_new`).
    pub crop_out: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialMatch {
    pub id: String,
    pub label: String,
    pub probability: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialAnalysis {
    pub schema_version: u8,
    pub provider: String,
    pub model: String,
    pub source_photo: Option<String>,
    pub label_box: Option<[u32; 4]>,
    pub label_crop_path: Option<String>,
    pub readable: Option<bool>,
    pub readable_probability: Option<f64>,
    pub selected: Vec<MaterialMatch>,
    pub uncertain: Vec<MaterialMatch>,
    pub warnings: Vec<String>,
}

struct LabelCandidate {
    photo_path: PathBuf,
    probability: f64,
    box_px: [u32; 4],
}

/// Extract live Vinted material checkboxes (`id = "material-<digits>"`,
/// `role = "checkbox"`) from a `DomSnapshot` without hardcoding catalog IDs.
pub fn extract_material_options(dom: &DomSnapshot) -> Vec<MaterialOption> {
    let mut seen_ids = BTreeSet::new();
    let mut options = Vec::new();
    for field in &dom.fields {
        if field["role"].as_str() != Some("checkbox") {
            continue;
        }
        let Some(id) = field["id"].as_str() else {
            continue;
        };
        let Some(suffix) = id.strip_prefix("material-") else {
            continue;
        };
        if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Some(label) = field["label"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !seen_ids.insert(id.to_owned()) {
            continue;
        }
        let checked = field["checked"].as_bool().unwrap_or_else(|| {
            field["checked"]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        });
        options.push(MaterialOption {
            id: id.to_owned(),
            label: label.to_owned(),
            checked,
        });
    }
    options
}

/// Three-step Jev material workflow:
/// 1. Scan each photo once (`Noul` + `Box`) for a fiber-composition label.
/// 2. Crop the best confirmed label locally from the upright full-resolution photo.
/// 3. Evaluate all live Vinted material options with bundled `Noul` questions plus
///    a separate readability `Noul`, aborting early if unreadable or above limit.
pub fn analyze_materials(
    client: &Client,
    photos: &[PathBuf],
    options: &[MaterialOption],
    config: &MaterialOptionsConfig,
) -> Result<MaterialAnalysis, Error> {
    let mut warnings = Vec::new();
    if photos.is_empty() {
        warnings.push("Keine Fotos zur Etikett-Prüfung übergeben.".into());
        return Ok(empty_analysis(warnings));
    }
    if options.is_empty() {
        warnings.push("Keine Material-Optionen aus dem Live-DOM vorhanden.".into());
        return Ok(empty_analysis(warnings));
    }

    let Some(best_label) = scan_photos_for_label(client, photos, &mut warnings)? else {
        warnings.push(
            "Kein eindeutiges Material-Etikett auf den Fotos erkannt; Materialien bleiben offen."
                .into(),
        );
        return Ok(empty_analysis(warnings));
    };

    let cropped_jpeg = crop_label_jpeg(&best_label.photo_path, best_label.box_px)?;
    let crop_path = if let Some(out) = &config.crop_out {
        File::create_new(out)?.write_all(&cropped_jpeg)?;
        Some(out.display().to_string())
    } else {
        None
    };

    let (readable, readable_probability, mut selected, uncertain) =
        evaluate_material_batches(client, &cropped_jpeg, options, &mut warnings)?;

    if !readable {
        selected.clear();
        warnings.push(
            "Material-Etikett ist im Ausschnitt nicht zuverlässig lesbar; keine Materialien vorausgewählt."
                .into(),
        );
    } else if let Some(limit) = config.max_selections
        && selected.len() > limit
    {
        warnings.push(format!(
            "{} Materialien erkannt, aber Formular-Limit ist {limit}; bitte manuell prüfen statt willkürlich zu kürzen.",
            selected.len()
        ));
        selected.clear();
    }

    Ok(MaterialAnalysis {
        schema_version: SCHEMA_VERSION,
        provider: "jev".into(),
        model: MODEL.into(),
        source_photo: Some(best_label.photo_path.display().to_string()),
        label_box: Some(best_label.box_px),
        label_crop_path: crop_path,
        readable: Some(readable),
        readable_probability: Some(readable_probability),
        selected,
        uncertain,
        warnings,
    })
}

fn empty_analysis(warnings: Vec<String>) -> MaterialAnalysis {
    MaterialAnalysis {
        schema_version: SCHEMA_VERSION,
        provider: "jev".into(),
        model: MODEL.into(),
        source_photo: None,
        label_box: None,
        label_crop_path: None,
        readable: None,
        readable_probability: None,
        selected: Vec::new(),
        uncertain: Vec::new(),
        warnings,
    }
}

fn scan_photos_for_label(
    client: &Client,
    photos: &[PathBuf],
    warnings: &mut Vec<String>,
) -> Result<Option<LabelCandidate>, Error> {
    let mut confirmed = Vec::new();
    for path in photos {
        let prepared = prepare_upload_jpeg(path)?;
        let image = Image::from_bytes(&prepared.jpeg_bytes)?;
        let questions = Questions::new()
            .with(
                "label_present",
                Noul::new(
                    "Does `photo` show a garment material or fiber-composition label (listing fabric materials, not just a brand logo or wash icons)?",
                ),
            )
            .with(
                "label_box",
                BoxQuestion::new(
                    "Locate the garment material/fiber-composition label in `photo`.",
                ),
            );
        let response = client
            .system_one(json!({ "photo": "img-scan-01" }), questions)
            .model(MODEL)
            .image("img-scan-01", image)
            .retry(typesafe::RetryPolicy::none())
            .send()
            .map_err(|err| format!("Jev-Anfrage fehlgeschlagen: {err}"))?;
        let prob = response
            .noul("label_present")
            .ok_or("Antwort ohne label_present")?
            .noul;
        if prob >= CONFIRMED_THRESHOLD {
            let b = response
                .box_answer("label_box")
                .ok_or("Antwort ohne label_box")?
                .bounds;
            if [b.left, b.top, b.right, b.bottom]
                .iter()
                .all(|n| (0.0..=1.0).contains(n))
            {
                let (l, t, r, bot) =
                    b.to_pixels(prepared.original_size[0], prepared.original_size[1]);
                if l < r && t < bot {
                    confirmed.push(LabelCandidate {
                        photo_path: path.clone(),
                        probability: prob,
                        box_px: [l, t, r, bot],
                    });
                } else {
                    warnings.push(format!("Ungültige Etikett-Box auf {}.", path.display()));
                }
            }
        } else if prob > ABSENT_THRESHOLD {
            warnings.push(format!(
                "Unsichere Material-Etikett-Erkennung auf {} (p={prob:.2}).",
                path.display()
            ));
        }
    }

    if confirmed.len() > 1 {
        warnings.push(format!(
            "Mehrere Fotos mit Material-Etikett erkannt ({}); verwende den sichersten Treffer.",
            confirmed.len()
        ));
    }

    Ok(confirmed.into_iter().max_by(|a, b| {
        a.probability
            .partial_cmp(&b.probability)
            .unwrap_or(std::cmp::Ordering::Equal)
    }))
}

/// Crop the detected label from the upright full-resolution photo with slight
/// padding, ensuring the crop stays within Jev's `[280, 1568]` upload bounds.
fn crop_label_jpeg(photo_path: &Path, box_px: [u32; 4]) -> Result<Vec<u8>, Error> {
    let image = load_oriented(photo_path)?;
    let (w, h) = (image.width(), image.height());
    let [x0, y0, x1, y1] = box_px;
    if x0 >= x1 || y0 >= y1 || x1 > w || y1 > h {
        return Err("Erkannte Etikett-Box liegt außerhalb der Bildgröße oder ist leer".into());
    }

    let bw = x1 - x0;
    let bh = y1 - y0;
    let pad_x = ((f64::from(bw) * LABEL_CROP_PADDING_RATIO).round() as u32).max(8);
    let pad_y = ((f64::from(bh) * LABEL_CROP_PADDING_RATIO).round() as u32).max(8);

    let (cl, cr) = expand_span(x0.saturating_sub(pad_x), (x1 + pad_x).min(w), w);
    let (ct, cb) = expand_span(y0.saturating_sub(pad_y), (y1 + pad_y).min(h), h);
    let cropped = image.crop_imm(cl, ct, cr - cl, cb - ct);
    encode_upload_jpeg(&cropped)
}

fn expand_span(start: u32, end: u32, max_len: u32) -> (u32, u32) {
    let cur = end.saturating_sub(start);
    let target = MIN_CROP_EDGE_PX.min(max_len);
    if cur >= target {
        return (start, end);
    }
    let deficit = target - cur;
    let left_add = deficit / 2;
    let mut new_start = start.saturating_sub(left_add);
    let new_end = (new_start + target).min(max_len);
    if new_end - new_start < target {
        new_start = new_end.saturating_sub(target);
    }
    (new_start, new_end)
}

fn encode_upload_jpeg(image: &DynamicImage) -> Result<Vec<u8>, Error> {
    let resized;
    let upload = if image.width() > MAX_CROP_EDGE_PX || image.height() > MAX_CROP_EDGE_PX {
        resized = image.resize(MAX_CROP_EDGE_PX, MAX_CROP_EDGE_PX, FilterType::CatmullRom);
        &resized
    } else {
        image
    };
    let mut jpeg = Vec::new();
    upload.write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, CROP_JPEG_QUALITY))?;
    Ok(jpeg)
}

type ScoredMaterials = Vec<(MaterialOption, f64)>;

fn eval_material_chunk(
    client: &Client,
    cropped_jpeg: &[u8],
    chunk: &[MaterialOption],
    include_readable: bool,
) -> Result<(Option<f64>, ScoredMaterials), Error> {
    let image = Image::from_bytes(cropped_jpeg)?;
    let mut questions = Questions::new();
    if include_readable {
        questions = questions.with(
            "label_readable",
            Noul::new("Is the fiber-composition text on the garment label in `photo` legible?"),
        );
    }
    for (i, opt) in chunk.iter().enumerate() {
        questions = questions.with(
            format!("mat_{i}"),
            Noul::new(format!(
                "Does the fiber composition on the garment label in `photo` list \"{}\" as a distinct fiber (matching its German or equivalent foreign name, but excluding different compound materials such as Baumwolle = cotton rather than Wolle/wool, or Kunstleder rather than Leder)?",
                opt.label
            )),
        );
    }

    let response = client
        .system_one(json!({ "photo": "img-label-01" }), questions)
        .model(MODEL)
        .image("img-label-01", image)
        .retry(typesafe::RetryPolicy::none())
        .send()
        .map_err(|err| format!("Jev-Material-Anfrage fehlgeschlagen: {err}"))?;

    let readable_prob = if include_readable {
        Some(
            response
                .noul("label_readable")
                .ok_or("Antwort ohne label_readable")?
                .noul,
        )
    } else {
        None
    };

    let mut scores = Vec::with_capacity(chunk.len());
    for (i, opt) in chunk.iter().enumerate() {
        let qid = format!("mat_{i}");
        let prob = response
            .noul(&qid)
            .ok_or_else(|| format!("Antwort ohne {qid}"))?
            .noul;
        scores.push((opt.clone(), prob));
    }
    Ok((readable_prob, scores))
}

fn evaluate_material_batches(
    client: &Client,
    cropped_jpeg: &[u8],
    options: &[MaterialOption],
    warnings: &mut Vec<String>,
) -> Result<(bool, f64, Vec<MaterialMatch>, Vec<MaterialMatch>), Error> {
    let chunks: Vec<&[MaterialOption]> = options.chunks(MAX_MATERIALS_PER_REQUEST).collect();
    let Some((first_chunk, rest_chunks)) = chunks.split_first() else {
        return Ok((false, 0.0, Vec::new(), Vec::new()));
    };

    // Run batch 0 first to gate on `label_readable` before paying for remaining batches.
    let (first_readable, first_scores) =
        eval_material_chunk(client, cropped_jpeg, first_chunk, true)?;
    let readable_prob = first_readable.unwrap_or(0.0);
    let readable = readable_prob >= CONFIRMED_THRESHOLD;
    if !readable {
        return Ok((false, readable_prob, Vec::new(), Vec::new()));
    }

    // Dispatch all remaining material batches concurrently in scoped threads
    // while preserving deterministic chunk order.
    let mut all_scores = first_scores;
    if !rest_chunks.is_empty() {
        let rest_results: Vec<Result<Vec<(MaterialOption, f64)>, Error>> =
            std::thread::scope(|s| {
                let handles: Vec<_> = rest_chunks
                    .iter()
                    .map(|chunk| {
                        s.spawn(move || {
                            eval_material_chunk(client, cropped_jpeg, chunk, false)
                                .map(|(_, scores)| scores)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .map_err(|_| Error::from("Material-Batch-Thread abgebrochen"))?
                    })
                    .collect()
            });
        for batch in rest_results {
            all_scores.extend(batch?);
        }
    }

    let mut selected = Vec::new();
    let mut uncertain = Vec::new();
    for (opt, prob) in all_scores {
        let entry = MaterialMatch {
            id: opt.id,
            label: opt.label.clone(),
            probability: prob,
        };
        if prob >= CONFIRMED_THRESHOLD {
            selected.push(entry);
        } else if prob > ABSENT_THRESHOLD {
            warnings.push(format!(
                "Material \"{}\" ist unsicher (p={prob:.2}) und wird nicht automatisch gesetzt.",
                opt.label
            ));
            uncertain.push(entry);
        }
    }

    if selected.is_empty() {
        eprintln!(
            "workflow: 🧵 Materialien (Jev): kein sicheres Material erkannt ({} geprüft)",
            options.len()
        );
    } else {
        let summary: Vec<String> = selected
            .iter()
            .map(|m| format!("{} ({:.0}%)", m.label, m.probability * 100.0))
            .collect();
        eprintln!(
            "workflow: 🧵 Materialien (Jev): {} ({} Optionen geprüft)",
            summary.join(", "),
            options.len()
        );
    }

    Ok((readable, readable_prob, selected, uncertain))
}

/// Minimal browser bridge interface for opening, toggling, and verifying
/// Vinted material checkboxes.
pub trait MaterialBridge {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error>;
    fn click_id(&mut self, target_id: &str) -> Result<DomSnapshot, Error>;
    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error>;
}

/// Live `MaterialBridge` adapter backed by `BridgeClient`.
pub struct LiveMaterialBridge<'a> {
    client: &'a BridgeClient,
    timeout: Duration,
}

impl<'a> LiveMaterialBridge<'a> {
    pub fn new(client: &'a BridgeClient, timeout: Duration) -> Self {
        Self { client, timeout }
    }
}

impl MaterialBridge for LiveMaterialBridge<'_> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        let outcome = self.client.exec(
            &BrowserCommand::InspectDom {
                note: note.to_owned(),
            },
            self.timeout,
        )?;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        outcome.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
    }

    fn click_id(&mut self, target_id: &str) -> Result<DomSnapshot, Error> {
        let outcome = self.client.exec(
            &BrowserCommand::Click {
                target: target_id.to_owned(),
                exact: true,
            },
            self.timeout,
        )?;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        outcome.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
    }

    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        let outcome = self.client.exec(
            &BrowserCommand::PressKey {
                key: key.to_owned(),
            },
            self.timeout,
        )?;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        outcome.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialApplyReport {
    pub analysis: MaterialAnalysis,
    pub clicked_ids: Vec<String>,
    pub already_checked_ids: Vec<String>,
    pub verified_labels: Vec<String>,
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
            "Vinted zeigt einen Fehler. Keine Materialauswahl, kein automatisches Neuladen.",
        );
    }
    Ok(())
}

/// Open Vinted's material dropdown (if closed), resolve confirmed materials
/// against the live checkbox options, click each unchecked target, verify
/// `checked == true` in the live DOM, and close the dropdown cleanly.
pub fn apply_materials_to_bridge<F>(
    bridge: &mut dyn MaterialBridge,
    mut resolve: F,
) -> Result<MaterialApplyReport, Error>
where
    F: FnMut(&[MaterialOption]) -> Result<MaterialAnalysis, Error>,
{
    let mut current = bridge.inspect("auto-materials-start")?;
    ensure_no_vinted_error(&current)?;

    if extract_material_options(&current).is_empty() {
        let _ = bridge.click_id(MATERIAL_TRIGGER_TESTID)?;
        current = bridge.inspect("auto-materials-opened")?;
        ensure_no_vinted_error(&current)?;
    }

    let options = extract_material_options(&current);
    if options.is_empty() {
        return Err(
            "Keine Material-Checkboxen im Live-DOM sichtbar (ist bereits eine Kategorie gewählt?)"
                .into(),
        );
    }

    let analysis = resolve(&options)?;
    let mut clicked_ids = Vec::new();
    let mut already_checked_ids = Vec::new();
    let mut verified_labels = Vec::new();

    if !analysis.selected.is_empty() {
        // Radix popovers can auto-close on focus loss while Jev runs; re-open if needed.
        current = bridge.inspect("auto-materials-before-clicks")?;
        ensure_no_vinted_error(&current)?;
        if extract_material_options(&current).is_empty() {
            let _ = bridge.click_id(MATERIAL_TRIGGER_TESTID)?;
            current = bridge.inspect("auto-materials-reopened")?;
            ensure_no_vinted_error(&current)?;
        }
    }

    for mat in &analysis.selected {
        let live_now = extract_material_options(&current);
        let Some(opt) = live_now.iter().find(|o| o.id == mat.id) else {
            return Err(format!(
                "Material-Checkbox {} (\"{}\") ist im geöffneten Menü nicht mehr vorhanden",
                mat.id, mat.label
            )
            .into());
        };
        if opt.checked {
            already_checked_ids.push(mat.id.clone());
            verified_labels.push(mat.label.clone());
            continue;
        }

        let _ = bridge.click_id(&mat.id)?;
        let after = bridge.inspect(&format!("auto-materials-after-{}", mat.id))?;
        ensure_no_vinted_error(&after)?;
        let verified = extract_material_options(&after)
            .into_iter()
            .find(|o| o.id == mat.id)
            .is_some_and(|o| o.checked);
        if !verified {
            return Err(format!(
                "Material \"{}\" ({}) blieb nach Klick deaktiviert; Abbruch ohne Wiederholung.",
                mat.label, mat.id
            )
            .into());
        }
        clicked_ids.push(mat.id.clone());
        verified_labels.push(mat.label.clone());
        current = after;
    }

    if !current.overlays.is_empty() {
        let _ = bridge.press_key("Escape")?;
        let after_close = bridge.inspect("auto-materials-closed")?;
        ensure_no_vinted_error(&after_close)?;
    }

    Ok(MaterialApplyReport {
        analysis,
        clicked_ids,
        already_checked_ids,
        verified_labels,
    })
}
