mod common;

use std::{fs, path::Path, process::Command};
fn preview(file: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_vinted-draft"))
        .arg("preview")
        .arg(file)
        .output()
        .unwrap()
}
#[test]
fn previews_are_metadata_free_and_leave_originals_untouched() {
    let dir = common::test_tempdir("photos-test-");
    let file = dir.path().join("label.jpg");
    image::RgbImage::new(300, 400).save(&file).unwrap();
    let mut bytes = fs::read(&file).unwrap();
    bytes.splice(2..2, *b"\xff\xfe\x00\x09private");
    fs::write(&file, &bytes).unwrap();
    let result = preview(&file);
    assert!(result.status.success());
    let jpeg = result.stdout;
    assert_eq!(image::load_from_memory(&jpeg).unwrap().width(), 300);
    assert!(!jpeg.windows(7).any(|s| s == b"private"));
    assert_eq!(fs::read(file).unwrap(), bytes);
}
#[test]
fn oversized_and_non_images_fail_closed() {
    let dir = common::test_tempdir("photos-test-");
    let file = dir.path().join("label.jpg");
    fs::write(&file, "text").unwrap();
    assert!(!preview(&file).status.success());
    image::RgbImage::new(300, 400).save(&file).unwrap();
    #[cfg(unix)]
    {
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(!preview(&link).status.success());
    }
    fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(26 * 1024 * 1024)
        .unwrap();
    assert!(!preview(&file).status.success());
}
