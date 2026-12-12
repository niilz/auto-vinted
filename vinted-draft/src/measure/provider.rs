//! Late-stage measurement provider invoked ONLY after Vinted's chosen category
//! reveals which `measurement-*--input` fields are actually needed.

use super::{
    MeasureInput, Measurement,
    bridge::{MeasurementField, MeasurementGuide},
    measure_overview, render_overlay,
};
use crate::analysis::{Analysis, MODEL};
use crate::images::{load_oriented, prepare_upload_jpeg};
use image::DynamicImage;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use typesafe::{BoxQuestion, Image, Noul, Questions, blocking::Client, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

const CONFIRMED_THRESHOLD: f64 = 0.7;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProvidedMeasurements {
    pub values_cm: BTreeMap<String, f64>,
    pub warnings: Vec<String>,
}

/// Pluggable measurement oracle called after category selection with the exact
/// live `measurement-*--input` fields unlocked by Vinted.
pub trait MeasurementProvider {
    fn measure_required(
        &mut self,
        required_fields: &[MeasurementField],
    ) -> Result<ProvidedMeasurements, Error>;

    /// Variant that also passes Vinted's live "Ratgeber zum Ausmessen" guide
    /// (category-specific instructions + diagram image URLs) when available.
    fn measure_required_with_guide(
        &mut self,
        required_fields: &[MeasurementField],
        _guide: Option<&MeasurementGuide>,
    ) -> Result<ProvidedMeasurements, Error> {
        self.measure_required(required_fields)
    }
}

/// Jev `BoxQuestion` measurement provider backed by a pre-calibrated scale
/// (`px_per_cm`) on the upright overview photo. Bundles all required fields
/// into a single Jev request and optionally renders a verification overlay PNG.
pub struct JevMeasurementProvider<'a> {
    client: &'a Client,
    oriented: DynamicImage,
    original_size: [u32; 2],
    image: Image,
    px_per_cm: f64,
    overlay_out: Option<PathBuf>,
}

impl<'a> JevMeasurementProvider<'a> {
    pub fn new(
        client: &'a Client,
        photo: &Path,
        px_per_cm: f64,
        overlay_out: Option<PathBuf>,
    ) -> Result<Self, Error> {
        if !px_per_cm.is_finite() || px_per_cm <= 0.0 {
            return Err("px_per_cm muss eine positive endliche Zahl sein".into());
        }
        let prepared = prepare_upload_jpeg(photo)?;
        let image = Image::from_bytes(&prepared.jpeg_bytes)?;
        Ok(Self {
            client,
            oriented: prepared.oriented,
            original_size: prepared.original_size,
            image,
            px_per_cm,
            overlay_out,
        })
    }
}

fn is_horizontal_span(field: &MeasurementField) -> bool {
    let combined = format!("{} {}", field.key, field.display_name).to_lowercase();
    combined.contains("width")
        || combined.contains("weite")
        || combined.contains("breite")
        || combined.contains("waist")
        || combined.contains("bund")
        || combined.contains("brust")
        || combined.contains("schulter")
}

fn box_prompt_for_field(field: &MeasurementField) -> String {
    let lower = field.display_name.to_lowercase();
    if lower.contains("schulter") {
        "Locate the horizontal shoulder-to-shoulder span between the left and right shoulder seams of the garment in `photo` (excluding the sleeves).".into()
    } else if lower.contains("länge") || lower.contains("laenge") || field.key == "length" {
        "Locate the vertical top-to-bottom length span of the garment in `photo` (from the top shoulder/collar edge down to the bottom hem).".into()
    } else if is_horizontal_span(field) {
        format!(
            "Locate the horizontal measurement span for \"{}\" on the garment in `photo`.",
            field.display_name
        )
    } else {
        format!(
            "Locate the vertical measurement span for \"{}\" on the garment in `photo`.",
            field.display_name
        )
    }
}

impl MeasurementProvider for JevMeasurementProvider<'_> {
    fn measure_required(
        &mut self,
        required_fields: &[MeasurementField],
    ) -> Result<ProvidedMeasurements, Error> {
        if required_fields.is_empty() {
            return Ok(ProvidedMeasurements::default());
        }

        let mut questions = Questions::new();
        for field in required_fields {
            let vis_key = format!("{}_visible", field.key);
            let box_key = format!("{}_span", field.key);
            questions = questions
                .with(
                    vis_key,
                    Noul::new(format!(
                        "Are both endpoints needed to measure \"{}\" clearly visible on the garment in `photo`?",
                        field.display_name
                    )),
                )
                .with(box_key, BoxQuestion::new(box_prompt_for_field(field)));
        }

        let response = self
            .client
            .system_one(json!({ "photo": "img-measure-01" }), questions)
            .model(MODEL)
            .image("img-measure-01", self.image.clone())
            .retry(typesafe::RetryPolicy::none())
            .send()
            .map_err(|err| format!("Jev-Mess-Anfrage fehlgeschlagen: {err}"))?;

        let mut values_cm = BTreeMap::new();
        let mut warnings = Vec::new();
        let mut overlay_entries = Vec::new();

        for field in required_fields {
            let vis_key = format!("{}_visible", field.key);
            let box_key = format!("{}_span", field.key);
            let vis = response
                .noul(&vis_key)
                .ok_or_else(|| format!("Antwort ohne {vis_key}"))?
                .noul;
            if vis < CONFIRMED_THRESHOLD {
                warnings.push(format!(
                    "Messpunkte für \"{}\" auf dem Foto unsicher (p={vis:.2}); Feld bleibt offen.",
                    field.display_name
                ));
                continue;
            }
            let b = response
                .box_answer(&box_key)
                .ok_or_else(|| format!("Antwort ohne {box_key}"))?
                .bounds;
            if ![b.left, b.top, b.right, b.bottom]
                .iter()
                .all(|n| (0.0..=1.0).contains(n))
            {
                warnings.push(format!(
                    "Ungültige Mess-Box für \"{}\".",
                    field.display_name
                ));
                continue;
            }
            let (l, t, r, bot) = b.to_pixels(self.original_size[0], self.original_size[1]);
            if l >= r || t >= bot {
                warnings.push(format!("Leere Mess-Box für \"{}\".", field.display_name));
                continue;
            }

            let (from, to, span_px) = if is_horizontal_span(field) {
                let mid_y = u32::midpoint(t, bot);
                ([l, mid_y], [r, mid_y], f64::from(r - l))
            } else {
                let mid_x = u32::midpoint(l, r);
                ([mid_x, t], [mid_x, bot], f64::from(bot - t))
            };
            let cm = span_px / self.px_per_cm;
            values_cm.insert(field.display_name.clone(), cm);
            overlay_entries.push(Measurement {
                label: field.display_name.clone(),
                value_cm: Some(cm),
                value_px: span_px,
                from,
                to,
            });
        }

        if let Some(out) = &self.overlay_out
            && !overlay_entries.is_empty()
        {
            render_overlay(&self.oriented, None, &overlay_entries, out)?;
        }

        Ok(ProvidedMeasurements {
            values_cm,
            warnings,
        })
    }
}

/// Garment-agnostic external command `MeasurementProvider` (`--measure-cmd`).
///
/// Invoked only AFTER category selection reveals which `measurement-*--input`
/// fields Vinted actually requires (e.g. `Schulterweite` + `Länge` for tops,
/// `Bundweite` + `Innenbeinlänge` for trousers, etc.). Sends `{ photo,
/// image_size, ruler_box, required_fields }` as JSON on `stdin`, parses a
/// `MeasureInput` (`ruler_marks` + `spans`) from `stdout`, and runs Rust's
/// deterministic `measure_overview` calibration + optional overlay renderer.
pub struct CommandMeasurementProvider {
    command: String,
    photo: PathBuf,
    analysis: Option<Analysis>,
    overlay_out: Option<PathBuf>,
}

impl CommandMeasurementProvider {
    pub fn new(
        command: String,
        photo: PathBuf,
        analysis: Option<Analysis>,
        overlay_out: Option<PathBuf>,
    ) -> Self {
        Self {
            command,
            photo,
            analysis,
            overlay_out,
        }
    }
}

impl MeasurementProvider for CommandMeasurementProvider {
    fn measure_required(
        &mut self,
        required_fields: &[MeasurementField],
    ) -> Result<ProvidedMeasurements, Error> {
        self.measure_required_with_guide(required_fields, None)
    }

    fn measure_required_with_guide(
        &mut self,
        required_fields: &[MeasurementField],
        guide: Option<&MeasurementGuide>,
    ) -> Result<ProvidedMeasurements, Error> {
        if required_fields.is_empty() {
            return Ok(ProvidedMeasurements::default());
        }

        let analysis = match &self.analysis {
            Some(existing) => existing.clone(),
            None => {
                let img = load_oriented(&self.photo)?;
                Analysis {
                    schema_version: 1,
                    provider: "external".into(),
                    model: "external".into(),
                    image_size: [img.width(), img.height()],
                    category: None,
                    subtype: None,
                    ruler_box: None,
                    garment_box: None,
                    warnings: Vec::new(),
                }
            }
        };

        let request_payload = json!({
            "schema_version": 1,
            "photo": self.photo.display().to_string(),
            "image_size": analysis.image_size,
            "ruler_box": analysis.ruler_box,
            "required_fields": required_fields,
            "measurement_guide": guide,
        });

        let mut child = Command::new("sh")
            .arg("-c")
            .arg(&self.command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| format!("Mess-Kommando konnte nicht gestartet werden: {err}"))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(serde_json::to_string(&request_payload)?.as_bytes())?;
        }

        let output = child.wait_with_output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "Externes Mess-Kommando fehlgeschlagen ({}): {}",
                output.status,
                stderr.trim()
            )
            .into());
        }

        let input: MeasureInput = serde_json::from_slice(&output.stdout).map_err(|err| {
            format!("Ungültiges MeasureInput-JSON vom externen Mess-Kommando: {err}")
        })?;

        let report = measure_overview(&self.photo, &analysis, &input, self.overlay_out.as_deref())?;
        let mut values_cm = BTreeMap::new();
        for m in &report.measurements {
            if let Some(cm) = m.value_cm
                && cm.is_finite()
                && cm > 0.0
            {
                values_cm.insert(m.label.clone(), cm);
            }
        }

        Ok(ProvidedMeasurements {
            values_cm,
            warnings: report.warnings,
        })
    }
}
