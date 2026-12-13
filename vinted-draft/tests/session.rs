use vinted_draft::session::{DraftSession, DraftState};
#[test]
fn sessions_are_private_disjoint_and_cannot_replay_an_upload() {
    let root = tempfile::tempdir().unwrap();
    let mut first = DraftSession::create(root.path()).unwrap();
    let second = DraftSession::create(root.path()).unwrap();
    assert_ne!(first.dir(), second.dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            first.dir().metadata().unwrap().permissions().mode() & 0o077,
            0
        );
    }
    assert!(first.advance(DraftState::AwaitingReview).is_err());
    first.advance(DraftState::Prepared).unwrap();
    first.advance(DraftState::Uploading).unwrap();
    assert!(first.advance(DraftState::Uploading).is_err());
    let file = first.dir().join("state.json");
    drop(first);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "\"uploading\"");
}
