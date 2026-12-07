use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use vinted_draft::gui_fill::{
    ActionStatus, DraftPlan, FieldAction, GuiDriver, ScreenProber, execute_fill_plan,
    screenshot_px_to_logical,
};
use vinted_draft::gui_probe::{GuiProbeReport, LocatedTarget, ScreenStatus};

type Error = Box<dyn std::error::Error + Send + Sync>;

#[derive(Default)]
struct FakeDriver {
    logical_size: [f64; 2],
    activated: Vec<String>,
    clicks: Vec<[f64; 2]>,
    pastes: Vec<String>,
    scrolls: Vec<([f64; 2], i32)>,
    captures: usize,
}

impl GuiDriver for FakeDriver {
    fn activate_app(&mut self, app_name: &str) -> Result<(), Error> {
        self.activated.push(app_name.to_owned());
        Ok(())
    }
    fn logical_screen_size(&self) -> Result<[f64; 2], Error> {
        Ok(self.logical_size)
    }
    fn capture_screen(&mut self, output: &Path) -> Result<(), Error> {
        self.captures += 1;
        std::fs::write(output, b"fake-png")?;
        Ok(())
    }
    fn click(&mut self, logical_point: [f64; 2]) -> Result<(), Error> {
        self.clicks.push(logical_point);
        Ok(())
    }
    fn paste_text(&mut self, text: &str) -> Result<(), Error> {
        self.pastes.push(text.to_owned());
        Ok(())
    }
    fn scroll_down(&mut self, at_logical_point: [f64; 2], lines: i32) -> Result<(), Error> {
        self.scrolls.push((at_logical_point, lines));
        Ok(())
    }
}

struct FakeProber {
    screens: Vec<(ScreenStatus, HashMap<String, [u32; 2]>)>,
    image_size: [u32; 2],
    calls: usize,
}

impl ScreenProber for FakeProber {
    fn probe(&mut self, _screenshot: &Path, targets: &[String]) -> Result<GuiProbeReport, Error> {
        let idx = self.calls.min(self.screens.len() - 1);
        self.calls += 1;
        let (status, visible) = &self.screens[idx];

        let located = targets
            .iter()
            .map(|label| match (*status, visible.get(label)) {
                (ScreenStatus::FormReady, Some(&center)) => LocatedTarget {
                    label: label.clone(),
                    present_probability: 0.95,
                    bbox: Some([
                        center[0].saturating_sub(50),
                        center[1].saturating_sub(20),
                        center[0] + 50,
                        center[1] + 20,
                    ]),
                    center: Some(center),
                    warning: None,
                },
                (ScreenStatus::FormReady, None) => LocatedTarget {
                    label: label.clone(),
                    present_probability: 0.05,
                    bbox: None,
                    center: None,
                    warning: Some("target_not_detected".into()),
                },
                (_, _) => LocatedTarget {
                    label: label.clone(),
                    present_probability: 0.0,
                    bbox: None,
                    center: None,
                    warning: Some("blocked".into()),
                },
            })
            .collect();

        Ok(GuiProbeReport {
            schema_version: 1,
            provider: "fake".into(),
            model: "fake".into(),
            image_size: self.image_size,
            status: *status,
            form_probability: if *status == ScreenStatus::FormReady {
                0.96
            } else {
                0.05
            },
            challenge_probability: if *status == ScreenStatus::ChallengeBlocked {
                0.92
            } else {
                0.02
            },
            login_probability: 0.02,
            targets: located,
            warnings: Vec::new(),
        })
    }
}

fn temp_work_dir(prefix: &str) -> tempfile::TempDir {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(base)
        .unwrap()
}

#[test]
fn retina_coordinate_conversion_maps_physical_pixels_to_logical_points() {
    let p2x = screenshot_px_to_logical([1000, 600], [2880, 1800], [1440.0, 900.0]).unwrap();
    assert_eq!(p2x, [500.0, 300.0]);

    let p1x = screenshot_px_to_logical([1000, 600], [1920, 1080], [1920.0, 1080.0]).unwrap();
    assert_eq!(p1x, [1000.0, 600.0]);

    assert!(screenshot_px_to_logical([100, 100], [0, 1000], [1440.0, 900.0]).is_err());
    assert!(screenshot_px_to_logical([100, 100], [1000, 1000], [0.0, 900.0]).is_err());
}

#[test]
fn fills_visible_fields_in_one_batch_then_scrolls_for_offscreen_fields() {
    let dir = temp_work_dir("gui-fill-scroll-");
    let mut driver = FakeDriver {
        logical_size: [1440.0, 900.0],
        ..Default::default()
    };
    let mut prober = FakeProber {
        image_size: [2880, 1800],
        calls: 0,
        screens: vec![
            (
                ScreenStatus::FormReady,
                HashMap::from([
                    ("Titel".into(), [1000, 800]),
                    ("Beschreibung".into(), [1000, 1200]),
                ]),
            ),
            (
                ScreenStatus::FormReady,
                HashMap::from([
                    ("Kategorie".into(), [1000, 600]),
                    ("Preis".into(), [1000, 1400]),
                ]),
            ),
        ],
    };

    let plan = DraftPlan {
        browser: Some("Firefox".into()),
        max_scrolls: Some(4),
        actions: vec![
            FieldAction::Text {
                label: "Titel".into(),
                value: "COS Longsleeve Olivgrün".into(),
            },
            FieldAction::Text {
                label: "Beschreibung".into(),
                value: "Brustweite ca. 50 cm\nLänge ca. 69 cm".into(),
            },
            FieldAction::LocateOnly {
                label: "Kategorie".into(),
            },
            FieldAction::Text {
                label: "Preis".into(),
                value: "25".into(),
            },
        ],
    };

    let report = execute_fill_plan(&mut driver, &mut prober, &plan, dir.path(), false).unwrap();

    assert!(report.completed);
    assert!(report.aborted_reason.is_none());
    assert_eq!(report.total_probes, 2);
    assert_eq!(report.total_scrolls, 1);
    assert_eq!(driver.activated, vec!["Firefox"]);
    assert_eq!(
        driver.clicks,
        vec![[500.0, 400.0], [500.0, 600.0], [500.0, 700.0]]
    );
    assert_eq!(
        driver.pastes,
        vec![
            "COS Longsleeve Olivgrün",
            "Brustweite ca. 50 cm\nLänge ca. 69 cm",
            "25"
        ]
    );
    assert_eq!(driver.scrolls.len(), 1);
    assert_eq!(report.results[2].status, ActionStatus::Located);
}

#[test]
fn challenge_or_login_aborts_immediately_without_clicking_or_scrolling() {
    let dir = temp_work_dir("gui-fill-challenge-");
    let mut driver = FakeDriver {
        logical_size: [1440.0, 900.0],
        ..Default::default()
    };
    let mut prober = FakeProber {
        image_size: [2880, 1800],
        calls: 0,
        screens: vec![(ScreenStatus::ChallengeBlocked, HashMap::new())],
    };

    let plan = DraftPlan {
        browser: Some("Firefox".into()),
        max_scrolls: Some(3),
        actions: vec![FieldAction::Text {
            label: "Titel".into(),
            value: "Test".into(),
        }],
    };

    let report = execute_fill_plan(&mut driver, &mut prober, &plan, dir.path(), false).unwrap();
    assert!(!report.completed);
    assert_eq!(report.aborted_reason.as_deref(), Some("challenge_blocked"));
    assert!(driver.clicks.is_empty());
    assert!(driver.pastes.is_empty());
    assert!(driver.scrolls.is_empty());
    assert_eq!(report.results[0].status, ActionStatus::Blocked);
}

#[test]
fn stops_cleanly_at_max_scrolls_when_field_never_appears() {
    let dir = temp_work_dir("gui-fill-maxscroll-");
    let mut driver = FakeDriver {
        logical_size: [1440.0, 900.0],
        ..Default::default()
    };
    let mut prober = FakeProber {
        image_size: [2880, 1800],
        calls: 0,
        screens: vec![(ScreenStatus::FormReady, HashMap::new())],
    };

    let plan = DraftPlan {
        browser: None,
        max_scrolls: Some(2),
        actions: vec![FieldAction::Text {
            label: "Geheimfeld".into(),
            value: "x".into(),
        }],
    };

    let report = execute_fill_plan(&mut driver, &mut prober, &plan, dir.path(), false).unwrap();
    assert!(!report.completed);
    assert_eq!(report.total_scrolls, 2);
    assert_eq!(report.total_probes, 3);
    assert_eq!(driver.scrolls.len(), 2);
    assert_eq!(report.results[0].status, ActionStatus::NotFoundAfterScroll);
}

#[test]
fn dry_run_scrolls_and_locates_without_clicking_or_pasting() {
    let dir = temp_work_dir("gui-fill-dryrun-");
    let mut driver = FakeDriver {
        logical_size: [1440.0, 900.0],
        ..Default::default()
    };
    let mut prober = FakeProber {
        image_size: [2880, 1800],
        calls: 0,
        screens: vec![
            (
                ScreenStatus::FormReady,
                HashMap::from([("Titel".into(), [1000, 800])]),
            ),
            (
                ScreenStatus::FormReady,
                HashMap::from([("Preis".into(), [1000, 1400])]),
            ),
        ],
    };

    let plan = DraftPlan {
        browser: Some("Firefox".into()),
        max_scrolls: Some(3),
        actions: vec![
            FieldAction::Text {
                label: "Titel".into(),
                value: "COS Longsleeve".into(),
            },
            FieldAction::Text {
                label: "Preis".into(),
                value: "25".into(),
            },
        ],
    };

    let report = execute_fill_plan(&mut driver, &mut prober, &plan, dir.path(), true).unwrap();
    assert!(report.completed);
    assert!(driver.clicks.is_empty());
    assert!(driver.pastes.is_empty());
    assert_eq!(driver.scrolls.len(), 1);
    assert_eq!(report.results[0].status, ActionStatus::Located);
    assert_eq!(report.results[1].status, ActionStatus::Located);
}
