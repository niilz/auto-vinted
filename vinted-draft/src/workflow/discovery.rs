use super::DomSnapshot;
use serde::{Deserialize, Serialize};

/// Absence of HTML/ARIA metadata is not evidence that Vinted considers a field optional.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenField {
    pub target: String,
    pub label: String,
    pub kind: String,
    pub required: Option<bool>,
    pub invalid: bool,
    pub options: Vec<String>,
}

fn is_price_suggestion(kind: &str, target: &str, label: &str) -> bool {
    kind == "radio"
        && (target.contains("price-suggestion")
            || target.contains("price_suggestion")
            || (label.contains('€')
                && ["Schnäppchen", "Optimal", "Premium"]
                    .iter()
                    .any(|tag| label.contains(tag))))
}

/// Recompute from each observation: choosing an option can replace other fields and handles.
pub fn discover_fields(dom: &DomSnapshot) -> Vec<OpenField> {
    let mut open = Vec::new();
    for field in &dom.fields {
        let text = |key: &str| field[key].as_str().unwrap_or_default().trim();
        let kind = [text("role"), text("input_type"), text("tag")]
            .into_iter()
            .find(|k| !k.is_empty())
            .unwrap_or("unknown");
        if field["disabled"] == true
            || matches!(
                kind,
                "search" | "file" | "hidden" | "password" | "submit" | "button"
            )
        {
            continue;
        }
        let target = [text("data_testid"), text("id"), text("handle")]
            .into_iter()
            .find(|s| {
                !s.is_empty()
                    && s.len() <= 160
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_:".contains(&b))
            });
        let Some(target) = target else { continue };
        if is_price_suggestion(kind, target, text("label")) {
            continue;
        }
        let invalid = field["invalid"] == true;
        let checked = |f: &serde_json::Value| f["checked"] == true || f["checked"] == "true";
        let filled = match kind {
            "radio" if !text("name").is_empty() => dom.fields.iter().any(|item| {
                item["name"] == text("name")
                    && (item["input_type"] == "radio" || item["role"] == "radio")
                    && checked(item)
            }),
            "radio" | "checkbox" => checked(field),
            _ => !text("value").is_empty(),
        };
        if filled && !invalid {
            continue;
        }
        open.push(OpenField {
            target: target.into(),
            label: text("label").into(),
            kind: kind.into(),
            required: field["required"].as_bool(),
            invalid,
            options: field["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
        });
    }
    open
}
