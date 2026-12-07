use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};
use vinted_draft::analysis::Analysis;
use vinted_draft::config::{Config, Env};
use vinted_draft::gui_fill::{DraftPlan, JevScreenProber, MacOsDriver, execute_fill_plan};
use vinted_draft::gui_probe::{DEFAULT_TARGETS, capture_macos_screen, probe_screen};
use vinted_draft::measure::{MeasureInput, measure_overview};

type Error = Box<dyn std::error::Error + Send + Sync>;

const USAGE: &str = "Aufruf: vinted-draft check-config | analyze FOTO | measure FOTO ANALYSIS.json --input INPUT.json [--overlay PFAD] | gui-probe (--image SCREENSHOT.png | --capture [--delay SEK]) [--targets FELD1,FELD2] [--overlay PFAD] | gui-fill --plan PLAN.json [--browser Firefox] [--max-scrolls 6] [--dry-run]";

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

fn run_analyze(photo: &Path) -> Result<(), Error> {
    let client = build_jev_client()?;
    eprintln!("provider=jev model={}", vinted_draft::analysis::MODEL);
    let result = vinted_draft::analysis::analyze(&client, photo)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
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

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.first().and_then(|s| s.to_str()) {
        Some("analyze") if args.len() == 2 => match run_analyze(Path::new(&args[1])) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Analyse fehlgeschlagen: {err}");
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
