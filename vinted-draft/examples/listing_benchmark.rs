//! Offline preparation and scoring, with an explicit optional Sol prediction step.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};
use vinted_draft::images::listing_jpeg;

type Error = Box<dyn std::error::Error + Send + Sync>;
const FIELDS: [&str; 6] = [
    "Kategorie",
    "Marke",
    "Größe",
    "Zustand",
    "Farbe",
    "Material",
];

fn main() -> Result<(), Error> {
    let tmp = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [cmd] if cmd == "prepare" => {
            let dir = prepare(&tmp.join("vinted-export"), &tmp.join("listing-benchmark"))?;
            println!("{}", dir.display());
        }
        [cmd, name, cases @ ..] if cmd == "predict" => {
            sol::predict(&tmp.join("listing-benchmark"), name, cases)?;
        }
        [cmd, name, cases @ ..] if cmd == "categories" => {
            category::run(&tmp,name,cases)?;
        }
        [cmd, name, provider, cases @ ..] if cmd == "compare" => {
            comparison::compare(&tmp, name, provider, cases)?;
        }
        [cmd, name] if cmd == "category-report" => {
            let log = io::read_to_string(io::stdin().lock())?;
            let dir = sol::directory(&tmp.join("listing-benchmark"), name)?;
            let result = category_report::load(&dir, &log)?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        [cmd, name] if cmd == "report" => {
            let log = io::read_to_string(io::stdin().lock())?;
            let result = report::summarize(&tmp.join("listing-benchmark"), name, &log)?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        [cmd, dir, file] if cmd == "score" => {
            let refs = serde_json::from_slice(&fs::read(Path::new(dir).join("references.json"))?)?;
            let predictions = serde_json::from_slice(&fs::read(file)?)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&score(&refs, &predictions)?)?
            );
        }
        _ => return Err("Erwartet: prepare | predict <run-Name> <case-NN ...|--all> | categories <run-Name> <case-NN ...|--all> | categories <run-Name> --jev-only <case-NN ...> | category-report <run-Name> | compare <run-Name> <jev|sol> <case-NN ...|--all> | report <run-Name> | score <Testordner> <Vorhersagen.json>".into()),
    }
    Ok(())
}

fn text(value: &Value) -> Result<&str, Error> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Fehlender Referenzwert".into())
}

fn reference(listing: &Value) -> Result<Value, Error> {
    let attributes = &listing["Attribute"];
    let brand = text(&attributes["Marke"])?;
    let mut path = listing["Kategorie"]
        .as_array()
        .ok_or("Kategorie fehlt")?
        .iter()
        .map(text)
        .collect::<Result<Vec<_>, _>>()?;
    // The public breadcrumb may end with a branded search link, not a selectable category.
    let n = path.len();
    if n == 0 {
        return Err("Leerer Kategoriepfad".into());
    }
    if n >= 2 && path[n - 1].to_lowercase() == format!("{brand} {}", path[n - 2]).to_lowercase() {
        path.pop();
    }
    let mut result = json!({"Kategorie":path});
    for field in &FIELDS[1..] {
        let value = text(&attributes[field])?;
        result[field] = if matches!(*field, "Farbe" | "Material") {
            json!(value.split(',').map(str::trim).collect::<Vec<_>>())
        } else {
            json!(value)
        };
    }
    Ok(result)
}

fn prepare(export: &Path, output: &Path) -> Result<PathBuf, Error> {
    let mut listings = Vec::new();
    for entry in fs::read_dir(export)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            listings.push(entry.path());
        }
    }
    if listings.is_empty() {
        return Err("Keine Inserate gefunden".into());
    }
    listings.sort();
    fs::create_dir_all(output)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("run-");
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let run = builder.tempdir_in(output)?;
    let mut seen = BTreeMap::new();
    let mut refs = json!({});
    let mut photo_count = 0;
    let mut duplicates = 0;
    for dir in listings {
        let manifest = dir.join("inserat.json");
        if !manifest.symlink_metadata()?.is_file()
            || !dir.join("bilder").symlink_metadata()?.is_dir()
        {
            return Err("Ungültiger Exportpfad".into());
        }
        let listing: Value = serde_json::from_slice(&fs::read(manifest)?)?;
        let expected = reference(&listing)?;
        let photos = listing["Bilder"]
            .as_array()
            .filter(|v| !v.is_empty())
            .ok_or("Bilder fehlen")?;
        let mut files = Vec::new();
        let mut hashes = Vec::new();
        for photo in photos {
            let name = text(&photo["Datei"])?;
            let leaf = name
                .strip_prefix("bilder/")
                .ok_or("Bild außerhalb des Inserats")?;
            if leaf.contains(['/', '\\']) || !leaf.ends_with(".jpeg") {
                return Err("Ungültiger Bildpfad".into());
            }
            let file = dir.join(name);
            if !file.symlink_metadata()?.is_file() {
                return Err("Kein reguläres Bild".into());
            }
            let mut digest = Sha256::new();
            io::copy(&mut fs::File::open(&file)?, &mut digest)?;
            hashes.push(digest.finalize());
            files.push(file);
        }
        // Count an identical photo set once, even if a relisting changed the order.
        // A conflicting label needs manual review rather than silently picking one.
        hashes.sort();
        if let Some(first) = seen.get(&hashes) {
            if refs[first] != expected {
                return Err("Identische Bildserie mit widersprüchlichen Sollwerten".into());
            }
            duplicates += 1;
            continue;
        }
        let case = format!("case-{:02}", seen.len() + 1);
        let inputs = run.path().join("inputs").join(&case);
        fs::create_dir_all(&inputs)?;
        for (i, file) in files.iter().enumerate() {
            fs::write(
                inputs.join(format!("{:02}.jpg", i + 1)),
                listing_jpeg(file)?,
            )?;
        }
        photo_count += files.len();
        refs[&case] = expected;
        seen.insert(hashes, case);
    }
    fs::write(
        run.path().join("references.json"),
        serde_json::to_vec_pretty(&refs)?,
    )?;
    eprintln!(
        "{} Fälle, {photo_count} Fotos, {duplicates} doppelte Bildserien",
        seen.len()
    );
    Ok(run.keep())
}

fn normalized(field: &str, value: &Value) -> Option<Vec<String>> {
    let mut labels = match field {
        "Kategorie" | "Farbe" | "Material" => value
            .as_array()?
            .iter()
            .map(|v| text(v).ok().map(str::to_lowercase))
            .collect::<Option<Vec<_>>>()?,
        _ => vec![text(value).ok()?.to_lowercase()],
    };
    if matches!(field, "Farbe" | "Material") {
        labels.sort();
        labels.dedup();
    }
    (!labels.is_empty()).then_some(labels)
}

fn score(refs: &Value, predictions: &Value) -> Result<Value, Error> {
    let cases = refs.as_object().ok_or("Referenzen fehlen")?;
    let answers = predictions.as_object().ok_or("Vorhersagen fehlen")?;
    if cases.is_empty() || answers.keys().any(|key| !cases.contains_key(key)) {
        return Err("Unbekannte Testfälle".into());
    }
    let mut report = json!({"cases":cases.len(),"submitted":answers.len(),"fields":{},"review":{}});
    for field in FIELDS {
        let (mut matched, mut different, mut missing) = (0, 0, 0);
        for (case, expected) in cases {
            let reference = normalized(field, &expected[field]).ok_or("Ungültige Referenz")?;
            match normalized(field, &predictions[case][field]) {
                None => {
                    missing += 1;
                    report["review"][case][field] = json!("missing");
                }
                Some(value) if value == reference => matched += 1,
                _ => {
                    different += 1;
                    report["review"][case][field] = json!("different");
                }
            }
        }
        report["fields"][field] =
            json!({"matched":matched,"different":different,"missing":missing});
    }
    Ok(report)
}

#[path = "listing_benchmark/category.rs"]
mod category;
#[path = "listing_benchmark/category_report.rs"]
mod category_report;
#[path = "listing_benchmark/comparison.rs"]
mod comparison;
#[path = "listing_benchmark/report.rs"]
mod report;
#[path = "listing_benchmark/sol.rs"]
mod sol;

#[cfg(test)]
#[path = "listing_benchmark/tests.rs"]
mod tests;
