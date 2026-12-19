//! Detect garment brand and size labels across listing photos in one bundled
//! Jev scan per photo, crop confirmed tags locally from the upright original,
//! and match them against live Vinted options.
//!
//! Because Jev is a closed-set Decision Model (not free-form OCR), size matching
//! works end-to-end against Vinted's live size grid (~13 options), while brand
//! matching checks Vinted's live top dropdown brands plus optional caller
//! candidates and preserves the cropped brand tag when the brand is outside
//! that candidate set.

use crate::analysis::MODEL;
use crate::images::{load_oriented, prepare_upload_jpeg};
use crate::usage::SendOnce;
use image::{DynamicImage, codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};
use typesafe::{BoxQuestion, Choice, Image, Noul, Questions, blocking::Client, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

const SCHEMA_VERSION: u8 = 1;
const CONFIRMED_THRESHOLD: f64 = 0.7;
const CROP_PADDING_RATIO: f64 = 0.12;
const MIN_CROP_EDGE_PX: u32 = 280;
const MAX_CROP_EDGE_PX: u32 = 1568;
const CROP_JPEG_QUALITY: u8 = 90;

#[derive(Debug, Clone, Default)]
pub struct LabelDetectConfig {
    pub brand_crop_out: Option<PathBuf>,
    pub size_crop_out: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LabelMatch {
    pub label: String,
    pub source_photo: String,
    pub label_box: [u32; 4],
    pub readable_probability: f64,
    pub fits_probability: f64,
    pub choice_probability: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrandSizeReport {
    pub schema_version: u8,
    pub provider: String,
    pub model: String,
    pub brand: Option<LabelMatch>,
    pub size: Option<LabelMatch>,
    pub brand_crop_path: Option<String>,
    pub size_crop_path: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TagCandidate {
    pub photo_path: PathBuf,
    pub probability: f64,
    pub box_px: [u32; 4],
}

/// Combined label-detection result from a single 6-question Jev scan per photo
/// (brand, size, and material labels).
#[derive(Debug, Clone, Default)]
pub struct PhotoTagScan {
    pub brand: Option<TagCandidate>,
    pub size: Option<TagCandidate>,
    pub material: Option<TagCandidate>,
    pub warnings: Vec<String>,
}

/// Scan all photos once, bundling brand, size, and material label detection
/// into a single 6-question Jev call per photo.
pub fn scan_photos_for_all_labels(
    client: &Client,
    photos: &[PathBuf],
) -> Result<PhotoTagScan, Error> {
    let mut scan = PhotoTagScan::default();
    for path in photos {
        let prepared = prepare_upload_jpeg(path)?;
        let image = Image::from_bytes(&prepared.jpeg_bytes)?;
        let questions = Questions::new()
            .with(
                "brand_label_present",
                Noul::new(
                    "Does `photo` show a garment brand label or printed brand name/logo on a tag?",
                ),
            )
            .with(
                "brand_label_box",
                BoxQuestion::new("Locate the garment brand label or brand logo in `photo`."),
            )
            .with(
                "size_label_present",
                Noul::new(
                    "Does `photo` show a garment tag or label with a printed clothing size (e.g. XS, S, M, L, XL, or a numeric size)?",
                ),
            )
            .with(
                "size_label_box",
                BoxQuestion::new(
                    "Locate the garment tag or label showing the printed size in `photo`.",
                ),
            )
            .with(
                "material_label_present",
                Noul::new(
                    "Does `photo` show a garment material or fiber-composition label (listing fabric materials, not just a brand logo or wash icons)?",
                ),
            )
            .with(
                "material_label_box",
                BoxQuestion::new(
                    "Locate the garment material/fiber-composition label in `photo`.",
                ),
            );

        let response = client
            .system_one(json!({ "photo": "img-tag-scan-01" }), questions)
            .model(MODEL)
            .image("img-tag-scan-01", image)
            .send_once("label_scan")?;

        update_best(
            &mut scan.brand,
            extract_candidate(
                &response,
                "brand_label_present",
                "brand_label_box",
                path,
                prepared.original_size,
                &mut scan.warnings,
            )?,
        );
        update_best(
            &mut scan.size,
            extract_candidate(
                &response,
                "size_label_present",
                "size_label_box",
                path,
                prepared.original_size,
                &mut scan.warnings,
            )?,
        );
        update_best(
            &mut scan.material,
            extract_candidate(
                &response,
                "material_label_present",
                "material_label_box",
                path,
                prepared.original_size,
                &mut scan.warnings,
            )?,
        );
    }
    Ok(scan)
}

/// Crop and match brand + size using a precomputed [`PhotoTagScan`] without
/// re-uploading full photos to Jev.
pub fn analyze_brand_and_size_with_scan(
    client: &Client,
    scan: &PhotoTagScan,
    brand_candidates: &[String],
    size_options: &[String],
    config: &LabelDetectConfig,
) -> Result<BrandSizeReport, Error> {
    let mut warnings = scan.warnings.clone();
    resolve_brand_and_size(
        client,
        scan.brand.as_ref(),
        scan.size.as_ref(),
        brand_candidates,
        size_options,
        config,
        &mut warnings,
    )
}

/// Scan all photos once (bundling brand + size label detection into one Jev
/// call per photo), crop confirmed tags locally, and match against the live
/// Vinted brand candidates and size grid.
pub fn analyze_brand_and_size(
    client: &Client,
    photos: &[PathBuf],
    brand_candidates: &[String],
    size_options: &[String],
    config: &LabelDetectConfig,
) -> Result<BrandSizeReport, Error> {
    let mut warnings = Vec::new();
    if photos.is_empty() {
        warnings.push("Keine Fotos für Marken-/Größenerkennung übergeben.".into());
        return Ok(empty_report(warnings));
    }

    let (best_brand, best_size) = scan_photos_for_tags(client, photos, &mut warnings)?;
    resolve_brand_and_size(
        client,
        best_brand.as_ref(),
        best_size.as_ref(),
        brand_candidates,
        size_options,
        config,
        &mut warnings,
    )
}

fn resolve_brand_and_size(
    client: &Client,
    best_brand: Option<&TagCandidate>,
    best_size: Option<&TagCandidate>,
    brand_candidates: &[String],
    size_options: &[String],
    config: &LabelDetectConfig,
    warnings: &mut Vec<String>,
) -> Result<BrandSizeReport, Error> {
    let (brand, brand_crop_path) = match best_brand {
        Some(cand) => resolve_tag(
            client,
            cand,
            brand_candidates,
            config.brand_crop_out.as_deref(),
            TagKind::Brand,
            warnings,
        )?,
        None => {
            warnings.push("Kein eindeutiges Marken-Etikett auf den Fotos erkannt.".into());
            (None, None)
        }
    };

    let (size, size_crop_path) = match best_size {
        Some(cand) => resolve_tag(
            client,
            cand,
            size_options,
            config.size_crop_out.as_deref(),
            TagKind::Size,
            warnings,
        )?,
        None => {
            warnings.push("Kein eindeutiges Größen-Etikett auf den Fotos erkannt.".into());
            (None, None)
        }
    };

    Ok(BrandSizeReport {
        schema_version: SCHEMA_VERSION,
        provider: "jev".into(),
        model: MODEL.into(),
        brand,
        size,
        brand_crop_path,
        size_crop_path,
        warnings: std::mem::take(warnings),
    })
}

fn empty_report(warnings: Vec<String>) -> BrandSizeReport {
    BrandSizeReport {
        schema_version: SCHEMA_VERSION,
        provider: "jev".into(),
        model: MODEL.into(),
        brand: None,
        size: None,
        brand_crop_path: None,
        size_crop_path: None,
        warnings,
    }
}

#[derive(Clone, Copy)]
enum TagKind {
    Brand,
    Size,
}

impl TagKind {
    fn key(self) -> &'static str {
        match self {
            Self::Brand => "brand",
            Self::Size => "size",
        }
    }

    fn german_name(self) -> &'static str {
        match self {
            Self::Brand => "Marke",
            Self::Size => "Größe",
        }
    }

    fn readable_prompt(self) -> &'static str {
        match self {
            Self::Brand => {
                "Is the brand name or logo on the garment label in `photo` clearly legible?"
            }
            Self::Size => "Is the printed garment size on the label in `photo` clearly legible?",
        }
    }

    fn fits_prompt(self, list: &str) -> String {
        match self {
            Self::Brand => format!(
                "Does the brand shown on the garment label in `photo` match one of these brands: {list}?"
            ),
            Self::Size => format!(
                "Does the printed garment size on the label in `photo` match one of these Vinted sizes: {list}?"
            ),
        }
    }

    fn choice_prompt(self) -> &'static str {
        match self {
            Self::Brand => {
                "Which single brand from the list matches the brand printed on the label in `photo`?"
            }
            Self::Size => {
                "Which single Vinted size matches the garment size printed on the label in `photo`?"
            }
        }
    }
}

fn scan_photos_for_tags(
    client: &Client,
    photos: &[PathBuf],
    warnings: &mut Vec<String>,
) -> Result<(Option<TagCandidate>, Option<TagCandidate>), Error> {
    let mut best_brand: Option<TagCandidate> = None;
    let mut best_size: Option<TagCandidate> = None;

    for path in photos {
        let prepared = prepare_upload_jpeg(path)?;
        let image = Image::from_bytes(&prepared.jpeg_bytes)?;
        let questions = Questions::new()
            .with(
                "brand_label_present",
                Noul::new(
                    "Does `photo` show a garment brand label or printed brand name/logo on a tag?",
                ),
            )
            .with(
                "brand_label_box",
                BoxQuestion::new("Locate the garment brand label or brand logo in `photo`."),
            )
            .with(
                "size_label_present",
                Noul::new(
                    "Does `photo` show a garment tag or label with a printed clothing size (e.g. XS, S, M, L, XL, or a numeric size)?",
                ),
            )
            .with(
                "size_label_box",
                BoxQuestion::new(
                    "Locate the garment tag or label showing the printed size in `photo`.",
                ),
            );

        let response = client
            .system_one(json!({ "photo": "img-tag-scan-01" }), questions)
            .model(MODEL)
            .image("img-tag-scan-01", image)
            .send_once("label_scan")?;

        update_best(
            &mut best_brand,
            extract_candidate(
                &response,
                "brand_label_present",
                "brand_label_box",
                path,
                prepared.original_size,
                warnings,
            )?,
        );
        update_best(
            &mut best_size,
            extract_candidate(
                &response,
                "size_label_present",
                "size_label_box",
                path,
                prepared.original_size,
                warnings,
            )?,
        );
    }

    Ok((best_brand, best_size))
}

fn extract_candidate(
    response: &typesafe::SystemOneResponse,
    present_key: &str,
    box_key: &str,
    path: &Path,
    size: [u32; 2],
    warnings: &mut Vec<String>,
) -> Result<Option<TagCandidate>, Error> {
    let prob = response
        .noul(present_key)
        .ok_or_else(|| format!("Antwort ohne {present_key}"))?
        .noul;
    if prob < CONFIRMED_THRESHOLD {
        return Ok(None);
    }
    let b = response
        .box_answer(box_key)
        .ok_or_else(|| format!("Antwort ohne {box_key}"))?
        .bounds;
    if ![b.left, b.top, b.right, b.bottom]
        .iter()
        .all(|n| (0.0..=1.0).contains(n))
    {
        warnings.push(format!("Ungültige {box_key} auf {}.", path.display()));
        return Ok(None);
    }
    let (l, t, r, bot) = b.to_pixels(size[0], size[1]);
    if l >= r || t >= bot {
        warnings.push(format!("Leere {box_key} auf {}.", path.display()));
        return Ok(None);
    }
    Ok(Some(TagCandidate {
        photo_path: path.to_path_buf(),
        probability: prob,
        box_px: [l, t, r, bot],
    }))
}

fn update_best(slot: &mut Option<TagCandidate>, next: Option<TagCandidate>) {
    if let Some(cand) = next {
        let replace = slot
            .as_ref()
            .is_none_or(|cur| cand.probability > cur.probability);
        if replace {
            *slot = Some(cand);
        }
    }
}

fn resolve_tag(
    client: &Client,
    cand: &TagCandidate,
    options: &[String],
    crop_out: Option<&Path>,
    kind: TagKind,
    warnings: &mut Vec<String>,
) -> Result<(Option<LabelMatch>, Option<String>), Error> {
    let cropped = crop_box_jpeg(&cand.photo_path, cand.box_px)?;
    let saved_path = if let Some(out) = crop_out {
        File::create_new(out)?.write_all(&cropped)?;
        Some(out.display().to_string())
    } else {
        None
    };

    if options.is_empty() {
        warnings.push(format!(
            "Keine Live-Optionen für {} vorhanden; Ausschnitt bleibt zur Prüfung.",
            kind.german_name()
        ));
        return Ok((None, saved_path));
    }

    let key = kind.key();
    let read_key = format!("{key}_readable");
    let fits_key = format!("{key}_fits");
    let labels: Vec<&str> = options.iter().map(String::as_str).collect();
    let image = Image::from_bytes(&cropped)?;
    let questions = Questions::new()
        .with(&read_key, Noul::new(kind.readable_prompt()))
        .with(&fits_key, Noul::new(kind.fits_prompt(&labels.join(", "))))
        .with(
            key,
            Choice::from_labels(kind.choice_prompt(), labels.iter().copied()),
        );

    let response = client
        .system_one(json!({ "photo": "img-tag-crop-01" }), questions)
        .model(MODEL)
        .image("img-tag-crop-01", image)
        .send_once(kind.german_name())?;

    let read_p = response
        .noul(&read_key)
        .ok_or_else(|| format!("Antwort ohne {read_key}"))?
        .noul;
    let fits_p = response
        .noul(&fits_key)
        .ok_or_else(|| format!("Antwort ohne {fits_key}"))?
        .noul;
    let choice = response
        .choice(key)
        .ok_or_else(|| format!("Antwort ohne {key}"))?;
    let choice_p = choice
        .probabilities
        .get(&choice.choice)
        .copied()
        .unwrap_or(0.0);

    if read_p < CONFIRMED_THRESHOLD {
        warnings.push(format!(
            "{}-Etikett nicht zuverlässig lesbar (p={read_p:.2}); Feld bleibt offen.",
            kind.german_name()
        ));
        return Ok((None, saved_path));
    }
    if fits_p < CONFIRMED_THRESHOLD || choice_p < CONFIRMED_THRESHOLD {
        warnings.push(format!(
            "{} nicht eindeutig in den angebotenen Optionen (fits={fits_p:.2}, choice={choice_p:.2}); Feld bleibt offen.",
            kind.german_name()
        ));
        return Ok((None, saved_path));
    }
    if !labels.contains(&choice.choice.as_str()) {
        return Ok((None, saved_path));
    }

    Ok((
        Some(LabelMatch {
            label: choice.choice.clone(),
            source_photo: cand.photo_path.display().to_string(),
            label_box: cand.box_px,
            readable_probability: read_p,
            fits_probability: fits_p,
            choice_probability: choice_p,
        }),
        saved_path,
    ))
}

fn crop_box_jpeg(photo_path: &Path, box_px: [u32; 4]) -> Result<Vec<u8>, Error> {
    let image = load_oriented(photo_path)?;
    let (w, h) = (image.width(), image.height());
    let [x0, y0, x1, y1] = box_px;
    if x0 >= x1 || y0 >= y1 || x1 > w || y1 > h {
        return Err("Etikett-Box liegt außerhalb der Bildgröße oder ist leer".into());
    }
    let pad_x = ((f64::from(x1 - x0) * CROP_PADDING_RATIO).round() as u32).max(8);
    let pad_y = ((f64::from(y1 - y0) * CROP_PADDING_RATIO).round() as u32).max(8);
    let (cl, cr) = expand_span(x0.saturating_sub(pad_x), (x1 + pad_x).min(w), w);
    let (ct, cb) = expand_span(y0.saturating_sub(pad_y), (y1 + pad_y).min(h), h);
    encode_crop(&image.crop_imm(cl, ct, cr - cl, cb - ct))
}

fn expand_span(start: u32, end: u32, max_len: u32) -> (u32, u32) {
    let cur = end.saturating_sub(start);
    let target = MIN_CROP_EDGE_PX.min(max_len);
    if cur >= target {
        return (start, end);
    }
    let deficit = target - cur;
    let mut new_start = start.saturating_sub(deficit / 2);
    let new_end = (new_start + target).min(max_len);
    if new_end - new_start < target {
        new_start = new_end.saturating_sub(target);
    }
    (new_start, new_end)
}

fn encode_crop(image: &DynamicImage) -> Result<Vec<u8>, Error> {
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
