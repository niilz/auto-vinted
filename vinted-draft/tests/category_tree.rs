use image::{Rgb, RgbImage};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use typesafe::{Client, RetryPolicy};
use vinted_draft::bridge::DomSnapshot;
use vinted_draft::category_tree::{
    CategoryBridge, CategoryChooser, CategoryOption, CategoryTreeConfig, ChoicePick,
    JevCategoryChooser, extract_category_options, select_category_tree,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn snap(buttons: Value, fields: Value, open_options: Value, overlays: Value) -> DomSnapshot {
    serde_json::from_value(json!({
        "url": "https://www.vinted.de/items/new",
        "title": "Artikel verkaufen | Vinted",
        "captured_at": "2026-12-09T08:05:00Z",
        "buttons": buttons,
        "fields": fields,
        "open_options": open_options,
        "overlays": overlays,
    }))
    .unwrap()
}

struct FakeBridge {
    states: VecDeque<DomSnapshot>,
    clicks: Vec<String>,
}

impl FakeBridge {
    fn new(states: Vec<DomSnapshot>) -> Self {
        Self {
            states: states.into(),
            clicks: Vec::new(),
        }
    }
}

impl CategoryBridge for FakeBridge {
    fn inspect(&mut self, _note: &str) -> Result<DomSnapshot, Error> {
        self.states
            .pop_front()
            .ok_or_else(|| "Keine weiteren FakeBridge-Snapshots".into())
    }

    fn click_id(&mut self, target_id: &str) -> Result<DomSnapshot, Error> {
        self.clicks.push(target_id.to_owned());
        self.states
            .front()
            .cloned()
            .ok_or_else(|| "Kein Snapshot nach Klick".into())
    }
}

struct FakeChooser {
    picks: VecDeque<Option<ChoicePick>>,
    calls: Vec<(Vec<String>, Vec<String>)>,
}

impl CategoryChooser for FakeChooser {
    fn choose(
        &mut self,
        path_so_far: &[String],
        options: &[CategoryOption],
    ) -> Result<Option<ChoicePick>, Error> {
        self.calls.push((
            path_so_far.to_vec(),
            options.iter().map(|o| o.label.clone()).collect(),
        ));
        Ok(self.picks.pop_front().flatten())
    }
}

#[test]
fn extracts_catalog_buttons_and_radios_while_ignoring_back_navigation_entries() {
    let dom = snap(
        json!([
            {"id": "catalog-2050", "label": "Kleidung"},
            {"id": "catalog-1231", "label": "Schuhe"},
            {"id": "other-btn", "label": "Herren"}
        ]),
        json!([]),
        json!([
            {"text": "Kleidung"},
            {"text": "Schuhe"},
            {"text": "Herren"}
        ]),
        json!([{"text": "Herren Kleidung Schuhe"}]),
    );
    let opts = extract_category_options(&dom).unwrap();
    let labels: Vec<_> = opts
        .iter()
        .map(|o| (o.id.as_str(), o.label.as_str(), o.is_leaf))
        .collect();
    assert_eq!(
        labels,
        vec![
            ("catalog-2050", "Kleidung", false),
            ("catalog-1231", "Schuhe", false)
        ]
    );
}

#[test]
fn selects_fixed_herren_without_jev_then_traverses_dynamic_levels_to_confirmed_leaf() {
    let closed_initial = snap(
        json!([{"data_testid": "catalog-select-dropdown-input", "label": "Wähle eine Kategorie"}]),
        json!([]),
        json!([]),
        json!([]),
    );
    let level_0_root = snap(
        json!([
            {"id": "catalog-1904", "label": "Damen"},
            {"id": "catalog-5", "label": "Herren"}
        ]),
        json!([]),
        json!([{"text": "Damen"}, {"text": "Herren"}]),
        json!([{"text": "Damen Herren"}]),
    );
    let level_1_herren = snap(
        json!([
            {"id": "catalog-2050", "label": "Kleidung"},
            {"id": "catalog-1231", "label": "Schuhe"}
        ]),
        json!([]),
        json!([{"text": "Kleidung"}, {"text": "Schuhe"}, {"text": "Herren"}]),
        json!([{"text": "Herren Kleidung Schuhe"}]),
    );
    let level_2_leaf = snap(
        json!([]),
        json!([
            {"role": "radio", "id": "catalog-1806", "label": "Einfarbige T-Shirts"},
            {"role": "radio", "id": "catalog-1810", "label": "Langärmelige T-Shirts"}
        ]),
        json!([
            {"text": "Einfarbige T-Shirts"},
            {"text": "Langärmelige T-Shirts"},
            {"text": "T-Shirts"}
        ]),
        json!([{"text": "T-Shirts Einfarbige T-Shirts Langärmelige T-Shirts"}]),
    );
    let confirmed_final = snap(
        json!([{"data_testid": "catalog-select-dropdown-input", "label": "Langärmelige T-Shirts"}]),
        json!([]),
        json!([]),
        json!([]),
    );

    let mut bridge = FakeBridge::new(vec![
        closed_initial,
        level_0_root,
        level_1_herren,
        level_2_leaf,
        confirmed_final,
    ]);
    let mut chooser = FakeChooser {
        picks: VecDeque::from([
            Some(ChoicePick {
                label: "Kleidung".into(),
                fits_probability: 0.98,
                choice_probability: 0.96,
            }),
            Some(ChoicePick {
                label: "Langärmelige T-Shirts".into(),
                fits_probability: 0.95,
                choice_probability: 0.91,
            }),
        ]),
        calls: Vec::new(),
    };

    let report =
        select_category_tree(&mut bridge, &mut chooser, &CategoryTreeConfig::default()).unwrap();

    assert!(report.leaf_confirmed);
    assert_eq!(
        report.path,
        vec!["Herren", "Kleidung", "Langärmelige T-Shirts"]
    );
    assert_eq!(
        bridge.clicks,
        vec![
            "catalog-select-dropdown-input",
            "catalog-5",
            "catalog-2050",
            "catalog-1810"
        ]
    );
    // Jev must NOT be called for level 0 ("Herren" is deterministic).
    assert_eq!(chooser.calls.len(), 2);
    assert_eq!(chooser.calls[0].0, vec!["Herren"]);
    assert_eq!(chooser.calls[0].1, vec!["Kleidung", "Schuhe"]);
    assert_eq!(chooser.calls[1].0, vec!["Herren", "Kleidung"]);
    assert_eq!(
        chooser.calls[1].1,
        vec!["Einfarbige T-Shirts", "Langärmelige T-Shirts"]
    );
    assert_eq!(report.steps[0].source, "fixed_root");
    assert_eq!(report.steps[1].source, "jev");
    assert_eq!(report.steps[2].source, "jev");
}

#[test]
fn aborts_cleanly_on_uncertain_jev_choice_or_vinted_error_without_clicking() {
    let level_0 = snap(
        json!([{"id": "catalog-5", "label": "Herren"}]),
        json!([]),
        json!([{"text": "Herren"}]),
        json!([{"text": "Herren"}]),
    );
    let level_1 = snap(
        json!([
            {"id": "catalog-2050", "label": "Kleidung"},
            {"id": "catalog-1231", "label": "Schuhe"}
        ]),
        json!([]),
        json!([{"text": "Kleidung"}, {"text": "Schuhe"}]),
        json!([{"text": "Kleidung Schuhe"}]),
    );
    let mut bridge = FakeBridge::new(vec![level_0, level_1]);
    let mut chooser = FakeChooser {
        picks: VecDeque::from([None]),
        calls: Vec::new(),
    };

    let err = select_category_tree(&mut bridge, &mut chooser, &CategoryTreeConfig::default())
        .unwrap_err();
    assert!(err.to_string().contains("unsicher"));
    // Only fixed root "Herren" was clicked; uncertain level 1 was NOT clicked.
    assert_eq!(bridge.clicks, vec!["catalog-5"]);

    // Also abort immediately before any click if Vinted shows an error banner.
    let err_dom = snap(
        json!([{"label": "Seite neu laden"}]),
        json!([]),
        json!([{"text": "Sorry, etwas ist schiefgelaufen"}]),
        json!([]),
    );
    let mut err_bridge = FakeBridge::new(vec![err_dom]);
    let mut unused_chooser = FakeChooser {
        picks: VecDeque::new(),
        calls: Vec::new(),
    };
    let err = select_category_tree(
        &mut err_bridge,
        &mut unused_chooser,
        &CategoryTreeConfig::default(),
    )
    .unwrap_err();
    assert!(err.to_string().contains("Vinted"));
    assert!(err_bridge.clicks.is_empty());
}

#[test]
fn jev_category_chooser_bundles_noul_and_choice_and_suppresses_low_confidence() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    fs::create_dir_all(&base).unwrap();
    let dir = tempfile::Builder::new()
        .prefix("cat-tree-jev-")
        .tempdir_in(base)
        .unwrap();
    let photo = dir.path().join("overview.jpg");
    RgbImage::from_fn(400, 400, |_, _| Rgb([60, 90, 60]))
        .save(&photo)
        .unwrap();

    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let client = Client::builder()
        .base_url(format!("http://{}", server.server_addr()))
        .api_key("offline-only")
        .retry(RetryPolicy::none())
        .build_blocking()
        .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = Arc::clone(&calls);

    let handle = thread::spawn(move || {
        for step in 0..2 {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            calls_srv.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            let q = &body["questions"];
            assert_eq!(q["fits"]["type"], "noul");
            assert_eq!(q["category"]["type"], "choice");
            let fits_p = if step == 0 { 0.94 } else { 0.45 };
            let resp = json!({
                "model": "jev-1.14.0",
                "usage": {"input_tokens": 20, "output_tokens": 10},
                "answers": {
                    "fits": {"type": "noul", "noul": fits_p},
                    "category": {
                        "type": "choice",
                        "choice": "Kleidung",
                        "probabilities": {"Kleidung": 0.93, "Schuhe": 0.07},
                        "confidence": 0.93
                    }
                }
            })
            .to_string();
            let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            req.respond(tiny_http::Response::from_string(resp).with_header(header))
                .unwrap();
        }
    });

    let mut chooser = JevCategoryChooser::new(&client, &photo).unwrap();
    let opts = vec![
        CategoryOption {
            id: "catalog-2050".into(),
            label: "Kleidung".into(),
            is_leaf: false,
        },
        CategoryOption {
            id: "catalog-1231".into(),
            label: "Schuhe".into(),
            is_leaf: false,
        },
    ];

    let picked = chooser.choose(&["Herren".into()], &opts).unwrap().unwrap();
    assert_eq!(picked.label, "Kleidung");
    assert!(picked.fits_probability >= 0.9);

    // Second call returns fits=0.45 -> must return None instead of forcing a guess.
    let uncertain = chooser.choose(&["Herren".into()], &opts).unwrap();
    assert!(uncertain.is_none());

    handle.join().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn reopens_closed_category_popover_and_replays_path_after_focus_loss() {
    struct FocusLossBridge {
        states: VecDeque<DomSnapshot>,
        clicks: Vec<String>,
        fail_once_target: Option<String>,
    }

    impl CategoryBridge for FocusLossBridge {
        fn inspect(&mut self, _note: &str) -> Result<DomSnapshot, Error> {
            self.states
                .pop_front()
                .ok_or_else(|| "Keine weiteren Snapshots".into())
        }

        fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
            self.clicks.push(target.to_owned());
            if self.fail_once_target.as_deref() == Some(target) {
                self.fail_once_target = None;
                return Err(format!("Klick-Ziel nicht gefunden: {target}").into());
            }
            self.states
                .front()
                .cloned()
                .ok_or_else(|| "Kein Snapshot nach Klick".into())
        }
    }

    let closed = snap(
        json!([{"data_testid": "catalog-select-dropdown-input", "label": "Kategorie wählen"}]),
        json!([]),
        json!([]),
        json!([]),
    );
    let level_0 = snap(
        json!([{"id": "catalog-5", "label": "Herren"}]),
        json!([]),
        json!([{"text": "Herren"}]),
        json!([{"text": "Herren"}]),
    );
    let level_1 = snap(
        json!([]),
        json!([{"role": "radio", "id": "catalog-77", "label": "T-Shirts"}]),
        json!([{"text": "T-Shirts"}]),
        json!([{"text": "T-Shirts"}]),
    );
    let selected = snap(
        json!([{"data_testid": "catalog-select-dropdown-input", "label": "T-Shirts"}]),
        json!([]),
        json!([]),
        json!([]),
    );

    let mut bridge = FocusLossBridge {
        states: VecDeque::from([
            level_0, level_1, closed, // inspect after failed click sees closed popover
            selected,
        ]),
        clicks: Vec::new(),
        fail_once_target: Some("catalog-77".into()),
    };
    let mut chooser = FakeChooser {
        picks: VecDeque::from([Some(ChoicePick {
            label: "T-Shirts".into(),
            fits_probability: 0.9,
            choice_probability: 0.95,
        })]),
        calls: Vec::new(),
    };

    let report =
        select_category_tree(&mut bridge, &mut chooser, &CategoryTreeConfig::default()).unwrap();
    assert!(report.leaf_confirmed);
    assert_eq!(report.path, vec!["Herren", "T-Shirts"]);
    assert_eq!(
        bridge.clicks,
        vec![
            "catalog-5",
            "catalog-77", // fails due to focus loss
            "catalog-select-dropdown-input",
            "catalog-5",  // replayed path
            "catalog-77", // retried click succeeds
        ]
    );
}
