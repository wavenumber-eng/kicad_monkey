//! KiCad 10 (`20260206`) and KiCad 11 (`20261031`) Rust PCB & footprint authoring tests.

#[path = "support/source_authoring/fixtures.rs"]
mod fixtures;

use kicad_monkey_core::*;
use std::path::PathBuf;
use std::process::Command;

fn compact_ws(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" )", ")")
}

fn v10_four_layer_stack() -> Vec<AuthoredLayer> {
    let mut layers = fixtures::layers();
    layers.extend([
        AuthoredLayer {
            ordinal: 4,
            name: "In1.Cu".into(),
            kind: "signal".into(),
            user_name: None,
        },
        AuthoredLayer {
            ordinal: 6,
            name: "In2.Cu".into(),
            kind: "signal".into(),
            user_name: None,
        },
        AuthoredLayer {
            ordinal: 35,
            name: "F.Fab".into(),
            kind: "user".into(),
            user_name: None,
        },
        AuthoredLayer {
            ordinal: 33,
            name: "B.Fab".into(),
            kind: "user".into(),
            user_name: None,
        },
    ]);
    layers
}

fn rect_points(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<AuthoredPoint> {
    vec![
        AuthoredPoint { x_mm: x0, y_mm: y0 },
        AuthoredPoint { x_mm: x1, y_mm: y0 },
        AuthoredPoint { x_mm: x1, y_mm: y1 },
        AuthoredPoint { x_mm: x0, y_mm: y1 },
    ]
}

fn rounded_rect(x0: f64, y0: f64, x1: f64, y1: f64, radius_mm: f64, uuid: &str) -> AuthoredGraphic {
    AuthoredGraphic {
        geometry: AuthoredGraphicGeometry::RoundedRect {
            start: AuthoredPoint { x_mm: x0, y_mm: y0 },
            end: AuthoredPoint { x_mm: x1, y_mm: y1 },
            radius_mm,
        },
        layer: "F.SilkS".into(),
        net: None,
        locked: false,
        stroke_width_mm: 0.15,
        stroke_kind: "solid".into(),
        fill: None,
        start_ending: None,
        end_ending: None,
        uuid: uuid.into(),
        custom_properties: Default::default(),
    }
}

fn simple_via(
    kind: AuthoredViaKind,
    at: (f64, f64),
    layers: (&str, &str),
    net_code: i64,
    uuid: &str,
) -> AuthoredVia {
    AuthoredVia {
        kind,
        at: AuthoredPoint {
            x_mm: at.0,
            y_mm: at.1,
        },
        size_mm: 0.5,
        drill_mm: 0.25,
        start_layer: layers.0.into(),
        end_layer: layers.1.into(),
        free: false,
        net_code,
        uuid: uuid.into(),
        padstack: None,
        backdrill: None,
        tenting: None,
        covering: None,
        plugging: None,
        capping: None,
        filling: None,
        zone_layer_connections: Vec::new(),
        remove_unused_layers: None,
        keep_end_layers: None,
        start_end_only: None,
        custom_properties: Default::default(),
    }
}

fn v10_zone() -> AuthoredZone {
    AuthoredZone {
        net: AuthoredNetRef {
            code: 1,
            name: "GND".into(),
        },
        layers: vec!["F.Cu".into()],
        locked: false,
        uuid: "00000000-0000-4000-8000-000000009009".into(),
        name: Some("GND_POUR".into()),
        hatch: AuthoredZoneHatch::Edge,
        hatch_pitch_mm: 0.5,
        priority: 0,
        pad_connection: AuthoredZonePadConnection::ThermalRelief,
        connect_pads_clearance_mm: 0.2,
        min_thickness_mm: 0.2,
        filled_areas_thickness: Some(false),
        fill: Some(AuthoredZoneFill {
            enabled: true,
            hatch: None,
            thermal_gap_mm: 0.25,
            thermal_bridge_width_mm: 0.25,
            island_removal_mode: Some(2),
            island_area_min_mm2: Some(1.0),
        }),
        outlines: vec![AuthoredZonePolygon {
            points: rect_points(2.0, 2.0, 18.0, 18.0),
            arc_mids: Vec::new(),
        }],
        filled_polygons: vec![AuthoredZoneFilledPolygon {
            layer: "F.Cu".into(),
            island: true,
            points: rect_points(3.0, 3.0, 6.0, 6.0),
        }],
        custom_properties: Default::default(),
    }
}

fn v10_rule_area() -> AuthoredRuleArea {
    AuthoredRuleArea {
        layers: vec!["F.Cu".into()],
        locked: false,
        uuid: "00000000-0000-4000-8000-000000009010".into(),
        name: Some("KEEPOUT_V10".into()),
        hatch: AuthoredZoneHatch::Edge,
        hatch_pitch_mm: 0.5,
        keepout: AuthoredKeepout {
            tracks: AuthoredRestriction::NotAllowed,
            vias: AuthoredRestriction::NotAllowed,
            pads: AuthoredRestriction::Allowed,
            copperpour: AuthoredRestriction::NotAllowed,
            footprints: AuthoredRestriction::Allowed,
        },
        placement: None,
        outlines: vec![AuthoredZonePolygon {
            points: rect_points(20.0, 20.0, 25.0, 25.0),
            arc_mids: Vec::new(),
        }],
        custom_properties: Default::default(),
    }
}

fn add_v10_footprint_extras(footprint: &mut AuthoredFootprint) {
    footprint.attributes.extend([
        "allow_missing_courtyard".into(),
        "allow_soldermask_bridges".into(),
    ]);
    footprint.pads.push(AuthoredPad {
        number: "NC".into(),
        kind: AuthoredPadKind::Smd,
        shape: AuthoredPadShape::Rect,
        at: AuthoredPoint {
            x_mm: 3.0,
            y_mm: 0.0,
        },
        angle_degrees: 0.0,
        size_x_mm: 0.8,
        size_y_mm: 0.8,
        pin_function: None,
        pin_type: None,
        die_length_mm: None,
        drill: None,
        layers: vec!["F.Cu".into(), "F.Mask".into(), "F.Paste".into()],
        net: None,
        uuid: "00000000-0000-4000-8000-000000009001".into(),
        solder_mask_margin_mm: None,
        solder_paste_margin_mm: None,
        solder_paste_margin_ratio: None,
        clearance_mm: None,
        thermal_bridge_width_mm: None,
        thermal_bridge_angle_degrees: None,
        thermal_gap_mm: None,
        zone_connect: None,
        zone_layer_connections: Vec::new(),
        remove_unused_layers: None,
        keep_end_layers: None,
        padstack: None,
        custom_properties: Default::default(),
    });
    footprint.graphics.push(rounded_rect(
        -2.0,
        -1.5,
        2.0,
        1.5,
        0.25,
        "00000000-0000-4000-8000-000000009002",
    ));
}

fn add_v10_vias(board: &mut AuthoredPcb) {
    let mut blind = simple_via(
        AuthoredViaKind::Blind,
        (14.0, 14.0),
        ("F.Cu", "In1.Cu"),
        1,
        "00000000-0000-4000-8000-000000009004",
    );
    blind.tenting = Some(AuthoredFrontBackPolicy {
        front: Some(true),
        back: None,
    });
    blind.covering = Some(AuthoredFrontBackPolicy {
        front: None,
        back: Some(false),
    });
    blind.capping = Some(true);
    blind.filling = Some(false);
    let buried = simple_via(
        AuthoredViaKind::Buried,
        (16.0, 14.0),
        ("In1.Cu", "In2.Cu"),
        0,
        "00000000-0000-4000-8000-000000009005",
    );
    board.vias.extend([blind, buried]);
}

fn add_v10_artwork(board: &mut AuthoredPcb) {
    board.graphics.push(rounded_rect(
        4.0,
        4.0,
        12.0,
        10.0,
        0.75,
        "00000000-0000-4000-8000-000000009003",
    ));
    board.texts.push(AuthoredBoardText {
        text: "ITALIC_V10".into(),
        at: AuthoredPoint {
            x_mm: 20.0,
            y_mm: 6.0,
        },
        angle_degrees: 0.0,
        layer: "F.SilkS".into(),
        knockout: false,
        locked: false,
        uuid: "00000000-0000-4000-8000-000000009006".into(),
        effects: AuthoredTextEffects {
            italic: true,
            ..AuthoredTextEffects::default()
        },
        render_cache: None,
        custom_properties: Default::default(),
    });
    board.barcodes.extend([
        AuthoredBarcode {
            at: AuthoredPoint {
                x_mm: 30.0,
                y_mm: 10.0,
            },
            angle_degrees: 0.0,
            layer: "F.SilkS".into(),
            width_mm: 10.0,
            height_mm: 10.0,
            text: "ZERO-MARGIN".into(),
            text_height_mm: 1.0,
            kind: AuthoredBarcodeKind::Qr,
            ecc_level: None,
            locked: false,
            show_text: false,
            knockout: true,
            margins_mm: AuthoredPoint {
                x_mm: 0.0,
                y_mm: 0.0,
            },
            uuid: "00000000-0000-4000-8000-000000009007".into(),
            custom_properties: Default::default(),
        },
        AuthoredBarcode {
            at: AuthoredPoint {
                x_mm: 45.0,
                y_mm: 10.0,
            },
            angle_degrees: 0.0,
            layer: "F.SilkS".into(),
            width_mm: 10.0,
            height_mm: 10.0,
            text: "NONZERO-MARGIN".into(),
            text_height_mm: 1.0,
            kind: AuthoredBarcodeKind::Qr,
            ecc_level: None,
            locked: false,
            show_text: false,
            knockout: false,
            margins_mm: AuthoredPoint {
                x_mm: 0.2,
                y_mm: 0.3,
            },
            uuid: "00000000-0000-4000-8000-000000009008".into(),
            custom_properties: Default::default(),
        },
    ]);
}

fn v10_four_layer_board() -> AuthoredPcb {
    let mut board = fixtures::authored_board();
    board.version = KICAD_SOURCE_VERSION_2026_02_06;
    board.layers = v10_four_layer_stack();
    board.setup = AuthoredSetup {
        covering_declaration: Some(AuthoredFrontBackPolicy {
            front: Some(true),
            back: Some(false),
        }),
        plugging_declaration: Some(AuthoredFrontBackPolicy {
            front: Some(false),
            back: Some(true),
        }),
        capping: Some(true),
        filling: Some(false),
        ..board.setup
    };
    add_v10_footprint_extras(&mut board.footprints[0].footprint);
    add_v10_vias(&mut board);
    add_v10_artwork(&mut board);
    board.zones.push(v10_zone());
    board.rule_areas.push(v10_rule_area());
    board
}

fn assert_v10_text_invariants(source: &str) {
    let text = compact_ws(source);
    for required in [
        "(version 20260206)",
        "(net \"GND\")",
        "(net \"\")",
        "(island yes)",
        "(via blind",
        "(via buried",
        "(tenting (front yes) (back none))",
        "(covering (front none) (back no))",
        "(tenting (front yes) (back no))",
        "(covering (front yes) (back no))",
        "(plugging (front no) (back yes))",
        "(capping yes)",
        "(filling no)",
        "(radius 0.75)",
        "(radius 0.25)",
        "(italic yes)",
        "(margins 0.2 0.3)",
    ] {
        assert!(text.contains(required), "missing v10 token: {required}");
    }
    for forbidden in [
        "(net 0 \"\")",
        "(net 1 \"GND\")",
        "(net_name ",
        "(filled_areas_thickness no)",
        "(margins 0 0)",
    ] {
        assert!(!text.contains(forbidden), "forbidden v9 token: {forbidden}");
    }
}

fn assert_v10_vias_and_pads(view: &PcbView<'_>) {
    let vias: Vec<_> = view.vias().collect::<Result<Vec<_>, _>>().expect("vias");
    let blind = vias
        .iter()
        .find(|via| via.uuid.as_deref() == Some("00000000-0000-4000-8000-000000009004"))
        .expect("blind via");
    assert_eq!(blind.via_type.as_deref(), Some("blind"));
    assert_eq!(blind.net.name.as_deref(), Some("GND"));
    assert_eq!(blind.tenting.as_ref().and_then(|t| t.front), Some(true));
    assert_eq!(blind.tenting.as_ref().and_then(|t| t.back), None);
    assert_eq!(blind.covering.as_ref().and_then(|c| c.front), None);
    assert_eq!(blind.covering.as_ref().and_then(|c| c.back), Some(false));
    assert_eq!(blind.capping, Some(true));
    assert_eq!(blind.filling, Some(false));

    let buried = vias
        .iter()
        .find(|via| via.uuid.as_deref() == Some("00000000-0000-4000-8000-000000009005"))
        .expect("buried via");
    assert_eq!(buried.via_type.as_deref(), Some("buried"));
    assert_eq!(buried.net.name.as_deref(), Some(""));

    let pads: Vec<_> = view.pads().collect::<Result<Vec<_>, _>>().expect("pads");
    let nc_pad = pads.iter().find(|pad| pad.number == "NC").expect("nc pad");
    assert!(nc_pad.net.name.is_none());
    assert!(nc_pad.net.ordinal.is_none());
}

fn assert_v10_graphics_and_zones(view: &PcbView<'_>) {
    let graphics: Vec<_> = view
        .graphics()
        .collect::<Result<Vec<_>, _>>()
        .expect("graphics");
    let rounded = graphics
        .iter()
        .find(|item| item.uuid.as_deref() == Some("00000000-0000-4000-8000-000000009003"))
        .expect("rounded rect");
    assert_eq!(rounded.kind, PcbGraphicKind::Rect);

    let zones: Vec<_> = view.zones().collect::<Result<Vec<_>, _>>().expect("zones");
    let pour = zones
        .iter()
        .find(|zone| zone.name.as_deref() == Some("GND_POUR"))
        .expect("copper pour");
    assert_eq!(pour.net.name.as_deref(), Some("GND"));
    assert_eq!(pour.filled_polygons.len(), 1);
    assert!(pour.filled_polygons[0].island);

    let keepout = zones
        .iter()
        .find(|zone| zone.name.as_deref() == Some("KEEPOUT_V10"))
        .expect("keepout");
    assert!(keepout.keepout.is_some());
    assert_eq!(keepout.net.name, None);
}

#[test]
fn v10_board_emits_netcode_free_grammar_and_round_trips_through_pcb_reader() {
    let doc = v10_four_layer_board()
        .to_document(PcbAuthoringLimits::default())
        .expect("v10 board emits and parses");
    assert_v10_text_invariants(doc.source());

    let view = doc.view().expect("v10 view");
    assert_eq!(
        view.metadata().expect("metadata").version,
        KICAD_SOURCE_VERSION_2026_02_06
    );
    assert_v10_vias_and_pads(&view);
    assert_v10_graphics_and_zones(&view);
}

#[test]
fn v10_standalone_footprint_emits_and_round_trips() {
    let mut fp = fixtures::authored_board().footprints.remove(0).footprint;
    fp.attributes.extend([
        "allow_missing_courtyard".into(),
        "allow_soldermask_bridges".into(),
    ]);
    fp.graphics.push(rounded_rect(
        -1.0,
        -1.0,
        1.0,
        1.0,
        0.2,
        "00000000-0000-4000-8000-000000009101",
    ));
    fp.name = "R_Test".into();
    for pad in &mut fp.pads {
        pad.net = None;
        pad.pin_function = None;
        pad.pin_type = None;
    }
    let mut standalone = AuthoredStandaloneFootprint::with_version(
        fp.name.clone(),
        "F.Cu",
        KICAD_SOURCE_VERSION_2026_02_06,
    );
    standalone.footprint = fp;
    let doc = standalone
        .to_document(PcbAuthoringLimits::default())
        .expect("v10 standalone footprint");
    assert!(doc.source().contains("(version 20260206)"));
    assert!(doc.source().contains("(radius 0.2)"));
    assert!(doc.source().contains("allow_missing_courtyard"));
    assert!(doc.source().contains("allow_soldermask_bridges"));

    let view = doc.view().expect("standalone view");
    let metadata = view.metadata().expect("metadata");
    assert!(
        metadata
            .attributes
            .iter()
            .any(|attr| attr == "allow_missing_courtyard")
    );
}

#[test]
fn v10_only_features_are_rejected_on_v9_target() {
    let limits = PcbAuthoringLimits::default();

    let mut setup_board = AuthoredPcb::with_version(KICAD_SOURCE_VERSION_2024_12_29);
    setup_board.layers = fixtures::layers();
    setup_board.setup.capping = Some(true);
    assert!(setup_board.canonical_text(limits).is_err());

    let mut rect_board = fixtures::authored_board();
    rect_board.graphics.push(rounded_rect(
        0.0,
        0.0,
        4.0,
        4.0,
        0.5,
        "00000000-0000-4000-8000-000000009201",
    ));
    assert!(rect_board.canonical_text(limits).is_err());

    let mut attr_board = fixtures::authored_board();
    attr_board.footprints[0]
        .footprint
        .attributes
        .push("allow_missing_courtyard".into());
    assert!(attr_board.canonical_text(limits).is_err());

    let mut bad_blind = v10_four_layer_board();
    bad_blind.vias.push(simple_via(
        AuthoredViaKind::Blind,
        (18.0, 14.0),
        ("In1.Cu", "In2.Cu"),
        0,
        "00000000-0000-4000-8000-000000009202",
    ));
    assert!(bad_blind.canonical_text(limits).is_err());

    let mut bad_buried = v10_four_layer_board();
    bad_buried.vias.push(simple_via(
        AuthoredViaKind::Buried,
        (18.0, 16.0),
        ("F.Cu", "In1.Cu"),
        0,
        "00000000-0000-4000-8000-000000009203",
    ));
    assert!(bad_buried.canonical_text(limits).is_err());
}

#[test]
fn v10_fragment_writers_respect_target_version() {
    let limits = PcbAuthoringLimits::default();
    let layers = v10_four_layer_stack();
    let text = AuthoredBoardText {
        text: "FRAG".into(),
        at: AuthoredPoint {
            x_mm: 1.0,
            y_mm: 2.0,
        },
        angle_degrees: 0.0,
        layer: "F.SilkS".into(),
        knockout: false,
        locked: false,
        uuid: "00000000-0000-4000-8000-000000009301".into(),
        effects: AuthoredTextEffects {
            italic: true,
            ..AuthoredTextEffects::default()
        },
        render_cache: None,
        custom_properties: Default::default(),
    };
    let v9_text = text
        .canonical_text_for_version(KICAD_SOURCE_VERSION_2024_12_29, &layers, limits)
        .expect("v9 text");
    let v10_text = text
        .canonical_text_for_version(KICAD_SOURCE_VERSION_2026_02_06, &layers, limits)
        .expect("v10 text");
    assert!(v9_text.contains("italic") && !v9_text.contains("(italic yes)"));
    assert!(v10_text.contains("(italic yes)"));

    let nets = vec![AuthoredNet {
        code: 1,
        name: "GND".into(),
    }];
    let zone = v10_zone();
    let v9_zone = zone
        .canonical_text_for_version(KICAD_SOURCE_VERSION_2024_12_29, &layers, &nets, limits)
        .expect("v9 zone");
    let v10_zone_text = zone
        .canonical_text_for_version(KICAD_SOURCE_VERSION_2026_02_06, &layers, &nets, limits)
        .expect("v10 zone");
    assert!(v9_zone.contains("(net 1)"));
    assert!(v9_zone.contains("(net_name \"GND\")"));
    assert!(v9_zone.contains("(island)"));
    assert!(v10_zone_text.contains("(net \"GND\")"));
    assert!(!v10_zone_text.contains("(net_name "));
    assert!(v10_zone_text.contains("(island yes)"));

    let mut occurrence: AuthoredFootprintOccurrence = v10_four_layer_board().footprints.remove(0);
    for pad in &mut occurrence.footprint.pads {
        pad.net = None;
        pad.pin_function = None;
        pad.pin_type = None;
    }
    let v10_fp = occurrence
        .canonical_text_for_version(KICAD_SOURCE_VERSION_2026_02_06, limits)
        .expect("v10 footprint occurrence");
    assert!(v10_fp.contains("(radius 0.25)"));
    assert!(v10_fp.contains("allow_missing_courtyard"));
    assert!(
        occurrence
            .canonical_text_for_version(KICAD_SOURCE_VERSION_2024_12_29, limits)
            .is_err()
    );
}

#[test]
fn v10_board_and_footprint_qualify_with_live_kicad_10_cli() {
    let cli = PathBuf::from(r"C:\Program Files\KiCad\10.0\bin\kicad-cli.exe");
    if !cli.exists() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("km_v10_qual_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");

    let text = v10_four_layer_board()
        .canonical_text(PcbAuthoringLimits::default())
        .expect("v10 canonical text");
    let pcb_path = dir.join("authored_v10.kicad_pcb");
    std::fs::write(&pcb_path, &text).expect("write v10 pcb");

    let svg_path = dir.join("authored_v10.svg");
    let svg_out = Command::new(&cli)
        .args([
            "pcb",
            "export",
            "svg",
            "--layers",
            "F.Cu,B.Cu,F.SilkS,Edge.Cuts",
            "--output",
        ])
        .arg(&svg_path)
        .arg(&pcb_path)
        .output()
        .expect("run kicad-cli 10 pcb export svg");
    assert!(
        svg_out.status.success(),
        "kicad-cli 10 svg failed: {}",
        String::from_utf8_lossy(&svg_out.stderr)
    );
    assert!(
        std::fs::read_to_string(&svg_path)
            .expect("read svg")
            .contains("<svg")
    );

    let drc_path = dir.join("drc.json");
    let drc_out = Command::new(&cli)
        .args(["pcb", "drc", "--format", "json", "--output"])
        .arg(&drc_path)
        .arg(&pcb_path)
        .output()
        .expect("run kicad-cli 10 pcb drc");
    assert!(
        drc_out.status.success(),
        "kicad-cli 10 drc failed: {}",
        String::from_utf8_lossy(&drc_out.stderr)
    );
    assert!(
        std::fs::read_to_string(&drc_path)
            .expect("read drc")
            .contains("\"kicad_version\"")
    );

    let mut fp = v10_four_layer_board().footprints.remove(0).footprint;
    fp.name = "R_Test".into();
    for pad in &mut fp.pads {
        pad.net = None;
        pad.pin_function = None;
        pad.pin_type = None;
    }
    let mut standalone = AuthoredStandaloneFootprint::with_version(
        fp.name.clone(),
        "F.Cu",
        KICAD_SOURCE_VERSION_2026_02_06,
    );
    standalone.footprint = fp;
    let fp_dir = dir.join("v10_test.pretty");
    let fp_svg_dir = dir.join("fp_svg");
    std::fs::create_dir_all(&fp_dir).expect("fp dir");
    std::fs::create_dir_all(&fp_svg_dir).expect("fp svg dir");
    std::fs::write(
        fp_dir.join("R_Test.kicad_mod"),
        standalone
            .canonical_text(PcbAuthoringLimits::default())
            .expect("v10 standalone fp"),
    )
    .expect("write fp");
    let fp_out = Command::new(&cli)
        .args(["fp", "export", "svg", "--output"])
        .arg(&fp_svg_dir)
        .arg(&fp_dir)
        .output()
        .expect("run kicad-cli 10 fp export svg");
    assert!(
        fp_out.status.success(),
        "kicad-cli 10 fp export svg failed: {}",
        String::from_utf8_lossy(&fp_out.stderr)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn v10_tenting_declaration_overrides_legacy_booleans_without_mixing() {
    let mut board = AuthoredPcb::with_version(KICAD_SOURCE_VERSION_2026_02_06);
    board.layers = fixtures::layers();
    board.setup.tenting_front = true;
    board.setup.tenting_back = false;
    board.setup.tenting_declaration = Some(AuthoredFrontBackPolicy {
        front: None,
        back: Some(true),
    });
    let text = compact_ws(
        &board
            .canonical_text(PcbAuthoringLimits::default())
            .expect("v10"),
    );
    assert!(
        text.contains("(tenting (front no) (back yes))"),
        "explicit tenting_declaration must not inherit legacy tenting_front=true: {text}"
    );
}
