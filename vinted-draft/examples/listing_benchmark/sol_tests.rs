use super::*;

fn run(
    dir: &Path,
    cases: &[String],
    mut predict: impl FnMut(Vec<String>) -> Result<Value, Error>,
) -> Result<(), Error> {
    run_cases(dir, cases, "sol", |paths| predict(encode(paths)?))
}

#[test]
fn only_numbered_images_reach_the_adapter_and_completed_cases_are_skipped() {
    let tmp = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp")).unwrap();
    let case = tmp.path().join("inputs/case-01");
    fs::create_dir_all(&case).unwrap();
    fs::write(tmp.path().join("references.json"), "not even valid JSON").unwrap();
    fs::write(case.join("02.jpg"), b"second").unwrap();
    fs::write(case.join("01.jpg"), b"first").unwrap();
    let mut calls = 0;
    let mut predict = |images: Vec<String>| {
        calls += 1;
        assert_eq!(images, ["Zmlyc3Q=", "c2Vjb25k"]);
        Ok(json!({"fields":{"Marke":"Example"},"usage":{"tokens":123}}))
    };
    run(tmp.path(), &["case-01".to_owned()], &mut predict).unwrap();
    run(tmp.path(), &["--all".to_owned()], &mut predict).unwrap();
    assert_eq!(calls, 1);
    let result: Value =
        serde_json::from_slice(&fs::read(tmp.path().join("sol/predictions.json")).unwrap())
            .unwrap();
    assert_eq!(result, json!({"case-01":{"Marke":"Example"}}));
}

#[test]
fn an_uncertain_model_request_is_not_replayed_by_all() {
    let tmp = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp")).unwrap();
    let case = tmp.path().join("inputs/case-01");
    fs::create_dir_all(&case).unwrap();
    fs::write(case.join("01.jpg"), b"photo").unwrap();
    let all = ["--all".to_owned()];
    assert!(run(tmp.path(), &all, |_| Err("timeout".into())).is_err());
    assert!(run(tmp.path(), &all, |_| panic!("would pay twice")).is_err());
    assert!(!tmp.path().join("sol/predictions.json").exists());
}

#[test]
fn rejects_unknown_paths_and_non_photo_files_before_spending_tokens() {
    let tmp = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp")).unwrap();
    let case = tmp.path().join("inputs/case-01");
    fs::create_dir_all(&case).unwrap();
    fs::write(case.join("references.json"), b"private").unwrap();
    for name in ["case-01", "../case-01", "case-02", ""] {
        assert!(
            run(tmp.path(), &[name.to_owned()], |_| panic!(
                "unexpected call"
            ))
            .is_err()
        );
    }
}
