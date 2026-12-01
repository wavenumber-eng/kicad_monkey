use kicad_monkey_core::{
    SchematicDocument, SchematicPowerSourceLimits as Limits, SourceBundleErrorKind as Error,
};

fn pin(number: &str, role: &str, extra: &str) -> String {
    format!(
        r#"(pin {role} line(at 0 0 0)(length 0)(name "N")(number "{number}")(uuid Repeated){extra})"#
    )
}
fn four_pins() -> String {
    (1..=4)
        .map(|n| pin(&n.to_string(), "passive", ""))
        .collect()
}
fn library(flags: &str, pins: &str) -> String {
    format!(r#"(symbol "D:P"{flags}(symbol "P_1_1"{pins}))"#)
}
fn source(libraries: &str) -> String {
    format!(
        r#"(kicad_sch(version 20250227)(generator eeschema)(uuid Root)(lib_symbols {libraries}))"#
    )
}
fn document(libraries: &str) -> SchematicDocument {
    SchematicDocument::parse_named_for_import_read_only("groups.kicad_sch", source(libraries))
        .unwrap()
        .document
}

fn assert_earlier_header_refusal(libraries: &str) {
    // Existing raw admission checks these consumed headers before a checked
    // query can exist. Preserve that boundary instead of bypassing it.
    let error =
        SchematicDocument::parse_named_for_import_read_only("groups.kicad_sch", source(libraries))
            .unwrap_err();
    assert_eq!(error.kind, Error::Schematic);
    assert_eq!(error.source_path.as_deref(), Some("groups.kicad_sch"));
    assert!(
        error
            .message
            .contains("selected schematic form has an invalid header")
    );
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test verifies jumper-group order, selectors, and source isolation end to end"
)]
fn original_group_order_selectors_and_source_outlive_mutated_raw_projection() {
    let input = source(&library(
        r#"(jumper_pin_groups("1" "3")("2" "4"))(jumper_pin_groups("3" "4"))"#,
        &four_pins(),
    ));
    let (doc, mut raw) =
        SchematicDocument::parse_named_with_definition("groups.kicad_sch", input.clone()).unwrap();
    raw.library_symbols[0].jumper_pin_groups.clear();
    raw.library_symbols[0].duplicate_pin_numbers_are_jumpers = true;
    let view = doc.power_sources(Limits::default()).unwrap();
    let read = view.library_jumper_groups("D:P").unwrap().unwrap();
    assert_eq!(read.selected().name, "D:P");
    assert_eq!(read.root().name, "D:P");
    assert_eq!(read.groups().len(), 3);
    for (index, (block, group, expected)) in [
        (0, 0, vec!["1", "3"]),
        (0, 1, vec!["2", "4"]),
        (1, 0, vec!["3", "4"]),
    ]
    .into_iter()
    .enumerate()
    {
        let row = &read.groups()[index];
        assert_eq!((row.block_ordinal, row.group_ordinal), (block, group));
        let facts = row.group.as_ref().unwrap();
        assert!(!facts.is_noop());
        assert_eq!(facts.raw_members(), expected.as_slice());
        for member in facts.members() {
            let selector = member.selector();
            assert_eq!(selector.library_ordinal, read.root().form.ordinal);
            assert_eq!(selector.drawing_ordinal, 0);
            assert_eq!(
                selector.pin_ordinal,
                member.number().parse::<usize>().unwrap() - 1
            );
            assert_eq!(member.raw_pin_number(), member.number());
            assert!(doc.source()[member.source_range()].starts_with("(pin passive"));
            assert!(
                doc.source()[member.source_range()]
                    .contains(&format!("(number \"{}\")", member.number()))
            );
        }
        assert!(doc.source()[row.source_range.clone()].starts_with('('));
    }
    assert_eq!(doc.source(), input);
    assert!(view.library_jumper_groups("D:Absent").unwrap().is_none());
}

#[test]
fn empty_singleton_and_repeated_member_sets_are_native_noops_not_content_errors() {
    let doc = document(&library(
        r#"(jumper_pin_groups() ("missing") ("1" "1") ("1" "3" "1"))(jumper_pin_groups)"#,
        &four_pins(),
    ));
    let view = doc.power_sources(Limits::default()).unwrap();
    let read = view.library_jumper_groups("D:P").unwrap().unwrap();
    assert_eq!(read.groups().len(), 4);
    for row in &read.groups()[..3] {
        let group = row.group.as_ref().unwrap();
        assert!(group.is_noop());
        assert!(
            group.members().is_empty(),
            "no-op grants no pin binding authority"
        );
    }
    let group = read.groups()[3].group.as_ref().unwrap();
    assert!(!group.is_noop());
    assert_eq!(group.raw_members(), ["1", "3", "1"]);
    assert_eq!(
        group
            .members()
            .iter()
            .map(|p| p.number())
            .collect::<Vec<_>>(),
        ["1", "3"]
    );
}

#[test]
fn flattened_root_groups_append_while_derived_declarations_do_not_override_or_merge() {
    // Native LIB_SYMBOL::Flatten copies root graphics/groups; derived overrides
    // cover fields/keywords/filters and exclusions, never jumper declarations.
    let base = library(
        r#"(jumper_pin_groups("1" "3"))(jumper_pin_groups("2" "4"))"#,
        &four_pins(),
    );
    let libraries = format!(
        r#"{base}(symbol "D:Middle"(extends "D:P")(jumper_pin_groups("1" "2")))(symbol "D:Leaf"(extends "D:Middle")(jumper_pin_groups("3" "4")))"#
    );
    let doc = document(&libraries);
    let view = doc.power_sources(Limits::default()).unwrap();
    let read = view.library_jumper_groups("D:Leaf").unwrap().unwrap();
    assert_eq!(read.selected().name, "D:Leaf");
    assert_eq!(read.root().name, "D:P");
    assert_eq!(read.groups().len(), 2);
    assert_eq!(
        read.groups()[0].group.as_ref().unwrap().raw_members(),
        ["1", "3"]
    );
    assert_eq!(
        read.groups()[1].group.as_ref().unwrap().raw_members(),
        ["2", "4"]
    );
    let escaped_parent = document(&format!(
        r#"{}(symbol "Leaf"(extends "D:{{slash}}P"))"#,
        base.replace("D:P", "D:/P")
    ));
    assert_eq!(
        escaped_parent
            .power_sources(Limits::default())
            .unwrap()
            .library_jumper_groups("Leaf")
            .unwrap()
            .unwrap()
            .root()
            .name,
        "D:/P"
    );
}

#[test]
fn malformed_member_and_block_tokens_refuse_locally_without_losing_independent_groups() {
    for bad in [
        r#"(jumper_pin_groups(1 "3")("1" ("3")))"#.to_owned(),
        r#"("jumper_pin_groups"("1" "3"))"#.to_owned(),
        "(jumper_pin_groups(\"1\"\u{00a0}\"3\"))".to_owned(),
    ] {
        let doc = document(&library(
            &(bad + r#"(jumper_pin_groups("2" "4"))"#),
            &four_pins(),
        ));
        let view = doc.power_sources(Limits::default()).unwrap();
        let read = view.library_jumper_groups("D:P").unwrap().unwrap();
        assert!(
            read.groups()
                .iter()
                .any(|g| matches!(&g.group, Err(e) if e.kind == Error::Schematic))
        );
        assert_eq!(
            read.groups()
                .last()
                .unwrap()
                .group
                .as_ref()
                .unwrap()
                .raw_members(),
            ["2", "4"]
        );
    }
}

#[test]
fn group_local_member_frontiers_and_earlier_quoted_pin_role_admission() {
    let baseline = four_pins();
    for (pins, first_group) in [
        (baseline.clone(), r#"("missing" "3")"#),
        (baseline.clone() + &pin("1", "passive", ""), r#"("1" "3")"#),
        (
            baseline.replace(&pin("1", "passive", ""), &pin("1", "no_connect", "")),
            r#"("1" "3")"#,
        ),
        (
            baseline.replace(
                &pin("1", "passive", ""),
                &pin("1", "passive", r#"(alternate "Alt" output line)"#),
            ),
            r#"("1" "3")"#,
        ),
        (
            baseline.replace(&pin("1", "passive", ""), &pin("1", "future_role", "")),
            r#"("1" "3")"#,
        ),
    ] {
        let doc = document(&library(
            &format!(r#"(jumper_pin_groups{first_group}("2" "4"))"#),
            &pins,
        ));
        let view = doc.power_sources(Limits::default()).unwrap();
        let read = view.library_jumper_groups("D:P").unwrap().unwrap();
        assert_eq!(
            read.groups()[0].group.as_ref().unwrap_err().kind,
            Error::Schematic
        );
        assert_eq!(
            read.groups()[1].group.as_ref().unwrap().raw_members(),
            ["2", "4"]
        );
    }
    assert_earlier_header_refusal(&library(
        r#"(jumper_pin_groups("1" "3")("2" "4"))"#,
        &baseline.replace("(number \"1\")", "(\"number\" \"1\")"),
    ));
}

#[test]
fn pin_number_loading_is_distinct_from_exact_untrimmed_group_strings() {
    let pins = pin(" A ", "passive", "") + &pin("2", "passive", "");
    let doc = document(&library(
        r#"(jumper_pin_groups("_A_" "2")(" A " "2")("_a_" "2"))"#,
        &pins,
    ));
    let view = doc.power_sources(Limits::default()).unwrap();
    let read = view.library_jumper_groups("D:P").unwrap().unwrap();
    let member = &read.groups()[0].group.as_ref().unwrap().members()[0];
    assert_eq!((member.raw_pin_number(), member.number()), (" A ", "_A_"));
    for row in &read.groups()[1..] {
        assert_eq!(row.group.as_ref().unwrap_err().kind, Error::Schematic);
    }
}

#[test]
fn literal_utf8_and_ascii_escapes_do_not_admit_nonascii_byte_escape_aliases() {
    // Native DSN lexer decodes \xC3\xA9 as UTF-8 é; the generic Source AST
    // instead yields Ã©. This facet must refuse rather than bind that other pin.
    let pins = pin("1", "passive", "")
        + &pin("2", "passive", "")
        + &pin("é", "passive", "")
        + &pin("Ã©", "passive", "");
    let doc = document(&library(
        r#"(jumper_pin_groups("\x31" "\062")("\xC3\xA9" "2")("é" "2")("Ã©" "2"))"#,
        &pins,
    ));
    let view = doc.power_sources(Limits::default()).unwrap();
    let read = view.library_jumper_groups("D:P").unwrap().unwrap();
    assert_eq!(
        read.groups()[0].group.as_ref().unwrap().raw_members(),
        ["1", "2"]
    );
    assert!(
        read.groups()[1]
            .group
            .as_ref()
            .unwrap_err()
            .message
            .contains("byte escape")
    );
    assert_eq!(
        read.groups()[2].group.as_ref().unwrap().members()[0].number(),
        "é"
    );
    assert_eq!(
        read.groups()[3].group.as_ref().unwrap().members()[0].number(),
        "Ã©"
    );

    for escaped_pin in [r"\xC3\xA9", r"\303\251"] {
        let doc = document(&library(
            r#"(jumper_pin_groups("Ã©" "2"))"#,
            &(pins.clone() + &pin(escaped_pin, "passive", "")),
        ));
        let view = doc.power_sources(Limits::default()).unwrap();
        let read = view.library_jumper_groups("D:P").unwrap().unwrap();
        assert!(
            read.groups()[0]
                .group
                .as_ref()
                .unwrap_err()
                .message
                .contains("unknown original pin number")
        );
    }
    let doc = document(&library(
        r#"(jumper_pin_groups("1" "2"))"#,
        &(pin(r"\x31", "passive", "") + &pin("2", "passive", "")),
    ));
    assert_eq!(
        doc.power_sources(Limits::default())
            .unwrap()
            .library_jumper_groups("D:P")
            .unwrap()
            .unwrap()
            .groups()[0]
            .group
            .as_ref()
            .unwrap()
            .members()[0]
            .raw_pin_number(),
        "1"
    );
}

#[test]
fn single_unit_body_profile_is_required_only_for_actual_binding_groups() {
    for extra_drawing in [r#"(symbol "P_2_1")"#, r#"(symbol "P_1_2")"#] {
        let lib = library(r#"(jumper_pin_groups()("missing")("1" "3"))"#, &four_pins());
        let lib = format!("{}{extra_drawing})", &lib[..lib.len() - 1]);
        let doc = document(&lib);
        let view = doc.power_sources(Limits::default()).unwrap();
        let read = view.library_jumper_groups("D:P").unwrap().unwrap();
        assert!(read.groups()[0].group.as_ref().unwrap().is_noop());
        assert!(read.groups()[1].group.as_ref().unwrap().is_noop());
        assert_eq!(
            read.groups()[2].group.as_ref().unwrap_err().kind,
            Error::Schematic
        );
    }
    let no_groups = r#"(symbol "D:P"(symbol "P_2_2"(pin no_connect line(number "1")))(symbol "P_3_1"(pin future_role line)))"#;
    let doc = document(no_groups);
    let view = doc
        .power_sources(Limits {
            max_contacts: 0,
            ..Limits::default()
        })
        .unwrap();
    assert!(
        view.library_jumper_groups("D:P")
            .unwrap()
            .unwrap()
            .groups()
            .is_empty()
    );
}

#[test]
fn common_unit_body_and_header_validation_keep_original_definition_scope() {
    let common = library(r#"(jumper_pin_groups("1" "3"))"#, &four_pins()).replace("P_1_1", "P_0_0");
    let doc = document(&common);
    assert_eq!(
        doc.power_sources(Limits::default())
            .unwrap()
            .library_jumper_groups("D:P")
            .unwrap()
            .unwrap()
            .groups()[0]
            .group
            .as_ref()
            .unwrap()
            .members()
            .len(),
        2
    );
    let quoted = common.replacen("(symbol \"D:P\"", "(\"symbol\" \"D:P\"", 1);
    assert_earlier_header_refusal(&quoted);
}

#[test]
fn selected_root_and_parent_names_refuse_byte_escape_aliases_and_non_native_gaps() {
    let base = library(r#"(jumper_pin_groups("1" "3"))"#, &four_pins());
    let numeric_name = base
        .replace("\"D:P\"", "\"123\"")
        .replace("P_1_1", "123_1_1");
    let doc = document(&numeric_name);
    assert_eq!(
        doc.power_sources(Limits::default())
            .unwrap()
            .library_jumper_groups("123")
            .unwrap()
            .unwrap()
            .groups()
            .len(),
        1
    );
    for (libraries, key) in [
        (
            numeric_name.replacen("(symbol \"123\"", "(symbol 123", 1),
            "123",
        ),
        (
            format!(r#"{numeric_name}(symbol "Leaf"(extends 123))"#),
            "Leaf",
        ),
    ] {
        let doc = document(&libraries);
        let error = doc
            .power_sources(Limits::default())
            .unwrap()
            .library_jumper_groups(key)
            .unwrap_err();
        assert_eq!(error.kind, Error::Schematic);
        assert!(error.message.contains("SYMBOL token"));
    }
    let ascii = document(&base.replacen("\"D:P\"", r#""\x44:P""#, 1));
    assert_eq!(
        ascii
            .power_sources(Limits::default())
            .unwrap()
            .library_jumper_groups("D:P")
            .unwrap()
            .unwrap()
            .groups()
            .len(),
        1
    );
    let unicode = base.replace("D:P", "Ã©").replace("P_1_1", "Ã©_1_1");
    for (libraries, selected) in [
        (unicode.replacen("\"Ã©\"", r#""\xC3\xA9""#, 1), "Ã©"),
        (
            format!(r#"{unicode}(symbol "Leaf"(extends "\xC3\xA9"))"#),
            "Leaf",
        ),
        (
            format!(
                r#"{}(symbol "Leaf"(extends "Ã©"))"#,
                unicode.replacen("\"Ã©\"", r#""\xC3\xA9""#, 1)
            ),
            "Leaf",
        ),
    ] {
        let doc = document(&libraries);
        let error = doc
            .power_sources(Limits::default())
            .unwrap()
            .library_jumper_groups(selected)
            .unwrap_err();
        assert_eq!(error.kind, Error::Schematic);
        assert!(error.message.contains("byte escape"));
    }
    let bad_root = base.replacen("(symbol \"D:P\"", "(symbol\u{00a0}\"D:P\"", 1);
    for (libraries, selected) in [
        (bad_root.clone(), "D:P"),
        (
            format!("{base}(symbol\u{00a0}\"Leaf\"(extends \"D:P\"))"),
            "Leaf",
        ),
        (
            format!(r#"{bad_root}(symbol "Leaf"(extends "D:P"))"#),
            "Leaf",
        ),
        (
            format!("{base}(symbol \"Leaf\"(extends\u{00a0}\"D:P\"))"),
            "Leaf",
        ),
    ] {
        let doc = document(&libraries);
        let error = doc
            .power_sources(Limits::default())
            .unwrap()
            .library_jumper_groups(selected)
            .unwrap_err();
        assert_eq!(error.kind, Error::Schematic);
        assert!(error.message.contains("DSN ASCII separators"));
    }
}

#[test]
fn source_row_member_candidate_and_inheritance_limits_fail_without_partial_receipts() {
    let doc = document(&library(r#"(jumper_pin_groups("1" "3"))"#, &four_pins()));
    let view = doc
        .power_sources(Limits {
            max_contacts: 0,
            ..Limits::default()
        })
        .unwrap();
    assert_eq!(
        view.library_jumper_groups("D:P").unwrap_err().kind,
        Error::ResourceLimit
    );
    let many = (0..20).map(|i| format!("\"{i}\" ")).collect::<String>();
    let doc = document(&library(&format!("(jumper_pin_groups({many}))"), ""));
    let view = doc
        .power_sources(Limits {
            max_pin_rows: 4,
            ..Limits::default()
        })
        .unwrap();
    let error = view.library_jumper_groups("D:P").unwrap_err();
    assert_eq!(error.kind, Error::ResourceLimit);
    assert!(error.message.contains("combined row/member"));
    let derived = document(&format!(
        r#"{}(symbol "Leaf"(extends "D:P"))"#,
        library("", "")
    ));
    let view = derived
        .power_sources(Limits {
            max_inheritance_depth: 1,
            ..Limits::default()
        })
        .unwrap();
    assert_eq!(
        view.library_jumper_groups("Leaf").unwrap_err().kind,
        Error::ResourceLimit
    );
}
