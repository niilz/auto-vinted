use std::{env, process::ExitCode};
use vinted_draft::config::Config;

fn main() -> ExitCode {
    if !env::args_os().skip(1).eq(["check-config"]) {
        eprintln!("Aufruf: vinted-draft check-config");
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
