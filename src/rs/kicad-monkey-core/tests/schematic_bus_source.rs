//! Original byte/text entry points; native10.0.5 source, not renderer/legacy
//! BusBuilder output, supplies the asserted contact and member-name properties.
use kicad_monkey_core::schematic_bus_source::*;
use kicad_monkey_core::{SchematicDocument, SchematicPoint, SourceBundleErrorKind};

fn document(rows: &str) -> SchematicDocument {
    let source = format!("(kicad_sch(version 20250114)(uuid Root)(paper A4)(lib_symbols){rows})");
    // Exercise the public byte-reader boundary, with no bundle/project sidecar.
    SchematicDocument::from_named_reader("bus-source.kicad_sch", source.as_bytes()).unwrap()
}
fn bus(key: &str, a: (i64, i64), b: (i64, i64)) -> String {
    format!(
        "(bus{key}(pts(xy {} {})(xy {} {}))(stroke(width 0.2)(type solid)))",
        a.0, a.1, b.0, b.1
    )
}
fn wire(a: (i64, i64), b: (i64, i64)) -> String {
    format!("(wire(pts(xy {} {})(xy {} {})))", a.0, a.1, b.0, b.1)
}
fn label(kind: &str, key: &str, name: &str, x: i64, y: i64) -> String {
    format!("({kind} \"{name}\"(uuid {key})(at {x} {y} 0))")
}
fn fixture() -> String {
    bus("(uuid Bus)", (0, 0), (10, 0)) + &label("label", "Vector", "D[3..0]", 0, 0)
}

#[test]
fn original_alias_declarations_preserve_empty_order_duplicate_and_cyclic_raw_expressions() {
    let source = document(
        r#"(bus_alias ""(members "" "A" "A" "D[0..2147483647]" " ../path\\name "))
       (bus_alias "Same"(members "A" "B"))(bus_alias "Same"(members "B" "A"))
       (bus_alias "A"(members "B"))(bus_alias "B"(members "A"))
       (label "NeverDeclared{X Y}"(at 1 2 0))"#,
    );
    let view = source
        .bus_alias_declarations(SchematicBusSourceLimits {
            max_vector_width: 0,
            ..Default::default()
        })
        .unwrap();
    assert!(view.belongs_to(&source));
    assert_eq!(view.records().len(), 5);
    for (ordinal, row) in view.records().iter().enumerate() {
        assert_eq!(
            row.selector,
            SchematicBusSourceSelector {
                kind: SchematicBusSourceKind::Alias,
                ordinal
            }
        );
        assert_eq!(row.form.ordinal, ordinal);
        assert_eq!(
            &source.source()[row.form.source_range.clone()],
            row.form.source
        );
    }
    assert_eq!(view.records()[0].name.as_ref().unwrap(), "");
    assert_eq!(
        view.records()[0].member_expressions.as_ref().unwrap(),
        &vec!["", "A", "A", "D[0..2147483647]", " ../path\\name "]
    );
    assert_eq!(view.records()[1].name.as_ref().unwrap(), "Same");
    assert_eq!(view.records()[2].name.as_ref().unwrap(), "Same");
    assert_eq!(
        view.records()[1].member_expressions.as_ref().unwrap(),
        &vec!["A", "B"]
    );
    assert_eq!(
        view.records()[2].member_expressions.as_ref().unwrap(),
        &vec!["B", "A"]
    );
    assert_eq!(
        view.records()[3].member_expressions.as_ref().unwrap(),
        &vec!["B"]
    );
    assert_eq!(
        view.records()[4].member_expressions.as_ref().unwrap(),
        &vec!["A"]
    );
}

#[test]
fn malformed_alias_facets_preserve_original_slots_names_and_valid_siblings() {
    let source = document(
        r#"(bus_alias "Keep"(members (nested "A")))
        (bus_alias "Trailing"(members "X") "extra")
        (bus_alias "Duplicate"(members "A")(members "B"))
        (bus_alias "Empty"(members))"#,
    );
    let view = source.bus_alias_declarations(Default::default()).unwrap();
    assert_eq!(view.records().len(), 4);
    for (ordinal, name) in ["Keep", "Trailing", "Duplicate"].into_iter().enumerate() {
        let row = &view.records()[ordinal];
        assert_eq!(row.selector.ordinal, ordinal);
        assert_eq!(row.name.as_ref().unwrap(), name);
        assert_eq!(
            row.member_expressions.as_ref().unwrap_err().kind,
            SourceBundleErrorKind::Schematic
        );
    }
    assert!(
        view.records()[3]
            .member_expressions
            .as_ref()
            .unwrap()
            .is_empty()
    );

    // The existing public opener rejects a quoted structural members header
    // before an original-declaration view can be requested. Do not mistake that
    // document-level boundary for a locally recoverable member facet.
    let quoted = r#"(kicad_sch(version 20250114)(uuid Root)(paper A4)(lib_symbols)
        (bus_alias "Quoted"("members" "X")))"#;
    let error = SchematicDocument::from_named_reader("quoted-members.kicad_sch", quoted.as_bytes())
        .unwrap_err();
    assert_eq!(error.kind, SourceBundleErrorKind::Schematic);
    assert_eq!(
        error.source_path.as_deref(),
        Some("quoted-members.kicad_sch")
    );
    assert_eq!(
        error.message,
        "selected schematic form has an invalid header"
    );
}

#[test]
fn alias_declaration_queries_check_exact_ownership_and_allocation_caps() {
    let source = document(r#"(bus_alias "A"(members "D[0..2147483647]"))"#);
    let equal = document(r#"(bus_alias "A"(members "D[0..2147483647]"))"#);
    let view = source.bus_alias_declarations(Default::default()).unwrap();
    assert!(!view.belongs_to(&equal));
    for limits in [
        SchematicBusSourceLimits {
            max_source_bytes: 0,
            ..Default::default()
        },
        SchematicBusSourceLimits {
            max_scan_bytes: 0,
            ..Default::default()
        },
        SchematicBusSourceLimits {
            max_list_forms: 0,
            ..Default::default()
        },
        SchematicBusSourceLimits {
            max_depth: 0,
            ..Default::default()
        },
        SchematicBusSourceLimits {
            max_expanded_slots: 0,
            ..Default::default()
        },
        SchematicBusSourceLimits {
            max_work: 0,
            ..Default::default()
        },
    ] {
        assert_eq!(
            source.bus_alias_declarations(limits).unwrap_err().kind,
            SourceBundleErrorKind::ResourceLimit
        );
    }
    assert!(
        document("(label \"Inline{A B}\"(at 1 2 0))")
            .bus_alias_declarations(Default::default())
            .unwrap()
            .records()
            .is_empty()
    );
}

#[test]
fn authored_bus_drawing_and_literal_names_do_not_parse_or_expand_members() {
    for name in ["", "D[0..2147483647]", "D[0..", "G{A D[7..0]}", "${NAME}"] {
        let source = document(
            &(bus("(uuid Exact/Bus)", (0, 0), (10, 0)) + &label("label", "Name", name, 0, 0)),
        );
        let result = source
            .authored_bus_sources(SchematicBusSourceLimits {
                max_vector_width: 0,
                ..Default::default()
            })
            .unwrap();
        assert!(result.belongs_to(&source));
        assert!(result.groups().is_empty());
        assert!(result.member_name_links().is_empty());
        assert_eq!(result.authored_groups().len(), 1);
        assert_eq!(result.authored_groups()[0].buses.len(), 1);
        assert_eq!(result.authored_groups()[0].labels.len(), 1);
        let original = result
            .record(SchematicBusSourceSelector {
                kind: SchematicBusSourceKind::LocalLabel,
                ordinal: 0,
            })
            .unwrap()
            .label
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        assert_eq!(original.text, name);
        assert!(original.vector.is_none());
    }
}

#[test]
fn unlabeled_authored_bus_keeps_identity_stroke_and_explicit_geometry() {
    let source = document(&bus("(uuid Bus/Exact)", (1, 2), (9, 7)));
    let result = source.authored_bus_sources(Default::default()).unwrap();
    assert_eq!(result.authored_groups().len(), 1);
    assert!(result.authored_groups()[0].labels.is_empty());
    let row = &result.records()[0];
    assert_eq!(row.uuid.as_ref().unwrap().as_deref(), Some("Bus/Exact"));
    assert_eq!(
        row.stroke.as_ref().unwrap().as_ref().unwrap().width_iu,
        Some(2_000)
    );
    let Some(SchematicBusGeometry::Line(points)) = row.geometry.as_ref().unwrap() else {
        panic!("line facts")
    };
    assert_eq!((points[0].at.x_iu, points[0].at.y_iu), (10_000, 20_000));
    assert_eq!((points[1].at.x_iu, points[1].at.y_iu), (90_000, 70_000));
    assert!(!result.belongs_to(&document(&bus("(uuid Bus/Exact)", (1, 2), (9, 7)))));
}

#[test]
fn authored_crossings_keep_native_topology_and_independent_entry_veto() {
    let rows = bus("(uuid A)", (0, 0), (10, 0)) + &bus("(uuid B)", (5, -5), (5, 5));
    let source = document(&rows);
    let result = source.authored_bus_sources(Default::default()).unwrap();
    assert_eq!(
        result.authored_groups().len(),
        2,
        "plain crossings do not create a junction"
    );
    let source =
        document(&(rows + "(junction(uuid J)(at 5 0))(bus_entry(uuid E)(at 2 0)(size 1 1))"));
    let result = source.authored_bus_sources(Default::default()).unwrap();
    assert_eq!(result.authored_groups().len(), 1);
    assert_eq!(result.junctions()[0].role, SchematicBusJunctionRole::Bus);
    assert_eq!(
        result.entry_artwork()[0].role,
        SchematicBusEntryArtworkRole::NativeBusVeto { endpoint: 0 }
    );
}

#[test]
fn no_entry_remote_cross_scope_and_secondary_literal_names_keep_the_same_member_links() {
    let rows = fixture()
        + &label("label", "Remote", "D0", 20, 20)
        + &label("global_label", "Global", "D1", 30, 20)
        + &label("hierarchical_label", "Hier", "D2", 40, 20);
    let source = document(&rows);
    let result = source.standalone_bus_sources(Default::default()).unwrap();
    assert!(result.issues().is_empty(), "{:?}", result.issues());
    assert_eq!(result.groups().len(), 1);
    let vector = &result.groups()[0].vector;
    assert_eq!(
        (vector.low_index, vector.high_index, vector.width),
        (0, 3, 4)
    );
    assert_eq!((vector.written_first, vector.written_last), (3, 0));
    assert_eq!(
        result
            .member_name_links()
            .iter()
            .map(|link| link.index)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert!(result.entry_artwork().is_empty());
    assert!(result.belongs_to(&source));
    assert!(!result.belongs_to(&document(&rows)));
    let marked = document(&(rows + "(bus_entry(uuid Entry)(at 2 0)(size 1 1))"));
    let marked = marked.standalone_bus_sources(Default::default()).unwrap();
    assert_eq!(marked.groups()[0].vector, vector.clone());
    assert_eq!(
        marked
            .member_name_links()
            .iter()
            .map(|link| (link.provider, link.scalar_label, link.index))
            .collect::<Vec<_>>(),
        result
            .member_name_links()
            .iter()
            .map(|link| (link.provider, link.scalar_label, link.index))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        marked.entry_artwork()[0].role,
        SchematicBusEntryArtworkRole::NativeBusVeto { endpoint: 0 }
    );
}

#[test]
fn graphical_entries_have_no_member_selector_and_wrong_names_never_invent_one() {
    for entry in [
        "(bus_entry(uuid E)(at 2 0)(size 1 1))",
        "(bus_entry(uuid E)(at 3 1)(size -1 -1))",
    ] {
        let doc = document(&(fixture() + entry + &label("label", "Wrong", "WRONG", 3, 1)));
        let result = doc.standalone_bus_sources(Default::default()).unwrap();
        assert_eq!(result.groups().len(), 1);
        assert_eq!(result.entry_artwork().len(), 1);
        assert!(result.member_name_links().is_empty());
        assert!(result.issues().is_empty(), "{:?}", result.issues());
        let SchematicBusGeometry::Entry(points) = result
            .records()
            .iter()
            .find(|row| row.selector.kind == SchematicBusSourceKind::Entry)
            .unwrap()
            .geometry
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
        else {
            panic!("entry frame missing")
        };
        assert_eq!(result.entry_artwork()[0].endpoints[0].at, points[0].at);
        assert_eq!(result.entry_artwork()[0].endpoints[1].at, points[1].at);
    }
    let doc = document("(bus_entry(at 2 3)(size 1 1))");
    let result = doc.standalone_bus_sources(Default::default()).unwrap();
    assert_eq!(
        result.entry_artwork()[0].role,
        SchematicBusEntryArtworkRole::ElectricallyInert
    );
}

#[test]
fn entry_wire_to_wire_and_junction_interior_bridges_are_explicit_frontiers() {
    let direct = wire((-1, 0), (0, 0)) + &wire((1, 1), (2, 1)) + "(bus_entry(at 0 0)(size 1 1))";
    let interior = wire((-1, 0), (1, 0))
        + &wire((1, 1), (2, 1))
        + "(junction(at 0 0))(bus_entry(at 0 0)(size 1 1))";
    for rows in [direct, interior] {
        let doc = document(&rows);
        let result = doc.standalone_bus_sources(Default::default()).unwrap();
        assert_eq!(result.entry_artwork().len(), 1);
        assert_eq!(
            result.entry_artwork()[0].role,
            SchematicBusEntryArtworkRole::UnqualifiedConnectivity
        );
        assert!(
            result
                .issues()
                .iter()
                .any(|issue| issue.selector.kind == SchematicBusSourceKind::Entry
                    && issue.reason.contains("bridge scalar endpoints"))
        );
        assert_eq!(
            result
                .records()
                .iter()
                .filter(|row| row.selector.kind == SchematicBusSourceKind::Wire)
                .count(),
            2
        );
    }
}

#[test]
fn explicit_bus_junction_joins_an_unsplit_tee_and_is_never_a_scalar_junction() {
    let rows = fixture()
        + &bus("(uuid Branch)", (5, 0), (5, 10))
        + &label("label", "BranchVector", "D[0..3]", 5, 10);
    let disconnected = document(&rows);
    let disconnected = disconnected
        .standalone_bus_sources(Default::default())
        .unwrap();
    assert_eq!(
        disconnected.groups().len(),
        2,
        "unsplit endpoint-to-interior tee remains open"
    );
    let joined = document(&(rows + "(junction(uuid J)(at 5 0))"));
    let joined = joined.standalone_bus_sources(Default::default()).unwrap();
    assert_eq!(joined.groups().len(), 1);
    assert_eq!(joined.junctions()[0].role, SchematicBusJunctionRole::Bus);
    let site = joined.groups()[0]
        .sites
        .iter()
        .find(|site| site.authority == SchematicBusContactAuthority::Junction)
        .unwrap();
    assert_eq!(site.contacts.len(), 2);
    let interior = site
        .contacts
        .iter()
        .find(|site| site.vertex.is_none())
        .unwrap();
    assert_eq!(
        interior.parameter.numerator * 2,
        interior.parameter.denominator
    );
    assert!(!interior.tolerant);
}

#[test]
fn native_label_overlap_and_bus_end_scalar_overlap_are_kept_separate() {
    let crossed = bus("(uuid A)", (0, 0), (10, 0))
        + &bus("(uuid B)", (5, -5), (5, 5))
        + &label("label", "AtCrossing", "D[0..1]", 5, 0);
    let doc = document(&crossed);
    let result = doc.standalone_bus_sources(Default::default()).unwrap();
    assert_eq!(result.groups().len(), 1);
    assert!(result.groups()[0].sites.iter().any(|site| site.authority
        == SchematicBusContactAuthority::LabelOverlap
        && site.contacts.len() == 2));
    // A scalar wire at the ENTRY's bus end must not turn that mark into a tap
    // or a scalar bridge. The vector's provider is elsewhere.
    let doc = document(
        &(fixture()
            + &wire((2, 0), (3, 0))
            + &wire((3, 1), (4, 1))
            + "(bus_entry(uuid E)(at 2 0)(size 1 1))"),
    );
    let result = doc.standalone_bus_sources(Default::default()).unwrap();
    assert_eq!(result.entry_artwork().len(), 1);
    assert_eq!(
        result.entry_artwork()[0].role,
        SchematicBusEntryArtworkRole::NativeBusVeto { endpoint: 0 }
    );
    assert!(result.member_name_links().is_empty());
}

#[test]
fn mixed_junctions_conflicting_providers_unknown_widths_and_orphans_do_not_issue_groups() {
    let cases = [
        fixture() + &wire((5, -2), (5, 2)) + "(junction(at 5 0))",
        fixture() + &label("label", "Conflict", "X[0..3]", 10, 0),
        bus("", (0, 0), (10, 0)),
        label("label", "Orphan", "D[0..3]", 0, 0),
        bus("", (0, 0), (10, 0)) + &label("label", "Group", "CTRL{A B}", 0, 0),
        bus("", (0, 0), (10, 0)) + &label("label", "Suffix", "D[0..3]+", 0, 0),
    ];
    for rows in cases {
        let doc = document(&rows);
        let result = doc.standalone_bus_sources(Default::default()).unwrap();
        assert!(result.groups().is_empty(), "{rows}");
        assert!(!result.issues().is_empty(), "{rows}");
    }
}

#[test]
fn exact_original_rows_duplicates_keyless_identity_and_native_binary_loading_are_independent() {
    let rows = "(bus(uuid \" MiXeD \" )(pts(xy 0.00005 0)(xy 10 0)))(bus(pts(xy 10 0)(xy 20 0)))"
        .to_owned()
        + &label("label", "Same", "D[1..2]", 10, 0)
        + &label("label", "Same", "D1", 40, 20);
    let doc = document(&rows);
    let original = doc.source().to_owned();
    let result = doc.standalone_bus_sources(Default::default()).unwrap();
    let buses = result
        .records()
        .iter()
        .filter(|row| row.selector.kind == SchematicBusSourceKind::Bus)
        .collect::<Vec<_>>();
    assert_eq!(buses[0].uuid.as_ref().unwrap().as_deref(), Some(" MiXeD "));
    assert_eq!(buses[1].uuid.as_ref().unwrap(), &None);
    assert_eq!(
        (buses[0].selector.ordinal, buses[1].selector.ordinal),
        (0, 1)
    );
    let Some(SchematicBusGeometry::Line(points)) = buses[0].geometry.as_ref().unwrap() else {
        panic!("line missing")
    };
    assert_eq!(points[0].at, SchematicPoint { x_iu: 1, y_iu: 0 });
    assert!(points[0].normalized);
    for row in result.records() {
        assert_eq!(row.form.source, &original[row.form.source_range.clone()]);
    }
    assert_eq!(doc.source(), original);
    assert_eq!(result.member_name_links().len(), 1);
}

#[test]
fn resource_limits_precede_vector_member_or_contact_expansion_and_do_not_become_content() {
    let doc =
        document(&(bus("", (0, 0), (10, 0)) + &label("label", "Huge", "D[0..2147483647]", 0, 0)));
    let error = doc.standalone_bus_sources(Default::default()).unwrap_err();
    assert_eq!(error.kind, SourceBundleErrorKind::ResourceLimit);
    assert!(error.message.contains("before member allocation"));
    for limits in [
        SchematicBusSourceLimits {
            max_expanded_slots: 1,
            ..Default::default()
        },
        SchematicBusSourceLimits {
            max_work: 1,
            ..Default::default()
        },
        SchematicBusSourceLimits {
            max_list_forms: 1,
            ..Default::default()
        },
        SchematicBusSourceLimits {
            max_scan_bytes: 1,
            ..Default::default()
        },
    ] {
        let doc = document(&fixture());
        assert_eq!(
            doc.standalone_bus_sources(limits).unwrap_err().kind,
            SourceBundleErrorKind::ResourceLimit
        );
    }
}

#[test]
fn foreign_native_context_is_contract_failure_even_for_an_empty_bus_request() {
    let owner = document("");
    let other = document("");
    let view = other.power_sources(Default::default()).unwrap();
    let context = view.native_pin_context(&[]).unwrap();
    let error = owner
        .standalone_bus_sources_with_pin_context(Default::default(), &context)
        .unwrap_err();
    assert_eq!(error.kind, SourceBundleErrorKind::Contract);
}

#[test]
fn complete_selected_pin_context_is_required_and_native_pin_veto_is_independent_of_paint() {
    let library = "(symbol \"X:P\"(symbol \"P_1_1\"(pin passive line(at 0 0 90)(length 0)(name \"P\")(number \"1\"))))";
    let source = format!(
        "(kicad_sch(version 20250114)(uuid Root)(lib_symbols {library}){}(symbol(lib_id \"X:P\")(uuid Placed)(at 30 20 0)(unit 1)(property \"Reference\" \"R1\")))",
        fixture()
    );
    let doc = SchematicDocument::from_named_reader("pins.kicad_sch", source.as_bytes()).unwrap();
    let absent = doc.standalone_bus_sources(Default::default()).unwrap();
    assert!(absent.groups().is_empty());
    let power = doc.power_sources(Default::default()).unwrap();
    let context = power
        .native_pin_context(&[(
            0,
            kicad_monkey_core::SchematicPowerPinSelection {
                unit: 1,
                body_style: 1,
            },
        )])
        .unwrap();
    assert!(context.is_complete());
    let full = doc
        .standalone_bus_sources_with_pin_context(Default::default(), &context)
        .unwrap();
    assert_eq!(full.groups().len(), 1);
    assert!(full.issues().is_empty(), "{:?}", full.issues());
}

#[test]
fn directive_anchors_and_stroke_aware_get_bus_do_not_gain_scalar_authority() {
    let source = document(&(fixture() + "(directive_label(at 5 0))(junction(at 5 0.05))"));
    let result = source.standalone_bus_sources(Default::default()).unwrap();
    assert!(
        result.groups().is_empty(),
        "directive at bus is an explicit unsupported context"
    );
    assert_eq!(
        result.junctions()[0].role,
        SchematicBusJunctionRole::Unqualified
    );
    // This entry endpoint is 0.05mm from the bus centerline: native
    // GetBus(+1 + positive width/2) sees it, label HitTest(-1) does not.
    let source = document(&(fixture() + "(bus_entry(at 5 0.05)(size 1 1))"));
    let result = source.standalone_bus_sources(Default::default()).unwrap();
    assert_eq!(
        result.entry_artwork()[0].role,
        SchematicBusEntryArtworkRole::NativeBusVeto { endpoint: 0 }
    );
    assert!(result.entry_artwork()[0].bus_line_witnesses.is_empty());
    let source = document(
        "(bus(pts(xy 0 0)(xy 10 0))(stroke(width 0)))(label \"D[0..1]\"(at 0 0))(junction(at 5 20))",
    );
    let result = source.standalone_bus_sources(Default::default()).unwrap();
    assert_eq!(
        result.groups().len(),
        1,
        "exact provider needs no default pen width"
    );
    assert_eq!(
        result.junctions()[0].role,
        SchematicBusJunctionRole::Scalar,
        "20 mm is beyond the reach of any pen a bus of no width resolves to"
    );
}

#[test]
fn artwork_survives_unknown_width_and_absent_electrical_group_without_silent_bridge_claims() {
    let source = document("(bus(pts(xy 0 0)(xy 10 0)))(bus_entry(at 0 0)(size 1 1))");
    let result = source.standalone_bus_sources(Default::default()).unwrap();
    assert!(result.groups().is_empty());
    assert_eq!(
        result.entry_artwork()[0].role,
        SchematicBusEntryArtworkRole::NativeBusVeto { endpoint: 0 }
    );
    assert!(
        result
            .issues()
            .iter()
            .any(|issue| issue.selector.kind == SchematicBusSourceKind::Bus
                && issue.reason.contains("no proven fixed width"))
    );
}

#[test]
fn malformed_original_bus_context_never_silently_authorizes_a_scalar_junction() {
    for original in [
        "(bus(pts(xy 0 0)))",
        "(bus(\"pts\"(xy 0 0)(xy 10 0)))",
        "(bus(pts(xy 0 0)(xy 10 0)(xy 20 0)))",
    ] {
        let text = format!(
            "(kicad_sch(version 20250114)(uuid Root)(lib_symbols){original}(junction(at 5 0)))"
        );
        // Existing import-only opener recovery retains exact original rows.
        // This query does not reopen input rejected by that owning boundary.
        let doc = SchematicDocument::parse_named_for_import_read_only("recovery.kicad_sch", text)
            .unwrap()
            .document;
        let result = doc.standalone_bus_sources(Default::default()).unwrap();
        assert_eq!(
            result.records()[0].selector.kind,
            SchematicBusSourceKind::Bus
        );
        assert!(result.records()[0].geometry.is_err());
        assert_eq!(
            result.junctions()[0].role,
            SchematicBusJunctionRole::Unqualified
        );
        assert!(!result.issues().is_empty());
    }
    // A quoted xy header is rejected by the owning opener itself. It is not a
    // recovery fixture and must never be reopened through the checked facet.
    let quoted = "(kicad_sch(version 20250114)(uuid Root)(lib_symbols)(bus(pts(\"xy\" 0 0)(xy 10 0)))(junction(at 5 0)))";
    match SchematicDocument::parse_named_for_import_read_only(
        "quoted-role.kicad_sch",
        quoted.into(),
    ) {
        Err(error) => {
            assert_eq!(error.kind, SourceBundleErrorKind::Schematic);
            assert_eq!(
                error.message,
                "selected schematic form has an invalid header"
            );
        }
        Ok(_) => panic!("quoted native xy header passed the owning opener"),
    }
}

#[test]
fn raw_default_zero_width_exact_centerline_proves_presence_but_nearby_absence_stays_unknown() {
    let doc = document(
        "(bus(pts(xy 0 0)(xy 10 0))(stroke(width 0)))(label \"D[0..1]\"(at 0 0))(junction(at 5 0))(bus_entry(at 3 0)(size 1 1))",
    );
    let result = doc.standalone_bus_sources(Default::default()).unwrap();
    assert!(result.issues().is_empty(), "{:?}", result.issues());
    assert_eq!(result.groups().len(), 1);
    assert_eq!(result.junctions()[0].role, SchematicBusJunctionRole::Bus);
    assert_eq!(
        result.entry_artwork()[0].role,
        SchematicBusEntryArtworkRole::NativeBusVeto { endpoint: 0 }
    );
    let doc = document(
        "(bus(pts(xy 0 0)(xy 10 0))(stroke(width 0)))(label \"D[0..1]\"(at 0 0))(junction(at 5 0.0001))",
    );
    let result = doc.standalone_bus_sources(Default::default()).unwrap();
    assert_eq!(
        result.junctions()[0].role,
        SchematicBusJunctionRole::Unqualified
    );
}
