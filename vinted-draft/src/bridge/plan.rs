use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FieldAction {
    /// Click the located field, select existing content, and paste UTF-8 text.
    Text { label: String, value: String },
    /// Only locate the field (after scrolling if needed) without clicking or pasting.
    LocateOnly { label: String },
}

impl FieldAction {
    pub fn label(&self) -> &str {
        match self {
            Self::Text { label, .. } | Self::LocateOnly { label } => label,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftPlan {
    pub browser: Option<String>,
    pub max_scrolls: Option<usize>,
    pub actions: Vec<FieldAction>,
}
