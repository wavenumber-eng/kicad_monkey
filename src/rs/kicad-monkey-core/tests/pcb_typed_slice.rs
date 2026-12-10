use kicad_monkey_core::{ErrorKind, PcbLimits, PcbView, parse};

const SOURCE: &str = r#"# board comment survives
(kicad_pcb
  (version 20240108)
  (generator pcbnew)
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user "b.silkscreen"))
  (setup (future_setup "preserve"))
  (net 0 "")
  (net 1 "GND")
  (property "Owner" "old value")
  (footprint "Demo:Part"
    (layer "F.Cu")
    (at 10.5 20.25 90)
    (property "Reference" "U1")
    (property "Value" "Demo")
    (uuid 11111111-1111-1111-1111-111111111111)
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu" "F.Paste"))
    (model "${KICAD9_3DMODEL_DIR}/Demo.wrl"
      (offset (xyz 1 2 3))
      (scale (xyz 1.5 2.5 3.5))
      (rotate (xyz 10 20 30)))
    (future_footprint_data (nested "preserve")))
  (segment (start 1 2) (end 3 4) (width 0.25) (layer "F.Cu") (net 1)
    (uuid 22222222-2222-2222-2222-222222222222))
  (via (at 5 6) (size 0.8) (drill 0.4) (layers "F.Cu" "B.Cu") (net 1)
    (uuid 33333333-3333-3333-3333-333333333333))
  (zone (net 1) (net_name "GND") (layers "F.Cu" "B.Cu")
    (uuid 44444444-4444-4444-4444-444444444444)
    (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))
  (gr_line (start 0 0) (end 1 1) (stroke (width 0.1) (type default)) (layer "Edge.Cuts"))
  (image (at 0 0) (data "known image"))
  (barcode "known barcode")
  (table (cells))
  (future_board_data (nested "must survive"))
)
"#;

const CARRIERS: &str = r#"(kicad_pcb
  (net 1 "GND")
  (gr_text "hello" (at 1 2) (layer "F.SilkS") (locked yes) (uuid text-id))
  (gr_line (start 1 2) (end 3 4) (stroke (width 0.2) (type dash)) (layer "Edge.Cuts") (uuid line-id))
  (gr_rect (start 5 6) (end 7 8) (stroke (width 0.3) (type default)) (fill solid) (layer "F.Cu"))
  (gr_arc (start 1 0) (mid 0 1) (end -1 0) (stroke (width 0.4) (type default)) (layer "B.Cu"))
  (gr_circle (center 10 10) (end 12 10) (stroke (width 0.5) (type default)) (fill no) (layer "Dwgs.User"))
  (gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 1)) (stroke (width 0.1) (type default)) (fill solid) (layer "F.Cu"))
  (gr_curve (pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 2 1)) (stroke (width 0.1) (type default)) (layer "F.SilkS"))
  (gr_text_box "boxed" (start 0 0) (end 5 5) (layer "F.SilkS"))
  (arc (start 0 0) (mid 1 1) (end 2 0) (width 0.25) (layer "F.Cu") (net "GND") (uuid arc-id))
  (dimension (type aligned) (locked yes) (layer "Cmts.User") (uuid dimension-id)
    (pts (xy 0 0) (xy 5 0)) (height 2.5) (orientation 1))
  (group "Review" (id group-id) locked (members line-id arc-id))
  (generated (id generated-id) (type tuned_delay) (name "Tune") (layer "F.Cu")
    (locked yes) (corner_radius 1.5) (members arc-id))
  (embedded_files
    (file (name "asset.step") (type model) (data |YWJj| |ZA==|) (checksum "abcd")))
)"#;

const EXTENDED_CARRIERS: &str = r#"(kicad_pcb
  (version 20260206)
  (generator pcbnew)
  (generator_version "10.0")
  (general (thickness 1.8) (legacy_teardrops yes))
  (paper "A3")
  (setup
    (pad_to_mask_clearance 0.05)
    (pad_to_paste_clearance -0.01)
    (pad_to_paste_clearance_ratio -0.1))
  (embedded_fonts yes)
  (variants
    (variant (name "Production") (description "Loaded"))
    (variant (name "No RF")))
  (image (at 1 2) (layer "F.SilkS") (scale 2) (locked yes)
    (data "YWJj" "ZA==") (uuid image-id))
  (barcode (locked yes) (at 3 4 90) (layer "B.SilkS") (size 10 5)
    (text "ABC") (text_height 1.2) (type qrcode) (ecc_level H)
    (hide yes) (knockout yes) (margins 0.5 0.75) (uuid barcode-id))
  (table (column_count 2) (layer "F.Cu")
    (border (external no) (header yes))
    (separators (rows no) (cols yes))
    (column_widths 10 20) (row_heights 5 6)
    (cells
      (table_cell "A" (start 0 0) (end 10 5) (margins 1 2 3 4)
        (span 2 1) (angle 90) (layer "F.Cu") (locked yes) (uuid cell-id))
      (table_cell "B" (start 10 0) (end 20 5) (layer "F.Cu")))
    (uuid table-id))
)"#;

#[test]
fn board_view_indexes_major_families_and_exact_unknown_source() {
    let view = PcbView::parse(SOURCE, PcbLimits::default()).expect("board view");
    let counts = view.counts();
    assert_eq!(
        (
            counts.layers,
            counts.nets,
            counts.properties,
            counts.footprints,
            counts.pads,
            counts.models,
            counts.segments,
            counts.vias,
            counts.zones,
            counts.graphics,
            counts.unknown_top_level,
        ),
        (3, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1)
    );
    assert_eq!(
        view.root_span().text(SOURCE).expect("root"),
        &SOURCE[25..SOURCE.len() - 1]
    );
    let unknown = view
        .unknown_top_level_forms()
        .next()
        .expect("unknown span")
        .text(SOURCE)
        .expect("unknown text");
    assert_eq!(unknown, "(future_board_data (nested \"must survive\"))");
    assert_eq!(
        view.unknown_top_level_forms().count(),
        counts.unknown_top_level
    );
}

#[test]
fn typed_iterators_decode_layers_nets_and_footprints() {
    let view = PcbView::parse(SOURCE, PcbLimits::default()).expect("board view");
    let layers = view
        .layers()
        .collect::<Result<Vec<_>, _>>()
        .expect("layers");
    assert_eq!(layers[2].ordinal, 36);
    assert_eq!(layers[2].name, "B.SilkS");
    assert_eq!(layers[2].user_name.as_deref(), Some("b.silkscreen"));

    let nets = view.nets().collect::<Result<Vec<_>, _>>().expect("nets");
    assert_eq!((nets[1].code, nets[1].name.as_str()), (1, "GND"));

    let footprint = view
        .footprints()
        .next()
        .expect("footprint")
        .expect("typed footprint");
    assert_eq!(footprint.library_link, "Demo:Part");
    assert_eq!(footprint.reference.as_deref(), Some("U1"));
    assert_eq!(footprint.value.as_deref(), Some("Demo"));
    assert_eq!(footprint.layer.as_deref(), Some("F.Cu"));
    assert_eq!(
        (footprint.at_x, footprint.at_y, footprint.angle),
        (Some(10.5), Some(20.25), Some(90.0))
    );
    assert_eq!((footprint.pad_count, footprint.model_count), (1, 1));
    assert!(view.source()[footprint.source_range].starts_with("(footprint"));
}

#[test]
fn typed_iterators_decode_nested_pads_and_models() {
    let view = PcbView::parse(SOURCE, PcbLimits::default()).expect("board view");
    let pad = view.pads().next().expect("pad").expect("typed pad");
    assert_eq!(
        (
            pad.footprint_index,
            pad.number.as_str(),
            pad.kind.as_str(),
            pad.shape.as_str(),
            pad.net.ordinal,
            pad.net.name.as_deref(),
        ),
        (0, "1", "smd", "rect", None, None)
    );
    assert_eq!(
        (pad.at_x, pad.at_y, pad.size_x, pad.size_y),
        (0.0, 0.0, 1.0, 1.0)
    );
    assert_eq!(pad.layers, ["F.Cu", "F.Paste"]);

    let model = view.models().next().expect("model").expect("typed model");
    assert_eq!(model.footprint_index, 0);
    assert_eq!(model.path, "${KICAD9_3DMODEL_DIR}/Demo.wrl");
    assert_eq!(model.offset, [1.0, 2.0, 3.0]);
    assert_eq!(model.scale, [1.5, 2.5, 3.5]);
    assert_eq!(model.rotate, [10.0, 20.0, 30.0]);
    assert_eq!((model.hidden, model.opacity), (None, None));
    assert_model_visibility_and_offset_units();
}

fn assert_model_visibility_and_offset_units() {
    for (hide, expected) in [
        ("hide", Some(true)),
        ("(hide yes)", Some(true)),
        ("(hide no)", Some(false)),
    ] {
        let source = SOURCE.replace(
            "(rotate (xyz 10 20 30))",
            &format!("(rotate (xyz 10 20 30)) {hide} (opacity 0.4)"),
        );
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let model = view.models().next().unwrap().unwrap();
        assert_eq!((model.hidden, model.opacity), (expected, Some(0.4)));
    }
    let legacy = SOURCE.replace("(offset (xyz 1 2 3))", "(at (xyz 1 2 3))");
    let view = PcbView::parse(&legacy, PcbLimits::default()).unwrap();
    let offset = view.models().next().unwrap().unwrap().offset;
    for (actual, expected) in offset.into_iter().zip([25.4, 50.8, 76.2]) {
        assert!((actual - expected).abs() < 1e-12);
    }
    for suffix in ["hide (hide no)", "(at (xyz 1 2 3))"] {
        let source = SOURCE.replace(
            "(rotate (xyz 10 20 30))",
            &format!("(rotate (xyz 10 20 30)) {suffix}"),
        );
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.models().next().unwrap().is_err());
    }
}

#[test]
fn typed_iterators_decode_routing_and_zones() {
    let view = PcbView::parse(SOURCE, PcbLimits::default()).expect("board view");
    let segment = view
        .segments()
        .next()
        .expect("segment")
        .expect("typed segment");
    assert_eq!(
        (
            segment.start_x,
            segment.start_y,
            segment.end_x,
            segment.end_y
        ),
        (1.0, 2.0, 3.0, 4.0)
    );
    assert_eq!(
        (
            segment.width,
            segment.layer.as_deref(),
            segment.net.ordinal,
            segment.net.name.as_deref()
        ),
        (Some(0.25), Some("F.Cu"), Some(1), Some("GND"))
    );

    let via = view.vias().next().expect("via").expect("typed via");
    assert_eq!(
        (via.at_x, via.at_y, via.size, via.drill),
        (5.0, 6.0, 0.8, 0.4)
    );
    assert_eq!(via.layers, ["F.Cu", "B.Cu"]);

    let zone = view.zones().next().expect("zone").expect("typed zone");
    assert_eq!(
        (zone.net.ordinal, zone.net_name.as_deref()),
        (Some(1), Some("GND"))
    );
    assert_eq!(zone.layers, ["F.Cu", "B.Cu"]);
}

#[test]
fn focused_board_edit_preserves_unknown_bytes_and_is_stable_after_reparse() {
    let limits = PcbLimits::default();
    let view = PcbView::parse(SOURCE, limits).expect("board view");
    let edit = view.set_property("Owner", "new \"owner\"").expect("edit");
    assert!(edit.changed);
    assert!(edit.source.contains("(future_setup \"preserve\")"));
    assert!(
        edit.source
            .contains("(future_footprint_data (nested \"preserve\"))")
    );
    assert!(
        edit.source
            .contains("(future_board_data (nested \"must survive\"))")
    );
    assert!(
        edit.source
            .contains("(property \"Owner\" \"new \\\"owner\\\"\")")
    );
    parse(&edit.source).expect("semantic reparse");

    let second = PcbView::parse(&edit.source, limits)
        .expect("typed reparse")
        .set_property("Owner", "new \"owner\"")
        .expect("stable write");
    assert!(!second.changed);
    assert_eq!(second.source, edit.source);
}

#[test]
fn root_family_nested_and_output_limits_fail_closed() {
    let extra_root = format!("(metadata)\n{SOURCE}");
    assert_eq!(
        PcbView::parse(&extra_root, PcbLimits::default())
            .expect_err("single root")
            .kind,
        ErrorKind::UnexpectedToken
    );
    for limits in [
        PcbLimits {
            max_layers: 2,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_pads: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_segments: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_vias: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_zones: 0,
            ..PcbLimits::default()
        },
    ] {
        assert_eq!(
            PcbView::parse(SOURCE, limits)
                .expect_err("family limit")
                .kind,
            ErrorKind::ResourceLimit
        );
    }
    let view = PcbView::parse(
        SOURCE,
        PcbLimits {
            max_output_bytes: 1,
            ..PcbLimits::default()
        },
    )
    .expect("read remains allowed");
    assert_eq!(
        view.set_property("Owner", "new")
            .expect_err("output limit")
            .kind,
        ErrorKind::ResourceLimit
    );

    let view = PcbView::parse(
        SOURCE,
        PcbLimits {
            max_model_children: 2,
            ..PcbLimits::default()
        },
    )
    .expect("model child limit remains lazy");
    assert_eq!(
        view.models()
            .next()
            .expect("model")
            .expect_err("model child limit")
            .kind,
        ErrorKind::ResourceLimit
    );
}

#[test]
fn malformed_net_table_records_report_absolute_positions() {
    let source = "# prefix\n(kicad_pcb\n  (net wrong \"GND\")\n)\n";
    let error = PcbView::parse(source, PcbLimits::default()).expect_err("bad net code");
    let position = error.position.expect("absolute position");
    assert_eq!(position.offset, source.find("wrong").expect("offset"));
    assert_eq!(position.line, 3);
    assert_eq!(position.column, 8);
}

#[test]
fn board_net_table_resolves_ordinal_name_unknown_and_empty_references_once() {
    let source = r#"(kicad_pcb
  (net 1 "GND")
  (net 2 "SIG")
  (footprint "Demo"
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 1))
    (pad "2" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "SIG"))
    (pad "3" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 99))
    (pad "4" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "MISSING"))
    (pad "5" smd rect (at 0 0) (size 1 1) (layers "F.Cu")))
)"#;
    let view = PcbView::parse(source, PcbLimits::default()).expect("board view");
    let pads = view.pads().collect::<Result<Vec<_>, _>>().expect("pads");
    assert_eq!(
        pads.iter().map(|pad| pad.net.clone()).collect::<Vec<_>>(),
        [
            kicad_monkey_core::PcbNetRef {
                ordinal: Some(1),
                name: Some("GND".to_owned()),
            },
            kicad_monkey_core::PcbNetRef {
                ordinal: Some(2),
                name: Some("SIG".to_owned()),
            },
            kicad_monkey_core::PcbNetRef {
                ordinal: Some(99),
                name: None,
            },
            kicad_monkey_core::PcbNetRef {
                ordinal: None,
                name: Some("MISSING".to_owned()),
            },
            kicad_monkey_core::PcbNetRef::default(),
        ]
    );
}

#[test]
fn board_net_table_derives_reverse_lookup_after_duplicate_ordinals_settle() {
    let source = r#"(kicad_pcb
  (net 1 "OLD")
  (net 1 "NEW")
  (net 2 "SHARED")
  (net 3 "SHARED")
  (footprint "Demo"
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "OLD"))
    (pad "2" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "NEW"))
    (pad "3" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net "SHARED"))))"#;
    let view = PcbView::parse(source, PcbLimits::default()).expect("board view");
    let pads = view.pads().collect::<Result<Vec<_>, _>>().expect("pads");

    assert_eq!(pads[0].net.ordinal, None);
    assert_eq!(pads[1].net.ordinal, Some(1));
    assert_eq!(pads[2].net.ordinal, Some(3));
}

#[test]
fn absent_routing_and_zone_nets_match_python_net_zero_defaults() {
    let source = r#"(kicad_pcb
  (segment (start 0 0) (end 1 0) (width 0.1) (layer "F.Cu"))
  (via (at 0 0) (size 1) (drill 0.5) (layers "F.Cu" "B.Cu"))
  (arc (start 0 0) (mid 1 1) (end 2 0) (width 0.1) (layer "F.Cu"))
  (zone (layer "F.Cu")))"#;
    let view = PcbView::parse(source, PcbLimits::default()).expect("board");
    assert_eq!(
        view.segments()
            .next()
            .expect("segment")
            .expect("decoded")
            .net
            .ordinal,
        Some(0)
    );
    assert_eq!(
        view.vias()
            .next()
            .expect("via")
            .expect("decoded")
            .net
            .ordinal,
        Some(0)
    );
    assert_eq!(
        view.arcs()
            .next()
            .expect("arc")
            .expect("decoded")
            .net
            .ordinal,
        Some(0)
    );
    assert_eq!(
        view.zones()
            .next()
            .expect("zone")
            .expect("decoded")
            .net
            .ordinal,
        Some(0)
    );
}

#[test]
fn routing_exposes_all_layer_lock_and_mask_margin_spellings() {
    let source = r#"(kicad_pcb
  (segment (start 0 0) (end 1 0) (width 0.1) (layers "F.Cu" "B.Cu")
    (solder_mask_margin 0.05) (locked yes))
  (arc locked (start 0 0) (mid 1 1) (end 2 0) (width 0.2) (layers "F&B.Cu")
    (solder_mask_margin -0.02)))"#;
    let view = PcbView::parse(source, PcbLimits::default()).expect("board");
    let segment = view.segments().next().unwrap().unwrap();
    assert_eq!(segment.layer, None);
    assert_eq!(
        segment.layers.as_deref(),
        Some(["F.Cu".into(), "B.Cu".into()].as_slice())
    );
    assert_eq!(segment.solder_mask_margin, Some(0.05));
    assert!(segment.locked);

    let arc = view.arcs().next().unwrap().unwrap();
    assert_eq!(arc.layer, None);
    assert_eq!(arc.layers.as_deref(), Some(["F&B.Cu".into()].as_slice()));
    assert_eq!(arc.solder_mask_margin, Some(-0.02));
    assert!(arc.locked);
}

#[test]
fn remaining_board_carriers_are_typed_in_source_order() {
    let view = PcbView::parse(CARRIERS, PcbLimits::default()).expect("board view");
    let counts = view.counts();
    assert_eq!(
        (
            counts.graphics,
            counts.gr_texts,
            counts.gr_lines,
            counts.gr_rects,
            counts.gr_arcs,
            counts.gr_circles,
            counts.gr_polys,
            counts.gr_curves,
            counts.gr_text_boxes,
        ),
        (8, 1, 1, 1, 1, 1, 1, 1, 1)
    );
    assert_eq!(
        (
            counts.arcs,
            counts.dimensions,
            counts.groups,
            counts.generated_items,
            counts.embedded_files,
        ),
        (1, 1, 1, 1, 1)
    );
    let graphics = view
        .graphics()
        .collect::<Result<Vec<_>, _>>()
        .expect("graphics");
    assert_eq!(graphics[0].text.as_deref(), Some("hello"));
    assert!(graphics[0].locked);
    assert!(!graphics[1].locked);
    assert_eq!(graphics[1].start.expect("start").x, 1.0);
    assert_eq!(graphics[1].stroke_width, Some(0.2));
    assert_eq!(graphics[1].stroke_kind.as_deref(), Some("dash"));
    assert_eq!(graphics[4].center.expect("center").x, 10.0);
    assert_eq!(graphics[5].points.len(), 3);
    assert_eq!(graphics[6].points.len(), 4);
    assert_graphic_physical_facts_across_scopes();
}

fn assert_graphic_physical_facts_across_scopes() {
    use kicad_monkey_core::{FootprintLimits, FootprintView, PcbPolygonPoint};
    let graphic = r#"(gr_poly (pts (xy 0 0)
      (arc (start 0 0) (mid 1 1) (end 2 0)) (xy 2 -1))
      (stroke (width 0) (type solid)) (fill solid) (layer "F.Cu")
      (net "GND") (solder_mask_margin 0.08))"#;
    let board = format!("(kicad_pcb (version 20260206) {graphic})");
    let footprint = format!(
        "(footprint \"Art\" {})",
        graphic.replace("gr_poly", "fp_poly")
    );
    let embedded = format!("(kicad_pcb (version 20260206) {footprint})");
    let board_view = PcbView::parse(&board, PcbLimits::default()).unwrap();
    let footprint_view = FootprintView::parse(&footprint, FootprintLimits::default()).unwrap();
    let embedded_view = PcbView::parse(&embedded, PcbLimits::default()).unwrap();
    for value in [
        board_view.graphics().next().unwrap().unwrap(),
        footprint_view.graphics().next().unwrap().unwrap(),
        embedded_view
            .footprint_graphics()
            .next()
            .unwrap()
            .unwrap()
            .graphic,
    ] {
        assert_eq!(value.points.len(), 2); // Compatibility XY-only projection.
        assert_eq!(value.polygon_points.len(), 3);
        let PcbPolygonPoint::Arc { start, mid, end } = value.polygon_points[1] else {
            panic!("ordered arc was lost")
        };
        assert_eq!((start.x, mid.y, end.x), (0.0, 1.0, 2.0));
        let net = value.net.unwrap();
        assert_eq!((net.ordinal, net.name.as_deref()), (None, Some("GND")));
        assert_eq!(value.solder_mask_margin, Some(0.08));
        assert_eq!(value.layers, None);
        assert_eq!(value.radius, None);
    }
    let extras = PcbView::parse(
        r#"(kicad_pcb
      (gr_rect (start 0 0) (end 2 3) (radius 0.25) (layers "F.Cu" "B.Cu") (net 0))
      (gr_line (start 0 0) (end 1 1) (layers)))"#,
        PcbLimits::default(),
    )
    .unwrap();
    let rows = extras.graphics().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows[0].radius, Some(0.25));
    assert_eq!(
        rows[0].layers.as_deref(),
        Some(["F.Cu".into(), "B.Cu".into()].as_slice())
    );
    assert_eq!(rows[0].net.as_ref().unwrap().ordinal, Some(0));
    assert_eq!(rows[1].layers, Some(Vec::new()));
    assert_eq!(rows[1].net, None);
    assert_legacy_graphic_fill_defaults();
    assert_polygon_limits_and_malformed_arc(&board);
}

fn assert_legacy_graphic_fill_defaults() {
    for (shape, extra, layer, expected) in [
        (
            "gr_poly (pts (xy 0 0) (xy 1 0) (xy 0 1))",
            "(width 0.2)",
            "F.Cu",
            "solid",
        ),
        (
            "gr_poly (pts (xy 0 0) (xy 1 0) (xy 0 1))",
            "(width 0)",
            "Edge.Cuts",
            "none",
        ),
        (
            "gr_rect (start 0 0) (end 1 1)",
            "(width 0)",
            "F.Cu",
            "solid",
        ),
        ("gr_circle (center 0 0) (end 1 0)", "", "F.Cu", "solid"),
        (
            "gr_circle (center 0 0) (end 1 0)",
            "(width 0.2)",
            "F.Cu",
            "none",
        ),
        (
            "gr_rect (start 0 0) (end 1 1)",
            "(width 0.0000001)",
            "F.Cu",
            "solid",
        ),
        ("gr_line (start 0 0) (end 1 1)", "(width 0)", "F.Cu", "none"),
    ] {
        for explicit in [None, Some("none"), Some("solid"), Some("hatch")] {
            let fill = explicit
                .map(|token| format!("(fill {token})"))
                .unwrap_or_default();
            let source = format!("(kicad_pcb ({shape} {extra} (layer \"{layer}\") {fill}))");
            let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
            let graphic = view.graphics().next().unwrap().unwrap();
            assert_eq!(graphic.fill.as_deref(), explicit);
            assert_eq!(
                graphic.effective_fill_for_layer(layer),
                explicit.unwrap_or(expected)
            );
        }
    }
    for ambiguous in ["(fill)", "(fill (solid))", "(width)", "(stroke (width))"] {
        let source =
            format!("(kicad_pcb (gr_rect (start 0 0) (end 1 1) (layer F.Cu) {ambiguous}))");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.graphics().next().unwrap().is_err(), "{ambiguous}");
    }
    for (declarations, width, fill) in [
        ("(width 0.2) (stroke (width 0))", 0.0, "solid"),
        ("(stroke (width 0)) (width 0.2)", 0.2, "none"),
        ("(width 0.2) (stroke (type solid))", 0.2, "none"),
        ("(stroke (type solid)) (width 0.2)", 0.2, "none"),
        ("(stroke (width 0.2)) (stroke (type solid))", 0.2, "none"),
    ] {
        let source =
            format!("(kicad_pcb (gr_rect (start 0 0) (end 1 1) (layer F.Cu) {declarations}))");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let graphic = view.graphics().next().unwrap().unwrap();
        assert_eq!(graphic.stroke_width.unwrap_or(0.0), width);
        assert_eq!(graphic.effective_fill_for_layer("F.Cu"), fill);
    }
    let source = "(kicad_pcb (gr_rect (start 0 0) (end 1 1) (layer F.Cu) (stroke (type dash)) (stroke (width 0.2))))";
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    let graphic = view.graphics().next().unwrap().unwrap();
    assert_eq!(graphic.stroke_kind.as_deref(), Some("dash"));
    assert_eq!(graphic.stroke_width, Some(0.2));
}

fn assert_polygon_limits_and_malformed_arc(board: &str) {
    for (maximum, succeeds) in [(5, true), (4, false)] {
        let limited = PcbView::parse(
            board,
            PcbLimits {
                max_graphic_points: maximum,
                ..PcbLimits::default()
            },
        )
        .unwrap();
        assert_eq!(limited.graphics().next().unwrap().is_ok(), succeeds);
    }
    let malformed = board.replace("(mid 1 1)", "");
    assert!(
        PcbView::parse(&malformed, PcbLimits::default())
            .unwrap()
            .graphics()
            .next()
            .unwrap()
            .is_err()
    );
}

#[test]
fn routing_arcs_and_dimensions_are_typed() {
    let view = PcbView::parse(CARRIERS, PcbLimits::default()).expect("board view");
    let arc = view.arcs().next().expect("arc").expect("typed arc");
    assert_eq!((arc.start.x, arc.mid.y, arc.end.x), (0.0, 1.0, 2.0));
    assert_eq!(
        (arc.net.ordinal, arc.net.name.as_deref()),
        (Some(1), Some("GND"))
    );

    let dimension = view
        .dimensions()
        .next()
        .expect("dimension")
        .expect("typed dimension");
    assert_eq!(dimension.kind, "aligned");
    assert_eq!(dimension.points.len(), 2);
    assert!(dimension.locked);
    assert_eq!(dimension.orientation, Some(1));
}

#[test]
fn groups_generated_items_and_embedded_files_are_typed() {
    let view = PcbView::parse(CARRIERS, PcbLimits::default()).expect("board view");
    let group = view.groups().next().expect("group").expect("typed group");
    assert_eq!(group.name, "Review");
    assert_eq!(group.uuid.as_deref(), Some("group-id"));
    assert!(group.locked);
    assert_eq!(group.members, ["line-id", "arc-id"]);

    let generated = view
        .generated_items()
        .next()
        .expect("generated")
        .expect("typed generated");
    assert_eq!(generated.uuid.as_deref(), Some("generated-id"));
    assert_eq!(generated.kind.as_deref(), Some("tuned_delay"));
    assert_eq!(generated.name.as_deref(), Some("Tune"));
    assert_eq!(generated.property_heads, ["corner_radius"]);

    let file = view
        .embedded_files()
        .next()
        .expect("file")
        .expect("typed file");
    assert_eq!(file.name, "asset.step");
    assert_eq!(file.file_type, "model");
    assert_eq!(file.checksum.as_deref(), Some("abcd"));
    assert_eq!(file.encoded_data_bytes, 8);
}

#[test]
fn generated_item_accepts_kicad9_uuid_form() {
    let source = r#"(kicad_pcb
        (version 20260206)
        (generator "pcbnew")
        (layers (0 "F.Cu" signal))
        (generated
            (uuid "bd13d2a7-97ce-4f51-a310-9587b947c704")
            (type tuning_pattern)
            (name "Tuning Pattern")
            (layer "F.Cu")
            (locked yes)
            (corner_radius_percent 80)
            (members "02b5efcc-fe99-4825-b7f9-6907a1f4302b" "0f23d4b7-2ac0-4ba1-9ae4-1d3a957b9a05")
        )
    )"#;
    let view = PcbView::parse(source, PcbLimits::default()).expect("board view");
    let generated = view
        .generated_items()
        .next()
        .expect("generated")
        .expect("typed generated");
    assert_eq!(
        generated.uuid.as_deref(),
        Some("bd13d2a7-97ce-4f51-a310-9587b947c704")
    );
    assert_eq!(generated.kind.as_deref(), Some("tuning_pattern"));
    assert_eq!(generated.name.as_deref(), Some("Tuning Pattern"));
    assert_eq!(generated.layer.as_deref(), Some("F.Cu"));
    assert!(generated.locked);
    assert_eq!(
        generated.members,
        [
            "02b5efcc-fe99-4825-b7f9-6907a1f4302b",
            "0f23d4b7-2ac0-4ba1-9ae4-1d3a957b9a05"
        ]
    );
    assert_eq!(generated.property_heads, ["corner_radius_percent"]);
}

#[test]
fn board_metadata_and_newer_top_level_collections_are_typed() {
    let view = PcbView::parse(EXTENDED_CARRIERS, PcbLimits::default()).expect("board view");
    assert_extended_metadata_and_counts(&view);
    assert_variants_and_image(&view);
    assert_barcode(&view);
    assert_table_and_cells(&view);
}

fn assert_extended_metadata_and_counts(view: &PcbView<'_>) {
    let metadata = view.metadata().expect("metadata");
    assert_eq!(metadata.version, 20_260_206);
    assert_eq!(metadata.generator, "pcbnew");
    assert_eq!(metadata.generator_version, "10.0");
    assert_eq!(metadata.paper, "A3");
    assert_eq!(metadata.thickness, 1.8);
    assert!(metadata.legacy_teardrops);
    assert!(metadata.embedded_fonts);
    assert_eq!(metadata.pad_to_mask_clearance, 0.05);
    assert_eq!(metadata.pad_to_paste_clearance, -0.01);
    assert_eq!(metadata.pad_to_paste_clearance_ratio, -0.1);

    let counts = view.counts();
    assert_eq!(
        (
            counts.variants,
            counts.images,
            counts.barcodes,
            counts.tables,
            counts.table_cells,
        ),
        (2, 1, 1, 1, 2)
    );
}

fn assert_variants_and_image(view: &PcbView<'_>) {
    let variants = view
        .variants()
        .collect::<Result<Vec<_>, _>>()
        .expect("variants");
    assert_eq!(variants[0].name, "Production");
    assert_eq!(variants[0].description.as_deref(), Some("Loaded"));
    assert_eq!(variants[1].description, None);
    assert_eq!(
        &view.source()[variants[0].source_range.clone()],
        "(variant (name \"Production\") (description \"Loaded\"))"
    );

    let image = view.images().next().expect("image").expect("typed image");
    assert_eq!((image.at.x, image.at.y, image.scale), (1.0, 2.0, 2.0));
    assert_eq!(image.layer, "F.SilkS");
    assert!(image.locked);
    assert_eq!(image.encoded_data_bytes, 8);
    assert_eq!(image.uuid.as_deref(), Some("image-id"));
}

fn assert_barcode(view: &PcbView<'_>) {
    let barcode = view
        .barcodes()
        .next()
        .expect("barcode")
        .expect("typed barcode");
    assert_eq!(
        (barcode.at.x, barcode.at.y, barcode.angle),
        (3.0, 4.0, 90.0)
    );
    assert_eq!((barcode.width, barcode.height), (10.0, 5.0));
    assert_eq!(barcode.text, "ABC");
    assert_eq!(barcode.kind, "qrcode");
    assert_eq!(barcode.ecc_level.as_deref(), Some("H"));
    assert!(barcode.locked);
    assert!(!barcode.show_text);
    assert!(barcode.knockout);
    assert_eq!((barcode.margins.x, barcode.margins.y), (0.5, 0.75));
}

fn assert_table_and_cells(view: &PcbView<'_>) {
    let table = view.tables().next().expect("table").expect("typed table");
    assert_eq!(table.column_count, 2);
    assert_eq!(table.layer, "F.Cu");
    assert!(!table.border_external);
    assert!(table.border_header);
    assert!(!table.separator_rows);
    assert!(table.separator_columns);
    assert_eq!(table.column_widths, [10.0, 20.0]);
    assert_eq!(table.row_heights, [5.0, 6.0]);
    assert_eq!(table.cell_count, 2);

    let cells = view
        .table_cells()
        .collect::<Result<Vec<_>, _>>()
        .expect("table cells");
    assert_eq!(cells[0].table_index, 0);
    assert_eq!(cells[0].text, "A");
    assert_eq!(cells[0].margins, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!((cells[0].column_span, cells[0].row_span), (2, 1));
    assert!(cells[0].locked);
}

#[test]
fn board_metadata_defaults_match_the_python_model() {
    let view = PcbView::parse("(kicad_pcb)", PcbLimits::default()).expect("empty board");
    let metadata = view.metadata().expect("default metadata");
    assert_eq!(metadata.version, 20_260_206);
    assert_eq!(metadata.generator, "pcbnew");
    assert_eq!(metadata.generator_version, "10.0");
    assert_eq!(metadata.paper, "A4");
    assert_eq!(metadata.thickness, 1.6);
    assert!(!metadata.legacy_teardrops);
    assert!(!metadata.embedded_fonts);
    assert_eq!(metadata.pad_to_mask_clearance, 0.0);

    let bare = PcbView::parse(
        "(kicad_pcb (general (legacy_teardrops)))",
        PcbLimits::default(),
    )
    .expect("bare boolean board");
    assert!(!bare.metadata().expect("bare metadata").legacy_teardrops);
}

#[test]
fn sparse_table_blocks_match_python_parent_sensitive_defaults() {
    let source = r#"(kicad_pcb
      (table (uuid absent-blocks))
      (table (border) (separators) (uuid sparse-blocks))
    )"#;
    let view = PcbView::parse(source, PcbLimits::default()).expect("tables");
    let tables = view
        .tables()
        .collect::<Result<Vec<_>, _>>()
        .expect("typed tables");
    assert_eq!(tables.len(), 2);
    assert_eq!(
        (
            tables[0].border_external,
            tables[0].border_header,
            tables[0].separator_rows,
            tables[0].separator_columns,
        ),
        (true, false, true, true)
    );
    assert_eq!(
        (
            tables[1].border_external,
            tables[1].border_header,
            tables[1].separator_rows,
            tables[1].separator_columns,
        ),
        (false, false, false, false)
    );
}

#[test]
fn identified_layer_edit_is_exact_stable_and_fail_closed() {
    let limits = PcbLimits::default();
    let view = PcbView::parse(EXTENDED_CARRIERS, limits).expect("board view");
    let edit = view
        .set_top_level_layer_by_id("image-id", "B.SilkS")
        .expect("change image layer");
    assert!(edit.changed);
    assert!(edit.source.contains("(image (at 1 2) (layer \"B.SilkS\")"));
    assert!(edit.source.contains("(barcode (locked yes)"));
    assert!(edit.source.contains("(uuid table-id)"));
    parse(&edit.source).expect("edited board reparses");

    let reparsed = PcbView::parse(&edit.source, limits).expect("edited view");
    assert_eq!(
        reparsed
            .images()
            .next()
            .expect("image")
            .expect("typed image")
            .layer,
        "B.SilkS"
    );
    let stable = reparsed
        .set_top_level_layer_by_id("image-id", "B.SilkS")
        .expect("stable edit");
    assert!(!stable.changed);
    assert_eq!(stable.source, edit.source);

    let strict = PcbView::parse(
        EXTENDED_CARRIERS,
        PcbLimits {
            max_output_bytes: EXTENDED_CARRIERS.len() - 1,
            ..limits
        },
    )
    .expect("strict view");
    assert_eq!(
        strict
            .set_top_level_layer_by_id("image-id", "B.SilkS")
            .expect_err("output limit")
            .kind,
        ErrorKind::ResourceLimit
    );
    assert_eq!(
        view.set_top_level_layer_by_id("missing", "F.Cu")
            .expect_err("missing id")
            .kind,
        ErrorKind::UnexpectedToken
    );

    let ambiguous = EXTENDED_CARRIERS.replacen(
        "  (variants",
        "  (future_item (uuid image-id) (payload keep))\n  (variants",
        1,
    );
    let view = PcbView::parse(&ambiguous, limits).expect("ambiguous view");
    assert_eq!(
        view.set_top_level_layer_by_id("image-id", "F.Cu")
            .expect_err("identifier ambiguity")
            .kind,
        ErrorKind::UnexpectedToken
    );

    let missing_layer = "(kicad_pcb (future_item (uuid future-id)))";
    let view = PcbView::parse(missing_layer, limits).expect("future view");
    assert_eq!(
        view.set_top_level_layer_by_id("future-id", "F.Cu")
            .expect_err("layer is required")
            .kind,
        ErrorKind::UnexpectedToken
    );
}

#[test]
fn extended_collection_limits_fail_closed_at_index_and_decode_boundaries() {
    for limits in [
        PcbLimits {
            max_variants: 1,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_images: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_barcodes: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_tables: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_table_cells: 1,
            ..PcbLimits::default()
        },
    ] {
        assert_eq!(
            PcbView::parse(EXTENDED_CARRIERS, limits)
                .expect_err("collection limit")
                .kind,
            ErrorKind::ResourceLimit
        );
    }

    let limits = PcbLimits {
        max_table_values: 1,
        ..PcbLimits::default()
    };
    let view = PcbView::parse(EXTENDED_CARRIERS, limits).expect("lazy value limit");
    assert_eq!(
        view.images()
            .next()
            .expect("image")
            .expect("typed image")
            .encoded_data_bytes,
        8
    );
    assert_eq!(
        view.tables()
            .next()
            .expect("table")
            .expect_err("table values")
            .kind,
        ErrorKind::ResourceLimit
    );

    let limits = PcbLimits {
        max_image_data_parts: 1,
        ..PcbLimits::default()
    };
    let view = PcbView::parse(EXTENDED_CARRIERS, limits).expect("lazy image limit");
    assert_eq!(
        view.images()
            .next()
            .expect("image")
            .expect_err("image data parts")
            .kind,
        ErrorKind::ResourceLimit
    );
    assert!(view.tables().next().expect("table").is_ok());

    let limits = PcbLimits {
        max_image_data_parts: 2,
        max_table_values: 2,
        ..PcbLimits::default()
    };
    let view = PcbView::parse(EXTENDED_CARRIERS, limits).expect("exact lazy limits");
    assert!(view.images().next().expect("image").is_ok());
    assert!(view.tables().next().expect("table").is_ok());
}

#[test]
fn identified_top_level_removal_is_source_preserving_and_idempotent() {
    let limits = PcbLimits::default();
    let view = PcbView::parse(CARRIERS, limits).expect("board view");
    let removed = view
        .remove_top_level_by_id("group-id")
        .expect("remove group");
    assert!(removed.changed);
    assert!(!removed.source.contains("(group \"Review\""));
    assert!(removed.source.contains("(generated (id generated-id)"));
    assert!(removed.source.contains("(file (name \"asset.step\")"));
    parse(&removed.source).expect("removed source remains valid");

    let second = PcbView::parse(&removed.source, limits)
        .expect("reparse")
        .remove_top_level_by_id("group-id")
        .expect("stable absent removal");
    assert!(!second.changed);
    assert_eq!(second.source, removed.source);

    let strict = PcbView::parse(
        &removed.source,
        PcbLimits {
            max_output_bytes: removed.source.len() - 1,
            ..limits
        },
    )
    .expect("strict reparse");
    assert_eq!(
        strict
            .remove_top_level_by_id("group-id")
            .expect_err("idempotent output must remain bounded")
            .kind,
        ErrorKind::ResourceLimit
    );

    let duplicate = CARRIERS.replace("(uuid line-id)", "(uuid group-id)");
    let view = PcbView::parse(&duplicate, limits).expect("duplicate view");
    assert_eq!(
        view.remove_top_level_by_id("group-id")
            .expect_err("ambiguous identifier")
            .kind,
        ErrorKind::UnexpectedToken
    );

    let prefix = CARRIERS
        .strip_suffix(')')
        .expect("synthetic board terminator");
    let unknown_duplicate = format!("{prefix}  (future_item (uuid group-id) (payload keep))\n)\n");
    let view = PcbView::parse(&unknown_duplicate, limits).expect("future-form view");
    assert_eq!(
        view.remove_top_level_by_id("group-id")
            .expect_err("future duplicate must be ambiguous")
            .kind,
        ErrorKind::UnexpectedToken
    );

    let unknown = "(kicad_pcb\n  (future_item (uuid future-id) (payload keep))\n)\n";
    let view = PcbView::parse(unknown, limits).expect("unknown view");
    let edit = view
        .remove_top_level_by_id("future-id")
        .expect("remove identified future form");
    assert!(edit.changed);
    assert!(!edit.source.contains("future_item"));
    parse(&edit.source).expect("future removal reparses");
}

#[test]
fn expanded_carrier_and_nested_collection_limits_fail_closed() {
    for limits in [
        PcbLimits {
            max_graphics: 7,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_arcs: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_dimensions: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_groups: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_generated_items: 0,
            ..PcbLimits::default()
        },
        PcbLimits {
            max_embedded_files: 0,
            ..PcbLimits::default()
        },
    ] {
        assert_eq!(
            PcbView::parse(CARRIERS, limits)
                .expect_err("carrier limit")
                .kind,
            ErrorKind::ResourceLimit
        );
    }

    let view = PcbView::parse(
        CARRIERS,
        PcbLimits {
            max_graphic_points: 2,
            ..PcbLimits::default()
        },
    )
    .expect("point limit remains lazy");
    assert_eq!(
        view.graphics()
            .nth(5)
            .expect("polygon")
            .expect_err("point limit")
            .kind,
        ErrorKind::ResourceLimit
    );

    let view = PcbView::parse(
        CARRIERS,
        PcbLimits {
            max_members: 1,
            ..PcbLimits::default()
        },
    )
    .expect("member limit remains lazy");
    assert_eq!(
        view.groups()
            .next()
            .expect("group")
            .expect_err("member limit")
            .kind,
        ErrorKind::ResourceLimit
    );
}

#[test]
fn shape_outline_width_follows_pcbnew_load_defaults() {
    // kicad-cli 10.0.5 `pcb upgrade`: an unfilled shape stored with a width
    // that is not positive gets 0.1 mm; a filled one keeps it and draws no
    // outline.
    for (shape, expected) in [
        (
            r#"(gr_line (start 0 0) (end 1 0) (stroke (width 0) (type solid)) (layer "F.SilkS"))"#,
            0.1,
        ),
        (
            r#"(gr_line (start 0 0) (end 1 0) (stroke (width -0.000001) (type solid)) (layer "F.SilkS"))"#,
            0.1,
        ),
        (
            r#"(gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 1)) (stroke (width -0.000001) (type solid)) (fill solid) (layer "B.SilkS"))"#,
            0.0,
        ),
        (
            r#"(gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 1)) (stroke (width 0) (type solid)) (fill hatch) (layer "F.SilkS"))"#,
            0.0,
        ),
        (
            r#"(gr_rect (start 0 0) (end 1 1) (stroke (width 0.2) (type solid)) (fill no) (layer "F.SilkS"))"#,
            0.2,
        ),
    ] {
        let source = format!("(kicad_pcb {shape})");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let graphic = view.graphics().next().unwrap().unwrap();
        let layer = graphic.layer.clone().unwrap();
        let width = graphic.effective_stroke_width_for_layer(&layer);
        assert!((width - expected).abs() < 1e-12, "{shape}: {width}");
    }
}
