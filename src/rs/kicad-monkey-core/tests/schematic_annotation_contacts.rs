use kicad_monkey_core::{
    SchematicAnnotationContactTarget as Target, SchematicAnnotationContacts,
    SchematicAnnotationSelector as Selector, SchematicAnnotationSourceLimits as Limits,
    SchematicAuthoredAnnotationKind as Kind, SchematicDocument, SchematicPowerPinSelection,
    SchematicPowerSourceLimits, SourceBundleErrorKind as Error,
};

fn document(rows: &str) -> SchematicDocument {
    SchematicDocument::parse_named_for_import_read_only(
        "contacts.kicad_sch",
        format!("(kicad_sch(version 20250114)(generator eeschema)(uuid Root){rows})"),
    )
    .unwrap()
    .document
}
fn local(ordinal: usize) -> Selector {
    Selector {
        kind: Kind::LocalLabel,
        ordinal,
    }
}
fn nc(ordinal: usize) -> Selector {
    Selector {
        kind: Kind::NoConnect,
        ordinal,
    }
}
fn wire(a: &str, b: &str) -> String {
    format!("(wire(pts(xy {a})(xy {b}))(stroke(width 0)(type default)))")
}
fn contact(
    rows: &str,
    selectors: &[Selector],
    wires: &[usize],
    junctions: &[usize],
) -> SchematicAnnotationContacts {
    let doc = document(rows);
    let power = doc
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap();
    let context = power.native_pin_context(&[]).unwrap();
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let annotations = selectors
        .iter()
        .map(|&selector| view.record(selector).unwrap().unwrap().annotation.unwrap())
        .collect::<Vec<_>>();
    view.contacts(
        &annotations.iter().collect::<Vec<_>>(),
        &[],
        &context,
        wires,
        junctions,
    )
    .unwrap()
}

#[test]
fn label_single_interior_has_original_segment_parameter_without_geometry_mutation() {
    let rows = format!("{}(label \"N\"(at 5 0 0))", wire("0 0", "10 0"));
    let result = contact(&rows, &[local(0)], &[0], &[]);
    assert!(result.issues.is_empty());
    let [found] = result.contacts.as_slice() else {
        panic!("one interior contact expected")
    };
    let Target::WireInterior {
        wire_ordinal,
        source_segment,
        parameter,
        tolerant,
        ..
    } = found.target
    else {
        panic!("interior target")
    };
    assert_eq!((wire_ordinal, source_segment, tolerant), (0, 0, false));
    assert_eq!(parameter.numerator * 2, parameter.denominator);
}

#[test]
fn labels_at_crossings_contact_all_native_lines_before_retained_filtering() {
    let rows = format!(
        "{}{}(label \"N\"(at 5 0 0))",
        wire("0 0", "10 0"),
        wire("5 -5", "5 5")
    );
    let both = contact(&rows, &[local(0)], &[0, 1], &[]);
    assert_eq!(
        both.contacts
            .iter()
            .filter(|item| matches!(item.target, Target::WireInterior { .. }))
            .count(),
        2
    );
    let retained_one = contact(&rows, &[local(0)], &[0], &[]);
    assert_eq!(retained_one.contacts.len(), 1);
    assert!(matches!(
        retained_one.contacts[0].target,
        Target::WireInterior {
            wire_ordinal: 0,
            ..
        }
    ));
}

#[test]
fn full_native_junction_authority_survives_retained_filtering_and_coincident_nc_veto() {
    use kicad_monkey_core::SchematicAnnotationWireContactKind as Authority;
    let rows = format!(
        "{}(junction(at 5 0))(label \"N\"(at 5 0 0))(no_connect(at 5 0))",
        wire("0 0", "10 0")
    );
    let result = contact(&rows, &[local(0)], &[0], &[]);
    assert_eq!(result.contacts.len(), 1);
    assert!(matches!(
        result.contacts[0].target,
        Target::WireInterior {
            authority: Authority::Junction,
            tolerant: false,
            ..
        }
    ));
    let marker = contact(&rows, &[nc(0)], &[0], &[]);
    assert_eq!(marker.contacts.len(), 1);
    assert!(matches!(
        marker.contacts[0].target,
        Target::WireInterior {
            authority: Authority::Junction,
            ..
        }
    ));
}

#[test]
fn coincident_unretained_label_overlap_supplies_nc_point_map_incidence() {
    use kicad_monkey_core::SchematicAnnotationWireContactKind as Authority;
    let rows = format!(
        "{}{}(label \"N\"(at 5 0 0))(no_connect(at 5 0))",
        wire("0 0", "10 0"),
        wire("5 -5", "5 5")
    );
    let result = contact(&rows, &[nc(0)], &[0, 1], &[]);
    assert_eq!(result.contacts.len(), 2);
    assert!(result.contacts.iter().all(|item| matches!(
        item.target,
        Target::WireInterior {
            authority: Authority::LabelOverlap,
            ..
        }
    )));
}

#[test]
fn true_no_connect_has_exact_endpoint_incidence_and_never_wire_interior_incidence() {
    let rows = format!(
        "{}(no_connect(at 0 0))(no_connect(at 5 0))",
        wire("0 0", "10 0")
    );
    let result = contact(&rows, &[nc(0), nc(1)], &[0], &[]);
    assert_eq!(result.contacts.len(), 1);
    assert_eq!(result.contacts[0].annotation, nc(0));
    assert_eq!(
        result.contacts[0].target,
        Target::WireEndpoint {
            wire_ordinal: 0,
            vertex: 0
        }
    );
}

#[test]
fn unretained_annotation_veto_context_is_not_discarded() {
    for other in [
        "(no_connect(at 5 0))",
        "(global_label \"Other\"(at 5 0 0)(shape input))",
    ] {
        let rows = format!("{}(label \"N\"(at 5 0 0)){other}", wire("0 0", "10 0"));
        let result = contact(&rows, &[local(0)], &[0], &[]);
        assert!(result.contacts.is_empty());
        assert!(result.issues.is_empty());
    }
}

fn with_pin(role: &str, extra_rows: &str) -> String {
    format!(
        r#"(lib_symbols(symbol "D:P"(symbol "P_1_1"
      (pin {role} line(at 0 0 0)(length 0)(name "P")(number "1")))))
      (symbol(lib_id "D:P")(at 5 0 0)(unit 1)(uuid P)
       (property "Reference" "U1")(property "Value" "P")){extra_rows}"#
    )
}

#[test]
fn selected_unconnected_pin_vetoes_single_interior_without_electrical_attachment() {
    let rows = with_pin(
        "no_connect",
        &format!("{}(label \"N\"(at 5 0 0))", wire("0 0", "10 0")),
    );
    let doc = document(&rows);
    let power = doc
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap();
    let context = power
        .native_pin_context(&[(
            0,
            SchematicPowerPinSelection {
                unit: 1,
                body_style: 1,
            },
        )])
        .unwrap();
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let label = view.record(local(0)).unwrap().unwrap().annotation.unwrap();
    let result = view
        .contacts(&[&label], &[&context.pins()[0]], &context, &[0], &[])
        .unwrap();
    assert!(result.contacts.is_empty() && result.issues.is_empty());
}

#[test]
fn crossing_override_survives_selected_unconnected_pin_veto() {
    let rows = with_pin(
        "no_connect",
        &format!(
            "{}{}(label \"N\"(at 5 0 0))",
            wire("0 0", "10 0"),
            wire("5 -5", "5 5")
        ),
    );
    let doc = document(&rows);
    let power = doc
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap();
    let context = power
        .native_pin_context(&[(
            0,
            SchematicPowerPinSelection {
                unit: 1,
                body_style: 1,
            },
        )])
        .unwrap();
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let label = view.record(local(0)).unwrap().unwrap().annotation.unwrap();
    let result = view
        .contacts(&[&label], &[&context.pins()[0]], &context, &[0, 1], &[])
        .unwrap();
    assert_eq!(result.contacts.len(), 2);
    assert!(
        result
            .contacts
            .iter()
            .all(|item| matches!(item.target, Target::WireInterior { .. }))
    );
}

#[test]
fn actual_propagating_pin_and_true_no_connect_share_only_checked_point_incidence() {
    let doc = document(&with_pin("passive", "(no_connect(at 5 0))"));
    let power = doc
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap();
    let context = power
        .native_pin_context(&[(
            0,
            SchematicPowerPinSelection {
                unit: 1,
                body_style: 1,
            },
        )])
        .unwrap();
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let marker = view.record(nc(0)).unwrap().unwrap().annotation.unwrap();
    let result = view
        .contacts(&[&marker], &[&context.pins()[0]], &context, &[], &[])
        .unwrap();
    assert_eq!(result.contacts.len(), 1);
    assert_eq!(
        result.contacts[0].target,
        Target::Pin(context.pins()[0].selector())
    );
}

#[test]
fn incomplete_native_pin_context_refuses_interior_but_preserves_exact_endpoints() {
    let rows = with_pin(
        "passive",
        &format!(
            "{}(label \"A\"(at 0 0 0))(label \"B\"(at 2 0 0))",
            wire("0 0", "10 0")
        ),
    );
    let doc = document(&rows);
    let power = doc
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap();
    let context = power.native_pin_context(&[]).unwrap();
    assert!(!context.is_complete());
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let a = view.record(local(0)).unwrap().unwrap().annotation.unwrap();
    let b = view.record(local(1)).unwrap().unwrap().annotation.unwrap();
    let result = view.contacts(&[&a, &b], &[], &context, &[0], &[]).unwrap();
    assert_eq!(result.contacts.len(), 1);
    assert!(matches!(
        result.contacts[0].target,
        Target::WireEndpoint { .. }
    ));
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.error.message.contains("complete native"))
    );
}

#[test]
fn malformed_unretained_line_refuses_interior_without_hiding_valid_exact_contacts() {
    let rows = format!(
        "{}(wire(pts(xy bad 0)(xy 5 5)))(label \"A\"(at 0 0 0))(label \"B\"(at 2 0 0))",
        wire("0 0", "10 0")
    );
    let result = contact(&rows, &[local(0), local(1)], &[0], &[]);
    assert_eq!(result.contacts.len(), 1);
    assert!(matches!(
        result.contacts[0].target,
        Target::WireEndpoint {
            wire_ordinal: 0,
            vertex: 0
        }
    ));
    assert!(
        result
            .issues
            .iter()
            .all(|issue| issue.error.kind == Error::Schematic)
    );
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.error.message.contains("complete native"))
    );
}

#[test]
fn pinned_one_iu_tolerance_is_explicit_and_not_a_neutral_proximity_rule() {
    for (offset, expected) in [("0.0001", true), ("0.0002", false)] {
        let rows = format!("{}(label \"N\"(at 5 {offset} 0))", wire("0 0", "10 0"));
        let result = contact(&rows, &[local(0)], &[0], &[]);
        assert_eq!(result.contacts.len(), usize::from(expected));
        if expected {
            assert!(matches!(
                result.contacts[0].target,
                Target::WireInterior { tolerant: true, .. }
            ));
        }
    }
    let rows = format!("{}(label \"N\"(at 10.0001 0 0))", wire("0 0", "10 0"));
    let result = contact(&rows, &[local(0)], &[0], &[]);
    let Target::WireInterior {
        parameter,
        tolerant: true,
        ..
    } = result.contacts[0].target
    else {
        panic!("native endpoint tolerance")
    };
    assert_eq!(parameter.numerator, parameter.denominator);
}

#[test]
fn diagonal_tolerance_uses_native_squared_distance_rounding_and_source_direction() {
    for (offset, expected) in [("5.0002", true), ("5.0003", false)] {
        let rows = format!("{}(label \"N\"(at 5 {offset} 0))", wire("0 0", "10 10"));
        let result = contact(&rows, &[local(0)], &[0], &[]);
        assert_eq!(result.contacts.len(), usize::from(expected));
        if expected {
            assert!(matches!(
                result.contacts[0].target,
                Target::WireInterior { tolerant: true, .. }
            ));
        }
    }
    let rows = format!("{}(label \"N\"(at 2 0 0))", wire("10 0", "0 0"));
    let result = contact(&rows, &[local(0)], &[0], &[]);
    let Target::WireInterior {
        parameter,
        tolerant: false,
        ..
    } = result.contacts[0].target
    else {
        panic!("reversed source direction")
    };
    assert_eq!(parameter.numerator * 5, parameter.denominator * 4);
}

#[test]
fn same_point_annotations_and_authored_junctions_are_original_selector_targets() {
    let result = contact(
        "(label \"A\"(at 1 2 0))(label \"B\"(at 1 2 0))(junction(at 1 2))",
        &[local(0), local(1)],
        &[],
        &[0],
    );
    assert_eq!(result.contacts.len(), 3);
    assert!(
        result
            .contacts
            .iter()
            .any(|item| item.target == Target::Annotation(local(1)))
    );
    assert_eq!(
        result
            .contacts
            .iter()
            .filter(|item| matches!(
                item.target,
                Target::Junction {
                    junction_ordinal: 0
                }
            ))
            .count(),
        2
    );
}

#[test]
fn foreign_and_repeated_issued_handles_or_retained_selectors_are_contract_failures() {
    let doc = document(&format!("{}(label \"N\"(at 0 0 0))", wire("0 0", "10 0")));
    let clone = doc.clone();
    let power = doc
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap();
    let context = power.native_pin_context(&[]).unwrap();
    let foreign_context = clone
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap()
        .native_pin_context(&[])
        .unwrap();
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let label = view.record(local(0)).unwrap().unwrap().annotation.unwrap();
    let foreign = clone
        .annotation_sources(Limits::default())
        .unwrap()
        .record(local(0))
        .unwrap()
        .unwrap()
        .annotation
        .unwrap();
    assert_eq!(
        view.contacts(&[&foreign], &[], &context, &[0], &[])
            .unwrap_err()
            .kind,
        Error::Contract
    );
    assert_eq!(
        view.contacts(&[&label, &label], &[], &context, &[0], &[])
            .unwrap_err()
            .kind,
        Error::Contract
    );
    assert_eq!(
        view.contacts(&[&label], &[], &foreign_context, &[0], &[])
            .unwrap_err()
            .kind,
        Error::Contract
    );
    for wires in [vec![99], vec![0, 0]] {
        assert_eq!(
            view.contacts(&[&label], &[], &context, &wires, &[])
                .unwrap_err()
                .kind,
            Error::Contract
        );
    }
    assert_eq!(
        view.contacts(&[], &[], &context, &[99], &[])
            .unwrap_err()
            .kind,
        Error::Contract
    );
}

#[test]
fn work_and_output_budgets_return_fatal_resource_failures_without_partial_results() {
    let doc = document(&format!("{}(label \"N\"(at 0 0 0))", wire("0 0", "10 0")));
    let power = doc
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap();
    let context = power.native_pin_context(&[]).unwrap();
    for limits in [
        Limits {
            max_contact_checks: 0,
            ..Limits::default()
        },
        Limits {
            max_contacts: 0,
            ..Limits::default()
        },
    ] {
        let view = doc.annotation_sources(limits).unwrap();
        let label = view.record(local(0)).unwrap().unwrap().annotation.unwrap();
        assert_eq!(
            view.contacts(&[&label], &[], &context, &[0], &[])
                .unwrap_err()
                .kind,
            Error::ResourceLimit
        );
    }
}

#[test]
fn local_refusal_issues_share_the_fatal_output_budget() {
    let doc = document("(wire(pts(xy bad 0)(xy 1 1)))(label \"N\"(at 0 0 0))");
    let power = doc
        .power_sources(SchematicPowerSourceLimits::default())
        .unwrap();
    let context = power.native_pin_context(&[]).unwrap();
    let view = doc
        .annotation_sources(Limits {
            max_contacts: 0,
            ..Limits::default()
        })
        .unwrap();
    let label = view.record(local(0)).unwrap().unwrap().annotation.unwrap();
    assert_eq!(
        view.contacts(&[&label], &[], &context, &[], &[])
            .unwrap_err()
            .kind,
        Error::ResourceLimit
    );
}

#[test]
fn checked_pin_absence_survives_malformed_version_without_inventing_a_header_gate() {
    let doc = SchematicDocument::parse_named_for_import_read_only(
        "bad-version.kicad_sch",
        format!(
            "(kicad_sch(version bad)(uuid Root){}(label \"N\"(at 5 0 0)))",
            wire("0 0", "10 0")
        ),
    )
    .unwrap()
    .document;
    assert_eq!(
        doc.power_sources(SchematicPowerSourceLimits::default())
            .unwrap_err()
            .kind,
        Error::Schematic
    );
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let context = view.pin_context_without_selections().unwrap();
    assert!(context.is_complete() && context.pins().is_empty() && context.issues().is_empty());
    let label = view.record(local(0)).unwrap().unwrap().annotation.unwrap();
    let result = view.contacts(&[&label], &[], &context, &[0], &[]).unwrap();
    assert_eq!(result.contacts.len(), 1);
    assert!(matches!(
        result.contacts[0].target,
        Target::WireInterior { .. }
    ));
}

#[test]
fn actual_original_placement_without_selections_is_incomplete_and_issues_no_pin_permission() {
    let doc = document(&format!(
        "{}(symbol(lib_id \"Missing:Absent\")(at 20 0 0)(unit 1)(uuid Missing))
        (label \"A\"(at 0 0 0))(label \"B\"(at 5 0 0))",
        wire("0 0", "10 0")
    ));
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let context = view.pin_context_without_selections().unwrap();
    assert!(!context.is_complete());
    assert!(context.pins().is_empty());
    assert_eq!(context.issues().len(), 1);
    assert_eq!(context.issues()[0].placement_ordinal, 0);
    let a = view.record(local(0)).unwrap().unwrap().annotation.unwrap();
    let b = view.record(local(1)).unwrap().unwrap().annotation.unwrap();
    let result = view.contacts(&[&a, &b], &[], &context, &[0], &[]).unwrap();
    assert_eq!(result.contacts.len(), 1);
    assert!(matches!(
        result.contacts[0].target,
        Target::WireEndpoint { .. }
    ));
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.error.message.contains("complete native"))
    );
}
