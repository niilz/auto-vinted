use std::{fs::File, process::Command};
use vinted_draft::geometry::Detection;
use vinted_draft::images::replay_crop;

#[test]
fn removes_top_rows_and_preserves_source_and_existing_output() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../tmp/crop-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("sample.ppm");
    let out = dir.join("crop.png");
    let pixels = b"P3\n3 2\n255\n255 0 0 255 0 0 255 0 0\n0 255 0 0 255 0 0 255 0\n";
    std::fs::write(&source, pixels).unwrap();
    let detection = Detection {
        ruler: [0, 0, 3, 1],
        garment: [0, 1, 3, 2],
        marks: [(0, 0, 0.), (2, 0, 1.)],
    };
    replay_crop(&source, &out, detection).unwrap();
    let result = Command::new("magick")
        .args(["png:-", "-depth", "8", "rgb:-"])
        .stdin(File::open(&out).unwrap())
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout, [0, 255, 0].repeat(3));
    assert!(replay_crop(&source, &out, detection).is_err());
    assert_eq!(std::fs::read(&source).unwrap(), pixels);
    std::fs::remove_dir_all(dir).unwrap();
}
