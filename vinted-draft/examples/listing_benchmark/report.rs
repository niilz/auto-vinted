//! Offline only: reconcile the production Jev usage events with the completed
//! cases before comparing them with Pi's per-invocation accounting.
use super::*;
use vinted_draft::analysis::MODEL;

pub(super) fn requests(log: &str, expected: &Value) -> Result<(String, Value), Error> {
    let mut hash = None;
    let mut completed = json!({});
    let mut active = None;
    let mut by_task = BTreeMap::<String, Vec<&str>>::new();
    let mut events = Vec::new();
    for line in log.lines() {
        if let Some(id) = line.strip_prefix("Vergleich: jev-menu-") {
            if id.len() != 16
                || !id.bytes().all(|b| b.is_ascii_hexdigit())
                || hash.is_some_and(|h| h != id)
                || active.is_some()
            {
                return Err("Unterschiedliche oder ungültige Jev-Menüs".into());
            }
            hash = Some(id);
        } else if line.starts_with("case-") {
            let (case, info) = line.split_once(": ").ok_or("Ungültiger Fallmarker")?;
            if let Some(count) = info.strip_suffix(" Fotos") {
                if hash.is_none()
                    || active.is_some()
                    || !completed[case].is_null()
                    || expected[case] != count.parse::<u64>()?
                {
                    return Err("Fehlende oder doppelte Fallzuordnung".into());
                }
                active = Some(case);
            } else {
                let usage: Value = serde_json::from_str(info)?;
                if active.take() != Some(case)
                    || usage["model"] != MODEL
                    || usage["photos"] != expected[case]
                {
                    return Err("Ungültiger Jev-Abschluss".into());
                }
                completed[case] = usage["photos"].clone();
            }
        } else if line.starts_with('{') {
            let e: Value = serde_json::from_str(line)?;
            if e["event"] != "jev.request" {
                continue;
            }
            if e["ok"] != true {
                return Err("Fehlgeschlagene Jev-Anfrage".into());
            }
            let case = active.ok_or("Anfrage ohne Testfall")?;
            by_task
                .entry(text(&e["purpose"])?.to_owned())
                .or_default()
                .push(case);
            events.push(e);
        }
    }
    if active.is_some() || completed != *expected {
        return Err("Unvollständige Jev-Protokolle".into());
    }
    for (case, n) in completed.as_object().ok_or("Fälle fehlen")? {
        for (task, required) in [
            ("color", 1),
            ("condition", 1),
            ("label_scan", n.as_u64().ok_or("Fotoanzahl fehlt")?),
        ] {
            if by_task
                .get(task)
                .into_iter()
                .flatten()
                .filter(|c| **c == case)
                .count() as u64
                != required
            {
                return Err(format!("{case}: unvollständiges Protokoll für {task}").into());
            }
        }
    }
    let mut totals = usage(&events, "input_tokens", "output_tokens")?;
    for task in by_task.keys() {
        let subset: Vec<_> = events
            .iter()
            .filter(|e| e["purpose"] == *task)
            .cloned()
            .collect();
        totals["tasks"][task] = usage(&subset, "input_tokens", "output_tokens")?;
    }
    Ok((hash.ok_or("Menükennung fehlt")?.to_owned(), totals))
}

fn total(rows: &[Value], key: &str) -> Result<u64, Error> {
    rows.iter()
        .map(|r| r[key].as_u64())
        .sum::<Option<u64>>()
        .ok_or_else(|| format!("Nutzungsdaten fehlen: {key}").into())
}
pub(super) fn usage(rows: &[Value], input: &str, output: &str) -> Result<Value, Error> {
    Ok(
        json!({"requests":rows.len(),"elapsed_ms":total(rows,"elapsed_ms")?,"input":total(rows,input)?,"output":total(rows,output)?}),
    )
}

pub(super) fn pi_usage(calls: &[Value]) -> Result<Value, Error> {
    let mut pi = usage(calls, "input", "output")?;
    for key in ["cache_read", "cache_write", "tokens"] {
        pi[key] = json!(total(calls, key)?);
    }
    pi["cost_usd"] = json!(
        calls
            .iter()
            .map(|r| r["cost_usd"].as_f64())
            .sum::<Option<f64>>()
            .ok_or("Sol-Preis fehlt")?
    );
    Ok(pi)
}

pub(super) fn price_jev(usage: &mut Value) -> Result<(), Error> {
    // Jev 1.14 standard tariff (USD per billion input tokens); output is free.
    if MODEL != "jev-1.14.0" {
        return Err("Jev-Preis prüfen".into());
    }
    usage["cost_usd"] =
        json!(usage["input"].as_f64().ok_or("Jev-Eingabe fehlt")? * 42.0 / 1_000_000_000.0);
    Ok(())
}

pub(super) fn summarize(root: &Path, name: &str, log: &str) -> Result<Value, Error> {
    let dir = sol::directory(root, name)?;
    let refs: Value = serde_json::from_slice(&fs::read(dir.join("references.json"))?)?;
    let cases = refs
        .as_object()
        .filter(|v| !v.is_empty())
        .ok_or("Referenzen fehlen")?;
    let mut expected = json!({});
    for case in cases.keys() {
        if !sol::numbered(case, "case-", "") {
            return Err("Ungültiger Fallname".into());
        }
        expected[case] = json!(sol::inputs(&dir.join("inputs").join(case))?.len());
    }
    let (id, mut jev) = requests(log, &expected)?;
    price_jev(&mut jev)?;
    let mut report = json!({"menu":id,"cases":cases.len()});
    for (provider, model) in [("jev", MODEL), ("sol", "gpt-6.2-sol")] {
        let out = dir.join(format!("{provider}-menu-{id}"));
        let mut rows = Vec::new();
        let mut predictions = json!({});
        for case in cases.keys() {
            let row: Value = serde_json::from_slice(&fs::read(out.join(format!("{case}.json")))?)?;
            if row["usage"]["model"] != model
                || (provider == "jev" && row["usage"]["photos"] != expected[case])
                || !row["fields"].is_object()
            {
                return Err("Modellantwort fehlt oder passt nicht zum Lauf".into());
            }
            predictions[case] = row["fields"].clone();
            rows.push(row);
        }
        let mut scores = score(&refs, &predictions)?["fields"].take();
        scores
            .as_object_mut()
            .ok_or("Auswertung fehlt")?
            .retain(|key, _| matches!(key.as_str(), "Farbe" | "Material" | "Zustand"));
        let metrics = if provider == "jev" {
            jev.take()
        } else {
            let calls: Vec<_> = rows.iter().map(|row| row["usage"].clone()).collect();
            pi_usage(&calls)?
        };
        report[provider] = json!({"model":model,"fields":scores,"usage":metrics,"wall_ms":total(&rows,"wall_ms")?});
    }
    Ok(report)
}
