use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};
use vinted_draft::analysis::Analysis;
use vinted_draft::config::Config;
use vinted_draft::measure::{MeasureInput, measure_overview};

type Error = Box<dyn std::error::Error + Send + Sync>;

const USAGE: &str = "Aufruf: vinted-draft check-config | analyze FOTO | measure FOTO ANALYSIS.json --input INPUT.json [--overlay PFAD]";

struct MeasureArgs {
    photo: PathBuf,
    analysis_path: PathBuf,
    input_path: PathBuf,
    overlay: Option<PathBuf>,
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

fn run_analyze(photo: &Path) -> Result<(), Error> {
    let key = ["TYPESAFE_API_KEY", "JEV_API_KEY"]
        .into_iter()
        .filter_map(|k| env::var(k).ok())
        .find(|v| !v.trim().is_empty())
        .ok_or("TYPESAFE_API_KEY oder JEV_API_KEY fehlt")?;
    let client = typesafe::Client::builder()
        .api_key(key)
        .base_url("https://api.typesafe.ai")
        .build_blocking()
        .map_err(|_| "Jev-Client konnte nicht initialisiert werden")?;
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
