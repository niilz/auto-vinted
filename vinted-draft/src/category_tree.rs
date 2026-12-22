//! Dynamic Vinted category tree traversal combining a deterministic root
//! (default: `"Herren"`, no Jev call) with level-by-level Jev `Noul` + `Choice`
//! decisions over the actual `catalog-<digits>` controls offered by the live DOM.

use crate::analysis::MODEL;
use crate::bridge::DomSnapshot;
use crate::category::verify_category_step;
use crate::usage::SendOnce;
use crate::workflow::WorkflowBridge;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use typesafe::{Choice, Noul, Questions, json};

type Error = Box<dyn std::error::Error + Send + Sync>;

mod search;
pub use search::{Unresolved, select_candidate};

pub const DEFAULT_ROOT_CATEGORY: &str = "Herren";
const DEFAULT_MAX_DEPTH: usize = 8;
const CATEGORY_TRIGGER_TESTID: &str = "catalog-select-dropdown-input";
const CONFIRMED_THRESHOLD: f64 = 0.7;
// Routing only: a strong preference never replaces the independent fit check.
const STRONG_PREFERENCE: f64 = 0.90;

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
    pub cache_dir: Option<std::path::PathBuf>,
    /// Limit starting new browser probes, not evaluating already observed paths.
    pub probe_budget: std::time::Duration,
}

impl Default for CategoryTreeConfig {
    fn default() -> Self {
        Self {
            root_category: DEFAULT_ROOT_CATEGORY.into(),
            max_depth: DEFAULT_MAX_DEPTH,
            cache_dir: None,
            probe_budget: std::time::Duration::from_secs(5),
        }
    }
}

pub struct Assessment {
    pub pick: Option<ChoicePick>,
    pub ranked: Vec<String>,
    /// A near miss worth checking more specifically, not permission to click.
    pub focus: Option<ChoicePick>,
}

/// Decision oracle selecting one label from the currently visible Vinted options.
pub trait CategoryChooser {
    fn assess(&mut self, path: &[String], options: &[CategoryOption]) -> Result<Assessment, Error> {
        Ok(Assessment {
            pick: self.choose(path, options)?,
            ranked: vec![],
            focus: None,
        })
    }
    fn confirm_path(&mut self, _path: &[String]) -> Result<Option<f64>, Error> {
        Ok(None)
    }
    fn choose(
        &mut self,
        path_so_far: &[String],
        options: &[CategoryOption],
    ) -> Result<Option<ChoicePick>, Error>;
}

/// Jev-backed `CategoryChooser` that prepares the overview photo once and sends
/// one bundled `Noul` (`fits`) + `Choice` (`category`) request per submenu level.
pub use crate::images::JevPhoto as JevCategoryChooser;

impl CategoryChooser for JevCategoryChooser<'_> {
    fn confirm_path(&mut self, path: &[String]) -> Result<Option<f64>, Error> {
        let question = Noul::new(
            "Is the main garment in `photo` appropriately classified under the exact Vinted taxonomy path in `category_path`? Judge the garment type itself, regardless of packaging, fabric or condition.",
        );
        let response = self
            .client
            .system_one(
                json!({"photo":"img-cat-01","category_path":path.join(" > ")}),
                Questions::new().with("fits", question),
            )
            .model(MODEL)
            .image("img-cat-01", self.asset())
            .send_once("category_path")?;
        Ok(Some(response.noul("fits").ok_or("Antwort ohne fits")?.noul))
    }
    fn choose(
        &mut self,
        path_so_far: &[String],
        options: &[CategoryOption],
    ) -> Result<Option<ChoicePick>, Error> {
        Ok(self.assess(path_so_far, options)?.pick)
    }
    fn assess(
        &mut self,
        path_so_far: &[String],
        options: &[CategoryOption],
    ) -> Result<Assessment, Error> {
        if options.is_empty() {
            return Ok(Assessment {
                pick: None,
                ranked: vec![],
                focus: None,
            });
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
            .image("img-cat-01", self.asset())
            .send_once("category")?;

        let fits = response.noul("fits").ok_or("Antwort ohne fits")?.noul;
        let choice = response.choice("category").ok_or("Antwort ohne category")?;
        let choice_prob = choice
            .probabilities
            .get(&choice.choice)
            .copied()
            .unwrap_or(0.0);

        // Never force a selection when either the null-case Noul or the winning Choice is uncertain.
        let mut ranked: Vec<_> = options.iter().map(|o| o.label.clone()).collect();
        let probability = |key: &String| choice.probabilities.get(key).copied().unwrap_or_default();
        ranked.sort_by(|a, b| probability(b).total_cmp(&probability(a)));
        let pick = (fits >= CONFIRMED_THRESHOLD
            && choice_prob >= CONFIRMED_THRESHOLD
            && labels.contains(&choice.choice.as_str()))
        .then(|| ChoicePick {
            label: choice.choice.clone(),
            fits_probability: fits,
            choice_probability: choice_prob,
        });
        eprintln!(
            "{}",
            json!({"event":"category.decision","fits":fits,"confidence":choice_prob,"confirmed":pick.is_some()})
        );
        // Route only strong, near-threshold disagreements to a focused check.
        // These routing bounds never authorize the final selection.
        let focus = (pick.is_none()
            && (0.60..CONFIRMED_THRESHOLD).contains(&fits)
            && choice_prob >= STRONG_PREFERENCE
            && labels.contains(&choice.choice.as_str()))
        .then(|| ChoicePick {
            label: choice.choice.clone(),
            fits_probability: fits,
            choice_probability: choice_prob,
        });
        Ok(Assessment {
            pick,
            ranked,
            focus,
        })
    }
}

/// Extract selectable `catalog-<digits>` controls from an open Vinted category menu.
/// Back-navigation headers do not carry `catalog-<digits>` IDs and are ignored.
pub fn extract_category_options(dom: &DomSnapshot) -> Result<Vec<CategoryOption>, &'static str> {
    dom.ensure_no_vinted_error()?;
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
    bridge: &mut dyn WorkflowBridge,
    chooser: &mut dyn CategoryChooser,
    config: &CategoryTreeConfig,
) -> Result<CategorySelectionReport, Error> {
    let mut current = bridge.inspect("category-tree-start")?;
    current.ensure_no_vinted_error()?;

    if current.overlays.is_empty() {
        let _ = bridge.click_id(CATEGORY_TRIGGER_TESTID)?;
        current = bridge.inspect("category-tree-opened")?;
        current.ensure_no_vinted_error()?;
    }

    let mut path = Vec::new();
    let mut steps: Vec<CategoryStepRecord> = Vec::new();

    let mut previous = None;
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
            let Assessment {
                mut pick,
                ranked,
                focus,
            } = chooser.assess(&path, &options)?;
            let mut source = "jev";
            if pick.is_none()
                && let Some(candidate) = &focus
                && options
                    .iter()
                    .any(|o| o.is_leaf && o.label == candidate.label)
            {
                // A leaf has no children. Resolve the specific disagreement before
                // spending browser roundtrips on unrelated branches.
                let mut exact_path = path.clone();
                exact_path.push(candidate.label.clone());
                let fits = chooser.confirm_path(&exact_path)?;
                eprintln!(
                    "{}",
                    json!({"event":"category.search","reason":"focused_leaf"})
                );
                if let Some(fits) = fits {
                    let confirmed = fits >= CONFIRMED_THRESHOLD
                        && candidate.choice_probability >= CONFIRMED_THRESHOLD;
                    eprintln!(
                        "{}",
                        json!({"event":"category.decision","fits":fits,"confidence":candidate.choice_probability,"confirmed":confirmed})
                    );
                    if confirmed {
                        pick = Some(ChoicePick {
                            fits_probability: fits,
                            ..candidate.clone()
                        });
                        source = "jev_focused_path";
                    }
                }
            }
            let Some(pick) = pick else {
                eprintln!(
                    "workflow: 🗂 Kategorie Ebene {level}: unsicher (Optionen: {}{suffix})",
                    opt_preview.join(", ")
                );
                if !ranked.is_empty() {
                    return search::recover(
                        bridge,
                        chooser,
                        config,
                        steps,
                        search::Menu {
                            options,
                            ranked,
                            focus: focus.map(|p| p.label),
                        },
                        previous,
                    );
                }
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
            previous = Some(search::Menu {
                options: options.clone(),
                ranked,
                focus: None,
            });
            (
                matched.clone(),
                source.to_owned(),
                Some(pick.fits_probability),
                Some(pick.choice_probability),
            )
        };

        // Radix category popovers can auto-close on window focus loss while Jev
        // runs. If the click fails and the popover is indeed closed, re-open the
        // dropdown, replay already-selected levels, and retry the click once.
        if let Err(err) = bridge.click_id(&chosen_opt.id) {
            let probe = bridge.inspect("category-tree-recover")?;
            probe.ensure_no_vinted_error()?;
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
