use kicad_monkey_core::{
    KiCadColor, ParsedSchematicDefinition, SchematicCarrierIssueKind, SchematicDocument,
    SchematicPoint, SchematicWireGeometryOmissionReason, SchematicWireLineStyle,
    SourceBundleErrorKind,
};

fn document(rows: &str) -> SchematicDocument {
    SchematicDocument::parse_named("board.kicad_sch", format!("(kicad_sch {rows})")).unwrap()
}
fn p(x_iu: i64, y_iu: i64) -> SchematicPoint {
    SchematicPoint { x_iu, y_iu }
}

#[test]
fn original_rows_keep_exact_ranges_kind_ordinals_and_independent_uuid_spelling() {
    let rows = [
        r#"(wire (pts (xy 1 2) (xy 3 4)) (uuid " Native-A "))"#,
        r#"(junction (at 3 4) (uuid ""))"#,
        r#"(wire (pts (xy 3 4) (xy 5 6)))"#,
    ];
    let document = document(&format!(
        "{} (ignored (wire (pts))) {} {}",
        rows[0], rows[1], rows[2]
    ));
    let view = document.connection_sources().unwrap();
    assert_eq!((view.wire_count(), view.junction_count()), (2, 1));
    for (i, expected) in [(0, rows[0]), (1, rows[2])] {
        let row = view.wire(i).unwrap();
        assert_eq!(row.form.ordinal, i);
        assert_eq!(row.form.source, expected);
        assert_eq!(&document.source()[row.form.source_range], expected);
    }
    assert_eq!(
        view.wire(0).unwrap().uuid.unwrap().as_deref(),
        Some(" Native-A ")
    );
    assert_eq!(view.wire(1).unwrap().uuid.unwrap(), None);
    let row = view.junction(0).unwrap();
    assert_eq!(row.uuid.unwrap().as_deref(), Some(""));
    assert_eq!(row.form.source, rows[1]);
    assert_eq!(row.at.unwrap(), p(30_000, 40_000));
    assert!(view.wire(2).is_none());
    assert!(view.junction(1).is_none());
}

#[test]
fn exact_decimal_points_and_raw_stroke_defaults_are_not_renderer_values() {
    let document = document(
        r#"
      (wire (pts (xy 0.00005 -0.00015) (xy 1e-3 2.34565)))
      (wire (pts (xy 0 0) (xy 1 1)) (stroke))
      (wire (pts (xy 0 0) (xy 1 1)) (stroke (width 0) (type default) (color 0 0 0 0)))
      (wire (pts (xy 0 0) (xy 1 1)) (stroke (width -0.2) (type solid) (color 12 34 56 0.25)))"#,
    );
    let view = document.connection_sources().unwrap();
    assert_eq!(
        view.wire(0).unwrap().points.unwrap(),
        [p(0, -2), p(10, 23_456)]
    );
    assert_eq!(view.wire(0).unwrap().stroke.unwrap(), None);
    let empty = view.wire(1).unwrap().stroke.unwrap().unwrap();
    assert_eq!(
        (empty.width_iu, empty.style, empty.color),
        (None, None, None)
    );
    let default = view.wire(2).unwrap().stroke.unwrap().unwrap();
    assert_eq!(default.width_iu, Some(0));
    assert_eq!(default.style, Some(SchematicWireLineStyle::Default));
    assert_eq!(
        default.color,
        Some(KiCadColor {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0.
        })
    );
    let custom = view.wire(3).unwrap().stroke.unwrap().unwrap();
    assert_eq!(custom.width_iu, Some(-2_000));
    assert_eq!(
        custom.color,
        Some(KiCadColor {
            red: 12,
            green: 34,
            blue: 56,
            alpha: 0.25
        })
    );
}

#[test]
fn all_native_stroke_tokens_remain_distinct() {
    for (token, expected) in [
        ("default", SchematicWireLineStyle::Default),
        ("solid", SchematicWireLineStyle::Solid),
        ("dash", SchematicWireLineStyle::Dash),
        ("dot", SchematicWireLineStyle::Dot),
        ("dash_dot", SchematicWireLineStyle::DashDot),
        ("dash_dot_dot", SchematicWireLineStyle::DashDotDot),
    ] {
        let document = document(&format!(
            "(wire (pts (xy 0 0) (xy 1 1)) (stroke (type {token})))"
        ));
        assert_eq!(
            document
                .connection_sources()
                .unwrap()
                .wire(0)
                .unwrap()
                .stroke
                .unwrap()
                .unwrap()
                .style,
            Some(expected)
        );
    }
}

#[test]
fn bad_stroke_or_uuid_does_not_erase_geometry_or_neighboring_records() {
    for bad in [
        "stray",
        "stray (width 1)",
        "(width (nested) 1)",
        "(width 1 2)",
        "(type future)",
        "(type dash) (type dot)",
        "(color 256 0 0 1)",
        "(color 0 0 0 2)",
    ] {
        let document = document(&format!(
            r#"(wire (uuid "kept") (pts (xy 0 0) (xy 1 1)) (stroke {bad})) (wire (pts (xy 1 1) (xy 2 2)))"#
        ));
        let view = document.connection_sources().unwrap();
        let row = view.wire(0).unwrap();
        assert!(row.stroke.is_err(), "{bad}");
        assert_eq!(row.uuid.unwrap().as_deref(), Some("kept"));
        assert_eq!(row.points.unwrap(), [p(0, 0), p(10_000, 10_000)]);
        assert!(view.wire(1).unwrap().points.is_ok());
    }
    for bad in ["(uuid (bad))", "(uuid A B)", "(uuid A) (uuid B)"] {
        let document = document(&format!("(wire {bad} (pts (xy 0 0) (xy 1 1)))"));
        let row = document.connection_sources().unwrap().wire(0).unwrap();
        assert!(row.uuid.is_err(), "{bad}");
        assert!(row.points.is_ok());
        assert_eq!(row.stroke.unwrap(), None);
    }
}

#[test]
fn checked_wire_shape_never_reinterprets_missing_nested_or_surplus_points() {
    for bad in [
        "",
        "(pts)",
        "(pts (xy 1 2))",
        "(pts (xy 1 2) (xy 3 4) (xy 5 6))",
        "(pts (xy (bad) 1 2) (xy 3 4))",
        "(pts stray (xy 1 2) (xy 3 4))",
        "(pts (xy 1 2 3) (xy 3 4))",
    ] {
        let document = document(&format!("(wire (uuid A) {bad})"));
        let row = document.connection_sources().unwrap().wire(0).unwrap();
        assert!(row.points.is_err(), "{bad}");
        assert_eq!(row.uuid.unwrap().as_deref(), Some("A"));
    }
}

#[test]
fn junction_presentation_errors_are_independent_of_native_position_and_uuid() {
    let document = document(
        r#"(junction (at -1 2) (uuid " ") (diameter (bad) 2) (color 1 2 3 0.5))
      (junction (at 0 0) (diameter 0) (color 0 0 0 0)) (junction)"#,
    );
    let view = document.connection_sources().unwrap();
    let first = view.junction(0).unwrap();
    assert_eq!(first.at.unwrap(), p(-10_000, 20_000));
    assert_eq!(first.uuid.unwrap().as_deref(), Some(" "));
    assert!(first.diameter_iu.is_err());
    assert_eq!(first.color.unwrap().unwrap().alpha, 0.5);
    assert_eq!(view.junction(1).unwrap().diameter_iu.unwrap(), Some(0));
    assert!(view.junction(2).unwrap().at.is_err());
}

const VALID: &str = r#"(kicad_sch (version 20250114) (uuid ROOT) (paper "A4")
  (symbol (lib_id "Demo:Part") (at 1 2 0) (uuid PART)
    (property "Reference" "U1") (property "Value" "survives"))
  (wire (pts (xy 1 2) (xy 3 4)) (uuid Good)))"#;

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test validates read-only import retention across malformed and valid siblings"
)]
fn import_read_only_retains_original_bad_rows_and_valid_noncarrier_siblings() {
    let source = VALID.replace("(wire (pts", "(wire (pts (xy bad 1) (xy 2 3)) (uuid BadWire))\n(junction (at bad 0) (uuid BadDot))\n(wire (pts");
    assert!(SchematicDocument::parse_named("board.kicad_sch", source.clone()).is_err());
    assert!(ParsedSchematicDefinition::parse_named("board.kicad_sch", &source).is_err());
    let read =
        SchematicDocument::parse_named_for_import_read_only("board.kicad_sch", source.clone())
            .unwrap();
    assert_eq!(read.document.source(), source);
    assert!(read.document.definition().is_err());
    assert_eq!(read.definition.symbols.len(), 1);
    assert_eq!(read.definition.symbols[0].properties[1].value, "survives");
    assert_eq!(read.document.paper().unwrap().size, "A4");
    assert_eq!(read.definition.wires.len(), 1);
    assert!(read.definition.junctions.is_empty());
    assert_eq!(read.carrier_issues.len(), 2);
    assert_eq!(
        (read.carrier_issues[0].kind, read.carrier_issues[0].ordinal),
        (SchematicCarrierIssueKind::Wire, 0)
    );
    assert_eq!(
        (read.carrier_issues[1].kind, read.carrier_issues[1].ordinal),
        (SchematicCarrierIssueKind::Junction, 0)
    );
    for (issue, expected) in read.carrier_issues.iter().zip([
        "(wire (pts (xy bad 1) (xy 2 3)) (uuid BadWire))",
        "(junction (at bad 0) (uuid BadDot))",
    ]) {
        assert_eq!(&source[issue.source_range.clone()], expected);
        let start = source.find(expected).unwrap();
        assert_eq!(issue.source_range, start..start + expected.len());
    }
    let view = read.document.connection_sources().unwrap();
    assert!(view.wire(0).unwrap().points.is_err());
    assert_eq!(view.wire(1).unwrap().uuid.unwrap().as_deref(), Some("Good"));
    assert!(view.junction(0).unwrap().at.is_err());
    assert_eq!(read.document.symbol_sources().unwrap().placed_count(), 1);
}

#[test]
fn import_document_and_clone_refuse_save_and_all_mutations_even_noops() {
    let read = SchematicDocument::parse_named_for_import_read_only("board.kicad_sch", VALID.into())
        .unwrap();
    assert!(read.carrier_issues.is_empty());
    assert_eq!(
        read.definition,
        SchematicDocument::parse_named("board.kicad_sch", VALID.into())
            .unwrap()
            .definition()
            .unwrap()
    );
    for mut document in [read.document.clone(), read.document] {
        let mut output = Vec::new();
        assert!(document.write_to(&mut output).is_err());
        assert!(output.is_empty());
        assert!(
            document
                .set_symbol_property("PART", "Value", "survives")
                .is_err()
        );
        assert!(
            document
                .upsert_symbol_property("PART", "Value", "survives")
                .is_err()
        );
        assert!(document.remove_symbol_property("PART", "Missing").is_err());
        assert_eq!(document.source(), VALID);
    }
    let mut strict = SchematicDocument::parse(VALID.into()).unwrap();
    assert!(
        !strict
            .set_symbol_property("PART", "Value", "survives")
            .unwrap()
    );
    assert!(strict.write_to(Vec::new()).is_ok());
}

#[test]
fn import_recovery_keeps_root_and_other_carrier_errors_and_existing_path_policy() {
    for bad in [
        "(kicad_sch",
        "(wrong)",
        "(kicad_sch)(kicad_sch)",
        "(kicad_sch (bus (pts (xy bad 1) (xy 2 3))))",
        "(kicad_sch (no_connect (at bad 1)))",
    ] {
        assert!(
            SchematicDocument::parse_named_for_import_read_only("board.kicad_sch", bad.into())
                .is_err(),
            "{bad}"
        );
    }
    // Named standalone documents currently retain caller path labels verbatim;
    // import opening must not invent stricter path selection or discovery.
    let path = "../escape.kicad_sch";
    let strict = SchematicDocument::parse_named(path, VALID.into()).unwrap();
    let imported = SchematicDocument::parse_named_for_import_read_only(path, VALID.into()).unwrap();
    assert_eq!(imported.document.source_path(), strict.source_path());
    assert_eq!(imported.document.source_path(), path);
    assert_eq!(imported.definition, strict.definition().unwrap());
    assert!(imported.carrier_issues.is_empty());
}

#[test]
fn selected_wire_geometry_uses_original_ordinals_and_exact_source_containment() {
    let source = r#"(kicad_sch
      (wire (pts (xy bad 0) (xy 1 1)))
      (wire (pts (xy 0 0) (xy 10 0)))
      (wire (pts (xy 0 0) (xy 10 10)))
      (wire (pts (xy 5 0) (xy 5 0)))
      (wire (pts (xy 5 0) (xy 15 0))))"#;
    let read =
        SchematicDocument::parse_named_for_import_read_only("geometry.kicad_sch", source.into())
            .unwrap();
    let view = read.document.connection_sources().unwrap();
    let index = view.wire_geometry_index(&[3, 2, 0, 1]).unwrap();
    assert_eq!(index.containing(p(0, 0)).unwrap(), vec![1, 2]);
    assert_eq!(index.containing(p(50_000, 0)).unwrap(), vec![1]);
    assert_eq!(index.containing(p(50_000, 50_000)).unwrap(), vec![2]);
    assert!(index.containing(p(50_000, 50_001)).unwrap().is_empty());
    assert!(
        index.containing(p(125_000, 0)).unwrap().is_empty(),
        "unselected wire4 grants no incidence"
    );
    assert_eq!(index.omissions().len(), 2);
    assert_eq!(index.omissions()[0].ordinal, 0);
    assert!(matches!(
        index.omissions()[0].reason,
        SchematicWireGeometryOmissionReason::Malformed(_)
    ));
    assert_eq!(index.omissions()[1].ordinal, 3);
    assert_eq!(
        index.omissions()[1].reason,
        SchematicWireGeometryOmissionReason::ZeroLength
    );
    assert_eq!(view.wire_geometry_index(&[1]).unwrap().omissions(), &[]);
    assert!(
        view.wire_geometry_index(&[])
            .unwrap()
            .containing(p(0, 0))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn wire_geometry_selector_errors_are_caller_contract_failures() {
    let document = document("(wire (pts (xy 0 0) (xy 10 0)))");
    let view = document.connection_sources().unwrap();
    for selectors in [&[0, 0][..], &[1][..], &[usize::MAX][..]] {
        let error = view.wire_geometry_index(selectors).unwrap_err();
        assert_eq!(error.kind, SourceBundleErrorKind::Contract);
    }
}

#[test]
fn wire_geometry_preserves_checked_exact_arithmetic_failure() {
    let document = document(
        "(wire (pts (xy -922337203685477.5808 -922337203685477.5808) (xy 922337203685477.5807 922337203685477.5807)))",
    );
    let index = document
        .connection_sources()
        .unwrap()
        .wire_geometry_index(&[0])
        .unwrap();
    let error = index.containing(p(i64::MAX, i64::MAX)).unwrap_err();
    assert_eq!(error.kind, SourceBundleErrorKind::Schematic);
    assert!(error.message.contains("cross product overflows"));
}
