//! Record one observed category route in a fresh managed Firefox tab. Unlike a draft
//! run, the only selection is the explicitly requested category, never an attribute.
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path, time::Duration};
use vinted_draft::{
    attributes::{
        BRAND_TRIGGER_TESTID, COLOR_TRIGGER_TESTID, CONDITION_TRIGGER_TESTID, SIZE_TRIGGER_TESTID,
        extract_brand_options, extract_color_options, extract_condition_options,
        extract_size_options,
    },
    bridge::{BridgeClient, DomSnapshot, SessionToken},
    category::verify_category_step,
    category_tree::extract_category_options,
    materials::{MATERIAL_TRIGGER_TESTID, extract_material_options},
    measure::bridge::extract_measurement_fields,
    workflow::{
        LiveWorkflowBridge, WorkflowBridge, check_empty_form, discover_fields,
        extract_package_sizes,
    },
};

type Error = Box<dyn std::error::Error + Send + Sync>;
const CATALOG: &str = "catalog-select-dropdown-input";

fn main() -> Result<(), Error> {
    let mut args = std::env::args().skip(1).peekable();
    let submenu = args.next_if(|arg| arg == "--submenu").is_some();
    let path: Vec<_> = args.collect();
    if !(1..=8).contains(&path.len()) || path.iter().any(|label| label.trim().is_empty()) {
        return Err("Erwartet: <Startkategorie> ... <Endkategorie> (maximal acht Ebenen)".into());
    }
    // Never share a session ID with the agent: cleanup must not park its tab.
    let run = std::env::var("VINTED_RUN_ID").unwrap_or_default();
    if !run
        .strip_prefix("recorder-")
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err("Frische VINTED_RUN_ID=recorder-$(openssl rand -hex 16) erforderlich".into());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp/form-snapshots");
    std::fs::create_dir_all(&root)?;
    if root.symlink_metadata()?.file_type().is_symlink() {
        return Err("Kein Symlink als Ausgabeordner erlaubt".into());
    }
    let mut output = tempfile::NamedTempFile::new_in(&root)?;
    let client = BridgeClient::new("127.0.0.1:4720", SessionToken::load()?)?;
    let result = client.open_tab(Duration::from_secs(45)).and_then(|_| {
        capture(
            &mut LiveWorkflowBridge::new(&client, Duration::from_secs(15)),
            &path,
            submenu,
        )
    });
    // Opening may time out after the ticket was already reserved. Never retry a click.
    let release = client.finish_tab();
    if let Err(err) = &release {
        eprintln!("Testtab nicht freigegeben: {err}");
    }
    let snapshot = result?;
    release?;
    serde_json::to_writer_pretty(&mut output, &snapshot)?;
    let file = root.join(format!("{run}.json"));
    output.persist_noclobber(&file)?;
    println!("{}", file.display());
    Ok(())
}

fn inspect(bridge: &mut dyn WorkflowBridge) -> Result<DomSnapshot, Error> {
    let dom = bridge.inspect("form-recorder")?;
    dom.ensure_no_vinted_error()?;
    if !dom.is_draft_page() {
        return Err("Verkaufsformular verlassen".into());
    }
    Ok(dom)
}

// Vinted can render the overlay before its options. Only retry reads of
// an empty overlay, never a click or an already populated, unexpected menu.
fn inspect_menu(bridge: &mut dyn WorkflowBridge) -> Result<DomSnapshot, Error> {
    let mut dom = inspect(bridge)?;
    for _ in 0..6 {
        if dom.overlays.len() != 1 || !dom.open_options.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        dom = inspect(bridge)?;
    }
    Ok(dom)
}

fn capture(
    bridge: &mut dyn WorkflowBridge,
    path: &[String],
    submenu: bool,
) -> Result<Value, Error> {
    let mut dom = inspect(bridge)?;
    check_empty_form(&dom)?;
    if !dom.overlays.is_empty() || !triggers(&dom).contains(CATALOG) {
        return Err("Kein freies Formular mit Kategorieauswahl".into());
    }
    let initial = structure(&dom);
    bridge.click_id(CATALOG)?;
    dom = inspect_menu(bridge)?;
    let mut categories = Vec::new();
    for (level, label) in path.iter().enumerate() {
        let options = extract_category_options(&dom)?;
        let wanted = options
            .iter()
            .find(|o| o.label == *label && o.is_leaf == (!submenu && level + 1 == path.len()))
            .ok_or_else(|| format!("Kategoriepfad auf Ebene {} nicht bestätigt", level + 1))?;
        // A replay can expose just this parent and its children, without giving
        // the model the next step or any fields from the eventual leaf.
        categories.push(
            json!({"parent": &path[..level], "options": options, "captured_at":dom.captured_at}),
        );
        bridge.click_id(&wanted.id)?;
        let next = if wanted.is_leaf {
            inspect(bridge)?
        } else {
            inspect_menu(bridge)?
        };
        verify_category_step(&dom, &next, label)?;
        dom = next;
    }
    if submenu {
        // Lookahead needs the choices, not a selection or any article attributes.
        let options = extract_category_options(&dom)?;
        if options.is_empty() || dom.overlays.is_empty() {
            return Err("Untermenü fehlt".into());
        }
        categories.push(json!({"parent":path,"options":options,"captured_at":dom.captured_at}));
        bridge.press_key("Escape")?;
        let closed = inspect(bridge)?;
        check_empty_form(&closed)?;
        if !closed.overlays.is_empty() || !triggers(&closed).contains(CATALOG) {
            return Err("Untermenü nicht geschlossen".into());
        }
        return Ok(json!({"version":1,"kind":"category-menu","categories":categories}));
    }
    let leaf = path.last().ok_or("Leerer Kategoriepfad")?;
    verify_leaf(&dom, leaf)?;
    let selected = structure(&dom);
    let mut menus = Vec::new();
    let mut observed = BTreeSet::new();
    // Only known menu triggers are safe to activate. Re-discover them after
    // each close, since Vinted can replace fields independently of the route.
    loop {
        let visible = triggers(&dom);
        let Some(target) = [
            MATERIAL_TRIGGER_TESTID,
            COLOR_TRIGGER_TESTID,
            SIZE_TRIGGER_TESTID,
            CONDITION_TRIGGER_TESTID,
            BRAND_TRIGGER_TESTID,
        ]
        .into_iter()
        .find(|id| visible.contains(id) && observed.insert(*id)) else {
            break;
        };
        bridge.click_id(target)?;
        let opened = inspect(bridge)?;
        let options = menu_labels(&opened, target);
        if opened.overlays.is_empty() || options.is_empty() {
            return Err(
                format!("Menü {target} nicht eindeutig erkannt; keine weitere Aktion").into(),
            );
        }
        bridge.press_key("Escape")?;
        dom = inspect(bridge)?;
        verify_leaf(&dom, leaf)?;
        if !menu_labels(&dom, target).is_empty() {
            return Err("Menü weiterhin geöffnet".into());
        }
        menus.push(
            json!({"trigger":target, "options":options, "captured_at":opened.captured_at,
            "after_close":structure(&dom)}),
        );
    }
    Ok(
        json!({"version":1, "initial":initial,"categories":categories,"path":path,"selected":selected,"menus":menus}),
    )
}

fn verify_leaf(dom: &DomSnapshot, leaf: &str) -> Result<(), Error> {
    if !dom.overlays.is_empty()
        || !dom
            .buttons
            .iter()
            .any(|b| b["data_testid"] == CATALOG && b["label"] == leaf)
    {
        return Err("Endkategorie oder geschlossenes Menü nicht bestätigt".into());
    }
    Ok(())
}

fn triggers(dom: &DomSnapshot) -> BTreeSet<&str> {
    dom.buttons
        .iter()
        .chain(&dom.fields)
        .filter(|b| b["disabled"] != true)
        .filter_map(|b| b["data_testid"].as_str())
        .filter(|id| id.ends_with("-input"))
        .collect()
}

// Project only decision inputs. In particular do not persist URLs (ticket),
// search text, measurement values, raw overlays or the selected option flags.
fn structure(dom: &DomSnapshot) -> Value {
    let measurements: Vec<_> = extract_measurement_fields(dom)
        .into_iter()
        .map(|m| json!({"key":m.key, "label":m.display_name}))
        .collect();
    json!({"captured_at":dom.captured_at, "triggers":triggers(dom), "fields":discover_fields(dom),
        "measurements":measurements, "packages":extract_package_sizes(dom)})
}

fn menu_labels(dom: &DomSnapshot, target: &str) -> Vec<String> {
    match target {
        MATERIAL_TRIGGER_TESTID => {
            return extract_material_options(dom)
                .into_iter()
                .map(|o| o.label)
                .collect();
        }
        COLOR_TRIGGER_TESTID => extract_color_options(dom),
        CONDITION_TRIGGER_TESTID => extract_condition_options(dom),
        SIZE_TRIGGER_TESTID => extract_size_options(dom),
        BRAND_TRIGGER_TESTID => extract_brand_options(dom),
        _ => return vec![],
    }
    .into_iter()
    .map(|o| o.label)
    .collect()
}

#[cfg(test)]
#[path = "form_recorder/tests.rs"]
mod tests;
