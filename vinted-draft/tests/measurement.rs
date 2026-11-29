use vinted_draft::geometry::{Detection, measurement};

fn fixture() -> Detection {
    Detection {
        ruler: [0, 0, 100, 10],
        garment: [5, 12, 85, 92],
        marks: [(10, 5, 10.), (70, 5, 40.)],
    }
}

#[test]
fn measures_between_marks_not_ruler_edges() {
    let plan = measurement((100, 100), fixture()).unwrap();
    assert_eq!(
        (plan.width_cm, plan.height_cm, plan.crop_top),
        (40., 40., 10)
    );
}

#[test]
fn rejects_bad_detection_instead_of_guessing() {
    for d in [
        Detection {
            garment: [5, 9, 85, 92],
            ..fixture()
        },
        Detection {
            ruler: [0, 0, 101, 10],
            ..fixture()
        },
        Detection {
            marks: [(5, 10, 5.), (70, 5, 40.)],
            ..fixture()
        },
        Detection {
            marks: [(5, 5, 5.), (5, 5, 40.)],
            ..fixture()
        },
        Detection {
            marks: [(5, 5, f64::NAN), (70, 5, 40.)],
            ..fixture()
        },
    ] {
        assert!(measurement((100, 100), d).is_err());
    }
}
