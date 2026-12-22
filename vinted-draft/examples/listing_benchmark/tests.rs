use super::*;

#[test]
fn report_counts_only_complete_matching_jev_requests() {
    let lines = r#"Vergleich: jev-menu-1234567890abcdef
case-01: 1 Fotos
{"event":"jev.request","ok":true,"purpose":"label_scan","elapsed_ms":120,"input_tokens":1000,"output_tokens":12}
{"event":"jev.request","ok":true,"purpose":"condition","elapsed_ms":100,"input_tokens":2000,"output_tokens":15}
{"event":"jev.request","ok":true,"purpose":"color","elapsed_ms":80,"input_tokens":2000,"output_tokens":12}
case-01: {"model":"jev-1.14.0","photos":1}"#;
    let (hash, totals) = report::requests(lines, &json!({"case-01":1})).unwrap();
    assert_eq!(hash, "1234567890abcdef");
    assert_eq!(totals["requests"], 3);
    assert_eq!(totals["input"], 5000);
    assert_eq!(totals["output"], 39);
    assert_eq!(totals["elapsed_ms"], 300);
    for invalid in [
        lines.replace("true", "false"),
        lines.replace("2000", "null"),
        format!("{lines}\n{lines}"),
        lines.replace("label_scan", "color"),
        format!("{lines}\nVergleich: jev-menu-0000000000000000"),
    ] {
        assert!(report::requests(&invalid, &json!({"case-01":1})).is_err());
    }
}

#[test]
fn report_joins_matching_variants_without_counting_non_tested_fields() {
    let tmp = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp")).unwrap();
    let dir = tmp.path().join("run-example");
    fs::create_dir_all(dir.join("inputs/case-01")).unwrap();
    fs::write(dir.join("inputs/case-01/01.jpg"), "sample").unwrap();
    let fields = json!({"Farbe":["Blau"],"Material":[],"Zustand":null});
    fs::write(dir.join("references.json"), json!({"case-01":{"Kategorie":["Jacken"],"Farbe":["Blau"],"Material":["Wolle"],"Zustand":"Gut","Größe":"M","Marke":"Example"}}).to_string()).unwrap();
    let mut log = String::from("Vergleich: jev-menu-1234567890abcdef\ncase-01: 1 Fotos\n");
    for purpose in ["color", "condition", "label_scan"] {
        log.push_str(&json!({"event":"jev.request","ok":true,"purpose":purpose,"input_tokens":100,"output_tokens":10,"elapsed_ms":20}).to_string());
        log.push('\n');
    }
    log.push_str(r#"case-01: {"model":"jev-1.14.0","photos":1}"#);
    for (provider, usage) in [
        ("jev", json!({"model":"jev-1.14.0","photos":1})),
        (
            "sol",
            json!({"model":"gpt-6.2-sol","input":100,"output":10,"tokens":110,"cache_read":0,"cache_write":0,"cost_usd":0.0003,"elapsed_ms":210}),
        ),
    ] {
        let out = dir.join(format!("{provider}-menu-1234567890abcdef"));
        fs::create_dir(&out).unwrap();
        fs::write(
            out.join("case-01.json"),
            json!({"usage":usage,"fields":fields,"wall_ms":300}).to_string(),
        )
        .unwrap();
    }
    let report = report::summarize(tmp.path(), "run-example", &log).unwrap();
    assert_eq!(report["sol"]["fields"]["Farbe"]["matched"], 1);
    assert_eq!(report["jev"]["fields"]["Zustand"]["missing"], 1);
    assert_eq!(report["jev"]["fields"].as_object().unwrap().len(), 3);
    assert_eq!(report["sol"]["usage"]["tokens"], 110);
    assert_eq!(report["jev"]["usage"]["input"], 300);
    assert_eq!(report["jev"]["usage"]["cost_usd"], 0.0000126);
    fs::remove_file(dir.join("sol-menu-1234567890abcdef/case-01.json")).unwrap();
    assert!(report::summarize(tmp.path(), "run-example", &log).is_err());
}

#[test]
fn menu_comparison_strips_path_and_rejects_missing_or_changed_options() {
    let snap = json!({"version":1,"path":["secret"],"menus":[
        {"trigger":"color-select-dropdown-input","options":["Blau"]},
        {"trigger":"category-material-multi-list-input","options":["Wolle"]},
        {"trigger":"category-condition-single-list-input","options":["Gut"]},
        {"trigger":"brand-select-dropdown-input","options":["secret"]}
    ]});
    let expected = json!({"Farbe":["Blau"],"Material":["Wolle"],"Zustand":["Gut"]});
    assert_eq!(
        comparison::shared(&[snap.clone(), snap.clone()]).unwrap(),
        expected
    );
    for options in [
        json!([]),
        json!(["Rot"]),
        json!(["Blau", "Blau"]),
        json!([null]),
    ] {
        let mut other = snap.clone();
        other["menus"][0]["options"] = options;
        assert!(comparison::shared(&[snap.clone(), other]).is_err());
    }
    let submenu = json!({"version":1,"kind":"category-menu","categories":[]});
    assert_eq!(
        comparison::shared(&[submenu.clone(), snap.clone()]).unwrap(),
        comparison::shared(&[snap]).unwrap()
    );
    assert!(comparison::shared(&[submenu]).is_err());
    assert!(comparison::shared(&[]).is_err());
}

#[test]
fn comparison_uses_separate_results_and_never_opens_references() {
    let tmp = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp")).unwrap();
    let case = tmp.path().join("inputs/case-01");
    fs::create_dir_all(&case).unwrap();
    fs::write(case.join("01.jpg"), b"photo").unwrap();
    fs::write(tmp.path().join("references.json"), "not JSON").unwrap();
    for variant in ["jev-menu", "sol-menu"] {
        sol::run_cases(tmp.path(), &["--all".to_owned()], variant, |paths| {
            assert_eq!(paths, [case.join("01.jpg")]);
            Ok(json!({"fields":{"Zustand":"Gut"}}))
        })
        .unwrap();
        assert!(tmp.path().join(variant).join("predictions.json").is_file());
    }
}

fn fixture() -> tempfile::TempDir {
    let tmp = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp")).unwrap();
    let source = tmp.path().join("export/private-slug");
    fs::create_dir_all(source.join("bilder")).unwrap();
    image::RgbImage::new(300, 300)
        .save(source.join("bilder/01.jpeg"))
        .unwrap();
    fs::write(source.join("inserat.json"),json!({
        "Titel":"Private title","Beschreibung":"Never expose this", "Preis":"15,00 €", "Status":"Aktiv",
        "Kategorie":["Damen","Schuhe","Stiefel","Example Stiefel"],
        "Attribute":{"Marke":"Example","Größe":"39","Zustand":"Gut","Farbe":"Blau, Rot","Material":"Leder"},
        "Bilder":[{"Datei":"bilder/01.jpeg","Quelle":"private"}]
    }).to_string()).unwrap();
    tmp
}

#[test]
fn isolates_inputs_and_counts_identical_photo_sets_only_once() {
    let tmp = fixture();
    let export = tmp.path().join("export");
    fs::create_dir_all(export.join("second/bilder")).unwrap();
    for name in ["bilder/01.jpeg", "inserat.json"] {
        fs::copy(
            export.join("private-slug").join(name),
            export.join("second").join(name),
        )
        .unwrap();
    }
    let dir = prepare(&export, &tmp.path().join("output")).unwrap();
    assert_eq!(fs::read_dir(dir.join("inputs")).unwrap().count(), 1);
    let photos = dir.join("inputs/case-01");
    assert_eq!(fs::read_dir(&photos).unwrap().count(), 1);
    assert!(photos.join("01.jpg").is_file());
    let data = fs::read_to_string(dir.join("references.json")).unwrap();
    assert!(!data.contains("private"));
    let refs: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        refs["case-01"]["Kategorie"],
        json!(["Damen", "Schuhe", "Stiefel"])
    );
    assert_eq!(refs["case-01"]["Farbe"], json!(["Blau", "Rot"]));
    assert!(refs["case-01"].get("Maße").is_none());
}

#[test]
fn rejects_photo_references_outside_the_listing() {
    let tmp = fixture();
    let export = tmp.path().join("export");
    let file = export.join("private-slug/inserat.json");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(
        file,
        text.replace("bilder/01.jpeg", "../private-slug/bilder/01.jpeg"),
    )
    .unwrap();
    assert!(prepare(&export, &tmp.path().join("output")).is_err());
}

#[test]
fn compares_sets_but_preserves_category_order_and_counts_missing_fields() {
    let refs = json!({"case-01":{"Kategorie":["Herren","Schuhe"],"Farbe":["Blau","Rot"],"Marke":"Example","Größe":"42","Zustand":"Gut","Material":["Leder"]}});
    let predictions = json!({"case-01":{"Kategorie":["Schuhe","Herren"],"Farbe":["rot"," Blau "],"Marke":"EXAMPLE","Größe":"","Material":["Leder","Nylon"]}});
    let report = score(&refs, &predictions).unwrap();
    assert_eq!(report["fields"]["Farbe"]["matched"], 1);
    assert_eq!(report["fields"]["Marke"]["matched"], 1);
    assert_eq!(report["fields"]["Kategorie"]["different"], 1);
    assert_eq!(report["fields"]["Material"]["different"], 1);
    assert_eq!(report["fields"]["Größe"]["missing"], 1);
    assert_eq!(report["fields"]["Zustand"]["missing"], 1);
    assert!(score(&refs, &json!({"other":{}})).is_err());
}
