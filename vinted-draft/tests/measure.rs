use image::{ImageReader, Rgb, RgbImage};
use vinted_draft::analysis::Analysis;
use vinted_draft::measure::{
    CoordSpace, MeasureInput, PointSpanRequest, RulerMark, measure_overview,
};

fn synthetic_overview(dir: &std::path::Path) -> (std::path::PathBuf, Analysis) {
    let photo = dir.join("overview.png");
    RgbImage::from_pixel(800, 600, Rgb([190, 140, 110]))
        .save(&photo)
        .unwrap();

    let analysis: Analysis = serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "provider": "jev",
        "model": "jev-1.14.0",
        "image_size": [800, 600],
        "category": "Oberteil",
        "subtype": "Longsleeve",
        "ruler_box": [60, 20, 740, 95],
        "garment_box": [40, 120, 760, 560],
        "warnings": []
    }))
    .unwrap();
    (photo, analysis)
}

#[test]
fn calibrates_scale_from_marks_and_converts_pixel_and_normalized_spans() {
    let dir = tempfile::Builder::new()
        .prefix("measure-marks-")
        .tempdir_in(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let (photo, analysis) = synthetic_overview(dir.path());
    let overlay = dir.path().join("overlay.png");

    // 400 px span for 20 cm -> exactly 20.0 px/cm.
    let input = MeasureInput {
        ruler_marks: Some([
            RulerMark {
                at: [100.0, 50.0],
                cm: 10.0,
                space: CoordSpace::Pixels,
            },
            RulerMark {
                at: [500.0, 50.0],
                cm: 30.0,
                space: CoordSpace::Pixels,
            },
        ]),
        spans: vec![
            PointSpanRequest {
                label: "brustweite".into(),
                from: [200.0, 300.0],
                to: [500.0, 300.0], // 300 px = 15.0 cm
                space: CoordSpace::Pixels,
            },
            PointSpanRequest {
                label: "laenge".into(),
                from: [0.5, 0.25], // (400, 150)
                to: [0.5, 0.75],   // (400, 450) -> 300 px = 15.0 cm
                space: CoordSpace::Normalized,
            },
        ],
    };

    let report = measure_overview(&photo, &analysis, &input, Some(&overlay)).unwrap();
    assert!(report.warnings.is_empty(), "warnings={:?}", report.warnings);
    assert_eq!(report.px_per_cm, Some(20.0));
    assert_eq!(report.measurements.len(), 2);
    assert_eq!(report.measurements[0].label, "brustweite");
    assert_eq!(report.measurements[0].value_cm, Some(15.0));
    assert_eq!(report.measurements[1].label, "laenge");
    assert_eq!(report.measurements[1].value_cm, Some(15.0));

    let rendered = ImageReader::open(&overlay).unwrap().decode().unwrap();
    assert_eq!((rendered.width(), rendered.height()), (800, 600));
    // Must not overwrite an existing overlay file.
    assert!(measure_overview(&photo, &analysis, &input, Some(&overlay)).is_err());
}

#[test]
fn supports_normalized_ruler_marks_and_diagonal_ruler_tilt() {
    let dir = tempfile::Builder::new()
        .prefix("measure-diag-")
        .tempdir_in(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let (photo, analysis) = synthetic_overview(dir.path());

    // 3-4-5 right triangle in pixels: (0.1*800, 0.1*600)=(80,60) to (0.4*800, 0.6*600)=(320,360)
    // dx=240, dy=300 -> dist = hypot(240, 300) = 384.187... over 10 cm -> 38.42 px/cm.
    let input = MeasureInput {
        ruler_marks: Some([
            RulerMark {
                at: [0.1, 0.1],
                cm: 0.0,
                space: CoordSpace::Normalized,
            },
            RulerMark {
                at: [0.4, 0.6],
                cm: 10.0,
                space: CoordSpace::Normalized,
            },
        ]),
        spans: vec![PointSpanRequest {
            label: "schulterweite".into(),
            from: [0.25, 0.5],
            to: [0.75, 0.5], // 400 px -> 400 / 38.4187 = 10.4 cm
            space: CoordSpace::Normalized,
        }],
    };

    let report = measure_overview(&photo, &analysis, &input, None).unwrap();
    assert!(report.warnings.is_empty(), "warnings={:?}", report.warnings);
    assert_eq!(report.px_per_cm, Some(38.42));
    assert_eq!(report.measurements[0].value_cm, Some(10.4));
}

#[test]
fn invalid_marks_or_spans_emit_warnings_instead_of_guessing() {
    let dir = tempfile::Builder::new()
        .prefix("measure-invalid-")
        .tempdir_in(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let (photo, analysis) = synthetic_overview(dir.path());

    let input = MeasureInput {
        // Equal cm values cannot define a scale.
        ruler_marks: Some([
            RulerMark {
                at: [100.0, 50.0],
                cm: 20.0,
                space: CoordSpace::Pixels,
            },
            RulerMark {
                at: [500.0, 50.0],
                cm: 20.0,
                space: CoordSpace::Pixels,
            },
        ]),
        spans: vec![
            PointSpanRequest {
                label: "gueltig_nur_px".into(),
                from: [100.0, 200.0],
                to: [300.0, 200.0],
                space: CoordSpace::Pixels,
            },
            PointSpanRequest {
                label: "ausserhalb".into(),
                from: [-5.0, 200.0],
                to: [300.0, 200.0],
                space: CoordSpace::Pixels,
            },
            PointSpanRequest {
                label: "identisch".into(),
                from: [0.5, 0.5],
                to: [0.5, 0.5],
                space: CoordSpace::Normalized,
            },
        ],
    };

    let report = measure_overview(&photo, &analysis, &input, None).unwrap();
    assert!(report.px_per_cm.is_none());
    assert!(report.warnings.contains(&"invalid_ruler_marks".to_string()));
    assert!(
        report
            .warnings
            .contains(&"invalid_points:ausserhalb".to_string())
    );
    assert!(
        report
            .warnings
            .contains(&"invalid_points:identisch".to_string())
    );
    // Valid span still preserves its pixel distance with value_cm = None.
    assert_eq!(report.measurements.len(), 1);
    assert_eq!(report.measurements[0].label, "gueltig_nur_px");
    assert_eq!(report.measurements[0].value_px, 200.0);
    assert!(report.measurements[0].value_cm.is_none());
}

#[test]
fn cli_measure_reads_input_json_and_outputs_measurements() {
    let dir = tempfile::Builder::new()
        .prefix("measure-cli-")
        .tempdir_in(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp"))
        .unwrap();
    let (photo, analysis) = synthetic_overview(dir.path());
    let analysis_path = dir.path().join("analysis.json");
    let input_path = dir.path().join("measure_input.json");
    let overlay_path = dir.path().join("overlay.png");

    std::fs::write(&analysis_path, serde_json::to_string(&analysis).unwrap()).unwrap();
    std::fs::write(
        &input_path,
        serde_json::json!({
            "ruler_marks": [
                { "at": [100, 50], "cm": 10.0 },
                { "at": [600, 50], "cm": 35.0 }
            ],
            "spans": [
                { "label": "bundweite", "from": [200, 300], "to": [600, 300] },
                { "label": "innenbeinlaenge", "from": [0.5, 0.25], "to": [0.5, 0.75], "space": "normalized" }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_vinted-draft"))
        .args([
            "measure",
            photo.to_str().unwrap(),
            analysis_path.to_str().unwrap(),
            "--input",
            input_path.to_str().unwrap(),
            "--overlay",
            overlay_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["px_per_cm"], 20.0);
    let ms = json["measurements"].as_array().unwrap();
    assert_eq!(ms.len(), 2);
    assert_eq!(ms[0]["label"], "bundweite");
    assert_eq!(ms[0]["value_cm"], 20.0);
    assert_eq!(ms[1]["label"], "innenbeinlaenge");
    assert_eq!(ms[1]["value_cm"], 15.0);
    assert!(overlay_path.exists());
}
