use kicad_monkey_core::{PcbLimits, PcbView, SchematicBundleIndex, SourceBundle};

fn build_bundle(files: &[(&str, &str, &str)]) -> SourceBundle {
    let manifest = serde_json::from_value(serde_json::json!({
        "type": "kicad_monkey.source_bundle_manifest",
        "version": "a0",
        "schema": "kicad_monkey.source_bundle_manifest.a0",
        "project_path": "demo.kicad_pro",
        "root_schematic_path": "demo.kicad_sch",
        "sources": files.iter().enumerate().map(|(slot, (path, kind, src))| {
            serde_json::json!({
                "path": path,
                "kind": kind,
                "slot": slot,
                "source_bytes": src.len().to_string(),
            })
        }).collect::<Vec<_>>()
    }))
    .unwrap();
    SourceBundle::from_manifest(
        manifest,
        files
            .iter()
            .map(|(_, _, src)| src.as_bytes().to_vec())
            .collect(),
    )
    .expect("bundle")
}

const DEMO_PRO: &str = r#"{"schematic":{"variants":[{"name":"BASE","description":"Base"},{"name":"NO_RF","description":"Strip RF"}]}}"#;

const DEMO_PCB: &str = r#"(kicad_pcb
  (version 20261113)
  (generator "pcbnew")
  (general (thickness 1.6))
  (paper "A4")
  (layers (0 "F.Cu" signal))
  (setup (pad_to_mask_clearance 0))
  (variants (variant (name "BASE")) (variant (name "NO_RF")))
)"#;

const ROOT_SCH: &str = r#"(kicad_sch
  (version 20261113)
  (generator "eeschema")
  (generator_version "10.99")
  (uuid "00000000-0000-4000-8000-000000000500")
  (paper "A4")
  (lib_symbols
    (symbol "Device:R"
      (property "Reference" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (property "Value" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (symbol "R_1_1"
        (rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none)))
      )
    )
  )
  (rule_area
    (exclude_from_sim no)
    (in_bom yes)
    (on_board yes)
    (dnp no)
    (instances
      (project "demo"
        (path "/00000000-0000-4000-8000-000000000500"
          (variant (name "NO_RF") (dnp yes) (exclude_from_sim yes) (in_bom no))
        )
      )
    )
    (polyline
      (pts (xy 40 40) (xy 90 40) (xy 90 90) (xy 40 90) (xy 40 40))
      (stroke (width 0) (type default))
      (fill (type none))
      (uuid "00000000-0000-4000-8000-000000000501")
    )
  )
  (symbol (lib_id "Device:R") (at 55 55 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (uuid "00000000-0000-4000-8000-000000000502")
    (property "Reference" "R_IN" (at 55 50 0) (effects (font (size 1.27 1.27))))
    (property "Value" "50R" (at 55 60 0) (effects (font (size 1.27 1.27))))
    (instances (project "demo" (path "/00000000-0000-4000-8000-000000000500" (reference "R_IN") (unit 1))))
  )
  (symbol (lib_id "Device:R") (at 130 55 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (uuid "00000000-0000-4000-8000-000000000503")
    (property "Reference" "R_OUT" (at 130 50 0) (effects (font (size 1.27 1.27))))
    (property "Value" "10k" (at 130 60 0) (effects (font (size 1.27 1.27))))
    (instances (project "demo" (path "/00000000-0000-4000-8000-000000000500" (reference "R_OUT") (unit 1))))
  )
  (sheet (at 65 65) (size 20 20) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (uuid "00000000-0000-4000-8000-000000000510")
    (property "Sheetname" "RF" (at 65 64 0) (effects (font (size 1.27 1.27))))
    (property "Sheetfile" "rf.kicad_sch" (at 65 86 0) (effects (font (size 1.27 1.27))))
    (instances (project "demo" (path "/00000000-0000-4000-8000-000000000500" (page "2"))))
  )
  (sheet_instances (path "/" (page "1")))
)"#;

const RF_SCH: &str = r#"(kicad_sch
  (version 20261113)
  (generator "eeschema")
  (generator_version "10.99")
  (uuid "00000000-0000-4000-8000-000000000520")
  (paper "A4")
  (lib_symbols
    (symbol "Device:R"
      (property "Reference" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (property "Value" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (symbol "R_1_1"
        (rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none)))
      )
    )
  )
  (symbol (lib_id "Device:R") (at 30 30 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (uuid "00000000-0000-4000-8000-000000000521")
    (property "Reference" "R_SUB" (at 30 25 0) (effects (font (size 1.27 1.27))))
    (property "Value" "0R" (at 30 35 0) (effects (font (size 1.27 1.27))))
    (instances (project "demo" (path "/00000000-0000-4000-8000-000000000500/00000000-0000-4000-8000-000000000510" (reference "R_SUB") (unit 1))))
  )
)"#;

fn assert_flags(
    sym: &kicad_monkey_core::KiCadVariantSymbol,
    dnp: bool,
    exclude_from_sim: bool,
    in_bom: bool,
    on_board: bool,
) {
    assert_eq!(
        sym.effective.dnp, dnp,
        "dnp for {}",
        sym.effective.reference
    );
    assert_eq!(
        sym.effective.exclude_from_sim, exclude_from_sim,
        "exclude_from_sim for {}",
        sym.effective.reference
    );
    assert_eq!(
        sym.effective.in_bom, in_bom,
        "in_bom for {}",
        sym.effective.reference
    );
    assert_eq!(
        sym.effective.on_board, on_board,
        "on_board for {}",
        sym.effective.reference
    );
}

#[test]
fn v11_rule_area_variants_propagate_to_contained_symbols_and_subsheets() {
    let bundle = build_bundle(&[
        ("demo.kicad_pro", "project", DEMO_PRO),
        ("demo.kicad_sch", "schematic", ROOT_SCH),
        ("rf.kicad_sch", "schematic", RF_SCH),
    ]);
    let index = SchematicBundleIndex::build(&bundle).expect("index");
    let board = PcbView::parse(DEMO_PCB, PcbLimits::default()).expect("board");

    let base = index
        .selected_assembly_variant_context(&bundle, &board, "BASE")
        .expect("base variant");
    for sym in base.symbols() {
        assert_flags(sym, false, false, true, true);
    }

    let no_rf = index
        .selected_assembly_variant_context(&bundle, &board, "NO_RF")
        .expect("NO_RF variant");
    let by_ref = |r: &str| {
        no_rf
            .symbols()
            .iter()
            .find(|s| s.effective.reference == r)
            .unwrap_or_else(|| panic!("missing symbol {r}"))
    };
    assert_flags(by_ref("R_IN"), true, true, false, true);
    assert_flags(by_ref("R_SUB"), true, true, false, true);
    assert_flags(by_ref("R_OUT"), false, false, true, true);
}
