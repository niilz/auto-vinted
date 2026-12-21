use super::*;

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
