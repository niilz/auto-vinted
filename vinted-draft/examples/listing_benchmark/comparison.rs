//! Compare the existing Jev pipeline with one Sol call. Only fields that have
//! identical menus across all recordings can be tested without revealing a route.
use super::*;
use vinted_draft::{
    analysis::MODEL,
    attributes::{
        COLOR_TRIGGER_TESTID, CONDITION_TRIGGER_TESTID, ColorChooser, ConditionChooser, DomOption,
    },
    config::Env,
    images::JevPhoto,
    materials::{
        MATERIAL_TRIGGER_TESTID, MaterialOption, MaterialOptionsConfig, analyze_materials_with_scan,
    },
};

pub(super) fn shared(snapshots: &[Value]) -> Result<Value, Error> {
    let mut shared = None;
    for snap in snapshots {
        if snap["version"] != 1 {
            return Err("Unbekannte Aufnahmeversion".into());
        }
        // Probes stop before leaf selection and cannot expose attribute menus.
        if snap["kind"] == "category-menu" {
            continue;
        }
        let menus = snap["menus"].as_array().ok_or("Menüs fehlen")?;
        let mut current = json!({});
        for (field, trigger) in [
            ("Farbe", COLOR_TRIGGER_TESTID),
            ("Material", MATERIAL_TRIGGER_TESTID),
            ("Zustand", CONDITION_TRIGGER_TESTID),
        ] {
            let mut matching = menus.iter().filter(|m| m["trigger"] == trigger);
            let labels = matching
                .next()
                .and_then(|m| m["options"].as_array())
                .ok_or("Menü fehlt")?;
            let mut seen = std::collections::BTreeSet::new();
            if matching.next().is_some()
                || labels.is_empty()
                || !labels
                    .iter()
                    .all(|v| text(v).is_ok_and(|s| seen.insert(s.to_lowercase())))
            {
                return Err(format!("Ungültiges Menü: {field}").into());
            }
            current[field] = json!(labels);
        }
        if shared.as_ref().is_some_and(|other| other != &current) {
            return Err(
                "Optionen oder Reihenfolge unterscheiden sich; kein gemeinsamer Blindtest".into(),
            );
        }
        shared = Some(current);
    }
    shared.ok_or_else(|| "Keine Formularaufnahmen".into())
}

pub(super) fn compare(
    tmp: &Path,
    name: &str,
    provider: &str,
    cases: &[String],
) -> Result<(), Error> {
    let dir = sol::directory(&tmp.join("listing-benchmark"), name)?;
    let menus = shared(&snapshots(tmp)?)?;
    // Never mix predictions made against different sets of options on resume.
    let hash = format!("{:x}", Sha256::digest(serde_json::to_vec(&menus)?));
    let variant = format!("{provider}-menu-{}", &hash[..16]);
    eprintln!("Vergleich: {variant}");
    match provider {
        "sol" => sol::adapter(&dir, cases, &variant, Some(&menus)),
        "jev" => {
            let client = client(None)?;
            sol::run_cases(&dir, cases, &variant, |photos| jev(&client, photos, &menus))
        }
        _ => Err("Erwartet: jev oder sol".into()),
    }
}

pub(super) fn snapshots(tmp: &Path) -> Result<Vec<Value>, Error> {
    let mut snapshots = Vec::new();
    let root = tmp.join("form-snapshots");
    if !root.symlink_metadata()?.is_dir() {
        return Err("Ungültiger Aufnahmeordner".into());
    }
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let file = entry.file_name();
        let name = file.to_string_lossy();
        if entry.file_type()?.is_file() && name.starts_with("recorder-") && name.ends_with(".json")
        {
            snapshots.push(serde_json::from_slice(&fs::read(entry.path())?)?);
        }
    }
    Ok(snapshots)
}

pub(super) fn client(
    timeout: Option<std::time::Duration>,
) -> Result<typesafe::blocking::Client, Error> {
    let key = Env::load_local()
        .first_non_empty(&["TYPESAFE_API_KEY", "JEV_API_KEY"])
        .ok_or("Jev-Zugang fehlt")?;
    let mut builder = typesafe::Client::builder()
        .api_key(key)
        .base_url("https://api.typesafe.ai");
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    builder
        .build_blocking()
        .map_err(|_| "Jev-Client nicht verfügbar".into())
}

fn jev(
    client: &typesafe::blocking::Client,
    photos: &[PathBuf],
    menus: &Value,
) -> Result<Value, Error> {
    // Synthetic IDs are local lookup keys. The production choosers judge labels,
    // not IDs, and retain their normal thresholds and abstention behaviour.
    let options = |field: &str| -> Result<Vec<DomOption>, Error> {
        let labels: Vec<String> = serde_json::from_value(menus[field].clone())?;
        Ok(labels
            .into_iter()
            .enumerate()
            .map(|(i, label)| DomOption {
                target_id: i.to_string(),
                label,
                checked: false,
            })
            .collect())
    };
    let mut overview = JevPhoto::new(client, &photos[0])?;
    let colors = overview.choose_colors(&options("Farbe")?)?;
    let condition = overview.choose_condition(&options("Zustand")?)?;
    let materials: Vec<_> = options("Material")?
        .into_iter()
        .map(|o| MaterialOption {
            id: o.target_id,
            label: o.label,
            checked: false,
        })
        .collect();
    let scan = overview.scan_listing_labels(photos)?;
    let material = analyze_materials_with_scan(
        client,
        &scan,
        &materials,
        &MaterialOptionsConfig {
            max_selections: Some(3),
            crop_out: None,
        },
    )?;
    Ok(json!({
        "fields": {"Farbe":colors.iter().map(|c| &c.label).collect::<Vec<_>>(),
            "Zustand":condition.as_ref().map(|c| &c.label),
            "Material":material.selected.iter().map(|m| &m.label).collect::<Vec<_>>()},
        "usage":{"model":MODEL,"photos":photos.len()},
        "evidence":{"color":colors,"condition":condition,"label_found":scan.material.is_some(),
            "readable":material.readable,"selected":material.selected,"uncertain":material.uncertain}
    }))
}
