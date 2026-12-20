//! End-to-end local Vinted draft workflow orchestrating verified photo upload,
//! dynamic Jev category traversal, material-label matching, attributes, dynamic
//! measurement inputs and package size. Only the human saves or publishes.

use crate::analysis::MODEL;
use crate::attributes::{
    self, AttributeApplyReport, BRAND_TRIGGER_TESTID, ColorChooser, ConditionChooser,
    SIZE_TRIGGER_TESTID, extract_brand_options, extract_size_options,
};
use crate::bridge::{BridgeClient, BrowserCommand, DomSnapshot};
use crate::category_tree::{
    CategoryChooser, CategorySelectionReport, CategoryTreeConfig, select_category_tree,
};
use crate::labels::BrandSizeReport;
use crate::materials::{
    MaterialAnalysis, MaterialApplyReport, MaterialOption, apply_materials_to_bridge,
};
use crate::measure::bridge::{
    MEASUREMENT_GUIDE_CLOSE_TEXT, MEASUREMENT_GUIDE_LINK_TEXT, MEASUREMENT_GUIDE_TESTID,
    MeasurementApplyReport, MeasurementField, MeasurementGuide, apply_measurements_to_bridge,
    extract_measurement_fields, extract_measurement_guide,
};
use crate::measure::grid::{GridImageArtifact, render_measurement_grids};
use crate::measure::provider::MeasurementProvider;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::Duration,
};
use typesafe::{Choice, Noul, Questions, json};

use crate::session::{DraftSession, DraftState, StepStatus, Steps};
use crate::usage::SendOnce;
type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum WorkflowError {
    #[error("Bridge unterbrochen oder Formular nicht mehr sicher bedienbar")]
    Interrupted,
    #[error("Kein neues Vinted-Formular geöffnet")]
    WrongPage,
    #[error("Vinted-Formular ist nicht leer. Bitte vorhandene Eingaben prüfen.")]
    Occupied,
    #[error("Fotoanzahl weicht vom erwarteten Upload ab")]
    UnexpectedPhotos,
}

const PACKAGE_SIZE_INFO_LINK_TEXT: &str = "Infos zu Größen und Entschädigungen";
const PACKAGE_SIZE_CONFIRMED_THRESHOLD: f64 = 0.7;
const TITLE_TESTID: &str = "title--input";
const DESCRIPTION_TESTID: &str = "description--input";
const PRICE_TESTID: &str = "price-input--input";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageSizeOption {
    pub target_id: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageSizePick {
    pub target_id: String,
    pub label: String,
    pub probability: f64,
}

/// Pluggable package-size selector (e.g. `JevPackageSizeChooser`) evaluated
/// against Vinted's live package-size cells and optional info-popup notes.
pub trait PackageSizeChooser {
    fn choose_package_size(
        &mut self,
        options: &[PackageSizeOption],
        info_notes: &[String],
    ) -> Result<Option<PackageSizePick>, Error>;
}

/// Jev-backed package-size selector: 1 bundled request (`fits` Noul +
/// `package_size` Choice) over Vinted's live package-size options.
pub use crate::images::JevPhoto as JevPackageSizeChooser;

impl PackageSizeChooser for JevPackageSizeChooser<'_> {
    fn choose_package_size(
        &mut self,
        options: &[PackageSizeOption],
        info_notes: &[String],
    ) -> Result<Option<PackageSizePick>, Error> {
        if options.is_empty() {
            return Ok(None);
        }
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        let descriptions: Vec<String> = options
            .iter()
            .map(|o| {
                if o.description.is_empty() {
                    o.label.clone()
                } else {
                    format!("{}: {}", o.label, o.description)
                }
            })
            .collect();
        let extra = if info_notes.is_empty() {
            String::new()
        } else {
            format!(" Additional Vinted size info: {}", info_notes.join(" | "))
        };
        let questions = Questions::new()
            .with(
                "fits",
                Noul::new(format!(
                    "Can the folded shipping parcel size for the garment in `photo` be determined among these Vinted package sizes ({})?{}",
                    descriptions.join("; "),
                    extra
                )),
            )
            .with(
                "package_size",
                Choice::from_labels(
                    format!(
                        "Which single Vinted package size fits the folded garment in `photo` best? Options: {}.{}",
                        descriptions.join("; "),
                        extra
                    ),
                    labels.iter().copied(),
                ),
            );

        let response = self
            .client
            .system_one(json!({ "photo": "img-pkg-01" }), questions)
            .model(MODEL)
            .image("img-pkg-01", self.asset())
            .send_once("package_size")?;

        let fits = response.noul("fits").ok_or("Antwort ohne fits")?.noul;
        let choice = response
            .choice("package_size")
            .ok_or("Antwort ohne package_size")?;
        let prob = choice
            .probabilities
            .get(&choice.choice)
            .copied()
            .unwrap_or(0.0);

        if fits < PACKAGE_SIZE_CONFIRMED_THRESHOLD || prob < PACKAGE_SIZE_CONFIRMED_THRESHOLD {
            return Ok(None);
        }
        let Some(opt) = options.iter().find(|o| o.label == choice.choice) else {
            return Ok(None);
        };
        Ok(Some(PackageSizePick {
            target_id: opt.target_id.clone(),
            label: opt.label.clone(),
            probability: prob,
        }))
    }
}

#[derive(Debug, Clone, Default)]
pub struct DraftWorkflowRequest {
    pub photos: Vec<PathBuf>,
    pub root_category: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub price: Option<String>,
    pub brand: Option<String>,
    pub size: Option<String>,
    pub condition: Option<String>,
    pub measurements: BTreeMap<String, f64>,
    pub package_size: Option<String>,
}

/// Context used by `run_draft_workflow` to render pure-Rust coordinate-grid
/// inspection PNGs when measurements are left for the outer Vision agent.
#[derive(Debug, Clone)]
pub struct GridExportContext {
    pub overview_photo: PathBuf,
    pub analysis_path: Option<PathBuf>,
    pub ruler_box: Option<[u32; 4]>,
    pub grid_dir: PathBuf,
}

/// Measurements discovered in the live Vinted form that still need coordinates
/// from the outer Vision agent (`agy`, `Hermes`, etc.).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingMeasurements {
    pub overview_photo: Option<String>,
    pub analysis_path: Option<String>,
    pub required_fields: Vec<MeasurementField>,
    pub measurement_guide: Option<MeasurementGuide>,
    pub grid_images: Vec<GridImageArtifact>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftWorkflowReport {
    pub state: DraftState,
    #[serde(default)]
    pub steps: BTreeMap<String, StepStatus>,
    #[serde(default)]
    pub open_fields: Vec<OpenField>,
    pub session_dir: Option<PathBuf>,
    pub photos_uploaded: usize,
    pub text_fields_filled: Vec<String>,
    pub category: Option<CategorySelectionReport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub category_candidates: Vec<Vec<crate::category_tree::CategoryOption>>,
    pub materials: Option<MaterialApplyReport>,
    pub attributes: Option<AttributeApplyReport>,
    pub measurements: Option<MeasurementApplyReport>,
    pub pending_measurements: Option<PendingMeasurements>,
    pub package_size: Option<String>,
    pub draft_saved: bool,
    pub warnings: Vec<String>,
}

/// Unified browser bridge interface implemented by `LiveWorkflowBridge` and
/// deterministic test doubles.
pub trait WorkflowBridge {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error>;
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error>;
    /// Best-effort non-exact text click (used for links/modals like "Ratgeber zum Ausmessen").
    /// Defaults to returning `None` on minimal test doubles that do not model modals.
    fn try_click_text(&mut self, _target: &str) -> Option<DomSnapshot> {
        None
    }
    fn set_text(&mut self, _target: &str, _value: &str) -> Result<DomSnapshot, Error> {
        Err("set_text nicht unterstützt".into())
    }
    fn press_key(&mut self, _key: &str) -> Result<DomSnapshot, Error> {
        Err("press_key nicht unterstützt".into())
    }
    fn attach_photo(&mut self, _path: &Path) -> Result<DomSnapshot, Error> {
        Err("attach_photo nicht unterstützt".into())
    }
}

mod browser;
mod discovery;
pub use browser::LiveWorkflowBridge;
pub use discovery::{OpenField, discover_fields};

impl Steps {
    /// A rejected local edit must not cancel unrelated fields. Transport and
    /// page failures, however, invalidate the authority to keep editing.
    fn attempt<T>(
        &mut self,
        bridge: &mut dyn WorkflowBridge,
        label: &'static str,
        action: impl FnOnce(&mut dyn WorkflowBridge) -> Result<T, Error>,
    ) -> Result<Option<T>, Error> {
        self.mark(label, StepStatus::Running)?;
        match action(bridge) {
            Ok(value) => {
                self.mark(label, StepStatus::Verified)?;
                Ok(Some(value))
            }
            Err(err) => {
                self.mark(label, StepStatus::Failed)?;
                if err.is::<WorkflowError>() {
                    return Err(err);
                }
                let mut dom = bridge.inspect("workflow-reconcile")?;
                if !dom.is_draft_page() {
                    return Err(WorkflowError::WrongPage.into());
                }
                dom.ensure_no_vinted_error()?;
                if !dom.overlays.is_empty() {
                    dom = bridge.press_key("Escape")?;
                    if !dom.is_draft_page() || !dom.overlays.is_empty() {
                        return Err(WorkflowError::Interrupted.into());
                    }
                    dom.ensure_no_vinted_error()?;
                }
                self.mark(label, StepStatus::NeedsReview)?;
                Ok(None)
            }
        }
    }
}

pub fn check_empty_form(dom: &DomSnapshot) -> Result<(), Error> {
    dom.ensure_no_vinted_error()?;
    if !dom.is_draft_page() {
        return Err(WorkflowError::WrongPage.into());
    }
    if extract_uploaded_photo_count(dom) > 0
        || dom.controls().any(|field| {
            let id = field.id;
            let value = field.value;
            !value.is_empty()
                && (matches!(
                    id,
                    TITLE_TESTID
                        | DESCRIPTION_TESTID
                        | PRICE_TESTID
                        | BRAND_TRIGGER_TESTID
                        | SIZE_TRIGGER_TESTID
                        | "catalog-select-dropdown-input"
                        | "category-condition-single-list-input"
                        | "color-select-dropdown-input"
                        | "category-material-multi-list-input"
                ) || id.starts_with("measurement-")
                    || (field.input_type == "file" && value != "0 files"))
        })
    {
        return Err(WorkflowError::Occupied.into());
    }
    Ok(())
}

/// Count uploaded photo thumbnails via Vinted's `media-select-grid-delete-button-*` buttons.
pub fn extract_uploaded_photo_count(dom: &DomSnapshot) -> usize {
    let ids: BTreeSet<&str> = dom
        .buttons
        .iter()
        .filter_map(|b| b["data_testid"].as_str())
        .filter(|id| {
            id.strip_prefix("media-select-grid-delete-button-")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        })
        .collect();
    ids.len()
}

/// Extract visible Vinted package-size cells (`<digits>-package-size--cell`)
/// from both `buttons` and `fields` (radio/checkbox cells such as pre-selected "Klein").
pub fn extract_package_sizes(dom: &DomSnapshot) -> Vec<PackageSizeOption> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for btn in dom.buttons.iter().chain(dom.fields.iter()) {
        let Some(testid) = btn["data_testid"].as_str() else {
            continue;
        };
        let Some(prefix) = testid.strip_suffix("-package-size--cell") else {
            continue;
        };
        if prefix.is_empty() || !prefix.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if !seen.insert(testid.to_owned()) {
            continue;
        }
        let raw_label = btn["label"].as_str().unwrap_or("").trim();
        let cleaned = raw_label
            .split(PACKAGE_SIZE_INFO_LINK_TEXT)
            .next()
            .unwrap_or(raw_label)
            .trim();
        let (short_label, description) = if let Some(idx) = cleaned.find("Für Artikel") {
            (
                cleaned[..idx].trim().to_owned(),
                cleaned[idx..].trim().to_owned(),
            )
        } else {
            (
                cleaned.to_owned(),
                btn["description"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
            )
        };
        out.push(PackageSizeOption {
            target_id: testid.to_owned(),
            label: short_label,
            description,
        });
    }
    out
}

/// Upload each photo via the bridge and verify that Vinted's thumbnail count
/// increases by 1 for every uploaded file.
pub fn upload_photos_to_bridge(
    bridge: &mut dyn WorkflowBridge,
    photos: &[PathBuf],
) -> Result<usize, Error> {
    if photos.is_empty() {
        return Ok(0);
    }
    let current = bridge.inspect("workflow-photos-start")?;
    check_empty_form(&current)?;
    let mut count = 0;
    let mut uploaded = 0usize;

    for photo in photos {
        let _ = bridge.attach_photo(photo)?;
        let after = bridge.inspect("workflow-photo-after")?;
        after.ensure_no_vinted_error()?;
        let mut next_count = extract_uploaded_photo_count(&after);
        // Vinted's React grid can take 1-3 s after DataTransfer drop to render
        // the thumbnail delete button; poll briefly before failing.
        for attempt in 0..8 {
            if next_count > count {
                break;
            }
            std::thread::sleep(Duration::from_millis(400));
            let polled = bridge.inspect(&format!("workflow-photo-wait-{attempt}"))?;
            polled.ensure_no_vinted_error()?;
            next_count = extract_uploaded_photo_count(&polled);
        }
        if next_count <= count {
            return Err(format!(
                "Foto {} wurde im Vinted-Formular nicht als Thumbnail bestätigt (Anzahl blieb {count}).",
                photo.display()
            )
            .into());
        }
        if next_count != count + 1 {
            return Err(WorkflowError::UnexpectedPhotos.into());
        }
        count = next_count;
        uploaded += 1;
    }
    Ok(uploaded)
}

fn selected_package_ids(dom: &DomSnapshot) -> BTreeSet<&str> {
    dom.buttons
        .iter()
        .chain(&dom.fields)
        .filter_map(|item| {
            let id = item["data_testid"].as_str()?;
            let prefix = id.strip_suffix("-package-size--cell")?;
            (!prefix.is_empty()
                && prefix.bytes().all(|b| b.is_ascii_digit())
                && item["invalid"] != true
                && (item["selected"] == true
                    || item["checked"] == true
                    || item["checked"] == "true"))
                .then_some(id)
        })
        .collect()
}

/// Checking a click receipt alone can silently accept Vinted's default size.
fn confirm_package(
    bridge: &mut dyn WorkflowBridge,
    before: &DomSnapshot,
    target: &str,
) -> Result<(), Error> {
    let selected = |dom: &DomSnapshot| {
        let ids = selected_package_ids(dom);
        ids.len() == 1 && ids.contains(target)
    };
    if selected(before) {
        return Ok(());
    }
    bridge.click_id(target)?;
    let after = bridge.inspect("workflow-package-size-after")?;
    after.ensure_no_vinted_error()?;
    if !selected(&after) {
        return Err("Paketgröße nicht bestätigt".into());
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
#[error("Paketgröße nicht unter den sichtbaren Optionen")]
pub struct UnavailablePackageSize {
    pub options: Vec<String>,
}

/// Select a package size cell (`*-package-size--cell`) matching `wanted` (case-insensitive).
pub fn select_package_size_on_bridge(
    bridge: &mut dyn WorkflowBridge,
    wanted: &str,
) -> Result<String, Error> {
    let before = bridge.inspect("workflow-package-size-start")?;
    before.ensure_no_vinted_error()?;
    let options = extract_package_sizes(&before);
    let chosen = options
        .iter()
        .find(|o| o.label.eq_ignore_ascii_case(wanted))
        .ok_or_else(|| UnavailablePackageSize {
            options: options
                .iter()
                .map(|o| o.label.clone())
                .filter(|label| !label.is_empty())
                .collect(),
        })?;
    confirm_package(bridge, &before, &chosen.target_id)?;
    Ok(chosen.label.clone())
}

/// Pluggable brand/size label detector invoked with live Vinted dropdown candidates.
pub trait LabelResolver {
    fn resolve_labels(
        &mut self,
        brand_candidates: &[String],
        size_options: &[String],
    ) -> Result<BrandSizeReport, Error>;
}

/// Optional AI/measurement hooks injected into `run_draft_workflow`.
#[derive(Default)]
pub struct WorkflowHooks<'a> {
    pub session: Option<&'a mut DraftSession>,
    pub category_chooser: Option<&'a mut dyn CategoryChooser>,
    pub color_chooser: Option<&'a mut dyn ColorChooser>,
    pub condition_chooser: Option<&'a mut dyn ConditionChooser>,
    pub label_resolver: Option<&'a mut dyn LabelResolver>,
    pub package_size_chooser: Option<&'a mut dyn PackageSizeChooser>,
    pub measurement_provider: Option<&'a mut dyn MeasurementProvider>,
    pub grid_export: Option<GridExportContext>,
}

fn collect_live_label_candidates(
    bridge: &mut dyn WorkflowBridge,
    need_brand: bool,
    need_size: bool,
) -> Result<(Vec<String>, Vec<String>), Error> {
    let mut brands = Vec::new();
    if need_brand {
        let _ = bridge.click_id(BRAND_TRIGGER_TESTID)?;
        let dom = bridge.inspect("workflow-labels-brand-open")?;
        dom.ensure_no_vinted_error()?;
        brands = extract_brand_options(&dom)
            .into_iter()
            .map(|o| o.label)
            .collect();
        if !dom.overlays.is_empty() {
            let _ = bridge.press_key("Escape")?;
        }
    }

    let mut sizes = Vec::new();
    if need_size {
        let _ = bridge.click_id(SIZE_TRIGGER_TESTID)?;
        let dom = bridge.inspect("workflow-labels-size-open")?;
        dom.ensure_no_vinted_error()?;
        sizes = extract_size_options(&dom)
            .into_iter()
            .map(|o| o.label)
            .collect();
        if !dom.overlays.is_empty() {
            let _ = bridge.press_key("Escape")?;
        }
    }
    Ok((brands, sizes))
}

/// Robustly close an open Vinted dialog/modal (try Escape first, then click
/// visible dialog close buttons like "Fertig" / "Schließen" if still present).
fn close_open_modal(bridge: &mut dyn WorkflowBridge) {
    let still_open = |dom: &DomSnapshot| {
        !extract_measurement_guide(dom).is_empty()
            || dom.buttons.iter().any(|b| {
                matches!(
                    b["label"].as_str(),
                    Some(MEASUREMENT_GUIDE_CLOSE_TEXT | "Schließen")
                )
            })
    };

    if let Ok(after) = bridge.press_key("Escape")
        && !still_open(&after)
    {
        return;
    }
    for label in [MEASUREMENT_GUIDE_CLOSE_TEXT, "Schließen", "OK"] {
        if let Some(after) = bridge.try_click_text(label)
            && !still_open(&after)
        {
            return;
        }
    }
    let _ = bridge.press_key("Escape");
}

fn find_button_target(dom: &DomSnapshot, label: &str) -> Option<String> {
    let needle = label.trim().trim_end_matches('.').to_lowercase();
    dom.buttons.iter().find_map(|b| {
        let text = b["label"]
            .as_str()?
            .trim()
            .trim_end_matches('.')
            .to_lowercase();
        if text != needle {
            return None;
        }
        b["data_testid"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| b["id"].as_str().filter(|s| !s.is_empty()))
            .map(str::to_owned)
    })
}

/// Best-effort open/read/close of Vinted's "Ratgeber zum Ausmessen" modal so
/// external measurement providers receive category-specific instructions and
/// diagram URLs without breaking categories that lack a guide link.
fn fetch_measurement_guide(
    bridge: &mut dyn WorkflowBridge,
    dom: &DomSnapshot,
) -> Option<MeasurementGuide> {
    let has_guide_testid = dom
        .buttons
        .iter()
        .any(|b| b["data_testid"].as_str() == Some(MEASUREMENT_GUIDE_TESTID));
    let opened = if has_guide_testid {
        bridge.click_id(MEASUREMENT_GUIDE_TESTID).ok()
    } else if let Some(id) = find_button_target(dom, MEASUREMENT_GUIDE_LINK_TEXT) {
        bridge.click_id(&id).ok()
    } else if dom.buttons.is_empty() {
        bridge.try_click_text(MEASUREMENT_GUIDE_LINK_TEXT)
    } else {
        None
    };
    opened?;
    let modal_dom = bridge.inspect("workflow-measurement-guide").ok()?;
    let guide = extract_measurement_guide(&modal_dom);
    close_open_modal(bridge);
    (!guide.is_empty()).then_some(guide)
}

fn select_package_size_with_chooser(
    bridge: &mut dyn WorkflowBridge,
    chooser: &mut dyn PackageSizeChooser,
    warnings: &mut Vec<String>,
) -> Result<Option<String>, Error> {
    let before = bridge.inspect("workflow-package-size-auto")?;
    before.ensure_no_vinted_error()?;
    let options = extract_package_sizes(&before);
    if options.is_empty() {
        return Ok(None);
    }
    // Preserve Vinted's existing selection when no explicit size was requested.
    // The recommendation badge is not evidence that the radio is checked.
    let selected = selected_package_ids(&before);
    if selected.len() == 1
        && let Some(option) = options
            .iter()
            .find(|o| selected.contains(o.target_id.as_str()))
        && !option.label.is_empty()
    {
        eprintln!(
            "workflow: 📦 Paketgröße: bestehende Auswahl bestätigt ({})",
            option.label
        );
        return Ok(Some(option.label.clone()));
    }
    // The cells already include Vinted's size descriptions, without a modal click.
    let Some(pick) = chooser.choose_package_size(&options, &[])? else {
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        eprintln!(
            "workflow: 📦 Paketgröße (Jev): unsicher (Optionen: {})",
            labels.join(", ")
        );
        warnings.push("Paketgrößen-Erkennung unsicher; Paketgröße bleibt offen.".into());
        return Ok(None);
    };
    let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
    eprintln!(
        "workflow: 📦 Paketgröße (Jev): {} ({:.0}% | Optionen: {})",
        pick.label,
        pick.probability * 100.0,
        labels.join(", ")
    );
    confirm_package(bridge, &before, &pick.target_id)?;
    Ok(Some(pick.label))
}

/// Execute the full local draft creation workflow on an open `/items/new` tab.
pub fn run_draft_workflow<F>(
    bridge: &mut dyn WorkflowBridge,
    hooks: WorkflowHooks<'_>,
    mut material_resolver: Option<F>,
    request: &DraftWorkflowRequest,
) -> Result<DraftWorkflowReport, Error>
where
    F: FnMut(&[MaterialOption]) -> Result<MaterialAnalysis, Error>,
{
    let mut warnings = Vec::new();
    let mut session = hooks.session;
    let continuing = session
        .as_deref_mut()
        .is_some_and(DraftSession::take_category_claim);
    let (mut steps, photos_uploaded, text_fields_filled) = if let Some(run) =
        session.as_deref().filter(|_| continuing)
    {
        if hooks.category_chooser.is_some()
            || !request.photos.is_empty()
            || request.title.is_some()
            || request.description.is_some()
            || request.price.is_some()
        {
            return Err("Wiederholung des Uploads gesperrt".into());
        }
        let mut steps = Steps::resume(run)?;
        // Persist the cleared dependency markers and the category together,
        // even when this garment has no further applicable fields.
        for name in ["Attribute", "Maße", "Paketgröße", "Material"] {
            if steps.states.get(name) == Some(&StepStatus::Blocked) {
                steps.states.remove(name);
            }
        }
        steps.mark("Kategorie", StepStatus::Verified)?;
        (steps, 0, Vec::new())
    } else {
        if let Some(run) = session.as_deref_mut() {
            run.advance(DraftState::Uploading)?;
        }
        if request.photos.is_empty()
            && (request.title.is_some() || request.description.is_some() || request.price.is_some())
        {
            check_empty_form(&bridge.inspect("workflow-text-start")?)?;
        }
        let mut steps = Steps::new(session.as_deref());
        steps.mark("Fotos", StepStatus::Running)?;
        let photos_uploaded = match upload_photos_to_bridge(bridge, &request.photos) {
            Ok(count) => count,
            Err(err) => {
                steps.mark("Fotos", StepStatus::Failed)?;
                return Err(err);
            }
        };
        steps.mark(
            "Fotos",
            if photos_uploaded > 0 {
                StepStatus::Verified
            } else {
                StepStatus::Skipped
            },
        )?;
        if let Some(run) = session.as_deref_mut() {
            run.advance(DraftState::Filling)?;
        }
        if photos_uploaded > 0 {
            eprintln!("workflow: 📷 {photos_uploaded} Foto(s) hochgeladen & verifiziert");
        }

        let mut text_fields_filled = Vec::new();
        for (testid, label, val) in [
            (TITLE_TESTID, "Titel", request.title.as_deref()),
            (
                DESCRIPTION_TESTID,
                "Beschreibung",
                request.description.as_deref(),
            ),
            (PRICE_TESTID, "Preis", request.price.as_deref()),
        ] {
            if let Some(text) = val
                && steps
                    .attempt(bridge, label, |b| b.set_text(testid, text))?
                    .is_some()
            {
                text_fields_filled.push(label.to_owned());
            }
        }

        (steps, photos_uploaded, text_fields_filled)
    };
    let mut category_candidates = vec![];
    let needs_category = hooks.category_chooser.is_some();
    let category = if let Some(chooser) = hooks.category_chooser {
        let cfg = CategoryTreeConfig {
            cache_dir: session
                .as_deref()
                .and_then(|s| s.dir().parent())
                .map(|p| p.join("category-cache")),
            root_category: if request.root_category.is_empty() {
                "Herren".into()
            } else {
                request.root_category.clone()
            },
            ..CategoryTreeConfig::default()
        };
        let selected = steps.attempt(bridge, "Kategorie", |b| {
            let cat = select_category_tree(b, chooser, &cfg).inspect_err(|err| {
                if let Some(unresolved) = err.downcast_ref::<crate::category_tree::Unresolved>() {
                    category_candidates = unresolved.0.clone();
                }
            })?;
            if !cat.leaf_confirmed {
                return Err("Kategorie nicht bestätigt".into());
            }
            Ok(cat)
        })?;
        if let Some(cat) = &selected {
            warnings.extend(cat.warnings.clone());
        }
        selected
    } else {
        None
    };

    let category_ready = !needs_category || category.is_some();
    if !category_ready {
        for label in ["Material", "Attribute", "Maße"] {
            steps.mark(label, StepStatus::Blocked)?;
        }
    }
    let materials = if category_ready && let Some(resolve) = material_resolver.as_mut() {
        let applied = steps.attempt(bridge, "Material", |b| {
            apply_materials_to_bridge(b, resolve)
        })?;
        if let Some(mat) = &applied {
            warnings.extend(mat.analysis.warnings.clone());
            if mat.verified_labels.is_empty() {
                steps.mark("Material", StepStatus::NeedsReview)?;
            }
        }
        applied
    } else {
        None
    };

    let mut effective_brand = request.brand.clone();
    let mut effective_size = request.size.clone();
    if category_ready
        && let Some(resolver) = hooks.label_resolver
        && (effective_brand.is_none() || effective_size.is_none())
        && let Some(detected) = steps.attempt(bridge, "Etikett", |b| {
            let (brands, sizes) = collect_live_label_candidates(
                b,
                effective_brand.is_none(),
                effective_size.is_none(),
            )?;
            resolver.resolve_labels(&brands, &sizes)
        })?
    {
        warnings.extend(detected.warnings);
        if effective_brand.is_none() {
            effective_brand = detected.brand.map(|m| m.label);
        }
        if effective_size.is_none() {
            effective_size = detected.size.map(|m| m.label);
        }
    }

    let attributes = if category_ready
        && (hooks.color_chooser.is_some()
            || hooks.condition_chooser.is_some()
            || effective_brand.is_some()
            || effective_size.is_some()
            || request.condition.is_some())
    {
        // Each choice can reveal a different menu. Never reuse another field's
        // option set or lose earlier confirmations if a later choice is unavailable.
        let initial = bridge.inspect("auto-attributes-start")?;
        initial.ensure_no_vinted_error()?;
        let mut notes = Vec::new();
        let brand = match effective_brand {
            Some(brand) => steps.attempt(bridge, "Marke", |b| {
                attributes::apply_brand(b, &initial, &brand)
            })?,
            None => None,
        };
        let size = match effective_size {
            Some(size) => steps.attempt(bridge, "Größe", |b| attributes::apply_size(b, &size))?,
            None => None,
        };
        let condition = match (&request.condition, hooks.condition_chooser) {
            (Some(value), _) => {
                steps.attempt(bridge, "Zustand", |b| attributes::apply_condition(b, value))?
            }
            (None, Some(chooser)) => steps.attempt(bridge, "Zustand", |b| {
                attributes::apply_condition_with_chooser(b, chooser, &mut notes)?
                    .ok_or_else(|| "Keine Auswahl".into())
            })?,
            _ => None,
        };
        let colors = if let Some(chooser) = hooks.color_chooser {
            steps
                .attempt(bridge, "Farbe", |b| {
                    let choices = attributes::apply_colors(b, chooser, &mut notes)?;
                    if choices.is_empty() {
                        return Err("Keine Auswahl".into());
                    }
                    Ok(choices)
                })?
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        warnings.extend(notes.clone());
        Some(AttributeApplyReport {
            brand,
            size,
            condition,
            colors,
            skipped: Vec::new(),
            warnings: notes,
        })
    } else {
        None
    };

    // Discover which measurement inputs Vinted actually unlocked for the chosen
    // category. If a `measurement_provider` is configured, invoke it now;
    // otherwise export pure-Rust coordinate-grid PNGs + Vinted's guide so the
    // outer Vision agent (`agy`, `Hermes`) can read coordinates and apply them.
    let mut resolved_measurements = request.measurements.clone();
    let mut pending_measurements = None;
    if !category_ready {
        resolved_measurements.clear();
    } else if let Some(provider) = hooks.measurement_provider {
        let dom_now = bridge.inspect("workflow-discover-measurements")?;
        dom_now.ensure_no_vinted_error()?;
        let required = extract_measurement_fields(&dom_now);
        if !required.is_empty() {
            let guide = fetch_measurement_guide(bridge, &dom_now);
            let provided = provider.measure_required_with_guide(&required, guide.as_ref())?;
            warnings.extend(provided.warnings);
            for (k, v) in provided.values_cm {
                resolved_measurements.entry(k).or_insert(v);
            }
        }
    } else if let Some(ctx) = hooks.grid_export
        && resolved_measurements.is_empty()
    {
        let dom_now = bridge.inspect("workflow-discover-measurements")?;
        dom_now.ensure_no_vinted_error()?;
        let required = extract_measurement_fields(&dom_now);
        if !required.is_empty() {
            let names: Vec<&str> = required.iter().map(|f| f.display_name.as_str()).collect();
            eprintln!(
                "workflow: 📏 Benötigte Maßfelder im DOM: {} → erzeuge Rust-Koordinatengitter",
                names.join(", ")
            );
            let guide = fetch_measurement_guide(bridge, &dom_now);
            let grid_images =
                render_measurement_grids(&ctx.overview_photo, ctx.ruler_box, &ctx.grid_dir)?;
            pending_measurements = Some(PendingMeasurements {
                overview_photo: Some(ctx.overview_photo.display().to_string()),
                analysis_path: ctx.analysis_path.map(|p| p.display().to_string()),
                required_fields: required,
                measurement_guide: guide,
                grid_images,
            });
        }
    }

    let measurements = if !resolved_measurements.is_empty() {
        let applied = steps.attempt(bridge, "Maße", |b| {
            apply_measurements_to_bridge(b, &resolved_measurements)
        })?;
        if let Some(meas) = &applied {
            warnings.extend(meas.warnings.clone());
            if !meas.missing.is_empty() {
                steps.mark("Maße", StepStatus::NeedsReview)?;
            }
        }
        applied
    } else {
        None
    };

    let package_size = if !category_ready {
        steps.mark("Paketgröße", StepStatus::Blocked)?;
        None
    } else if let Some(pkg) = &request.package_size {
        steps.attempt(bridge, "Paketgröße", |b| {
            select_package_size_on_bridge(b, pkg)
        })?
    } else if let Some(chooser) = hooks.package_size_chooser {
        steps.attempt(bridge, "Paketgröße", |b| {
            select_package_size_with_chooser(b, chooser, &mut warnings)?
                .ok_or_else(|| "Keine Auswahl".into())
        })?
    } else {
        None
    };

    if pending_measurements.is_some() {
        steps.mark("Maße", StepStatus::Blocked)?;
    }
    for (field, status) in &steps.states {
        if matches!(status, StepStatus::NeedsReview | StepStatus::Blocked) {
            warnings.push(format!("{field}: noch nicht bestätigt"));
        }
    }
    let open_fields = if session.is_some() {
        let dom = bridge.inspect("workflow-final-fields")?;
        if !dom.is_draft_page() {
            return Err(WorkflowError::WrongPage.into());
        }
        dom.ensure_no_vinted_error()?;
        discover_fields(&dom)
    } else {
        Vec::new()
    };
    let state = if pending_measurements.is_some()
        || measurements.as_ref().is_some_and(|m| !m.missing.is_empty())
    {
        DraftState::AwaitingMeasurements
    } else {
        DraftState::AwaitingReview
    };
    if let Some(run) = session.as_deref_mut() {
        run.advance(state)?;
    }
    Ok(DraftWorkflowReport {
        session_dir: session.map(|s| s.dir().to_owned()),
        state,
        steps: steps.states,
        open_fields,
        photos_uploaded,
        text_fields_filled,
        category,
        category_candidates,
        materials,
        attributes,
        measurements,
        pending_measurements,
        package_size,
        // Kept for older JSON consumers. Only the human can save in Firefox.
        draft_saved: false,
        warnings,
    })
}
