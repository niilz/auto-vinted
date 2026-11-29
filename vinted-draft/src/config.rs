use std::env::{self, VarError};

pub struct Config {
    pub ruler_length_cm: f64,
}

impl Config {
    pub fn from_env() -> Result<Self, &'static str> {
        const INVALID: &str = "RULER_LENGTH_CM muss eine endliche, positive Zahl sein";
        let ruler_length_cm = match env::var("RULER_LENGTH_CM") {
            Ok(value) => value
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n > 0.0)
                .ok_or(INVALID)?,
            Err(VarError::NotPresent) => 50.0,
            Err(VarError::NotUnicode(_)) => return Err(INVALID),
        };
        Ok(Self { ruler_length_cm })
    }
}
