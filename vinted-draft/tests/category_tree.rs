mod common;

use common::QueueBridge;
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
    CategoryChooser, CategoryOption, CategoryTreeConfig, ChoicePick, JevCategoryChooser,
    extract_category_options, select_category_tree,
};
use vinted_draft::workflow::WorkflowBridge;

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

#[test]
fn uncertain_category_compares_live_paths_before_clicking_any_leaf() {
    struct Ranked(bool);
    impl CategoryChooser for Ranked {
        fn choose(
            &mut self,
            _: &[String],
            options: &[CategoryOption],
        ) -> Result<Option<ChoicePick>, Error> {
            assert_eq!(
                options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(),
                ["Hemden > Business", "Shirts > Langarm"]
            );
            if !self.0 {
                return Ok(None);
            }
            Ok(Some(ChoicePick {
                label: "Shirts > Langarm".into(),
                fits_probability: 0.93,
                choice_probability: 0.9,
            }))
        }
        fn assess(&mut self, _: &[String], _: &[CategoryOption]) -> Result<Assessment, Error> {
            Ok(Assessment {
                pick: None,
                focus: None,
                ranked: vec!["Hemden".into(), "Shirts".into()],
            })
        }
    }
    use vinted_draft::category_tree::Assessment;
    let menu =
        |buttons: Value, fields: Value, opts: Value| snap(buttons, fields, opts, json!([{}]));
    let root = menu(
        json!([{"id":"catalog-1","label":"Herren"}]),
        json!([]),
        json!([{"text":"Herren"}]),
    );
    let branches = menu(
        json!([{"id":"catalog-2","label":"Hemden"},{"id":"catalog-3","label":"Shirts"}]),
        json!([]),
        json!([{"text":"Hemden"},{"text":"Shirts"}]),
    );
    let leaf = |id: &str, label: &str| {
        menu(
            json!([]),
            json!([{"role":"radio","id":id,"label":label}]),
            json!([{"text":label}]),
        )
    };
    let closed = snap(json!([]), json!([]), json!([]), json!([]));
    let done = snap(
        json!([{"data_testid":"catalog-select-dropdown-input","label":"Langarm"}]),
        json!([]),
        json!([]),
        json!([]),
    );
    let dir = common::test_tempdir("category-cache-");
    let cache = dir.path().join("category-cache");
    let mut cfg = CategoryTreeConfig {
        cache_dir: Some(cache.clone()),
        ..Default::default()
    };
    for cached in [false, true] {
        // With no time for another live probe, cached paths can still be compared and selected.
        if cached {
            cfg.probe_budget = Duration::ZERO;
        }
        let mut states = vec![root.clone(), branches.clone()];
        if !cached {
            states.extend([
                leaf("catalog-4", "Business"),
                closed.clone(),
                root.clone(),
                branches.clone(),
            ]);
        }
        states.extend([leaf("catalog-5", "Langarm"), done.clone()]);
        let mut bridge = QueueBridge::new(states);
        let result = select_category_tree(&mut bridge, &mut Ranked(true), &cfg).unwrap();
        assert_eq!(result.path, ["Herren", "Shirts", "Langarm"]);
        assert!(!bridge.clicks.contains(&"catalog-4".into()));
        assert_eq!(bridge.keys.len(), usize::from(!cached));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            cache.metadata().unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    use vinted_draft::category_tree::{Unresolved, select_candidate};
    let mut bridge = QueueBridge::new(vec![root.clone(), branches.clone()]);
    let err = select_category_tree(&mut bridge, &mut Ranked(false), &cfg).unwrap_err();
    let candidates = &err.downcast_ref::<Unresolved>().unwrap().0;
    assert_eq!(candidates.len(), 2);
    assert_eq!(bridge.clicks, ["catalog-1"]);
    let mut stale = QueueBridge::new(vec![
        root.clone(),
        branches.clone(),
        leaf("catalog-5", "Anderes"),
    ]);
    assert!(
        select_candidate(&mut stale, &candidates[1], || -> Result<(), Error> {
            panic!("stale route must not claim session")
        })
        .is_err()
    );
    assert!(!stale.clicks.contains(&"catalog-5".into()));
    let mut focus = QueueBridge::new(vec![
        root.clone(),
        closed,
        root.clone(),
        branches.clone(),
        leaf("catalog-5", "Langarm"),
        done.clone(),
    ]);
    select_candidate(&mut focus, &candidates[1], || Ok(())).unwrap();
    assert_eq!(focus.clicks.iter().filter(|s| *s == "catalog-5").count(), 1);
    let mut live = QueueBridge::new(vec![root, branches, leaf("catalog-5", "Langarm"), done]);
    select_candidate(&mut live, &candidates[1], || Ok(())).unwrap();
    assert_eq!(
        live.clicks,
        [
            "catalog-select-dropdown-input",
            "catalog-1",
            "catalog-3",
            "catalog-5"
        ]
    );
}

#[test]
fn strongly_confirmed_branch_keeps_its_candidates_without_probing_siblings() {
    uncertain_subcategory(0.90, None);
}

#[test]
fn backtracking_can_select_a_sibling_or_return_to_the_original_branch() {
    uncertain_subcategory(0.899, Some("Trenchcoats"));
    uncertain_subcategory(0.86, Some("Jeansjacken"));
}

#[test]
fn inconclusive_backtrack_preserves_both_routes_for_review_without_leaf_clicks() {
    uncertain_subcategory(0.85, None);
}

fn uncertain_subcategory(probability: f64, winner: Option<&str>) {
    use vinted_draft::category_tree::{Assessment, Unresolved};
    struct DeadEnd<'a>(f64, Option<&'a str>);
    fn pick(label: &str) -> ChoicePick {
        ChoicePick {
            label: label.into(),
            fits_probability: 0.91,
            choice_probability: 0.91,
        }
    }
    impl CategoryChooser for DeadEnd<'_> {
        fn assess(&mut self, path: &[String], _: &[CategoryOption]) -> Result<Assessment, Error> {
            Ok(if path.len() == 1 {
                Assessment {
                    pick: Some(ChoicePick {
                        choice_probability: self.0,
                        ..pick("Jacken")
                    }),
                    focus: None,
                    ranked: vec!["Jacken".into(), "Mäntel".into()],
                }
            } else {
                Assessment {
                    pick: None,
                    ranked: vec!["Jeansjacken".into()],
                    focus: None,
                }
            })
        }
        fn choose(
            &mut self,
            path: &[String],
            options: &[CategoryOption],
        ) -> Result<Option<ChoicePick>, Error> {
            assert_eq!(path, ["Damen"]);
            assert_eq!(
                options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(),
                ["Jacken > Jeansjacken", "Mäntel > Trenchcoats"]
            );
            let Some(winner) = self.1 else {
                return Ok(None);
            };
            Ok(Some(pick(
                &options
                    .iter()
                    .find(|o| o.label.ends_with(winner))
                    .unwrap()
                    .label,
            )))
        }
    }
    let root = snap(
        json!([{"id":"catalog-1","label":"Damen"}]),
        json!([]),
        json!([{"text":"Damen"}]),
        json!([{}]),
    );
    let menu = snap(
        json!([{"id":"catalog-2","label":"Jacken"},{"id":"catalog-3","label":"Mäntel"}]),
        json!([]),
        json!([{"text":"Jacken"},{"text":"Mäntel"}]),
        json!([{}]),
    );
    let leaf = |id: &str, label: &str| {
        snap(
            json!([]),
            json!([{"role":"radio","id":id,"label":label}]),
            json!([{"text":label}]),
            json!([{}]),
        )
    };
    let closed = snap(json!([]), json!([]), json!([]), json!([]));
    let done = snap(
        json!([{"data_testid":"catalog-select-dropdown-input","label":winner}]),
        json!([]),
        json!([]),
        json!([]),
    );
    let mut states = vec![root.clone(), menu.clone(), leaf("catalog-4", "Jeansjacken")];
    let expect_backtrack = probability < 0.90;
    if expect_backtrack {
        states.extend([
            closed.clone(),
            root.clone(),
            menu.clone(),
            leaf("catalog-5", "Trenchcoats"),
        ]);
        if winner == Some("Jeansjacken") {
            states.extend([closed, root, menu, leaf("catalog-4", "Jeansjacken")]);
        }
        states.push(done);
    }
    let mut bridge = QueueBridge::new(states);
    let report = select_category_tree(
        &mut bridge,
        &mut DeadEnd(probability, winner),
        &CategoryTreeConfig {
            root_category: "Damen".into(),
            ..Default::default()
        },
    );
    if let Some(label) = winner {
        let branch = if label == "Jeansjacken" {
            "Jacken"
        } else {
            "Mäntel"
        };
        assert_eq!(report.unwrap().path, ["Damen", branch, label]);
        assert_eq!(
            bridge
                .clicks
                .iter()
                .filter(|id| matches!(id.as_str(), "catalog-4" | "catalog-5"))
                .count(),
            1
        );
    } else {
        let error = report.unwrap_err();
        let routes = &error.downcast_ref::<Unresolved>().unwrap().0;
        assert_eq!(routes[0].last().unwrap().label, "Jeansjacken");
        if expect_backtrack {
            assert_eq!(routes.len(), 2);
            assert_eq!(routes[1].last().unwrap().label, "Trenchcoats");
            assert!(
                !bridge
                    .clicks
                    .iter()
                    .any(|id| matches!(id.as_str(), "catalog-4" | "catalog-5"))
            );
            return;
        }
        assert_eq!(routes.len(), 1);
        assert!(
            !bridge
                .clicks
                .iter()
                .any(|id| matches!(id.as_str(), "catalog-3" | "catalog-4"))
        );
        assert!(bridge.keys.is_empty());
    }
}

#[test]
fn near_threshold_leaf_checks_exact_path_without_clicking_other_branches() {
    use vinted_draft::category_tree::Assessment;
    struct Focus(f64);
    impl CategoryChooser for Focus {
        fn choose(
            &mut self,
            _: &[String],
            _: &[CategoryOption],
        ) -> Result<Option<ChoicePick>, Error> {
            panic!("no unrelated comparison")
        }
        fn assess(&mut self, _: &[String], _: &[CategoryOption]) -> Result<Assessment, Error> {
            Ok(Assessment {
                pick: None,
                ranked: vec!["T-Shirts".into(), "Hemden".into()],
                focus: Some(ChoicePick {
                    label: "T-Shirts".into(),
                    fits_probability: 0.67,
                    choice_probability: 0.97,
                }),
            })
        }
        fn confirm_path(&mut self, path: &[String]) -> Result<Option<f64>, Error> {
            assert_eq!(path, ["Herren", "T-Shirts"]);
            Ok(Some(self.0))
        }
    }
    let root = snap(
        json!([{"id":"catalog-1","label":"Herren"}]),
        json!([]),
        json!([{"text":"Herren"}]),
        json!([{}]),
    );
    let menu = snap(
        json!([]),
        json!([{"role":"radio","id":"catalog-2","label":"T-Shirts"},{"role":"radio","id":"catalog-3","label":"Hemden"}]),
        json!([{"text":"T-Shirts"},{"text":"Hemden"}]),
        json!([{}]),
    );
    let done = snap(
        json!([{"data_testid":"catalog-select-dropdown-input","label":"T-Shirts"}]),
        json!([]),
        json!([]),
        json!([]),
    );
    let mut bridge = QueueBridge::new(vec![root.clone(), menu.clone(), done]);
    let result = select_category_tree(&mut bridge, &mut Focus(0.82), &Default::default()).unwrap();
    assert_eq!(result.path, ["Herren", "T-Shirts"]);
    assert_eq!(bridge.clicks, ["catalog-1", "catalog-2"]);
    let mut bridge = QueueBridge::new(vec![root, menu]);
    let err = select_category_tree(&mut bridge, &mut Focus(0.69), &Default::default()).unwrap_err();
    assert_eq!(
        err.downcast_ref::<vinted_draft::category_tree::Unresolved>()
            .unwrap()
            .0
            .len(),
        2
    );
    assert_eq!(bridge.clicks, ["catalog-1"]);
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

    let mut bridge = QueueBridge::new(vec![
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
    let mut bridge = QueueBridge::new(vec![level_0, level_1]);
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
    let mut err_bridge = QueueBridge::new(vec![err_dom]);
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
        for step in 0..3 {
            let mut req = server
                .recv_timeout(Duration::from_secs(8))
                .unwrap()
                .expect("missing SDK request");
            calls_srv.fetch_add(1, Ordering::SeqCst);
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            let q = &body["questions"];
            assert_eq!(q["fits"]["type"], "noul");
            if step == 2 {
                assert_eq!(
                    body["state"]["category_path"],
                    "Herren > Kleidung > T-Shirts"
                );
                assert!(q["category"].is_null());
            } else {
                assert_eq!(q["category"]["type"], "choice");
            }
            let fits_p = if step == 1 { 0.67 } else { 0.94 };
            let mut resp = json!({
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
            });
            if step == 2 {
                resp["answers"].as_object_mut().unwrap().remove("category");
            }
            let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(header))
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

    // Just below the pass threshold, preserve the strong candidate as a hint only.
    let uncertain = chooser.assess(&["Herren".into()], &opts).unwrap();
    assert!(uncertain.pick.is_none());
    assert_eq!(uncertain.focus.unwrap().label, "Kleidung");
    assert_eq!(
        chooser
            .confirm_path(&["Herren".into(), "Kleidung".into(), "T-Shirts".into()])
            .unwrap(),
        Some(0.94)
    );

    handle.join().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[test]
fn reopens_closed_category_popover_and_replays_path_after_focus_loss() {
    struct FocusLossBridge {
        states: VecDeque<DomSnapshot>,
        clicks: Vec<String>,
        fail_once_target: Option<String>,
    }

    impl WorkflowBridge for FocusLossBridge {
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
