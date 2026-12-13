use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};
use vinted_draft::analysis::Analysis;
use vinted_draft::attributes::{
    AttributeBridge, AttributeRequest, BRAND_TRIGGER_TESTID, JevColorChooser, JevConditionChooser,
    LiveAttributeBridge, SIZE_TRIGGER_TESTID, apply_attributes_to_bridge, extract_brand_options,
    extract_size_options,
};
use vinted_draft::bridge::{
    BridgeClient, BridgeConfig, BridgeServer, BrowserCommand, DEFAULT_BRIDGE_ADDR, DomSnapshot,
    SessionToken,
};
use vinted_draft::category_tree::{
    CategoryTreeConfig, DEFAULT_ROOT_CATEGORY, JevCategoryChooser, LiveCategoryBridge,
    select_category_tree,
};
use vinted_draft::config::{Config, Env};
use vinted_draft::gui_fill::{DraftPlan, JevScreenProber, MacOsDriver, execute_fill_plan};
use vinted_draft::gui_probe::{DEFAULT_TARGETS, capture_macos_screen, probe_screen};
use vinted_draft::images::crop_from_analysis;
use vinted_draft::labels::{LabelDetectConfig, analyze_brand_and_size};
use vinted_draft::materials::{
    LiveMaterialBridge, MaterialOptionsConfig, analyze_materials, apply_materials_to_bridge,
    extract_material_options,
};
use vinted_draft::measure::{
    MeasureInput, MeasurementReport,
    bridge::{
        apply_measurements_to_bridge, extract_measurement_fields, values_from_measure_report,
    },
    grid::render_measurement_grids,
    measure_overview,
    provider::{CommandMeasurementProvider, JevMeasurementProvider, MeasurementProvider},
};
use vinted_draft::workflow::{
    DraftWorkflowRequest, GridExportContext, JevPackageSizeChooser, LabelResolver,
    LiveWorkflowBridge, WorkflowHooks, run_draft_workflow, save_draft_on_bridge,
    select_package_size_on_bridge,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

const USAGE: &str = "Aufruf: vinted-draft check-config | analyze FOTO | crop FOTO ANALYSIS.json --out PFAD.jpg | grid FOTO ANALYSIS.json --out-dir PFAD | measure FOTO ANALYSIS.json --input INPUT.json [--overlay PFAD] | materials --dom SNAPSHOT.json [--max-select N] [--crop-out PFAD.jpg] FOTO... | create --photo PFAD... [--overview PFAD] [--root Herren] [--title ...] [--description ...] [--price ...] [--brand ...] [--size ...] [--condition ...] [--measurements-report PFAD.json] [--measure NAME=CM...] [--package-size NAME] [--save-draft] [--url http://127.0.0.1:4720] | gui-probe ... | gui-fill --plan PLAN.json [--dry-run] | bridge [--plan PLAN.json] [--addr 127.0.0.1:4720] [--out-dir PFAD] | bridge-exec [--url http://127.0.0.1:4720] (auto-category | auto-materials | auto-attributes | auto-labels | auto-measurements | package-size NAME | save-draft | category NAME | fill | inspect [NOTE] | click ZIEL [--exact] | text ZIEL WERT | key TASTE | photo PFAD)";
const DEFAULT_EXEC_TIMEOUT_SECS: u64 = 15;

struct MeasureArgs {
    photo: PathBuf,
    analysis_path: PathBuf,
    input_path: PathBuf,
    overlay: Option<PathBuf>,
}

enum ProbeSource {
    Image(PathBuf),
    Capture {
        delay_secs: u64,
        screenshot_out: PathBuf,
    },
}

struct GuiProbeArgs {
    source: ProbeSource,
    targets: Vec<String>,
    overlay: Option<PathBuf>,
}

struct GuiFillArgs {
    plan_path: PathBuf,
    browser_override: Option<String>,
    max_scrolls_override: Option<usize>,
    work_dir: PathBuf,
    dry_run: bool,
}

struct BridgeArgs {
    debug_snapshots: bool,
    plan_path: Option<PathBuf>,
    addr: String,
    out_dir: PathBuf,
}

fn build_jev_client() -> Result<typesafe::blocking::Client, Error> {
    let key = Env::load_local()
        .first_non_empty(&["TYPESAFE_API_KEY", "JEV_API_KEY"])
        .ok_or("TYPESAFE_API_KEY oder JEV_API_KEY fehlt")?;
    typesafe::Client::builder()
        .api_key(key)
        .base_url("https://api.typesafe.ai")
        .build_blocking()
        .map_err(|_| "Jev-Client konnte nicht initialisiert werden".into())
}

fn parse_measure_args(args: &[OsString]) -> Result<MeasureArgs, Error> {
    if args.len() < 3 {
        return Err(USAGE.into());
    }
    let photo = PathBuf::from(&args[1]);
    let analysis_path = PathBuf::from(&args[2]);
    let mut input_path = None;
    let mut overlay = None;

    let mut rest = args[3..].iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or(USAGE)?;
        match flag.to_str() {
            Some("--input") => input_path = Some(PathBuf::from(value)),
            Some("--overlay") => overlay = Some(PathBuf::from(value)),
            _ => return Err(USAGE.into()),
        }
    }

    Ok(MeasureArgs {
        photo,
        analysis_path,
        input_path: input_path.ok_or(USAGE)?,
        overlay,
    })
}

fn parse_gui_probe_args(args: &[OsString]) -> Result<GuiProbeArgs, Error> {
    let mut image_path = None;
    let mut capture = false;
    let mut delay_secs: u64 = 3;
    let mut screenshot_out = PathBuf::from("../tmp/gui-probe-screen.png");
    let mut targets: Option<Vec<String>> = None;
    let mut overlay = None;

    let mut rest = args[1..].iter();
    while let Some(flag) = rest.next() {
        match flag.to_str() {
            Some("--capture") => capture = true,
            Some("--image") => image_path = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            Some("--delay") => {
                let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                delay_secs = raw.parse()?;
            }
            Some("--screenshot-out") => screenshot_out = PathBuf::from(rest.next().ok_or(USAGE)?),
            Some("--overlay") => overlay = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            Some("--targets") => {
                let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                targets = Some(
                    raw.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect(),
                );
            }
            _ => return Err(USAGE.into()),
        }
    }

    let source = match (image_path, capture) {
        (Some(path), false) => ProbeSource::Image(path),
        (None, true) => ProbeSource::Capture {
            delay_secs,
            screenshot_out,
        },
        _ => return Err(USAGE.into()),
    };

    let targets =
        targets.unwrap_or_else(|| DEFAULT_TARGETS.iter().map(|&s| s.to_owned()).collect());

    Ok(GuiProbeArgs {
        source,
        targets,
        overlay,
    })
}

fn parse_gui_fill_args(args: &[OsString]) -> Result<GuiFillArgs, Error> {
    let mut plan_path = None;
    let mut browser_override = None;
    let mut max_scrolls_override = None;
    let mut work_dir = PathBuf::from("../tmp/gui-fill-run");
    let mut dry_run = false;

    let mut rest = args[1..].iter();
    while let Some(flag) = rest.next() {
        match flag.to_str() {
            Some("--dry-run") => dry_run = true,
            Some("--plan") => plan_path = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            Some("--browser") => {
                let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                browser_override = Some(raw.to_owned());
            }
            Some("--max-scrolls") => {
                let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                max_scrolls_override = Some(raw.parse()?);
            }
            Some("--work-dir") => work_dir = PathBuf::from(rest.next().ok_or(USAGE)?),
            _ => return Err(USAGE.into()),
        }
    }

    Ok(GuiFillArgs {
        plan_path: plan_path.ok_or(USAGE)?,
        browser_override,
        max_scrolls_override,
        work_dir,
        dry_run,
    })
}

fn parse_bridge_args(args: &[OsString]) -> Result<BridgeArgs, Error> {
    let mut debug_snapshots = false;
    let mut plan_path = None;
    let mut addr = DEFAULT_BRIDGE_ADDR.to_owned();
    let mut out_dir = PathBuf::from("../tmp/vinted-dom");

    let mut rest = args[1..].iter();
    while let Some(flag) = rest.next() {
        if flag == "--debug-snapshots" {
            debug_snapshots = true;
            continue;
        }
        let value = rest.next().ok_or(USAGE)?;
        match flag.to_str() {
            Some("--plan") => plan_path = Some(PathBuf::from(value)),
            Some("--addr") => addr = value.to_str().ok_or(USAGE)?.to_owned(),
            Some("--out-dir") => out_dir = PathBuf::from(value),
            _ => return Err(USAGE.into()),
        }
    }

    Ok(BridgeArgs {
        debug_snapshots,
        plan_path,
        addr,
        out_dir,
    })
}

fn run_analyze(photo: &Path) -> Result<(), Error> {
    let client = build_jev_client()?;
    eprintln!("provider=jev model={}", vinted_draft::analysis::MODEL);
    let result = vinted_draft::analysis::analyze(&client, photo)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn run_grid(args: &[OsString]) -> Result<(), Error> {
    // vinted-draft grid FOTO ANALYSIS.json --out-dir PFAD
    if args.len() != 5 || args[3].to_str() != Some("--out-dir") {
        return Err(USAGE.into());
    }
    let photo = Path::new(&args[1]);
    let analysis: Analysis = serde_json::from_str(&fs::read_to_string(&args[2])?)?;
    let out_dir = Path::new(&args[4]);
    let artifacts = render_measurement_grids(photo, analysis.ruler_box, out_dir)?;
    println!("{}", serde_json::to_string_pretty(&artifacts)?);
    Ok(())
}

fn run_measure(args: &[OsString]) -> Result<(), Error> {
    let parsed = parse_measure_args(args)?;
    let analysis: Analysis = serde_json::from_str(&fs::read_to_string(&parsed.analysis_path)?)?;
    let input: MeasureInput = serde_json::from_str(&fs::read_to_string(&parsed.input_path)?)?;
    eprintln!("measure=deterministic (kein API-Aufruf)");
    let report = measure_overview(&parsed.photo, &analysis, &input, parsed.overlay.as_deref())?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn run_gui_probe(args: &[OsString]) -> Result<(), Error> {
    let parsed = parse_gui_probe_args(args)?;
    // Validate API key before taking any screenshot or doing network work.
    let client = build_jev_client()?;
    let screenshot = match parsed.source {
        ProbeSource::Image(path) => path,
        ProbeSource::Capture {
            delay_secs,
            screenshot_out,
        } => {
            if let Some(parent) = screenshot_out.parent() {
                fs::create_dir_all(parent)?;
            }
            eprintln!(
                "capture=macos delay={}s target={}",
                delay_secs,
                screenshot_out.display()
            );
            capture_macos_screen(&screenshot_out, delay_secs)?;
            screenshot_out
        }
    };
    eprintln!(
        "gui-probe=dry-run provider=jev model={} targets={}",
        vinted_draft::analysis::MODEL,
        parsed.targets.len()
    );
    let report = probe_screen(
        &client,
        &screenshot,
        &parsed.targets,
        parsed.overlay.as_deref(),
    )?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn run_gui_fill(args: &[OsString]) -> Result<(), Error> {
    let parsed = parse_gui_fill_args(args)?;
    let mut plan: DraftPlan = serde_json::from_str(&fs::read_to_string(&parsed.plan_path)?)?;
    if let Some(browser) = parsed.browser_override {
        plan.browser = Some(browser);
    }
    if let Some(max_scrolls) = parsed.max_scrolls_override {
        plan.max_scrolls = Some(max_scrolls);
    }
    let client = build_jev_client()?;
    let mut driver = MacOsDriver::new();
    let mut prober = JevScreenProber::new(&client);
    eprintln!(
        "gui-fill={} provider=jev model={} actions={}",
        if parsed.dry_run { "dry-run" } else { "live" },
        vinted_draft::analysis::MODEL,
        plan.actions.len()
    );
    let report = execute_fill_plan(
        &mut driver,
        &mut prober,
        &plan,
        &parsed.work_dir,
        parsed.dry_run,
    )?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn run_bridge(args: &[OsString]) -> Result<(), Error> {
    let parsed = parse_bridge_args(args)?;
    let plan: DraftPlan = match &parsed.plan_path {
        Some(path) => serde_json::from_str(&fs::read_to_string(path)?)?,
        None => DraftPlan {
            browser: None,
            max_scrolls: None,
            actions: Vec::new(),
        },
    };
    let server = BridgeServer::bind(BridgeConfig {
        token: SessionToken::generate()?,
        debug_snapshots: parsed.debug_snapshots,
        addr: parsed.addr,
        plan,
        out_dir: parsed.out_dir.clone(),
    })?;
    eprintln!("bridge listening on http://{}", server.local_addr());
    eprintln!(
        "Koppeln über das Violentmonkey-Menü. Schlüsseldatei: {}",
        server.install_token()?.display()
    );
    eprintln!("Beenden mit Ctrl+C.");
    server.serve_forever()
}

fn run_crop(args: &[OsString]) -> Result<(), Error> {
    // vinted-draft crop FOTO ANALYSIS.json --out PFAD.jpg
    if args.len() != 5 || args[3].to_str() != Some("--out") {
        return Err(USAGE.into());
    }
    let photo = Path::new(&args[1]);
    let analysis: Analysis = serde_json::from_str(&fs::read_to_string(&args[2])?)?;
    let out = Path::new(&args[4]);
    let [x, y, w, h] = crop_from_analysis(photo, &analysis, out)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "output": out.display().to_string(),
            "crop_rect": [x, y, w, h],
        }))?
    );
    Ok(())
}

enum ExecAction {
    Command(BrowserCommand),
    Photo(PathBuf),
    Category(String),
    AutoCategory {
        photo: PathBuf,
        root: String,
    },
    AutoMaterials {
        photos: Vec<PathBuf>,
        max_selections: Option<usize>,
        crop_out: Option<PathBuf>,
    },
    AutoAttributes {
        photo: Option<PathBuf>,
        request: AttributeRequest,
    },
    AutoLabels {
        photos: Vec<PathBuf>,
        extra_brands: Vec<String>,
        config: LabelDetectConfig,
    },
    AutoMeasurements {
        inspect_only: bool,
        report_path: Option<PathBuf>,
        overrides: BTreeMap<String, f64>,
    },
    PackageSize(String),
    SaveDraft,
}

fn parse_bridge_exec(args: &[OsString]) -> Result<(String, Duration, ExecAction), Error> {
    let mut url = format!("http://{DEFAULT_BRIDGE_ADDR}");
    let mut timeout_secs = DEFAULT_EXEC_TIMEOUT_SECS;
    let mut idx = 1;
    while idx < args.len() {
        match args[idx].to_str() {
            Some("--url") => {
                url = args
                    .get(idx + 1)
                    .ok_or(USAGE)?
                    .to_str()
                    .ok_or(USAGE)?
                    .to_owned();
                idx += 2;
            }
            Some("--timeout-secs") => {
                timeout_secs = args
                    .get(idx + 1)
                    .ok_or(USAGE)?
                    .to_str()
                    .ok_or(USAGE)?
                    .parse()?;
                idx += 2;
            }
            _ => break,
        }
    }

    let sub = args.get(idx).and_then(|s| s.to_str()).ok_or(USAGE)?;
    let tail = &args[idx + 1..];
    let action = match sub {
        "auto-category" if tail.len() == 1 || tail.len() == 3 => {
            let photo = PathBuf::from(&tail[0]);
            let root = if tail.len() == 3 {
                if tail[1].to_str() != Some("--root") {
                    return Err(USAGE.into());
                }
                tail[2].to_str().ok_or(USAGE)?.to_owned()
            } else {
                DEFAULT_ROOT_CATEGORY.to_owned()
            };
            ExecAction::AutoCategory { photo, root }
        }
        "auto-materials" => {
            let mut max_selections = None;
            let mut crop_out = None;
            let mut photos = Vec::new();
            let mut rest = tail.iter();
            while let Some(arg) = rest.next() {
                match arg.to_str() {
                    Some("--max-select") => {
                        let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                        max_selections = Some(raw.parse()?);
                    }
                    Some("--crop-out") => crop_out = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
                    Some(flag) if flag.starts_with("--") => return Err(USAGE.into()),
                    _ => photos.push(PathBuf::from(arg)),
                }
            }
            if photos.is_empty() {
                return Err(USAGE.into());
            }
            ExecAction::AutoMaterials {
                photos,
                max_selections,
                crop_out,
            }
        }
        "auto-attributes" => {
            let mut photo = None;
            let mut request = AttributeRequest::default();
            let mut rest = tail.iter();
            while let Some(flag) = rest.next() {
                let val = rest.next().ok_or(USAGE)?;
                match flag.to_str() {
                    Some("--photo") => photo = Some(PathBuf::from(val)),
                    Some("--brand") => request.brand = Some(val.to_str().ok_or(USAGE)?.to_owned()),
                    Some("--size") => request.size = Some(val.to_str().ok_or(USAGE)?.to_owned()),
                    Some("--condition") => {
                        request.condition = Some(val.to_str().ok_or(USAGE)?.to_owned());
                    }
                    _ => return Err(USAGE.into()),
                }
            }
            if photo.is_none()
                && request.brand.is_none()
                && request.size.is_none()
                && request.condition.is_none()
            {
                return Err(USAGE.into());
            }
            ExecAction::AutoAttributes { photo, request }
        }
        "auto-labels" => {
            let mut photos = Vec::new();
            let mut extra_brands = Vec::new();
            let mut config = LabelDetectConfig::default();
            let mut rest = tail.iter();
            while let Some(arg) = rest.next() {
                match arg.to_str() {
                    Some("--brand-candidates") => {
                        let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                        extra_brands.extend(
                            raw.split(',')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned),
                        );
                    }
                    Some("--brand-crop-out") => {
                        config.brand_crop_out = Some(PathBuf::from(rest.next().ok_or(USAGE)?));
                    }
                    Some("--size-crop-out") => {
                        config.size_crop_out = Some(PathBuf::from(rest.next().ok_or(USAGE)?));
                    }
                    Some(flag) if flag.starts_with("--") => return Err(USAGE.into()),
                    _ => photos.push(PathBuf::from(arg)),
                }
            }
            if photos.is_empty() {
                return Err(USAGE.into());
            }
            ExecAction::AutoLabels {
                photos,
                extra_brands,
                config,
            }
        }
        "auto-measurements" => {
            let mut inspect_only = false;
            let mut report_path = None;
            let mut overrides = BTreeMap::new();
            let mut rest = tail.iter();
            while let Some(flag) = rest.next() {
                match flag.to_str() {
                    Some("--inspect-only") => inspect_only = true,
                    Some("--report") => {
                        report_path = Some(PathBuf::from(rest.next().ok_or(USAGE)?))
                    }
                    Some("--set") => {
                        let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                        let (k, v) = raw.split_once('=').ok_or(USAGE)?;
                        overrides.insert(k.trim().to_owned(), v.trim().parse::<f64>()?);
                    }
                    _ => return Err(USAGE.into()),
                }
            }
            if !inspect_only && report_path.is_none() && overrides.is_empty() {
                return Err(USAGE.into());
            }
            ExecAction::AutoMeasurements {
                inspect_only,
                report_path,
                overrides,
            }
        }
        "package-size" if tail.len() == 1 => {
            ExecAction::PackageSize(tail[0].to_str().ok_or(USAGE)?.to_owned())
        }
        "save-draft" if tail.is_empty() => ExecAction::SaveDraft,
        "category" if tail.len() == 1 => {
            ExecAction::Category(tail[0].to_str().ok_or(USAGE)?.to_owned())
        }
        "fill" if tail.is_empty() => ExecAction::Command(BrowserCommand::FillPlan),
        "inspect" if tail.len() <= 1 => {
            let note = tail
                .first()
                .and_then(|s| s.to_str())
                .unwrap_or("inspect")
                .to_owned();
            ExecAction::Command(BrowserCommand::InspectDom { note })
        }
        "click" if (1..=2).contains(&tail.len()) => {
            let target = tail[0].to_str().ok_or(USAGE)?.to_owned();
            let exact = match tail.get(1).and_then(|s| s.to_str()) {
                None => false,
                Some("--exact") => true,
                _ => return Err(USAGE.into()),
            };
            ExecAction::Command(BrowserCommand::Click { target, exact })
        }
        "text" if tail.len() == 2 => ExecAction::Command(BrowserCommand::SetText {
            target: tail[0].to_str().ok_or(USAGE)?.to_owned(),
            value: tail[1].to_str().ok_or(USAGE)?.to_owned(),
        }),
        "key" if tail.len() == 1 => ExecAction::Command(BrowserCommand::PressKey {
            key: tail[0].to_str().ok_or(USAGE)?.to_owned(),
        }),
        "photo" if tail.len() == 1 => ExecAction::Photo(PathBuf::from(&tail[0])),
        _ => return Err(USAGE.into()),
    };

    Ok((url, Duration::from_secs(timeout_secs), action))
}

fn run_bridge_exec(args: &[OsString]) -> Result<(), Error> {
    let (url, timeout, action) = parse_bridge_exec(args)?;
    let client = BridgeClient::new(url, SessionToken::load()?)?;
    if let ExecAction::AutoCategory { photo, root } = action {
        let jev_client = build_jev_client()?;
        let mut live_bridge = LiveCategoryBridge::new(&client, timeout);
        let mut chooser = JevCategoryChooser::new(&jev_client, &photo)?;
        let report = select_category_tree(
            &mut live_bridge,
            &mut chooser,
            &CategoryTreeConfig {
                root_category: root,
                ..CategoryTreeConfig::default()
            },
        )?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if let ExecAction::AutoMaterials {
        photos,
        max_selections,
        crop_out,
    } = action
    {
        let jev_client = build_jev_client()?;
        let mut live_bridge = LiveMaterialBridge::new(&client, timeout);
        let config = MaterialOptionsConfig {
            max_selections,
            crop_out,
        };
        let report = apply_materials_to_bridge(&mut live_bridge, |options| {
            analyze_materials(&jev_client, &photos, options, &config)
        })?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if let ExecAction::AutoAttributes { photo, request } = action {
        let mut live_bridge = LiveAttributeBridge::new(&client, timeout);
        let report = if let Some(photo_path) = photo {
            let jev_client = build_jev_client()?;
            let mut color_chooser = JevColorChooser::new(&jev_client, &photo_path)?;
            let mut cond_chooser = JevConditionChooser::new(&jev_client, &photo_path)?;
            apply_attributes_to_bridge(
                &mut live_bridge,
                Some(&mut color_chooser),
                Some(&mut cond_chooser),
                &request,
            )?
        } else {
            apply_attributes_to_bridge(&mut live_bridge, None, None, &request)?
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if let ExecAction::AutoLabels {
        photos,
        extra_brands,
        config,
    } = action
    {
        return run_auto_labels(&client, timeout, &photos, &extra_brands, &config);
    }
    if let ExecAction::AutoMeasurements {
        inspect_only,
        report_path,
        overrides,
    } = action
    {
        return run_auto_measurements(
            &client,
            timeout,
            inspect_only,
            report_path.as_deref(),
            &overrides,
        );
    }
    if let ExecAction::PackageSize(wanted) = action {
        let mut live = LiveWorkflowBridge::new(&client, timeout);
        let chosen = select_package_size_on_bridge(&mut live, &wanted)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "package_size": chosen }))?
        );
        return Ok(());
    }
    if matches!(action, ExecAction::SaveDraft) {
        let mut live = LiveWorkflowBridge::new(&client, timeout);
        save_draft_on_bridge(&mut live)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "draft_saved": true }))?
        );
        return Ok(());
    }
    let outcome = match action {
        ExecAction::AutoCategory { .. }
        | ExecAction::AutoMaterials { .. }
        | ExecAction::AutoAttributes { .. }
        | ExecAction::AutoLabels { .. }
        | ExecAction::AutoMeasurements { .. }
        | ExecAction::PackageSize(_)
        | ExecAction::SaveDraft => unreachable!(),
        ExecAction::Command(cmd) => client.exec(&cmd, timeout)?,
        ExecAction::Photo(path) => client.attach_photo_file(&path, timeout)?,
        ExecAction::Category(label) => {
            let inspect = |note: &str| -> Result<_, Error> {
                let result =
                    client.exec(&BrowserCommand::InspectDom { note: note.into() }, timeout)?;
                if !result.ok {
                    return Err(result.detail.into());
                }
                result.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
            };
            let before = inspect("before-category")?;
            let id = vinted_draft::category::category_target(&before, &label)?;
            let mut action = client.exec(
                &BrowserCommand::Click {
                    target: id.into(),
                    exact: true,
                },
                timeout,
            )?;
            if !action.ok {
                return Err(action.detail.into());
            }
            // Inspect again, rather than trusting a click on a text node or a stale menu.
            let after = inspect("after-category")?;
            vinted_draft::category::verify_category_step(&before, &after, &label)?;
            action.snapshot = Some(after);
            action
        }
    };
    println!("{}", serde_json::to_string_pretty(&outcome)?);
    if outcome.ok {
        Ok(())
    } else {
        Err(format!("Browser-Aktion fehlgeschlagen: {}", outcome.detail).into())
    }
}

fn collect_live_labels(
    bridge: &mut LiveAttributeBridge<'_>,
    trigger: &str,
    extract: fn(&DomSnapshot) -> Vec<vinted_draft::attributes::DomOption>,
) -> Result<Vec<String>, Error> {
    let _ = bridge.click_id(trigger)?;
    let open = bridge.inspect("auto-labels-read")?;
    let labels = extract(&open).into_iter().map(|o| o.label).collect();
    if !open.overlays.is_empty() {
        let _ = bridge.press_key("Escape")?;
        let _ = bridge.inspect("auto-labels-close")?;
    }
    Ok(labels)
}

fn run_auto_labels(
    client: &BridgeClient,
    timeout: Duration,
    photos: &[PathBuf],
    extra_brands: &[String],
    config: &LabelDetectConfig,
) -> Result<(), Error> {
    let jev_client = build_jev_client()?;
    let mut bridge = LiveAttributeBridge::new(client, timeout);

    let size_options = collect_live_labels(&mut bridge, SIZE_TRIGGER_TESTID, extract_size_options)?;
    let mut brand_candidates =
        collect_live_labels(&mut bridge, BRAND_TRIGGER_TESTID, extract_brand_options)?;
    for extra in extra_brands {
        if !brand_candidates
            .iter()
            .any(|b| b.eq_ignore_ascii_case(extra))
        {
            brand_candidates.push(extra.clone());
        }
    }

    let detection = analyze_brand_and_size(
        &jev_client,
        photos,
        &brand_candidates,
        &size_options,
        config,
    )?;
    let req = AttributeRequest {
        brand: detection.brand.as_ref().map(|b| b.label.clone()),
        size: detection.size.as_ref().map(|s| s.label.clone()),
        condition: None,
    };
    let applied = if req.brand.is_some() || req.size.is_some() {
        Some(apply_attributes_to_bridge(&mut bridge, None, None, &req)?)
    } else {
        None
    };

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "detection": detection,
            "applied": applied,
        }))?
    );
    Ok(())
}

fn run_auto_measurements(
    client: &BridgeClient,
    timeout: Duration,
    inspect_only: bool,
    report_path: Option<&Path>,
    overrides: &BTreeMap<String, f64>,
) -> Result<(), Error> {
    let mut bridge = LiveAttributeBridge::new(client, timeout);
    if inspect_only {
        let dom = bridge.inspect("auto-measurements-inspect")?;
        let fields = extract_measurement_fields(&dom);
        println!("{}", serde_json::to_string_pretty(&fields)?);
        return Ok(());
    }
    let mut values = if let Some(path) = report_path {
        let report: MeasurementReport = serde_json::from_str(&fs::read_to_string(path)?)?;
        values_from_measure_report(&report)
    } else {
        BTreeMap::new()
    };
    for (k, &v) in overrides {
        values.insert(k.clone(), v);
    }
    let applied = apply_measurements_to_bridge(&mut bridge, &values)?;
    println!("{}", serde_json::to_string_pretty(&applied)?);
    Ok(())
}

struct MaterialsArgs {
    dom_path: PathBuf,
    max_selections: Option<usize>,
    crop_out: Option<PathBuf>,
    photos: Vec<PathBuf>,
}

fn parse_materials_args(args: &[OsString]) -> Result<MaterialsArgs, Error> {
    let mut dom_path = None;
    let mut max_selections = None;
    let mut crop_out = None;
    let mut photos = Vec::new();

    let mut rest = args[1..].iter();
    while let Some(arg) = rest.next() {
        match arg.to_str() {
            Some("--dom") => dom_path = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            Some("--max-select") => {
                let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                max_selections = Some(raw.parse()?);
            }
            Some("--crop-out") => crop_out = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            Some(flag) if flag.starts_with("--") => return Err(USAGE.into()),
            _ => photos.push(PathBuf::from(arg)),
        }
    }

    if photos.is_empty() {
        return Err(USAGE.into());
    }
    Ok(MaterialsArgs {
        dom_path: dom_path.ok_or(USAGE)?,
        max_selections,
        crop_out,
        photos,
    })
}

fn load_dom_snapshot(path: &Path) -> Result<DomSnapshot, Error> {
    let raw: serde_json::Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    // Accept both raw DomSnapshot files and `bridge-exec` CommandOutcome JSON (`.snapshot`).
    let snap_val = raw.get("snapshot").cloned().unwrap_or(raw);
    Ok(serde_json::from_value(snap_val)?)
}

fn run_materials(args: &[OsString]) -> Result<(), Error> {
    let parsed = parse_materials_args(args)?;
    let dom = load_dom_snapshot(&parsed.dom_path)?;
    let options = extract_material_options(&dom);
    let client = build_jev_client()?;
    eprintln!(
        "materials provider=jev model={} photos={} options={}",
        vinted_draft::analysis::MODEL,
        parsed.photos.len(),
        options.len()
    );
    let report = analyze_materials(
        &client,
        &parsed.photos,
        &options,
        &MaterialOptionsConfig {
            max_selections: parsed.max_selections,
            crop_out: parsed.crop_out,
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

struct CreateArgs {
    url: String,
    timeout: Duration,
    overview_photo: Option<PathBuf>,
    px_per_cm: Option<f64>,
    measure_cmd: Option<String>,
    analysis_path: Option<PathBuf>,
    measure_overlay: Option<PathBuf>,
    request: DraftWorkflowRequest,
}

fn parse_create_args(args: &[OsString]) -> Result<CreateArgs, Error> {
    let mut url = format!("http://{DEFAULT_BRIDGE_ADDR}");
    let mut timeout_secs = DEFAULT_EXEC_TIMEOUT_SECS;
    let mut overview_photo = None;
    let mut px_per_cm = None;
    let mut measure_cmd = None;
    let mut analysis_path = None;
    let mut measure_overlay = None;
    let mut request = DraftWorkflowRequest {
        root_category: DEFAULT_ROOT_CATEGORY.to_owned(),
        ..DraftWorkflowRequest::default()
    };

    let mut rest = args[1..].iter();
    while let Some(flag) = rest.next() {
        match flag.to_str() {
            Some("--save-draft") => request.save_draft = true,
            Some("--url") => url = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned(),
            Some("--timeout-secs") => {
                timeout_secs = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.parse()?;
            }
            Some("--photo") => request
                .photos
                .push(PathBuf::from(rest.next().ok_or(USAGE)?)),
            Some("--overview") => overview_photo = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            Some("--px-per-cm") => {
                px_per_cm = Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.parse()?);
            }
            Some("--measure-cmd") => {
                measure_cmd = Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned());
            }
            Some("--analysis") => analysis_path = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            Some("--measure-overlay") => {
                measure_overlay = Some(PathBuf::from(rest.next().ok_or(USAGE)?));
            }
            Some("--root") => {
                request.root_category = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned();
            }
            Some("--title") => {
                request.title = Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned());
            }
            Some("--description") => {
                request.description =
                    Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned());
            }
            Some("--price") => {
                request.price = Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned());
            }
            Some("--brand") => {
                request.brand = Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned());
            }
            Some("--size") => {
                request.size = Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned());
            }
            Some("--condition") => {
                request.condition =
                    Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned());
            }
            Some("--package-size") => {
                request.package_size =
                    Some(rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.to_owned());
            }
            Some("--measurements-report") => {
                let path = PathBuf::from(rest.next().ok_or(USAGE)?);
                let report: MeasurementReport = serde_json::from_str(&fs::read_to_string(path)?)?;
                request
                    .measurements
                    .extend(values_from_measure_report(&report));
            }
            Some("--measure") => {
                let raw = rest.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?;
                let (k, v) = raw.split_once('=').ok_or(USAGE)?;
                request
                    .measurements
                    .insert(k.trim().to_owned(), v.trim().parse::<f64>()?);
            }
            _ => return Err(USAGE.into()),
        }
    }

    Ok(CreateArgs {
        url,
        timeout: Duration::from_secs(timeout_secs),
        overview_photo,
        px_per_cm,
        measure_cmd,
        analysis_path,
        measure_overlay,
        request,
    })
}

struct JevLabelResolver<'a> {
    client: &'a typesafe::blocking::Client,
    photos: Vec<PathBuf>,
}

impl LabelResolver for JevLabelResolver<'_> {
    fn resolve_labels(
        &mut self,
        brand_candidates: &[String],
        size_options: &[String],
    ) -> Result<vinted_draft::labels::BrandSizeReport, Error> {
        analyze_brand_and_size(
            self.client,
            &self.photos,
            brand_candidates,
            size_options,
            &LabelDetectConfig::default(),
        )
    }
}

fn prepare_overview_and_crop(
    jev_client: &typesafe::blocking::Client,
    raw_overview: &Path,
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
    // see the clean garment while `--measure-cmd` keeps the original photo.
    if !explicit_overview && analysis.ruler_box.is_some() && !request.photos.is_empty() {
        let out_dir = PathBuf::from("../tmp");
        fs::create_dir_all(&out_dir)?;
        let cropped = out_dir.join(format!("auto-crop-{}.jpg", std::process::id()));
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

fn run_create(args: &[OsString]) -> Result<(), Error> {
    let mut parsed = parse_create_args(args)?;
    if parsed.request.photos.len() > 20 {
        return Err("Maximal 20 Fotos".into());
    }
    let bridge_client = BridgeClient::new(parsed.url, SessionToken::load()?)?;
    let mut live_bridge = LiveWorkflowBridge::new(&bridge_client, parsed.timeout);
    let raw_overview = parsed
        .overview_photo
        .clone()
        .or_else(|| parsed.request.photos.first().cloned());

    let report = if let Some(overview_path) = raw_overview {
        let jev_client = build_jev_client()?;
        let (classification_photo, analysis) = prepare_overview_and_crop(
            &jev_client,
            &overview_path,
            parsed.overview_photo.is_some(),
            parsed.analysis_path.as_deref(),
            &mut parsed.request,
        )?;
        let mut cat_chooser = JevCategoryChooser::new(&jev_client, &classification_photo)?;
        let mut color_chooser = JevColorChooser::new(&jev_client, &classification_photo)?;
        let mut cond_chooser = JevConditionChooser::new(&jev_client, &classification_photo)?;
        let mut pkg_chooser = JevPackageSizeChooser::new(&jev_client, &classification_photo)?;
        let mut label_resolver = JevLabelResolver {
            client: &jev_client,
            photos: parsed.request.photos.clone(),
        };
        let saved_analysis_path = match &parsed.analysis_path {
            Some(p) => p.clone(),
            None => {
                let dir = PathBuf::from("../tmp");
                fs::create_dir_all(&dir)?;
                let p = dir.join(format!("create-analysis-{}.json", std::process::id()));
                fs::write(&p, serde_json::to_string_pretty(&analysis)?)?;
                p
            }
        };
        let grid_export = GridExportContext {
            overview_photo: overview_path.clone(),
            analysis_path: Some(saved_analysis_path),
            ruler_box: analysis.ruler_box,
            grid_dir: PathBuf::from("../tmp").join(format!("measure-grid-{}", std::process::id())),
        };
        let mut cmd_measurer = parsed.measure_cmd.map(|cmd| {
            CommandMeasurementProvider::new(
                cmd,
                overview_path.clone(),
                Some(analysis),
                parsed.measure_overlay.clone(),
            )
        });
        let mut jev_measurer = match (cmd_measurer.is_none(), parsed.px_per_cm) {
            (true, Some(scale)) => Some(JevMeasurementProvider::new(
                &jev_client,
                &overview_path,
                scale,
                parsed.measure_overlay,
            )?),
            _ => None,
        };
        let meas_provider: Option<&mut dyn MeasurementProvider> =
            if let Some(p) = cmd_measurer.as_mut() {
                Some(p as &mut dyn MeasurementProvider)
            } else {
                jev_measurer
                    .as_mut()
                    .map(|p| p as &mut dyn MeasurementProvider)
            };
        let photos_for_mat = parsed.request.photos.clone();
        let mat_cfg = MaterialOptionsConfig::default();
        run_draft_workflow(
            &mut live_bridge,
            WorkflowHooks {
                category_chooser: Some(&mut cat_chooser),
                color_chooser: Some(&mut color_chooser),
                condition_chooser: Some(&mut cond_chooser),
                label_resolver: Some(&mut label_resolver),
                package_size_chooser: Some(&mut pkg_chooser),
                measurement_provider: meas_provider,
                grid_export: Some(grid_export),
            },
            Some(|options: &[vinted_draft::materials::MaterialOption]| {
                analyze_materials(&jev_client, &photos_for_mat, options, &mat_cfg)
            }),
            &parsed.request,
        )?
    } else {
        type NoMatFn = fn(
            &[vinted_draft::materials::MaterialOption],
        ) -> Result<vinted_draft::materials::MaterialAnalysis, Error>;
        run_draft_workflow::<NoMatFn>(
            &mut live_bridge,
            WorkflowHooks::default(),
            None,
            &parsed.request,
        )?
    };

    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.first().and_then(|s| s.to_str()) {
        Some("preview") if args.len() == 2 => {
            use std::io::Write;
            match vinted_draft::images::listing_jpeg(Path::new(&args[1])) {
                Ok(bytes) if std::io::stdout().lock().write_all(&bytes).is_ok() => {
                    ExitCode::SUCCESS
                }
                _ => ExitCode::FAILURE,
            }
        }
        Some("create") => match run_create(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Entwurf-Workflow fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("analyze") if args.len() == 2 => match run_analyze(Path::new(&args[1])) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Analyse fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("crop") => match run_crop(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Zuschnitt fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("grid") => match run_grid(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Gitter-Export fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("measure") => match run_measure(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Messung fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("materials") => match run_materials(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Material-Analyse fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("gui-probe") => match run_gui_probe(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("GUI-Probe fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("gui-fill") => match run_gui_fill(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("GUI-Fill fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("bridge") => match run_bridge(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Bridge fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("bridge-exec") => match run_bridge_exec(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Bridge-Befehl fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        },
        Some("check-config") if args.len() == 1 => match Config::from_env() {
            Ok(config) => {
                println!("RULER_LENGTH_CM={}", config.ruler_length_cm);
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}
