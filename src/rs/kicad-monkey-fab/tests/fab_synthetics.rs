//! Integration sweep over all unified `pcb_fab` synthetic KiCad >= 7 test boards.

use kicad_monkey_core::testing::synthetics::iter_synthetic_cases;
use kicad_monkey_fab::{ALL_VIRTUAL_LAYERS, DrillOptions, GerberOptions, KiCadFab, SvgOptions};
use std::path::{Path, PathBuf};

fn find_case_pcb(case_dir: &Path) -> PathBuf {
    let input_dir = case_dir.join("input");
    for entry in std::fs::read_dir(&input_dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", input_dir.display()))
    {
        let p = entry.expect("dir entry").path();
        if p.extension().and_then(|e| e.to_str()) == Some("kicad_pcb") {
            return p;
        }
    }
    panic!("no .kicad_pcb found in {}", input_dir.display());
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test asserts every output format across all synthetic boards in one sweep"
)]
fn all_pcb_fab_synthetics_generate_complete_fab_outputs() {
    let cases = iter_synthetic_cases(Some("pcb_fab")).expect("load pcb_fab synthetic cases");
    assert!(
        cases.len() >= 8,
        "expected at least 8 unified pcb_fab synthetics, got {}",
        cases.len()
    );

    for case_dir in &cases {
        let id = case_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("board")
            .to_owned();
        let pcb_path = find_case_pcb(case_dir);
        let fab = KiCadFab::from_pcb_file(&pcb_path)
            .unwrap_or_else(|err| panic!("failed to load synthetic {id}: {err}"));
        let gerbers = fab.to_gerbers(&GerberOptions {
            stem: id.clone(),
            ..GerberOptions::default()
        });
        assert!(
            !gerbers.is_empty(),
            "synthetic {id} emitted zero gerber files"
        );
        for g in &gerbers {
            let text = std::str::from_utf8(&g.data).expect("gerber utf-8");
            assert!(text.contains("%FSLAX46Y46*%"), "{} missing FSLA", g.name);
            assert!(text.contains("M02*"), "{} missing M02*", g.name);
        }

        let drills = fab.to_nc_drill(&DrillOptions {
            stem: id.clone(),
            ..DrillOptions::default()
        });
        for d in &drills {
            let text = std::str::from_utf8(&d.data).expect("drill utf-8");
            assert!(text.starts_with("M48\n"), "{} missing M48", d.name);
            assert!(text.ends_with("M30\n"), "{} missing M30", d.name);
        }

        let svg = fab.to_svg(&SvgOptions {
            stem: id.clone(),
            ..SvgOptions::default()
        });
        assert!(
            svg.starts_with("<svg ") && svg.contains("</svg>"),
            "{id} bad svg"
        );

        let ipc = fab.to_ipc2581();
        assert!(
            ipc.contains("<IPC-2581 revision=\"B\"") && ipc.contains("</IPC-2581>"),
            "{id} bad ipc2581"
        );

        let pnp = fab.to_pnp(false);
        assert!(pnp.starts_with("Designator,Val,Package,"), "{id} bad pnp");

        let bom = fab.to_bom();
        assert!(
            bom.starts_with("Item,Quantity,Designators,"),
            "{id} bad bom"
        );

        let step = fab.to_micro_step();
        assert!(
            step.starts_with("ISO-10303-21;") && step.contains("END-ISO-10303-21;"),
            "{id} bad micro_step"
        );

        for vkey in ALL_VIRTUAL_LAYERS {
            let _ = fab
                .virtual_layer(vkey)
                .unwrap_or_else(|e| panic!("virtual layer {vkey} failed on {id}: {e}"));
        }
    }
}

#[test]
fn drill_slots_and_blind_buried_spans_synthetic() {
    let cases = iter_synthetic_cases(Some("pcb_fab")).expect("load pcb_fab synthetic cases");
    let slots = cases
        .iter()
        .find(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.contains("slot"))
        })
        .expect("drill slots synthetic present");
    let fab = KiCadFab::from_pcb_file(find_case_pcb(slots)).expect("parse slots synthetic");
    let drills = fab.to_nc_drill(&DrillOptions::default());
    let has_g85 = drills
        .iter()
        .any(|d| std::str::from_utf8(&d.data).unwrap_or("").contains("G85"));
    assert!(has_g85, "expected G85 routed oval slot in drill output");

    let blind = cases
        .iter()
        .find(|p| p.file_name().and_then(|s| s.to_str()) == Some("via_spans_and_tenting"))
        .expect("via_spans_and_tenting synthetic present");
    let fab_b =
        KiCadFab::from_pcb_file(find_case_pcb(blind)).expect("parse blind/buried synthetic");
    let b_drills = fab_b.to_nc_drill(&DrillOptions::default());
    assert!(
        b_drills.len() >= 2,
        "expected multiple drill span files for blind/buried board, got {}",
        b_drills.len()
    );
}

#[test]
fn vdoc_bake_and_clear_round_trip_preserves_valid_pcb() {
    use kicad_monkey_core::pcb::{PcbLimits, PcbView};
    use kicad_monkey_fab::{
        BakeVirtualLayersOptions, bake_virtual_layers_source, clear_baked_virtual_layers,
    };

    let cases = iter_synthetic_cases(Some("pcb_fab")).expect("load pcb_fab synthetic cases");
    let target = cases
        .iter()
        .find(|p| p.file_name().and_then(|s| s.to_str()) == Some("paste_and_mask_matrix"))
        .expect("paste_and_mask_matrix synthetic present");
    let pcb_path = find_case_pcb(target);
    let orig = std::fs::read_to_string(&pcb_path).expect("read synthetic pcb");

    let opts = BakeVirtualLayersOptions {
        layer_map: vec![
            ("PIN1_TOP".to_owned(), "User.2".to_owned()),
            ("ASSEMBLY_DESIGNATORS_TOP".to_owned(), "User.8".to_owned()),
        ],
        clear_existing: true,
        force: true,
        rename_user_layers: true,
    };
    let (baked, report) =
        bake_virtual_layers_source(&orig, "synth", &opts).expect("bake virtual layers");
    assert!(report.collisions.is_empty() || opts.force);
    let parsed_baked = PcbView::parse(&baked, PcbLimits::default()).expect("baked PCB parses");
    assert!(
        parsed_baked
            .groups()
            .filter_map(Result::ok)
            .any(|g| g.name.starts_with("Virtual_")),
        "expected Virtual_* group in baked PCB"
    );
    assert!(
        parsed_baked
            .layers()
            .filter_map(Result::ok)
            .any(|l| l.name == "User.2" && l.user_name.as_deref() == Some("PIN1_TOP")),
        "expected User.2 display name to be set to PIN1_TOP"
    );

    let (cleared, removed) =
        clear_baked_virtual_layers(&baked, None).expect("clear baked virtual layers");
    assert!(removed > 0, "expected cleared virtual items > 0");
    let parsed_cleared =
        PcbView::parse(&cleared, PcbLimits::default()).expect("cleared PCB parses");
    assert!(
        !parsed_cleared
            .groups()
            .filter_map(Result::ok)
            .any(|g| g.name.starts_with("Virtual_")),
        "expected zero Virtual_* groups after clear"
    );
}

#[test]
fn vdoc_clean_and_presets_hide_fab_fields_and_preserve_courtyards() {
    use kicad_monkey_core::pcb::{PcbLimits, PcbView};
    use kicad_monkey_fab::{
        PcbCleanOptions, VdocLayerPreset, clean_pcb_doc_layers_source,
        default_kicad_layer_for_virtual_preset,
    };

    assert_eq!(
        default_kicad_layer_for_virtual_preset("ASSEMBLY_OUTLINES_TOP", VdocLayerPreset::Fab),
        Some("F.Fab")
    );
    assert_eq!(
        default_kicad_layer_for_virtual_preset("ASSEMBLY_DESIGNATORS_TOP", VdocLayerPreset::Fab),
        Some("F.Fab")
    );
    assert_eq!(
        default_kicad_layer_for_virtual_preset(
            "ASSEMBLY_DESIGNATORS_TOP",
            VdocLayerPreset::FabOutlines
        ),
        Some("User.6")
    );
    assert_eq!(
        default_kicad_layer_for_virtual_preset("ASSEMBLY_OUTLINES_TOP", VdocLayerPreset::UserOnly),
        Some("User.6")
    );

    let board = r#"(kicad_pcb
	(version 20241229)
	(generator "pcbnew")
	(layers
		(0 "F.Cu" signal)
		(2 "B.Cu" signal)
		(31 "F.CrtYd" user "F.Courtyard")
		(35 "F.Fab" user "Mechanical 12")
		(39 "User.1" user "Top 3D Body")
	)
	(gr_line (start 0 0) (end 5 0) (stroke (width 0.1) (type solid)) (layer "User.1") (uuid "g-u1"))
	(footprint "R_0603" (layer "F.Cu") (at 10 10)
		(property "Reference" "R1" (at 0 0 0) (layer "F.Fab") (uuid "p-ref")
			(effects (font (size 1 1) (thickness 0.15)))
		)
		(property "Value" "10k" (at 0 1 0) (layer "F.Fab") (uuid "p-val")
			(effects (font (size 1 1) (thickness 0.15)))
		)
		(fp_line (start -1 -1) (end 1 1) (stroke (width 0.1) (type solid)) (layer "F.Fab") (uuid "fl-fab"))
		(fp_line (start -2 -2) (end 2 2) (stroke (width 0.05) (type solid)) (layer "F.CrtYd") (uuid "fl-crtyd"))
		(fp_text user "${REFERENCE}" (at 0 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))) (uuid "ft-ref"))
	)
)
"#;

    let (cleaned, rep) =
        clean_pcb_doc_layers_source(board, &PcbCleanOptions::default()).expect("clean pcb");
    assert_eq!(rep.layer_user_names_reset, 2);
    assert_eq!(rep.footprint_graphics_removed, 2);
    assert_eq!(rep.board_graphics_removed, 1);
    assert_eq!(rep.reference_fields_hidden, 1);
    assert_eq!(rep.value_fields_hidden, 1);

    let view = PcbView::parse(&cleaned, PcbLimits::default()).expect("cleaned pcb parses");
    assert!(
        view.layers()
            .filter_map(Result::ok)
            .any(|l| l.name == "F.CrtYd" && l.user_name.as_deref() == Some("F.Courtyard")),
        "F.CrtYd layer user_name must remain protected"
    );
    assert!(
        view.footprint_graphics()
            .filter_map(Result::ok)
            .any(|g| g.graphic.layer.as_deref() == Some("F.CrtYd")),
        "F.CrtYd graphics must remain protected"
    );
    assert!(
        !view
            .footprint_graphics()
            .filter_map(Result::ok)
            .any(|g| g.graphic.layer.as_deref() == Some("F.Fab")),
        "F.Fab footprint graphics must be removed"
    );
    let props: Vec<_> = view.footprint_properties().filter_map(Result::ok).collect();
    assert_eq!(
        props.len(),
        2,
        "mandatory Reference/Value properties must NOT be deleted"
    );
    assert!(
        props.iter().all(|p| p.hidden),
        "Reference and Value on F.Fab must be hidden"
    );
}

const DIODE_MATRIX_PCB: &str = r##"(kicad_pcb
      (version 20240108) (generator pcbnew)
      (general (thickness 1.6))
      (layers
        (0 "F.Cu" signal) (31 "B.Cu" signal)
        (37 "F.SilkS" user) (36 "B.SilkS" user)
        (44 "Edge.Cuts" user))
      (gr_rect (start 0 0) (end 40 20) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
      (footprint "Diode_SMD:D_0603" (layer "F.Cu") (at 5 5)
        (property "Reference" "D1" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "1N4148" (at 0 1 0) (layer "F.Fab"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
      (footprint "LED_SMD:LED_0603" (layer "F.Cu") (at 12 5)
        (property "Reference" "LED1" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "LED_GREEN" (at 0 1 0) (layer "F.Fab"))
        (pad "A" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "K" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
      (footprint "Diode_SMD:D_SOD-123" (layer "F.Cu") (at 19 5)
        (property "Reference" "D2" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "BAT54" (at 0 1 0) (layer "F.Fab"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
      (footprint "Diode_SMD:D_SOD-123" (layer "F.Cu") (at 26 5)
        (property "Reference" "D3" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "BZX84C5V1" (at 0 1 0) (layer "F.Fab"))
        (property "DIODE_TYPE" "zener" (at 0 1 0) (layer "F.Fab"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
      (footprint "Diode_SMD:D_SMA" (layer "F.Cu") (at 33 5)
        (property "Reference" "D4" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "SMAJ5.0A" (at 0 1 0) (layer "F.Fab"))
        (property "CATHODE_PAD" "1" (at 0 1 0) (layer "F.Fab"))
        (property "DIODE_COLOR" "#FF00AA" (at 0 1 0) (layer "F.Fab"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
      (footprint "Diode_SMD:D_0603" (layer "F.Cu") (at 5 12)
        (property "Reference" "D5" (at 0 0 0) (layer "F.SilkS"))
        (property "CATHODE_PAD" "none" (at 0 1 0) (layer "F.Fab"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
      (footprint "Diode_SMD:D_0603" (layer "F.Cu") (at 12 12)
        (attr smd dnp)
        (property "Reference" "D6" (at 0 0 0) (layer "F.SilkS"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
      (footprint "Resistor_SMD:R_0603" (layer "F.Cu") (at 19 12)
        (property "Reference" "R1" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "LED_CURRENT_LIMIT" (at 0 1 0) (layer "F.Fab"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu")))
      (footprint "TestPoint:TP_2Pin" (layer "F.Cu") (at 26 12)
        (property "Reference" "J1" (at 0 0 0) (layer "F.SilkS"))
        (property "Description" "Enabled drilled header" (at 0 1 0) (layer "F.Fab"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu"))))"##;

#[test]
fn diodes_virtual_layer_detection_and_palette_parity() {
    use kicad_monkey_fab::{DiodeOptions, DiodeType, LayerSide, resolve_diodes};

    let fab = KiCadFab::from_pcb_source(DIODE_MATRIX_PCB, "diode_matrix").expect("parse");
    let resolved = resolve_diodes(fab.view(), LayerSide::Top, &DiodeOptions::default());
    let refs: Vec<&str> = resolved.iter().map(|r| r.designator.as_str()).collect();
    assert_eq!(refs, vec!["D1", "LED1", "D2", "D3", "D4"]);

    let expected = [
        (DiodeType::Normal, "#E67E22"),
        (DiodeType::Led, "#16A34A"),
        (DiodeType::Schottky, "#007C83"),
        (DiodeType::Zener, "#C16B00"),
        (DiodeType::Tvs, "#FF00AA"),
    ];
    for (res, (ty, fill)) in resolved.iter().zip(expected) {
        assert_eq!((res.diode_type, res.fill_color.as_str()), (ty, fill));
    }
    assert_eq!(resolved[1].cathode_pins, vec!["K"]);
    assert_eq!(resolved[4].cathode_pins, vec!["1"]);
    assert_eq!(resolved[4].anode_pins, vec!["2"]);
}

#[test]
fn diodes_virtual_layer_glyph_geometry_parity() {
    use kicad_monkey_fab::{DiodeOptions, DiodeStrokeKind, LayerSide, build_diode_glyphs};

    let fab = KiCadFab::from_pcb_source(DIODE_MATRIX_PCB, "diode_matrix").expect("parse");
    let glyphs = build_diode_glyphs(fab.view(), LayerSide::Top, &DiodeOptions::default());
    assert_eq!(glyphs.len(), 5);
    let bar_counts: Vec<usize> = glyphs
        .iter()
        .map(|g| {
            g.strokes
                .iter()
                .filter(|s| s.kind == DiodeStrokeKind::Bar)
                .count()
        })
        .collect();
    assert_eq!(bar_counts, vec![1, 1, 5, 3, 3]);
    let led_rays = glyphs[1]
        .strokes
        .iter()
        .filter(|s| s.kind == DiodeStrokeKind::LedRay)
        .count();
    assert_eq!(led_rays, 10);
    assert!(glyphs[4].triangle[2].x < glyphs[4].triangle[0].x);

    let layer = fab.virtual_layer("DIODES_TOP").expect("DIODES_TOP");
    assert_eq!(layer.areas.len(), 5);
    assert!(layer.strokes.len() >= 20);
}

#[test]
fn gerber_mask_polarity_and_dot_stroke_disk_lowering_parity() {
    use kicad_monkey_fab::{AreaShape, GerberOptions, LayerRole};

    let pcb = r#"(kicad_pcb (version 20240108) (generator pcbnew)
      (general (thickness 1.6))
      (layers
        (0 "F.Cu" signal) (31 "B.Cu" signal)
        (37 "F.SilkS" user) (39 "F.Mask" user) (38 "B.Mask" user) (44 "Edge.Cuts" user))
      (gr_rect (start 0 0) (end 20 15) (stroke (width 0.1)) (fill none) (layer "Edge.Cuts"))
      (segment (start 5 5) (end 5 5.00003) (width 0.2) (layer "F.Cu") (uuid "dot-seg"))
      (segment (start 5 5) (end 10 5) (width 0.2) (layer "F.Cu") (uuid "real-seg"))
      (gr_line (start 2 2) (end 2 2) (stroke (width 0.15)) (layer "F.SilkS") (uuid "dot-silk"))
      (footprint "R_0603" (layer "F.Cu") (at 12 8)
        (property "Reference" "R1" (at 0 -2) (layer "F.SilkS"))
        (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask"))
        (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask"))))"#;

    let fab = KiCadFab::from_pcb_source(pcb, "hygiene").expect("parse");
    let view = fab.view();

    for mask in view
        .layers
        .iter()
        .filter(|l| l.role == LayerRole::SolderMask)
    {
        assert!(
            mask.positive,
            "solder_mask FabLayer must be positive opening film"
        );
    }

    let top = view.layers_items.get("TOP").expect("TOP");
    assert!(
        top.areas
            .iter()
            .any(|a| matches!(a.shape, AreaShape::Disk { radius: 100_000 })
                && a.source.as_deref() == Some("dot-seg")),
        "30 nm copper segment should lower to 100_000 nm radius disk area"
    );
    assert!(
        top.strokes
            .iter()
            .all(|s| s.source.as_deref() != Some("dot-seg")),
        "dot segment must not remain as a FabStroke"
    );

    let silk = view.layers_items.get("TOPOVERLAY").expect("TOPOVERLAY");
    assert!(
        silk.areas
            .iter()
            .any(|a| matches!(a.shape, AreaShape::Disk { radius: 75_000 })
                && a.source.as_deref() == Some("dot-silk")),
        "0 nm silkscreen line should lower to 75_000 nm radius disk area"
    );

    let gerbers = fab.to_gerbers(&GerberOptions::default());
    let gts = gerbers
        .iter()
        .find(|f| f.name.ends_with(".GTS"))
        .expect("GTS");
    let gts_text = std::str::from_utf8(&gts.data).expect("utf-8 GTS");
    assert!(
        gts_text.contains("%TF.FilePolarity,Negative*%"),
        "GTS must preserve Gerber X2 %TF.FilePolarity,Negative*%"
    );

    // Rust IPC-2581 must emit lowered dot disks (<Circle diameter="0.2000"/>) rather than dropping them
    let ipc_xml = fab.to_ipc2581();
    assert!(
        ipc_xml.contains("<Circle diameter=\"0.2000\"/>"),
        "IPC-2581 must preserve lowered dot disk areas"
    );
}
