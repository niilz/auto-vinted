//! Validate user and model values before any remote effects.
use std::{fmt, str::FromStr};

#[derive(Debug, thiserror::Error)]
pub enum ValueError {
    #[error("Preis muss ein positiver Eurobetrag mit maximal zwei Nachkommastellen sein")]
    Price,
    #[error("Maß als NAME=CM mit positiver endlicher Zahl erwartet")]
    Measurement,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Price(u32);
impl FromStr for Price {
    type Err = ValueError;
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let (whole, frac) = raw
            .trim()
            .split_once([',', '.'])
            .unwrap_or((raw.trim(), "00"));
        if !(1..=2).contains(&frac.len())
            || !whole
                .bytes()
                .chain(frac.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Err(ValueError::Price);
        }
        let cents = frac.parse::<u32>().map_err(|_| ValueError::Price)?
            * if frac.len() == 1 { 10 } else { 1 };
        whole
            .parse::<u32>()
            .ok()
            .and_then(|v| v.checked_mul(100))
            .and_then(|v| v.checked_add(cents))
            .filter(|&v| v > 0)
            .map(Self)
            .ok_or(ValueError::Price)
    }
}
impl fmt::Display for Price {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{:02}", self.0 / 100, self.0 % 100)
    }
}
#[derive(Clone, Debug)]
pub struct MeasurementArg(pub String, pub f64);
impl FromStr for MeasurementArg {
    type Err = ValueError;
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let (key, value) = raw.split_once('=').ok_or(ValueError::Measurement)?;
        let cm = value
            .trim()
            .parse::<f64>()
            .map_err(|_| ValueError::Measurement)?;
        if key.trim().is_empty() || !cm.is_finite() || cm <= 0.0 {
            return Err(ValueError::Measurement);
        }
        Ok(Self(key.trim().to_owned(), cm))
    }
}
#[test]
fn euro_amounts_round_trip_without_float_rounding() {
    for cents in [1, 9, 10, 99, 100, 1234, u32::MAX] {
        let amount = Price(cents);
        assert_eq!(amount.to_string().parse::<Price>().unwrap(), amount);
    }
    for invalid in ["0", "1.", "1.005", "-2", "1234567891234", "NaN"] {
        assert!(invalid.parse::<Price>().is_err());
    }
}
