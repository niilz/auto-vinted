use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub(super) fn directory(root: &Path, run_name: &str) -> Result<PathBuf, Error> {
    if !run_name.starts_with("run-")
        || !run_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("Nur den Namen des vorbereiteten Testordners angeben".into());
    }
    let dir = root.join(run_name);
    if !root.symlink_metadata()?.is_dir() || !dir.symlink_metadata()?.is_dir() {
        return Err("Ungültiger Testordner".into());
    }
    Ok(dir)
}

pub(super) fn predict(root: &Path, run_name: &str, cases: &[String]) -> Result<(), Error> {
    let dir = directory(root, run_name)?;
    adapter(&dir, cases, "sol", None)
}

pub(super) fn adapter(
    dir: &Path,
    cases: &[String],
    variant: &str,
    menus: Option<&Value>,
) -> Result<(), Error> {
    let script = script()?;
    run_cases(dir, cases, variant, |paths| {
        let images = encode(paths)?;
        let input = match menus {
            Some(menus) => json!({"images": images, "menus":menus}),
            None => json!(images),
        };
        invoke(&script, &input)
    })
}

pub(super) fn script() -> Result<PathBuf, Error> {
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../vinted-agent/dist/benchmark-sol.js");
    if !script.is_file() {
        return Err("Zuerst npm --prefix vinted-agent run build ausführen".into());
    }
    Ok(script)
}

pub(super) fn invoke(script: &Path, input: &Value) -> Result<Value, Error> {
    let mut child = Command::new("node")
        .arg(script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let stdin = child.stdin.take().ok_or("stdin fehlt")?;
    let sent = serde_json::to_writer(stdin, input);
    let output = child.wait_with_output()?;
    sent?;
    if !output.status.success() {
        return Err("Sol-Adapter fehlgeschlagen. Keine automatische Wiederholung.".into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

pub(super) fn numbered(name: &str, prefix: &str, suffix: &str) -> bool {
    name.strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(suffix))
        .is_some_and(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()))
}

pub(super) fn inputs(path: &Path) -> Result<Vec<PathBuf>, Error> {
    if !path.symlink_metadata()?.is_dir() {
        return Err("Ungültiger Bildordner".into());
    }
    let mut photos = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if !entry.file_type()?.is_file()
            || !numbered(&entry.file_name().to_string_lossy(), "", ".jpg")
            || entry.metadata()?.len() > 8 * 1024 * 1024
        {
            return Err("Unerwartete Datei im Bildordner".into());
        }
        photos.push(entry.path());
    }
    if !(1..=20).contains(&photos.len()) {
        return Err("Unerwartete Fotoanzahl".into());
    }
    photos.sort();
    Ok(photos)
}

pub(super) fn encode(photos: &[PathBuf]) -> Result<Vec<String>, Error> {
    photos
        .iter()
        .map(|file| Ok(STANDARD.encode(fs::read(file)?)))
        .collect()
}

pub(super) fn run_cases(
    dir: &Path,
    cases: &[String],
    variant: &str,
    mut predict: impl FnMut(&[PathBuf]) -> Result<Value, Error>,
) -> Result<(), Error> {
    let input = dir.join("inputs");
    if !input.symlink_metadata()?.is_dir() {
        return Err("Eingabeordner fehlt".into());
    }
    let mut available = Vec::new();
    for entry in fs::read_dir(&input)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "Ungültiger Fallname")?;
        if !entry.file_type()?.is_dir() || !numbered(&name, "case-", "") {
            return Err("Ungültiger Testfall".into());
        }
        available.push(name);
    }
    available.sort();
    let all = cases == ["--all"];
    if cases.is_empty()
        || available.is_empty()
        || (!all && cases.iter().any(|name| !available.contains(name)))
    {
        return Err("Explizite Fallnummern oder --all erforderlich".into());
    }
    let out = dir.join(variant);
    fs::create_dir_all(&out)?;
    if !out.symlink_metadata()?.is_dir() {
        return Err("Ungültiger Ausgabeordner".into());
    }
    let mut results = json!({});
    for case in available {
        let file = out.join(format!("{case}.json"));
        let response: Value = if file.try_exists()? {
            if !file.symlink_metadata()?.is_file() {
                return Err("Keine reguläre Ergebnisdatei".into());
            }
            serde_json::from_slice(&fs::read(file)?)?
        } else if all || cases.contains(&case) {
            let images = inputs(&input.join(&case))?;
            // Reserve before spending tokens. An interrupted or uncertain request
            // must never be resubmitted by an unattended --all continuation.
            let mut dest = fs::File::create_new(&file)?;
            writeln!(dest, "{{\"pending\":true}}")?;
            eprintln!("{case}: {} Fotos", images.len());
            let start = std::time::Instant::now();
            let mut response = predict(&images)?;
            if !response.is_object() {
                return Err("Ungültige Modellantwort".into());
            }
            response["wall_ms"] = json!(start.elapsed().as_millis());
            atomic_json(&file, &response)?;
            eprintln!("{case}: {}", response["usage"]);
            response
        } else {
            continue;
        };
        if !response["fields"].is_object() {
            return Err(format!("{case}: Kein bestätigtes Ergebnis. Protokoll prüfen, nicht automatisch wiederholen.").into());
        }
        results[case] = response["fields"].clone();
    }
    atomic_json(&out.join("predictions.json"), &results)?;
    Ok(())
}

fn atomic_json(file: &Path, value: &Value) -> Result<(), Error> {
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().ok_or("Ausgabeordner fehlt")?)?;
    serde_json::to_writer_pretty(&mut tmp, value)?;
    tmp.persist(file)?;
    Ok(())
}

#[cfg(test)]
#[path = "sol_tests.rs"]
mod tests;
