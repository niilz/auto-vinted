mod common;

use vinted_draft::session::{DraftSession, DraftState};
#[test]
fn checkpoints_distinguish_inflight_edits_from_verified_fields() {
    use vinted_draft::session::{StepStatus, Steps};
    let root = tempfile::tempdir_in("../tmp").unwrap();
    let run = DraftSession::create(root.path()).unwrap();
    let mut steps = Steps::new(Some(&run));
    steps.mark("Preis", StepStatus::Running).unwrap();
    let read = || std::fs::read_to_string(run.dir().join("steps.json")).unwrap();
    assert!(read().contains("running"));
    steps.mark("Preis", StepStatus::NeedsReview).unwrap();
    steps.mark("Titel", StepStatus::Verified).unwrap();
    let values: serde_json::Value = serde_json::from_str(&read()).unwrap();
    assert_eq!(values["Preis"], "needs_review");
    assert_eq!(values["Titel"], "verified");
    assert!(steps.mark("Titel", StepStatus::Running).is_err());
}
#[test]
fn sessions_are_private_disjoint_and_cannot_replay_an_upload() {
    let root = common::test_tempdir("session-private-");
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

#[test]
fn category_recovery_preserves_upload_and_cannot_replay() {
    use vinted_draft::session::{StepStatus::*, Steps};
    let root = common::test_tempdir("category-recovery-");
    let mut session = DraftSession::create(root.path()).unwrap();
    for phase in [
        DraftState::Prepared,
        DraftState::Uploading,
        DraftState::Filling,
        DraftState::AwaitingReview,
    ] {
        session.advance(phase).unwrap()
    }
    let mut steps = Steps::new(Some(&session));
    steps.mark("Fotos", Verified).unwrap();
    assert!(DraftSession::after_category(session.dir()).is_err());
    steps.mark("Kategorie", NeedsReview).unwrap();
    for field in ["Maße", "Material", "Attribute"] {
        steps.mark(field, Blocked).unwrap();
    }
    let mut resumed = DraftSession::after_category(session.dir()).unwrap();
    assert!(resumed.advance(DraftState::Uploading).is_err());
    let mut steps = Steps::resume(&resumed).unwrap();
    assert!(steps.mark("Fotos", Running).is_err());
    use vinted_draft::{
        materials::{MaterialAnalysis, MaterialOption},
        workflow::{DraftWorkflowRequest, WorkflowHooks, run_draft_workflow},
    };
    let dom=serde_json::from_value(serde_json::json!({"url":"https://www.vinted.de/items/new","captured_at":"now","title":"Vinted"})).unwrap();
    let mut bridge = common::QueueBridge::new(vec![dom]);
    let report = run_draft_workflow::<
        fn(&[MaterialOption]) -> Result<MaterialAnalysis, Box<dyn std::error::Error + Send + Sync>>,
    >(
        &mut bridge,
        WorkflowHooks {
            session: Some(&mut resumed),
            ..Default::default()
        },
        None,
        &DraftWorkflowRequest::default(),
    )
    .unwrap();
    assert!(bridge.actions.is_empty());
    assert_eq!(report.photos_uploaded, 0);
    assert_eq!(report.steps["Fotos"], Verified);
    assert_eq!(report.steps["Kategorie"], Verified);
    assert!(!report.steps.contains_key("Attribute"));
    assert!(!report.steps.contains_key("Material"));
    let persisted: serde_json::Value =
        serde_json::from_slice(&std::fs::read(session.dir().join("steps.json")).unwrap()).unwrap();
    assert_eq!(persisted, serde_json::to_value(&report.steps).unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            session
                .dir()
                .join("category.claim")
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    assert!(DraftSession::after_category(session.dir()).is_err());
}

#[test]
fn private_helpers_enforce_owner_only_permissions() {
    use vinted_draft::session::{create_private_dir_all, write_private_file};
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    std::fs::create_dir_all(&base).unwrap();
    let root = tempfile::tempdir_in(&base).unwrap();
    let nested = root.path().join("measurement");
    create_private_dir_all(&nested).unwrap();
    let file = nested.join("analysis.json");
    write_private_file(&file, b"{\"ok\":true}").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            nested.metadata().unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}
