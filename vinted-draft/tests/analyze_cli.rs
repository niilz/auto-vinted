use std::{fs, path::PathBuf, process::Command};

#[test]
fn analyze_without_credentials_never_calls_a_provider() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("analyze-no-key-")
        .tempdir_in(base)
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_vinted-draft"))
        .current_dir(dir.path())
        .args(["analyze", "overview.jpg"])
        .env_clear()
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("API_KEY"));
}
