//! One overview photo in, reusable observations out. No browser actions or measurements.
use crate::classification::{Decision, Warning, classify};
use serde::Serialize;
use std::{fs::File, path::Path, process::Command};
use typesafe::{
    BoxQuestion, Choice, Image, Noul, Questions, SystemOneResponse, blocking::Client, json,
};

type Error = Box<dyn std::error::Error + Send + Sync>;
pub const MODEL: &str = "jev-1.14.0";

#[derive(Serialize)]
pub struct Analysis {
    schema_version: u8,
    provider: &'static str,
    model: &'static str,
    /// All coordinates refer to the full, EXIF-oriented source, not the upload thumbnail.
    image_size: [u32; 2],
    category: Option<&'static str>,
    subtype: Option<&'static str>,
    ruler_box: Option<[u32; 4]>,
    garment_box: Option<[u32; 4]>,
    warnings: Vec<String>,
}

fn dimensions(line: &[u8]) -> Result<[u32; 2], Error> {
    let (w, h) = std::str::from_utf8(line)?
        .split_once(' ')
        .ok_or("Ungültige Bildgröße")?;
    Ok([w.parse()?, h.parse()?])
}

/// Produce both dimensions and the sanitized payload from the same decoded frame.
/// Passing photo bytes on stdin also keeps file paths out of ImageMagick expressions.
fn prepare(photo: &Path) -> Result<([u32; 2], Image), Error> {
    let image = Command::new("magick")
        .args([
            "-[0]",
            "-auto-orient",
            "-format",
            "%w %h\\n",
            "-write",
            "info:-",
            "-resize",
            "1568x1568>",
            "-write",
            "info:-",
            "-strip",
            "-quality",
            "88",
            "jpeg:-",
        ])
        .stdin(File::open(photo)?)
        .output()?;
    if !image.status.success() {
        return Err("Foto konnte nicht gelesen werden (ImageMagick)".into());
    }
    let mut parts = image.stdout.splitn(3, |&b| b == b'\n');
    let original = dimensions(parts.next().unwrap_or_default())?;
    let upload = dimensions(parts.next().unwrap_or_default())?;
    if upload.iter().any(|d| !(280..=1568).contains(d)) {
        return Err(
            "Übersichtsbild nach Skalierung zu klein oder zu schmal (mindestens 280 px je Seite)"
                .into(),
        );
    }
    Ok((
        original,
        Image::from_bytes(parts.next().unwrap_or_default())?,
    ))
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
    if p < 0.7 {
        warnings.push(format!(
            "{id}_{}",
            if p <= 0.3 {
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
        schema_version: 1,
        provider: "jev",
        model: MODEL,
        image_size,
        category: classification.category,
        subtype: classification.subtype,
        ruler_box,
        garment_box,
        warnings,
    })
}
