//! KiCad 11 (`20261031`) semantics and shapes authoring tests (S3):
//! affine footprint transforms, library-frame footprint rule areas, ellipses,
//! line endings, extruded 3D bodies, V2 embedded-file checksums, and live 10.99 CLI oracle.

#[path = "support/source_authoring/fixtures.rs"]
mod fixtures;

use kicad_monkey_core::line_ending::{LineEnding, LineEndingStyle};
use kicad_monkey_core::*;
use std::path::PathBuf;
use std::process::Command;

fn compact_ws(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" )", ")")
}

fn pt(x_mm: f64, y_mm: f64) -> AuthoredPoint {
    AuthoredPoint { x_mm, y_mm }
}

fn v11_graphic(
    geometry: AuthoredGraphicGeometry,
    fill: Option<&str>,
    start_ending: Option<LineEnding>,
    end_ending: Option<LineEnding>,
    uuid: &str,
) -> AuthoredGraphic {
    AuthoredGraphic {
        geometry,
        layer: "F.SilkS".into(),
        net: None,
        locked: false,
        stroke_width_mm: 0.2,
        stroke_kind: "solid".into(),
        fill: fill.map(str::to_owned),
        start_ending,
        end_ending,
        uuid: uuid.into(),
        custom_properties: Default::default(),
    }
}

fn v11_local_rule_area() -> AuthoredRuleArea {
    AuthoredRuleArea {
        layers: vec!["F.Cu".into()],
        locked: false,
        uuid: "00000000-0000-4000-8000-000000011050".into(),
        name: Some("FP_LOCAL_KEEPOUT".into()),
        hatch: AuthoredZoneHatch::Edge,
        hatch_pitch_mm: 0.5,
        keepout: AuthoredKeepout {
            tracks: AuthoredRestriction::NotAllowed,
            vias: AuthoredRestriction::Allowed,
            pads: AuthoredRestriction::Allowed,
            copperpour: AuthoredRestriction::NotAllowed,
            footprints: AuthoredRestriction::Allowed,
        },
        placement: None,
        outlines: vec![AuthoredZonePolygon {
            points: vec![pt(-2.0, -1.0), pt(2.0, -1.0), pt(2.0, 1.0), pt(-2.0, 1.0)],
            arc_mids: Vec::new(),
        }],
        custom_properties: Default::default(),
    }
}

fn v11_extruded_models() -> Vec<AuthoredExtrudedModel> {
    vec![
        AuthoredExtrudedModel {
            uuid: "00000000-0000-4000-8000-000000011060".into(),
            hidden: false,
            overall_height_mm: 2.5,
            body_pcb_gap_mm: 0.15,
            layer: AuthoredExtrudedLayer::Auto,
            material: AuthoredExtrudedMaterial::Plastic,
            color: Some([0.2, 0.3, 0.4, 1.0]),
            offset_mm: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotate_degrees: [0.0, 0.0, 0.0],
        },
        AuthoredExtrudedModel {
            uuid: "00000000-0000-4000-8000-000000011061".into(),
            hidden: true,
            overall_height_mm: 1.2,
            body_pcb_gap_mm: 0.0,
            layer: AuthoredExtrudedLayer::PadBbox,
            material: AuthoredExtrudedMaterial::Metal,
            color: None,
            offset_mm: [0.1, -0.1, 0.0],
            scale: [1.0, 1.0, 1.0],
            rotate_degrees: [0.0, 0.0, 90.0],
        },
    ]
}

fn add_v11_board_shapes(board: &mut AuthoredPcb) {
    let arrow = LineEnding {
        style: LineEndingStyle::Arrow,
        length_mm: Some(2.0),
        width_mm: Some(1.4),
        stroke_width_mm: None,
        stroke_kind: None,
    };
    let open_arrow = LineEnding {
        style: LineEndingStyle::ArrowOpen,
        length_mm: Some(1.8),
        width_mm: Some(1.2),
        stroke_width_mm: Some(0.25),
        stroke_kind: Some("solid".into()),
    };
    let circle = LineEnding {
        style: LineEndingStyle::Circle,
        length_mm: None,
        width_mm: None,
        stroke_width_mm: None,
        stroke_kind: None,
    };
    board.graphics.extend([
        v11_graphic(
            AuthoredGraphicGeometry::Ellipse {
                center: pt(15.0, 15.0),
                major_radius_mm: 4.5,
                minor_radius_mm: 2.0,
                rotation_angle_degrees: 25.0,
            },
            Some("solid"),
            None,
            None,
            "00000000-0000-4000-8000-000000011001",
        ),
        v11_graphic(
            AuthoredGraphicGeometry::EllipseArc {
                center: pt(28.0, 15.0),
                major_radius_mm: 5.0,
                minor_radius_mm: 2.5,
                rotation_angle_degrees: 15.0,
                start_angle_degrees: 0.0,
                end_angle_degrees: 135.0,
            },
            None,
            Some(circle.clone()),
            Some(arrow.clone()),
            "00000000-0000-4000-8000-000000011002",
        ),
        v11_graphic(
            AuthoredGraphicGeometry::Line {
                start: pt(10.0, 25.0),
                end: pt(25.0, 25.0),
            },
            None,
            Some(LineEnding {
                style: LineEndingStyle::Square,
                length_mm: Some(1.2),
                width_mm: Some(1.2),
                stroke_width_mm: None,
                stroke_kind: None,
            }),
            Some(open_arrow),
            "00000000-0000-4000-8000-000000011003",
        ),
        v11_graphic(
            AuthoredGraphicGeometry::Polygon {
                points: vec![
                    AuthoredPolygonPoint::Xy(pt(10.0, 32.0)),
                    AuthoredPolygonPoint::Xy(pt(16.0, 29.0)),
                    AuthoredPolygonPoint::Xy(pt(22.0, 32.0)),
                ],
            },
            Some("no"),
            Some(circle),
            Some(arrow),
            "00000000-0000-4000-8000-000000011004",
        ),
    ]);
}

fn v11_shapes_board() -> AuthoredPcb {
    let mut board = fixtures::authored_board();
    board.version = KICAD_SOURCE_VERSION_2026_10_31;
    let mut extruded = v11_extruded_models();
    board.footprints[1].footprint.extruded_models = vec![extruded.pop().expect("second model")];
    let occ = &mut board.footprints[0];
    occ.at = pt(40.0, 25.0);
    occ.angle_degrees = 30.0;
    occ.scale = Some([2.0, 1.25]);
    occ.footprint.rule_areas.push(v11_local_rule_area());
    occ.footprint.extruded_models = extruded;
    occ.footprint.graphics.push(v11_graphic(
        AuthoredGraphicGeometry::Ellipse {
            center: pt(0.0, 0.0),
            major_radius_mm: 1.5,
            minor_radius_mm: 0.75,
            rotation_angle_degrees: 0.0,
        },
        None,
        None,
        None,
        "00000000-0000-4000-8000-000000011010",
    ));
    occ.footprint.text_boxes.push(AuthoredTextBox {
        text: "ROTATED_V11".into(),
        geometry: AuthoredTextBoxGeometry::Rectangle {
            start: pt(-2.0, -1.0),
            end: pt(2.0, 1.0),
        },
        margins_mm: [0.1; 4],
        angle_degrees: 15.0,
        layer: "F.SilkS".into(),
        locked: false,
        border: true,
        knockout: false,
        stroke_width_mm: 0.12,
        stroke_kind: "solid".into(),
        effects: AuthoredTextEffects {
            bold: true,
            thickness_mm: Some(0.15),
            ..AuthoredTextEffects::default()
        },
        render_cache: None,
        uuid: "00000000-0000-4000-8000-000000011011".into(),
        custom_properties: Default::default(),
    });
    add_v11_board_shapes(&mut board);
    board
}

#[test]
fn v11_transform_and_footprint_rule_area_local_frame() {
    let v11_doc = v11_shapes_board()
        .to_document(PcbAuthoringLimits::default())
        .expect("v11 board");
    let v11_compact = compact_ws(v11_doc.source());
    assert!(v11_compact.contains("(version 20261031)"));
    assert!(v11_compact.contains("(transform (translate 40 25) (rotate 30) (scale 2 1.25))"));

    let view = v11_doc.view().expect("v11 view");
    let fp = view
        .footprints()
        .next()
        .expect("footprint")
        .expect("parsed footprint");
    assert_eq!(fp.at_x, Some(40.0));
    assert_eq!(fp.at_y, Some(25.0));
    assert_eq!(fp.angle, Some(30.0));
    assert_eq!(fp.scale_x, Some(2.0));
    assert_eq!(fp.scale_y, Some(1.25));

    let fp_zones: Vec<_> = view
        .footprint_zones()
        .collect::<Result<Vec<_>, _>>()
        .expect("fp zones");
    let keepout = fp_zones
        .iter()
        .find(|z| z.zone.name.as_deref() == Some("FP_LOCAL_KEEPOUT"))
        .expect("fp keepout");
    let first_pt = keepout.zone.polygons[0].points[0];
    assert!(
        (first_pt.x - (-2.0)).abs() < 1e-6 && (first_pt.y - (-1.0)).abs() < 1e-6,
        "v11 footprint rule area must stay in library-local coordinates, got {first_pt:?}"
    );

    // Contrast with v10: same local rule area transforms into board coordinates.
    let mut v10_board = fixtures::authored_board();
    v10_board.version = KICAD_SOURCE_VERSION_2026_02_06;
    v10_board.footprints[0].at = pt(40.0, 25.0);
    v10_board.footprints[0].angle_degrees = 0.0;
    v10_board.footprints[0]
        .footprint
        .rule_areas
        .push(v11_local_rule_area());
    let v10_doc = v10_board
        .to_document(PcbAuthoringLimits::default())
        .expect("v10 board");
    let v10_zones: Vec<_> = v10_doc
        .view()
        .expect("v10 view")
        .footprint_zones()
        .collect::<Result<Vec<_>, _>>()
        .expect("v10 fp zones");
    let v10_first = v10_zones[0].zone.polygons[0].points[0];
    assert!(
        (v10_first.x - 38.0).abs() < 1e-6 && (v10_first.y - 24.0).abs() < 1e-6,
        "v10 footprint rule area must be in board coordinates, got {v10_first:?}"
    );
}

fn assert_v11_v2_checksum(view: &PcbView<'_>, payload: &[u8]) {
    let embedded: Vec<_> = view
        .embedded_files()
        .collect::<Result<Vec<_>, _>>()
        .expect("embedded");
    let v11_file = embedded
        .iter()
        .find(|f| f.name == "notes.txt")
        .expect("notes.txt");
    assert_eq!(
        view.decode_embedded_file(v11_file).expect("decode"),
        Some(payload.to_vec())
    );

    let mut v10_board = fixtures::authored_board();
    v10_board.version = KICAD_SOURCE_VERSION_2026_02_06;
    v10_board.embedded_files = vec![AuthoredEmbeddedFile {
        name: "notes.txt".into(),
        file_type: "other".into(),
        data: AuthoredResourceData::Bytes(payload.to_vec()),
    }];
    let v10_doc = v10_board
        .to_document(PcbAuthoringLimits::default())
        .expect("v10 board");
    let v10_view = v10_doc.view().expect("v10 view");
    let v10_file = v10_view
        .embedded_files()
        .collect::<Result<Vec<_>, _>>()
        .expect("v10 embedded")
        .into_iter()
        .find(|f| f.name == "notes.txt")
        .expect("v10 notes.txt");
    assert_ne!(
        v11_file.checksum, v10_file.checksum,
        "v11 must emit V2 MMH3 checksum distinct from v10 V1 tail-padded hash"
    );
}

#[test]
fn v11_ellipses_line_endings_extruded_models_and_v2_checksum_round_trip() {
    let mut board = v11_shapes_board();
    // 15-byte payload (non-4-byte-aligned) distinguishes V1 vs V2 MMH3 checksums.
    let payload = b"v11-payload-123".to_vec();
    board.embedded_files = vec![AuthoredEmbeddedFile {
        name: "notes.txt".into(),
        file_type: "other".into(),
        data: AuthoredResourceData::Bytes(payload.clone()),
    }];
    let doc = board
        .to_document(PcbAuthoringLimits::default())
        .expect("v11 board");
    let view = doc.view().expect("v11 view");

    let graphics: Vec<_> = view
        .graphics()
        .collect::<Result<Vec<_>, _>>()
        .expect("graphics");
    let ellipse = graphics
        .iter()
        .find(|g| g.uuid.as_deref() == Some("00000000-0000-4000-8000-000000011001"))
        .expect("ellipse");
    assert_eq!(ellipse.kind, PcbGraphicKind::Ellipse);
    assert_eq!(ellipse.major_radius, Some(4.5));
    assert_eq!(ellipse.minor_radius, Some(2.0));

    let arc = graphics
        .iter()
        .find(|g| g.uuid.as_deref() == Some("00000000-0000-4000-8000-000000011002"))
        .expect("ellipse arc");
    assert_eq!(arc.kind, PcbGraphicKind::EllipseArc);
    assert_eq!(
        arc.start_shape.as_ref().map(|e| e.style),
        Some(LineEndingStyle::Circle)
    );
    assert_eq!(
        arc.end_shape.as_ref().map(|e| e.style),
        Some(LineEndingStyle::Arrow)
    );

    let extruded: Vec<_> = view
        .extruded_models()
        .collect::<Result<Vec<_>, _>>()
        .expect("extruded models");
    assert_eq!(extruded.len(), 2);
    assert_eq!(extruded[0].overall_height_mm, Some(2.5));
    assert_eq!(extruded[0].layer, PcbExtrudedLayer::Auto);
    assert_eq!(extruded[0].material.as_deref(), Some("plastic"));
    assert_eq!(extruded[0].color, Some([0.2, 0.3, 0.4, 1.0]));
    assert_eq!(extruded[1].layer, PcbExtrudedLayer::PadBbox);
    assert_eq!(extruded[1].hidden, Some(true));
    assert_eq!(extruded[1].color, None);

    assert_v11_v2_checksum(&view, &payload);
}

#[test]
fn v11_shapes_are_rejected_on_v9_and_v10_targets() {
    let limits = PcbAuthoringLimits::default();
    for version in [
        KICAD_SOURCE_VERSION_2024_12_29,
        KICAD_SOURCE_VERSION_2026_02_06,
    ] {
        let mut scaled = fixtures::authored_board();
        scaled.version = version;
        scaled.footprints[0].scale = Some([1.5, 1.0]);
        assert!(scaled.canonical_text(limits).is_err());

        let mut ellipse = fixtures::authored_board();
        ellipse.version = version;
        ellipse.graphics.push(v11_graphic(
            AuthoredGraphicGeometry::Ellipse {
                center: pt(5.0, 5.0),
                major_radius_mm: 2.0,
                minor_radius_mm: 1.0,
                rotation_angle_degrees: 0.0,
            },
            None,
            None,
            None,
            "00000000-0000-4000-8000-000000011201",
        ));
        assert!(ellipse.canonical_text(limits).is_err());

        let mut ending = fixtures::authored_board();
        ending.version = version;
        ending.graphics.push(v11_graphic(
            AuthoredGraphicGeometry::Line {
                start: pt(1.0, 1.0),
                end: pt(5.0, 1.0),
            },
            None,
            None,
            Some(LineEnding {
                style: LineEndingStyle::Arrow,
                ..LineEnding::default()
            }),
            "00000000-0000-4000-8000-000000011202",
        ));
        assert!(ending.canonical_text(limits).is_err());

        let mut extruded = fixtures::authored_board();
        extruded.version = version;
        extruded.footprints[0].footprint.extruded_models = v11_extruded_models();
        assert!(extruded.canonical_text(limits).is_err());
    }

    let mut bad_fill = v11_shapes_board();
    bad_fill.graphics.push(v11_graphic(
        AuthoredGraphicGeometry::EllipseArc {
            center: pt(5.0, 5.0),
            major_radius_mm: 2.0,
            minor_radius_mm: 1.0,
            rotation_angle_degrees: 0.0,
            start_angle_degrees: 0.0,
            end_angle_degrees: 90.0,
        },
        Some("solid"),
        None,
        None,
        "00000000-0000-4000-8000-000000011203",
    ));
    assert!(bad_fill.canonical_text(limits).is_err());

    let mut two_extruded = v11_shapes_board();
    two_extruded.footprints[0].footprint.extruded_models = v11_extruded_models();
    assert!(two_extruded.canonical_text(limits).is_err());

    let mut scaled_cache = v11_shapes_board();
    scaled_cache.footprints[0].footprint.properties[0]
        .effects
        .face = Some("Arial".into());
    scaled_cache.footprints[0].footprint.properties[0].render_cache =
        Some(kicad_monkey_core::text_render_cache::TextRenderCache {
            text: scaled_cache.footprints[0].footprint.properties[0]
                .value
                .clone(),
            angle_degrees: 0.0,
            polygons: Vec::new(),
        });
    assert!(scaled_cache.canonical_text(limits).is_err());

    let mut bad_ending = v11_shapes_board();
    bad_ending.graphics.push(v11_graphic(
        AuthoredGraphicGeometry::Circle {
            center: pt(5.0, 5.0),
            end: pt(6.0, 5.0),
        },
        None,
        Some(LineEnding {
            style: LineEndingStyle::Arrow,
            ..LineEnding::default()
        }),
        None,
        "00000000-0000-4000-8000-000000011204",
    ));
    assert!(bad_ending.canonical_text(limits).is_err());
}

#[test]
fn v11_shapes_board_and_footprint_qualify_with_live_kicad_1099_cli() {
    let cli = PathBuf::from(r"C:\Program Files\KiCad\10.99\bin\kicad-cli.exe");
    if !cli.exists() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("km_v11_s3_qual_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");

    let text = v11_shapes_board()
        .canonical_text(PcbAuthoringLimits::default())
        .expect("v11 canonical text");
    let pcb_path = dir.join("authored_v11_s3.kicad_pcb");
    std::fs::write(&pcb_path, &text).expect("write v11 pcb");

    let svg_path = dir.join("authored_v11_s3.svg");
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
        .expect("run kicad-cli 10.99 pcb export svg");
    assert!(
        svg_out.status.success(),
        "kicad-cli 10.99 svg failed: {}",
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
        .expect("run kicad-cli 10.99 pcb drc");
    assert!(
        drc_out.status.success(),
        "kicad-cli 10.99 drc failed: {}",
        String::from_utf8_lossy(&drc_out.stderr)
    );
    assert!(
        std::fs::read_to_string(&drc_path)
            .expect("read drc")
            .contains("\"kicad_version\"")
    );

    let mut fp = v11_shapes_board().footprints.remove(0).footprint;
    fp.name = "V11_Shape_Test".into();
    for pad in &mut fp.pads {
        pad.net = None;
        pad.pin_function = None;
        pad.pin_type = None;
    }
    let mut standalone = AuthoredStandaloneFootprint::with_version(
        fp.name.clone(),
        "F.Cu",
        KICAD_SOURCE_VERSION_2026_10_31,
    );
    standalone.footprint = fp;
    let fp_dir = dir.join("v11_test.pretty");
    let fp_svg_dir = dir.join("fp_svg");
    std::fs::create_dir_all(&fp_dir).expect("fp dir");
    std::fs::create_dir_all(&fp_svg_dir).expect("fp svg dir");
    std::fs::write(
        fp_dir.join("V11_Shape_Test.kicad_mod"),
        standalone
            .canonical_text(PcbAuthoringLimits::default())
            .expect("v11 standalone fp"),
    )
    .expect("write fp");
    let fp_out = Command::new(&cli)
        .args(["fp", "export", "svg", "--output"])
        .arg(&fp_svg_dir)
        .arg(&fp_dir)
        .output()
        .expect("run kicad-cli 10.99 fp export svg");
    assert!(
        fp_out.status.success(),
        "kicad-cli 10.99 fp export svg failed: {}",
        String::from_utf8_lossy(&fp_out.stderr)
    );

    let _ = std::fs::remove_dir_all(&dir);
}
