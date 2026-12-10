use kicad_monkey_contracts::generated::source_bundle_manifest::{
    SourceBundleManifestA0, SourceBundleSource, SourceKind,
};
use kicad_monkey_core::{
    SchematicBundleIndex, SourceBundle, canonical_bus_member_name, expand_schematic_bus_label,
    is_schematic_bus_label, parse_schematic_bus_group, parse_schematic_bus_vector,
};
use std::collections::HashMap;

#[test]
fn vector_parity_covers_order_suffixes_and_invalid_forms() {
    let parsed = parse_schematic_bus_vector("D[7..0]")
        .expect("descending vector")
        .expect("vector syntax");
    assert_eq!(parsed.prefix, "D");
    assert_eq!(
        parsed.members,
        ["D0", "D1", "D2", "D3", "D4", "D5", "D6", "D7"]
    );
    for (text, expected) in [
        ("DIFF[0..1]+", ["DIFF0+", "DIFF1+"]),
        ("D[0..1]-", ["D0-", "D1-"]),
        ("DP[0..1]P", ["DP0P", "DP1P"]),
        ("DN[0..1]N", ["DN0N", "DN1N"]),
    ] {
        assert_eq!(
            parse_schematic_bus_vector(text)
                .expect("valid suffixed vector")
                .expect("vector")
                .members,
            expected
        );
    }
    for text in [
        "X[3..3]", "D[0..1]Z", "[0..3]", "D[0..3", "D[A..B]", "D[..3]", "D[1..]", "VCC", "{A,B,C}",
    ] {
        assert_eq!(
            parse_schematic_bus_vector(text).expect("invalid form"),
            None,
            "{text}"
        );
    }
}

#[test]
fn group_parity_covers_separators_prefixes_and_recursive_members() {
    for (text, prefix, members) in [
        ("{A,B,C}", "", vec!["A", "B", "C"]),
        ("{A B C}", "", vec!["A", "B", "C"]),
        ("MIX{A,B}", "MIX", vec!["A", "B"]),
        ("{D[0..3],CLK}", "", vec!["D[0..3]", "CLK"]),
        ("{A, B,C  D}", "", vec!["A", "B", "C", "D"]),
    ] {
        let parsed = parse_schematic_bus_group(text)
            .expect("valid group")
            .expect("group syntax");
        assert_eq!(parsed.prefix, prefix);
        assert_eq!(parsed.members, members, "{text}");
    }
    for text in ["{A,B,C", "{A,B}xx", "ABC", "{}", "My Bus{A B}"] {
        assert_eq!(
            parse_schematic_bus_group(text).expect("invalid group"),
            None,
            "{text}"
        );
    }
}

#[test]
fn current_kicad_formatting_quoting_and_escaping_vectors_are_preserved() {
    for (text, prefix, members) in [
        ("D_{[1..2]}", "D", vec!["D1", "D2"]),
        (
            "bus_~{label}[0..2]",
            "bus_~{label}",
            vec!["bus_~{label}0", "bus_~{label}1", "bus_~{label}2"],
        ),
        (
            "bus_^{label}[0..2]",
            "bus_^{label}",
            vec!["bus_^{label}0", "bus_^{label}1", "bus_^{label}2"],
        ),
        (
            "bus__{label}[0..2]",
            "bus__{label}",
            vec!["bus__{label}0", "bus__{label}1", "bus__{label}2"],
        ),
        (
            "\"Data Bus\"[1..2]",
            "Data Bus",
            vec!["Data Bus1", "Data Bus2"],
        ),
        (
            "Data\\ Bus[1..2]",
            "Data Bus",
            vec!["Data Bus1", "Data Bus2"],
        ),
        ("I^{2}C[0..1]", "I^{2}C", vec!["I^{2}C0", "I^{2}C1"]),
        (
            "~{BE[0..3]}",
            "~{BE",
            vec!["~{BE0}", "~{BE1}", "~{BE2}", "~{BE3}"],
        ),
    ] {
        let parsed = parse_schematic_bus_vector(text)
            .expect("KiCad vector")
            .expect("vector syntax");
        assert_eq!(parsed.prefix, prefix, "{text}");
        assert_eq!(parsed.members, members, "{text}");
    }

    for (text, prefix, members) in [
        (
            "MEM{D_{[1..2]} ~{LATCH}}",
            "MEM",
            vec!["D_{[1..2]}", "~{LATCH}"],
        ),
        ("My\\ Bus{NET1 NET2}", "My Bus", vec!["NET1", "NET2"]),
        ("\"My Bus\"{NET1 NET2}", "My Bus", vec!["NET1", "NET2"]),
        (
            "BUS{Net\\ One Net\\ Two}",
            "BUS",
            vec!["Net\\ One", "Net\\ Two"],
        ),
        (
            "BUS{\"Net One\" \"Net Two\"}",
            "BUS",
            vec!["Net\\ One", "Net\\ Two"],
        ),
        (
            "MEM{~{CAS} ~{RAS} ~{WE} A[2..0]}",
            "MEM",
            vec!["~{CAS}", "~{RAS}", "~{WE}", "A[2..0]"],
        ),
        ("I^{2}C{SDA SCL}", "I^{2}C", vec!["SDA", "SCL"]),
    ] {
        let parsed = parse_schematic_bus_group(text)
            .expect("KiCad group")
            .expect("group syntax");
        assert_eq!(parsed.prefix, prefix, "{text}");
        assert_eq!(parsed.members, members, "{text}");
    }
}

#[test]
fn expansion_matches_python_alias_group_and_vector_semantics() {
    let aliases = HashMap::from([
        (
            "INNER".to_owned(),
            vec!["X[0..1]".to_owned(), "Y".to_owned()],
        ),
        ("OUTER".to_owned(), vec!["INNER".to_owned(), "Z".to_owned()]),
        (
            "OUTER_GROUP".to_owned(),
            vec!["{INNER}".to_owned(), "Z".to_owned()],
        ),
    ]);
    for (text, expected) in [
        ("VCC", vec!["VCC"]),
        ("D[0..2]", vec!["D0", "D1", "D2"]),
        ("{D[0..1]+,CLK}", vec!["D0+", "D1+", "CLK"]),
        ("MIX{A,B}", vec!["MIX.A", "MIX.B"]),
        // Bare alias member `INNER` inside `OUTER` is a plain net (KiCad sch_connection.cpp:184-205).
        ("OUTER", vec!["INNER", "Z"]),
        ("TOP{OUTER,CLK}", vec!["TOP.INNER", "TOP.Z", "TOP.CLK"]),
        // Group-wrapped `{INNER}` inside an alias still expands `INNER`.
        ("OUTER_GROUP", vec!["X0", "X1", "Y", "Z"]),
        (
            "TOP{OUTER_GROUP,CLK}",
            vec!["TOP.X0", "TOP.X1", "TOP.Y", "TOP.Z", "TOP.CLK"],
        ),
        (
            "BUS{\"Data Bus\"[1..2] PLAIN}",
            vec!["BUS.Data Bus1", "BUS.Data Bus2", "BUS.PLAIN"],
        ),
    ] {
        assert_eq!(
            expand_schematic_bus_label(text, &aliases).expect("bus expansion"),
            expected,
            "{text}"
        );
    }
    assert_eq!(canonical_bus_member_name("ADC0{slash}GPIO0"), "ADC0/GPIO0");
}

/// Bare alias members naming another alias stay plain scalar nets (matching KiCad),
/// while a group-wrapped cycle (`{CYCLE}` -> `{CTRL}`) keeps the repeated alias as
/// one scalar member and continues expanding.
#[test]
fn an_alias_met_again_in_its_own_expansion_is_one_scalar_member() {
    let bare_aliases = HashMap::from([
        (
            "CTRL".to_owned(),
            vec!["CTRL_A".to_owned(), "CTRL_B".to_owned(), "CYCLE".to_owned()],
        ),
        ("CYCLE".to_owned(), vec!["CTRL".to_owned()]),
    ]);
    for (text, expected) in [
        ("{CTRL}", vec!["CTRL_A", "CTRL_B", "CYCLE"]),
        ("BUS{CTRL}", vec!["BUS.CTRL_A", "BUS.CTRL_B", "BUS.CYCLE"]),
        ("CYCLE", vec!["CTRL"]),
    ] {
        assert_eq!(
            expand_schematic_bus_label(text, &bare_aliases).expect("bare alias member"),
            expected,
            "{text}"
        );
    }

    let group_cycle = HashMap::from([
        (
            "CTRL".to_owned(),
            vec![
                "CTRL_A".to_owned(),
                "CTRL_B".to_owned(),
                "{CYCLE}".to_owned(),
            ],
        ),
        ("CYCLE".to_owned(), vec!["{CTRL}".to_owned()]),
    ]);
    for (text, expected) in [
        ("{CTRL}", vec!["CTRL_A", "CTRL_B", "CTRL"]),
        ("BUS{CTRL}", vec!["BUS.CTRL_A", "BUS.CTRL_B", "BUS.CTRL"]),
        ("CYCLE", vec!["CTRL_A", "CTRL_B", "CYCLE"]),
    ] {
        assert_eq!(
            expand_schematic_bus_label(text, &group_cycle).expect("a cycle expands"),
            expected,
            "{text}"
        );
    }
}

#[test]
fn predicate_recognizes_only_valid_vector_and_group_forms() {
    for text in ["D[7..0]", "D[0..1]+", "{A,B,C}", "MIX{A,B}"] {
        assert!(is_schematic_bus_label(text).expect("bus predicate"));
    }
    for text in ["VCC", "/SIG", "Net-(R1-1)", "GND"] {
        assert!(!is_schematic_bus_label(text).expect("plain predicate"));
    }
}

#[test]
fn schematic_bus_aliases_are_typed_in_source_order() {
    let root = br#"(kicad_sch
      (bus_alias "MEM" (members "A0" "A1"))
      (bus_alias "CTRL" (members "CLK")))"#
        .to_vec();
    let source = bundle(root);
    let index = SchematicBundleIndex::build(&source).expect("typed bus aliases");
    let aliases = &index
        .definition("design/root.kicad_sch")
        .expect("root definition")
        .bus_aliases;
    assert_eq!(aliases.len(), 2);
    assert_eq!(aliases[0].name, "MEM");
    assert_eq!(aliases[0].members, ["A0", "A1"]);
    assert_eq!(aliases[1].name, "CTRL");
    assert_eq!(aliases[1].members, ["CLK"]);

    SchematicBundleIndex::build(&source).expect("bus aliases index");
}

fn bundle(root: Vec<u8>) -> SourceBundle {
    let project = b"{}".to_vec();
    let sources = vec![
        descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
        descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
    ];
    SourceBundle::from_manifest(
        SourceBundleManifestA0 {
            project_path: Some("design/root.kicad_pro".to_owned()),
            root_schematic_path: "design/root.kicad_sch".to_owned(),
            schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
            sources,
            type_: "kicad_monkey.source_bundle_manifest".to_owned(),
            version: "a0".to_owned(),
        },
        vec![project, root],
    )
    .expect("source bundle")
}

fn descriptor(path: &str, kind: SourceKind, slot: u32, bytes: &[u8]) -> SourceBundleSource {
    SourceBundleSource {
        kind,
        path: path.to_owned(),
        slot: slot.into(),
        source_bytes: bytes.len().to_string().into(),
    }
}
