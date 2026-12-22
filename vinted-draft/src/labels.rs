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
use crate::images::{JevPhoto, crop_label_jpeg, prepare_upload_jpeg};
use crate::usage::SendOnce;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};
use typesafe::{BoxQuestion, Choice, Image, Noul, Questions, blocking::Client, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[cfg(test)]
mod pipeline_tests;

const SCHEMA_VERSION: u8 = 1;
const CONFIRMED_THRESHOLD: f64 = 0.7;
const ABSENT_THRESHOLD: f64 = 0.3;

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
    scan_photos_internal(client, photos, true, None)
}

impl JevPhoto<'_> {
    /// A separately supplied overview must never replace a different listing photo.
    pub fn scan_listing_labels(&self, photos: &[PathBuf]) -> Result<PhotoTagScan, Error> {
        let first =
            (photos.first() == Some(&self.source)).then(|| (self.asset(), self.original_size));
        scan_photos_internal(self.client, photos, true, first)
    }
}

// Keep at most two decode/resize jobs ahead of the serial API consumer. In
// particular, a fast second decode must not change tie-breaking or send images
// after a failed request. Scoped threads finish local work before we return.
fn ordered_photos<T: Send>(
    photos: &[PathBuf],
    mut first: Option<T>,
    prepare: impl Fn(&Path) -> Result<T, Error> + Sync,
    mut consume: impl FnMut(&Path, T) -> Result<(), Error>,
) -> Result<(), Error> {
    std::thread::scope(|scope| {
        let prepare = &prepare;
        let mut remaining = photos.iter().skip(usize::from(first.is_some()));
        let mut jobs = std::collections::VecDeque::new();
        let mut fill = |jobs: &mut std::collections::VecDeque<_>| -> Result<(), Error> {
            for path in remaining.by_ref().take(2 - jobs.len()) {
                jobs.push_back(
                    std::thread::Builder::new().spawn_scoped(scope, move || prepare(path))?,
                );
            }
            Ok(())
        };
        fill(&mut jobs)?;
        for path in photos {
            let item = match first.take() {
                Some(cached) => cached,
                None => jobs
                    .pop_front()
                    .ok_or("Bildauftrag fehlt")?
                    .join()
                    .map_err(|_| "Bildaufbereitung abgebrochen")??,
            };
            fill(&mut jobs)?;
            consume(path, item)?;
        }
        Ok(())
    })
}

fn scan_photos_internal(
    client: &Client,
    photos: &[PathBuf],
    include_material: bool,
    first: Option<(Image, [u32; 2])>,
) -> Result<PhotoTagScan, Error> {
    let mut scan = PhotoTagScan::default();
    let mut material_hits = 0usize;
    let prepare = |path: &Path| -> Result<_, Error> {
        let _timer = crate::usage::ImageTimer::start("label_prepare");
        let prepared = prepare_upload_jpeg(path)?;
        Ok((
            Image::from_bytes(&prepared.jpeg_bytes)?,
            prepared.original_size,
        ))
    };
    ordered_photos(photos, first, prepare, |path, (image, original_size)| {
        let mut questions = Questions::new()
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
        if include_material {
            questions = questions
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
        }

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
                original_size,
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
                original_size,
                &mut scan.warnings,
            )?,
        );
        if include_material {
            let mat_prob = response
                .noul("material_label_present")
                .ok_or("Antwort ohne material_label_present")?
                .noul;
            if let Some(cand) = extract_candidate(
                &response,
                "material_label_present",
                "material_label_box",
                path,
                original_size,
                &mut scan.warnings,
            )? {
                material_hits += 1;
                update_best(&mut scan.material, Some(cand));
            } else if mat_prob > ABSENT_THRESHOLD && mat_prob < CONFIRMED_THRESHOLD {
                scan.warnings.push(format!(
                    "Unsichere Material-Etikett-Erkennung auf {} (p={mat_prob:.2}).",
                    path.display()
                ));
            }
        }
        Ok(())
    })?;
    if material_hits > 1 {
        scan.warnings.push(format!(
            "Mehrere Fotos mit Material-Etikett erkannt ({material_hits}); verwende den sichersten Treffer."
        ));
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
    let scan = scan_photos_internal(client, photos, false, None)?;
    warnings.extend(scan.warnings);
    Ok((scan.brand, scan.size))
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
    let cropped = crop_label_jpeg(&cand.photo_path, cand.box_px)?;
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
