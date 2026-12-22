use super::*;
use vinted_draft::category_tree::ChoicePick;

fn fixture() -> Value {
    json!({"version":1,"path":["secret"],"categories":[
        {"parent":[],"options":[{"id":"catalog-1","label":"Herren","is_leaf":false}]},
        {"parent":["Herren"],"options":[{"id":"catalog-2","label":"Hosen","is_leaf":false},{"id":"catalog-3","label":"Schuhe","is_leaf":false}]},
        {"parent":["Herren","Hosen"],"options":[{"id":"catalog-4","label":"Chinos","is_leaf":true},{"id":"catalog-5","label":"Sonstige","is_leaf":true}]}
    ]})
}

#[test]
fn jev_only_uses_separate_results_and_requires_explicit_cases() {
    let args = ["--jev-only".into(), "case-04".into()];
    let (variant, cases) = series(&args, "1234567890abcdef").unwrap();
    assert_eq!(variant, "categories-jev-1234567890abcdef");
    assert_eq!(cases, ["case-04"]);
    assert!(series(&args[..1], "1234567890abcdef").is_err());
    assert!(series(&["--jev-only".into(), "--all".into()], "1234567890abcdef").is_err());
    assert_eq!(
        series(&args[1..], "1234567890abcdef").unwrap().0,
        "categories-1234567890abcdef"
    );
}

#[test]
fn merges_only_menu_data_and_rejects_conflicts() {
    let mut snap = fixture();
    let tree = menus(&[snap.clone(), snap.clone()]).unwrap();
    assert_eq!(tree.len(), 3);
    assert!(!format!("{tree:?}").contains("secret"));
    snap["categories"][1]["options"][0]["label"] = json!("neu");
    assert!(menus(&[fixture(), snap]).is_err());
}

struct Picks(Vec<&'static str>);
impl CategoryChooser for Picks {
    fn assess(&mut self, path: &[String], options: &[CategoryOption]) -> Result<Assessment, Error> {
        let pick = self.choose(path, options)?;
        let ranked = if pick.is_none() {
            options.iter().map(|o| o.label.clone()).collect()
        } else {
            vec![]
        };
        Ok(Assessment {
            pick,
            ranked,
            focus: None,
        })
    }
    fn choose(&mut self, _: &[String], _: &[CategoryOption]) -> Result<Option<ChoicePick>, Error> {
        Ok(self.0.pop().map(|label| ChoicePick {
            label: label.into(),
            fits_probability: 0.9,
            choice_probability: 0.91,
        }))
    }
}

#[test]
fn production_tree_replays_parent_options_not_reference_path() {
    let tree = menus(&[fixture()]).unwrap();
    let (a, doubt) = replay(&tree, &mut Picks(vec!["Sonstige", "Hosen"])).unwrap();
    assert_eq!(a["path"], json!(["Herren", "Hosen", "Sonstige"]));
    assert_eq!(a["status"], "leaf");
    assert!(doubt.is_none());
    let (a, doubt) = replay(&tree, &mut Picks(vec!["Schuhe"])).unwrap();
    assert_eq!(a["status"], "unrecorded");
    assert_eq!(a["path"], json!(["Herren", "Schuhe"]));
    assert!(doubt.is_none());
    let (a, doubt) = replay(&tree, &mut Picks(vec!["Hosen"])).unwrap();
    assert_eq!(a["status"], "abstain");
    assert_eq!(doubt.unwrap(), ["Herren", "Hosen"]);
}

#[test]
fn report_charges_each_strategy_only_for_its_own_decisions() {
    let log = r#"Vergleich: categories-1234567890abcdef
case-01: 2 Fotos
{"event":"jev.request","ok":true,"elapsed_ms":80,"input_tokens":100,"output_tokens":5}
{"event":"category.decision","confirmed":false,"fits":0.6,"confidence":0.8}
{"event":"benchmark.handoff","level":1}
{"event":"jev.request","ok":true,"elapsed_ms":90,"input_tokens":50,"output_tokens":4}
{"event":"category.decision","confirmed":false,"fits":0.65,"confidence":0.8}
case-01: {"sol_requests":1}"#;
    let sol = json!({"status":"leaf","path":["Herren","Hosen"],"calls":[{"parent":["Herren"],"confidence":0.99,"usage":{"model":"gpt-6.2-sol","input":100,"cache_read":1,"cache_write":0,"output":10,"tokens":111,"cost_usd":0.001,"elapsed_ms":500}}]});
    let predictions = json!({"case-01":{"jev":{"status":"unrecorded","path":["Herren"],"missing_menu":["Herren","Schuhe"]},"handoff":["Herren"],"sol":sol,"hybrid":sol}});
    let refs = json!({"case-01":{"Kategorie":["Herren","Hosen"]}});
    let parsed = category_report::parse(log).unwrap();
    let result = category_report::summarize(&refs, &predictions, &parsed).unwrap();
    assert_eq!(result["jev"]["unrecorded"], 1);
    assert_eq!(result["jev"]["different"], 0);
    assert_eq!(result["jev"]["elapsed_ms"], 170);
    assert_eq!(result["hybrid"]["matched"], 1);
    assert_eq!(result["hybrid"]["elapsed_ms"], 580);
    assert_eq!(result["sol"]["elapsed_ms"], 500);
    assert_eq!(result["fallbacks"], 1);
    assert_eq!(result["sol"]["prefix"]["2"]["matched"], 1);
    assert_eq!(result["jev"]["prefix"]["2"]["matched"], 0);
    assert!(category_report::parse(&format!("{log}\n{log}")).is_err());
    assert!(category_report::parse(&log.replace("true", "false")).is_err());
    assert!(category_report::summarize(&refs, &json!({}), &parsed).is_err());
    let wrong_count =
        category_report::parse(&log.replace("\"sol_requests\":1", "\"sol_requests\":2")).unwrap();
    assert!(category_report::summarize(&refs, &predictions, &wrong_count).is_err());
    let mut invalid = predictions.clone();
    invalid["case-01"]["handoff"] = Value::Null;
    assert!(category_report::summarize(&refs, &invalid, &parsed).is_err());
}

#[test]
fn failed_sol_request_is_not_an_abstention_and_retains_its_stop_reason() {
    let tree = menus(&[fixture()]).unwrap();
    let error = walk(
        &tree,
        vec!["Herren".into()],
        &mut BTreeMap::new(),
        &mut |_, _| Ok(json!({"fields":null,"stop":"error","usage":{"tokens":123}})),
    )
    .unwrap_err();
    assert!(error.to_string().contains("stop=error"));
}

#[test]
fn sol_uses_only_visible_labels_and_shares_calls_with_hybrid_for_the_same_case() {
    let tree = menus(&[fixture()]).unwrap();
    let mut cache = BTreeMap::new();
    let mut calls = 0;
    let mut ask = |parent: &[String], labels: &[String]| {
        calls += 1;
        assert!(!labels.is_empty());
        Ok(
            json!({"fields":{"label":if parent.len()==1 {"Hosen"}else{"Chinos"},"confidence":0.9},"usage":{"tokens":123}}),
        )
    };
    let b = walk(&tree, vec!["Herren".into()], &mut cache, &mut ask).unwrap();
    let c = walk(
        &tree,
        vec!["Herren".into(), "Hosen".into()],
        &mut cache,
        &mut ask,
    )
    .unwrap();
    assert_eq!(b["path"], c["path"]);
    assert_eq!(b["calls"].as_array().unwrap().len(), 2);
    assert_eq!(c["calls"].as_array().unwrap().len(), 1);
    assert_eq!(calls, 2);
    for (name, status) in [("", "abstain"), ("Schuhe", "unrecorded")] {
        let answer = walk(
            &tree,
            vec!["Herren".into()],
            &mut BTreeMap::new(),
            &mut |_, _| Ok(json!({"fields":{"label":name,"confidence":0.7},"usage":{}})),
        )
        .unwrap();
        assert_eq!(answer["status"], status);
    }
}
