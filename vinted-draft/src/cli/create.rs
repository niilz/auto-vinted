use super::*;
use std::cell::OnceCell;
use vinted_draft::{
    labels::{PhotoTagScan, analyze_brand_and_size_with_scan},
    materials::analyze_materials_with_scan,
    session::{DraftSession, DraftState},
    workflow::{WorkflowBridge, check_empty_form},
};
struct CreateArgs {
    url: String,
    timeout: Duration,
    overview_photo: Option<PathBuf>,
    analysis_path: Option<PathBuf>,
    request: DraftWorkflowRequest,
}

struct JevLabelResolver<'a> {
    client: &'a typesafe::blocking::Client,
    photos: Vec<PathBuf>,
    scan_cache: &'a OnceCell<PhotoTagScan>,
    overview: &'a JevCategoryChooser<'a>,
}

impl LabelResolver for JevLabelResolver<'_> {
    fn resolve_labels(
        &mut self,
        brand_candidates: &[String],
        size_options: &[String],
    ) -> Result<vinted_draft::labels::BrandSizeReport, Error> {
        let scan = get_or_scan_labels(self.scan_cache, self.overview, &self.photos)?;
        analyze_brand_and_size_with_scan(
            self.client,
            scan,
            brand_candidates,
            size_options,
            &LabelDetectConfig::default(),
        )
    }
}

fn get_or_scan_labels<'a>(
    cache: &'a OnceCell<PhotoTagScan>,
    overview: &JevCategoryChooser<'_>,
    photos: &[PathBuf],
) -> Result<&'a PhotoTagScan, Error> {
    if let Some(existing) = cache.get() {
        return Ok(existing);
    }
    let scanned = overview.scan_listing_labels(photos)?;
    Ok(cache.get_or_init(|| scanned))
}

fn prepare_overview_and_crop(
    jev_client: &typesafe::blocking::Client,
    raw_overview: &Path,
    out_dir: &Path,
    explicit_overview: bool,
    analysis_path: Option<&Path>,
    request: &mut DraftWorkflowRequest,
) -> Result<(PathBuf, Analysis), Error> {
    let analysis: Analysis = match analysis_path {
        Some(p) => serde_json::from_str(&fs::read_to_string(p)?)?,
        None => vinted_draft::analysis::analyze(jev_client, raw_overview)?,
    };

    // If the first listing photo itself contains a folding ruler, crop it
    // locally (EXIF-stripped, non-destructive) so Vinted and Jev classifiers
    // see the clean garment while measurement keeps the original photo.
    if !explicit_overview && analysis.ruler_box.is_some() && !request.photos.is_empty() {
        let cropped = out_dir.join("overview.jpg");
        let _ = crop_from_analysis(raw_overview, &analysis, &cropped)?;
        request.photos[0] = cropped.clone();
        return Ok((cropped, analysis));
    }

    let classification_photo = request
        .photos
        .first()
        .cloned()
        .unwrap_or_else(|| raw_overview.to_path_buf());
    Ok((classification_photo, analysis))
}

pub(super) fn run(args: args::Create) -> Result<(), Error> {
    let mut measurements = if let Some(path) = args.measurements_report {
        let report: MeasurementReport = serde_json::from_slice(&fs::read(path)?)?;
        values_from_measure_report(&report)
    } else {
        BTreeMap::new()
    };
    measurements.extend(args.measure.into_iter().map(|m| (m.0, m.1)));
    let drafts_dir = args.drafts_dir.unwrap_or_else(|| default_tmp_dir("drafts"));
    let mut parsed = CreateArgs {
        url: args.connection.url,
        timeout: Duration::from_secs(args.connection.timeout_secs),
        overview_photo: args.overview,
        analysis_path: args.analysis,
        request: DraftWorkflowRequest {
            photos: args.photos,
            root_category: args.root,
            title: args.title,
            description: args.description,
            price: args.price.map(|p| p.to_string()),
            brand: args.brand,
            size: args.size,
            condition: args.condition,
            package_size: args.package_size,
            measurements,
        },
    };
    if parsed.request.photos.len() > 20 {
        return Err("Maximal 20 Fotos".into());
    }
    let bridge_client = BridgeClient::new(parsed.url, SessionToken::load()?)?;
    let mut live_bridge = LiveWorkflowBridge::new(&bridge_client, parsed.timeout);
    let dom = live_bridge.inspect("preflight")?;
    let continuing = args.after_category.is_some();
    let mut session = if let Some(dir) = args.after_category {
        dom.ensure_no_vinted_error()?;
        let metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("resume.json"))?)?;
        let refs = dom
            .buttons
            .iter()
            .filter(|b| {
                b["data_testid"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("media-select-grid-delete-button-"))
            })
            .map(|b| b["photo_ref"].as_str().unwrap_or_default())
            .collect::<Vec<_>>();
        let label = args.selected_category.as_deref().unwrap_or_default();
        if !dom.is_draft_page()
            || !dom.overlays.is_empty()
            || label.trim().is_empty()
            || (args.category_route.is_none()
                && !dom.buttons.iter().any(|b| {
                    b["data_testid"] == "catalog-select-dropdown-input"
                        && (b["label"] == label || b["value"] == label)
                }))
            || refs.len() != parsed.request.photos.len()
            || refs.contains(&"")
            || metadata["refs"] != refs.join(":")
            || metadata["runId"] != std::env::var("VINTED_RUN_ID")?
        {
            return Err("Andere Sitzung, Fotos oder Kategorie".into());
        }
        parsed.analysis_path = Some(dir.join("analysis.json"));
        if let Some(json) = args.category_route {
            use vinted_draft::category_tree::{CategoryOption, select_candidate};
            let route: Vec<CategoryOption> = serde_json::from_str(&json)?;
            if !route.last().is_some_and(|o| o.label == label) {
                return Err("Unpassende Kategorie".into());
            }
            DraftSession::check_category_resume(&dir)?;
            select_candidate(&mut live_bridge, &route, || {
                Ok(DraftSession::after_category(&dir)?)
            })?
        } else {
            DraftSession::after_category(&dir)?
        }
    } else {
        check_empty_form(&dom)?;
        DraftSession::create(&drafts_dir)?
    };
    let raw_overview = parsed
        .overview_photo
        .clone()
        .or_else(|| parsed.request.photos.first().cloned());

    let report = if let Some(overview_path) = raw_overview {
        let jev_client = build_jev_client()?;
        let (classification_photo, analysis) = if continuing {
            let analysis: Analysis =
                serde_json::from_slice(&fs::read(session.dir().join("analysis.json"))?)?;
            if analysis.ruler_box.is_some() {
                parsed.request.photos[0] = session.dir().join("overview.jpg");
            }
            (parsed.request.photos[0].clone(), analysis)
        } else {
            prepare_overview_and_crop(
                &jev_client,
                &overview_path,
                session.dir(),
                parsed.overview_photo.is_some(),
                parsed.analysis_path.as_deref(),
                &mut parsed.request,
            )?
        };
        let mut cat_chooser = JevCategoryChooser::new(&jev_client, &classification_photo)?;
        let mut color_chooser = cat_chooser.clone();
        let mut cond_chooser = cat_chooser.clone();
        let mut pkg_chooser = cat_chooser.clone();
        let tag_scan_cache: OnceCell<PhotoTagScan> = OnceCell::new();
        let overview = cat_chooser.clone();
        let mut label_resolver = JevLabelResolver {
            client: &jev_client,
            overview: &overview,
            photos: parsed.request.photos.clone(),
            scan_cache: &tag_scan_cache,
        };
        let saved_analysis_path = match &parsed.analysis_path {
            Some(p) => p.clone(),
            None => {
                let p = session.dir().join("analysis.json");
                vinted_draft::session::write_private_file(
                    &p,
                    serde_json::to_string_pretty(&analysis)?.as_bytes(),
                )?;
                p
            }
        };
        let grid_export = GridExportContext {
            overview_photo: overview_path.clone(),
            analysis_path: Some(saved_analysis_path),
            ruler_box: analysis.ruler_box,
            grid_dir: session.dir().join("measurement"),
        };
        let photos_for_mat = parsed.request.photos.clone();
        let mat_cfg = MaterialOptionsConfig::default();
        if continuing {
            parsed.request.photos.clear();
        } else {
            session.advance(DraftState::Prepared)?;
        }
        run_draft_workflow(
            &mut live_bridge,
            WorkflowHooks {
                session: Some(&mut session),
                category_chooser: if continuing {
                    None
                } else {
                    Some(&mut cat_chooser)
                },
                color_chooser: Some(&mut color_chooser),
                condition_chooser: Some(&mut cond_chooser),
                label_resolver: Some(&mut label_resolver),
                package_size_chooser: Some(&mut pkg_chooser),
                measurement_provider: None,
                grid_export: Some(grid_export),
            },
            Some(|options: &[vinted_draft::materials::MaterialOption]| {
                let scan = get_or_scan_labels(&tag_scan_cache, &overview, &photos_for_mat)?;
                analyze_materials_with_scan(&jev_client, scan, options, &mat_cfg)
            }),
            &parsed.request,
        )?
    } else {
        type NoMatFn = fn(
            &[vinted_draft::materials::MaterialOption],
        ) -> Result<vinted_draft::materials::MaterialAnalysis, Error>;
        session.advance(DraftState::Prepared)?;
        run_draft_workflow::<NoMatFn>(
            &mut live_bridge,
            WorkflowHooks {
                session: Some(&mut session),
                ..WorkflowHooks::default()
            },
            None,
            &parsed.request,
        )?
    };

    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
