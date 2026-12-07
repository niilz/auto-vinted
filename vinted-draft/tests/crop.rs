use image::{
    ImageDecoder, ImageEncoder, ImageReader, Rgb, RgbImage, codecs::jpeg::JpegEncoder,
    metadata::Orientation,
};
use std::fs::File;
use vinted_draft::analysis::Analysis;
use vinted_draft::geometry::Detection;
use vinted_draft::images::{crop_from_analysis, replay_crop};

fn exif_rotate90_with_marker() -> Vec<u8> {
    // Minimal little-endian TIFF/EXIF block: ImageDescription ("private-marker") + Orientation=6 (Rotate90).
    let mut exif = Vec::new();
    exif.extend_from_slice(b"II*\0");
    exif.extend_from_slice(&8u32.to_le_bytes());
    exif.extend_from_slice(&2u16.to_le_bytes());
    // Tag 0x010e (ImageDescription), ASCII (2), count 15, offset 38.
    exif.extend_from_slice(&0x010eu16.to_le_bytes());
    exif.extend_from_slice(&2u16.to_le_bytes());
    exif.extend_from_slice(&15u32.to_le_bytes());
    exif.extend_from_slice(&38u32.to_le_bytes());
    // Tag 0x0112 (Orientation), SHORT (3), count 1, value 6 (Rotate90).
    exif.extend_from_slice(&0x0112u16.to_le_bytes());
    exif.extend_from_slice(&3u16.to_le_bytes());
    exif.extend_from_slice(&1u32.to_le_bytes());
    exif.extend_from_slice(&6u16.to_le_bytes());
    exif.extend_from_slice(&0u16.to_le_bytes());
    // Next IFD offset = 0.
    exif.extend_from_slice(&0u32.to_le_bytes());
    exif.extend_from_slice(b"private-marker\0");
    exif
}

#[test]
fn removes_top_rows_and_preserves_source_and_existing_output() {
    let dir = tempfile::Builder::new()
        .prefix("crop-test-")
        .tempdir_in(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let source = dir.path().join("sample.ppm");
    let out = dir.path().join("crop.png");
    let pixels = b"P3\n3 2\n255\n255 0 0 255 0 0 255 0 0\n0 255 0 0 255 0 0 255 0\n";
    std::fs::write(&source, pixels).unwrap();
    let detection = Detection {
        ruler: [0, 0, 3, 1],
        garment: [0, 1, 3, 2],
        marks: [(0, 0, 0.), (2, 0, 1.)],
    };
    replay_crop(&source, &out, detection).unwrap();
    let cropped = ImageReader::open(&out).unwrap().decode().unwrap().to_rgb8();
    assert_eq!(cropped.dimensions(), (3, 1));
    assert_eq!(cropped.as_raw(), &[0, 255, 0].repeat(3));
    assert!(replay_crop(&source, &out, detection).is_err());
    assert_eq!(std::fs::read(&source).unwrap(), pixels);
}

#[test]
fn applies_exif_orientation_and_strips_metadata_before_cropping() {
    let dir = tempfile::Builder::new()
        .prefix("crop-exif-")
        .tempdir_in(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let source = dir.path().join("rotated.jpg");
    let out = dir.path().join("crop.png");

    // Raw 16x32 image with Rotate90 becomes 32x16 upright:
    // raw x < 8 (red) rotates into top 8 rows (ruler), raw x >= 8 (green) into bottom 8 rows (garment).
    let raw = RgbImage::from_fn(16, 32, |x, _| {
        if x < 8 {
            Rgb([255, 0, 0])
        } else {
            Rgb([0, 255, 0])
        }
    });
    let mut encoder = JpegEncoder::new_with_quality(File::create(&source).unwrap(), 95);
    encoder
        .set_exif_metadata(exif_rotate90_with_marker())
        .unwrap();
    encoder.encode_image(&raw).unwrap();

    let detection = Detection {
        ruler: [0, 0, 32, 8],
        garment: [0, 8, 32, 16],
        marks: [(2, 4, 10.), (22, 4, 30.)],
    };
    replay_crop(&source, &out, detection).unwrap();

    let out_bytes = std::fs::read(&out).unwrap();
    assert!(!out_bytes.windows(14).any(|s| s == b"private-marker"));

    let mut decoder = ImageReader::open(&out)
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .into_decoder()
        .unwrap();
    assert_eq!(decoder.orientation().unwrap(), Orientation::NoTransforms);
    assert!(decoder.exif_metadata().unwrap().is_none());

    let cropped = image::DynamicImage::from_decoder(decoder)
        .unwrap()
        .to_rgb8();
    assert_eq!(cropped.dimensions(), (32, 8));
    // Every pixel in the cropped bottom half must be green, confirming EXIF rotation ran before cropping.
    for p in cropped.pixels() {
        assert!(
            p[1] > 200 && p[0] < 40 && p[2] < 40,
            "unexpected pixel: {p:?}"
        );
    }
}

#[test]
fn crop_from_analysis_removes_ruler_strip_and_rejects_overlap() {
    let dir = tempfile::Builder::new()
        .prefix("crop-analysis-")
        .tempdir_in(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let source = dir.path().join("overview.png");
    let out = dir.path().join("clean.jpg");

    // 40x30 image: top 10 rows red (ruler), bottom 20 rows green (garment).
    let img = RgbImage::from_fn(40, 30, |_, y| {
        if y < 10 {
            Rgb([255, 0, 0])
        } else {
            Rgb([0, 220, 0])
        }
    });
    img.save(&source).unwrap();

    let analysis = Analysis {
        schema_version: 1,
        provider: "jev".into(),
        model: "jev-1.14.0".into(),
        image_size: [40, 30],
        category: Some("Oberteil".into()),
        subtype: Some("Longsleeve".into()),
        ruler_box: Some([5, 2, 35, 8]),
        garment_box: Some([2, 12, 38, 28]),
        warnings: vec![],
    };

    let rect = crop_from_analysis(&source, &analysis, &out).unwrap();
    // Midpoint between ruler_bottom=8 and garment_top=12 is y=10 -> height 20.
    assert_eq!(rect, [0, 10, 40, 20]);

    let cropped = ImageReader::open(&out).unwrap().decode().unwrap().to_rgb8();
    assert_eq!(cropped.dimensions(), (40, 20));
    for p in cropped.pixels() {
        assert!(p[1] > 180 && p[0] < 40, "ruler red leaked into crop: {p:?}");
    }

    // Never overwrite existing file.
    assert!(crop_from_analysis(&source, &analysis, &out).is_err());

    // Reject overlapping boxes instead of cutting into garment.
    let overlapping = Analysis {
        ruler_box: Some([5, 2, 35, 15]),
        ..analysis
    };
    let out2 = dir.path().join("overlap.jpg");
    assert!(crop_from_analysis(&source, &overlapping, &out2).is_err());
    assert!(!out2.exists());
}
