use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
};
use vinted_draft::attributes::{ConditionChooser, ConditionPick, DomOption};
use vinted_draft::bridge::DomSnapshot;
use vinted_draft::labels::{BrandSizeReport, LabelMatch};
use vinted_draft::workflow::{
    DraftWorkflowRequest, GridExportContext, JevPackageSizeChooser, LabelResolver,
    PackageSizeChooser, PackageSizeOption, PackageSizePick, WorkflowBridge, WorkflowHooks,
    extract_package_sizes, extract_uploaded_photo_count, run_draft_workflow,
    select_package_size_on_bridge, upload_photos_to_bridge,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

struct FakeWorkflowBridge {
    states: VecDeque<DomSnapshot>,
    actions: Vec<String>,
}

impl FakeWorkflowBridge {
    fn new(states: Vec<DomSnapshot>) -> Self {
        Self {
            states: states.into(),
            actions: Vec::new(),
        }
    }
}

impl WorkflowBridge for FakeWorkflowBridge {
    fn inspect(&mut self, _note: &str) -> Result<DomSnapshot, Error> {
        self.states
            .pop_front()
            .ok_or_else(|| "Keine weiteren FakeWorkflowBridge-Snapshots".into())
    }

    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        self.actions.push(format!("click:{target}"));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Klick".into())
    }

    fn set_text(&mut self, target: &str, value: &str) -> Result<DomSnapshot, Error> {
        self.actions.push(format!("text:{target}={value}"));
        if target == "price-input--input" {
            return Err("Preis nicht bestätigt".into());
        }
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Texteingabe".into())
    }

    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        self.actions.push(format!("key:{key}"));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Taste".into())
    }

    fn attach_photo(&mut self, path: &Path) -> Result<DomSnapshot, Error> {
        self.actions.push(format!(
            "photo:{}",
            path.file_name().unwrap().to_string_lossy()
        ));
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Foto-Upload".into())
    }
}

fn snap_with_buttons(url: &str, buttons: Value) -> DomSnapshot {
    serde_json::from_value(json!({
        "url": url,
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-09T11:00:00Z",
        "buttons": buttons,
        "fields": [],
        "overlays": [],
    }))
    .unwrap()
}

#[test]
fn extracts_uploaded_photo_count_and_package_size_cells_from_live_dom() {
    let dom = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([
            {"data_testid": "media-select-grid-delete-button-0", "label": "Ausgewähltes Foto entfernen"},
            {"data_testid": "media-select-grid-delete-button-1", "label": "Ausgewähltes Foto entfernen"},
            {"data_testid": "2-package-size--cell", "id": "package-size-2", "label": "MittelFür Artikel, die in einen Schuhkarton passen."},
            {"data_testid": "3-package-size--cell", "id": "package-size-3", "label": "GroßFür Artikel, die in einen Umzugskarton passen."}
        ]),
    );

    assert_eq!(extract_uploaded_photo_count(&dom), 2);
    let pkgs = extract_package_sizes(&dom);
    assert_eq!(pkgs.len(), 2);
    assert_eq!(pkgs[0].target_id, "2-package-size--cell");
    assert_eq!(pkgs[0].label, "Mittel");
    assert_eq!(pkgs[1].target_id, "3-package-size--cell");
    assert_eq!(pkgs[1].label, "Groß");
}

#[test]
fn upload_photos_verifies_thumbnail_count_increments_and_fails_if_missing() {
    let empty = snap_with_buttons("https://www.vinted.de/items/new", json!([]));
    let one = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([{"data_testid": "media-select-grid-delete-button-0", "label": "Entfernen"}]),
    );
    let two = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([
            {"data_testid": "media-select-grid-delete-button-0", "label": "Entfernen"},
            {"data_testid": "media-select-grid-delete-button-1", "label": "Entfernen"}
        ]),
    );

    let mut bridge = FakeWorkflowBridge::new(vec![empty, one.clone(), two]);
    let count = upload_photos_to_bridge(
        &mut bridge,
        &[PathBuf::from("a.jpg"), PathBuf::from("b.jpg")],
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(bridge.actions, vec!["photo:a.jpg", "photo:b.jpg"]);

    // A retry must not append another copy of an existing listing.
    let mut existing = FakeWorkflowBridge::new(vec![one]);
    let err = upload_photos_to_bridge(&mut existing, &[PathBuf::from("bad.jpg")]).unwrap_err();
    assert!(err.to_string().contains("nicht leer"));
    assert!(existing.actions.is_empty());
}

#[test]
fn rejects_occupied_fields_wrong_pages_and_unexpected_thumbnail_changes() {
    let mut filled = snap_with_buttons("https://www.vinted.de/items/new", json!([]));
    filled
        .fields
        .push(json!({"data_testid":"title--input","value":"Bestehender Artikel"}));
    let mut existing_brand = filled.clone();
    existing_brand.fields =
        vec![json!({"data_testid":"brand-select-dropdown-input","value":"Zara"})];
    for dom in [
        existing_brand,
        filled,
        snap_with_buttons("https://www.vinted.de/items/123", json!([])),
    ] {
        let mut bridge = FakeWorkflowBridge::new(vec![dom]);
        assert!(upload_photos_to_bridge(&mut bridge, &[PathBuf::from("other.jpg")]).is_err());
        assert!(bridge.actions.is_empty());
    }
    let mut bridge = FakeWorkflowBridge::new(vec![
        snap_with_buttons("https://www.vinted.de/items/new", json!([])),
        snap_with_buttons(
            "https://www.vinted.de/items/new",
            json!([{"data_testid":"media-select-grid-delete-button-0"},{"data_testid":"media-select-grid-delete-button-1"}]),
        ),
    ]);
    assert!(upload_photos_to_bridge(&mut bridge, &[PathBuf::from("other.jpg")]).is_err());
}

#[test]
fn rejected_price_does_not_block_independent_steps_but_navigation_does() {
    type NoMatFn = fn(
        &[vinted_draft::materials::MaterialOption],
    ) -> Result<vinted_draft::materials::MaterialAnalysis, Error>;
    let dom = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([{"data_testid":"2-package-size--cell","label":"MittelFür Artikel"}]),
    );
    for navigated in [true, false] {
        let mut recovery = dom.clone();
        if navigated {
            recovery.url = "https://www.vinted.de/member/123".into();
        }
        let mut after = dom.clone();
        after.buttons[0]["selected"] = json!(true);
        let mut bridge = FakeWorkflowBridge::new(vec![dom.clone(), recovery, dom.clone(), after]);
        let report = run_draft_workflow::<NoMatFn>(
            &mut bridge,
            Default::default(),
            None,
            &DraftWorkflowRequest {
                price: Some("18,00".into()),
                package_size: Some("Mittel".into()),
                ..Default::default()
            },
        );
        if navigated {
            assert!(report.is_err());
            assert_eq!(bridge.actions.len(), 1);
            continue;
        }
        let report = report.unwrap();
        assert_eq!(
            report.steps["Preis"],
            vinted_draft::session::StepStatus::NeedsReview
        );
        assert!(report.text_fields_filled.is_empty());
        assert_eq!(report.package_size.as_deref(), Some("Mittel"));
        assert_eq!(bridge.actions.len(), 2);
    }
}

#[test]
fn size_rejection_still_allows_condition_from_the_current_menu() {
    type NoMatFn = fn(
        &[vinted_draft::materials::MaterialOption],
    ) -> Result<vinted_draft::materials::MaterialAnalysis, Error>;
    let idle = snap_with_buttons("https://www.vinted.de/items/new", json!([]));
    let mut opened = idle.clone();
    opened.fields = vec![json!({"role":"radio","id":"condition-2","label":"Sehr gut"})];
    let mut selected = idle.clone();
    selected.buttons =
        vec![json!({"data_testid":"category-condition-single-list-input","label":"Sehr gut"})];
    let mut bridge =
        FakeWorkflowBridge::new(vec![idle.clone(), idle.clone(), idle, opened, selected]);
    let result = run_draft_workflow::<NoMatFn>(
        &mut bridge,
        Default::default(),
        None,
        &DraftWorkflowRequest {
            size: Some("L".into()),
            condition: Some("Sehr gut".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        result.attributes.unwrap().condition.as_deref(),
        Some("Sehr gut")
    );
    assert_eq!(
        result.steps["Größe"],
        vinted_draft::session::StepStatus::NeedsReview
    );
}

#[test]
fn selects_package_size_without_touching_save_or_publish() {
    let before = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([
            {"data_testid": "2-package-size--cell", "label": "MittelFür Artikel, die in einen Schuhkarton passen."},
            {"data_testid": "upload-form-save-draft-button", "label": "Entwurf speichern"},
            {"data_testid": "upload-form-save-button", "label": "Hochladen"}
        ]),
    );
    let mut missing = FakeWorkflowBridge::new(vec![before.clone()]);
    let error = select_package_size_on_bridge(&mut missing, "Klein").unwrap_err();
    assert_eq!(
        error
            .downcast_ref::<vinted_draft::workflow::UnavailablePackageSize>()
            .unwrap()
            .options,
        ["Mittel"]
    );
    assert!(missing.actions.is_empty());
    let mut inert = FakeWorkflowBridge::new(vec![before.clone(), before.clone()]);
    assert!(select_package_size_on_bridge(&mut inert, "Mittel").is_err());
    let mut after_pkg = before.clone();
    after_pkg.buttons[0]["selected"] = json!(true);
    let mut already = FakeWorkflowBridge::new(vec![after_pkg.clone()]);
    assert!(select_package_size_on_bridge(&mut already, "Mittel").is_ok());
    assert!(already.actions.is_empty());
    let mut default_small = before.clone();
    default_small
        .buttons
        .push(json!({"data_testid":"1-package-size--cell","label":"Klein","selected":true}));
    let mut override_default = FakeWorkflowBridge::new(vec![default_small, after_pkg.clone()]);
    assert_eq!(
        select_package_size_on_bridge(&mut override_default, "Mittel").unwrap(),
        "Mittel"
    );
    assert_eq!(override_default.actions, ["click:2-package-size--cell"]);
    let after_draft = snap_with_buttons("https://www.vinted.de/member/12345", json!([]));

    let mut bridge = FakeWorkflowBridge::new(vec![before.clone(), after_pkg, before, after_draft]);
    let chosen = select_package_size_on_bridge(&mut bridge, "Mittel").unwrap();
    assert_eq!(chosen, "Mittel");

    assert_eq!(bridge.actions, vec!["click:2-package-size--cell"]);
    assert!(
        !bridge
            .actions
            .iter()
            .any(|a| a.contains("upload-form-save-button"))
    );
    let _unused: BTreeMap<String, f64> = BTreeMap::new();
}

#[test]
fn workflow_resolves_brand_size_labels_and_condition_automatically() {
    struct FakeLabels {
        seen_brands: Vec<String>,
        seen_sizes: Vec<String>,
    }
    impl LabelResolver for FakeLabels {
        fn resolve_labels(
            &mut self,
            brand_candidates: &[String],
            size_options: &[String],
        ) -> Result<BrandSizeReport, Error> {
            self.seen_brands = brand_candidates.to_vec();
            self.seen_sizes = size_options.to_vec();
            Ok(BrandSizeReport {
                schema_version: 1,
                provider: "fake".into(),
                model: "test".into(),
                brand: Some(LabelMatch {
                    label: "COS".into(),
                    source_photo: "label.jpg".into(),
                    label_box: [0, 0, 10, 10],
                    readable_probability: 0.96,
                    fits_probability: 0.95,
                    choice_probability: 0.98,
                }),
                size: Some(LabelMatch {
                    label: "M".into(),
                    source_photo: "neck.jpg".into(),
                    label_box: [0, 0, 10, 10],
                    readable_probability: 0.92,
                    fits_probability: 0.93,
                    choice_probability: 0.94,
                }),
                brand_crop_path: None,
                size_crop_path: None,
                warnings: Vec::new(),
            })
        }
    }

    struct FakeCond;
    impl ConditionChooser for FakeCond {
        fn choose_condition(
            &mut self,
            _options: &[DomOption],
        ) -> Result<Option<ConditionPick>, Error> {
            Ok(Some(ConditionPick {
                target_id: "condition-2".into(),
                label: "Sehr gut".into(),
                probability: 0.91,
            }))
        }
    }

    let dom = |buttons: serde_json::Value,
               fields: serde_json::Value,
               overlays: serde_json::Value|
     -> DomSnapshot {
        serde_json::from_value(json!({
            "url": "https://www.vinted.de/items/new",
            "title": "Artikel verkaufen | Vinted",
            "captured_at": "2026-12-12T16:30:00Z",
            "buttons": buttons,
            "fields": fields,
            "overlays": overlays,
        }))
        .unwrap()
    };

    let brand_open = dom(
        json!([{"data_testid": "brand-select-dropdown-input", "label": "Wähle eine Marke"}]),
        json!([{"role": "radio", "id": "brand-55", "label": "COS"}]),
        json!([{"text": "COS"}]),
    );
    let size_open = dom(
        json!([{"data_testid": "category-size-single-grid-input", "label": "Wähle eine Größe"}]),
        json!([{"role": "checkbox", "data_testid": "size-group-1-grid-option-2", "label": "M", "checked": "false"}]),
        json!([{"text": "M"}]),
    );
    let size_checked = dom(
        json!([{"data_testid": "category-size-single-grid-input", "label": "M"}]),
        json!([{"role": "checkbox", "data_testid": "size-group-1-grid-option-2", "label": "M", "checked": "true"}]),
        json!([]),
    );
    let brand_done = dom(
        json!([{"data_testid": "brand-select-dropdown-input", "label": "COS"}]),
        json!([]),
        json!([]),
    );
    let cond_open = dom(
        json!([{"data_testid": "category-condition-single-list-input", "label": "Wähle einen Zustand"}]),
        json!([{"role": "radio", "id": "condition-2", "label": "Sehr gut"}]),
        json!([{"text": "Sehr gut"}]),
    );
    let cond_done = dom(
        json!([{"data_testid": "category-condition-single-list-input", "label": "Sehr gut"}]),
        json!([]),
        json!([]),
    );
    let idle = dom(json!([]), json!([]), json!([]));

    let mut bridge = FakeWorkflowBridge::new(vec![
        brand_open.clone(), // collect brand candidates
        size_open.clone(),  // collect size options
        idle,               // apply_attributes start
        brand_open.clone(), // apply_brand open
        brand_open,         // apply_brand filtered
        brand_done,         // apply_brand selected
        size_open,          // apply_size open
        size_checked,       // apply_size selected
        cond_open.clone(),  // apply_condition open
        cond_open,          // apply_condition before click
        cond_done,          // apply_condition selected
    ]);

    let mut labels = FakeLabels {
        seen_brands: Vec::new(),
        seen_sizes: Vec::new(),
    };
    let mut cond = FakeCond;
    type NoMatFn = fn(
        &[vinted_draft::materials::MaterialOption],
    ) -> Result<vinted_draft::materials::MaterialAnalysis, Error>;

    let report = run_draft_workflow::<NoMatFn>(
        &mut bridge,
        WorkflowHooks {
            label_resolver: Some(&mut labels),
            condition_chooser: Some(&mut cond),
            ..WorkflowHooks::default()
        },
        None,
        &DraftWorkflowRequest::default(),
    )
    .unwrap();

    assert_eq!(labels.seen_brands, vec!["COS"]);
    assert_eq!(labels.seen_sizes, vec!["M"]);
    let attr = report.attributes.unwrap();
    assert_eq!(attr.brand.as_deref(), Some("COS"));
    assert_eq!(attr.size.as_deref(), Some("M"));
    assert_eq!(attr.condition.as_deref(), Some("Sehr gut"));
}

#[test]
fn workflow_exports_rust_measurement_grids_and_guide_when_no_provider_given() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    std::fs::create_dir_all(&base).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("wf-grid-export-")
        .tempdir_in(base)
        .unwrap();
    let photo = dir.path().join("overview.jpg");
    image::RgbImage::from_fn(900, 700, |_, _| image::Rgb([70, 90, 75]))
        .save(&photo)
        .unwrap();

    let meas_dom: DomSnapshot = serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-13T15:50:00Z",
        "fields": [
            {"data_testid": "measurement-width--input", "placeholder": "Schulterweite (bspw. 20)"},
            {"data_testid": "measurement-length--input", "placeholder": "Länge (bspw. 20)"}
        ],
        "buttons": [],
        "overlays": []
    }))
    .unwrap();

    let mut bridge = FakeWorkflowBridge::new(vec![meas_dom]);
    type NoMatFn = fn(
        &[vinted_draft::materials::MaterialOption],
    ) -> Result<vinted_draft::materials::MaterialAnalysis, Error>;

    let report = run_draft_workflow::<NoMatFn>(
        &mut bridge,
        WorkflowHooks {
            grid_export: Some(GridExportContext {
                overview_photo: photo.clone(),
                analysis_path: Some(dir.path().join("analysis.json")),
                ruler_box: Some([120, 50, 780, 120]),
                grid_dir: dir.path().join("grids"),
            }),
            ..WorkflowHooks::default()
        },
        None,
        &DraftWorkflowRequest::default(),
    )
    .unwrap();

    let pending = report
        .pending_measurements
        .expect("expected pending_measurements");
    assert_eq!(pending.required_fields.len(), 2);
    assert_eq!(pending.grid_images.len(), 3);
    assert!(PathBuf::from(&pending.grid_images[0].path).is_file());
    assert!(PathBuf::from(&pending.grid_images[2].path).is_file());
}

#[test]
fn workflow_selects_package_size_via_chooser_and_jev_chooser_bundles_one_call() {
    struct FakePkgChooser;
    impl PackageSizeChooser for FakePkgChooser {
        fn choose_package_size(
            &mut self,
            options: &[PackageSizeOption],
            _info_notes: &[String],
        ) -> Result<Option<PackageSizePick>, Error> {
            assert_eq!(options.len(), 2);
            assert!(options[0].description.contains("Schuhkarton"));
            Ok(Some(PackageSizePick {
                target_id: options[0].target_id.clone(),
                label: options[0].label.clone(),
                probability: 0.91,
            }))
        }
    }

    let pkg_dom = snap_with_buttons(
        "https://www.vinted.de/items/new",
        json!([
            {
                "data_testid": "2-package-size--cell",
                "label": "Mittel", "description": "Für Artikel, die in einen Schuhkarton passen."
            },
            {
                "data_testid": "3-package-size--cell",
                "label": "GroßFür Artikel, die in einen Umzugskarton passen.Infos zu Größen und Entschädigungen"
            }
        ]),
    );
    let mut after = pkg_dom.clone();
    after.buttons[0]["selected"] = json!(true);
    let mut bridge = FakeWorkflowBridge::new(vec![pkg_dom, after.clone()]);
    let mut pkg_chooser = FakePkgChooser;
    type NoMatFn = fn(
        &[vinted_draft::materials::MaterialOption],
    ) -> Result<vinted_draft::materials::MaterialAnalysis, Error>;

    let report = run_draft_workflow::<NoMatFn>(
        &mut bridge,
        WorkflowHooks {
            package_size_chooser: Some(&mut pkg_chooser),
            ..WorkflowHooks::default()
        },
        None,
        &DraftWorkflowRequest::default(),
    )
    .unwrap();

    assert_eq!(report.package_size.as_deref(), Some("Mittel"));
    assert_eq!(bridge.actions, vec!["click:2-package-size--cell"]);

    // A verified browser default needs neither a model call nor another click.
    let mut bridge = FakeWorkflowBridge::new(vec![after]);
    let report = run_draft_workflow::<NoMatFn>(
        &mut bridge,
        WorkflowHooks {
            package_size_chooser: Some(&mut pkg_chooser),
            ..WorkflowHooks::default()
        },
        None,
        &DraftWorkflowRequest::default(),
    )
    .unwrap();
    assert_eq!(report.package_size.as_deref(), Some("Mittel"));
    assert!(bridge.actions.is_empty());

    // Verify JevPackageSizeChooser sends 1 bundled Noul+Choice request.
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    std::fs::create_dir_all(&base).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("jev-pkg-")
        .tempdir_in(base)
        .unwrap();
    let photo = dir.path().join("shirt.jpg");
    image::RgbImage::from_fn(400, 400, |_, _| image::Rgb([60, 80, 60]))
        .save(&photo)
        .unwrap();

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = typesafe::Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("offline-only")
        .retry(typesafe::RetryPolicy::none())
        .build_blocking()
        .unwrap();

    let handle = std::thread::spawn(move || {
        let mut req = server
            .recv_timeout(std::time::Duration::from_secs(8))
            .unwrap()
            .expect("missing SDK request");
        let body: serde_json::Value = serde_json::from_reader(req.as_reader()).unwrap();
        assert_eq!(body["questions"]["fits"]["type"], "noul");
        assert_eq!(body["questions"]["package_size"]["type"], "choice");
        let resp = json!({
            "model": "jev-1.14.0",
            "usage": {"input_tokens": 20, "output_tokens": 10},
            "answers": {
                "fits": {"type": "noul", "noul": 0.92},
                "package_size": {
                    "type": "choice",
                    "choice": "Mittel",
                    "probabilities": {"Mittel": 0.88, "Groß": 0.12},
                    "confidence": 0.88
                }
            }
        })
        .to_string();
        let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
        req.respond(tiny_http::Response::from_string(resp).with_header(header))
            .unwrap();
    });

    let prepared = vinted_draft::images::JevPhoto::new(&client, &photo).unwrap();
    // All four chooser roles can operate from one prepared image without reopening the file.
    std::fs::remove_file(&photo).unwrap();
    let _: vinted_draft::attributes::JevColorChooser<'_> = prepared.clone();
    let _: vinted_draft::attributes::JevConditionChooser<'_> = prepared.clone();
    let _: vinted_draft::category_tree::JevCategoryChooser<'_> = prepared.clone();
    let mut jev_pkg: JevPackageSizeChooser<'_> = prepared;
    let pick = jev_pkg
        .choose_package_size(
            &[
                PackageSizeOption {
                    target_id: "2-package-size--cell".into(),
                    label: "Mittel".into(),
                    description: "Für Artikel, die in einen Schuhkarton passen.".into(),
                },
                PackageSizeOption {
                    target_id: "3-package-size--cell".into(),
                    label: "Groß".into(),
                    description: "Für Artikel, die in einen Umzugskarton passen.".into(),
                },
            ],
            &["Mittel: bis 1 kg, Schuhkarton-Größe".into()],
        )
        .unwrap()
        .unwrap();
    handle.join().unwrap();

    assert_eq!(pick.target_id, "2-package-size--cell");
    assert_eq!(pick.label, "Mittel");
}
