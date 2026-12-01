use kicad_monkey_core::{PcbLimits, PcbView};

#[test]
fn dimension_source_integer_measurements_and_authored_text_are_immutable() {
    for (kind, orientation, expected) in [
        ("aligned", 0, Some(5.0)),
        ("orthogonal", 0, Some(3.0)),
        ("orthogonal", 1, Some(4.0)),
        ("center", 0, None),
        ("leader", 0, None),
    ] {
        let source = format!(
            r#"(kicad_pcb (dimension (type {kind}) (orientation {orientation}) (layer "Dwgs.User") (pts (xy 0 0)(xy 3 4)) (gr_text "AUTHORED" (at 7 8 45)(layer "Dwgs.User")(effects(font(size 1 2)(thickness 0) bold)))))"#
        );
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let row = view.dimensions().next().unwrap().unwrap();
        assert_eq!(row.resolved_measurement_mm().unwrap(), expected);
        let text = view.dimension_text(0).unwrap().unwrap();
        assert_eq!(text.text, "AUTHORED");
        assert_eq!(text.angle, 45.0);
        assert_eq!(text.effects.font.thickness, Some(0.0));
        assert!(text.effects.font.bold);
        assert!(view.dimension_text(1).is_err());
        assert_eq!(
            &source[row.source_range],
            &source[source.find("(dimension").unwrap()..source.len() - 1]
        );
    }
}

#[test]
fn dimension_source_sub_iu_rounding_zero_axis_and_refusals() {
    let source = r#"(kicad_pcb (dimension(type aligned)(pts(xy 0 0)(xy 0.000001 0.000001)))
    (dimension(type orthogonal)(pts(xy -0.0000005 0)(xy 0.0000005 0)))
    (dimension(type orthogonal)(orientation 1)(pts(xy 2 1)(xy 7 1)))
    (dimension(type orthogonal)(orientation 2)(pts(xy 0 0)(xy 3 4))))"#;
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    let rows = view.dimensions().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows[0].resolved_measurement_mm().unwrap(), Some(0.000001));
    assert_eq!(rows[1].resolved_measurement_mm().unwrap(), Some(0.000002));
    assert_eq!(rows[2].resolved_measurement_mm().unwrap(), Some(0.0));
    assert_eq!(rows[3].resolved_measurement_mm().unwrap(), Some(4.0));
    for token in ["1.5", "\"1\"", "0 extra", "0 (nested)"] {
        let source = format!(
            "(kicad_pcb(dimension(type orthogonal)(orientation {token})(pts(xy 0 0)(xy 3 4))))"
        );
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.dimensions().next().unwrap().is_err());
    }
}

#[test]
fn dimension_source_clamp_range_and_order_guards() {
    let blank =
        r#"(kicad_pcb(dimension(type aligned)(pts(xy 0 0)(xy 3 4))(format(override_value ""))))"#;
    let view = PcbView::parse(blank, PcbLimits::default()).unwrap();
    assert_eq!(
        view.dimensions()
            .next()
            .unwrap()
            .unwrap()
            .format
            .override_value
            .as_deref(),
        Some("")
    );
    let source =
        r#"(kicad_pcb(dimension(type center)(pts(xy -9999 9999)(xy -0.0000005 0.0000005))))"#;
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    let row = view.dimensions().next().unwrap().unwrap();
    assert_eq!(
        row.resolved_points_iu().unwrap(),
        vec![(-2147483637, 2147483637), (-1, 1)]
    );
    assert_eq!(row.resolved_measurement_mm().unwrap(), None);
    for kind in ["aligned", "orthogonal"] {
        let source = format!("(kicad_pcb(dimension(type {kind})(pts(xy -2147 0)(xy 2147 0))))");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(
            view.dimensions()
                .next()
                .unwrap()
                .unwrap()
                .resolved_measurement_mm()
                .is_err()
        );
    }
    for token in ["1.5", "\"1\"", "0 extra", "0 (nested)"] {
        let source = format!(
            "(kicad_pcb(dimension(type orthogonal)(orientation {token})(orientation 1)(pts(xy 0 0)(xy 3 4))))"
        );
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.dimensions().next().unwrap().is_err());
    }
    for points in [
        "(xy \"0\" 0)(xy 1 2)",
        "(xy 0 0 extra)(xy 1 2)",
        "(xy 0 nan)(xy 1 2)",
        "(xy 0 0)",
    ] {
        let source = format!("(kicad_pcb(dimension(type orthogonal)(pts{points})))");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.dimensions().next().unwrap().is_err());
    }
}

#[test]
fn dimension_source_ordered_override_last_scalar_and_malformed_precedence() {
    for (declarations, expected) in [
        (r#"(format(override_value "OLD")(override_value ""))"#, ""),
        (
            r#"(format(override_value ""))(format(override_value "NEW"))"#,
            "NEW",
        ),
        ("(format(override_value 42)(override_value bare))", "bare"),
    ] {
        let source =
            format!("(kicad_pcb(dimension(type aligned)(pts(xy 0 0)(xy 3 4)){declarations}))");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert_eq!(
            view.dimensions()
                .next()
                .unwrap()
                .unwrap()
                .format
                .override_value
                .as_deref(),
            Some(expected)
        );
    }
    for bad in ["", r#""a" extra"#, "(nested)"] {
        let source = format!(
            r#"(kicad_pcb(dimension(type aligned)(pts(xy 0 0)(xy 3 4))(format(override_value {bad})(override_value "NEW"))))"#
        );
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.dimensions().next().unwrap().is_err());
    }
}
