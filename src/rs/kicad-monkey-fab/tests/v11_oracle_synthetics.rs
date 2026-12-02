//! Rust end-to-end tests for KiCad v11 unified synthetic cases.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use kicad_monkey_core::testing::synthetics::synthetic_case;
use kicad_monkey_core::{SchematicBundleIndex, SourceBundle, build_kicad_netlist};
use kicad_monkey_fab::virtual_layers::build_virtual_layer;
use kicad_monkey_fab::{FabViewData, GerberOptions, KiCadFab, LayerSide, SvgOptions};

#[test]
fn rust_v11_pcb_synthetic_ellipses_extruded_and_gerbers() {
    let case_dir = synthetic_case("pcb_fab", "v11_ellipses_extruded_and_pcb_features")
        .expect("v11_ellipses_extruded_and_pcb_features case");
    let pcb_path = case_dir
        .join("input")
        .join("v11_ellipses_extruded_and_pcb_features.kicad_pcb");
    let pcb_text = fs::read_to_string(&pcb_path).expect("read v11 pcb");

    let fab = KiCadFab::from_pcb_file(&pcb_path).expect("parse v11 pcb");
    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "v11_ell".to_owned(),
        ..GerberOptions::default()
    });
    let by_ext = |ext: &str| -> String {
        let g = gerbers
            .iter()
            .find(|g| g.name.to_ascii_uppercase().ends_with(ext))
            .unwrap_or_else(|| panic!("missing gerber {ext}"));
        std::str::from_utf8(&g.data).expect("utf-8").to_owned()
    };
    assert!(by_ext(".GTL").contains("G36*"));
    assert!(by_ext(".GTO").contains("G36*"));

    let svg = fab.to_svg(&SvgOptions::default());
    assert!(svg.contains("<svg"));

    let view = FabViewData::from_pcb_source(&pcb_text, "v11_ellipses_extruded")
        .expect("build Rust FabView");
    assert_eq!(view.extruded_bodies.len(), 1);
    let body = &view.extruded_bodies[0];
    assert_eq!(body.side, LayerSide::Top);
    assert_eq!(body.standoff_nm, 100_000);
    assert_eq!(body.height_nm, 2_500_000);

    let asm_top = build_virtual_layer(&view, "ASSEMBLY_OUTLINES_TOP");
    assert!(asm_top.strokes.len() >= 4);
}

#[test]
fn rust_v11_sch_synthetic_netlist_matches_kicad_cli_reference() {
    let case_dir = synthetic_case("pcb_fab", "v11_sch_ellipses_pin_maps_and_variants")
        .expect("v11_sch_ellipses_pin_maps_and_variants case");
    let sch_path = case_dir
        .join("input")
        .join("v11_sch_ellipses_pin_maps_and_variants.kicad_sch");
    let pro_path = case_dir
        .join("input")
        .join("v11_sch_ellipses_pin_maps_and_variants.kicad_pro");
    let sch_bytes = fs::read(&sch_path).expect("read v11 sch");
    let pro_bytes = fs::read(&pro_path).expect("read v11 pro");

    let files = [
        (
            "v11_sch_ellipses_pin_maps_and_variants.kicad_pro",
            "project",
            pro_bytes,
        ),
        (
            "v11_sch_ellipses_pin_maps_and_variants.kicad_sch",
            "schematic",
            sch_bytes,
        ),
    ];
    let manifest = serde_json::from_value(serde_json::json!({
        "type": "kicad_monkey.source_bundle_manifest",
        "version": "a0",
        "schema": "kicad_monkey.source_bundle_manifest.a0",
        "project_path": "v11_sch_ellipses_pin_maps_and_variants.kicad_pro",
        "root_schematic_path": "v11_sch_ellipses_pin_maps_and_variants.kicad_sch",
        "sources": files.iter().enumerate().map(|(slot, (path, kind, bytes))| {
            serde_json::json!({
                "path": path,
                "kind": kind,
                "slot": slot,
                "source_bytes": bytes.len().to_string(),
            })
        }).collect::<Vec<_>>()
    }))
    .expect("manifest");
    let bundle = SourceBundle::from_manifest(
        manifest,
        files.into_iter().map(|(_, _, bytes)| bytes).collect(),
    )
    .expect("bundle");
    let index = SchematicBundleIndex::build(&bundle).expect("index v11 schematic bundle");
    let netlist = build_kicad_netlist(&index, None).expect("build v11 netlist");

    let mut actual: BTreeMap<String, BTreeSet<(String, String)>> = BTreeMap::new();
    for net in &netlist.nets {
        let mut nodes = BTreeSet::new();
        for term in &net.terminals {
            nodes.insert((term.designator.clone(), term.pin.clone()));
        }
        if !nodes.is_empty() {
            actual.insert(net.name.clone(), nodes);
        }
    }

    let expected_sig_in: BTreeSet<(String, String)> =
        [("U1".to_owned(), "A1".to_owned())].into_iter().collect();
    let expected_sig_out: BTreeSet<(String, String)> = [
        ("U1".to_owned(), "P-1".to_owned()),
        ("U1".to_owned(), "P-2".to_owned()),
        ("U1".to_owned(), "A,1".to_owned()),
    ]
    .into_iter()
    .collect();

    assert_eq!(actual.get("/SIG_IN"), Some(&expected_sig_in));
    assert_eq!(actual.get("/SIG_OUT"), Some(&expected_sig_out));
}
