//! Score only after all model calls. Shared requests count in each simulated
//! strategy, but the actual run paid for each distinct question only once.
use super::*;

#[derive(Default)]
pub(super) struct Log {
    series: String,
    cases: BTreeMap<String, Case>,
}
#[derive(Default)]
struct Case {
    jev: Vec<Value>,
    decisions: Vec<Value>,
    handoff: Option<usize>,
    sol_requests: u64,
}

pub(super) fn load(dir: &Path, log: &str) -> Result<Value, Error> {
    let log = parse(log)?;
    let refs = serde_json::from_slice(&fs::read(dir.join("references.json"))?)?;
    let predictions =
        serde_json::from_slice(&fs::read(dir.join(&log.series).join("predictions.json"))?)?;
    summarize(&refs, &predictions, &log)
}

pub(super) fn parse(text: &str) -> Result<Log, Error> {
    let mut log = Log::default();
    let mut active = None;
    for line in text.lines() {
        if let Some(series) = line.strip_prefix("Vergleich: ") {
            if !series
                .strip_prefix("categories-")
                .is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
                || (!log.series.is_empty() && log.series != series)
                || active.is_some()
            {
                return Err("Ungültige oder gemischte Menüs".into());
            }
            log.series = series.to_owned();
        } else if line.starts_with("case-") {
            let (id, info) = line.split_once(": ").ok_or("Ungültiger Fallmarker")?;
            if info.ends_with(" Fotos") {
                if log.series.is_empty()
                    || active.is_some()
                    || !sol::numbered(id, "case-", "")
                    || log.cases.contains_key(id)
                {
                    return Err("Ungültige oder doppelte Fallzuordnung".into());
                }
                active = Some(id);
                log.cases.insert(id.to_owned(), Case::default());
            } else {
                if active.take() != Some(id) {
                    return Err("Unerwarteter Fallabschluss".into());
                }
                let case = log.cases.get_mut(id).ok_or("Fall fehlt")?;
                let usage: Value = serde_json::from_str(info)?;
                case.sol_requests = usage["sol_requests"].as_u64().ok_or("Sol-Aufrufe fehlen")?;
                if case.jev.is_empty() || case.jev.len() != case.decisions.len() {
                    return Err("Unvollständige Jev-Daten".into());
                }
            }
        } else if line.starts_with('{') {
            let e: Value = serde_json::from_str(line)?;
            let case = log
                .cases
                .get_mut(active.ok_or("Fall fehlt")?)
                .ok_or("Fall fehlt")?;
            match e["event"].as_str() {
                Some("jev.request") if e["ok"] == true => case.jev.push(e),
                Some("jev.request") => return Err("Fehlgeschlagener Jev-Aufruf".into()),
                Some("category.decision") => case.decisions.push(e),
                Some("benchmark.handoff") => {
                    if case.handoff.is_some()
                        || case
                            .decisions
                            .last()
                            .is_none_or(|v| v["confirmed"] != false)
                    {
                        return Err("Ungültige Übergabe".into());
                    }
                    case.handoff = Some(case.jev.len());
                }
                _ => (),
            }
        }
    }
    if active.is_some() || log.cases.is_empty() {
        return Err("Unvollständiges Protokoll".into());
    }
    Ok(log)
}

pub(super) fn summarize(refs: &Value, predictions: &Value, log: &Log) -> Result<Value, Error> {
    let cases = refs.as_object().ok_or("Referenzen fehlen")?;
    if cases.len() != log.cases.len()
        || predictions
            .as_object()
            .is_none_or(|p| p.len() != cases.len())
    {
        return Err("Unvollständige Testserie".into());
    }
    // A cached Sol decision is shared only at the identical prefix in this case.
    // Reject mixed logs rather than quietly charging one variant for the other.
    for (id, case) in &log.cases {
        let fields = &predictions[id];
        let handoff = fields["handoff"].as_array();
        if handoff.map(Vec::len) != case.handoff
            || (handoff.is_none() && fields["hybrid"] != fields["jev"])
        {
            return Err(format!("{id}: Übergabe stimmt nicht mit dem Protokoll überein").into());
        }
        let mut distinct = BTreeMap::new();
        for variant in ["sol", "hybrid"] {
            for call in fields[variant]["calls"].as_array().into_iter().flatten() {
                let parent: Vec<String> = serde_json::from_value(call["parent"].clone())?;
                if distinct
                    .insert(parent, call)
                    .is_some_and(|earlier| earlier != call)
                {
                    return Err("Unterschiedliche Antworten auf dieselbe Sol-Frage".into());
                }
            }
        }
        if distinct.len() as u64 != case.sol_requests {
            return Err(format!("{id}: Anzahl der Sol-Aufrufe stimmt nicht").into());
        }
    }
    let mut result = json!({
        "series":log.series,
        "cases":cases.len(),
        "fallbacks":log.cases.values().filter(|v|v.handoff.is_some()).count(),
        "completed_sol_requests":log.cases.values().map(|v|v.sol_requests).sum::<u64>()
    });
    for strategy in ["jev", "sol", "hybrid"] {
        let mut jev = Vec::new();
        let mut sol = Vec::new();
        let mut scores = json!({"matched":0,"different":0,"abstain":0,"unrecorded":0,"prefix":{}});
        for (id, reference) in cases {
            let case = log.cases.get(id).ok_or("Jev-Protokoll fehlt")?;
            let prediction = &predictions[id][strategy];
            let path: Vec<String> = serde_json::from_value(prediction["path"].clone())?;
            let expected: Vec<String> = serde_json::from_value(reference["Kategorie"].clone())?;
            let verdict = match prediction["status"].as_str() {
                Some("leaf") if path == expected => "matched",
                Some("leaf") => "different",
                Some(s @ ("abstain" | "unrecorded")) => s,
                _ => return Err("Ungültiges Kategorieergebnis".into()),
            };
            scores[verdict] = json!(scores[verdict].as_u64().unwrap_or_default() + 1);
            // Top level is fixed in all workflows; do not score it as recognition.
            for depth in 2..=expected.len() {
                let p = &mut scores["prefix"][depth.to_string()];
                p["cases"] = json!(p["cases"].as_u64().unwrap_or_default() + 1);
                p["matched"] = json!(
                    p["matched"].as_u64().unwrap_or_default()
                        + u64::from(path.starts_with(&expected[..depth]))
                );
            }
            if strategy != "sol" {
                let count = if strategy == "hybrid" {
                    case.handoff.unwrap_or(case.jev.len())
                } else {
                    case.jev.len()
                };
                jev.extend_from_slice(&case.jev[..count]);
            }
            if strategy == "sol" || (strategy == "hybrid" && case.handoff.is_some()) {
                let calls = prediction["calls"]
                    .as_array()
                    .ok_or("Sol-Protokoll fehlt")?;
                for call in calls {
                    if call["usage"]["model"] != "gpt-6.2-sol" {
                        return Err("Falsches Sol-Modell".into());
                    }
                    sol.push(call["usage"].clone());
                }
            }
        }
        let mut j = report::usage(&jev, "input_tokens", "output_tokens")?;
        report::price_jev(&mut j)?;
        let s = report::pi_usage(&sol)?;
        scores["cost_usd"] = json!(
            j["cost_usd"].as_f64().unwrap_or_default() + s["cost_usd"].as_f64().unwrap_or_default()
        );
        scores["elapsed_ms"] = json!(
            j["elapsed_ms"].as_u64().unwrap_or_default()
                + s["elapsed_ms"].as_u64().unwrap_or_default()
        );
        scores["jev"] = j;
        scores["sol"] = s;
        result[strategy] = scores;
    }
    Ok(result)
}
