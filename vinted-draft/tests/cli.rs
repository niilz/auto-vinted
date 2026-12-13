use std::process::Command;

#[test]
fn validates_arguments_before_any_side_effect() {
    let bin = env!("CARGO_BIN_EXE_vinted-draft");
    for args in [
        vec!["create", "--price", "12.345"],
        vec!["create", "--measure", "L=NaN"],
        vec!["bridge-exec", "--timeout-secs", "0", "inspect"],
    ] {
        let result = Command::new(bin).args(args).output().unwrap();
        assert_eq!(result.status.code(), Some(2));
    }
    let result = Command::new(bin)
        .args(["create", "--help"])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("--photo"));
}

#[test]
fn removed_automation_paths_are_not_part_of_the_public_cli() {
    for args in [
        vec!["gui-fill"],
        vec!["gui-probe"],
        vec!["create", "--measure-cmd", "unused"],
        vec!["create", "--save-draft"],
        vec!["bridge-exec", "save-draft"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_vinted-draft"))
            .args(&args)
            .output()
            .unwrap();
        assert!(!result.status.success(), "{args:?}");
        assert!(!String::from_utf8_lossy(&result.stderr).contains("gui-probe ..."));
    }
}
