use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn empty_tmp_dir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

fn check_in(dir: &Path, length: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vinted-draft"));
    cmd.current_dir(dir)
        .arg("check-config")
        .env_clear()
        .env("JEV_API_KEY", "private-test-key");
    if let Some(value) = length {
        cmd.env("RULER_LENGTH_CM", value);
    }
    cmd.output().unwrap()
}

#[test]
fn reports_default_and_custom_scale_without_secrets() {
    let dir = empty_tmp_dir("config-default-");
    for (length, expected) in [(None, "50"), (Some("100"), "100")] {
        let result = check_in(dir.path(), length);
        assert!(result.status.success());
        assert_eq!(
            String::from_utf8(result.stdout).unwrap(),
            format!("RULER_LENGTH_CM={expected}\n")
        );
        assert!(result.stderr.is_empty());
    }
}

#[test]
fn rejects_unusable_scales() {
    let dir = empty_tmp_dir("config-invalid-");
    for value in ["0", "-1", "NaN", "inf", "", "50cm"] {
        let result = check_in(dir.path(), Some(value));
        assert!(!result.status.success());
        assert!(
            String::from_utf8(result.stderr)
                .unwrap()
                .contains("RULER_LENGTH_CM")
        );
    }
}

#[test]
fn loads_local_dotenv_and_lets_process_env_take_precedence() {
    let dir = empty_tmp_dir("config-dotenv-");
    fs::write(
        dir.path().join(".env"),
        "# comment line\n\nexport RULER_LENGTH_CM=\"75\"\nJEV_API_KEY='from-dotenv'\n",
    )
    .unwrap();

    // Without process env var, `.env` value is used.
    let from_file = check_in(dir.path(), None);
    assert!(from_file.status.success());
    assert_eq!(
        String::from_utf8(from_file.stdout).unwrap(),
        "RULER_LENGTH_CM=75\n"
    );

    // Explicit process env var overrides `.env`.
    let from_env = check_in(dir.path(), Some("120"));
    assert!(from_env.status.success());
    assert_eq!(
        String::from_utf8(from_env.stdout).unwrap(),
        "RULER_LENGTH_CM=120\n"
    );
}
