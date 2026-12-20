#![allow(dead_code)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use vinted_draft::bridge::DomSnapshot;
use vinted_draft::workflow::WorkflowBridge;

type Error = Box<dyn std::error::Error + Send + Sync>;

pub fn test_tempdir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

pub fn mock_client(server: &tiny_http::Server) -> typesafe::blocking::Client {
    typesafe::Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("offline-test")
        .retry(typesafe::RetryPolicy::none())
        .build_blocking()
        .unwrap()
}

/// Deterministic `WorkflowBridge` test double backed by a FIFO snapshot queue.
/// `inspect` consumes the next snapshot; mutating actions record the action and
/// return a clone of the current front snapshot (matching the live bridge's
/// post-action snapshot semantics).
pub struct QueueBridge {
    pub states: VecDeque<DomSnapshot>,
    pub actions: Vec<String>,
    pub clicks: Vec<String>,
    pub keys: Vec<String>,
}

impl QueueBridge {
    pub fn new(states: Vec<DomSnapshot>) -> Self {
        Self {
            states: states.into(),
            actions: Vec::new(),
            clicks: Vec::new(),
            keys: Vec::new(),
        }
    }
}

impl WorkflowBridge for QueueBridge {
    fn inspect(&mut self, _note: &str) -> Result<DomSnapshot, Error> {
        self.states
            .pop_front()
            .ok_or_else(|| "Keine weiteren QueueBridge-Snapshots".into())
    }

    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.clicks.push(target.to_owned());
        self.actions.push(format!("click:{target}"));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Klick".into())
    }

    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error> {
        self.actions.push(format!("text:{target}={value}"));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Texteingabe".into())
    }

    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.keys.push(key.to_owned());
        self.actions.push(format!("key:{key}"));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Taste".into())
    }

    fn attach_photo(&mut self, path: &Path) -> Result<DomSnapshot, Error> {
        self.actions.push(format!("photo:{}", path.display()));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Foto-Upload".into())
    }
}
