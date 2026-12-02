//! Integration tests for KiCad v11 escaped stacked pins, pin-to-pad maps,
//! variant `symbol_override`/`pin_map_override`, and pin `number_display`.

use kicad_monkey_core::{
    PcbLimits, PcbView, SchematicBundleIndex, SourceBundle, build_kicad_netlist,
};

const SAMPLE_SCH: &str = r#"(kicad_sch
  (version 20261130)
  (generator "eeschema")
  (uuid "00000000-0000-4000-8000-000000000100")
  (paper "A4")
  (lib_symbols
    (symbol "Test:MappedPart"
      (in_bom yes)
      (on_board yes)
      (associated_footprints
        (footprint "Pkg:QFN8" (map "QFN"))
        (footprint "Pkg:SOIC8" (map "SOIC"))
      )
      (pin_maps
        (pin_map "QFN" (entry "1" "A1") (entry "2" "[4,9]") (entry "3" "[P\\-1,P\\,2]"))
        (pin_map "SOIC" (entry "1" "10") (entry "2" "20"))
      )
      (property "Reference" "U" (at 0 0 0))
      (property "Value" "MappedPart" (at 0 0 0))
      (property "Footprint" "Pkg:QFN8" (at 0 0 0))
      (symbol "MappedPart_1_1"
        (pin passive line (at -5.08 0 0) (length 2.54)
          (number_display first_and_count)
          (stack_icon_on_name yes)
          (name "IN" (effects (font (size 1.27 1.27))))
          (number "1" (effects (font (size 1.27 1.27))))
        )
        (pin passive line (at 5.08 0 180) (length 2.54)
          (name "GND" (effects (font (size 1.27 1.27))))
          (number "2" (effects (font (size 1.27 1.27))))
        )
        (pin passive line (at 0 -5.08 90) (length 2.54)
          (name "ESC" (effects (font (size 1.27 1.27))))
          (number "3" (effects (font (size 1.27 1.27))))
        )
      )
    )
    (symbol "Test:AltPart"
      (in_bom yes)
      (on_board yes)
      (property "Reference" "U" (at 0 0 0))
      (property "Value" "AltPart" (at 0 0 0))
      (symbol "AltPart_1_1"
        (pin passive line (at -5.08 0 0) (length 2.54)
          (name "IN" (effects (font (size 1.27 1.27))))
          (number "1" (effects (font (size 1.27 1.27))))
        )
      )
    )
  )
  (wire (pts (xy 94.92 100) (xy 90 100)) (stroke (width 0) (type default)))
  (label "SIG" (at 90 100 0) (effects (font (size 1.27 1.27))))
  (wire (pts (xy 105.08 100) (xy 110 100)) (stroke (width 0) (type default)))
  (label "GND_NET" (at 110 100 0) (effects (font (size 1.27 1.27))))
  (wire (pts (xy 100 105.08) (xy 100 110)) (stroke (width 0) (type default)))
  (label "ESC_NET" (at 100 110 0) (effects (font (size 1.27 1.27))))
  (symbol
    (lib_id "Test:MappedPart")
    (at 100 100 0)
    (unit 1)
    (in_bom yes)
    (on_board yes)
    (uuid "00000000-0000-4000-8000-000000000101")
    (property "Reference" "U1" (at 100 95 0))
    (property "Value" "MappedPart" (at 100 105 0))
    (property "Footprint" "Pkg:QFN8" (at 100 108 0))
    (pin "1" (uuid "00000000-0000-4000-8000-000000000111"))
    (pin "2" (uuid "00000000-0000-4000-8000-000000000112"))
    (pin "3" (uuid "00000000-0000-4000-8000-000000000113"))
    (instances
      (project "demo"
        (path "/00000000-0000-4000-8000-000000000100"
          (reference "U1")
          (unit 1)
          (variant
            (name "Alt")
            (symbol_override "Test:AltPart")
            (pin_map_override (mode named_map) (map "SOIC") (edit "1" "99"))
          )
        )
      )
    )
  )
)"#;

const SAMPLE_PRO: &str = r#"{
  "schematic": {
    "variants": [
      { "name": "Alt", "description": "Alternate symbol & pin map" }
    ]
  }
}"#;

fn build_bundle() -> SourceBundle {
    let files = [
        ("demo.kicad_pro", "project", SAMPLE_PRO.as_bytes().to_vec()),
        (
            "demo.kicad_sch",
            "schematic",
            SAMPLE_SCH.as_bytes().to_vec(),
        ),
    ];
    let manifest = serde_json::from_value(serde_json::json!({
        "type": "kicad_monkey.source_bundle_manifest",
        "version": "a0",
        "schema": "kicad_monkey.source_bundle_manifest.a0",
        "project_path": "demo.kicad_pro",
        "root_schematic_path": "demo.kicad_sch",
        "sources": files.iter().enumerate().map(|(slot, (path, kind, bytes))| {
            serde_json::json!({
                "path": path,
                "kind": kind,
                "slot": slot,
                "source_bytes": bytes.len().to_string(),
            })
        }).collect::<Vec<_>>()
    }))
    .unwrap();
    SourceBundle::from_manifest(
        manifest,
        files.into_iter().map(|(_, _, bytes)| bytes).collect(),
    )
    .expect("bundle")
}

#[test]
fn v11_pin_maps_and_escaped_stacked_pins_compile_in_rust_netlist() {
    let bundle = build_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("index");
    let def = index.definition("demo.kicad_sch").expect("def");
    let lib = def
        .library_symbol_for_key("Test:MappedPart")
        .expect("lib symbol");
    assert_eq!(lib.associated_footprints.len(), 2);
    assert_eq!(lib.pin_maps.len(), 2);
    assert_eq!(
        lib.subsymbols[0].pins[0].number_display.as_deref(),
        Some("first_and_count")
    );
    assert_eq!(lib.subsymbols[0].pins[0].stack_icon_on_name, Some(true));

    let netlist = build_kicad_netlist(&index, None).expect("netlist");
    let has_node = |net_name: &str, pin: &str| {
        netlist
            .nets
            .iter()
            .find(|n| n.name == net_name)
            .is_some_and(|n| {
                n.terminals
                    .iter()
                    .any(|nd| nd.designator == "U1" && nd.pin == pin)
            })
    };
    assert!(has_node("/SIG", "A1"));
    assert!(has_node("/GND_NET", "4"));
    assert!(has_node("/GND_NET", "9"));
    assert!(has_node("/ESC_NET", "P-1"));
    assert!(has_node("/ESC_NET", "P,2"));
}

#[test]
fn v11_variant_symbol_override_and_pin_map_override_qualify_cleanly() {
    let bundle = build_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("index");
    let board = PcbView::parse("(kicad_pcb (version 20261031))", PcbLimits::default()).unwrap();
    let ctx = index
        .selected_assembly_variant_context(&bundle, &board, "Alt")
        .expect("variant context");
    assert!(ctx.complete(), "diagnostics: {:?}", ctx.diagnostics());
    assert_eq!(ctx.symbols().len(), 1);
    let sym = &ctx.symbols()[0];
    assert!(sym.qualified);
    assert_eq!(sym.effective.lib_id, "Test:AltPart");
    let authored = sym.authored.as_ref().expect("authored variant");
    assert_eq!(authored.symbol_override.as_deref(), Some("Test:AltPart"));
    let pmo = authored
        .pin_map_override
        .as_ref()
        .expect("pin_map_override");
    assert_eq!(pmo.map_name, "SOIC");
    assert_eq!(pmo.edits.len(), 1);
}
