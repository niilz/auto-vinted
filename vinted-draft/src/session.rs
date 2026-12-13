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
    #[error("Ungültiger Entwurfsübergang: {0:?} → {1:?}")]
    Transition(DraftState, DraftState),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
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
