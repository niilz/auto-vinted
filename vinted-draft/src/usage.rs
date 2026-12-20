//! Emit only aggregate, non-content metadata. SDK errors can include the body.
use std::time::Instant;
use typesafe::{SystemOneResponse, blocking::SystemOneRequest};

#[derive(Debug, thiserror::Error)]
#[error("Jev-Anfrage ({purpose}) fehlgeschlagen: {reason}")]
pub(crate) struct RequestError {
    purpose: &'static str,
    reason: String,
}

pub(crate) struct ImageTimer(&'static str, Instant);
impl ImageTimer {
    pub fn start(phase: &'static str) -> Self {
        Self(phase, Instant::now())
    }
}
impl Drop for ImageTimer {
    fn drop(&mut self) {
        eprintln!(
            "{}",
            serde_json::json!({"event":"image.process","phase":self.0,"elapsed_ms":self.1.elapsed().as_millis()})
        );
    }
}

pub(crate) trait SendOnce {
    fn send_once(self, purpose: &'static str) -> Result<SystemOneResponse, RequestError>;
}
impl SendOnce for SystemOneRequest<'_> {
    fn send_once(self, purpose: &'static str) -> Result<SystemOneResponse, RequestError> {
        let start = Instant::now();
        let result = self.retry(typesafe::RetryPolicy::none()).send();
        let usage = result.as_ref().ok().map(|response| &response.usage);
        eprintln!(
            "{}",
            serde_json::json!({"event":"jev.request","purpose":purpose,"ok":result.is_ok(),"elapsed_ms":start.elapsed().as_millis(),"input_tokens":usage.and_then(|u|u.input_tokens),"output_tokens":usage.and_then(|u|u.output_tokens)})
        );
        result.map_err(|error| RequestError {
            purpose,
            reason: error.status().map_or_else(
                || "Verbindung oder Antwortformat prüfen".to_owned(),
                |s| format!("HTTP {s}"),
            ),
        })
    }
}
