/// Boxes are (left, top, right-exclusive, bottom-exclusive) in oriented pixels.
#[derive(Clone, Copy)]
pub struct Detection {
    pub ruler: [u32; 4],
    pub garment: [u32; 4],
    /// Recognized tick positions and their printed values in centimeters.
    pub marks: [(u32, u32, f64); 2],
}

pub struct Plan {
    pub crop_top: u32,
    pub width_cm: f64,
    pub height_cm: f64,
}

pub fn measurement(
    (width, height): (u32, u32),
    detection: Detection,
) -> Result<Plan, &'static str> {
    for [l, t, r, b] in [detection.ruler, detection.garment] {
        if l >= r || t >= b || r > width || b > height {
            return Err("Box außerhalb des Bildes oder leer");
        }
    }
    let [l, t, r, b] = detection.ruler;
    let [left, top, right, bottom] = detection.garment;
    if b > top {
        return Err("Zuschnitt würde das Kleidungsstück treffen");
    }
    for (x, y, cm) in detection.marks {
        if x < l || x >= r || y < t || y >= b || !cm.is_finite() || cm < 0.0 {
            return Err("Ungültiger Skalenstrich");
        }
    }
    let [(x1, y1, a), (x2, y2, z)] = detection.marks;
    let span = f64::from(x1.abs_diff(x2)).hypot(f64::from(y1.abs_diff(y2)));
    let scale = (z - a).abs() / span;
    let width_cm = scale * f64::from(right - left);
    let height_cm = scale * f64::from(bottom - top);
    if !(width_cm.is_finite() && height_cm.is_finite() && scale > 0.) {
        return Err("Kein gültiger Maßstab");
    }
    Ok(Plan {
        crop_top: b,
        width_cm,
        height_cm,
    })
}
