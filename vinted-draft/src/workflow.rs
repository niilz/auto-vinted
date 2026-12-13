//! End-to-end local Vinted draft workflow orchestrating verified photo upload,
//! dynamic Jev category traversal, material-label matching, attributes, dynamic
//! measurement inputs, package size, and optional draft saving (never publishing).

use crate::attributes::{
    AttributeApplyReport, AttributeBridge, AttributeRequest, BRAND_TRIGGER_TESTID, ColorChooser,
    ConditionChooser, SIZE_TRIGGER_TESTID, apply_attributes_to_bridge, extract_brand_options,
    extract_size_options,
};
use crate::bridge::{BridgeClient, BrowserCommand, DomSnapshot};
use crate::category_tree::{
    CategoryBridge, CategoryChooser, CategorySelectionReport, CategoryTreeConfig,
    select_category_tree,
};
use crate::labels::BrandSizeReport;
use crate::materials::{
    MaterialAnalysis, MaterialApplyReport, MaterialBridge, MaterialOption,
    apply_materials_to_bridge,
};
use crate::measure::bridge::{
    MEASUREMENT_GUIDE_CLOSE_TEXT, MEASUREMENT_GUIDE_LINK_TEXT, MeasurementApplyReport,
    MeasurementField, MeasurementGuide, apply_measurements_to_bridge, extract_measurement_fields,
    extract_measurement_guide,
};
use crate::measure::grid::{GridImageArtifact, render_measurement_grids};
use crate::measure::provider::MeasurementProvider;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::Duration,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

pub const SAVE_DRAFT_BUTTON_TESTID: &str = "upload-form-save-draft-button";
const TITLE_TESTID: &str = "title--input";
const DESCRIPTION_TESTID: &str = "description--input";
const PRICE_TESTID: &str = "price-input--input";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageSizeOption {
    pub target_id: String,
    pub label: String,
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
    /// Explicitly opt in to clicking `Entwurf speichern` (`upload-form-save-draft-button`).
    /// Publishing (`upload-form-save-button` / `Hochladen`) is never supported.
    pub save_draft: bool,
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
    pub photos_uploaded: usize,
    pub text_fields_filled: Vec<String>,
    pub category: Option<CategorySelectionReport>,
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
    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error>;
    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error>;
    fn attach_photo(&mut self, path: &Path) -> Result<DomSnapshot, Error>;
}

pub struct LiveWorkflowBridge<'a> {
    client: &'a BridgeClient,
    timeout: Duration,
}

impl<'a> LiveWorkflowBridge<'a> {
    pub fn new(client: &'a BridgeClient, timeout: Duration) -> Self {
        Self { client, timeout }
    }

    fn exec_checked(&self, cmd: &BrowserCommand) -> Result<DomSnapshot, Error> {
        let outcome = self.client.exec(cmd, self.timeout)?;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        outcome.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
    }
}

impl WorkflowBridge for LiveWorkflowBridge<'_> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::InspectDom {
            note: note.to_owned(),
        })
    }

    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::Click {
            target: target.to_owned(),
            exact: true,
        })
    }

    fn try_click_text(&mut self, target: &str) -> Option<DomSnapshot> {
        self.exec_checked(&BrowserCommand::Click {
            target: target.to_owned(),
            exact: false,
        })
        .ok()
    }

    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::SetText {
            target: target.to_owned(),
            value: value.to_owned(),
        })
    }

    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.exec_checked(&BrowserCommand::PressKey {
            key: key.to_owned(),
        })
    }

    fn attach_photo(&mut self, path: &Path) -> Result<DomSnapshot, Error> {
        let outcome = self.client.attach_photo_file(path, self.timeout)?;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        outcome.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
    }
}

struct BridgeAdapter<'a, B: WorkflowBridge + ?Sized>(&'a mut B);

impl<B: WorkflowBridge + ?Sized> CategoryBridge for BridgeAdapter<'_, B> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.0.inspect(note)
    }
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.0.click_id(target)
    }
}

impl<B: WorkflowBridge + ?Sized> MaterialBridge for BridgeAdapter<'_, B> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.0.inspect(note)
    }
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.0.click_id(target)
    }
    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.0.press_key(key)
    }
}

impl<B: WorkflowBridge + ?Sized> AttributeBridge for BridgeAdapter<'_, B> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        self.0.inspect(note)
    }
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.0.click_id(target)
    }
    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error> {
        self.0.set_text(target, value)
    }
    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.0.press_key(key)
    }
}

fn ensure_no_vinted_error(dom: &DomSnapshot) -> Result<(), &'static str> {
    let has_reload = dom.buttons.iter().any(|b| b["label"] == "Seite neu laden");
    let has_banner = dom.open_options.iter().any(|o| {
        o["text"]
            .as_str()
            .is_some_and(|s| s.contains("Sorry, etwas ist schiefgelaufen"))
    });
    if has_reload || has_banner {
        return Err("Vinted zeigt einen Fehler. Workflow abgebrochen, kein Neuladen.");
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

/// Extract visible Vinted package-size cells (`<digits>-package-size--cell`).
pub fn extract_package_sizes(dom: &DomSnapshot) -> Vec<PackageSizeOption> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for btn in &dom.buttons {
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
        let short_label = raw_label
            .split("Für Artikel")
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(raw_label)
            .to_owned();
        out.push(PackageSizeOption {
            target_id: testid.to_owned(),
            label: short_label,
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
    let mut current = bridge.inspect("workflow-photos-start")?;
    ensure_no_vinted_error(&current)?;
    let mut count = extract_uploaded_photo_count(&current);
    let mut uploaded = 0usize;

    for photo in photos {
        let _ = bridge.attach_photo(photo)?;
        let after = bridge.inspect("workflow-photo-after")?;
        ensure_no_vinted_error(&after)?;
        let next_count = extract_uploaded_photo_count(&after);
        if next_count <= count {
            return Err(format!(
                "Foto {} wurde im Vinted-Formular nicht als Thumbnail bestätigt (Anzahl blieb {count}).",
                photo.display()
            )
            .into());
        }
        count = next_count;
        uploaded += 1;
        current = after;
    }
    let _ = current;
    Ok(uploaded)
}

/// Select a package size cell (`*-package-size--cell`) matching `wanted` (case-insensitive).
pub fn select_package_size_on_bridge(
    bridge: &mut dyn WorkflowBridge,
    wanted: &str,
) -> Result<String, Error> {
    let before = bridge.inspect("workflow-package-size-start")?;
    ensure_no_vinted_error(&before)?;
    let options = extract_package_sizes(&before);
    let chosen = options
        .into_iter()
        .find(|o| o.label.eq_ignore_ascii_case(wanted))
        .ok_or_else(|| format!("Paketgröße \"{wanted}\" nicht im Formular gefunden"))?;
    let _ = bridge.click_id(&chosen.target_id)?;
    let after = bridge.inspect("workflow-package-size-after")?;
    ensure_no_vinted_error(&after)?;
    Ok(chosen.label)
}

/// Click Vinted's `Entwurf speichern` button (`upload-form-save-draft-button`).
/// Never touches `upload-form-save-button` (`Hochladen`).
pub fn save_draft_on_bridge(bridge: &mut dyn WorkflowBridge) -> Result<(), Error> {
    let before = bridge.inspect("workflow-save-draft-start")?;
    ensure_no_vinted_error(&before)?;
    let has_draft_btn = before
        .buttons
        .iter()
        .any(|b| b["data_testid"] == SAVE_DRAFT_BUTTON_TESTID);
    if !has_draft_btn {
        return Err(
            "Button 'Entwurf speichern' (upload-form-save-draft-button) nicht sichtbar.".into(),
        );
    }
    let _ = bridge.click_id(SAVE_DRAFT_BUTTON_TESTID)?;
    Ok(())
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
    pub category_chooser: Option<&'a mut dyn CategoryChooser>,
    pub color_chooser: Option<&'a mut dyn ColorChooser>,
    pub condition_chooser: Option<&'a mut dyn ConditionChooser>,
    pub label_resolver: Option<&'a mut dyn LabelResolver>,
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
        ensure_no_vinted_error(&dom)?;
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
        ensure_no_vinted_error(&dom)?;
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

/// Best-effort open/read/close of Vinted's "Ratgeber zum Ausmessen" modal so
/// external measurement providers receive category-specific instructions and
/// diagram URLs without breaking categories that lack a guide link.
fn fetch_measurement_guide(bridge: &mut dyn WorkflowBridge) -> Option<MeasurementGuide> {
    let _ = bridge.try_click_text(MEASUREMENT_GUIDE_LINK_TEXT)?;
    let modal_dom = bridge.inspect("workflow-measurement-guide").ok()?;
    let guide = extract_measurement_guide(&modal_dom);
    // Vinted's Radix dialog reliably closes on Escape; fall back to "Fertig"
    // only if modal content is still visible after Escape.
    let closed = bridge
        .press_key("Escape")
        .ok()
        .is_some_and(|after| extract_measurement_guide(&after).is_empty());
    if !closed {
        let _ = bridge.try_click_text(MEASUREMENT_GUIDE_CLOSE_TEXT);
    }
    (!guide.is_empty()).then_some(guide)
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
    let photos_uploaded = upload_photos_to_bridge(bridge, &request.photos)?;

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
        if let Some(text) = val {
            let _ = bridge.set_text(testid, text)?;
            text_fields_filled.push(label.to_owned());
        }
    }

    let category = if let Some(chooser) = hooks.category_chooser {
        let mut adapter = BridgeAdapter(bridge);
        let cfg = CategoryTreeConfig {
            root_category: if request.root_category.is_empty() {
                "Herren".into()
            } else {
                request.root_category.clone()
            },
            ..CategoryTreeConfig::default()
        };
        let cat = select_category_tree(&mut adapter, chooser, &cfg)?;
        warnings.extend(cat.warnings.clone());
        Some(cat)
    } else {
        None
    };

    let materials = if let Some(resolve) = material_resolver.as_mut() {
        let mut adapter = BridgeAdapter(bridge);
        let mat = apply_materials_to_bridge(&mut adapter, resolve)?;
        warnings.extend(mat.analysis.warnings.clone());
        Some(mat)
    } else {
        None
    };

    let mut effective_brand = request.brand.clone();
    let mut effective_size = request.size.clone();
    if let Some(resolver) = hooks.label_resolver
        && (effective_brand.is_none() || effective_size.is_none())
    {
        let (brand_candidates, size_options) = collect_live_label_candidates(
            bridge,
            effective_brand.is_none(),
            effective_size.is_none(),
        )?;
        let detected = resolver.resolve_labels(&brand_candidates, &size_options)?;
        warnings.extend(detected.warnings);
        if effective_brand.is_none() {
            effective_brand = detected.brand.map(|m| m.label);
        }
        if effective_size.is_none() {
            effective_size = detected.size.map(|m| m.label);
        }
    }

    let attributes = if hooks.color_chooser.is_some()
        || hooks.condition_chooser.is_some()
        || effective_brand.is_some()
        || effective_size.is_some()
        || request.condition.is_some()
    {
        let mut adapter = BridgeAdapter(bridge);
        let attr = apply_attributes_to_bridge(
            &mut adapter,
            hooks.color_chooser,
            hooks.condition_chooser,
            &AttributeRequest {
                brand: effective_brand,
                size: effective_size,
                condition: request.condition.clone(),
            },
        )?;
        warnings.extend(attr.warnings.clone());
        warnings.extend(attr.skipped.clone());
        Some(attr)
    } else {
        None
    };

    // Discover which measurement inputs Vinted actually unlocked for the chosen
    // category. If a `measurement_provider` is configured, invoke it now;
    // otherwise export pure-Rust coordinate-grid PNGs + Vinted's guide so the
    // outer Vision agent (`agy`, `Hermes`) can read coordinates and apply them.
    let mut resolved_measurements = request.measurements.clone();
    let mut pending_measurements = None;
    if let Some(provider) = hooks.measurement_provider {
        let dom_now = bridge.inspect("workflow-discover-measurements")?;
        ensure_no_vinted_error(&dom_now)?;
        let required = extract_measurement_fields(&dom_now);
        if !required.is_empty() {
            let guide = fetch_measurement_guide(bridge);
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
        ensure_no_vinted_error(&dom_now)?;
        let required = extract_measurement_fields(&dom_now);
        if !required.is_empty() {
            let guide = fetch_measurement_guide(bridge);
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
        let mut adapter = BridgeAdapter(bridge);
        let meas = apply_measurements_to_bridge(&mut adapter, &resolved_measurements)?;
        warnings.extend(meas.warnings.clone());
        Some(meas)
    } else {
        None
    };

    let package_size = if let Some(pkg) = &request.package_size {
        Some(select_package_size_on_bridge(bridge, pkg)?)
    } else {
        None
    };

    let draft_saved = if request.save_draft {
        save_draft_on_bridge(bridge)?;
        true
    } else {
        false
    };

    Ok(DraftWorkflowReport {
        photos_uploaded,
        text_fields_filled,
        category,
        materials,
        attributes,
        measurements,
        pending_measurements,
        package_size,
        draft_saved,
        warnings,
    })
}
