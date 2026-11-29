use std::process::{Command, Output};

fn check(length: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vinted-draft"));
    cmd.arg("check-config")
        .env_clear()
        .env("JEV_API_KEY", "private-test-key");
    if let Some(value) = length {
        cmd.env("RULER_LENGTH_CM", value);
    }
    cmd.output().unwrap()
}

#[test]
fn reports_default_and_custom_scale_without_secrets() {
    for (length, expected) in [(None, "50"), (Some("100"), "100")] {
        let result = check(length);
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
    for value in ["0", "-1", "NaN", "inf", "", "50cm"] {
        let result = check(Some(value));
        assert!(!result.status.success());
        assert!(
            String::from_utf8(result.stderr)
                .unwrap()
                .contains("RULER_LENGTH_CM")
        );
    }
}
