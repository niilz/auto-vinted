use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};
use vinted_draft::analysis::Analysis;
use vinted_draft::attributes::{
    AttributeBridge, AttributeRequest, BRAND_TRIGGER_TESTID, JevColorChooser, SIZE_TRIGGER_TESTID,
    apply_attributes_to_bridge, extract_brand_options, extract_size_options,
};
use vinted_draft::bridge::DraftPlan;
use vinted_draft::bridge::{
    BridgeClient, BridgeConfig, BridgeServer, BrowserCommand, DomSnapshot, SessionToken,
    default_listener_addr,
};
use vinted_draft::category_tree::{
    CategoryTreeConfig, DEFAULT_ROOT_CATEGORY, JevCategoryChooser, select_category_tree,
};
use vinted_draft::config::{Config, Env};
use vinted_draft::images::crop_from_analysis;
use vinted_draft::labels::{LabelDetectConfig, analyze_brand_and_size};
use vinted_draft::materials::{
    MaterialOptionsConfig, analyze_materials, apply_materials_to_bridge, extract_material_options,
};
use vinted_draft::measure::{
    MeasureInput, MeasurementReport,
    bridge::{
        apply_measurements_to_bridge, extract_measurement_fields, values_from_measure_report,
    },
    grid::render_measurement_grids,
    measure_overview,
    provider::{JevMeasurementProvider, MeasurementProvider},
};
use vinted_draft::workflow::{
    BridgeAdapter, DraftWorkflowRequest, GridExportContext, LabelResolver, LiveWorkflowBridge,
    WorkflowHooks, run_draft_workflow, select_package_size_on_bridge,
};

type Error = Box<dyn std::error::Error + Send + Sync>;
mod args;
mod create;
mod execute;
use args::{BridgeArgs, Cli, MaterialsArgs, MeasureArgs};
use clap::Parser;

pub fn run() -> ExitCode {
    match dispatch(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
fn dispatch(command: Cli) -> Result<(), Error> {
    match command {
        Cli::CheckConfig => {
            println!("RULER_LENGTH_CM={}", Config::from_env()?.ruler_length_cm);
            Ok(())
        }
        Cli::Analyze { photo } => run_analyze(&photo),
        Cli::Preview { photo } => {
            use std::io::Write;
            std::io::stdout()
                .lock()
                .write_all(&vinted_draft::images::listing_jpeg(&photo)?)?;
            Ok(())
        }
        Cli::Crop {
            photo,
            analysis,
            out,
        } => run_crop(&photo, &analysis, &out),
        Cli::Grid {
            photo,
            analysis,
            out_dir,
        } => run_grid(&photo, &analysis, &out_dir),
        Cli::Measure(args) => run_measure(args),
        Cli::Bridge(args) => run_bridge(args),
        Cli::Materials(args) => run_materials(args),
        Cli::BridgeExec { connection, action } => execute::run(connection, action),
        Cli::Create(args) => create::run(*args),
    }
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

fn run_analyze(photo: &Path) -> Result<(), Error> {
    let client = build_jev_client()?;
    eprintln!("provider=jev model={}", vinted_draft::analysis::MODEL);
    let result = vinted_draft::analysis::analyze(&client, photo)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

fn run_grid(photo: &Path, analysis: &Path, out_dir: &Path) -> Result<(), Error> {
    let analysis: Analysis = serde_json::from_str(&fs::read_to_string(analysis)?)?;
    let artifacts = render_measurement_grids(photo, analysis.ruler_box, out_dir)?;
    println!("{}", serde_json::to_string_pretty(&artifacts)?);
    Ok(())
}

fn run_measure(parsed: MeasureArgs) -> Result<(), Error> {
    let analysis: Analysis = serde_json::from_str(&fs::read_to_string(&parsed.analysis_path)?)?;
    let input: MeasureInput = serde_json::from_str(&fs::read_to_string(&parsed.input_path)?)?;
    eprintln!("measure=deterministic (kein API-Aufruf)");
    let report = measure_overview(&parsed.photo, &analysis, &input, parsed.overlay.as_deref())?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

pub(super) fn default_tmp_dir(sub: &str) -> PathBuf {
    let base = if Path::new("vinted-draft/Cargo.toml").is_file() {
        Path::new("tmp")
    } else if Path::new("../vinted-draft/Cargo.toml").is_file() {
        Path::new("../tmp")
    } else {
        Path::new("tmp")
    };
    base.join(sub)
}

fn run_bridge(parsed: BridgeArgs) -> Result<(), Error> {
    let plan: DraftPlan = match &parsed.plan_path {
        Some(path) => serde_json::from_str(&fs::read_to_string(path)?)?,
        None => DraftPlan {
            browser: None,
            max_scrolls: None,
            actions: Vec::new(),
        },
    };
    let server = BridgeServer::bind(BridgeConfig {
        // Only a missing key opts into a fresh token. Never silently replace a
        // malformed credential that Firefox expects to reuse.
        token: match Env::load_local().get("VINTED_BRIDGE_TOKEN")? {
            Some(raw) => raw.parse()?,
            None => SessionToken::generate()?,
        },
        debug_snapshots: parsed.debug_snapshots,
        addr: parsed.addr,
        plan,
        out_dir: parsed
            .out_dir
            .unwrap_or_else(|| default_tmp_dir("vinted-dom")),
    })?;
    eprintln!("bridge listening on http://{}", server.local_addr());
    if server.local_addr().ip().is_unspecified() {
        eprintln!("Docker-Port nur auf 127.0.0.1 des Hosts veröffentlichen.");
    }
    eprintln!(
        "Koppeln über das Violentmonkey-Menü. Schlüsseldatei: {}",
        server.install_token()?.display()
    );
    eprintln!("Beenden mit Ctrl+C.");
    server.serve_forever()
}

fn run_crop(photo: &Path, analysis: &Path, out: &Path) -> Result<(), Error> {
    let analysis: Analysis = serde_json::from_str(&fs::read_to_string(analysis)?)?;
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

fn load_dom_snapshot(path: &Path) -> Result<DomSnapshot, Error> {
    let raw: serde_json::Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    // Accept both raw DomSnapshot files and `bridge-exec` CommandOutcome JSON (`.snapshot`).
    let snap_val = raw.get("snapshot").cloned().unwrap_or(raw);
    Ok(serde_json::from_value(snap_val)?)
}

fn run_materials(parsed: MaterialsArgs) -> Result<(), Error> {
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
