use kicad_monkey_contracts::generated::source_bundle_manifest::{
    SourceBundleManifestA0, SourceBundleSource, SourceKind,
};
use kicad_monkey_core::{
    SchematicBundleIndex, SchematicBusDriverKind, SchematicDriverPriority, SourceBundle,
    build_schematic_bus_subgraphs,
};

#[test]
fn bus_subgraphs_classify_taps_choose_drivers_and_expand_members() {
    let index = index();
    let definition = index
        .definition("design/root.kicad_sch")
        .expect("root definition");
    let subgraphs = build_schematic_bus_subgraphs(definition).expect("bus subgraphs");

    let physical = subgraphs
        .iter()
        .find(|subgraph| subgraph.chosen_name == "ZZ[0..1]")
        .expect("physical named bus");
    assert_eq!(physical.chosen_priority, SchematicDriverPriority::Global);
    assert_eq!(
        physical.chosen_kind,
        Some(SchematicBusDriverKind::GlobalLabel)
    );
    assert_eq!(physical.members, ["ZZ0", "ZZ1"]);
    assert_eq!(
        points(&physical.coords),
        [[0, 0], [20_000, 0], [80_000, 0], [100_000, 0]]
    );
    assert_eq!(
        points(&physical.tap_wire_coords),
        [[20_000, 20_000], [80_000, 20_000]]
    );
    assert_eq!(
        physical
            .drivers
            .iter()
            .map(|driver| (driver.text.as_str(), driver.kind))
            .collect::<Vec<_>>(),
        [
            ("LOCAL{D0,D1}", SchematicBusDriverKind::LocalLabel),
            ("ZZ[0..1]", SchematicBusDriverKind::GlobalLabel),
        ]
    );

    let alias = subgraphs
        .iter()
        .find(|subgraph| subgraph.chosen_name == "ALIAS")
        .expect("orphan alias");
    assert_eq!(alias.members, ["A", "B"]);
    assert_eq!(points(&alias.coords), [[200_000, 200_000]]);

    let sheet_pin = subgraphs
        .iter()
        .find(|subgraph| subgraph.chosen_name == "QQ[0..1]")
        .expect("orphan sheet pin");
    assert_eq!(sheet_pin.members, ["QQ0", "QQ1"]);
    assert_eq!(sheet_pin.chosen_priority, SchematicDriverPriority::SheetPin);
}

#[test]
fn duplicate_aliases_are_last_writer_visible_once_per_build() {
    let index = index();
    let definition = index
        .definition("design/root.kicad_sch")
        .expect("root definition");
    let subgraphs = build_schematic_bus_subgraphs(definition).expect("bus subgraphs");
    let alias = subgraphs
        .iter()
        .find(|subgraph| subgraph.chosen_name == "ALIAS")
        .expect("alias subgraph");
    assert_eq!(alias.members, ["A", "B"]);
}

#[test]
fn same_name_orphans_use_indexed_dedup_and_keep_only_unique_points() {
    const DISTINCT_POINTS: usize = 2_048;
    let mut root = String::from("(kicad_sch (version 20250114) (uuid root)");
    for point in (0..DISTINCT_POINTS).rev() {
        for duplicate in 0..2 {
            root.push_str(&format!(
                " (hierarchical_label \"DATA[0..1]\" (shape bidirectional) (at {point} 0 0) (uuid orphan-{point}-{duplicate}))"
            ));
        }
    }
    root.push(')');
    let index = index_from_root(root.as_bytes());
    let definition = index
        .definition("design/root.kicad_sch")
        .expect("root definition");
    let subgraphs = build_schematic_bus_subgraphs(definition).expect("orphan labels compile");
    assert_eq!(subgraphs.len(), 1);
    assert_eq!(subgraphs[0].drivers.len(), DISTINCT_POINTS * 2);
    assert_eq!(subgraphs[0].coords.len(), DISTINCT_POINTS);
    assert!(subgraphs[0].coords.is_sorted());
    assert_eq!(subgraphs[0].coords[0].x_iu, 0);
    assert_eq!(
        subgraphs[0].coords[DISTINCT_POINTS - 1].x_iu,
        (DISTINCT_POINTS as i64 - 1) * 10_000
    );
}

fn index() -> SchematicBundleIndex {
    let root = br#"(kicad_sch
      (version 20250114)
      (uuid root)
      (bus_alias "ALIAS" (members "OLD"))
      (bus_alias "ALIAS" (members "A" "B"))
      (bus (pts (xy 0 0) (xy 10 0)) (uuid bus-a))
      (wire (pts (xy 2 2) (xy 2 0)) (uuid wire-a))
      (wire (pts (xy 8 2) (xy 8 0)) (uuid wire-b))
      (bus_entry (at 2 0) (size 0 2) (uuid tap-a))
      (bus_entry (at 8 0) (size 0 2) (uuid tap-b))
      (label "D0" (at 2 2 0) (uuid label-d0))
      (label "D0" (at 8 2 0) (uuid label-d0b))
      (label "LOCAL{D0,D1}" (at 5 0 0) (uuid label-bus))
      (global_label "ZZ[0..1]" (shape output) (at 0 0 0) (uuid global-bus))
      (hierarchical_label "ALIAS" (shape bidirectional) (at 20 20 0) (uuid orphan-alias))
      (sheet
        (uuid child-sheet)
        (property "Sheetname" "Child")
        (property "Sheetfile" "child.kicad_sch")
        (pin "QQ[0..1]" input (at 30 30 0) (uuid sheet-bus))))"#
        .to_vec();
    index_from_root(&root)
}

fn index_from_root(root: &[u8]) -> SchematicBundleIndex {
    let project = b"{}".to_vec();
    let root = root.to_vec();
    let child = b"(kicad_sch (version 20250114) (uuid child))".to_vec();
    let sources = vec![
        descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
        descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
        descriptor("design/child.kicad_sch", SourceKind::Schematic, 2, &child),
    ];
    let bundle = SourceBundle::from_manifest(
        SourceBundleManifestA0 {
            project_path: Some("design/root.kicad_pro".to_owned()),
            root_schematic_path: "design/root.kicad_sch".to_owned(),
            schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
            sources,
            type_: "kicad_monkey.source_bundle_manifest".to_owned(),
            version: "a0".to_owned(),
        },
        vec![project, root, child],
    )
    .expect("source bundle");
    SchematicBundleIndex::build(&bundle).expect("schematic index")
}

fn descriptor(path: &str, kind: SourceKind, slot: u32, bytes: &[u8]) -> SourceBundleSource {
    SourceBundleSource {
        kind,
        path: path.to_owned(),
        slot: slot.into(),
        source_bytes: bytes.len().to_string().into(),
    }
}

fn points(values: &[kicad_monkey_core::SchematicPoint]) -> Vec<[i64; 2]> {
    values
        .iter()
        .map(|point| [point.x_iu, point.y_iu])
        .collect()
}
