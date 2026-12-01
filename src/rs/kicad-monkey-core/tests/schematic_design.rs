use kicad_monkey_contracts::generated::source_bundle_manifest::{
    SourceBundleManifestA0, SourceBundleSource, SourceKind,
};
use kicad_monkey_core::{SchematicBundleIndex, SourceBundle, build_schematic_scalar_design_nets};

#[test]
fn scalar_design_merge_binds_hierarchy_globals_and_global_power_only() {
    let index = hierarchy_index();
    let design = build_schematic_scalar_design_nets(&index, 1).expect("scalar design nets");
    assert_hierarchy_bindings(&design);
    assert_scalar_nets(&design);
}

#[test]
fn cross_sheet_bus_members_promote_winning_names_and_preserve_stronger_drivers() {
    let index = bus_hierarchy_index();
    let design =
        build_schematic_scalar_design_nets(&index, 1).expect("cross-sheet bus-member design");
    let top0 = design
        .nets
        .iter()
        .find(|net| net.name == "/TOP0")
        .expect("promoted parent bus member");
    assert_eq!(terminal_refs(top0), ["C0.1", "R0.1"]);
    assert_eq!(
        top0.driver_priority,
        kicad_monkey_core::SchematicDriverPriority::LocalPowerPin
    );
    assert_eq!(
        top0.driver_kind,
        Some(kicad_monkey_core::SchematicWireDriverKind::LocalLabel)
    );

    let global = design
        .nets
        .iter()
        .find(|net| net.name == "GLOBAL_WIN")
        .expect("strong global wire driver");
    assert_eq!(terminal_refs(global), ["C1.1", "R1.1"]);
    assert_eq!(
        global.driver_priority,
        kicad_monkey_core::SchematicDriverPriority::Global
    );
}

#[test]
fn cross_sheet_bus_pairing_matches_exact_names_before_positional_remainders() {
    let index = reordered_bus_hierarchy_index();
    let design = build_schematic_scalar_design_nets(&index, 1)
        .expect("reordered cross-sheet bus-member design");
    let references_by_name = design
        .nets
        .iter()
        .filter(|net| matches!(net.name.as_str(), "/A" | "/B" | "/C"))
        .map(|net| (net.name.as_str(), terminal_refs(net)))
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(references_by_name["/A"], ["CA.1", "RA.1"]);
    assert_eq!(references_by_name["/B"], ["CX.1", "RB.1"]);
    assert_eq!(references_by_name["/C"], ["CC.1", "RC.1"]);
}

fn assert_hierarchy_bindings(design: &kicad_monkey_core::SchematicScalarDesignNetlist) {
    assert_eq!(design.hierarchy_bindings.len(), 2);
    let resolved = design
        .hierarchy_bindings
        .iter()
        .find(|binding| binding.sheet_pin_name == "SIG")
        .expect("resolved hierarchy binding");
    assert!(resolved.is_resolved());
    assert_eq!(resolved.parent_occurrence_index, 1);
    assert_eq!(resolved.child_occurrence_index, 2);
    assert_eq!(resolved.sheet_pin_uuid, "sheet-sig");
    assert_eq!(
        resolved.hierarchical_label_uuid.as_deref(),
        Some("child-sig")
    );
    assert!(
        !design
            .hierarchy_bindings
            .iter()
            .find(|binding| binding.sheet_pin_name == "MISS")
            .expect("unresolved hierarchy binding")
            .is_resolved()
    );
}

fn assert_scalar_nets(design: &kicad_monkey_core::SchematicScalarDesignNetlist) {
    let by_name = design.nets.iter().fold(
        std::collections::HashMap::<&str, Vec<_>>::new(),
        |mut out, net| {
            out.entry(&net.name).or_default().push(net);
            out
        },
    );
    assert_eq!(terminal_refs(by_name["/Child/SIG"][0]), ["C0.1", "R0.1"]);
    assert_eq!(terminal_refs(by_name["G"][0]), ["C1.1", "R1.1"]);
    assert_eq!(terminal_refs(by_name["VCC"][0]), ["C2.1", "R2.1"]);
    assert_eq!(
        by_name["LOCAL"].len(),
        2,
        "local power stays per occurrence"
    );
    assert_eq!(terminal_refs(by_name["/MISS"][0]), ["R4.1"]);
    assert_eq!(terminal_refs(by_name["/Child/ORPHAN"][0]), ["C4.1"]);
    assert_eq!(
        design.nets.iter().map(|net| net.code).collect::<Vec<_>>(),
        (1..=design.nets.len() as u64).collect::<Vec<_>>()
    );
    assert!(
        design
            .nets
            .iter()
            .flat_map(|net| &net.terminals)
            .filter(|terminal| terminal.designator.starts_with('C'))
            .all(|terminal| {
                terminal.occurrence_index == 2 && terminal.sheet_path == "/child-sheet/"
            })
    );
}

fn terminal_refs(net: &kicad_monkey_core::SchematicDesignNet) -> Vec<String> {
    net.terminals
        .iter()
        .map(|terminal| format!("{}.{}", terminal.designator, terminal.pin))
        .collect()
}

fn hierarchy_index() -> SchematicBundleIndex {
    let project = b"{}".to_vec();
    let root = sheet_source("R", true);
    let child = sheet_source("C", false);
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
    .expect("hierarchy source bundle");
    SchematicBundleIndex::build(&bundle).expect("hierarchy index")
}

fn bus_hierarchy_index() -> SchematicBundleIndex {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (uuid bus-root)
      (bus_alias "TOPBUS" (members "OLD0" "OLD1"))
      (lib_symbols
        (symbol "Demo:One"
          (symbol "Demo:One_1_1"
            (pin bidirectional line (at 0 0 0) (name "P") (number "1")))))
      (bus (pts (xy 0 20) (xy 10 20)) (uuid root-bus))
      (bus_entry (at 2 20) (size 0 -5) (uuid root-tap-0))
      (bus_entry (at 8 20) (size 0 -5) (uuid root-tap-1))
      (label "TOPBUS" (at 5 20 0) (uuid root-bus-name))
      (label "TOP0" (at 2 15 0) (uuid root-member-0))
      (label "TOP1" (at 8 15 0) (uuid root-member-1))
      (sheet (uuid child-sheet)
        (property "Sheetname" "Child")
        (property "Sheetfile" "child.kicad_sch")
        (pin "TOPBUS" input (at 0 20 0) (uuid sheet-bus)))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 2 15 0) (uuid root-symbol-0)
        (property "Reference" "R0") (property "Value" "One"))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 8 15 0) (uuid root-symbol-1)
        (property "Reference" "R1") (property "Value" "One")))"#
        .to_vec();
    let child = br#"(kicad_sch
      (uuid bus-child)
      (bus_alias "TOPBUS" (members "TOP0" "TOP1"))
      (lib_symbols
        (symbol "Demo:One"
          (symbol "Demo:One_1_1"
            (pin bidirectional line (at 0 0 0) (name "P") (number "1")))))
      (hierarchical_label "TOPBUS" (shape bidirectional) (at 50 50 0) (uuid child-bus-name))
      (label "TOP0" (at 0 0 0) (uuid child-member-0))
      (label "TOP1" (at 10 0 0) (uuid child-member-1))
      (global_label "GLOBAL_WIN" (shape output) (at 10 0 0) (uuid child-global))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 0 0) (uuid child-symbol-0)
        (property "Reference" "C0") (property "Value" "One"))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 10 0 0) (uuid child-symbol-1)
        (property "Reference" "C1") (property "Value" "One")))"#
        .to_vec();
    bundle_index(
        "bus-design",
        vec![
            descriptor(
                "bus-design/demo.kicad_pro",
                SourceKind::Project,
                0,
                &project,
            ),
            descriptor("bus-design/root.kicad_sch", SourceKind::Schematic, 1, &root),
            descriptor(
                "bus-design/child.kicad_sch",
                SourceKind::Schematic,
                2,
                &child,
            ),
        ],
        vec![project, root, child],
    )
}

fn reordered_bus_hierarchy_index() -> SchematicBundleIndex {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (uuid pairing-root)
      (lib_symbols
        (symbol "Demo:One"
          (symbol "Demo:One_1_1"
            (pin bidirectional line (at 0 0 0) (name "P") (number "1")))))
      (bus (pts (xy 0 20) (xy 20 20)) (uuid root-bus))
      (bus_entry (at 2 20) (size 0 -5) (uuid root-tap-a))
      (bus_entry (at 10 20) (size 0 -5) (uuid root-tap-b))
      (bus_entry (at 18 20) (size 0 -5) (uuid root-tap-c))
      (label "{A B C}" (at 5 20 0) (uuid root-bus-name))
      (label "A" (at 2 15 0) (uuid root-member-a))
      (label "B" (at 10 15 0) (uuid root-member-b))
      (label "C" (at 18 15 0) (uuid root-member-c))
      (sheet (uuid child-sheet)
        (property "Sheetname" "Child")
        (property "Sheetfile" "child.kicad_sch")
        (pin "LINK[0..2]" input (at 0 20 0) (uuid sheet-bus)))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 2 15 0) (uuid root-symbol-a)
        (property "Reference" "RA") (property "Value" "One"))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 10 15 0) (uuid root-symbol-b)
        (property "Reference" "RB") (property "Value" "One"))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 18 15 0) (uuid root-symbol-c)
        (property "Reference" "RC") (property "Value" "One")))"#
        .to_vec();
    let child = br#"(kicad_sch
      (uuid pairing-child)
      (lib_symbols
        (symbol "Demo:One"
          (symbol "Demo:One_1_1"
            (pin bidirectional line (at 0 0 0) (name "P") (number "1")))))
      (bus (pts (xy 0 20) (xy 20 20)) (uuid child-bus))
      (bus_entry (at 2 20) (size 0 -5) (uuid child-tap-c))
      (bus_entry (at 10 20) (size 0 -5) (uuid child-tap-x))
      (bus_entry (at 18 20) (size 0 -5) (uuid child-tap-a))
      (hierarchical_label "LINK[0..2]" (shape bidirectional) (at 0 20 0) (uuid child-interface))
      (label "{C X A}" (at 5 20 0) (uuid child-bus-name))
      (label "C" (at 2 15 0) (uuid child-member-c))
      (label "X" (at 10 15 0) (uuid child-member-x))
      (label "A" (at 18 15 0) (uuid child-member-a))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 2 15 0) (uuid child-symbol-c)
        (property "Reference" "CC") (property "Value" "One"))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 10 15 0) (uuid child-symbol-x)
        (property "Reference" "CX") (property "Value" "One"))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 18 15 0) (uuid child-symbol-a)
        (property "Reference" "CA") (property "Value" "One")))"#
        .to_vec();
    bundle_index(
        "bus-pairing",
        vec![
            descriptor(
                "bus-pairing/demo.kicad_pro",
                SourceKind::Project,
                0,
                &project,
            ),
            descriptor(
                "bus-pairing/root.kicad_sch",
                SourceKind::Schematic,
                1,
                &root,
            ),
            descriptor(
                "bus-pairing/child.kicad_sch",
                SourceKind::Schematic,
                2,
                &child,
            ),
        ],
        vec![project, root, child],
    )
}

fn bundle_index(
    project_name: &str,
    sources: Vec<SourceBundleSource>,
    buffers: Vec<Vec<u8>>,
) -> SchematicBundleIndex {
    let bundle = SourceBundle::from_manifest(
        SourceBundleManifestA0 {
            project_path: Some(format!("{project_name}/demo.kicad_pro")),
            root_schematic_path: format!("{project_name}/root.kicad_sch"),
            schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
            sources,
            type_: "kicad_monkey.source_bundle_manifest".to_owned(),
            version: "a0".to_owned(),
        },
        buffers,
    )
    .expect("synthetic source bundle");
    SchematicBundleIndex::build(&bundle).expect("synthetic schematic index")
}

fn sheet_source(prefix: &str, root: bool) -> Vec<u8> {
    let interfaces = if root {
        r#"(sheet (uuid child-sheet)
              (property "Sheetname" "Child")
              (property "Sheetfile" "child.kicad_sch")
              (pin "SIG" input (at 0 0 0) (uuid sheet-sig))
              (pin "MISS" input (at 40 0 0) (uuid sheet-miss)))"#
    } else {
        r#"(hierarchical_label "SIG" (shape output) (at 0 0 0) (uuid child-sig))
            (hierarchical_label "ORPHAN" (shape output) (at 40 0 0) (uuid child-orphan))"#
    };
    format!(
        r##"(kicad_sch
          (uuid {prefix}-root)
          (lib_symbols
            (symbol "Demo:One"
              (symbol "Demo:One_1_1"
                (pin bidirectional line (at 0 0 0) (name "P") (number "1"))))
            (symbol "power:Global" (power)
              (symbol "power:Global_1_1"
                (pin power_in line (at 0 0 0) (name "VCC") (number "1"))))
            (symbol "power:Local" (power local)
              (symbol "power:Local_1_1"
                (pin power_in line (at 0 0 0) (name "LOCAL") (number "1")))))
          {interfaces}
          (global_label "G" (shape input) (at 10 0 0) (uuid {prefix}-global))
          (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 0 0) (uuid {prefix}0)
            (property "Reference" "{prefix}0") (property "Value" "One"))
          (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 10 0 0) (uuid {prefix}1)
            (property "Reference" "{prefix}1") (property "Value" "One"))
          (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 20 0 0) (uuid {prefix}2)
            (property "Reference" "{prefix}2") (property "Value" "One"))
          (symbol (lib_id "power:Global") (lib_name "power:Global") (at 20 0 0) (uuid {prefix}-pg)
            (property "Reference" "#PWR-{prefix}-G") (property "Value" "VCC"))
          (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 30 0 0) (uuid {prefix}3)
            (property "Reference" "{prefix}3") (property "Value" "One"))
          (symbol (lib_id "power:Local") (lib_name "power:Local") (at 30 0 0) (uuid {prefix}-pl)
            (property "Reference" "#PWR-{prefix}-L") (property "Value" "LOCAL"))
          (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 40 0 0) (uuid {prefix}4)
            (property "Reference" "{prefix}4") (property "Value" "One")))"##
    )
    .into_bytes()
}

fn descriptor(path: &str, kind: SourceKind, slot: u32, bytes: &[u8]) -> SourceBundleSource {
    SourceBundleSource {
        kind,
        path: path.to_owned(),
        slot: slot.into(),
        source_bytes: bytes.len().to_string().into(),
    }
}
