use kicad_monkey_core::{
    SchematicDocument, SchematicNativePinContactTarget as Target,
    SchematicNativePinElectricalType as Electrical, SchematicNativePowerKind as Power,
    SchematicPowerNameSource as Name, SchematicPowerPinSelection as Selection,
    SchematicPowerSourceLimits as Limits, SourceBundleErrorKind as Error,
};

fn pin(role: &str, number: &str, extra: &str) -> String {
    format!(
        "(pin {role} line(at 0 0 90)(length 0)(name \"N{number}\")(number \"{number}\")(uuid Raw-{number}){extra})"
    )
}
fn library(name: &str, flags: &str, pins: &str) -> String {
    format!(
        "(symbol \"{name}\"{flags}(symbol \"{}_1_1\"{pins}))",
        name.rsplit(':').next().unwrap()
    )
}
fn placed(name: &str, id: &str, x: &str, y: &str, extra: &str) -> String {
    format!(
        "(symbol(lib_id \"{name}\")(at {x} {y} 0)(unit 1)(uuid {id})(property \"Reference\" \"#{id}\")(property \"Value\" \"+3V3\"){extra})"
    )
}
fn document(libraries: &str, rows: &str) -> SchematicDocument {
    SchematicDocument::parse_named_for_import_read_only("power.kicad_sch", format!(
        "(kicad_sch(version 20260101)(generator eeschema)(uuid Root)(lib_symbols {libraries}){rows})"
    )).unwrap().document
}
fn selection() -> Selection {
    Selection {
        unit: 1,
        body_style: 1,
    }
}

#[test]
fn native_pin_context_includes_unconnected_pin_veto_points_without_propagation() {
    let doc = document(
        &library(
            "D:P",
            "",
            &format!("{}{}", pin("passive", "1", ""), pin("no_connect", "2", "")),
        ),
        &placed("D:P", "P", "1", "2", ""),
    );
    let view = doc.power_sources(Limits::default()).unwrap();
    let context = view.native_pin_context(&[(0, selection())]).unwrap();
    assert!(context.is_complete());
    assert!(context.issues().is_empty());
    assert_eq!(context.pins().len(), 2);
    assert_eq!(
        context.pins()[1].facts().electrical_type,
        Electrical::NoConnect
    );
    assert!(!context.pins()[1].facts().electrical_type.propagates());
    assert_eq!(
        context.pins()[0].facts().position.at,
        context.pins()[1].facts().position.at
    );
}

#[test]
fn native_pin_context_missing_or_malformed_source_is_incomplete_not_absent() {
    let doc = document(
        &library("D:P", "", &pin("future", "1", "")),
        &format!(
            "{}{}",
            placed("D:P", "P", "1", "2", ""),
            placed("D:P", "Q", "3", "4", "")
        ),
    );
    let view = doc.power_sources(Limits::default()).unwrap();
    let context = view.native_pin_context(&[(0, selection())]).unwrap();
    assert!(!context.is_complete());
    assert!(context.pins().is_empty());
    assert_eq!(context.issues().len(), 2);
    assert!(context.issues()[0].pin.is_some());
    assert_eq!(context.issues()[1].placement_ordinal, 1);
    assert!(
        context
            .issues()
            .iter()
            .all(|issue| issue.error.kind == Error::Schematic)
    );
}

#[test]
fn native_pin_context_selection_contract_is_not_downgraded_to_missing_context() {
    let doc = document(
        &library("D:P", "", &pin("passive", "1", "")),
        &placed("D:P", "P", "1", "2", ""),
    );
    let view = doc.power_sources(Limits::default()).unwrap();
    for requests in [
        vec![(
            0,
            Selection {
                unit: 0,
                body_style: 1,
            },
        )],
        vec![(
            0,
            Selection {
                unit: 99,
                body_style: 1,
            },
        )],
        vec![(
            0,
            Selection {
                unit: 1,
                body_style: 99,
            },
        )],
        vec![(99, selection())],
        vec![(0, selection()), (0, selection())],
    ] {
        assert_eq!(
            view.native_pin_context(&requests).unwrap_err().kind,
            Error::Contract
        );
    }
    let missing = document("", &placed("Missing:Absent", "M", "1", "2", ""));
    let missing_view = missing.power_sources(Limits::default()).unwrap();
    for selection in [
        Selection {
            unit: 0,
            body_style: 1,
        },
        Selection {
            unit: 1,
            body_style: 0,
        },
    ] {
        assert_eq!(
            missing_view
                .native_pin_context(&[(0, selection)])
                .unwrap_err()
                .kind,
            Error::Contract
        );
    }
}

#[test]
fn native_pin_context_charges_all_selected_placements_to_one_scan_budget() {
    let placements = (0..12)
        .map(|index| placed("D:P", &format!("P{index}"), "1", "2", ""))
        .collect::<String>();
    let doc = document(&library("D:P", "", &pin("passive", "1", "")), &placements);
    let view = doc
        .power_sources(Limits {
            max_scan_bytes: doc.source().len() * 8,
            ..Limits::default()
        })
        .unwrap();
    let requests = (0..12)
        .map(|ordinal| (ordinal, selection()))
        .collect::<Vec<_>>();
    assert_eq!(
        view.native_pin_context(&requests).unwrap_err().kind,
        Error::ResourceLimit
    );
}

#[test]
fn native_pin_context_empty_document_is_complete_without_fabricated_pin_facts() {
    let doc = document("", "");
    let view = doc.power_sources(Limits::default()).unwrap();
    let context = view.native_pin_context(&[]).unwrap();
    assert!(context.is_complete());
    assert!(context.pins().is_empty() && context.issues().is_empty());
}

#[test]
fn native_pin_context_whole_placement_refusals_share_the_aggregate_output_cap() {
    let pins = (1..=6)
        .map(|number| pin("passive", &number.to_string(), ""))
        .collect::<String>();
    let rows = format!(
        "{}{}{}{}",
        placed("D:P", "A", "1", "2", ""),
        placed("D:P", "B", "3", "4", ""),
        placed("Missing:Absent", "C", "5", "6", ""),
        placed("Missing:Absent", "D", "7", "8", "")
    );
    let doc = document(&library("D:P", "", &pins), &rows);
    let view = doc
        .power_sources(Limits {
            max_pin_rows: 13,
            max_scan_bytes: 1024 * 1024,
            ..Limits::default()
        })
        .unwrap();
    assert_eq!(
        view.native_pin_context(
            &(0..4)
                .map(|ordinal| (ordinal, selection()))
                .collect::<Vec<_>>()
        )
        .unwrap_err()
        .kind,
        Error::ResourceLimit
    );
}

#[test]
fn checked_parent_flags_and_selected_roles_control_power_without_library_name_heuristics() {
    for (name, flag, role, hidden, parent, power, naming) in [
        (
            "Custom:Supply",
            "(power)",
            "power_in",
            "",
            Power::Global,
            Power::Global,
            Name::SymbolValue,
        ),
        (
            "Custom:Supply",
            "(power global)",
            "power_in",
            "",
            Power::Global,
            Power::Global,
            Name::SymbolValue,
        ),
        (
            "Custom:Supply",
            "(power local)",
            "power_in",
            "hide",
            Power::Local,
            Power::Local,
            Name::SymbolValue,
        ),
        (
            "power:Ordinary",
            "",
            "passive",
            "",
            Power::Ordinary,
            Power::Ordinary,
            Name::None,
        ),
        (
            "power:VisibleInput",
            "",
            "power_in",
            "",
            Power::Ordinary,
            Power::Ordinary,
            Name::None,
        ),
        (
            "Custom:Legacy",
            "",
            "power_in",
            "hide",
            Power::Ordinary,
            Power::Global,
            Name::LibraryPinName("N1".into()),
        ),
        (
            "custom_pads_test:PWR_FLAG",
            "(power)",
            "power_out",
            "",
            Power::Global,
            Power::Ordinary,
            Name::None,
        ),
        (
            "Custom:Regulator",
            "",
            "power_out",
            "",
            Power::Ordinary,
            Power::Ordinary,
            Name::None,
        ),
    ] {
        let doc = document(
            &library(name, flag, &pin(role, "1", hidden)),
            &placed(name, "P", "0", "0", ""),
        );
        let view = doc.power_sources(Limits::default()).unwrap();
        let row = view.placement_pins(0, selection()).unwrap().unwrap();
        let facts = row.pins[0].pin.as_ref().unwrap().facts();
        assert_eq!(facts.parent_power, parent, "{name}");
        assert_eq!(facts.power_kind, power, "{name}");
        assert_eq!(facts.name_source, naming, "{name}");
        assert_eq!(facts.hidden, hidden == "hide");
    }
}

#[test]
fn rooted_inheritance_and_exact_selection_keep_actual_source_names_and_ordinals() {
    let libs = format!(
        "{}(symbol \"Custom:Child\"(extends \"Custom:Root\"))",
        library("Custom:Root", "(power local)", &pin("power_in", "1", ""))
    );
    let doc = document(&libs, &placed("Custom:Child", "P", "0", "0", ""));
    let view = doc.power_sources(Limits::default()).unwrap();
    let row = view.placement_pins(0, selection()).unwrap().unwrap();
    assert_eq!(row.selected_library, "Custom:Child");
    assert_eq!(row.root_library, "Custom:Root");
    assert_eq!(row.parent_power, Power::Local);
    assert_eq!(row.pins[0].selector.library_ordinal, 0);
    assert_eq!(row.pins[0].selector.drawing_ordinal, 0);
    assert_eq!(row.pins[0].selector.pin_ordinal, 0);
    assert!(doc.source()[row.pins[0].source_range.clone()].starts_with("(pin power_in"));

    let contradictory = document(
        &libs.replace(
            "(extends \"Custom:Root\")",
            "(power global)(extends \"Custom:Root\")",
        ),
        &placed("Custom:Child", "P", "0", "0", ""),
    );
    assert_eq!(
        contradictory
            .power_sources(Limits::default())
            .unwrap()
            .placement_pins(0, selection())
            .unwrap_err()
            .kind,
        Error::Schematic
    );
}

#[test]
fn parent_classification_is_independent_of_selected_units_and_admitted_artwork() {
    let doc = document(
        "(symbol \"X:P\"(power local)(symbol \"unreadable_drawing\"(pin malformed)))",
        &placed("X:P", "P", "0", "0", ""),
    );
    let view = doc.power_sources(Limits::default()).unwrap();
    let parent = view.parent_power(0).unwrap().unwrap();
    assert_eq!(parent.parent_power, Power::Local);
    assert_eq!(parent.selected_library, "X:P");
    assert_eq!(parent.root_library, "X:P");
    assert_eq!(parent.source.ordinal, 0);
    assert_eq!(
        &doc.source()[parent.source.source_range],
        parent.source.source
    );
    assert!(view.placement_pins(0, selection()).is_err());
    assert_eq!(
        view.placement_pins(
            0,
            Selection {
                unit: 0,
                body_style: 1,
            }
        )
        .unwrap_err()
        .kind,
        Error::Contract
    );
    assert!(view.parent_power(1).unwrap().is_none());
    // The owning opener rejects malformed placement coordinates before this
    // borrowed read surface exists. Classification does not bypass that gate.
    let invalid = doc.source().replace("(at 0 0 0)", "(at unreadable 0 0)");
    assert!(
        SchematicDocument::parse_named_for_import_read_only("invalid.kicad_sch", invalid).is_err()
    );
}

#[test]
fn parent_classification_uses_the_same_actual_root_and_flag_grammar() {
    for (flags, expected) in [
        ("", Power::Ordinary),
        ("(power)", Power::Global),
        ("(power local)", Power::Local),
    ] {
        let doc = document(
            &format!("(symbol \"power:Root\"{flags})(symbol \"X:Child\"(extends \"power:Root\"))"),
            &placed("X:Child", "P", "0", "0", ""),
        );
        let parent = doc
            .power_sources(Limits::default())
            .unwrap()
            .parent_power(0)
            .unwrap()
            .unwrap();
        assert_eq!(parent.parent_power, expected);
        assert_eq!(parent.selected_library, "X:Child");
        assert_eq!(parent.root_library, "power:Root");
    }
    for libs in [
        "(symbol \"X:P\"(power unknown))",
        "(symbol \"X:P\"(extends \"Missing\"))",
        "(symbol \"X:P\"(extends \"X:Q\"))(symbol \"X:Q\"(extends \"X:P\"))",
        "(symbol \"X:Q\"(power local))(symbol \"X:P\"(power global)(extends \"X:Q\"))",
    ] {
        let doc = document(libs, &placed("X:P", "P", "0", "0", ""));
        assert_eq!(
            doc.power_sources(Limits::default())
                .unwrap()
                .parent_power(0)
                .unwrap_err()
                .kind,
            Error::Schematic
        );
    }
}

#[test]
fn parent_classification_preserves_checked_depth_scan_and_record_budgets() {
    let doc = document(
        "(symbol \"X:Root\"(power))(symbol \"X:P\"(extends \"X:Root\"))",
        &placed("X:P", "P", "0", "0", ""),
    );
    for limits in [
        Limits {
            max_inheritance_depth: 1,
            ..Limits::default()
        },
        Limits {
            max_scan_bytes: 1,
            ..Limits::default()
        },
        Limits {
            max_pin_rows: 1,
            ..Limits::default()
        },
    ] {
        let result = doc
            .power_sources(limits)
            .and_then(|view| view.parent_power(0));
        assert_eq!(result.unwrap_err().kind, Error::ResourceLimit);
    }
}

#[test]
fn invalid_power_grammar_and_missing_or_cyclic_roots_are_local_source_failures() {
    for libs in [
        library("X:P", "(power no)", &pin("power_in", "1", "")),
        library("X:P", "(power \"local\")", &pin("power_in", "1", "")),
        "(symbol \"X:P\"(extends \"Missing\"))".into(),
        "(symbol \"X:P\"(extends \"X:Q\"))(symbol \"X:Q\"(extends \"X:P\"))".into(),
    ] {
        let doc = document(&libs, &placed("X:P", "P", "0", "0", ""));
        let view = doc.power_sources(Limits::default()).unwrap();
        assert_eq!(
            view.placement_pins(0, selection()).unwrap_err().kind,
            Error::Schematic
        );
    }
}

#[test]
fn supplied_selection_requires_existing_positive_units_and_body_styles() {
    let libs = format!(
        "(symbol \"X:P\"(power local)(symbol \"P_0_0\"{})(symbol \"P_1_1\"{})(symbol \"P_2_2\"{}))",
        pin("power_in", "0", ""),
        pin("passive", "1", ""),
        pin("power_in", "2", "")
    );
    let doc = document(&libs, &placed("X:P", "P", "0", "0", ""));
    let view = doc.power_sources(Limits::default()).unwrap();
    let first = view.placement_pins(0, selection()).unwrap().unwrap();
    assert_eq!(first.pins.len(), 2);
    let second = view
        .placement_pins(
            0,
            Selection {
                unit: 2,
                body_style: 2,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(second.pins.len(), 2);
    assert_ne!(first.pins[1].selector, second.pins[1].selector);
    for requested in [
        Selection {
            unit: 0,
            body_style: 1,
        },
        Selection {
            unit: 1,
            body_style: 0,
        },
        Selection {
            unit: 3,
            body_style: 1,
        },
        Selection {
            unit: 1,
            body_style: 3,
        },
    ] {
        assert_eq!(
            view.placement_pins(0, requested).unwrap_err().kind,
            Error::Contract
        );
    }
    assert!(view.placement_pins(9, selection()).unwrap().is_none());
    let a = first.pins[0].pin.as_ref().unwrap();
    let b = second.pins[1].pin.as_ref().unwrap();
    assert_eq!(
        view.contacts(&[a, b], &[], &[]).unwrap_err().kind,
        Error::Contract
    );
}

#[test]
fn selection_inventory_matches_the_existing_native_unit_and_style_domain() {
    let libs = format!(
        "(symbol \"X:P\"(power)(body_styles \"One\" \"Two\" \"Three\" \"Four\")(symbol \"P_0_0\"{})(symbol \"P_1_1\"{})(symbol \"P_3_3\"{}))(symbol \"X:Child\"(extends \"X:P\"))",
        pin("power_in", "0", ""),
        pin("power_in", "1", ""),
        pin("power_in", "3", "")
    );
    let doc = document(&libs, &placed("X:Child", "P", "0", "0", ""));
    let view = doc.power_sources(Limits::default()).unwrap();
    let inventory = view.selection_inventory(0).unwrap().unwrap();
    assert_eq!(inventory.source.ordinal, 0);
    for (unit, style, expected) in [
        (1, 1, true),
        (2, 2, true),
        (3, 4, true),
        (0, 1, false),
        (-1, 1, false),
        (99, 1, false),
        (1, 0, false),
        (1, 99, false),
    ] {
        let request = Selection {
            unit,
            body_style: style,
        };
        assert_eq!(inventory.admits(request), expected);
        match view.placement_pins(0, request) {
            Ok(Some(_)) => assert!(expected),
            Err(error) => {
                assert!(!expected);
                assert_eq!(error.kind, Error::Contract);
            }
            Ok(None) => panic!("enumerated placement remains present"),
        }
    }
    assert!(view.selection_inventory(99).unwrap().is_none());
}

#[test]
fn selection_inventory_refuses_malformed_headers_and_resources_without_issuing_pin_permission() {
    for root in [
        "(symbol \"X:P\"(power)(symbol \"Unreadable\"))",
        "(symbol \"X:P\"(power)(symbol \"P_-1_1\"))",
        "(symbol \"X:P\"(power)(body_styles invalid))",
    ] {
        let doc = document(root, &placed("X:P", "P", "0", "0", ""));
        let view = doc.power_sources(Limits::default()).unwrap();
        assert_eq!(
            view.parent_power(0).unwrap().unwrap().parent_power,
            Power::Global
        );
        assert_eq!(
            view.selection_inventory(0).unwrap_err().kind,
            Error::Schematic
        );
    }
    let doc = document(
        &format!(
            "{}(symbol \"X:Child\"(extends \"X:P\"))",
            library("X:P", "(power)", &pin("unknown_role", "1", ""))
        ),
        &placed("X:Child", "P", "0", "0", ""),
    );
    let view = doc.power_sources(Limits::default()).unwrap();
    assert!(
        view.selection_inventory(0)
            .unwrap()
            .unwrap()
            .admits(selection())
    );
    assert_eq!(
        view.placement_pins(0, selection()).unwrap().unwrap().pins[0]
            .pin
            .as_ref()
            .unwrap_err()
            .kind,
        Error::Schematic
    );
    for limits in [
        Limits {
            max_inheritance_depth: 1,
            ..Limits::default()
        },
        Limits {
            max_pin_rows: 3,
            ..Limits::default()
        },
        Limits {
            max_scan_bytes: 1,
            ..Limits::default()
        },
    ] {
        assert_eq!(
            doc.power_sources(limits)
                .and_then(|view| view.selection_inventory(0))
                .unwrap_err()
                .kind,
            Error::ResourceLimit
        );
    }
}

#[test]
fn selected_alternates_change_role_and_duplicate_number_selection_is_refused() {
    let one = pin(
        "passive",
        "1",
        "(alternate \"SUPPLY\" power_in line)(alternate \"DRIVE\" power_out line)(alternate \"NC\" no_connect line)",
    );
    for (selected, expected, power) in [
        ("SUPPLY", Electrical::PowerInput, Power::Global),
        ("DRIVE", Electrical::PowerOutput, Power::Ordinary),
        ("NC", Electrical::NoConnect, Power::Ordinary),
        ("N1", Electrical::Passive, Power::Ordinary),
    ] {
        let doc = document(
            &library("X:P", "(power)", &one),
            &placed(
                "X:P",
                "P",
                "0",
                "0",
                &format!("(pin \"1\"(alternate \"{selected}\")(uuid NativePlacedPin))"),
            ),
        );
        let view = doc.power_sources(Limits::default()).unwrap();
        let rows = view.placement_pins(0, selection()).unwrap().unwrap();
        let facts = rows.pins[0].pin.as_ref().unwrap().facts();
        assert_eq!(facts.electrical_type, expected);
        assert_eq!(facts.power_kind, power);
    }
    let doc = document(
        &library("X:P", "", &format!("{one}{one}")),
        &placed("X:P", "P", "0", "0", "(pin \"1\"(alternate \"SUPPLY\"))"),
    );
    let rows = doc
        .power_sources(Limits::default())
        .unwrap()
        .placement_pins(0, selection())
        .unwrap()
        .unwrap();
    assert!(
        rows.pins
            .iter()
            .all(|row| row.pin.as_ref().unwrap_err().kind == Error::Schematic)
    );
}

#[test]
fn malformed_pin_facts_do_not_erase_identity_or_valid_siblings() {
    let bad_role = pin("unknown_role", "1", "");
    let duplicate_uuid = pin("power_in", "2", "(uuid Repeated)");
    let good = pin("power_in", "3", "");
    let doc = document(
        &library(
            "X:P",
            "(power)",
            &format!("{bad_role}{duplicate_uuid}{good}"),
        ),
        &placed("X:P", "P", "0", "0", ""),
    );
    let before = doc.source().to_owned();
    let view = doc.power_sources(Limits::default()).unwrap();
    let rows = view.placement_pins(0, selection()).unwrap().unwrap();
    assert_eq!(
        rows.pins[0].uuid.as_ref().unwrap().as_deref(),
        Some("Raw-1")
    );
    assert_eq!(rows.pins[0].number.as_ref().unwrap().as_deref(), Some("1"));
    assert_eq!(
        rows.pins[0].pin.as_ref().unwrap_err().kind,
        Error::Schematic
    );
    assert_eq!(
        rows.pins[1].uuid.as_ref().unwrap_err().kind,
        Error::Schematic
    );
    assert!(rows.pins[1].pin.is_ok());
    assert!(rows.pins[2].pin.is_ok());
    assert_eq!(doc.source(), before);
}

#[test]
fn independently_loaded_library_and_parent_points_precede_pose_and_contact() {
    let lib = library(
        "X:P",
        "(power)",
        &pin("power_in", "1", "").replace("(at 0 0 90)", "(at 0.00015 0 90)"),
    );
    let doc = document(&lib, &placed("X:P", "P", "0.00015", "0", ""));
    let rows = doc
        .power_sources(Limits::default())
        .unwrap()
        .placement_pins(0, selection())
        .unwrap()
        .unwrap();
    let facts = rows.pins[0].pin.as_ref().unwrap().facts();
    assert_eq!(facts.position.at.x_iu, 2); // binary native 1 + 1, not round(sum).
    assert!(facts.position.normalized);
    let doc = document(
        &lib,
        &placed("X:P", "P", "2", "3", "").replace("(at 2 3 0)", "(at 2 3 90)(mirror x)"),
    );
    let rows = doc
        .power_sources(Limits::default())
        .unwrap()
        .placement_pins(0, selection())
        .unwrap()
        .unwrap();
    let point = rows.pins[0].pin.as_ref().unwrap().facts().position.at;
    assert_eq!((point.x_iu, point.y_iu), (20_000, 30_001));
}

#[test]
fn endpoint_junction_and_direct_pin_contacts_do_not_infer_wire_interiors_or_crossings() {
    let lib = library("X:P", "(power)", &pin("power_in", "1", ""));
    let rows = format!(
        "{}{}{}{}(wire(pts(xy 0 0)(xy 10 0))(uuid W0))(wire(pts(xy 5 -5)(xy 5 5))(uuid W1))(junction(at 7 0)(diameter 0)(uuid J))",
        placed("X:P", "AtEndpoint", "0", "0", ""),
        placed("X:P", "AtCrossing", "5", "0", ""),
        placed("X:P", "AtJunction", "7", "0", ""),
        placed("X:P", "Stacked", "0", "0", "")
    );
    let doc = document(&lib, &rows);
    let view = doc.power_sources(Limits::default()).unwrap();
    let placements = (0..4)
        .map(|index| view.placement_pins(index, selection()).unwrap().unwrap())
        .collect::<Vec<_>>();
    let pins = placements
        .iter()
        .map(|placement| placement.pins[0].pin.as_ref().unwrap())
        .collect::<Vec<_>>();
    let contacts = view.contacts(&pins, &[0, 1], &[0]).unwrap();
    assert!(contacts.issues.is_empty());
    assert_eq!(contacts.contacts.len(), 4); // two endpoint, one stacked pair, one junction.
    assert!(
        !contacts
            .contacts
            .iter()
            .any(|contact| contact.pin.placement_ordinal == 1)
    );
    assert!(
        contacts
            .contacts
            .iter()
            .any(|contact| contact.pin.placement_ordinal == 2
                && contact.target
                    == Target::Junction {
                        junction_ordinal: 0
                    })
    );
    let no_junction = view.contacts(&pins, &[0, 1], &[]).unwrap();
    assert!(
        !no_junction
            .contacts
            .iter()
            .any(|contact| contact.pin.placement_ordinal == 2)
    );
    assert_eq!(
        contacts.contacts,
        view.contacts(&pins, &[1, 0], &[0]).unwrap().contacts
    );
}

#[test]
fn only_no_connect_excludes_contacts_while_free_and_hidden_outputs_propagate() {
    for (role, count) in [
        ("no_connect", 0),
        ("free", 1),
        ("power_out", 1),
        ("passive", 1),
    ] {
        let doc = document(
            &library("X:P", "", &pin(role, "1", "hide")),
            &format!(
                "{}(wire(pts(xy 0 0)(xy 1 0))(uuid W))",
                placed("X:P", "P", "0", "0", "")
            ),
        );
        let view = doc.power_sources(Limits::default()).unwrap();
        let rows = view.placement_pins(0, selection()).unwrap().unwrap();
        let pin = rows.pins[0].pin.as_ref().unwrap();
        assert_eq!(
            view.contacts(&[pin], &[0], &[]).unwrap().contacts.len(),
            count
        );
    }
}

#[test]
fn handles_are_document_bound_and_original_rows_remain_distinct_despite_duplicate_ids() {
    let lib = library(
        "X:P",
        "(power)",
        &format!("{}{}", pin("power_in", "1", ""), pin("power_in", "1", "")),
    );
    let a = document(&lib, &placed("X:P", "P", "0", "0", ""));
    let b = document(&lib, &placed("X:P", "P", "0", "0", ""));
    let av = a.power_sources(Limits::default()).unwrap();
    let bv = b.power_sources(Limits::default()).unwrap();
    let ar = av.placement_pins(0, selection()).unwrap().unwrap();
    let br = bv.placement_pins(0, selection()).unwrap().unwrap();
    let p = ar.pins[0].pin.as_ref().unwrap();
    assert_ne!(ar.pins[0].selector, ar.pins[1].selector);
    assert_eq!(
        ar.pins[0].uuid.as_ref().unwrap(),
        ar.pins[1].uuid.as_ref().unwrap()
    );
    assert_eq!(
        av.contacts(&[p, br.pins[0].pin.as_ref().unwrap()], &[], &[])
            .unwrap_err()
            .kind,
        Error::Contract
    );
    assert_eq!(
        av.contacts(&[p, p], &[], &[]).unwrap_err().kind,
        Error::Contract
    );
    assert_eq!(
        av.contacts(&[p], &[99], &[]).unwrap_err().kind,
        Error::Contract
    );
    assert_eq!(
        av.contacts(&[p], &[], &[99]).unwrap_err().kind,
        Error::Contract
    );
}

#[test]
fn contact_content_omissions_keep_original_ranges_and_valid_siblings() {
    let doc = document(
        &library("X:P", "(power)", &pin("power_in", "1", "")),
        &format!(
            "{}(wire(pts(xy 0 0)(xy 1 0))(uuid Good))(wire(pts(xy 0 0)(xy 0 0))(uuid Zero))(wire(pts(xy bad 0)(xy 1 0))(uuid Bad))(junction(at bad 0)(uuid BadJ))",
            placed("X:P", "P", "0", "0", "")
        ),
    );
    let view = doc.power_sources(Limits::default()).unwrap();
    let rows = view.placement_pins(0, selection()).unwrap().unwrap();
    let p = rows.pins[0].pin.as_ref().unwrap();
    let contacts = view.contacts(&[p], &[0, 1, 2], &[0]).unwrap();
    assert_eq!(contacts.contacts.len(), 1);
    assert_eq!(contacts.issues.len(), 3);
    assert!(
        contacts
            .issues
            .iter()
            .all(|issue| issue.error.kind == Error::Schematic)
    );
    for issue in &contacts.issues {
        assert!(!doc.source()[issue.source_range.clone()].is_empty());
    }
    assert_eq!(
        view.contacts(&[p], &[0, 0], &[]).unwrap_err().kind,
        Error::Contract
    );
}

#[test]
fn invocation_budgets_are_typed_resource_errors_and_do_not_publish_partial_contacts() {
    let doc = document(
        &library(
            "X:P",
            "(power)",
            &format!("{}{}", pin("power_in", "1", ""), pin("power_in", "2", "")),
        ),
        &placed("X:P", "P", "0", "0", ""),
    );
    assert_eq!(
        doc.power_sources(Limits {
            max_source_bytes: 0,
            ..Limits::default()
        })
        .unwrap_err()
        .kind,
        Error::ResourceLimit
    );
    assert_eq!(
        doc.power_sources(Limits {
            max_scan_bytes: 0,
            ..Limits::default()
        })
        .unwrap_err()
        .kind,
        Error::ResourceLimit
    );
    let view = doc
        .power_sources(Limits {
            max_contacts: 0,
            ..Limits::default()
        })
        .unwrap();
    let rows = view.placement_pins(0, selection()).unwrap().unwrap();
    let pins = rows
        .pins
        .iter()
        .map(|row| row.pin.as_ref().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        view.contacts(&pins, &[], &[]).unwrap_err().kind,
        Error::ResourceLimit
    );
    assert_eq!(
        doc.power_sources(Limits {
            max_pin_rows: 1,
            ..Limits::default()
        })
        .unwrap_err()
        .kind,
        Error::ResourceLimit
    );
}

#[test]
fn local_power_grammar_uses_pinned_reader_policy_without_fabricated_saved_version_gates() {
    let source = format!(
        "(kicad_sch(version 20250114)(uuid Root)(lib_symbols {} ){})",
        library("X:P", "(power local)", &pin("power_in", "1", "")),
        placed("X:P", "P", "0", "0", "")
    );
    let doc = SchematicDocument::parse_named_for_import_read_only("old-header.kicad_sch", source)
        .unwrap()
        .document;
    let row = doc
        .power_sources(Limits::default())
        .unwrap()
        .placement_pins(0, selection())
        .unwrap()
        .unwrap();
    assert_eq!(row.parent_power, Power::Local);
}

#[test]
fn legacy_pin_names_follow_checked_version_normalization_without_replacing_source_text() {
    for (version, expected) in [(20230121, ""), (20250318, "~")] {
        let lib = library(
            "X:P",
            "",
            &pin("power_in", "1", "hide").replace("\"N1\"", "\"~\""),
        );
        let source = format!(
            "(kicad_sch(version {version})(lib_symbols {lib}){})",
            placed("X:P", "P", "0", "0", "")
        );
        let doc =
            SchematicDocument::parse_named_for_import_read_only("legacy.kicad_sch", source.clone())
                .unwrap()
                .document;
        let row = doc
            .power_sources(Limits::default())
            .unwrap()
            .placement_pins(0, selection())
            .unwrap()
            .unwrap();
        assert_eq!(
            row.pins[0].pin.as_ref().unwrap().facts().name_source,
            Name::LibraryPinName(expected.into())
        );
        assert_eq!(doc.source(), source);
    }
}

#[test]
fn indexed_candidate_budget_covers_unknown_wrappers_and_quoted_heads_before_filtering() {
    for keyword in ["symbol", "\"symbol\""] {
        let source = format!(
            "(kicad_sch(version 20260101)(unknown({keyword} A)({keyword} B)({keyword} C)({keyword} D)))"
        );
        let doc =
            SchematicDocument::parse_named_for_import_read_only("candidates.kicad_sch", source)
                .unwrap()
                .document;
        assert_eq!(
            doc.power_sources(Limits {
                max_pin_rows: 3,
                ..Limits::default()
            })
            .unwrap_err()
            .kind,
            Error::ResourceLimit
        );
    }
}

#[test]
fn direct_pin_budget_uses_native_headers_and_quoted_native_pin_rows_remain_rejected() {
    let pins = format!(
        "{}{}{}{}",
        pin("power_in", "1", ""),
        pin("power_in", "2", ""),
        pin("power_in", "3", ""),
        pin("power_in", "4", "")
    );
    // The generic structural selector decodes quoted heads, but the owning
    // schematic fact reader requires a native bare head before this API opens.
    let quoted = format!(
        "(kicad_sch(lib_symbols {}) (symbol(lib_id X:P)(at 0 0 0)))",
        library("X:P", "(power)", &pins.replace("(pin ", "(\"pin\" "))
    );
    assert_eq!(
        SchematicDocument::parse_named_for_import_read_only("quoted.kicad_sch", quoted)
            .unwrap_err()
            .kind,
        Error::Schematic
    );
    let doc = document(
        &library("X:P", "(power)", &pins),
        "(symbol(lib_id X:P)(at 0 0 0))",
    );
    let view = doc
        .power_sources(Limits {
            max_pin_rows: 3,
            ..Limits::default()
        })
        .unwrap();
    assert_eq!(
        view.placement_pins(0, selection()).unwrap_err().kind,
        Error::ResourceLimit
    );
}

#[test]
fn native_library_number_keys_select_placed_alternates_without_changing_raw_numbers() {
    let lib = library(
        "X:P",
        "",
        &pin("passive", "A B", "(alternate \"NC\" no_connect line)"),
    );
    let doc = document(
        &lib,
        &format!(
            "{}(wire(pts(xy 0 0)(xy 1 0))(uuid W))",
            placed("X:P", "P", "0", "0", "(pin \"A_B\"(alternate \"NC\"))")
        ),
    );
    let view = doc.power_sources(Limits::default()).unwrap();
    let rows = view.placement_pins(0, selection()).unwrap().unwrap();
    assert_eq!(
        rows.pins[0].number.as_ref().unwrap().as_deref(),
        Some("A B")
    );
    let selected_pin = rows.pins[0].pin.as_ref().unwrap();
    assert_eq!(selected_pin.facts().electrical_type, Electrical::NoConnect);
    assert!(
        view.contacts(&[selected_pin], &[0], &[])
            .unwrap()
            .contacts
            .is_empty()
    );

    let duplicate = document(
        &library(
            "X:P",
            "",
            &format!(
                "{}{}",
                pin("passive", "A B", "(alternate \"NC\" no_connect line)"),
                pin("passive", "A_B", "")
            ),
        ),
        &placed("X:P", "P", "0", "0", "(pin \"A_B\"(alternate \"NC\"))"),
    );
    let rows = duplicate
        .power_sources(Limits::default())
        .unwrap()
        .placement_pins(0, selection())
        .unwrap()
        .unwrap();
    assert!(
        rows.pins
            .iter()
            .all(|row| row.pin.as_ref().unwrap_err().kind == Error::Schematic)
    );
}

#[test]
fn native_tilde_number_keys_are_version_qualified_before_placed_alternate_matching() {
    for (version, placed_number) in [(20230121, ""), (20250318, "~")] {
        let lib = library(
            "X:P",
            "",
            &pin("passive", "~", "(alternate \"NC\" no_connect line)"),
        );
        let source = format!(
            "(kicad_sch(version {version})(lib_symbols {lib}){})",
            placed(
                "X:P",
                "P",
                "0",
                "0",
                &format!("(pin \"{placed_number}\"(alternate \"NC\"))")
            )
        );
        let doc =
            SchematicDocument::parse_named_for_import_read_only("tilde-number.kicad_sch", source)
                .unwrap()
                .document;
        let rows = doc
            .power_sources(Limits::default())
            .unwrap()
            .placement_pins(0, selection())
            .unwrap()
            .unwrap();
        assert_eq!(rows.pins[0].number.as_ref().unwrap().as_deref(), Some("~"));
        assert_eq!(
            rows.pins[0].pin.as_ref().unwrap().facts().electrical_type,
            Electrical::NoConnect
        );
    }
}

#[test]
fn old_overbar_pin_text_refuses_locally_while_identity_and_valid_siblings_survive() {
    let name = pin("power_in", "1", "hide").replace("\"N1\"", "\"~RESET\"");
    let number = pin("passive", "~N", "(alternate \"NC\" no_connect line)");
    let good = pin("power_in", "3", "hide");
    let lib = library("X:P", "", &format!("{name}{number}{good}"));
    let source = format!(
        "(kicad_sch(version 20210126)(lib_symbols {lib}){})",
        placed("X:P", "P", "0", "0", "")
    );
    let doc =
        SchematicDocument::parse_named_for_import_read_only("overbar.kicad_sch", source.clone())
            .unwrap()
            .document;
    let rows = doc
        .power_sources(Limits::default())
        .unwrap()
        .placement_pins(0, selection())
        .unwrap()
        .unwrap();
    assert_eq!(
        rows.pins[0].uuid.as_ref().unwrap().as_deref(),
        Some("Raw-1")
    );
    assert_eq!(rows.pins[1].number.as_ref().unwrap().as_deref(), Some("~N"));
    assert!(
        rows.pins[..2]
            .iter()
            .all(|row| row.pin.as_ref().unwrap_err().kind == Error::Schematic)
    );
    assert_eq!(
        rows.pins[2].pin.as_ref().unwrap().facts().name_source,
        Name::LibraryPinName("N3".into())
    );
    assert_eq!(doc.source(), source);
}

#[test]
fn placement_child_forms_are_bounded_before_eager_definition_and_pose_queries() {
    let extras = "(unrelated(value x))".repeat(12);
    let doc = document(
        &library("X:P", "(power)", &pin("power_in", "1", "")),
        &placed("X:P", "P", "0", "0", &extras),
    );
    let view = doc
        .power_sources(Limits {
            max_pin_rows: 8,
            ..Limits::default()
        })
        .unwrap();
    assert_eq!(
        view.placement_pins(0, selection()).unwrap_err().kind,
        Error::ResourceLimit
    );
}

#[test]
fn selected_pin_ast_forms_are_bounded_before_tree_allocation() {
    let extras = "(unrelated(value x))".repeat(12);
    let doc = document(
        &library("X:P", "(power)", &pin("power_in", "1", &extras)),
        &placed("X:P", "P", "0", "0", ""),
    );
    let view = doc
        .power_sources(Limits {
            max_pin_rows: 8,
            ..Limits::default()
        })
        .unwrap();
    assert_eq!(
        view.placement_pins(0, selection()).unwrap_err().kind,
        Error::ResourceLimit
    );
}

#[test]
fn connection_child_forms_are_bounded_before_eager_native_record_queries() {
    let extras = "(unrelated(value x))".repeat(12);
    for (row, wires, junctions) in [
        (
            format!("(wire(pts(xy 0 0)(xy 1 0))(uuid W){extras})"),
            vec![0],
            vec![],
        ),
        (
            format!("(junction(at 0 0)(uuid J){extras})"),
            vec![],
            vec![0],
        ),
    ] {
        let doc = document(
            &library("X:P", "(power)", &pin("power_in", "1", "")),
            &format!("{}{row}", placed("X:P", "P", "0", "0", "")),
        );
        let view = doc
            .power_sources(Limits {
                max_pin_rows: 8,
                ..Limits::default()
            })
            .unwrap();
        let rows = view.placement_pins(0, selection()).unwrap().unwrap();
        let pin = rows.pins[0].pin.as_ref().unwrap();
        assert_eq!(
            view.contacts(&[pin], &wires, &junctions).unwrap_err().kind,
            Error::ResourceLimit
        );
    }
}
