use super::*;
use proptest::prelude::*;

fn mark(at: [f64; 2], cm: f64) -> RulerMark {
    RulerMark {
        at,
        cm,
        space: CoordSpace::Pixels,
    }
}

proptest! {
 #[test]
 fn reversing_a_ruler_preserves_the_scale(width in 2u32..=16384,height in 2u32..=16384,cm in 1u32..=200){
    let size=[width,height];let end=[f64::from(width-1),f64::from(height-1)];
    let a=mark([0.,0.],0.);let b=mark(end,f64::from(cm));
    let forward=try_calibrate_marks(&a,&b,size).unwrap();
    let backward=try_calibrate_marks(&b,&a,size).unwrap();
    prop_assert_eq!(forward.px_per_cm,backward.px_per_cm);
    prop_assert!((forward.px_to_cm(end[0].hypot(end[1]))-f64::from(cm)).abs()<1e-8);
 }
 #[test]
 fn normalized_coordinates_always_render_inside_the_image(x in 0f64..=1.,y in 0f64..=1.,w in 1u32..=16384,h in 1u32..=16384){
    let size=[w,h];let pixels=to_pixel_coords([x,y],CoordSpace::Normalized,size).unwrap();
    let [px,py]=to_u32_point(pixels,size);prop_assert!(px<w && py<h);
 }
 #[test]
 fn invalid_marks_never_calibrate(cm in any::<f64>()){
    let a=mark([0.,0.],cm);let b=mark([400.,0.],cm);
    prop_assert!(try_calibrate_marks(&a,&b,[500,500]).is_none());
 }
}

#[test]
fn unrepresentable_centimeters_are_not_reported() {
    let size = [500, 500];
    let a = mark([0., 0.], 0.);
    let b = mark([10., 0.], f64::MAX);
    let span = PointSpanRequest {
        label: "Länge".into(),
        from: [0., 0.],
        to: [400., 0.],
        space: CoordSpace::Pixels,
    };
    let mut warnings = Vec::new();
    let results = resolve_spans(
        &[span],
        size,
        try_calibrate_marks(&a, &b, size),
        &mut warnings,
    );
    assert_eq!(results[0].value_cm, None);
    assert!(!warnings.is_empty());
}
