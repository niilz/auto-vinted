//! Dynamic Vinted category tree traversal combining a deterministic root
//! (default: `"Herren"`, no Jev call) with level-by-level Jev `Noul` + `Choice`
//! decisions over the actual `catalog-<digits>` controls offered by the live DOM.

use crate::analysis::MODEL;
use crate::bridge::{BridgeClient, BrowserCommand, DomSnapshot};
use crate::category::verify_category_step;
use crate::images::prepare_upload_jpeg;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path, time::Duration};
use typesafe::{Choice, Image, Noul, Questions, blocking::Client, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

pub const DEFAULT_ROOT_CATEGORY: &str = "Herren";
const DEFAULT_MAX_DEPTH: usize = 8;
const CATEGORY_TRIGGER_TESTID: &str = "catalog-select-dropdown-input";
const CONFIRMED_THRESHOLD: f64 = 0.7;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryOption {
    pub id: String,
    pub label: String,
    pub is_leaf: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChoicePick {
    pub label: String,
    pub fits_probability: f64,
    pub choice_probability: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryStepRecord {
    pub level: usize,
    pub id: String,
    pub label: String,
    pub source: String,
    pub fits_probability: Option<f64>,
    pub choice_probability: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategorySelectionReport {
    pub path: Vec<String>,
    pub steps: Vec<CategoryStepRecord>,
    pub leaf_confirmed: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CategoryTreeConfig {
    /// Deterministic top-level category (default: `"Herren"`).
    pub root_category: String,
    pub max_depth: usize,
}

impl Default for CategoryTreeConfig {
    fn default() -> Self {
        Self {
            root_category: DEFAULT_ROOT_CATEGORY.into(),
            max_depth: DEFAULT_MAX_DEPTH,
        }
    }
}

/// Minimal browser bridge interface required to walk Vinted's live category menu.
pub trait CategoryBridge {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error>;
    fn click_id(&mut self, target_id: &str) -> Result<DomSnapshot, Error>;
}

/// Decision oracle selecting one label from the currently visible Vinted options.
pub trait CategoryChooser {
    fn choose(
        &mut self,
        path_so_far: &[String],
        options: &[CategoryOption],
    ) -> Result<Option<ChoicePick>, Error>;
}

/// Live `CategoryBridge` adapter backed by `BridgeClient`.
pub struct LiveCategoryBridge<'a> {
    client: &'a BridgeClient,
    timeout: Duration,
}

impl<'a> LiveCategoryBridge<'a> {
    pub fn new(client: &'a BridgeClient, timeout: Duration) -> Self {
        Self { client, timeout }
    }
}

impl CategoryBridge for LiveCategoryBridge<'_> {
    fn inspect(&mut self, note: &str) -> Result<DomSnapshot, Error> {
        let outcome = self.client.exec(
            &BrowserCommand::InspectDom {
                note: note.to_owned(),
            },
            self.timeout,
        )?;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        outcome.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
    }

    fn click_id(&mut self, target_id: &str) -> Result<DomSnapshot, Error> {
        let outcome = self.client.exec(
            &BrowserCommand::Click {
                target: target_id.to_owned(),
                exact: true,
            },
            self.timeout,
        )?;
        if !outcome.ok {
            return Err(outcome.detail.into());
        }
        outcome.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
    }
}

/// Jev-backed `CategoryChooser` that prepares the overview photo once and sends
/// one bundled `Noul` (`fits`) + `Choice` (`category`) request per submenu level.
pub struct JevCategoryChooser<'a> {
    client: &'a Client,
    image: Image,
}

impl<'a> JevCategoryChooser<'a> {
    pub fn new(client: &'a Client, photo: &Path) -> Result<Self, Error> {
        let prepared = prepare_upload_jpeg(photo)?;
        let image = Image::from_bytes(&prepared.jpeg_bytes)?;
        Ok(Self { client, image })
    }
}

impl CategoryChooser for JevCategoryChooser<'_> {
    fn choose(
        &mut self,
        path_so_far: &[String],
        options: &[CategoryOption],
    ) -> Result<Option<ChoicePick>, Error> {
        if options.is_empty() {
            return Ok(None);
        }
        let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
        let context = if path_so_far.is_empty() {
            "top level".to_owned()
        } else {
            path_so_far.join(" > ")
        };
        let questions = Questions::new()
            .with(
                "fits",
                Noul::new(format!(
                    "Does the item in `photo` fit one of these Vinted subcategories under \"{context}\": {}?",
                    labels.join(", ")
                )),
            )
            .with(
                "category",
                Choice::from_labels(
                    format!(
                        "Which Vinted subcategory under \"{context}\" best fits the item in `photo`?"
                    ),
                    labels.iter().copied(),
                ),
            );

        let response = self
            .client
            .system_one(json!({ "photo": "img-cat-01" }), questions)
            .model(MODEL)
            .image("img-cat-01", self.image.clone())
            .retry(typesafe::RetryPolicy::none())
            .send()
            .map_err(|err| format!("Jev-Kategorie-Anfrage fehlgeschlagen: {err}"))?;

        let fits = response.noul("fits").ok_or("Antwort ohne fits")?.noul;
        let choice = response.choice("category").ok_or("Antwort ohne category")?;
        let choice_prob = choice
            .probabilities
            .get(&choice.choice)
            .copied()
            .unwrap_or(0.0);

        // Never force a selection when either the null-case Noul or the winning Choice is uncertain.
        if fits < CONFIRMED_THRESHOLD || choice_prob < CONFIRMED_THRESHOLD {
            return Ok(None);
        }
        if !labels.contains(&choice.choice.as_str()) {
            return Ok(None);
        }
        Ok(Some(ChoicePick {
            label: choice.choice.clone(),
            fits_probability: fits,
            choice_probability: choice_prob,
        }))
    }
}

fn ensure_no_vinted_error(dom: &DomSnapshot) -> Result<(), &'static str> {
    let has_reload = dom.buttons.iter().any(|b| b["label"] == "Seite neu laden");
    let has_banner = dom.open_options.iter().any(|o| {
        o["text"]
            .as_str()
            .is_some_and(|s| s.contains("Sorry, etwas ist schiefgelaufen"))
    });
    if has_reload || has_banner {
        return Err(
            "Vinted zeigt einen Fehler. Keine weitere Auswahl, kein automatisches Neuladen.",
        );
    }
    Ok(())
}

/// Extract selectable `catalog-<digits>` controls from an open Vinted category menu.
/// Back-navigation headers do not carry `catalog-<digits>` IDs and are ignored.
pub fn extract_category_options(dom: &DomSnapshot) -> Result<Vec<CategoryOption>, &'static str> {
    ensure_no_vinted_error(dom)?;
    if dom.overlays.is_empty() {
        return Err("Kein geöffnetes Kategorie-Menü im DOM sichtbar");
    }
    let visible_texts: BTreeSet<&str> = dom
        .open_options
        .iter()
        .filter_map(|o| o["text"].as_str())
        .collect();

    let mut seen_ids = BTreeSet::new();
    let mut seen_labels = BTreeSet::new();
    let mut options = Vec::new();

    let branch_iter = dom.buttons.iter().map(|b| (b, false));
    let leaf_iter = dom
        .fields
        .iter()
        .filter(|f| f["role"] == "radio")
        .map(|f| (f, true));

    for (entry, is_leaf) in branch_iter.chain(leaf_iter) {
        let Some(id) = entry["id"].as_str() else {
            continue;
        };
        let Some(suffix) = id.strip_prefix("catalog-") else {
            continue;
        };
        if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Some(label) = entry["label"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !visible_texts.contains(label) || !seen_ids.insert(id) {
            continue;
        }
        if !seen_labels.insert(label) {
            return Err("Kategorie-Control nicht eindeutig");
        }
        options.push(CategoryOption {
            id: id.to_owned(),
            label: label.to_owned(),
            is_leaf,
        });
    }

    if options.is_empty() {
        return Err("Keine auswählbaren Kategorie-Optionen im geöffneten Menü gefunden");
    }
    Ok(options)
}

fn leaf_is_selected(dom: &DomSnapshot, label: &str) -> bool {
    dom.overlays.is_empty()
        && dom
            .buttons
            .iter()
            .any(|b| b["data_testid"] == CATEGORY_TRIGGER_TESTID && b["label"] == label)
}

/// Walk Vinted's live category tree from the deterministic `root_category` down
/// to a confirmed leaf category using `chooser` for every subsequent level.
pub fn select_category_tree(
    bridge: &mut dyn CategoryBridge,
    chooser: &mut dyn CategoryChooser,
    config: &CategoryTreeConfig,
) -> Result<CategorySelectionReport, Error> {
    let mut current = bridge.inspect("category-tree-start")?;
    ensure_no_vinted_error(&current)?;

    if current.overlays.is_empty() {
        let _ = bridge.click_id(CATEGORY_TRIGGER_TESTID)?;
        current = bridge.inspect("category-tree-opened")?;
        ensure_no_vinted_error(&current)?;
    }

    let mut path = Vec::new();
    let mut steps: Vec<CategoryStepRecord> = Vec::new();

    for level in 0..config.max_depth {
        let options = extract_category_options(&current)?;

        let (chosen_opt, source, fits_p, choice_p) = if level == 0 {
            let root = options
                .iter()
                .find(|o| o.label == config.root_category)
                .ok_or_else(|| {
                    format!(
                        "Vorgegebene Startkategorie \"{}\" nicht in den Live-Optionen gefunden",
                        config.root_category
                    )
                })?;
            eprintln!("workflow: 🗂 Kategorie Ebene 0: {} (fest)", root.label);
            (root.clone(), "fixed_root".to_owned(), None, None)
        } else {
            let opt_preview: Vec<&str> = options.iter().take(6).map(|o| o.label.as_str()).collect();
            let suffix = if options.len() > 6 { ", …" } else { "" };
            let Some(pick) = chooser.choose(&path, &options)? else {
                eprintln!(
                    "workflow: 🗂 Kategorie Ebene {level}: unsicher (Optionen: {}{suffix})",
                    opt_preview.join(", ")
                );
                return Err(format!(
                    "Jev-Kategorieauswahl auf Ebene {} (unter \"{}\") ist unsicher; Abbruch ohne Klick.",
                    level,
                    path.join(" > ")
                )
                .into());
            };
            let matched = options
                .iter()
                .find(|o| o.label == pick.label)
                .ok_or_else(|| {
                    format!(
                        "Jev wählte \"{}\", aber diese Option ist im aktuellen Menü nicht vorhanden",
                        pick.label
                    )
                })?;
            eprintln!(
                "workflow: 🗂 Kategorie Ebene {level}: {} ({:.0}% | Optionen: {}{suffix})",
                matched.label,
                pick.choice_probability * 100.0,
                opt_preview.join(", ")
            );
            (
                matched.clone(),
                "jev".to_owned(),
                Some(pick.fits_probability),
                Some(pick.choice_probability),
            )
        };

        // Radix category popovers can auto-close on window focus loss while Jev
        // runs. If the click fails and the popover is indeed closed, re-open the
        // dropdown, replay already-selected levels, and retry the click once.
        if let Err(err) = bridge.click_id(&chosen_opt.id) {
            let probe = bridge.inspect("category-tree-recover")?;
            ensure_no_vinted_error(&probe)?;
            if !probe.overlays.is_empty() {
                return Err(err);
            }
            let _ = bridge.click_id(CATEGORY_TRIGGER_TESTID)?;
            for prev in &steps {
                let _ = bridge.click_id(&prev.id)?;
            }
            let _ = bridge.click_id(&chosen_opt.id)?;
        }
        let after = bridge.inspect(&format!("category-tree-level-{level}"))?;
        verify_category_step(&current, &after, &chosen_opt.label)?;

        path.push(chosen_opt.label.clone());
        steps.push(CategoryStepRecord {
            level,
            id: chosen_opt.id.clone(),
            label: chosen_opt.label.clone(),
            source,
            fits_probability: fits_p,
            choice_probability: choice_p,
        });

        if leaf_is_selected(&after, &chosen_opt.label) {
            return Ok(CategorySelectionReport {
                path,
                steps,
                leaf_confirmed: true,
                warnings: Vec::new(),
            });
        }
        current = after;
    }

    Err(format!(
        "Maximale Kategorietiefe ({}) erreicht ohne bestätigte Endkategorie (bisher: {})",
        config.max_depth,
        path.join(" > ")
    )
    .into())
}
