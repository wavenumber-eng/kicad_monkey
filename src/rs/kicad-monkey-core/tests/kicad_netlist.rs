use kicad_monkey_contracts::generated::source_bundle_manifest::{
    SourceBundleManifestA0, SourceBundleSource, SourceKind,
};
use kicad_monkey_core::{
    KiCadNetlist, ProjectDocument, SchematicBundleIndex, SourceBundle, build_kicad_netlist,
    emit_kicad_netlist,
};

#[test]
fn empty_version_e_emit_matches_python_exactly() {
    let netlist = KiCadNetlist {
        nets: Vec::new(),
        components: Vec::new(),
        libparts: Vec::new(),
        libraries: Vec::new(),
        net_classes: Vec::new(),
        sheets: Vec::new(),
    };
    let expected = "(export\n  (version \"E\"\n  )\n  (design\n    (source \"\"\n    )\n    (date \"\"\n    )\n    (tool \"kicad_monkey\"\n    )\n  )\n  (components\n  )\n  (libparts\n  )\n  (libraries\n  )\n  (nets\n  )\n)\n";
    let output = emit_kicad_netlist(&netlist, "", "", "kicad_monkey").expect("netlist emits");
    assert_eq!(output, expected);
}

#[test]
fn native_materializer_emits_components_libparts_sheets_and_resolved_nets() {
    let index = structural_index();
    let netlist = build_kicad_netlist(&index, None).expect("native netlist");
    assert_structural_netlist(&netlist);
    assert!(netlist.net_classes.is_empty());
    assert!(netlist.nets.iter().all(|net| net.net_class.is_empty()));
    let output = emit_kicad_netlist(&netlist, "root.kicad_sch", "", "kicad_monkey")
        .expect("version-E output");
    let reparsed = kicad_monkey_core::sexpr::parse(&output).expect("valid S-expression");
    assert!(matches!(reparsed, kicad_monkey_core::sexpr::Sexp::List(_)));
}

#[test]
fn off_board_symbol_pins_name_nets_but_are_not_terminals() {
    // appz#802: kicad-cli lists no pin of an `(on_board no)` symbol, as it
    // lists no such component, yet the pin still joins and names its net.
    let index = single_index(
        br#"(kicad_sch
          (uuid root)
          (lib_symbols
            (symbol "Demo:One"
              (symbol "Demo:One_1_1"
                (pin passive line (at 0 0 0) (name "~") (number "1")))))
          (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 0 0) (on_board no)
            (uuid joined) (property "Reference" "R1") (property "Value" "One"))
          (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 10 0 0)
            (uuid listed) (property "Reference" "R2") (property "Value" "One"))
          (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 20 0) (on_board no)
            (uuid alone) (property "Reference" "R3") (property "Value" "One"))
          (wire (pts (xy 0 0) (xy 10 0)) (uuid joining-wire)))"#,
    );
    let netlist = build_kicad_netlist(&index, None).expect("native netlist");
    assert_eq!(
        netlist
            .components
            .iter()
            .map(|component| component.reference.as_str())
            .collect::<Vec<_>>(),
        ["R2"]
    );
    // Without R1's pin, R2's lone pin would be named `unconnected-(R2-Pad1)`;
    // R3's own net has no other pin, so it is not listed.
    assert_eq!(
        netlist
            .nets
            .iter()
            .map(|net| {
                let terminals = net
                    .terminals
                    .iter()
                    .map(|terminal| (terminal.designator.as_str(), terminal.pin.as_str()))
                    .collect::<Vec<_>>();
                (net.name.as_str(), terminals)
            })
            .collect::<Vec<_>>(),
        [("Net-(R1-Pad1)", vec![("R2", "1")])]
    );
}

#[test]
fn multi_unit_tstamps_preserve_nonprimary_source_order_then_lowest_uuid_primary() {
    let index = single_index(
        br#"(kicad_sch
          (uuid root)
          (lib_symbols
            (symbol "Demo:Multi"
              (symbol "Demo:Multi_1_1")
              (symbol "Demo:Multi_2_1")
              (symbol "Demo:Multi_3_1")
              (symbol "Demo:Multi_4_1")))
          (symbol (lib_id "Demo:Multi") (lib_name "Demo:Multi")
            (at 0 0 0) (unit 1) (uuid 7332c9d0-2326-43ef-8057-b98c9b8e133c)
            (property "Reference" "U1") (property "Value" "Multi"))
          (symbol (lib_id "Demo:Multi") (lib_name "Demo:Multi")
            (at 10 0 0) (unit 3) (uuid 82dbe4d7-1c62-492f-b41d-8a0e7e250760)
            (property "Reference" "U1") (property "Value" "Multi"))
          (symbol (lib_id "Demo:Multi") (lib_name "Demo:Multi")
            (at 20 0 0) (unit 4) (uuid cae74693-d5c5-481a-9faa-97917b358de7)
            (property "Reference" "U1") (property "Value" "Multi"))
          (symbol (lib_id "Demo:Multi") (lib_name "Demo:Multi")
            (at 30 0 0) (unit 2) (uuid d31054c5-0fcb-49eb-903b-e65f43072f2d)
            (property "Reference" "U1") (property "Value" "Multi")))"#,
    );
    let netlist = build_kicad_netlist(&index, None).expect("native netlist");
    assert_eq!(netlist.components.len(), 1);
    assert_eq!(
        netlist.components[0].instance_uuids,
        [
            "82dbe4d7-1c62-492f-b41d-8a0e7e250760",
            "cae74693-d5c5-481a-9faa-97917b358de7",
            "d31054c5-0fcb-49eb-903b-e65f43072f2d",
            "7332c9d0-2326-43ef-8057-b98c9b8e133c",
        ]
    );
}

fn assert_structural_netlist(netlist: &KiCadNetlist) {
    assert_eq!(netlist.sheets.len(), 2);
    assert_eq!(
        netlist
            .components
            .iter()
            .map(|component| component.reference.as_str())
            .collect::<Vec<_>>(),
        ["R1", "C1"]
    );
    assert_eq!(netlist.libparts.len(), 1);
    assert_eq!(netlist.libparts[0].lib, "Demo");
    assert_eq!(netlist.libparts[0].part, "One");
    assert_eq!(netlist.libparts[0].description, "Synthetic library part");
    assert_eq!(netlist.components[0].value, "first-duplicate-uuid-wins");
    assert_off_board_child_is_retained(netlist);
    assert_eq!(netlist.sheets[0].title, "Structural demo");
    assert_eq!(netlist.sheets[0].company, "Wavenumber");
    assert_eq!(netlist.sheets[0].revision, "A");
    assert_eq!(netlist.sheets[0].date, "2026-08-14");
    assert!(netlist.nets.iter().all(|net| net.code > 0));
    assert!(
        netlist
            .nets
            .iter()
            .flat_map(|net| &net.terminals)
            .any(|terminal| terminal.designator == "R1")
    );
}

fn assert_off_board_child_is_retained(netlist: &KiCadNetlist) {
    let child = &netlist.components[1];
    assert!(!child.on_board);
    assert_eq!(
        child
            .properties
            .get("exclude_from_board")
            .map(String::as_str),
        Some("")
    );
    // As kicad-cli (`SCH_SHEET_PATH::GetExcludedFromBoard` in
    // `makeListOfNets`), a pin on an off-board sheet is no net node, and its
    // net, which has no other pin, is not listed.
    assert!(
        netlist
            .nets
            .iter()
            .flat_map(|net| &net.terminals)
            .all(|terminal| terminal.designator != "C1")
    );
}

#[test]
fn project_patterns_assign_the_first_declared_valid_net_class() {
    let project = r#"{
      "net_settings": {
        "classes": [{"name":""}, {"name":"Power"}, {"name":"Fallback"}],
        "netclass_patterns": [
          {"pattern":"*", "netclass":""},
          {"pattern":"*", "netclass":"missing"},
          {"pattern":"*", "netclass":"Power"},
          {"pattern":"*", "netclass":"Fallback"}
        ]
      }
    }"#;
    let document = ProjectDocument::parse(project.to_owned()).expect("project settings");
    let netlist =
        build_kicad_netlist(&structural_index(), Some(document.view())).expect("native netlist");
    assert!(!netlist.nets.is_empty());
    assert!(netlist.nets.iter().all(|net| net.net_class == "Power"));
}

fn structural_index() -> SchematicBundleIndex {
    structural_index_with_limits().expect("index")
}

fn structural_index_with_limits()
-> Result<SchematicBundleIndex, kicad_monkey_core::SourceBundleError> {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (uuid structural-root)
      (title_block
        (title "Structural demo")
        (date "2026-08-14")
        (rev "A")
        (company "Wavenumber"))
      (lib_symbols
        (symbol "Demo:One"
          (property "Description" "Synthetic library part")
          (symbol "Demo:One_1_1"
            (pin passive line (at 0 0 0) (name "P") (number "1")))))
      (sheet (uuid child-sheet)
        (on_board no)
        (property "Sheetname" "Child")
        (property "Sheetfile" "child.kicad_sch")
        (pin "SIG" input (at 20 0 180) (uuid sheet-pin)))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 0 0) (uuid root-symbol)
        (property "Reference" "R1") (property "Value" "first-duplicate-uuid-wins"))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 0 0) (uuid root-symbol)
        (property "Reference" "R1") (property "Value" "One")))"#
        .to_vec();
    let child = br#"(kicad_sch
      (uuid structural-child)
      (lib_symbols
        (symbol "Demo:One"
          (symbol "Demo:One_1_1"
            (pin passive line (at 0 0 0) (name "P") (number "1")))))
      (hierarchical_label "SIG" (shape input) (at 20 0 0) (uuid child-port))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 0 0) (uuid child-symbol)
        (property "Reference" "C1") (property "Value" "One")))"#
        .to_vec();
    let unused = br#"(kicad_sch
      (uuid unused)
      (lib_symbols
        (symbol "Demo:Unused"
          (symbol "Demo:Unused_1_1"
            (pin passive line (at 0 0 0) (name "P") (number "1"))))))"#
        .to_vec();
    let buffers = vec![project, root, child, unused];
    let manifest = SourceBundleManifestA0 {
        project_path: Some("nested/demo.kicad_pro".to_owned()),
        root_schematic_path: "nested/root.kicad_sch".to_owned(),
        schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
        sources: vec![
            descriptor("nested/demo.kicad_pro", SourceKind::Project, 0, &buffers[0]),
            descriptor(
                "nested/root.kicad_sch",
                SourceKind::Schematic,
                1,
                &buffers[1],
            ),
            descriptor(
                "nested/child.kicad_sch",
                SourceKind::Schematic,
                2,
                &buffers[2],
            ),
            descriptor(
                "nested/unused.kicad_sch",
                SourceKind::Schematic,
                3,
                &buffers[3],
            ),
        ],
        type_: "kicad_monkey.source_bundle_manifest".to_owned(),
        version: "a0".to_owned(),
    };
    let bundle = SourceBundle::from_manifest(manifest, buffers)?;
    SchematicBundleIndex::build(&bundle)
}

fn single_index(root: &[u8]) -> SchematicBundleIndex {
    let project = b"{}".to_vec();
    let root = root.to_vec();
    let buffers = vec![project, root];
    let manifest = SourceBundleManifestA0 {
        project_path: Some("demo.kicad_pro".to_owned()),
        root_schematic_path: "root.kicad_sch".to_owned(),
        schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
        sources: vec![
            descriptor("demo.kicad_pro", SourceKind::Project, 0, &buffers[0]),
            descriptor("root.kicad_sch", SourceKind::Schematic, 1, &buffers[1]),
        ],
        type_: "kicad_monkey.source_bundle_manifest".to_owned(),
        version: "a0".to_owned(),
    };
    let bundle =
        SourceBundle::from_manifest(manifest, buffers).expect("single schematic source bundle");
    SchematicBundleIndex::build(&bundle).expect("single schematic index")
}

fn descriptor(path: &str, kind: SourceKind, slot: u32, bytes: &[u8]) -> SourceBundleSource {
    SourceBundleSource {
        kind,
        path: path.to_owned(),
        slot: slot.into(),
        source_bytes: bytes.len().to_string().into(),
    }
}

#[test]
fn multi_unit_component_across_root_and_natural_numbered_subsheets_uses_lowest_page() {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (uuid root-doc)
      (lib_symbols
        (symbol "Demo:Dual"
          (symbol "Demo:Dual_1_1"
            (pin passive line (at 0 0 0) (name "A") (number "1")))
          (symbol "Demo:Dual_2_1"
            (pin passive line (at 0 0 0) (name "B") (number "2")))))
      (sheet (uuid s-p210)
        (property "Sheetname" "P2_10")
        (property "Sheetfile" "p210.kicad_sch")
        (instances (project "" (path "/root-doc" (page "2.10")))))
      (sheet (uuid s-p22)
        (property "Sheetname" "P2_2")
        (property "Sheetfile" "p22.kicad_sch")
        (instances (project "" (path "/root-doc" (page "2.2")))))
      (sheet (uuid s-unnumbered)
        (property "Sheetname" "UNNUM")
        (property "Sheetfile" "unnum.kicad_sch"))
      (symbol (lib_id "Demo:Dual") (at 0 0 0) (unit 1) (uuid u-root)
        (property "Reference" "U1")
        (property "Value" "Dual")
        (property "DESCRIPTION" "Case-insensitive desc"))
      (sheet_instances (path "/" (page "1"))))"#
        .to_vec();
    let p210 = br#"(kicad_sch
      (uuid p210-doc)
      (lib_symbols
        (symbol "Demo:Dual"
          (symbol "Demo:Dual_1_1"
            (pin passive line (at 0 0 0) (name "A") (number "1")))
          (symbol "Demo:Dual_2_1"
            (pin passive line (at 0 0 0) (name "B") (number "2")))))
      (symbol (lib_id "Demo:Dual") (at 0 0 0) (unit 2) (uuid u-sub-p210)
        (property "Reference" "U1") (property "Value" "Dual"))
      (symbol (lib_id "Demo:Dual") (at 10 0 0) (unit 1) (uuid u2-p210)
        (property "Reference" "U2") (property "Value" "Dual")))"#
        .to_vec();
    let p22 = br#"(kicad_sch
      (uuid p22-doc)
      (lib_symbols
        (symbol "Demo:Dual"
          (symbol "Demo:Dual_1_1"
            (pin passive line (at 0 0 0) (name "A") (number "1")))
          (symbol "Demo:Dual_2_1"
            (pin passive line (at 0 0 0) (name "B") (number "2")))))
      (symbol (lib_id "Demo:Dual") (at 10 0 0) (unit 2) (uuid u2-p22)
        (property "Reference" "U2") (property "Value" "Dual")))"#
        .to_vec();
    let unnum = br#"(kicad_sch
      (uuid unnum-doc)
      (lib_symbols
        (symbol "Demo:Dual"
          (symbol "Demo:Dual_1_1"
            (pin passive line (at 0 0 0) (name "A") (number "1")))
          (symbol "Demo:Dual_2_1"
            (pin passive line (at 0 0 0) (name "B") (number "2")))))
      (symbol (lib_id "Demo:Dual") (at 20 0 0) (unit 2) (uuid u3-unnum)
        (property "Reference" "U3") (property "Value" "Dual")))"#
        .to_vec();

    let buffers = vec![project, root, p210, p22, unnum];
    let manifest = SourceBundleManifestA0 {
        project_path: Some("demo.kicad_pro".to_owned()),
        root_schematic_path: "root.kicad_sch".to_owned(),
        schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
        sources: vec![
            descriptor("demo.kicad_pro", SourceKind::Project, 0, &buffers[0]),
            descriptor("root.kicad_sch", SourceKind::Schematic, 1, &buffers[1]),
            descriptor("p210.kicad_sch", SourceKind::Schematic, 2, &buffers[2]),
            descriptor("p22.kicad_sch", SourceKind::Schematic, 3, &buffers[3]),
            descriptor("unnum.kicad_sch", SourceKind::Schematic, 4, &buffers[4]),
        ],
        type_: "kicad_monkey.source_bundle_manifest".to_owned(),
        version: "a0".to_owned(),
    };
    let bundle = SourceBundle::from_manifest(manifest, buffers).expect("bundle");
    let index = SchematicBundleIndex::build(&bundle).expect("index");
    let netlist = build_kicad_netlist(&index, None).expect("netlist");

    // U1 spans root (page 1) and p210 (page 2.10) -> root must be primary!
    let u1 = netlist
        .components
        .iter()
        .find(|c| c.reference == "U1")
        .expect("U1");
    assert_eq!(u1.sheet_path_names, "/");
    assert_eq!(u1.description, "Case-insensitive desc");
    assert!(!u1.fields.contains_key("DESCRIPTION"));

    // U2 spans p210 (page 2.10) and p22 (page 2.2) -> natural-numeric 2.2 < 2.10!
    let u2 = netlist
        .components
        .iter()
        .find(|c| c.reference == "U2")
        .expect("U2");
    assert_eq!(u2.sheet_path_names, "/P2_2/");
}
