//! Deterministic scale calibration from two labeled ruler marks and
//! pixel-to-centimeter conversion for arbitrary measurement spans.
//!
//! A Vision LLM or agent supplies two readable ruler ticks (`ruler_marks`) plus
//! whichever measurement spans a Vinted category form requires (`spans`). Rust
//! validates all coordinates, computes exact Euclidean distances in centimeters,
//! and optionally renders a visual verification overlay — with zero hardcoded
//! computer-vision thresholds or garment heuristics.

pub mod bridge;
pub mod grid;
pub mod overlay;
#[cfg(test)]
mod properties;
pub mod provider;

pub use overlay::render_overlay;

use crate::analysis::Analysis;
use crate::images::load_oriented;
use serde::{Deserialize, Serialize};
use std::path::Path;

type Error = Box<dyn std::error::Error + Send + Sync>;

const SCHEMA_VERSION: u8 = 1;
const MIN_SPAN_LENGTH_PX: f64 = 1.0;

/// Coordinate system used for externally supplied anchor points.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoordSpace {
    /// Pixel coordinates in the EXIF-oriented full-resolution photo.
    #[default]
    Pixels,
    /// Normalized coordinates in `0.0..=1.0` relative to oriented photo dimensions.
    Normalized,
}

/// One labeled tick mark on the ruler read by a Vision LLM or human caller.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RulerMark {
    pub at: [f64; 2],
    pub cm: f64,
    #[serde(default)]
    pub space: CoordSpace,
}

/// One named pair of anchor points proposed by a Vision LLM, agent, or caller.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointSpanRequest {
    pub label: String,
    pub from: [f64; 2],
    pub to: [f64; 2],
    #[serde(default)]
    pub space: CoordSpace,
}

/// Input payload for `measure_overview`, typically produced by an upstream Vision LLM.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MeasureInput {
    pub ruler_marks: Option<[RulerMark; 2]>,
    #[serde(default)]
    pub spans: Vec<PointSpanRequest>,
}

/// Validated ruler calibration derived from two labeled marks.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CalibratedScale {
    pub px_per_cm: f64,
    pub mark_a: [u32; 2],
    pub mark_b: [u32; 2],
}

impl CalibratedScale {
    pub fn px_to_cm(self, distance_px: f64) -> f64 {
        distance_px / self.px_per_cm
    }
}

/// One deterministically converted measurement entry in the output report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Measurement {
    pub label: String,
    pub value_cm: Option<f64>,
    pub value_px: f64,
    pub from: [u32; 2],
    pub to: [u32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeasurementReport {
    pub schema_version: u8,
    pub image_size: [u32; 2],
    pub category: Option<String>,
    pub subtype: Option<String>,
    pub px_per_cm: Option<f64>,
    pub measurements: Vec<Measurement>,
    pub warnings: Vec<String>,
}

/// Validate `analysis.image_size` against the EXIF-oriented photo, calibrate
/// `px_per_cm` from two labeled ruler marks, convert all valid spans into cm,
/// and optionally render a verification overlay PNG.
pub fn measure_overview(
    photo: &Path,
    analysis: &Analysis,
    input: &MeasureInput,
    overlay_out: Option<&Path>,
) -> Result<MeasurementReport, Error> {
    let _timer = crate::usage::ImageTimer::start("measure");
    let image = load_oriented(photo)?;
    let image_size = [image.width(), image.height()];
    if image_size != analysis.image_size {
        return Err(format!(
            "Bildgröße {:?} stimmt nicht mit analysis.json ({:?}) überein",
            image_size, analysis.image_size
        )
        .into());
    }

    let mut warnings = Vec::new();
    let scale = calibrate_from_marks(input.ruler_marks.as_ref(), image_size, &mut warnings);
    let measurements = resolve_spans(&input.spans, image_size, scale, &mut warnings);

    if let Some(out_path) = overlay_out {
        render_overlay(&image, scale, &measurements, out_path)?;
    }

    Ok(MeasurementReport {
        schema_version: SCHEMA_VERSION,
        image_size,
        category: None,
        subtype: None,
        px_per_cm: scale.map(|s| round_decimals(s.px_per_cm, 2)),
        measurements,
        warnings,
    })
}

fn calibrate_from_marks(
    marks: Option<&[RulerMark; 2]>,
    image_size: [u32; 2],
    warnings: &mut Vec<String>,
) -> Option<CalibratedScale> {
    let Some([a, b]) = marks else {
        warnings.push("ruler_marks_missing".into());
        return None;
    };
    let Some(scale) = try_calibrate_marks(a, b, image_size) else {
        warnings.push("invalid_ruler_marks".into());
        return None;
    };
    Some(scale)
}

fn try_calibrate_marks(
    a: &RulerMark,
    b: &RulerMark,
    image_size: [u32; 2],
) -> Option<CalibratedScale> {
    if !a.cm.is_finite() || !b.cm.is_finite() || a.cm < 0.0 || b.cm < 0.0 {
        return None;
    }
    let delta_cm = (b.cm - a.cm).abs();
    if delta_cm <= 0.0 {
        return None;
    }
    let pa = to_pixel_coords(a.at, a.space, image_size)?;
    let pb = to_pixel_coords(b.at, b.space, image_size)?;
    let dist_px = (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
    if dist_px < MIN_SPAN_LENGTH_PX {
        return None;
    }
    let px_per_cm = dist_px / delta_cm;
    px_per_cm.is_finite().then(|| CalibratedScale {
        px_per_cm,
        mark_a: to_u32_point(pa, image_size),
        mark_b: to_u32_point(pb, image_size),
    })
}

fn resolve_spans(
    spans: &[PointSpanRequest],
    image_size: [u32; 2],
    scale: Option<CalibratedScale>,
    warnings: &mut Vec<String>,
) -> Vec<Measurement> {
    let mut resolved = Vec::with_capacity(spans.len());
    for req in spans {
        let Some((from_px, to_px)) = validate_span(req, image_size) else {
            warnings.push(format!("invalid_points:{}", req.label));
            continue;
        };
        let value_px = (to_px[0] - from_px[0]).hypot(to_px[1] - from_px[1]);
        if value_px < MIN_SPAN_LENGTH_PX {
            warnings.push(format!("invalid_points:{}", req.label));
            continue;
        }
        // Even finite marks can make the division overflow or round to zero.
        let value_cm = scale.and_then(|s| {
            let cm = round_decimals(s.px_to_cm(value_px), 1);
            if cm.is_finite() && cm > 0.0 {
                Some(cm)
            } else {
                warnings.push(format!("invalid_centimeters:{}", req.label));
                None
            }
        });
        resolved.push(Measurement {
            label: req.label.clone(),
            value_cm,
            value_px: round_decimals(value_px, 1),
            from: to_u32_point(from_px, image_size),
            to: to_u32_point(to_px, image_size),
        });
    }
    resolved
}

fn validate_span(req: &PointSpanRequest, image_size: [u32; 2]) -> Option<([f64; 2], [f64; 2])> {
    if req.label.trim().is_empty() {
        return None;
    }
    let from = to_pixel_coords(req.from, req.space, image_size)?;
    let to = to_pixel_coords(req.to, req.space, image_size)?;
    Some((from, to))
}

fn to_pixel_coords(point: [f64; 2], space: CoordSpace, [w, h]: [u32; 2]) -> Option<[f64; 2]> {
    let [x, y] = point;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    match space {
        CoordSpace::Pixels => {
            let valid = (0.0..=f64::from(w)).contains(&x) && (0.0..=f64::from(h)).contains(&y);
            valid.then_some([x, y])
        }
        CoordSpace::Normalized => {
            let valid = (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y);
            valid.then_some([x * f64::from(w), y * f64::from(h)])
        }
    }
}

fn to_u32_point([x, y]: [f64; 2], [w, h]: [u32; 2]) -> [u32; 2] {
    [
        (x.round() as u32).min(w.saturating_sub(1)),
        (y.round() as u32).min(h.saturating_sub(1)),
    ]
}

fn round_decimals(value: f64, places: i32) -> f64 {
    let factor = 10.0_f64.powi(places);
    let scaled = value * factor;
    if scaled.is_finite() {
        scaled.round() / factor
    } else {
        value
    }
}
