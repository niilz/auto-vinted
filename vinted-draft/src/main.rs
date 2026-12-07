use std::{env, process::ExitCode};
use vinted_draft::config::Config;

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let [cmd, photo] = args.as_slice()
        && cmd == "analyze"
    {
        let result = (|| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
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
            let result = vinted_draft::analysis::analyze(&client, photo.as_ref())?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(())
        })();
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Analyse fehlgeschlagen: {err}");
                ExitCode::FAILURE
            }
        };
    }
    if args != ["check-config"] {
        eprintln!("Aufruf: vinted-draft check-config | analyze FOTO");
        return ExitCode::FAILURE;
    }
    match Config::from_env() {
        Ok(config) => {
            println!("RULER_LENGTH_CM={}", config.ruler_length_cm);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
