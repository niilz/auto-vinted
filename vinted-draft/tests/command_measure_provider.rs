use image::{Rgb, RgbImage};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use vinted_draft::analysis::Analysis;
use vinted_draft::measure::bridge::{MeasurementField, MeasurementGuide, MeasurementGuideImage};
use vinted_draft::measure::provider::{CommandMeasurementProvider, MeasurementProvider};

fn temp_dir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

fn write_script(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn sample_analysis(image_size: [u32; 2]) -> Analysis {
    Analysis {
        schema_version: 1,
        provider: "jev".into(),
        model: "jev-1.14.0".into(),
        image_size,
        category: Some("Hose".into()),
        subtype: Some("Jeans".into()),
        ruler_box: Some([100, 40, 600, 90]),
        garment_box: Some([120, 120, 880, 960]),
        warnings: vec![],
    }
}

#[test]
fn passes_arbitrary_garment_fields_to_external_command_and_converts_deterministically() {
    let dir = temp_dir("cmd-measure-trousers-");
    let photo = dir.path().join("jeans.jpg");
    let overlay = dir.path().join("jeans-overlay.png");
    let captured_stdin = dir.path().join("stdin-request.json");
    let script = dir.path().join("fake-vision-provider.sh");

    RgbImage::from_fn(1000, 1000, |_, _| Rgb([40, 60, 110]))
        .save(&photo)
        .unwrap();

    // Fake external Vision-LLM / agent script: saves stdin request and returns
    // ruler_marks (10 px/cm) + trousers spans (Bundweite=42 cm, Innenbeinlänge=78 cm).
    // Intentionally omits Gesamtlänge so we verify partial results keep missing fields open.
    write_script(
        &script,
        &format!(
            r#"#!/bin/sh
cat > "{}"
cat <<'JSON'
{{
  "ruler_marks": [
    {{ "at": [100, 65], "cm": 0.0, "space": "pixels" }},
    {{ "at": [600, 65], "cm": 50.0, "space": "pixels" }}
  ],
  "spans": [
    {{ "label": "Bundweite", "from": [200, 200], "to": [620, 200], "space": "pixels" }},
    {{ "label": "Innenbeinlänge", "from": [0.5, 0.2], "to": [0.5, 0.98], "space": "normalized" }}
  ]
}}
JSON
"#,
            captured_stdin.display()
        ),
    );

    let required_trouser_fields = vec![
        MeasurementField {
            target_id: "measurement-waist--input".into(),
            key: "waist".into(),
            display_name: "Bundweite".into(),
            current_value: None,
        },
        MeasurementField {
            target_id: "measurement-inseam--input".into(),
            key: "inseam".into(),
            display_name: "Innenbeinlänge".into(),
            current_value: None,
        },
        MeasurementField {
            target_id: "measurement-total-length--input".into(),
            key: "total-length".into(),
            display_name: "Gesamtlänge".into(),
            current_value: None,
        },
    ];

    let mut provider = CommandMeasurementProvider::new(
        script.to_string_lossy().into_owned(),
        photo.clone(),
        Some(sample_analysis([1000, 1000])),
        Some(overlay.clone()),
    );

    let guide = MeasurementGuide {
        instructions: vec![
            "Bundweite: Miss flach von Kante zu Kante am Bund.".into(),
            "Innenbeinlänge: Miss vom Schritt bis zum Saum.".into(),
        ],
        images: vec![MeasurementGuideImage {
            src: "https://static.vinted.com/assets/trousers-guide.svg".into(),
            alt: "Hose messen".into(),
        }],
    };
    let provided = provider
        .measure_required_with_guide(&required_trouser_fields, Some(&guide))
        .unwrap();

    // Verify stdin JSON passed all 3 garment-specific fields + ruler_box + photo path + measurement_guide.
    let req_json: Value =
        serde_json::from_str(&fs::read_to_string(&captured_stdin).unwrap()).unwrap();
    assert_eq!(req_json["photo"], json!(photo.display().to_string()));
    assert_eq!(req_json["ruler_box"], json!([100, 40, 600, 90]));
    assert_eq!(
        req_json["measurement_guide"]["instructions"][0],
        json!("Bundweite: Miss flach von Kante zu Kante am Bund.")
    );
    assert_eq!(
        req_json["measurement_guide"]["images"][0]["src"],
        json!("https://static.vinted.com/assets/trousers-guide.svg")
    );
    let req_names: Vec<&str> = req_json["required_fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["display_name"].as_str().unwrap())
        .collect();
    assert_eq!(
        req_names,
        vec!["Bundweite", "Innenbeinlänge", "Gesamtlänge"]
    );

    // Verify Rust deterministically converted both pixel and normalized spans to cm.
    assert!((provided.values_cm["Bundweite"] - 42.0).abs() < 0.2);
    assert!((provided.values_cm["Innenbeinlänge"] - 78.0).abs() < 0.2);
    assert!(
        !provided.values_cm.contains_key("Gesamtlänge"),
        "omitted span must stay absent rather than guessed"
    );
    assert!(overlay.exists(), "expected verification overlay PNG");
}

#[test]
fn reports_error_when_external_command_fails_or_returns_invalid_json() {
    let dir = temp_dir("cmd-measure-err-");
    let photo = dir.path().join("item.jpg");
    let failing = dir.path().join("fail.sh");
    let bad_json = dir.path().join("bad-json.sh");

    RgbImage::from_fn(400, 400, |_, _| Rgb([80, 80, 80]))
        .save(&photo)
        .unwrap();
    write_script(&failing, "#!/bin/sh\necho 'provider offline' >&2\nexit 2\n");
    write_script(&bad_json, "#!/bin/sh\necho 'not-valid-json'\n");

    let fields = vec![MeasurementField {
        target_id: "measurement-width--input".into(),
        key: "width".into(),
        display_name: "Schulterweite".into(),
        current_value: None,
    }];

    let mut p_fail = CommandMeasurementProvider::new(
        failing.to_string_lossy().into_owned(),
        photo.clone(),
        None,
        None,
    );
    let err = p_fail.measure_required(&fields).unwrap_err();
    assert!(err.to_string().contains("provider offline"));

    let mut p_bad =
        CommandMeasurementProvider::new(bad_json.to_string_lossy().into_owned(), photo, None, None);
    assert!(p_bad.measure_required(&fields).is_err());
}
