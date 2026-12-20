//! A checkpoint describes the last attempted phase, not permission to replay it.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftState {
    Created,
    Prepared,
    Uploading,
    Filling,
    AwaitingMeasurements,
    AwaitingReview,
}

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("Bestätigter Schritt darf nicht wiederholt werden: {0}")]
    Replay(&'static str),
    #[error("Ungültiger Entwurfsübergang: {0:?} → {1:?}")]
    Transition(DraftState, DraftState),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Running,
    Verified,
    NeedsReview,
    Blocked,
    Skipped,
    Failed,
}

/// Separate from the phase: a command interrupted while Running must be inspected,
/// never blindly replayed. Persist only stable step names and states, not DOM content.
pub struct Steps {
    dir: Option<PathBuf>,
    pub(crate) states: std::collections::BTreeMap<String, StepStatus>,
}
impl Steps {
    pub fn new(session: Option<&DraftSession>) -> Self {
        Self {
            dir: session.map(|s| s.dir.clone()),
            states: Default::default(),
        }
    }
    pub fn mark(&mut self, step: &'static str, status: StepStatus) -> Result<(), SessionError> {
        if self.states.get(step) == Some(&StepStatus::Verified) && status == StepStatus::Running {
            return Err(SessionError::Replay(step));
        }
        self.states.insert(step.into(), status);
        if let Some(dir) = &self.dir {
            let file = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(&file, &self.states)?;
            file.persist(dir.join("steps.json")).map_err(|e| e.error)?;
        }
        let progress = match status {
            StepStatus::Running => "läuft",
            StepStatus::Verified => "bestätigt",
            StepStatus::NeedsReview => "bitte prüfen",
            StepStatus::Blocked => "blockiert",
            StepStatus::Failed => "fehlgeschlagen",
            StepStatus::Skipped => "übersprungen",
        };
        eprintln!("workflow: {step}: {progress}");
        Ok(())
    }
}

pub struct DraftSession {
    dir: PathBuf,
    state: DraftState,
}
impl DraftSession {
    pub fn create(root: &Path) -> Result<Self, SessionError> {
        fs::create_dir_all(root)?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("draft-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        // The vision agent needs the grids after the Rust child exits. Retention is manual.
        let dir = builder.tempdir_in(root)?.keep().canonicalize()?;
        let session = Self {
            dir,
            state: DraftState::Created,
        };
        session.persist(session.state)?;
        Ok(session)
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    fn persist(&self, state: DraftState) -> Result<(), SessionError> {
        let file = tempfile::NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&file, &state)?;
        file.persist(self.dir.join("state.json"))
            .map_err(|e| e.error)?;
        Ok(())
    }
    pub fn advance(&mut self, next: DraftState) -> Result<(), SessionError> {
        use DraftState::*;
        if !matches!(
            (self.state, next),
            (Created, Prepared)
                | (Prepared, Uploading)
                | (Uploading, Filling)
                | (Filling, AwaitingMeasurements | AwaitingReview)
                | (AwaitingMeasurements, AwaitingReview)
        ) {
            return Err(SessionError::Transition(self.state, next));
        }
        self.persist(next)?;
        self.state = next;
        Ok(())
    }
}

/// Create `dir` (and any missing parents) with owner-only `0o700` permissions on Unix.
pub fn create_private_dir_all(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Write `bytes` to `path` with owner-only `0o600` permissions on Unix,
/// regardless of the caller's process umask.
pub fn write_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
