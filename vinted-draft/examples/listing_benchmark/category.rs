//! Offline category navigation with real model calls. The only model input is
//! the first picture, the current prefix and its visible options, never a case ID.
use super::*;
use vinted_draft::{
    bridge::DomSnapshot,
    category_tree::{
        Assessment, CategoryChooser, CategoryOption, CategoryTreeConfig, ChoicePick, Unresolved,
        select_category_tree,
    },
    images::JevPhoto,
    workflow::WorkflowBridge,
};

type Tree = BTreeMap<Vec<String>, Vec<CategoryOption>>;
const TRIGGER: &str = "catalog-select-dropdown-input";

fn series<'a>(args: &'a [String], hash: &str) -> Result<(String, &'a [String]), Error> {
    if let [flag, cases @ ..] = args
        && flag == "--jev-only"
    {
        if cases.is_empty() || cases.iter().any(|id| !sol::numbered(id, "case-", "")) {
            return Err("Für --jev-only einzelne Fallnummern angeben".into());
        }
        return Ok((format!("categories-jev-{hash}"), cases));
    }
    Ok((format!("categories-{hash}"), args))
}

pub(super) fn run(tmp: &Path, name: &str, args: &[String]) -> Result<(), Error> {
    let dir = sol::directory(&tmp.join("listing-benchmark"), name)?;
    let tree = menus(&comparison::snapshots(tmp)?)?;
    let digest = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&tree.iter().collect::<Vec<_>>())?)
    );
    let (variant, cases) = series(args, &digest[..16])?;
    eprintln!("Vergleich: {variant}");
    let script = if variant.starts_with("categories-jev-") {
        None
    } else {
        Some(sol::script()?)
    };
    // A slow connection is not an abstention. Allow time for one request,
    // without enabling SDK retries or changing the production deadline.
    let client = comparison::client(Some(std::time::Duration::from_secs(90)))?;
    sol::run_cases(&dir, cases, &variant, |photos| {
        let mut chooser = JevPhoto::new(&client, &photos[0])?;
        let (jev, doubt) = replay(&tree, &mut chooser)?;
        eprintln!(
            "{}",
            json!({"event":"benchmark.jev_result","result":jev,"handoff":doubt})
        );
        let Some(script) = &script else {
            return Ok(json!({"fields":{"jev":jev,"handoff":doubt},"usage":{"sol_requests":0}}));
        };
        let images = sol::encode(&photos[..1])?;
        let mut ask = |parent: &[String], options: &[String]| {
            sol::invoke(
                script,
                &json!({"images":images,"category":{"parent":parent,"options":options}}),
            )
        };
        // Both Sol walks use the same answer for the same question within a case.
        // Charge it once per simulated variant, but pay for it only once in reality.
        let mut cache = BTreeMap::new();
        let sol = walk(
            &tree,
            vec![CategoryTreeConfig::default().root_category],
            &mut cache,
            &mut ask,
        )?;
        let hybrid = match &doubt {
            Some(path) => walk(&tree, path.clone(), &mut cache, &mut ask)?,
            None => jev.clone(),
        };
        Ok(
            json!({"fields":{"jev":jev,"sol":sol,"hybrid":hybrid,"handoff":doubt},"usage":{"sol_requests":cache.len()}}),
        )
    })
}

fn menus(snapshots: &[Value]) -> Result<Tree, Error> {
    let mut tree = Tree::new();
    for snap in snapshots {
        if snap["version"] != 1 {
            return Err("Unbekannte Aufnahmeversion".into());
        }
        for level in snap["categories"].as_array().ok_or("Kategorien fehlen")? {
            let parent: Vec<String> = serde_json::from_value(level["parent"].clone())?;
            let options: Vec<CategoryOption> = serde_json::from_value(level["options"].clone())?;
            let mut labels = std::collections::BTreeSet::new();
            let mut ids = std::collections::BTreeSet::new();
            if options.is_empty()
                || options.iter().any(|o| {
                    o.label.trim().is_empty()
                        || !labels.insert(&o.label)
                        || !ids.insert(&o.id)
                        || !o
                            .id
                            .strip_prefix("catalog-")
                            .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
                })
            {
                return Err("Ungültige Kategorieoptionen".into());
            }
            if tree.get(&parent).is_some_and(|known| known != &options) {
                return Err("Widersprüchliche Aufnahmen desselben Menüs".into());
            }
            tree.insert(parent, options);
        }
    }
    if !tree.contains_key(&Vec::new()) {
        return Err("Startmenü fehlt".into());
    }
    for path in tree.keys() {
        if let Some((label, parent)) = path.split_last()
            && !tree
                .get(parent)
                .is_some_and(|opts| opts.iter().any(|o| !o.is_leaf && o.label == *label))
        {
            return Err("Aufnahme ohne passenden Elternzweig".into());
        }
    }
    Ok(tree)
}

// Model the small part of the userscript used by the production category tree.
// A missing submenu is not an empty menu: exploration must stop, not narrow the
// list of choices to the routes that happen to be present in the benchmark.
#[derive(Debug, thiserror::Error)]
#[error("Untermenü nicht aufgezeichnet")]
struct Missing(Vec<String>);
struct Replay<'a> {
    tree: &'a Tree,
    path: Vec<String>,
    open: bool,
}
impl WorkflowBridge for Replay<'_> {
    fn inspect(&mut self, _: &str) -> Result<DomSnapshot, Error> {
        let mut dom: DomSnapshot = serde_json::from_value(
            json!({"url":"https://www.vinted.de/items/new","title":"","captured_at":"offline","buttons":[{"data_testid":TRIGGER,"label":self.path.last()}]}),
        )?;
        if self.open {
            dom.overlays.push(json!({}));
            for option in &self.tree[&self.path] {
                dom.open_options.push(json!({"text":option.label}));
                let item = json!({"id":option.id,"label":option.label,"role":if option.is_leaf{"radio"}else{"button"}});
                if option.is_leaf {
                    dom.fields.push(item);
                } else {
                    dom.buttons.push(item);
                }
            }
        }
        Ok(dom)
    }
    fn click_id(&mut self, target: &str) -> Result<DomSnapshot, Error> {
        if target == TRIGGER && !self.open {
            self.open = true;
            self.path.clear();
        } else {
            if !self.open {
                return Err("Menü geschlossen".into());
            }
            let option = self.tree[&self.path]
                .iter()
                .find(|o| o.id == target)
                .ok_or("Fremde Option")?;
            let mut next = self.path.clone();
            next.push(option.label.clone());
            if !option.is_leaf && !self.tree.contains_key(&next) {
                return Err(Missing(next).into());
            }
            self.path = next;
            self.open = !option.is_leaf;
        }
        self.inspect("")
    }
    fn press_key(&mut self, key: &str) -> Result<DomSnapshot, Error> {
        if key != "Escape" {
            return Err("Unerwartete Taste".into());
        }
        self.path.clear();
        self.open = false;
        self.inspect("")
    }
}

// The hybrid diverges before the first focused check/lookahead. Continue A's
// exploration independently; its later evidence must not leak into C.
struct Trace<'a> {
    inner: &'a mut dyn CategoryChooser,
    doubt: Option<Vec<String>>,
}
impl CategoryChooser for Trace<'_> {
    fn assess(&mut self, path: &[String], options: &[CategoryOption]) -> Result<Assessment, Error> {
        let a = self.inner.assess(path, options)?;
        if a.pick.is_none() && self.doubt.is_none() {
            self.doubt = Some(path.to_vec());
            eprintln!(
                "{}",
                json!({"event":"benchmark.handoff","level":path.len()})
            );
        }
        Ok(a)
    }
    fn confirm_path(&mut self, path: &[String]) -> Result<Option<f64>, Error> {
        self.inner.confirm_path(path)
    }
    fn choose(
        &mut self,
        path: &[String],
        options: &[CategoryOption],
    ) -> Result<Option<ChoicePick>, Error> {
        self.inner.choose(path, options)
    }
}

fn replay(
    tree: &Tree,
    chooser: &mut dyn CategoryChooser,
) -> Result<(Value, Option<Vec<String>>), Error> {
    let mut browser = Replay {
        tree,
        path: vec![],
        open: false,
    };
    let mut trace = Trace {
        inner: chooser,
        doubt: None,
    };
    let result = match select_category_tree(
        &mut browser,
        &mut trace,
        &CategoryTreeConfig::default(),
    ) {
        Ok(r) => json!({"status":"leaf","path":r.path,"steps":r.steps}),
        Err(e) => {
            if let Some(gap) = e.downcast_ref::<Missing>() {
                // A failed probe is not a classification of the item into that branch.
                json!({"status":"unrecorded","path":trace.doubt.as_ref().unwrap_or(&gap.0),"missing_menu":gap.0})
            } else if e.is::<Unresolved>() {
                json!({"status":"abstain","path":trace.doubt})
            } else {
                return Err(e);
            }
        }
    };
    Ok((result, trace.doubt))
}

fn walk(
    tree: &Tree,
    mut path: Vec<String>,
    cache: &mut BTreeMap<Vec<String>, Value>,
    ask: &mut impl FnMut(&[String], &[String]) -> Result<Value, Error>,
) -> Result<Value, Error> {
    let mut calls = Vec::new();
    let status = loop {
        let Some(options) = tree.get(&path) else {
            break "unrecorded";
        };
        if path.len() >= CategoryTreeConfig::default().max_depth {
            return Err("Kategorietiefe überschritten".into());
        }
        let labels: Vec<_> = options.iter().map(|o| o.label.clone()).collect();
        if !cache.contains_key(&path) {
            let response = ask(&path, &labels)?;
            // Preserve validated picks and usage even if a later call fails.
            eprintln!(
                "{}",
                json!({"event":"benchmark.sol_result","parent":path,"response":response})
            );
            cache.insert(path.clone(), response);
        }
        let result = &cache[&path];
        let label = result["fields"]["label"].as_str().ok_or_else(|| {
            format!(
                "Ungültige Sol-Antwort (stop={})",
                result["stop"].as_str().unwrap_or("unknown")
            )
        })?;
        let confidence = result["fields"]["confidence"]
            .as_f64()
            .filter(|v| (0.0..=1.0).contains(v))
            .ok_or("Sol-Konfidenz fehlt")?;
        calls.push(
            json!({"parent":path,"label":label,"confidence":confidence,"usage":result["usage"]}),
        );
        if label.is_empty() {
            break "abstain";
        }
        let selected = options
            .iter()
            .find(|o| o.label == label)
            .ok_or("Ungültige Auswahl")?;
        path.push(label.to_owned());
        if selected.is_leaf {
            break "leaf";
        }
    };
    Ok(json!({"path":path,"status":status,"calls":calls}))
}

#[cfg(test)]
#[path = "category_tests.rs"]
mod tests;
