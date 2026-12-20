//! Pure-Rust coordinate-grid crop renderer for Vision-LLM measurement reading.
//!
//! Renders crisp original-photo pixel coordinate grids (yellow = X, cyan = Y)
//! directly via the `image` crate and an embedded 5x7 bitmap digit font —
//! zero Python, zero ImageMagick, zero external dependencies.

use crate::images::load_oriented;
use image::{DynamicImage, Rgb, RgbImage, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

type Error = Box<dyn std::error::Error + Send + Sync>;

const YELLOW: Rgb<u8> = Rgb([255, 255, 0]);
const CYAN: Rgb<u8> = Rgb([0, 255, 255]);
const MINOR_AMBER: Rgb<u8> = Rgb([255, 195, 0]);
const BLACK: Rgb<u8> = Rgb([0, 0, 0]);

/// Compact 5x7 bitmap glyphs for digits `0`..=`9` (each u8 row uses bits 4..=0).
const DIGIT_FONT: [[u8; 7]; 10] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E], // 0
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // 1
    [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F], // 2
    [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E], // 3
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02], // 4
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // 5
    [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E], // 6
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // 7
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E], // 8
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C], // 9
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridImageArtifact {
    pub role: String,
    pub path: String,
    pub crop_box: [u32; 4],
    pub major_step_px: u32,
}

fn blend_pixel(img: &mut RgbImage, x: u32, y: u32, color: Rgb<u8>, alpha: f32) {
    if x >= img.width() || y >= img.height() {
        return;
    }
    let dst = img.get_pixel_mut(x, y);
    for c in 0..3 {
        let blended = dst.0[c] as f32 * (1.0 - alpha) + color.0[c] as f32 * alpha;
        dst.0[c] = blended.round().clamp(0.0, 255.0) as u8;
    }
}

fn fill_rect(img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, color: Rgb<u8>) {
    let x_end = x0.saturating_add(w).min(img.width());
    let y_end = y0.saturating_add(h).min(img.height());
    for y in y0..y_end {
        for x in x0..x_end {
            img.put_pixel(x, y, color);
        }
    }
}

fn draw_number_badge(img: &mut RgbImage, x: u32, y: u32, value: u32, fg: Rgb<u8>) {
    let text = value.to_string();
    let scale = 2u32;
    let char_w = 5 * scale;
    let char_h = 7 * scale;
    let gap = 2u32;
    let pad = 3u32;
    let total_w = (text.len() as u32) * (char_w + gap) + pad * 2;
    let total_h = char_h + pad * 2;
    fill_rect(img, x, y, total_w, total_h, BLACK);

    let mut cursor_x = x + pad;
    let origin_y = y + pad;
    for b in text.bytes() {
        if !b.is_ascii_digit() {
            continue;
        }
        let glyph = &DIGIT_FONT[(b - b'0') as usize];
        for (row_idx, &bits) in glyph.iter().enumerate() {
            for col_idx in 0..5u32 {
                if (bits & (1 << (4 - col_idx))) != 0 {
                    fill_rect(
                        img,
                        cursor_x + col_idx * scale,
                        origin_y + (row_idx as u32) * scale,
                        scale,
                        scale,
                        fg,
                    );
                }
            }
        }
        cursor_x += char_w + gap;
    }
}

fn render_single_grid(
    oriented: &DynamicImage,
    crop_box: [u32; 4],
    major: u32,
    minor: u32,
    scale: f64,
    out_path: &Path,
) -> Result<(), Error> {
    let [x0, y0, x1, y1] = crop_box;
    let w = x1.saturating_sub(x0).max(1);
    let h = y1.saturating_sub(y0).max(1);
    let sw = ((w as f64) * scale).round().max(1.0) as u32;
    let sh = ((h as f64) * scale).round().max(1.0) as u32;

    let mut canvas = oriented
        .crop_imm(x0, y0, w, h)
        .resize_exact(sw, sh, FilterType::Lanczos3)
        .to_rgb8();

    // Minor grid lines (semi-transparent amber)
    let first_x = x0.div_ceil(minor) * minor;
    let mut gx = first_x;
    while gx <= x1 {
        if !gx.is_multiple_of(major) {
            let px = (((gx - x0) as f64) * scale).round() as u32;
            for py in 0..sh {
                blend_pixel(&mut canvas, px, py, MINOR_AMBER, 0.35);
            }
        }
        gx += minor;
    }
    let first_y = y0.div_ceil(minor) * minor;
    let mut gy = first_y;
    while gy <= y1 {
        if !gy.is_multiple_of(major) {
            let py = (((gy - y0) as f64) * scale).round() as u32;
            for px in 0..sw {
                blend_pixel(&mut canvas, px, py, MINOR_AMBER, 0.35);
            }
        }
        gy += minor;
    }

    // Major X lines (yellow) + top coordinate badges
    let mut mx = x0.div_ceil(major) * major;
    while mx <= x1 {
        let px = (((mx - x0) as f64) * scale).round() as u32;
        for py in 0..sh {
            blend_pixel(&mut canvas, px, py, YELLOW, 0.85);
            blend_pixel(&mut canvas, px.saturating_add(1), py, YELLOW, 0.85);
        }
        draw_number_badge(&mut canvas, px.saturating_add(3), 2, mx, YELLOW);
        mx += major;
    }

    // Major Y lines (cyan) + left coordinate badges
    let mut my = y0.div_ceil(major) * major;
    while my <= y1 {
        let py = (((my - y0) as f64) * scale).round() as u32;
        for px in 0..sw {
            blend_pixel(&mut canvas, px, py, CYAN, 0.85);
            blend_pixel(&mut canvas, px, py.saturating_add(1), CYAN, 0.85);
        }
        draw_number_badge(&mut canvas, 2, py.saturating_add(3), my, CYAN);
        my += major;
    }

    if let Some(parent) = out_path.parent() {
        crate::session::create_private_dir_all(parent)?;
    }
    let mut png = Vec::new();
    canvas.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    crate::session::write_private_file(out_path, &png)?;
    Ok(())
}

/// Pick the smallest "nice" original-pixel major step (and matching minor step)
/// whose rendered distance on the output canvas is at least `min_rendered_px`,
/// preventing coordinate badges from ever overlapping regardless of photo size.
fn choose_grid_steps(scale: f64, min_rendered_px: f64) -> (u32, u32) {
    const NICE_STEPS: &[(u32, u32)] = &[
        (10, 5),
        (20, 5),
        (25, 5),
        (50, 10),
        (100, 25),
        (200, 50),
        (250, 50),
        (500, 100),
        (1000, 200),
    ];
    for &(major, minor) in NICE_STEPS {
        if (major as f64) * scale >= min_rendered_px {
            return (major, minor);
        }
    }
    (1000, 200)
}

/// Render labeled original-pixel coordinate grid PNGs for the running Vision
/// agent (`agy`, `Hermes`, etc.) to read `ruler_marks` and `spans` accurately.
pub fn render_measurement_grids(
    photo: &Path,
    ruler_box: Option<[u32; 4]>,
    out_dir: &Path,
) -> Result<Vec<GridImageArtifact>, Error> {
    let _timer = crate::usage::ImageTimer::start("grids");
    let oriented = load_oriented(photo)?;
    let img_w = oriented.width();
    let img_h = oriented.height();
    fs::create_dir_all(out_dir)?;

    let mut artifacts = Vec::new();

    if let Some([rx0, ry0, rx1, ry1]) = ruler_box {
        let rw = rx1.saturating_sub(rx0).max(1);
        let rh = ry1.saturating_sub(ry0).max(1);
        let horizontal = rw >= rh;

        let ruler_crops: [(&str, &str, [u32; 4]); 2] = if horizontal {
            let pad_x = ((rw as f64) * 0.06).round().max(40.0) as u32;
            let pad_y = ((rh as f64) * 0.35).round().max(35.0) as u32;
            let half_span = ((rw as f64) * 0.45).round().max(1.0) as u32;
            [
                (
                    "ruler_left",
                    "grid-ruler-left.png",
                    [
                        rx0.saturating_sub(pad_x),
                        ry0.saturating_sub(pad_y),
                        (rx0 + half_span).min(img_w),
                        (ry1 + pad_y).min(img_h),
                    ],
                ),
                (
                    "ruler_right",
                    "grid-ruler-right.png",
                    [
                        rx1.saturating_sub(half_span),
                        ry0.saturating_sub(pad_y),
                        (rx1 + pad_x).min(img_w),
                        (ry1 + pad_y).min(img_h),
                    ],
                ),
            ]
        } else {
            // Vertical folding ruler (e.g. alongside trousers): zoom top and bottom ends.
            let pad_x = ((rw as f64) * 0.35).round().max(35.0) as u32;
            let pad_y = ((rh as f64) * 0.06).round().max(40.0) as u32;
            let half_span = ((rh as f64) * 0.45).round().max(1.0) as u32;
            [
                (
                    "ruler_top",
                    "grid-ruler-top.png",
                    [
                        rx0.saturating_sub(pad_x),
                        ry0.saturating_sub(pad_y),
                        (rx1 + pad_x).min(img_w),
                        (ry0 + half_span).min(img_h),
                    ],
                ),
                (
                    "ruler_bottom",
                    "grid-ruler-bottom.png",
                    [
                        rx0.saturating_sub(pad_x),
                        ry1.saturating_sub(half_span),
                        (rx1 + pad_x).min(img_w),
                        (ry1 + pad_y).min(img_h),
                    ],
                ),
            ]
        };

        for (role, file_name, crop_box) in ruler_crops {
            let crop_max = crop_box[2]
                .saturating_sub(crop_box[0])
                .max(crop_box[3].saturating_sub(crop_box[1]))
                .max(1) as f64;
            let ruler_scale = (1400.0 / crop_max).min(2.0);
            let (major, minor) = choose_grid_steps(ruler_scale, 75.0);
            let out: PathBuf = out_dir.join(file_name);
            render_single_grid(&oriented, crop_box, major, minor, ruler_scale, &out)?;
            artifacts.push(GridImageArtifact {
                role: role.to_owned(),
                path: out.display().to_string(),
                crop_box,
                major_step_px: major,
            });
        }
    }

    let max_dim = img_w.max(img_h).max(1) as f64;
    let garment_scale = (1500.0 / max_dim).min(1.0);
    let (major, minor) = choose_grid_steps(garment_scale, 75.0);
    let garment_box = [0, 0, img_w, img_h];
    let garment_out = out_dir.join("grid-garment.png");
    render_single_grid(
        &oriented,
        garment_box,
        major,
        minor,
        garment_scale,
        &garment_out,
    )?;
    artifacts.push(GridImageArtifact {
        role: "garment".to_owned(),
        path: garment_out.display().to_string(),
        crop_box: garment_box,
        major_step_px: major,
    });

    Ok(artifacts)
}
