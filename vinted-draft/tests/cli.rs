use std::process::Command;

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
