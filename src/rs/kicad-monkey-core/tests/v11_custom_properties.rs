use kicad_monkey_core::schematic_documentation_source::{
    SchematicDocumentationKind, SchematicDocumentationSelector, SchematicDocumentationSourceLimits,
};
use kicad_monkey_core::{
    FootprintLimits, FootprintView, PcbLimits, PcbView, SchematicBundleIndex, SchematicDocument,
    SourceBundle,
};
use std::collections::BTreeMap;

fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

#[test]
fn v11_custom_properties_across_pcb_and_standalone_footprint() {
    let pcb_src = r#"(kicad_pcb
  (version 20261031)
  (generator "pcbnew")
  (general (thickness 1.6) (legacy_teardrops no))
  (paper "A4")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user) (49 "F.Fab" user))
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (net 1 "SIG")
  (footprint "Pkg:CustomProps"
    (layer "F.Cu")
    (uuid "00000000-0000-4000-8000-000000000100")
    (at 10 20 0)
    (custom_property "ZKey" "Last")
    (custom_property "AKey" "First")
    (property "Reference" "U1" (at 0 0 0) (layer "F.SilkS") (uuid "00000000-0000-4000-8000-000000000101")
      (custom_property "FieldMeta" "RefTag")
    )
    (fp_line (start -1 0) (end 1 0) (stroke (width 0.1) (type solid)) (layer "F.SilkS") (uuid "00000000-0000-4000-8000-000000000102")
      (custom_property "OutlineRole" "Body")
    )
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 1 "SIG") (uuid "00000000-0000-4000-8000-000000000103")
      (custom_property "PadGroup" "RF")
    )
  )
  (segment (start 0 0) (end 5 0) (width 0.2) (layer "F.Cu") (net 1) (uuid "00000000-0000-4000-8000-000000000104")
    (custom_property "Impedance" "50ohm")
  )
  (via (at 5 0) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1) (uuid "00000000-0000-4000-8000-000000000105")
    (custom_property "ViaKind" "Stitch")
  )
  (gr_rect (start 0 0) (end 2 2) (stroke (width 0.1) (type solid)) (layer "F.Fab") (uuid "00000000-0000-4000-8000-000000000106")
    (custom_property "Note" "Fiducial")
  )
  (group "G1" (uuid "00000000-0000-4000-8000-000000000107") (members "00000000-0000-4000-8000-000000000104")
    (custom_property "Owner" "Layout")
  )
  (generated (id 00000000-0000-4000-8000-000000000108) (type tuning_pattern) (name "TP1") (layer "F.Cu")
    (custom_property "TuneTarget" "100mm")
    (members 00000000-0000-4000-8000-000000000104)
  )
)"#;

    let board = PcbView::parse(pcb_src, PcbLimits::default()).expect("parse pcb");
    let fp = board.footprints().next().unwrap().expect("fp");
    assert_eq!(
        fp.custom_properties,
        map(&[("AKey", "First"), ("ZKey", "Last")])
    );
    let prop = board.footprint_properties().next().unwrap().expect("prop");
    assert_eq!(prop.custom_properties, map(&[("FieldMeta", "RefTag")]));
    let fp_gfx = board.footprint_graphics().next().unwrap().expect("fp_gfx");
    assert_eq!(
        fp_gfx.graphic.custom_properties,
        map(&[("OutlineRole", "Body")])
    );
    assert!(fp_gfx.graphic.extra_declarations.is_empty());
    let pad = board.pads().next().unwrap().expect("pad");
    assert_eq!(pad.custom_properties, map(&[("PadGroup", "RF")]));
    let seg = board.segments().next().unwrap().expect("seg");
    assert_eq!(seg.custom_properties, map(&[("Impedance", "50ohm")]));
    let via = board.vias().next().unwrap().expect("via");
    assert_eq!(via.custom_properties, map(&[("ViaKind", "Stitch")]));
    let gfx = board.graphics().next().unwrap().expect("gfx");
    assert_eq!(gfx.custom_properties, map(&[("Note", "Fiducial")]));
    assert!(gfx.extra_declarations.is_empty());
    let grp = board.groups().next().unwrap().expect("grp");
    assert_eq!(grp.custom_properties, map(&[("Owner", "Layout")]));
    let gen_item = board.generated_items().next().unwrap().expect("gen");
    assert_eq!(gen_item.custom_properties, map(&[("TuneTarget", "100mm")]));
    assert!(
        !gen_item
            .property_heads
            .iter()
            .any(|h| h == "custom_property")
    );

    let mod_src = r#"(footprint "StandaloneProps"
  (version 20261031)
  (generator "pcbnew")
  (layer "F.Cu")
  (custom_property "PkgFamily" "QFN")
  (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (custom_property "PinRole" "Thermal"))
)"#;
    let mod_view = FootprintView::parse(mod_src, FootprintLimits::default()).expect("mod");
    assert_eq!(
        mod_view.metadata().expect("meta").custom_properties,
        map(&[("PkgFamily", "QFN")])
    );
    assert_eq!(
        mod_view
            .pads()
            .next()
            .unwrap()
            .expect("pad")
            .custom_properties,
        map(&[("PinRole", "Thermal")])
    );
}

const SCH_CUSTOM_PROPS: &str = r#"(kicad_sch
  (version 20261130)
  (generator "eeschema")
  (uuid "00000000-0000-4000-8000-000000000200")
  (paper "A4")
  (lib_symbols
    (symbol "Test:Part"
      (property "Reference" "U" (at 0 0 0) (custom_property "LibPropMeta" "Yes"))
      (symbol "Part_1_1"
        (pin passive line (at -4 0 0) (length 2)
          (name "IN" (effects (font (size 1.27 1.27))))
          (number "1" (effects (font (size 1.27 1.27))))
          (custom_property "PinMeta" "Analog")
        )
      )
    )
  )
  (wire (pts (xy 0 0) (xy 10 0)) (stroke (width 0) (type default)) (uuid "00000000-0000-4000-8000-000000000201")
    (custom_property "WireClass" "Sense")
  )
  (label "NET1" (at 5 0 0) (effects (font (size 1.27 1.27))) (uuid "00000000-0000-4000-8000-000000000202")
    (custom_property "LabelTag" "Check")
  )
  (rectangle (start 20 20) (end 40 30) (stroke (width 0) (type default)) (fill (type none)) (uuid "00000000-0000-4000-8000-000000000203")
    (custom_property "BoxTag" "Notes")
  )
  (rule_area
    (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no)
    (polyline (pts (xy 0 0) (xy 10 0) (xy 10 10) (xy 0 0)) (stroke (width 0) (type default)) (fill (type none)) (uuid "00000000-0000-4000-8000-000000000204"))
    (custom_property "AreaTag" "PowerZone")
  )
  (sheet (at 50 50) (size 20 10) (uuid "00000000-0000-4000-8000-000000000207")
    (property "Sheetname" "Sub" (at 50 49 0) (custom_property "SheetPropMeta" "SP"))
    (property "Sheetfile" "sub.kicad_sch" (at 50 61 0))
    (pin "IO" input (at 50 55 180) (uuid "00000000-0000-4000-8000-000000000208")
      (custom_property "SheetPinMeta" "BusBit")
    )
    (custom_property "SheetMeta" "PowerBlock")
  )
  (symbol (lib_id "Test:Part") (at 80 50 0) (unit 1) (uuid "00000000-0000-4000-8000-000000000209")
    (property "Reference" "U1" (at 80 45 0) (custom_property "PlacedPropMeta" "Ref"))
    (pin "1" (uuid "00000000-0000-4000-8000-00000000020a")
      (custom_property "PlacedPinMeta" "TestPoint")
    )
    (custom_property "SymMeta" "Critical")
  )
  (sheet_instances (path "/" (page "1")))
)"#;

#[test]
fn v11_custom_properties_across_schematic_items() {
    let files = [
        ("demo.kicad_pro", "project", b"{}".to_vec()),
        (
            "demo.kicad_sch",
            "schematic",
            SCH_CUSTOM_PROPS.as_bytes().to_vec(),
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
    let bundle = SourceBundle::from_manifest(
        manifest,
        files.into_iter().map(|(_, _, bytes)| bytes).collect(),
    )
    .expect("bundle");
    let index = SchematicBundleIndex::build(&bundle).expect("index");
    let def = index.definition("demo.kicad_sch").expect("def");
    assert_eq!(
        def.library_symbols[0].properties[0].custom_properties,
        map(&[("LibPropMeta", "Yes")])
    );
    assert_eq!(
        def.library_symbols[0].subsymbols[0].pins[0].custom_properties,
        map(&[("PinMeta", "Analog")])
    );
    assert_eq!(
        def.wires[0].custom_properties,
        map(&[("WireClass", "Sense")])
    );
    assert_eq!(
        def.labels[0].custom_properties,
        map(&[("LabelTag", "Check")])
    );
    assert_eq!(
        def.sheets[0].custom_properties,
        map(&[("SheetMeta", "PowerBlock")])
    );
    assert_eq!(
        def.sheets[0].properties[0].custom_properties,
        map(&[("SheetPropMeta", "SP")])
    );
    assert_eq!(
        def.sheets[0].pins[0].custom_properties,
        map(&[("SheetPinMeta", "BusBit")])
    );
    assert_eq!(
        def.symbols[0].custom_properties,
        map(&[("SymMeta", "Critical")])
    );
    assert_eq!(
        def.symbols[0].properties[0].custom_properties,
        map(&[("PlacedPropMeta", "Ref")])
    );
    assert_eq!(
        def.symbols[0].pins[0].custom_properties,
        map(&[("PlacedPinMeta", "TestPoint")])
    );
}

#[test]
fn v11_custom_properties_across_schematic_documentation() {
    let doc = SchematicDocument::parse(SCH_CUSTOM_PROPS.to_owned()).expect("doc");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits::default())
        .expect("docs");
    let mut reader = view.reader();
    let rect = reader
        .record(SchematicDocumentationSelector {
            kind: SchematicDocumentationKind::Rectangle,
            ordinal: 0,
        })
        .expect("rect")
        .expect("some rect");
    assert_eq!(
        rect.custom_properties.expect("rect cp"),
        map(&[("BoxTag", "Notes")])
    );
    let area = reader
        .record(SchematicDocumentationSelector {
            kind: SchematicDocumentationKind::RuleArea,
            ordinal: 0,
        })
        .expect("area")
        .expect("some area");
    assert_eq!(
        area.custom_properties.expect("area cp"),
        map(&[("AreaTag", "PowerZone")])
    );
}
