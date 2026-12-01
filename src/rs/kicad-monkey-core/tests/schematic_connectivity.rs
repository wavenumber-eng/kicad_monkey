use kicad_monkey_contracts::generated::source_bundle_manifest::{
    SourceBundleManifestA0, SourceBundleSource, SourceKind,
};
use kicad_monkey_core::{
    SchematicBundleIndex, SchematicDriverPriority, SchematicPoint, SchematicWireDriverKind,
    SourceBundle, build_schematic_occurrence_subgraphs, build_schematic_scalar_design_nets,
};

#[test]
fn occurrence_subgraphs_attach_exact_carriers_without_attaching_pins_mid_segment() {
    let index = index(
        br#"(kicad_sch
          (uuid root)
          (lib_symbols
            (symbol "Demo:Part"
              (symbol "Demo:Part_1_1"
                (pin passive line (at 0 0 0) (name "P1") (number "1"))
                (pin passive line (at 7 0 0) (name "MID") (number "2")))))
          (wire (pts (xy 0 0) (xy 10 0)) (uuid horizontal))
          (wire (pts (xy 5 5) (xy 5 0)) (uuid vertical))
          (junction (at 5 0) (uuid junction))
          (label "SIG" (at 8 0 0) (uuid label))
          (no_connect (at 0 0) (uuid nc))
          (symbol (lib_id "Demo:Part") (lib_name "Demo:Part")
            (at 0 0 0) (uuid placed)
            (property "Reference" "U1") (property "Value" "Part")))"#,
    );
    let subgraphs =
        build_schematic_occurrence_subgraphs(&index, 1).expect("occurrence connectivity");

    let signal = subgraphs
        .iter()
        .find(|subgraph| subgraph.chosen_name == "SIG")
        .expect("labelled wire subgraph");
    assert_eq!(signal.chosen_priority, SchematicDriverPriority::LocalLabel);
    assert_eq!(
        signal.chosen_kind,
        Some(SchematicWireDriverKind::LocalLabel)
    );
    assert_eq!(
        points(&signal.coords),
        [
            [0, 0],
            [50_000, 0],
            [50_000, 50_000],
            [80_000, 0],
            [100_000, 0]
        ]
    );
    assert!(signal.no_connect);
    assert_eq!(signal.pin_drivers.len(), 1);
    assert_eq!(signal.pin_drivers[0].pin_number, "1");

    let middle_pin = subgraphs
        .iter()
        .find(|subgraph| {
            subgraph
                .pin_drivers
                .iter()
                .any(|driver| driver.pin_number == "2")
        })
        .expect("middle pin singleton");
    assert_eq!(points(&middle_pin.coords), [[70_000, 0]]);
    assert!(middle_pin.label_drivers.is_empty());
}

#[test]
fn canonical_bus_members_merge_distinct_wire_label_spellings() {
    let index = index(
        br#"(kicad_sch
          (uuid root)
          (bus_alias "BUS" (members "A/B"))
          (bus (pts (xy 0 20) (xy 10 20)) (uuid bus))
          (bus_entry (at 2 20) (size 0 -5) (uuid tap-a))
          (bus_entry (at 8 20) (size 0 -5) (uuid tap-b))
          (wire (pts (xy 2 15) (xy 2 10)) (uuid wire-a))
          (wire (pts (xy 8 15) (xy 8 10)) (uuid wire-b))
          (label "A{slash}B" (at 2 10 0) (uuid label-a))
          (label "A/B" (at 8 10 0) (uuid label-b))
          (global_label "BUS" (shape output) (at 0 20 0) (uuid bus-name)))"#,
    );
    let subgraphs =
        build_schematic_occurrence_subgraphs(&index, 1).expect("bus member connectivity");
    let member = subgraphs
        .iter()
        .find(|subgraph| subgraph.chosen_name == "A/B")
        .expect("canonical member subgraph");
    assert_eq!(member.label_drivers.len(), 2);
    assert_eq!(
        points(&member.coords),
        [
            [20_000, 100_000],
            [20_000, 150_000],
            [80_000, 100_000],
            [80_000, 150_000]
        ]
    );
}

#[test]
fn stacked_pins_power_priority_and_hidden_no_connects_are_materialized() {
    let index = index(
        br##"(kicad_sch
          (uuid root)
          (lib_symbols
            (symbol "Demo:Stacked"
              (symbol "Demo:Stacked_1_1"
                (pin passive line (at 0 0 0) (name "PAD") (number "[A1-A4, B7]"))))
            (symbol "power:LOCAL" (power local)
              (symbol "power:LOCAL_1_1"
                (pin power_in line (at 0 0 0) (name "PWR") (number "1"))))
            (symbol "Demo:NC"
              (symbol "Demo:NC_1_1"
                (pin no_connect line (at 0 0 0) (name "NC1") (number "1") (hide yes))
                (pin no_connect line (at 0 0 0) (name "NC2") (number "2") (hide yes)))))
          (symbol (lib_id "Demo:Stacked") (lib_name "Demo:Stacked")
            (at 0 0 0) (uuid stacked)
            (property "Reference" "J1") (property "Value" "Stacked"))
          (symbol (lib_id "power:LOCAL") (lib_name "power:LOCAL")
            (at 20 0 0) (uuid power)
            (property "Reference" "#PWR01") (property "Value" "+3V3_LOCAL"))
          (symbol (lib_id "Demo:NC") (lib_name "Demo:NC")
            (at 40 0 0) (uuid nc)
            (property "Reference" "U1") (property "Value" "NC")))"##,
    );
    let subgraphs = build_schematic_occurrence_subgraphs(&index, 1).expect("pin semantics");

    let stacked = subgraphs
        .iter()
        .find(|subgraph| subgraph.pin_drivers.iter().any(|pin| pin.reference == "J1"))
        .expect("stacked pin subgraph");
    assert_eq!(
        stacked
            .pin_drivers
            .iter()
            .map(|pin| (pin.pin_number.as_str(), pin.pin_name.as_str()))
            .collect::<Vec<_>>(),
        [
            ("A1", "PAD_A1"),
            ("A2", "PAD_A2"),
            ("A3", "PAD_A3"),
            ("A4", "PAD_A4"),
            ("B7", "PAD_B7"),
        ]
    );

    let power = subgraphs
        .iter()
        .find(|subgraph| subgraph.chosen_name == "+3V3_LOCAL")
        .expect("local power subgraph");
    assert_eq!(
        power.chosen_priority,
        SchematicDriverPriority::LocalPowerPin
    );
    assert_eq!(
        power.chosen_kind,
        Some(SchematicWireDriverKind::LocalPowerPin)
    );

    let hidden = subgraphs
        .iter()
        .filter(|subgraph| subgraph.pin_drivers.iter().any(|pin| pin.reference == "U1"))
        .collect::<Vec<_>>();
    assert_eq!(hidden.len(), 2);
    assert_ne!(hidden[0].coords, hidden[1].coords);
}

#[test]
fn pin_svg_ids_require_an_actually_rendered_pin_operation() {
    let index = index(
        br#"(kicad_sch
          (uuid root)
          (lib_symbols
            (symbol "Demo:Collapsed"
              (pin_numbers (hide yes))
              (pin_names (offset 0) (hide yes))
              (symbol "Demo:Collapsed_1_1"
                (pin passive line (at 0 0 0) (length 0)
                  (name "~") (number "1"))))
            (symbol "Demo:Length"
              (pin_numbers (hide yes))
              (pin_names (hide yes))
              (symbol "Demo:Length_1_1"
                (pin passive line (at 0 0 0) (length 2.54)
                  (name "~") (number "1"))))
            (symbol "Demo:Decorated"
              (pin_numbers (hide yes))
              (pin_names (hide yes))
              (symbol "Demo:Decorated_1_1"
                (pin passive inverted (at 0 0 0) (length 0)
                  (name "~") (number "1"))))
            (symbol "Demo:Named"
              (pin_numbers (hide yes))
              (symbol "Demo:Named_1_1"
                (pin passive line (at 0 0 0) (length 0)
                  (name "VISIBLE") (number "1"))))
            (symbol "Demo:ZeroText"
              (pin_numbers (hide yes))
              (symbol "Demo:ZeroText_1_1"
                (pin passive line (at 0 0 0) (length 0)
                  (name "SUPPRESSED" (effects (font (size 0 1.27))))
                  (number "1")))))
          (symbol (lib_id "Demo:Collapsed") (lib_name "Demo:Collapsed")
            (at 0 0 0) (uuid collapsed)
            (property "Reference" "P1")
            (pin "1" (uuid collapsed-pin)))
          (symbol (lib_id "Demo:Length") (lib_name "Demo:Length")
            (at 20 0 0) (uuid length)
            (property "Reference" "P2")
            (pin "1" (uuid length-pin)))
          (symbol (lib_id "Demo:Decorated") (lib_name "Demo:Decorated")
            (at 40 0 0) (uuid decorated)
            (property "Reference" "P3")
            (pin "1" (uuid decorated-pin)))
          (symbol (lib_id "Demo:Named") (lib_name "Demo:Named")
            (at 60 0 0) (uuid named)
            (property "Reference" "P4")
            (pin "1" (uuid named-pin)))
          (symbol (lib_id "Demo:ZeroText") (lib_name "Demo:ZeroText")
            (at 80 0 0) (uuid zero-text)
            (property "Reference" "P5")
            (pin "1" (uuid zero-text-pin))))"#,
    );
    let subgraphs =
        build_schematic_occurrence_subgraphs(&index, 1).expect("pin SVG selector semantics");

    let pin_svg_id = |reference: &str| {
        subgraphs
            .iter()
            .flat_map(|subgraph| &subgraph.pin_drivers)
            .find(|driver| driver.reference == reference)
            .expect("pin driver")
            .pin_svg_id
            .clone()
    };
    assert_eq!(pin_svg_id("P1"), "");
    assert_eq!(pin_svg_id("P2"), "length-pin");
    assert_eq!(pin_svg_id("P3"), "decorated-pin");
    assert_eq!(pin_svg_id("P4"), "named-pin");
    assert_eq!(pin_svg_id("P5"), "");

    let design = build_schematic_scalar_design_nets(&index, 1).expect("design net SVG fallbacks");
    let terminal_svg_id = |designator: &str| {
        design
            .nets
            .iter()
            .flat_map(|net| &net.terminals)
            .find(|terminal| terminal.designator == designator)
            .expect("design net terminal")
            .svg_id
            .clone()
    };
    assert_eq!(terminal_svg_id("P1"), "collapsed");
    assert_eq!(terminal_svg_id("P2"), "length-pin");
}

#[test]
fn wide_graphical_ids_are_batched_and_deduplicated() {
    let wire_count = 2_048;
    let ids = (0..wire_count)
        .map(|ordinal| format!("wire-{ordinal:04}"))
        .collect::<Vec<_>>();
    let wires = ids
        .iter()
        .map(|id| format!("(wire (pts (xy 0 0) (xy 10 0)) (uuid {id}))"))
        .collect::<String>();
    let source = format!("(kicad_sch (uuid root) {wires})");
    let index = index(source.as_bytes());
    let subgraphs =
        build_schematic_occurrence_subgraphs(&index, 1).expect("wide graphical IDs compile");
    assert_eq!(subgraphs.len(), 1);
    assert_eq!(subgraphs[0].graphical.wires, ids);
}

#[test]
fn uuidless_sheet_pin_render_id_is_owned() {
    let sheet_uuid = "s".repeat(256);
    let pin_name = "PIN".repeat(64);
    let root = format!(
        r#"(kicad_sch
          (uuid root)
          (sheet (uuid {sheet_uuid})
            (property "Sheetname" "Child")
            (property "Sheetfile" "child.kicad_sch")
            (pin "{pin_name}" input (at 0 0 0))))"#
    );
    let index = two_sheet_index(root.into_bytes(), b"(kicad_sch (uuid child))".to_vec());
    let render_id = format!("{sheet_uuid}__sheet_pin__{pin_name}");
    let subgraphs =
        build_schematic_occurrence_subgraphs(&index, 1).expect("UUID-less sheet pin compiles");
    assert_eq!(subgraphs[0].label_drivers[0].render_id, render_id);
    assert_eq!(subgraphs[0].graphical.sheet_entries, [render_id]);
}

fn index(root: &[u8]) -> SchematicBundleIndex {
    SchematicBundleIndex::build(&source_bundle(root)).expect("schematic bundle index")
}

fn source_bundle(root: &[u8]) -> SourceBundle {
    let project = b"{}".to_vec();
    let root = root.to_vec();
    let sources = vec![
        descriptor("design/demo.kicad_pro", SourceKind::Project, 0, &project),
        descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
    ];
    SourceBundle::from_manifest(
        SourceBundleManifestA0 {
            project_path: Some("design/demo.kicad_pro".to_owned()),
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

fn two_sheet_index(root: Vec<u8>, child: Vec<u8>) -> SchematicBundleIndex {
    let project = b"{}".to_vec();
    let sources = vec![
        descriptor("design/demo.kicad_pro", SourceKind::Project, 0, &project),
        descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
        descriptor("design/child.kicad_sch", SourceKind::Schematic, 2, &child),
    ];
    let bundle = SourceBundle::from_manifest(
        SourceBundleManifestA0 {
            project_path: Some("design/demo.kicad_pro".to_owned()),
            root_schematic_path: "design/root.kicad_sch".to_owned(),
            schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
            sources,
            type_: "kicad_monkey.source_bundle_manifest".to_owned(),
            version: "a0".to_owned(),
        },
        vec![project, root, child],
    )
    .expect("two-sheet source bundle");
    SchematicBundleIndex::build(&bundle).expect("two-sheet schematic index")
}

fn descriptor(path: &str, kind: SourceKind, slot: u32, bytes: &[u8]) -> SourceBundleSource {
    SourceBundleSource {
        kind,
        path: path.to_owned(),
        slot: slot.into(),
        source_bytes: bytes.len().to_string().into(),
    }
}

fn points(values: &[SchematicPoint]) -> Vec<[i64; 2]> {
    values
        .iter()
        .map(|point| [point.x_iu, point.y_iu])
        .collect()
}
