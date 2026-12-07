use vinted_draft::classification::{Decision, Warning, classify};

fn answer(label: &str, fit: f64, probability: f64) -> Decision {
    Decision {
        label: label.to_owned(),
        fit,
        probability,
    }
}

#[test]
fn narrows_options_before_asking_for_subtype() {
    let mut calls = 0;
    let result = classify(|options| {
        calls += 1;
        if calls == 1 {
            assert!(options.contains(&"Hose"));
            Ok(answer("Oberteil", 0.95, 0.9))
        } else {
            assert!(options.contains(&"Pullover"));
            assert!(!options.contains(&"Jeans"));
            Ok(answer("Pullover", 0.99, 0.88))
        }
    })
    .unwrap();
    assert_eq!(calls, 2);
    assert_eq!(
        (result.category, result.subtype, result.warning),
        (Some("Oberteil"), Some("Pullover"), None)
    );
}

#[test]
fn skips_second_request_for_unknown_or_leaf_category() {
    for (d, expected) in [
        (answer("Hose", 0.12, 0.98), None),
        (answer("Hose", 0.88, 0.53), None),
        (answer("Weste", 0.95, 0.95), Some("Weste")),
    ] {
        let mut once = Some(d);
        let result = classify(|_| Ok(once.take().expect("unexpected subtype request"))).unwrap();
        assert_eq!(result.category, expected);
        assert_eq!(result.subtype, None);
        assert_eq!(
            result.warning,
            expected.is_none().then_some(Warning::CategoryUnconfirmed)
        );
    }
}

#[test]
fn uncertain_subtype_preserves_category() {
    let mut answers = [answer("Hose", 0.9, 0.9), answer("Jeans", 0.4, 0.9)].into_iter();
    let result = classify(|_| Ok(answers.next().unwrap())).unwrap();
    assert_eq!(
        (result.category, result.subtype, result.warning),
        (Some("Hose"), None, Some(Warning::SubtypeUnconfirmed))
    );
}

#[test]
fn errors_are_not_classifications() {
    for d in [answer("Tasche", 0.99, 0.99), answer("Hose", f64::NAN, 0.9)] {
        let mut once = Some(d);
        assert!(classify(|_| Ok(once.take().unwrap())).is_err());
    }
    assert!(classify(|_| Err("SDK nicht erreichbar".into())).is_err());
}
