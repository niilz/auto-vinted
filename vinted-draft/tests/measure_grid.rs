use image::{Rgb, RgbImage};
use std::{fs, path::PathBuf};
use vinted_draft::measure::grid::render_measurement_grids;

fn temp_dir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

#[test]
fn renders_ruler_left_right_and_garment_grid_pngs_with_colored_grid_lines() {
    let dir = temp_dir("rust-grid-");
    let photo = dir.path().join("overview.jpg");
    RgbImage::from_fn(1000, 800, |_, _| Rgb([70, 90, 75]))
        .save(&photo)
        .unwrap();

    let out_dir = dir.path().join("grids");
    let artifacts = render_measurement_grids(&photo, Some([150, 60, 850, 140]), &out_dir).unwrap();

    assert_eq!(artifacts.len(), 3);
    assert_eq!(artifacts[0].role, "ruler_left");
    assert_eq!(artifacts[1].role, "ruler_right");
    assert_eq!(artifacts[2].role, "garment");

    for art in &artifacts {
        let p = PathBuf::from(&art.path);
        assert!(p.is_file(), "expected grid image at {}", p.display());
        let rendered = image::open(&p).unwrap().to_rgb8();
        assert!(rendered.width() > 0 && rendered.height() > 0);
        // Verify yellow X-grid lines and cyan Y-grid lines were actually drawn.
        let has_yellow = rendered
            .pixels()
            .any(|Rgb([r, g, b])| *r > 200 && *g > 200 && *b < 80);
        let has_cyan = rendered
            .pixels()
            .any(|Rgb([r, g, b])| *r < 80 && *g > 200 && *b > 200);
        assert!(has_yellow, "missing yellow X grid lines in {}", art.role);
        assert!(has_cyan, "missing cyan Y grid lines in {}", art.role);
    }
}

#[test]
fn renders_garment_grid_only_when_ruler_box_is_absent() {
    let dir = temp_dir("rust-grid-noruler-");
    let photo = dir.path().join("overview.jpg");
    RgbImage::from_fn(800, 600, |_, _| Rgb([80, 80, 80]))
        .save(&photo)
        .unwrap();

    let out_dir = dir.path().join("grids");
    let artifacts = render_measurement_grids(&photo, None, &out_dir).unwrap();

    assert_eq!(artifacts.len(), 1);
    assert_eq!(artifacts[0].role, "garment");
    assert!(PathBuf::from(&artifacts[0].path).is_file());
}

#[test]
fn splits_vertical_ruler_top_and_bottom_and_scales_grid_steps_dynamically() {
    let dir = temp_dir("rust-grid-vertical-");
    let portrait = dir.path().join("trousers.jpg");
    RgbImage::from_fn(1200, 2600, |_, _| Rgb([55, 65, 90]))
        .save(&portrait)
        .unwrap();

    // Vertical ruler along the left edge (height 1900 > width 100).
    let out_dir = dir.path().join("grids");
    let artifacts =
        render_measurement_grids(&portrait, Some([80, 300, 180, 2200]), &out_dir).unwrap();

    assert_eq!(artifacts.len(), 3);
    assert_eq!(artifacts[0].role, "ruler_top");
    assert_eq!(artifacts[1].role, "ruler_bottom");
    assert_eq!(artifacts[2].role, "garment");
    // Top crop sits in upper half, bottom crop sits in lower half.
    assert!(artifacts[0].crop_box[1] < artifacts[1].crop_box[1]);
    assert!(artifacts[0].crop_box[3] < artifacts[1].crop_box[3]);

    // Dynamic step keeps rendered label spacing >= 75 px on large portrait photos.
    let garment_scale = (1500.0_f64 / 2600.0).min(1.0);
    assert!(
        (artifacts[2].major_step_px as f64) * garment_scale >= 75.0,
        "garment major step {} too tight at scale {}",
        artifacts[2].major_step_px,
        garment_scale
    );

    // Small cropped photo gets finer grid steps automatically.
    let small = dir.path().join("small-crop.jpg");
    RgbImage::from_fn(400, 300, |_, _| Rgb([90, 80, 70]))
        .save(&small)
        .unwrap();
    let small_arts = render_measurement_grids(&small, None, &dir.path().join("small")).unwrap();
    assert!(
        small_arts[0].major_step_px <= 100,
        "small photo should get fine major step, got {}",
        small_arts[0].major_step_px
    );
}
