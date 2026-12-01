use kicad_monkey_core::{
    SchematicDocument, SchematicPoint, SchematicWireGeometryOmissionReason, SourceBundleErrorKind,
    native_loaded_library_pin_point,
};

fn document(rows: &str) -> SchematicDocument {
    SchematicDocument::parse_named_for_import_read_only(
        "native.kicad_sch",
        format!("(kicad_sch {rows})"),
    )
    .unwrap()
    .document
}
fn p(x: i64, y: i64) -> SchematicPoint {
    SchematicPoint { x_iu: x, y_iu: y }
}

#[test]
fn binary_native_scaling_clamp_and_signed_half_cases_do_not_change_exact_source_queries() {
    for (value, expected, clamped) in [
        ("0.00025", 3, false),
        ("-0.00025", -3, false),
        ("0.00024999999999999995", 2, false),
        ("0.00025000000000000006", 3, false),
        ("20.00005", 200001, false),
        ("-20.00005", -200001, false),
        ("1e10", 1518485687, true),
        ("-1e10", -1518485687, true),
        ("1e308", 1518485687, true),
    ] {
        let doc = document(&format!("(wire(pts(xy {value} 0)(xy 1 1))(uuid Native))"));
        let view = doc.connection_sources().unwrap();
        let loaded = view.native_loaded_wire(0).unwrap();
        let point = loaded.points.unwrap()[0];
        assert_eq!(point.at, p(expected, 0), "{value}");
        assert_eq!(point.clamped, clamped, "{value}");
        assert!(point.normalized, "{value}");
        assert_eq!(loaded.source.form.ordinal, 0);
        assert_eq!(loaded.source.uuid.unwrap().as_deref(), Some("Native"));
        assert_eq!(
            &doc.source()[loaded.source.form.source_range.clone()],
            loaded.source.form.source
        );
        if value == "0.00025" {
            assert_eq!(view.wire(0).unwrap().points.unwrap()[0], p(2, 0));
        }
        if value == "1e308" {
            assert!(view.wire(0).unwrap().points.is_err());
        }
    }
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test verifies native wire indexing and zero-length reporting in one fixture"
)]
fn native_wire_index_uses_normalized_original_rows_and_reports_native_zero_length() {
    let doc = document(
        "(wire(pts(xy 0 0)(xy 0.00025 0))(uuid A))
      (wire(pts(xy 0.0003 0)(xy 0.001 0))(uuid B))
      (wire(pts(xy 0.00025 0)(xy 0.0003 0))(uuid Collapsed))
      (wire(pts(xy bad 0)(xy 1 0))(uuid Bad))
      (junction(at 0.00025 0)(diameter 0.00025)(uuid J))",
    );
    let view = doc.connection_sources().unwrap();
    let index = view
        .native_loaded_wire_geometry_index(&[3, 2, 1, 0])
        .unwrap();
    let dot = view.native_loaded_junction(0).unwrap();
    assert_eq!(dot.at.unwrap().at, p(3, 0));
    assert_eq!(dot.diameter_iu.unwrap().unwrap().iu, 3);
    assert_eq!(dot.source.at.unwrap(), p(2, 0));
    assert_eq!(index.containing(p(3, 0)).unwrap(), vec![0, 1]);
    assert_eq!(
        index
            .omissions()
            .iter()
            .map(|o| o.ordinal)
            .collect::<Vec<_>>(),
        vec![2, 3]
    );
    assert!(matches!(
        index.omissions()[0].reason,
        SchematicWireGeometryOmissionReason::ZeroLength
    ));
    assert!(matches!(
        index.omissions()[1].reason,
        SchematicWireGeometryOmissionReason::Malformed(_)
    ));
    for selectors in [vec![0, 0], vec![4]] {
        assert_eq!(
            view.native_loaded_wire_geometry_index(&selectors)
                .unwrap_err()
                .kind,
            SourceBundleErrorKind::Contract
        );
    }
    // The unchanged exact reader has its own distinct point realization.
    assert_eq!(
        view.wire_geometry_index(&[0, 1])
            .unwrap()
            .containing(p(2, 0))
            .unwrap(),
        vec![0]
    );
    let doc = document(
        "(wire(pts(xy 0 0)(xy 1 0))(stroke(width 0.00025)(type solid)))
      (wire(pts(xy 0 1)(xy 1 1))(stroke(width 1e10)(type solid)))
      (junction(at 1 1)(diameter 1e10))",
    );
    let view = doc.connection_sources().unwrap();
    assert_eq!(
        view.native_loaded_wire(0)
            .unwrap()
            .width_iu
            .unwrap()
            .unwrap()
            .iu,
        3
    );
    assert_eq!(
        view.wire(0).unwrap().stroke.unwrap().unwrap().width_iu,
        Some(2)
    );
    assert_eq!(
        view.native_loaded_wire(1)
            .unwrap()
            .width_iu
            .unwrap()
            .unwrap()
            .iu,
        i64::from(i32::MAX)
    );
    assert_eq!(
        view.native_loaded_junction(0)
            .unwrap()
            .diameter_iu
            .unwrap()
            .unwrap()
            .iu,
        1518485687
    );
}

#[test]
fn native_placement_and_library_constituents_round_before_pose_composition() {
    let doc = document("(symbol(lib_id Demo:Part)(uuid Placed)(at 20.00005 10 0)(unit 1))");
    let view = doc.symbol_sources().unwrap();
    let pose = view.native_loaded_pose(0).unwrap().unwrap();
    let pin = kicad_monkey_core::sexpr::parse("(pin passive line(at 0.00005 0 0))").unwrap();
    let local = native_loaded_library_pin_point(&pin).unwrap();
    assert_eq!(pose.position.at, p(200001, 100000));
    assert_eq!(local.at, p(1, 0));
    assert_eq!(pose.place_library_pin(local).unwrap().at, p(200002, 100000));
    let pin = kicad_monkey_core::sexpr::parse("(pin passive line(at 1 2 0))").unwrap();
    let local = native_loaded_library_pin_point(&pin).unwrap();
    for (angle, mirror, x, y) in [
        (0, "", 11, 18),
        (90, "", 8, 19),
        (180, "", 9, 22),
        (270, "", 12, 21),
        (0, "(mirror x)", 11, 22),
        (90, "(mirror x)", 8, 21),
        (180, "(mirror x)", 9, 18),
        (270, "(mirror x)", 12, 19),
        (0, "(mirror y)", 9, 18),
        (90, "(mirror y)", 12, 19),
        (180, "(mirror y)", 11, 22),
        (270, "(mirror y)", 8, 21),
    ] {
        let doc = document(&format!(
            "(symbol(lib_id Demo:Part)(uuid P)(at 10 20 {angle}){mirror}(unit 1))"
        ));
        let view = doc.symbol_sources().unwrap();
        assert_eq!(
            view.native_loaded_pose(0)
                .unwrap()
                .unwrap()
                .place_library_pin(local)
                .unwrap()
                .at,
            p(x * 10000, y * 10000)
        );
    }
    let doc = document("(symbol(lib_id Demo:Part)(uuid P)(at 10 20 90.5)(unit 1))");
    let view = doc.symbol_sources().unwrap();
    let point = view
        .native_loaded_pose(0)
        .unwrap()
        .unwrap()
        .place_library_pin(local)
        .unwrap();
    assert_eq!(point.at, p(80000, 190000));
    assert!(point.normalized);
    let doc = document("(symbol(lib_id Demo:Part)(uuid P)(mirror x)(at 10 20 0)(unit 1))");
    let view = doc.symbol_sources().unwrap();
    let point = view
        .native_loaded_pose(0)
        .unwrap()
        .unwrap()
        .place_library_pin(local)
        .unwrap();
    assert_eq!(
        point.at,
        p(110000, 180000),
        "native at overwrites preceding mirror"
    );
    assert!(point.normalized);
}

#[test]
fn native_fact_shapes_are_checked_locally_and_undefined_composition_does_not_guess() {
    for form in [
        "(pin passive line(at 1 2))",
        "(pin passive line(at 1 2 0 extra))",
        "(pin passive line(at 1 2 0)(at 3 4 0))",
        r#"(pin passive line(at "1" 2 0))"#,
    ] {
        let pin = kicad_monkey_core::sexpr::parse(form).unwrap();
        assert!(native_loaded_library_pin_point(&pin).is_err(), "{form}");
    }
    let pin = kicad_monkey_core::sexpr::parse("(pin passive line(at 1e10 0 0))").unwrap();
    let local = native_loaded_library_pin_point(&pin).unwrap();
    let doc = document("(symbol(lib_id Demo:Part)(uuid P)(at 1e10 0 0)(unit 1))");
    let view = doc.symbol_sources().unwrap();
    assert!(
        view.native_loaded_pose(0)
            .unwrap()
            .unwrap()
            .place_library_pin(local)
            .is_err()
    );
    let doc = document(
        "(wire(pts(xy (bad) 0)(xy 1 1))(uuid Bad)) (wire(pts(xy 0 0)(xy 1 1))(uuid Good))
      (junction(at 1 1)(diameter bad)(uuid Dot))",
    );
    let view = doc.connection_sources().unwrap();
    assert!(view.native_loaded_wire(0).unwrap().points.is_err());
    assert!(view.native_loaded_wire(1).unwrap().points.is_ok());
    let dot = view.native_loaded_junction(0).unwrap();
    assert_eq!(dot.at.unwrap().at, p(10000, 10000));
    assert!(dot.diameter_iu.is_err());
    assert_eq!(dot.source.uuid.unwrap().as_deref(), Some("Dot"));
}
