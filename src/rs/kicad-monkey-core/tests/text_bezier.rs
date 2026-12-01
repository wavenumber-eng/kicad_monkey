use kicad_monkey_core::{
    TextBezierErrorKind, TextPoint, flatten_cubic_bezier, flatten_quadratic_bezier,
};

#[test]
fn nonfinite_inputs_fail_closed() {
    let invalid = flatten_quadratic_bezier(
        [
            TextPoint { x: 0.0, y: 0.0 },
            TextPoint {
                x: f64::NAN,
                y: 1.0,
            },
            TextPoint { x: 2.0, y: 0.0 },
        ],
        2.0,
    )
    .unwrap_err();
    assert_eq!(invalid.kind, TextBezierErrorKind::InvalidInput);

    let invalid_tolerance =
        flatten_cubic_bezier([TextPoint { x: 0.0, y: 0.0 }; 4], f64::INFINITY).unwrap_err();
    assert_eq!(invalid_tolerance.kind, TextBezierErrorKind::InvalidInput);
}
