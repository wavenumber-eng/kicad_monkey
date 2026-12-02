use super::*;
use crate::{PcbLimits, PcbSelection};

fn bundle(root: &str, child: Option<&str>) -> SourceBundle {
    let mut files = vec![
        (
            "demo.kicad_pro",
            "project",
            br#"{"schematic":{"variants":[{"name":"Production","description":"Build"}]}}"#.to_vec(),
        ),
        ("demo.kicad_sch", "schematic", root.as_bytes().to_vec()),
    ];
    if let Some(child) = child {
        files.push(("child.kicad_sch", "schematic", child.as_bytes().to_vec()));
    }
    let manifest = serde_json::from_value(serde_json::json!({
        "type":"kicad_monkey.source_bundle_manifest","version":"a0","schema":"kicad_monkey.source_bundle_manifest.a0",
        "project_path":"demo.kicad_pro","root_schematic_path":"demo.kicad_sch",
        "sources":files.iter().enumerate().map(|(slot,(path,kind,bytes))|
            serde_json::json!({"path":path,"kind":kind,"slot":slot,"source_bytes":bytes.len().to_string()})).collect::<Vec<_>>()
    })).unwrap();
    SourceBundle::from_manifest(
        manifest,
        files.into_iter().map(|(_, _, bytes)| bytes).collect(),
    )
    .unwrap()
}

fn schematic(version: u64, instances: &str) -> String {
    format!(
        r#"(kicad_sch (version {version}) (uuid root)
      (lib_symbols (symbol "Demo:Part" (symbol "Demo:Part_1_1")))
      (symbol (lib_id "Demo:Part") (uuid part) (unit 1) (property "Reference" "U1")
        (property "Value" "base") (property "MPN" "same") {instances}))"#
    )
}

fn context(bundle: &SourceBundle, board: &str) -> KiCadAssemblyVariantContext {
    let index = SchematicBundleIndex::build(bundle).unwrap();
    let board = PcbView::parse(board, PcbLimits::default()).unwrap();
    index
        .selected_assembly_variant_context(bundle, &board, "Production")
        .unwrap()
}

#[test]
fn selected_symbol_bom_version_gate_preserves_literal_equal_and_blank_evidence() {
    for (version, expected) in [(20260305, true), (20260306, false)] {
        let root = schematic(
            version,
            r#"(instances (project "demo" (path "/root" (reference "U1") (unit 1)
          (variant (name "Production") (in_bom no) (dnp no)
            (field (name "MPN") (value "same")) (field (name "Manufacturer") (value ""))))))"#,
        );
        let bundle = bundle(&root, None);
        let index = SchematicBundleIndex::build(&bundle).unwrap();
        assert!(
            !index.effective_symbols(1, Some("Production")).unwrap()[0].in_bom,
            "existing literal effective reader compatibility stays unchanged"
        );
        let selected = context(&bundle, "(kicad_pcb (version 20260101))");
        assert!(selected.complete(), "{:?}", selected.diagnostics());
        let symbol = &selected.symbols()[0];
        assert_eq!(symbol.effective.in_bom, expected);
        assert_eq!(symbol.instance.as_ref().unwrap().project, "demo");
        assert_eq!(symbol.instance.as_ref().unwrap().path, "/root");
        let authored = symbol.authored.as_ref().unwrap();
        assert_eq!(authored.flags.in_bom, Some(false));
        assert_eq!(authored.fields[0].value, "same");
        assert_eq!(authored.fields[1].value, "");
        assert!(authored.fields[1].value_declared);
        assert!(selected.matches_sources(&bundle, "(kicad_pcb (version 20260101))"));
    }
}

#[test]
fn selected_sheet_version_and_parent_path_control_inheritance_without_invented_pnp_rule() {
    for (version, expected) in [(20260305, true), (20260306, false)] {
        let root = format!(
            r#"(kicad_sch (version {version}) (uuid root)
          (sheet (uuid s) (property "Sheetname" "Child") (property "Sheetfile" "child.kicad_sch")
            (in_bom no) (instances (project "demo" (path "/root" (page "2")
              (variant (name "Production") (in_bom no) (dnp yes) (in_pos_files no)
                (field (name "Sheet marker") (value "sheet-only"))))))))"#
        );
        let child = schematic(
            20260306,
            r#"(instances (project "demo" (path "/root/s" (reference "U1") (unit 1)
            (variant (name "Production") (dnp no)))))"#,
        )
        .replace("(uuid root)", "(uuid child)");
        let bundle = bundle(&root, Some(&child));
        let selected = context(&bundle, "(kicad_pcb (version 20260101))");
        assert!(selected.complete(), "{:?}", selected.diagnostics());
        let symbol = &selected.symbols()[0];
        assert_eq!(symbol.effective.in_bom, expected);
        assert!(
            symbol.effective.dnp,
            "ancestor DNP cannot be cleared at symbol level"
        );
        assert!(
            symbol.effective.in_pos_files,
            "sheet slots do not invent a native inherited PnP exclusion"
        );
        assert!(!symbol.effective.fields.contains_key("Sheet marker"));
        let instance = selected.sheets()[0].instance.as_ref().unwrap();
        assert_eq!(instance.project, "demo");
        assert_eq!(instance.path, "/root");
        assert_eq!(instance.page.as_deref(), Some("2"));
        assert_eq!(
            selected.sheets()[0]
                .authored
                .as_ref()
                .unwrap()
                .flags
                .in_pos_files,
            Some(false)
        );
    }
}

#[test]
fn repeated_sheet_symbol_uuid_keeps_exact_instance_field_overrides() {
    let root = r#"(kicad_sch (version 20260306) (uuid root)
        (sheet (uuid a) (property "Sheetname" "A") (property "Sheetfile" "child.kicad_sch"))
        (sheet (uuid b) (property "Sheetname" "B") (property "Sheetfile" "child.kicad_sch")))"#;
    let child = schematic(20260306, r#"(instances (project "demo"
        (path "/root/a" (reference "U1") (unit 1) (variant (name "Production") (field (name "MPN") (value "A")))))
        (project "demo" (path "/root/b" (reference "U2") (unit 1) (variant (name "Production") (field (name "MPN") (value "B"))))))"#)
        .replace("(uuid root)", "(uuid child)");
    let selected = context(
        &bundle(root, Some(&child)),
        "(kicad_pcb (version 20260101))",
    );
    assert!(selected.complete(), "{:?}", selected.diagnostics());
    assert_eq!(selected.symbols().len(), 2);
    assert_ne!(
        selected.symbols()[0].source_key,
        selected.symbols()[1].source_key
    );
    assert_eq!(selected.symbols()[0].effective.fields["MPN"], "A");
    assert_eq!(selected.symbols()[1].effective.fields["MPN"], "B");
}

#[test]
fn footprint_explicit_false_empty_true_and_field_presence_are_independent() {
    let root = schematic(20260306, "");
    let board = r#"(kicad_pcb (version 20260101)
      (footprint "Demo:Part" (uuid fp) (layer "F.Cu") (property "Reference" "U1")
        (attr dnp exclude_from_bom) (variant (name "Production") (dnp)
          (exclude_from_bom no) (exclude_from_pos_files)
          (field (name "Value") (value "base")) (field (name "MPN") (value "")))))"#;
    let selected = context(&bundle(&root, None), board);
    assert!(selected.complete());
    let footprint = &selected.footprints()[0];
    assert!(footprint.dnp && footprint.in_bom && !footprint.in_pos_files);
    let authored = footprint.authored.as_ref().unwrap();
    assert_eq!(authored.flags.exclude_from_bom, Some(false));
    assert_eq!(authored.fields[1].value, "");
    assert_eq!(footprint.footprint_uuid.as_deref(), Some("fp"));
}

#[test]
fn ambiguous_and_unsupported_selected_scope_remains_explicit() {
    for body in [
        r#"(path "/elsewhere" (reference "U1") (unit 1) (variant (name "Production") (dnp yes)))"#,
        r#"(path "/root" (reference "U1") (unit 1) (variant (name "Production") (unknown_future_variant_attr "Other:Part")))"#,
        r#"(path "/root" (reference "U1") (unit 1) (variant (name "Production") (dnp yes)) (variant (name "Production") (dnp no)))"#,
    ] {
        let root = schematic(20260306, &format!("(instances (project \"demo\" {body}))"));
        let selected = context(&bundle(&root, None), "(kicad_pcb (version 20260101))");
        assert!(!selected.complete());
        assert!(!selected.symbols()[0].qualified);
        assert!(selected.diagnostics().iter().any(|row| row.blocking));
    }
}

#[test]
fn selected_scope_requires_bound_index_and_acquired_board_families() {
    let first = bundle(&schematic(20260306, ""), None);
    let other = bundle(&schematic(20260305, ""), None);
    let index = SchematicBundleIndex::build(&first).unwrap();
    let board = PcbView::parse("(kicad_pcb (version 20260101))", PcbLimits::default()).unwrap();
    assert!(
        index
            .selected_assembly_variant_context(&other, &board, "Production")
            .is_err()
    );
    let unacquired = PcbView::parse_selected(
        "(kicad_pcb (version 20260101))",
        PcbLimits::default(),
        PcbSelection::none(),
    )
    .unwrap();
    assert!(
        index
            .selected_assembly_variant_context(&first, &unacquired, "Production")
            .is_err()
    );
    let missing = index
        .selected_assembly_variant_context(&first, &board, "production")
        .unwrap();
    assert!(!missing.complete());
    assert!(missing.selected().is_none());
}
