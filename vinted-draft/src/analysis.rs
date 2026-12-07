//! One overview photo in, reusable observations out. No browser actions or measurements.
use crate::classification::{Decision, Warning, classify};
use crate::images::load_oriented;
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::path::Path;
use typesafe::{
    BoxQuestion, Choice, Image, Noul, Questions, SystemOneResponse, blocking::Client, json,
};

type Error = Box<dyn std::error::Error + Send + Sync>;
pub const MODEL: &str = "jev-1.14.0";
const SCHEMA_VERSION: u8 = 1;
const MIN_UPLOAD_EDGE: u32 = 280;
const MAX_UPLOAD_EDGE: u32 = 1568;
const UPLOAD_JPEG_QUALITY: u8 = 88;
const PRESENCE_CONFIRMED_THRESHOLD: f64 = 0.7;
const PRESENCE_ABSENT_THRESHOLD: f64 = 0.3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Analysis {
    pub schema_version: u8,
    pub provider: String,
    pub model: String,
    /// All coordinates refer to the full, EXIF-oriented source, not the upload thumbnail.
    pub image_size: [u32; 2],
    pub category: Option<String>,
    pub subtype: Option<String>,
    pub ruler_box: Option<[u32; 4]>,
    pub garment_box: Option<[u32; 4]>,
    pub warnings: Vec<String>,
}

/// Produce both oriented original dimensions and a metadata-free upload JPEG
/// from the same decoded frame.
fn prepare(photo: &Path) -> Result<([u32; 2], Image), Error> {
    let image = load_oriented(photo)?;
    let original = [image.width(), image.height()];
    // Shrink large photos proportionally to fit within MAX_UPLOAD_EDGE, but never upscale smaller ones.
    let upload = if original[0] > MAX_UPLOAD_EDGE || original[1] > MAX_UPLOAD_EDGE {
        image.resize(MAX_UPLOAD_EDGE, MAX_UPLOAD_EDGE, FilterType::CatmullRom)
    } else {
        image
    };
    if [upload.width(), upload.height()]
        .iter()
        .any(|d| !(MIN_UPLOAD_EDGE..=MAX_UPLOAD_EDGE).contains(d))
    {
        return Err(
            "Übersichtsbild nach Skalierung zu klein oder zu schmal (mindestens 280 px je Seite)"
                .into(),
        );
    }
    // Encoding through a fresh JpegEncoder drops EXIF, XMP, and comment segments automatically.
    let mut jpeg = Vec::new();
    upload.write_with_encoder(JpegEncoder::new_with_quality(
        &mut jpeg,
        UPLOAD_JPEG_QUALITY,
    ))?;
    Ok((original, Image::from_bytes(&jpeg)?))
}

fn localized(
    response: &SystemOneResponse,
    id: &str,
    size: [u32; 2],
    warnings: &mut Vec<String>,
) -> Result<Option<[u32; 4]>, Error> {
    let p = response
        .noul(&format!("{id}_present"))
        .ok_or("Präsenz-Antwort fehlt")?
        .noul;
    if !(0.0..=1.0).contains(&p) {
        return Err("Ungültige Präsenz-Wahrscheinlichkeit".into());
    }
    // Box questions always pick a location, even in a picture without a ruler.
    if p < PRESENCE_CONFIRMED_THRESHOLD {
        warnings.push(format!(
            "{id}_{}",
            if p <= PRESENCE_ABSENT_THRESHOLD {
                "not_detected"
            } else {
                "unconfirmed"
            }
        ));
        return Ok(None);
    }
    let b = response.box_answer(id).ok_or("Box-Antwort fehlt")?.bounds;
    if [b.left, b.top, b.right, b.bottom]
        .iter()
        .all(|n| (0.0..=1.0).contains(n))
    {
        let (l, t, r, b) = b.to_pixels(size[0], size[1]);
        if l < r && t < b {
            return Ok(Some([l, t, r, b]));
        }
    }
    warnings.push(format!("{id}_invalid_box"));
    Ok(None)
}

pub fn analyze(client: &Client, photo: &Path) -> Result<Analysis, Error> {
    let (image_size, image) = prepare(photo)?;
    let mut first = true;
    let (mut warnings, mut ruler_box, mut garment_box) = (Vec::new(), None, None);
    let classification = classify(|labels| {
        let mut questions = Questions::new()
            .with(
                "fits",
                Noul::new(format!(
                    "Is the item in `photo` one of these types: {}?",
                    labels.join(", ")
                )),
            )
            .with(
                "label",
                Choice::from_labels(
                    "Which type describes the item in `photo`?",
                    labels.iter().copied(),
                ),
            );
        if first {
            let ruler = BoxQuestion::new("Locate the entire folding measuring ruler in `photo`.");
            let garment = BoxQuestion::new(
                "Locate the entire clothing or footwear item in `photo`, including sleeves if present.",
            );
            questions = questions
                .with(
                    "ruler_present",
                    Noul::new("Is a folding measuring ruler visible in `photo`?"),
                )
                .with("ruler", ruler)
                .with(
                    "garment_present",
                    Noul::new("Is a clothing or footwear item visible in `photo`?"),
                )
                .with("garment", garment);
        }
        let response = client
            .system_one(json!({"photo":"img-overview-01"}), questions)
            .model(MODEL)
            .image("img-overview-01", image.clone())
            .retry(typesafe::RetryPolicy::none())
            .send()
            // Some SDK errors include request/response data. Keep photo bytes and secrets out of logs.
            .map_err(|err| match err.status() {
                Some(status) => format!("Jev-Anfrage fehlgeschlagen (HTTP {status})"),
                None => "Jev-Anfrage fehlgeschlagen (Verbindung oder Antwortformat prüfen)".into(),
            })?;
        if first {
            ruler_box = localized(&response, "ruler", image_size, &mut warnings)?;
            garment_box = localized(&response, "garment", image_size, &mut warnings)?;
            first = false;
        }
        let label = response.choice("label").ok_or("Kategorie-Antwort fehlt")?;
        Ok(Decision {
            label: label.choice.clone(),
            probability: label
                .probability(&label.choice)
                .ok_or("Choice-Wahrscheinlichkeit fehlt")?,
            fit: response.noul("fits").ok_or("Noul-Antwort fehlt")?.noul,
        })
    })?;
    if let Some(w) = classification.warning {
        warnings.push(
            match w {
                Warning::CategoryUnconfirmed => "category_unconfirmed",
                Warning::SubtypeUnconfirmed => "subtype_unconfirmed",
            }
            .into(),
        );
    }
    if let (Some(r), Some(g)) = (ruler_box, garment_box)
        && r[3] >= g[1]
    {
        warnings.push("no_safe_top_crop".into());
    }
    Ok(Analysis {
        schema_version: SCHEMA_VERSION,
        provider: "jev".into(),
        model: MODEL.into(),
        image_size,
        category: classification.category.map(str::to_owned),
        subtype: classification.subtype.map(str::to_owned),
        ruler_box,
        garment_box,
        warnings,
    })
}
