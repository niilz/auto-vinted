//! Provider-independent decisions for one overview photo. An adapter captures the
//! prepared photo and answers the same pair of questions for each set of labels.
use std::io;

const GROUPS: &[&str] = &["Oberteil", "Hose", "Jacke oder Mantel", "Weste", "Schuhe"];
/// Initial review threshold, not calibrated on the user's photos.
const CONFIRMATION_THRESHOLD: f64 = 0.7;

pub struct Decision {
    pub label: String,
    /// Probability that any of the offered labels applies (companion Noul).
    pub fit: f64,
    /// Probability of the selected Choice within the offered set.
    pub probability: f64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Warning {
    CategoryUnconfirmed,
    SubtypeUnconfirmed,
}

#[derive(Debug, Default)]
pub struct Classification {
    pub category: Option<&'static str>,
    pub subtype: Option<&'static str>,
    pub warning: Option<Warning>,
}

type Error = Box<dyn std::error::Error + Send + Sync>;

pub fn classify(
    mut ask: impl FnMut(&[&str]) -> Result<Decision, Error>,
) -> Result<Classification, Error> {
    let mut result = Classification::default();
    let mut select = |labels: &'static [&'static str]| -> Result<Option<&'static str>, Error> {
        let d = ask(labels)?;
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Ungültige Anbieterantwort");
        let label = labels
            .iter()
            .copied()
            .find(|&s| s == d.label)
            .ok_or_else(invalid)?;
        if ![d.fit, d.probability]
            .iter()
            .all(|p| (0.0..=1.0).contains(p))
        {
            return Err(invalid().into());
        }
        Ok((d.fit.min(d.probability) >= CONFIRMATION_THRESHOLD).then_some(label))
    };
    result.category = select(GROUPS)?;
    let subtypes: &[&str] = match result.category {
        None => {
            result.warning = Some(Warning::CategoryUnconfirmed);
            return Ok(result);
        }
        Some("Oberteil") => &[
            "T-Shirt",
            "Longsleeve",
            "Hemd",
            "Pullover",
            "Sweatshirt",
            "Top",
        ],
        Some("Hose") => &["Jeans", "Stoffhose", "Jogginghose", "Shorts"],
        Some("Jacke oder Mantel") => &["Jacke", "Mantel", "Daunenjacke", "Winterjacke"],
        Some("Schuhe") => &["Sneaker", "Stiefel", "Sandalen"],
        _ => return Ok(result), // No subtype question for leaf categories.
    };
    result.subtype = select(subtypes)?;
    if result.subtype.is_none() {
        result.warning = Some(Warning::SubtypeUnconfirmed);
    }
    Ok(result)
}
