use std::process::Command;

#[test]
fn analyze_without_credentials_never_calls_a_provider() {
    let out = Command::new(env!("CARGO_BIN_EXE_vinted-draft"))
        .args(["analyze", "overview.jpg"])
        .env_clear()
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("API_KEY"));
}
