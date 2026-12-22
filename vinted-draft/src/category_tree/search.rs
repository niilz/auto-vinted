//! Explore branches only. Cached menu contents can inform Jev, never authorize a click.
use super::*;
use std::time::{Duration, Instant};

pub(super) struct Menu {
    pub options: Vec<CategoryOption>,
    pub ranked: Vec<String>,
    pub focus: Option<String>,
}

type Route = Vec<CategoryOption>;

struct Explorer<'a> {
    bridge: &'a mut dyn WorkflowBridge,
    config: &'a CategoryTreeConfig,
    position: Route,
    visible: Vec<CategoryOption>,
    probe_start: Instant,
    probes: usize,
    candidates: Vec<Route>,
}

impl Explorer<'_> {
    fn observe(&mut self) -> Result<DomSnapshot, Error> {
        let dom = self.bridge.inspect("category-lookahead")?;
        dom.ensure_no_vinted_error()?;
        if !dom.is_draft_page() {
            return Err("Kategoriesuche außerhalb des Formulars".into());
        }
        Ok(dom)
    }
    // Escape + replay avoids relying on translated or unaddressable back buttons.
    fn navigate(&mut self, route: &[CategoryOption]) -> Result<(), Error> {
        if !route.starts_with(&self.position) {
            self.bridge.press_key("Escape")?;
            if !self.observe()?.overlays.is_empty() {
                return Err("Kategoriemenü nicht geschlossen".into());
            }
            self.position.clear();
            self.visible.clear();
        }
        // Retry only branch navigation, and only after observing a closed popover.
        // A missing acknowledgement for a leaf must never cause a second click.
        let mut retried = false;
        while self.position.len() < route.len() {
            if self.visible.is_empty() {
                self.bridge.click_id(CATEGORY_TRIGGER_TESTID)?;
                let root = self.observe()?;
                if root.overlays.is_empty() && !retried {
                    retried = true;
                    continue;
                }
                self.visible = extract_category_options(&root)?;
            }
            let branch = &route[self.position.len()];
            if branch.is_leaf || !self.visible.contains(branch) {
                return Err("Kategoriepfad hat sich geändert".into());
            }
            let click = self.bridge.click_id(&branch.id);
            if let Err(err) = &click
                && err.is::<crate::workflow::WorkflowError>()
            {
                return click.map(|_| ());
            }
            let dom = self.observe()?;
            if dom.overlays.is_empty() && !retried {
                retried = true;
                self.visible.clear();
                self.position.clear();
                continue;
            }
            click?;
            let next = extract_category_options(&dom)?;
            if next
                .iter()
                .any(|o| self.visible.iter().any(|prev| prev.id == o.id))
            {
                return Err("Menüwechsel nicht bestätigt".into());
            }
            self.visible = next;
            self.position.push(branch.clone());
        }
        Ok(())
    }
    fn children(&mut self, route: &Route, limit: usize) -> Result<Option<Route>, Error> {
        if route.iter().any(|o| {
            !o.id
                .strip_prefix("catalog-")
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        }) {
            return Err("Ungültiger Kategoriepfad".into());
        }
        let cache = self.config.cache_dir.as_ref().map(|dir| {
            dir.join(format!(
                "{}.json",
                route
                    .iter()
                    .map(|o| o.id.as_str())
                    .collect::<Vec<_>>()
                    .join("_")
            ))
        });
        if let Some(file) = &cache
            && let Ok(meta) = file.symlink_metadata()
            && meta.is_file()
            && meta.len() < 65536
            && let Ok(data) = std::fs::read(file)
            // File timestamps on a host-mounted workspace can be ahead of the container clock.
            && let Ok((stamp,parent, items)) = serde_json::from_slice::<(std::time::SystemTime, Route, Route)>(&data)
            && stamp.elapsed().is_ok_and(|age|age<Duration::from_secs(86400))
            && parent == *route
            && !items.is_empty()
        {
            eprintln!(
                "{}",
                json!({"event":"category.search","reason":"cache_hit"})
            );
            return Ok(Some(items));
        }
        // Cache hits use no browser budget. Never interrupt a probe already in flight.
        if self.probes >= limit || self.probe_start.elapsed() >= self.config.probe_budget {
            return Ok(None);
        }
        self.probes += 1;
        self.navigate(route)?;
        if let Some(file) = cache
            && let Some(dir) = file.parent()
            && !dir.is_symlink()
            && crate::session::create_private_dir_all(dir).is_ok()
            && let Ok(temp) = tempfile::NamedTempFile::new_in(dir)
            && serde_json::to_writer(&temp, &(std::time::SystemTime::now(), route, &self.visible))
                .is_ok()
        {
            let _ = temp.persist(file);
        }
        Ok(Some(self.visible.clone()))
    }
    fn compare(
        &mut self,
        chooser: &mut dyn CategoryChooser,
        base: &[CategoryStepRecord],
        menu: Menu,
        exclude: Option<&str>,
    ) -> Result<Option<CategorySelectionReport>, Error> {
        eprintln!(
            "{}",
            json!({"event":"category.search","reason":if exclude.is_some(){"backtrack"}else{"lookahead"}})
        );
        let path: Vec<_> = base.iter().map(|s| s.label.clone()).collect();
        let prefix: Route = base.iter().map(as_branch).collect();
        let mut routes: Vec<Route> = menu
            .options
            .iter()
            .filter(|o| o.is_leaf && Some(o.id.as_str()) != exclude)
            .map(|o| vec![o.clone()])
            .collect();
        let mut queue: std::collections::VecDeque<Route> = menu
            .ranked
            .iter()
            .filter_map(|name| {
                menu.options
                    .iter()
                    .find(|o| !o.is_leaf && o.label == *name && Some(o.id.as_str()) != exclude)
            })
            .take(2)
            .map(|o| vec![o.clone()])
            .collect();
        let limit = (self.probes + 3).min(4);
        let initial_count = routes.len();
        while let Some(branch) = queue.pop_front() {
            if prefix.len() + branch.len() >= self.config.max_depth {
                continue;
            }
            let full = [prefix.as_slice(), &branch].concat();
            let Some(children) = self.children(&full, limit)? else {
                continue;
            };
            let mut deeper = vec![];
            for option in children {
                let mut next = branch.clone();
                next.push(option.clone());
                if option.is_leaf {
                    routes.push(next)
                } else if branch.len() < 2 {
                    deeper.push(next);
                }
            }
            if branch.len() == 1 && menu.focus.as_deref() == Some(branch[0].label.as_str()) {
                // Spend the next probe on the strongest ambiguous branch, not on
                // a sibling that scored much lower in the live comparison.
                for route in deeper.into_iter().rev() {
                    queue.push_front(route);
                }
            } else {
                queue.extend(deeper);
            }
        }
        self.candidates.extend(
            routes
                .iter()
                .map(|route| [prefix.as_slice(), route].concat()),
        );
        if routes.is_empty() || (exclude.is_none() && routes.len() == initial_count) {
            return Ok(None);
        }
        // Exclude the original branch from probing, not from the decision.
        // Both rounds store full paths; compare them relative to this menu
        // so the original leaves compete directly with newly observed siblings.
        let routes: Vec<_> = self
            .candidates
            .iter()
            .map(|route| {
                route
                    .strip_prefix(prefix.as_slice())
                    .ok_or("Kategoriepfade ohne gemeinsames Menü")
            })
            .collect::<Result<_, _>>()?;
        let choices: Vec<_> = routes
            .iter()
            .map(|r| CategoryOption {
                id: r.last().unwrap().id.clone(),
                label: r
                    .iter()
                    .map(|o| o.label.as_str())
                    .collect::<Vec<_>>()
                    .join(" > "),
                is_leaf: true,
            })
            .collect();
        eprintln!(
            "workflow: Kategorie: Lookahead über {} Pfade",
            choices.len()
        );
        let Some(pick) = chooser.choose(&path, &choices)? else {
            return Ok(None);
        };
        let mut matches = choices
            .iter()
            .enumerate()
            .filter(|(_, o)| o.label == pick.label);
        let Some((index, _)) = matches.next() else {
            return Ok(None);
        };
        if matches.next().is_some() {
            return Ok(None);
        }
        let route = routes[index];
        let mut steps = base.to_vec();
        for item in route {
            steps.push(CategoryStepRecord {
                level: steps.len(),
                id: item.id.clone(),
                label: item.label.clone(),
                source: "jev_lookahead".into(),
                fits_probability: Some(pick.fits_probability),
                choice_probability: Some(pick.choice_probability),
            })
        }
        self.select(&[prefix.as_slice(), route].concat(), || Ok(()))?;
        Ok(Some(CategorySelectionReport {
            path: steps.iter().map(|s| s.label.clone()).collect(),
            steps,
            leaf_confirmed: true,
            warnings: vec![],
        }))
    }
    fn select<T>(
        &mut self,
        route: &[CategoryOption],
        claim: impl FnOnce() -> Result<T, Error>,
    ) -> Result<T, Error> {
        let start = Instant::now();
        let (leaf, parents) = route.split_last().ok_or("Leerer Kategoriepfad")?;
        if !leaf.is_leaf || parents.is_empty() || route.len() > self.config.max_depth {
            return Err("Ungültiger Kategoriepfad".into());
        }
        self.navigate(parents)?;
        if !self.visible.contains(leaf) {
            return Err("Endkategorie nicht mehr verfügbar".into());
        }
        if start.elapsed() >= Duration::from_secs(10) {
            return Err(Unresolved(std::mem::take(&mut self.candidates)).into());
        }
        let claimed = claim()?;
        self.bridge.click_id(&leaf.id)?;
        let after = self.bridge.inspect("category-lookahead-confirm")?;
        after.ensure_no_vinted_error()?;
        if !after.is_draft_page() || !leaf_is_selected(&after, &leaf.label) {
            return Err("Endkategorie nicht bestätigt".into());
        }
        Ok(claimed)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Kategorie auch nach Lookahead unsicher")]
pub struct Unresolved(pub Vec<Vec<CategoryOption>>);

/// The host supplies one original candidate, never arbitrary browser commands.
pub fn select_candidate<T>(
    bridge: &mut dyn WorkflowBridge,
    route: &[CategoryOption],
    claim: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    Explorer {
        bridge,
        config: &CategoryTreeConfig::default(),
        position: vec![],
        visible: vec![],
        probe_start: Instant::now(),
        probes: 0,
        candidates: vec![],
    }
    .select(route, claim)
}

fn as_branch(step: &CategoryStepRecord) -> CategoryOption {
    CategoryOption {
        id: step.id.clone(),
        label: step.label.clone(),
        is_leaf: false,
    }
}

pub(super) fn recover(
    bridge: &mut dyn WorkflowBridge,
    chooser: &mut dyn CategoryChooser,
    config: &CategoryTreeConfig,
    steps: Vec<CategoryStepRecord>,
    menu: Menu,
    previous: Option<Menu>,
) -> Result<CategorySelectionReport, Error> {
    let mut search = Explorer {
        bridge,
        config,
        position: steps.iter().map(as_branch).collect(),
        visible: menu.options.clone(),
        probe_start: Instant::now(),
        probes: 0,
        candidates: vec![],
    };
    if let Some(report) = search.compare(chooser, &steps, menu, None)? {
        return Ok(report);
    }
    if let (Some(parent), Some((last, base))) = (previous, steps.split_last())
        && !base.is_empty()
    {
        // Ambiguity between subtypes is not evidence against a strongly
        // preferred parent. Keep its leaves for review, but allow recovery
        // from a real dead end where no complete route was found.
        if !search.candidates.is_empty()
            && last
                .choice_probability
                .is_some_and(|p| p >= STRONG_PREFERENCE)
        {
            eprintln!(
                "{}",
                json!({"event":"category.search","reason":"keep_branch"})
            );
        } else if let Some(report) = search.compare(chooser, base, parent, Some(&last.id))? {
            return Ok(report);
        }
    }
    eprintln!(
        "{}",
        json!({"event":"category.search","reason":"uncertain"})
    );
    Err(Unresolved(search.candidates).into())
}
