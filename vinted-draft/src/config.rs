use std::{
    collections::HashMap,
    env::{self, VarError},
    fs,
    path::Path,
};

const DEFAULT_RULER_LENGTH_CM: f64 = 50.0;
const INVALID_SCALE: &str = "RULER_LENGTH_CM muss eine endliche, positive Zahl sein";

/// Process environment with fallback to a local `.env` file in the working
/// directory. Explicit process environment variables always take precedence.
pub struct Env {
    dotenv: HashMap<String, String>,
}

impl Env {
    pub fn load_local() -> Self {
        let primary = Path::new(".env");
        if primary.is_file() {
            return Self::from_dotenv_path(primary);
        }
        let nested = Path::new("vinted-draft/.env");
        if nested.is_file() {
            return Self::from_dotenv_path(nested);
        }
        Self::from_dotenv_path(primary)
    }

    pub fn from_dotenv_path(path: &Path) -> Self {
        let dotenv = fs::read_to_string(path)
            .map(|content| parse_dotenv(&content))
            .unwrap_or_default();
        Self { dotenv }
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, &'static str> {
        match env::var(key) {
            Ok(value) => Ok(Some(value)),
            Err(VarError::NotUnicode(_)) => Err("Ungültige UTF-8-Umgebungsvariable"),
            Err(VarError::NotPresent) => Ok(self.dotenv.get(key).cloned()),
        }
    }

    pub fn first_non_empty(&self, keys: &[&str]) -> Option<String> {
        keys.iter()
            .filter_map(|k| self.get(k).ok().flatten())
            .find(|v| !v.trim().is_empty())
    }
}

pub fn parse_dotenv(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map_or(line, str::trim_start);
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        map.insert(key.to_owned(), strip_matching_quotes(val.trim()).to_owned());
    }
    map
}

fn strip_matching_quotes(s: &str) -> &str {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

pub struct Config {
    pub ruler_length_cm: f64,
}

impl Config {
    pub fn from_env() -> Result<Self, &'static str> {
        Self::from_env_source(&Env::load_local())
    }

    pub fn from_env_source(env_source: &Env) -> Result<Self, &'static str> {
        let ruler_length_cm = match env_source
            .get("RULER_LENGTH_CM")
            .map_err(|_| INVALID_SCALE)?
        {
            Some(value) => value
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.0)
                .ok_or(INVALID_SCALE)?,
            None => DEFAULT_RULER_LENGTH_CM,
        };
        Ok(Self { ruler_length_cm })
    }
}
