//! Late-stage measurement provider trait invoked ONLY after Vinted's chosen
//! category reveals which `measurement-*--input` fields are actually needed.

use super::bridge::{MeasurementField, MeasurementGuide};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProvidedMeasurements {
    pub values_cm: BTreeMap<String, f64>,
    pub warnings: Vec<String>,
}

/// Pluggable measurement oracle called after category selection with the exact
/// live `measurement-*--input` fields unlocked by Vinted.
pub trait MeasurementProvider {
    fn measure_required(
        &mut self,
        required_fields: &[MeasurementField],
    ) -> Result<ProvidedMeasurements, Error>;

    /// Variant that also passes Vinted's live "Ratgeber zum Ausmessen" guide
    /// (category-specific instructions + diagram image URLs) when available.
    fn measure_required_with_guide(
        &mut self,
        required_fields: &[MeasurementField],
        _guide: Option<&MeasurementGuide>,
    ) -> Result<ProvidedMeasurements, Error> {
        self.measure_required(required_fields)
    }
}
