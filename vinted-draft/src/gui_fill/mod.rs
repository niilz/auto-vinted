//! Stateful Computer-Use form-filling loop powered by Jev (`Box` + `Noul`).
//!
//! Batches all remaining pending targets into one Jev call per viewport,
//! converts physical Retina screenshot pixels into logical OS coordinates,
//! fills visible text fields via clipboard paste, and scrolls down deterministically
//! for off-screen fields — stopping immediately on any login or anti-bot gate.

pub mod macos;

pub use macos::MacOsDriver;

use crate::gui_probe::{GuiProbeReport, ScreenStatus, probe_screen};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
use typesafe::blocking::Client;

type Error = Box<dyn std::error::Error + Send + Sync>;

const SCHEMA_VERSION: u8 = 1;
const DEFAULT_BROWSER: &str = "Firefox";
const DEFAULT_MAX_SCROLLS: usize = 6;
const SCROLL_LINES_PER_STEP: i32 = 12;
// Position cursor in the neutral right page margin before scrolling so we never
// scroll inside a focused textarea or dropdown widget.
const SAFE_SCROLL_X_FRAC: f64 = 0.88;
const SAFE_SCROLL_Y_FRAC: f64 = 0.50;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FieldAction {
    /// Click the located field, select existing content, and paste UTF-8 text.
    Text { label: String, value: String },
    /// Only locate the field (after scrolling if needed) without clicking or pasting.
    LocateOnly { label: String },
}

impl FieldAction {
    pub fn label(&self) -> &str {
        match self {
            Self::Text { label, .. } | Self::LocateOnly { label } => label,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftPlan {
    pub browser: Option<String>,
    pub max_scrolls: Option<usize>,
    pub actions: Vec<FieldAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionStatus {
    Filled,
    Located,
    NotFoundAfterScroll,
    Blocked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionOutcome {
    pub label: String,
    pub status: ActionStatus,
    pub logical_click: Option<[f64; 2]>,
    pub scrolls_used: usize,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FillReport {
    pub schema_version: u8,
    pub browser: String,
    pub completed: bool,
    pub aborted_reason: Option<String>,
    pub total_scrolls: usize,
    pub total_probes: usize,
    pub results: Vec<ActionOutcome>,
}

pub trait GuiDriver {
    fn activate_app(&mut self, app_name: &str) -> Result<(), Error>;
    fn logical_screen_size(&self) -> Result<[f64; 2], Error>;
    fn capture_screen(&mut self, output: &Path) -> Result<(), Error>;
    fn click(&mut self, logical_point: [f64; 2]) -> Result<(), Error>;
    fn paste_text(&mut self, text: &str) -> Result<(), Error>;
    fn scroll_down(&mut self, at_logical_point: [f64; 2], lines: i32) -> Result<(), Error>;
}

pub trait ScreenProber {
    fn probe(&mut self, screenshot: &Path, targets: &[String]) -> Result<GuiProbeReport, Error>;
}

/// Production prober backed by the Rust TypeSafe/Jev SDK.
pub struct JevScreenProber<'a> {
    client: &'a Client,
}

impl<'a> JevScreenProber<'a> {
    pub fn new(client: &'a Client) -> Self {
        Self { client }
    }
}

impl ScreenProber for JevScreenProber<'_> {
    fn probe(&mut self, screenshot: &Path, targets: &[String]) -> Result<GuiProbeReport, Error> {
        probe_screen(self.client, screenshot, targets, None)
    }
}

/// Map physical screenshot pixel coordinates (e.g. 2x Retina 2880x1800) into
/// logical OS pointer coordinates (e.g. 1440x900).
pub fn screenshot_px_to_logical(
    pixel: [u32; 2],
    screenshot_size: [u32; 2],
    logical_size: [f64; 2],
) -> Result<[f64; 2], Error> {
    let [sw, sh] = screenshot_size;
    let [lw, lh] = logical_size;
    if sw == 0 || sh == 0 || !lw.is_finite() || !lh.is_finite() || lw <= 0.0 || lh <= 0.0 {
        return Err("Ungültige Bildschirm- oder Screenshot-Abmessungen".into());
    }
    let lx = f64::from(pixel[0]) * (lw / f64::from(sw));
    let ly = f64::from(pixel[1]) * (lh / f64::from(sh));
    Ok([round_1(lx), round_1(ly)])
}

/// Execute a `DraftPlan` by probing each viewport once, filling all visible
/// pending targets, and scrolling down for remaining off-screen targets.
pub fn execute_fill_plan(
    driver: &mut dyn GuiDriver,
    prober: &mut dyn ScreenProber,
    plan: &DraftPlan,
    work_dir: &Path,
    dry_run: bool,
) -> Result<FillReport, Error> {
    if plan.actions.is_empty() {
        return Err("DraftPlan enthält keine Aktionen".into());
    }
    fs::create_dir_all(work_dir)?;

    let browser = plan
        .browser
        .clone()
        .unwrap_or_else(|| DEFAULT_BROWSER.to_owned());
    let max_scrolls = plan.max_scrolls.unwrap_or(DEFAULT_MAX_SCROLLS);

    driver.activate_app(&browser)?;
    let logical_size = driver.logical_screen_size()?;
    let scroll_point = [
        round_1(logical_size[0] * SAFE_SCROLL_X_FRAC),
        round_1(logical_size[1] * SAFE_SCROLL_Y_FRAC),
    ];

    let mut outcomes: Vec<Option<ActionOutcome>> = vec![None; plan.actions.len()];
    let mut pending: Vec<usize> = (0..plan.actions.len()).collect();
    let mut total_scrolls = 0;
    let mut total_probes = 0;
    let mut aborted_reason = None;

    for scroll_step in 0..=max_scrolls {
        let screenshot_path = work_dir.join(format!("step-{scroll_step}.png"));
        driver.capture_screen(&screenshot_path)?;

        let labels: Vec<String> = pending
            .iter()
            .map(|&idx| plan.actions[idx].label().to_owned())
            .collect();
        let probe = prober.probe(&screenshot_path, &labels)?;
        total_probes += 1;

        if probe.status != ScreenStatus::FormReady {
            let reason = status_code(probe.status).to_owned();
            mark_remaining(
                &pending,
                &plan.actions,
                &mut outcomes,
                ActionStatus::Blocked,
                scroll_step,
                Some(&reason),
            );
            aborted_reason = Some(reason);
            pending.clear();
            break;
        }

        let mut still_pending = Vec::new();
        for (&action_idx, target) in pending.iter().zip(&probe.targets) {
            let Some(center) = target.center else {
                still_pending.push(action_idx);
                continue;
            };
            let logical_pt = screenshot_px_to_logical(center, probe.image_size, logical_size)?;
            let outcome = apply_action(
                driver,
                &plan.actions[action_idx],
                logical_pt,
                scroll_step,
                dry_run,
            )?;
            outcomes[action_idx] = Some(outcome);
        }
        pending = still_pending;

        if pending.is_empty() {
            break;
        }
        if scroll_step == max_scrolls {
            mark_remaining(
                &pending,
                &plan.actions,
                &mut outcomes,
                ActionStatus::NotFoundAfterScroll,
                scroll_step,
                Some("not_found_after_max_scrolls"),
            );
            break;
        }

        driver.scroll_down(scroll_point, SCROLL_LINES_PER_STEP)?;
        total_scrolls += 1;
    }

    let results: Vec<ActionOutcome> = outcomes.into_iter().flatten().collect();
    let completed = aborted_reason.is_none()
        && results
            .iter()
            .all(|r| matches!(r.status, ActionStatus::Filled | ActionStatus::Located));

    Ok(FillReport {
        schema_version: SCHEMA_VERSION,
        browser,
        completed,
        aborted_reason,
        total_scrolls,
        total_probes,
        results,
    })
}

fn apply_action(
    driver: &mut dyn GuiDriver,
    action: &FieldAction,
    logical_pt: [f64; 2],
    scrolls_used: usize,
    dry_run: bool,
) -> Result<ActionOutcome, Error> {
    let status = match action {
        FieldAction::Text { value, .. } if !dry_run => {
            driver.click(logical_pt)?;
            driver.paste_text(value)?;
            ActionStatus::Filled
        }
        FieldAction::Text { .. } | FieldAction::LocateOnly { .. } => ActionStatus::Located,
    };
    Ok(ActionOutcome {
        label: action.label().to_owned(),
        status,
        logical_click: Some(logical_pt),
        scrolls_used,
        warning: None,
    })
}

fn mark_remaining(
    pending: &[usize],
    actions: &[FieldAction],
    outcomes: &mut [Option<ActionOutcome>],
    status: ActionStatus,
    scrolls_used: usize,
    warning: Option<&str>,
) {
    for &idx in pending {
        outcomes[idx] = Some(ActionOutcome {
            label: actions[idx].label().to_owned(),
            status,
            logical_click: None,
            scrolls_used,
            warning: warning.map(str::to_owned),
        });
    }
}

fn status_code(status: ScreenStatus) -> &'static str {
    match status {
        ScreenStatus::FormReady => "form_ready",
        ScreenStatus::ChallengeBlocked => "challenge_blocked",
        ScreenStatus::LoginRequired => "login_required",
        ScreenStatus::UnexpectedScreen => "unexpected_screen",
    }
}

fn round_1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}
