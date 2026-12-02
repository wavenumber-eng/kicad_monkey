use kicad_monkey_core::schematic_documentation_source::SchematicDocumentationSourceLimits;
use kicad_monkey_core::{
    FootprintLimits, FootprintView, KiCadColor, PcbFamily, PcbLimits, PcbSelection, PcbView,
    SchematicBundleIndex, SchematicDocument, SourceBundle,
};

fn build_bundle(sch_src: &str, pro_src: &str) -> SourceBundle {
    let files = [
        ("demo.kicad_pro", "project", pro_src.as_bytes().to_vec()),
        ("demo.kicad_sch", "schematic", sch_src.as_bytes().to_vec()),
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
fn v11_rule_area_root_identity_accepts_instances_locked_and_custom_property() {
    let sch = r#"(kicad_sch
  (version 20261130)
  (generator "eeschema")
  (uuid "00000000-0000-4000-8000-000000000300")
  (paper "A4")
  (lib_symbols)
  (rule_area
    (polyline
      (pts (xy 10 10) (xy 30 10) (xy 30 30) (xy 10 30) (xy 10 10))
      (stroke (width 0) (type default))
      (fill (type none))
      (uuid "00000000-0000-4000-8000-000000000301")
    )
    (dnp no)
    (locked yes)
    (custom_property "Owner" "RF")
    (instances
      (project "Demo"
        (path "/00000000-0000-4000-8000-000000000300"
          (variant (name "V1") (dnp yes))
        )
      )
    )
  )
  (sheet_instances (path "/" (page "1")))
)"#;
    let doc = SchematicDocument::parse(sch.to_owned()).expect("parse sch");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits::default())
        .expect("rule_area with v11 children must parse");
    let inventory = view
        .reader()
        .root_uuid_inventory()
        .expect("root_uuid_inventory");
    let rule_area = inventory
        .into_iter()
        .find(|row| row.authored_head.as_deref() == Some("rule_area"))
        .expect("rule_area row");
    assert_eq!(
        rule_area.uuid.expect("uuid must not fail"),
        Some("00000000-0000-4000-8000-000000000301".to_owned())
    );
}

const PCB_META_SRC: &str = r#"(kicad_pcb
  (version 20261031)
  (generator "pcbnew")
  (generator_version "10.99")
  (general (thickness 1.6) (legacy_teardrops no))
  (paper "A4")
  (layers (0 "F.Cu" signal))
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (net 1 "SIG_IN")
  (net 2 "SIG_MID")
  (net 3 "SIG_OUT")
  (net_chains
    (net_chain
      (name "CHAIN_MAIN")
      (members
        (net "SIG_IN")
        (net 2)
        (member (net 3))
      )
      (terminal_pad "00000000-0000-4000-8000-0000000000a1")
      (terminal_pad "00000000-0000-4000-8000-0000000000a2")
    )
  )
  (variants
    (variant (name "SIM_ON"))
  )
  (footprint "Pkg:TallIC"
    (layer "F.Cu")
    (uuid "00000000-0000-4000-8000-000000000010")
    (at 10 20 0)
    (descr "Tall")
    (tags "tall")
    (height 4.25)
    (property "Reference" "U1" (at 0 0 0) (layer "F.SilkS") (uuid "00000000-0000-4000-8000-000000000011"))
    (property "Value" "IC1" (at 0 2 0) (layer "F.Fab") (uuid "00000000-0000-4000-8000-000000000012"))
    (attr smd exclude_from_sim)
    (variant (name "SIM_ON") (exclude_from_sim no))
  )
)"#;

const SCH_CHAIN_SRC: &str = r#"(kicad_sch
  (version 20261130)
  (generator "eeschema")
  (uuid "00000000-0000-4000-8000-000000000400")
  (paper "A4")
  (lib_symbols)
  (net_chain "DDR_DQ0"
    (from "U1" "A1")
    (to "U2" "B4")
    (net_class "DDR_50OHM")
    (color 255 128 0 1)
    (nets "DQ0_DRV" "DQ0_TERM")
  )
  (sheet_instances (path "/" (page "1")))
)"#;

const SIM_PRO_SRC: &str = r#"{
  "schematic": {
    "variants": [
      { "name": "SIM_ON", "description": "Sim enabled" }
    ]
  }
}"#;

#[test]
fn v11_pcb_footprint_height_and_net_chains() {
    let board = PcbView::parse(PCB_META_SRC, PcbLimits::default()).expect("parse pcb");
    assert_eq!(
        (board.counts().unknown_top_level, board.counts().net_chains),
        (0, 1)
    );
    let fp = board.footprints().next().unwrap().expect("footprint");
    assert_eq!(fp.height, Some(4.25));

    let chains = board
        .net_chains()
        .collect::<Result<Vec<_>, _>>()
        .expect("net_chains");
    assert_eq!(chains.len(), 1);
    assert_eq!(chains[0].name, "CHAIN_MAIN");
    assert_eq!(chains[0].members, vec!["SIG_IN", "SIG_MID", "SIG_OUT"]);
    assert_eq!(
        chains[0].terminal_pads,
        vec![
            "00000000-0000-4000-8000-0000000000a1",
            "00000000-0000-4000-8000-0000000000a2",
        ]
    );

    let chains_only = PcbView::parse_selected(
        PCB_META_SRC,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::NetChains),
    )
    .expect("parse net_chains only");
    assert_eq!(chains_only.counts().net_chains, 1);
    let only_chain = chains_only.net_chains().next().unwrap().expect("chain");
    assert_eq!(only_chain.members, vec!["SIG_IN", "SIG_MID", "SIG_OUT"]);

    let mod_src = r#"(footprint "TallIC" (version 20261031) (generator "pcbnew") (layer "F.Cu") (height 3.5) (attr smd exclude_from_sim))"#;
    let mod_view = FootprintView::parse(mod_src, FootprintLimits::default()).expect("parse mod");
    assert_eq!(mod_view.metadata().expect("meta").height, Some(3.5));
}

#[test]
fn v11_sch_net_chains_and_footprint_variant_exclude_from_sim() {
    let board = PcbView::parse(PCB_META_SRC, PcbLimits::default()).expect("parse pcb");
    let bundle = build_bundle(SCH_CHAIN_SRC, SIM_PRO_SRC);
    let index = SchematicBundleIndex::build(&bundle).expect("index");
    let root_def = index.definition("demo.kicad_sch").expect("root def");
    assert_eq!(root_def.net_chains.len(), 1);
    let sch_chain = &root_def.net_chains[0];
    assert_eq!(
        (
            sch_chain.name.as_str(),
            sch_chain.net_class.as_deref(),
            &sch_chain.from,
            &sch_chain.to
        ),
        (
            "DDR_DQ0",
            Some("DDR_50OHM"),
            &Some(("U1".to_owned(), "A1".to_owned())),
            &Some(("U2".to_owned(), "B4".to_owned()))
        )
    );
    assert_eq!(
        sch_chain.color,
        Some(KiCadColor {
            red: 255,
            green: 128,
            blue: 0,
            alpha: 1.0,
        })
    );
    assert_eq!(sch_chain.nets, vec!["DQ0_DRV", "DQ0_TERM"]);

    let ctx = index
        .selected_assembly_variant_context(&bundle, &board, "SIM_ON")
        .expect("variant context");
    assert!(ctx.complete(), "diagnostics: {:?}", ctx.diagnostics());
    assert_eq!(ctx.footprints().len(), 1);
    assert!(!ctx.footprints()[0].exclude_from_sim);
}
