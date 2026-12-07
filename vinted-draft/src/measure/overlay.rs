//! Visual verification overlay renderer for calibrated ruler marks and
//! arbitrary caller-supplied measurement spans.

use super::{CalibratedScale, Measurement};
use image::{DynamicImage, Rgb, RgbImage, codecs::png::PngEncoder};
use std::{fs::File, io::Write, path::Path};

type Error = Box<dyn std::error::Error + Send + Sync>;

// Relative stroke/marker sizing divisors (scaled proportionally to image width).
const STROKE_WIDTH_DIVISOR: u32 = 600;
const MIN_STROKE_RADIUS_PX: u32 = 2;
const MARKER_ARM_DIVISOR: u32 = 120;
const MIN_MARKER_ARM_PX: u32 = 8;

const RULER_COLOR: Rgb<u8> = Rgb([0, 220, 255]);
const MARKER_COLOR: Rgb<u8> = Rgb([255, 40, 40]);

// Distinct high-contrast line palette cycled across arbitrary measurement spans.
const SPAN_COLORS: &[Rgb<u8>] = &[
    Rgb([255, 220, 0]),
    Rgb([255, 60, 220]),
    Rgb([40, 230, 120]),
    Rgb([255, 140, 0]),
];

/// Render a verification PNG without overwriting an existing output file.
pub fn render_overlay(
    image: &DynamicImage,
    scale: Option<CalibratedScale>,
    measurements: &[Measurement],
    out_path: &Path,
) -> Result<(), Error> {
    let mut canvas = image.to_rgb8();
    let stroke = (canvas.width() / STROKE_WIDTH_DIVISOR).max(MIN_STROKE_RADIUS_PX) as i32;
    let arm = (canvas.width() / MARKER_ARM_DIVISOR).max(MIN_MARKER_ARM_PX) as i32;

    if let Some(s) = scale {
        draw_span(
            &mut canvas,
            s.mark_a,
            s.mark_b,
            stroke,
            arm,
            RULER_COLOR,
            RULER_COLOR,
        );
    }
    for (idx, m) in measurements.iter().enumerate() {
        let color = SPAN_COLORS[idx % SPAN_COLORS.len()];
        draw_span(&mut canvas, m.from, m.to, stroke, arm, color, MARKER_COLOR);
    }

    let mut png = Vec::new();
    DynamicImage::ImageRgb8(canvas).write_with_encoder(PngEncoder::new(&mut png))?;
    File::create_new(out_path)?.write_all(&png)?;
    Ok(())
}

fn draw_span(
    canvas: &mut RgbImage,
    from: [u32; 2],
    to: [u32; 2],
    stroke: i32,
    arm: i32,
    line_color: Rgb<u8>,
    marker_color: Rgb<u8>,
) {
    draw_line(
        canvas,
        from[0] as i32,
        from[1] as i32,
        to[0] as i32,
        to[1] as i32,
        stroke,
        line_color,
    );
    for pt in [from, to] {
        draw_crosshair(
            canvas,
            pt[0] as i32,
            pt[1] as i32,
            arm,
            stroke,
            marker_color,
        );
    }
}

fn fill_square(img: &mut RgbImage, cx: i32, cy: i32, radius: i32, color: Rgb<u8>) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    for y in (cy - radius).max(0)..=(cy + radius).min(h - 1) {
        for x in (cx - radius).max(0)..=(cx + radius).min(w - 1) {
            img.put_pixel(x as u32, y as u32, color);
        }
    }
}

fn draw_line(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, radius: i32, color: Rgb<u8>) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let x = (x0 as f64 + t * (x1 - x0) as f64).round() as i32;
        let y = (y0 as f64 + t * (y1 - y0) as f64).round() as i32;
        fill_square(img, x, y, radius, color);
    }
}

fn draw_crosshair(img: &mut RgbImage, cx: i32, cy: i32, arm: i32, thickness: i32, color: Rgb<u8>) {
    draw_line(img, cx - arm, cy, cx + arm, cy, thickness, color);
    draw_line(img, cx, cy - arm, cx, cy + arm, thickness, color);
}
