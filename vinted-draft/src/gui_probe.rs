//! Read-only dry-run GUI probe using Jev (`Box` + `Noul`) on a single desktop
//! or browser screenshot.
//!
//! Never clicks, types, or interacts with the OS UI. Bundles all safety checks
//! and requested UI target localizations into a single Jev request so the
//! screenshot is uploaded and billed only once.
//!
//! TODO: When adding actual macOS mouse clicks in a later milestone, divide
//! physical Retina screenshot pixel coordinates by the display backing scale
//! factor before sending logical screen coordinates to CGEvent / enigo.

use crate::analysis::MODEL;
use crate::images::prepare_upload_jpeg;
use image::{DynamicImage, Rgb, RgbImage, codecs::png::PngEncoder};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Write, path::Path};
use typesafe::{BoxQuestion, Image, Noul, Questions, SystemOneResponse, blocking::Client, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

const SCHEMA_VERSION: u8 = 1;
const SCREEN_ASSET_ID: &str = "img-screen-01";

// Truth-table thresholds: fail safe on any suspicion of an anti-bot challenge.
const CHALLENGE_ABORT_THRESHOLD: f64 = 0.3;
const CONFIRMED_THRESHOLD: f64 = 0.7;
const ABSENT_THRESHOLD: f64 = 0.3;

// Overlay drawing proportions (cosmetic only; scaled to screenshot width).
const STROKE_DIVISOR: u32 = 500;
const MIN_STROKE_PX: u32 = 2;
const CROSSHAIR_ARM_DIVISOR: u32 = 100;
const MIN_CROSSHAIR_ARM_PX: u32 = 8;

const BOX_COLORS: &[Rgb<u8>] = &[
    Rgb([0, 210, 255]),
    Rgb([255, 210, 0]),
    Rgb([40, 225, 110]),
    Rgb([255, 70, 210]),
    Rgb([255, 130, 0]),
];
const CENTER_COLOR: Rgb<u8> = Rgb([255, 40, 40]);

pub const DEFAULT_TARGETS: &[&str] = &["Titel", "Beschreibung", "Kategorie", "Preis"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenStatus {
    FormReady,
    ChallengeBlocked,
    LoginRequired,
    UnexpectedScreen,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocatedTarget {
    pub label: String,
    pub present_probability: f64,
    pub bbox: Option<[u32; 4]>,
    pub center: Option<[u32; 2]>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuiProbeReport {
    pub schema_version: u8,
    pub provider: String,
    pub model: String,
    pub image_size: [u32; 2],
    pub status: ScreenStatus,
    pub form_probability: f64,
    pub challenge_probability: f64,
    pub login_probability: f64,
    pub targets: Vec<LocatedTarget>,
    pub warnings: Vec<String>,
}

/// Pure decision truth table separating Jev judgments from application control flow.
pub fn classify_screen_state(challenge_p: f64, login_p: f64, form_p: f64) -> ScreenStatus {
    if challenge_p >= CHALLENGE_ABORT_THRESHOLD {
        ScreenStatus::ChallengeBlocked
    } else if login_p >= CONFIRMED_THRESHOLD {
        ScreenStatus::LoginRequired
    } else if form_p >= CONFIRMED_THRESHOLD {
        ScreenStatus::FormReady
    } else {
        ScreenStatus::UnexpectedScreen
    }
}

/// Capture a screenshot on macOS via the built-in `/usr/sbin/screencapture` tool.
#[cfg(target_os = "macos")]
pub fn capture_macos_screen(output: &Path, delay_secs: u64) -> Result<(), Error> {
    if delay_secs > 0 {
        std::thread::sleep(std::time::Duration::from_secs(delay_secs));
    }
    let status = std::process::Command::new("/usr/sbin/screencapture")
        .arg("-x")
        .arg(output)
        .status()?;
    if !status.success() {
        return Err(
            "macOS screencapture fehlgeschlagen (Bildschirmaufnahme-Berechtigung prüfen)".into(),
        );
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn capture_macos_screen(_output: &Path, _delay_secs: u64) -> Result<(), Error> {
    Err("--capture ist nur direkt auf macOS verfügbar; nutze hier --image SCREENSHOT.png".into())
}

/// Probe one screenshot in a single bundled Jev request and optionally draw the
/// detected UI target boxes and click centers onto a verification overlay PNG.
pub fn probe_screen(
    client: &Client,
    screenshot: &Path,
    targets: &[String],
    overlay_out: Option<&Path>,
) -> Result<GuiProbeReport, Error> {
    if targets.is_empty() {
        return Err("Mindestens ein UI-Ziel (--targets) erforderlich".into());
    }

    let prepared = prepare_upload_jpeg(screenshot)?;
    let image = Image::from_bytes(&prepared.jpeg_bytes)?;
    let questions = build_probe_questions(targets);

    let response = client
        .system_one(json!({"screen": SCREEN_ASSET_ID}), questions)
        .model(MODEL)
        .image(SCREEN_ASSET_ID, image)
        .retry(typesafe::RetryPolicy::none())
        .send()
        .map_err(|err| match err.status() {
            Some(status) => format!("Jev-Anfrage fehlgeschlagen (HTTP {status})"),
            None => "Jev-Anfrage fehlgeschlagen (Verbindung oder Antwortformat prüfen)".into(),
        })?;

    let challenge_p = read_probability(&response, "challenge_visible")?;
    let login_p = read_probability(&response, "login_visible")?;
    let form_p = read_probability(&response, "form_visible")?;
    let status = classify_screen_state(challenge_p, login_p, form_p);

    let mut warnings = Vec::new();
    if status != ScreenStatus::FormReady {
        warnings.push(status_warning(status).into());
    }

    let located = extract_targets(&response, targets, prepared.original_size, status)?;

    if let Some(out_path) = overlay_out {
        render_probe_overlay(&prepared.oriented, &located, out_path)?;
    }

    Ok(GuiProbeReport {
        schema_version: SCHEMA_VERSION,
        provider: "jev".into(),
        model: MODEL.into(),
        image_size: prepared.original_size,
        status,
        form_probability: round_2(form_p),
        challenge_probability: round_2(challenge_p),
        login_probability: round_2(login_p),
        targets: located,
        warnings,
    })
}

fn build_probe_questions(targets: &[String]) -> Questions {
    let mut questions = Questions::new()
        .with(
            "challenge_visible",
            Noul::new(
                "Is a CAPTCHA, anti-bot check, or session-blocked warning visible in `screen`?",
            ),
        )
        .with(
            "login_visible",
            Noul::new("Is a login or sign-up wall blocking the page in `screen`?"),
        )
        .with(
            "form_visible",
            Noul::new("Is a Vinted sell-an-item listing form visible in `screen`?"),
        );

    for (idx, label) in targets.iter().enumerate() {
        questions = questions
            .with(
                format!("target_{idx}_present"),
                Noul::new(format!(
                    "Is an input field, dropdown, or button for '{label}' visible in `screen`?"
                )),
            )
            .with(
                format!("target_{idx}"),
                BoxQuestion::new(format!(
                    "Locate the interactive input field, dropdown, or button for '{label}' in `screen`."
                )),
            );
    }
    questions
}

fn extract_targets(
    response: &SystemOneResponse,
    targets: &[String],
    image_size: [u32; 2],
    status: ScreenStatus,
) -> Result<Vec<LocatedTarget>, Error> {
    let mut out = Vec::with_capacity(targets.len());
    for (idx, label) in targets.iter().enumerate() {
        let present_p = read_probability(response, &format!("target_{idx}_present"))?;
        if status != ScreenStatus::FormReady {
            out.push(LocatedTarget {
                label: label.clone(),
                present_probability: round_2(present_p),
                bbox: None,
                center: None,
                warning: Some(status_warning(status).into()),
            });
            continue;
        }
        out.push(resolve_single_target(
            response, idx, label, present_p, image_size,
        )?);
    }
    Ok(out)
}

fn resolve_single_target(
    response: &SystemOneResponse,
    idx: usize,
    label: &str,
    present_p: f64,
    image_size: [u32; 2],
) -> Result<LocatedTarget, Error> {
    if present_p < CONFIRMED_THRESHOLD {
        let warning = if present_p <= ABSENT_THRESHOLD {
            "target_not_detected"
        } else {
            "target_unconfirmed"
        };
        return Ok(LocatedTarget {
            label: label.to_owned(),
            present_probability: round_2(present_p),
            bbox: None,
            center: None,
            warning: Some(warning.into()),
        });
    }

    let bounds = response
        .box_answer(&format!("target_{idx}"))
        .ok_or("Box-Antwort für Ziel fehlt")?
        .bounds;
    let valid_norm = [bounds.left, bounds.top, bounds.right, bounds.bottom]
        .iter()
        .all(|n| (0.0..=1.0).contains(n));
    if valid_norm {
        let (l, t, r, b) = bounds.to_pixels(image_size[0], image_size[1]);
        if l < r && t < b {
            return Ok(LocatedTarget {
                label: label.to_owned(),
                present_probability: round_2(present_p),
                bbox: Some([l, t, r, b]),
                center: Some([(l + r) / 2, (t + b) / 2]),
                warning: None,
            });
        }
    }

    Ok(LocatedTarget {
        label: label.to_owned(),
        present_probability: round_2(present_p),
        bbox: None,
        center: None,
        warning: Some("target_invalid_box".into()),
    })
}

fn read_probability(response: &SystemOneResponse, id: &str) -> Result<f64, Error> {
    let p = response
        .noul(id)
        .ok_or_else(|| format!("Noul-Antwort fehlt: {id}"))?
        .noul;
    if !(0.0..=1.0).contains(&p) {
        return Err(format!("Ungültige Wahrscheinlichkeit für {id}").into());
    }
    Ok(p)
}

fn status_warning(status: ScreenStatus) -> &'static str {
    match status {
        ScreenStatus::FormReady => "form_ready",
        ScreenStatus::ChallengeBlocked => "challenge_blocked",
        ScreenStatus::LoginRequired => "login_required",
        ScreenStatus::UnexpectedScreen => "unexpected_screen",
    }
}

fn round_2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn render_probe_overlay(
    image: &DynamicImage,
    targets: &[LocatedTarget],
    out_path: &Path,
) -> Result<(), Error> {
    let mut canvas = image.to_rgb8();
    let stroke = (canvas.width() / STROKE_DIVISOR).max(MIN_STROKE_PX) as i32;
    let arm = (canvas.width() / CROSSHAIR_ARM_DIVISOR).max(MIN_CROSSHAIR_ARM_PX) as i32;

    for (idx, target) in targets.iter().enumerate() {
        let Some([l, t, r, b]) = target.bbox else {
            continue;
        };
        let color = BOX_COLORS[idx % BOX_COLORS.len()];
        draw_rect(&mut canvas, [l, t, r, b], stroke, color);
        if let Some([cx, cy]) = target.center {
            draw_crosshair(&mut canvas, cx as i32, cy as i32, arm, stroke, CENTER_COLOR);
        }
    }

    let mut png = Vec::new();
    DynamicImage::ImageRgb8(canvas).write_with_encoder(PngEncoder::new(&mut png))?;
    File::create(out_path)?.write_all(&png)?;
    Ok(())
}

fn draw_rect(img: &mut RgbImage, [l, t, r, b]: [u32; 4], stroke: i32, color: Rgb<u8>) {
    let (li, ti, ri, bi) = (l as i32, t as i32, r as i32, b as i32);
    draw_line(img, li, ti, ri, ti, stroke, color);
    draw_line(img, li, bi, ri, bi, stroke, color);
    draw_line(img, li, ti, li, bi, stroke, color);
    draw_line(img, ri, ti, ri, bi, stroke, color);
}

fn draw_crosshair(img: &mut RgbImage, cx: i32, cy: i32, arm: i32, stroke: i32, color: Rgb<u8>) {
    draw_line(img, cx - arm, cy, cx + arm, cy, stroke, color);
    draw_line(img, cx, cy - arm, cx, cy + arm, stroke, color);
}

fn draw_line(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, radius: i32, color: Rgb<u8>) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let cx = (x0 as f64 + t * (x1 - x0) as f64).round() as i32;
        let cy = (y0 as f64 + t * (y1 - y0) as f64).round() as i32;
        for y in (cy - radius).max(0)..=(cy + radius).min(h - 1) {
            for x in (cx - radius).max(0)..=(cx + radius).min(w - 1) {
                img.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}
