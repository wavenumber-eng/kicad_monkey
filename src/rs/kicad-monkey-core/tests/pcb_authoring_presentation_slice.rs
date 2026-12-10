#[path = "support/source_authoring/presentation_readback.rs"]
mod readback;

use kicad_monkey_core::{
    AuthoredBoardText, AuthoredColor, AuthoredDimension, AuthoredDimensionArrowDirection,
    AuthoredDimensionFormat, AuthoredDimensionKind, AuthoredDimensionOrientation,
    AuthoredDimensionStyle, AuthoredDimensionText, AuthoredDimensionTextFrame,
    AuthoredDimensionTextPosition, AuthoredDimensionUnits, AuthoredDimensionUnitsFormat,
    AuthoredFootprint, AuthoredFootprintOccurrence, AuthoredFootprintProperty,
    AuthoredFootprintScalarProperty, AuthoredFootprintText, AuthoredGraphic,
    AuthoredGraphicGeometry, AuthoredLayer, AuthoredNet, AuthoredNetRef, AuthoredPcb,
    AuthoredPoint, AuthoredPolygonPoint, AuthoredStandaloneFootprint, AuthoredTextBox,
    AuthoredTextBoxGeometry, AuthoredTextEffects, AuthoredTextHorizontalJustification,
    AuthoredTextVerticalJustification, ErrorKind, FootprintLimits, FootprintView,
    PcbAuthoringLimits, PcbGraphicKind, PcbLimits, PcbPolygonPoint, PcbView, TextContour,
    TextPoint, TextRenderCache, TextRenderCachePolygon, read_text_render_cache_a0,
};

fn point(x_mm: f64, y_mm: f64) -> AuthoredPoint {
    AuthoredPoint { x_mm, y_mm }
}

fn uuid(value: u64) -> String {
    format!("00000000-0000-0000-0000-{value:012x}")
}

fn cache(text: &str, angle_degrees: f64) -> TextRenderCache {
    TextRenderCache {
        text: text.to_owned(),
        angle_degrees,
        polygons: vec![TextRenderCachePolygon {
            contours: vec![
                TextContour {
                    points: vec![
                        TextPoint { x: 1.0, y: 0.0 },
                        TextPoint { x: 2.25, y: 3.0 },
                        TextPoint { x: 4.0, y: 5.5 },
                    ],
                },
                TextContour {
                    points: vec![
                        TextPoint { x: 1.5, y: 1.0 },
                        TextPoint { x: 1.75, y: 1.5 },
                        TextPoint { x: 2.0, y: 1.0 },
                    ],
                },
            ],
        }],
    }
}

fn ttf_effects() -> AuthoredTextEffects {
    AuthoredTextEffects {
        face: Some("Arial".to_owned()),
        size_x_mm: 1.2,
        size_y_mm: 0.8,
        thickness_mm: Some(0.12),
        line_spacing: Some(1.1),
        bold: true,
        italic: true,
        color: None,
        horizontal_justify: AuthoredTextHorizontalJustification::Right,
        vertical_justify: AuthoredTextVerticalJustification::Top,
        mirrored: true,
        href: None,
    }
}

fn newstroke_effects() -> AuthoredTextEffects {
    AuthoredTextEffects {
        size_x_mm: 1.5,
        size_y_mm: 1.0,
        thickness_mm: Some(0.2),
        horizontal_justify: AuthoredTextHorizontalJustification::Left,
        vertical_justify: AuthoredTextVerticalJustification::Bottom,
        mirrored: true,
        ..AuthoredTextEffects::default()
    }
}

fn footprint() -> AuthoredFootprint {
    let mut footprint = AuthoredFootprint::new("Demo:Presentation");
    footprint.properties = vec![
        AuthoredFootprintProperty {
            name: "Reference".to_owned(),
            value: "R1".to_owned(),
            at: point(1.0, 2.0),
            angle_degrees: 15.0,
            layer: "B.SilkS".to_owned(),
            knockout: true,
            hidden: false,
            unlocked: true,
            effects: ttf_effects(),
            render_cache: Some(cache("R1", 15.0)),
            uuid: uuid(101),
            custom_properties: Default::default(),
        },
        AuthoredFootprintProperty {
            name: "Value".to_owned(),
            value: "Demo:Presentation".to_owned(),
            at: point(1.0, 4.0),
            angle_degrees: -20.0,
            layer: "B.Fab".to_owned(),
            knockout: false,
            hidden: true,
            unlocked: false,
            effects: newstroke_effects(),
            render_cache: None,
            uuid: uuid(102),
            custom_properties: Default::default(),
        },
    ];
    footprint.texts.push(AuthoredFootprintText {
        text: "NATIVE~{A}".to_owned(),
        at: point(-2.0, 3.0),
        angle_degrees: -30.0,
        layer: "B.SilkS".to_owned(),
        hidden: false,
        unlocked: true,
        knockout: true,
        effects: newstroke_effects(),
        render_cache: None,
        uuid: uuid(103),
        custom_properties: Default::default(),
    });
    footprint.text_boxes.push(AuthoredTextBox {
        text: "BOX".to_owned(),
        geometry: AuthoredTextBoxGeometry::Polygon {
            points: vec![
                point(-3.0, -2.0),
                point(3.0, -2.0),
                point(3.0, 2.0),
                point(-3.0, 2.0),
            ],
        },
        margins_mm: [0.1, 0.2, 0.3, 0.4],
        angle_degrees: 45.0,
        layer: "B.SilkS".to_owned(),
        locked: true,
        border: true,
        knockout: false,
        stroke_width_mm: 0.1,
        stroke_kind: "dash".to_owned(),
        effects: newstroke_effects(),
        render_cache: None,
        uuid: uuid(104),
        custom_properties: Default::default(),
    });
    footprint.graphics.extend(footprint_graphics());
    footprint
}

fn footprint_graphics() -> Vec<AuthoredGraphic> {
    let mut curve = curve_graphic();
    curve.layer = "B.SilkS".to_owned();
    curve.uuid = uuid(107);
    vec![
        AuthoredGraphic {
            geometry: AuthoredGraphicGeometry::Line {
                start: point(-4.0, 0.0),
                end: point(4.0, 0.0),
            },
            layer: "B.SilkS".to_owned(),
            net: None,
            locked: false,
            stroke_width_mm: 0.15,
            stroke_kind: "solid".to_owned(),
            fill: None,
            start_ending: None,
            end_ending: None,
            uuid: uuid(105),
            custom_properties: Default::default(),
        },
        AuthoredGraphic {
            geometry: AuthoredGraphicGeometry::Rect {
                start: point(-1.0, -1.0),
                end: point(1.0, 1.0),
            },
            layer: "B.SilkS".to_owned(),
            net: None,
            locked: false,
            stroke_width_mm: 0.0,
            stroke_kind: "solid".to_owned(),
            fill: Some("solid".to_owned()),
            start_ending: None,
            end_ending: None,
            uuid: uuid(106),
            custom_properties: Default::default(),
        },
        curve,
    ]
}

fn layers() -> Vec<AuthoredLayer> {
    [
        (0, "F.Cu", "signal"),
        (2, "B.Cu", "signal"),
        (7, "B.SilkS", "user"),
        (5, "F.SilkS", "user"),
        (33, "B.Fab", "user"),
        (35, "F.Fab", "user"),
        (25, "Edge.Cuts", "user"),
    ]
    .into_iter()
    .map(|(ordinal, name, kind)| AuthoredLayer {
        ordinal,
        name: name.to_owned(),
        kind: kind.to_owned(),
        user_name: None,
    })
    .collect()
}

fn curve_graphic() -> AuthoredGraphic {
    AuthoredGraphic {
        geometry: AuthoredGraphicGeometry::Curve {
            points: [
                point(1.0, 2.0),
                point(3.0, 4.0),
                point(5.0, 6.0),
                point(7.0, 8.0),
            ],
        },
        layer: "Edge.Cuts".to_owned(),
        net: None,
        locked: false,
        stroke_width_mm: 0.1,
        stroke_kind: "default".to_owned(),
        fill: None,
        start_ending: None,
        end_ending: None,
        uuid: uuid(205),
        custom_properties: Default::default(),
    }
}

fn dimension_style(keep_text_aligned: bool) -> AuthoredDimensionStyle {
    AuthoredDimensionStyle {
        thickness_mm: 0.15,
        arrow_length_mm: 1.27,
        text_position: AuthoredDimensionTextPosition::Outside,
        extension_offset_mm: 0.5,
        keep_text_aligned,
    }
}

fn dimension_text(text: &str, at: AuthoredPoint, angle_degrees: f64) -> AuthoredDimensionText {
    AuthoredDimensionText {
        text: text.to_owned(),
        at,
        angle_degrees,
        knockout: false,
        effects: newstroke_effects(),
        render_cache: None,
    }
}

/// One dimension of each kind KiCad 10 saves.
fn dimensions() -> Vec<AuthoredDimension> {
    vec![
        AuthoredDimension {
            kind: AuthoredDimensionKind::Aligned {
                height_mm: 2.5,
                extension_height_mm: 0.58642,
                arrow_direction: AuthoredDimensionArrowDirection::Inward,
            },
            layer: "F.Fab".to_owned(),
            locked: true,
            uuid: uuid(501),
            start: point(10.0, 10.0),
            end: point(20.0, 15.0),
            format: Some(AuthoredDimensionFormat {
                prefix: "L=".to_owned(),
                units_format: AuthoredDimensionUnitsFormat::ParenSuffix,
                precision: 2,
                suppress_zeroes: true,
                ..AuthoredDimensionFormat::default()
            }),
            style: dimension_style(true),
            text: Some(dimension_text("L=11.18 (mm)", point(14.0, 9.0), 0.0)),
            custom_properties: Default::default(),
        },
        AuthoredDimension {
            kind: AuthoredDimensionKind::Orthogonal {
                height_mm: -4.0,
                extension_height_mm: 0.5,
                arrow_direction: AuthoredDimensionArrowDirection::Outward,
                orientation: AuthoredDimensionOrientation::Vertical,
            },
            layer: "F.Fab".to_owned(),
            locked: false,
            uuid: uuid(502),
            start: point(0.0, 0.0),
            end: point(30.0, -5.0),
            format: Some(AuthoredDimensionFormat {
                units: AuthoredDimensionUnits::Inch,
                units_format: AuthoredDimensionUnitsFormat::NoSuffix,
                precision: 7,
                override_value: Some("REF".to_owned()),
                ..AuthoredDimensionFormat::default()
            }),
            style: AuthoredDimensionStyle {
                text_position: AuthoredDimensionTextPosition::Manual,
                ..dimension_style(false)
            },
            text: Some(AuthoredDimensionText {
                knockout: true,
                effects: ttf_effects(),
                render_cache: Some(cache("REF", 90.0)),
                ..dimension_text("REF", point(34.0, -2.5), 90.0)
            }),
            custom_properties: Default::default(),
        },
        AuthoredDimension {
            kind: AuthoredDimensionKind::Leader {
                text_frame: AuthoredDimensionTextFrame::Circle,
            },
            layer: "F.Fab".to_owned(),
            locked: false,
            uuid: uuid(503),
            start: point(5.0, 5.0),
            end: point(8.0, 2.0),
            format: Some(AuthoredDimensionFormat::default()),
            style: dimension_style(true),
            text: Some(dimension_text("NOTE", point(12.0, 2.0), 0.0)),
            custom_properties: Default::default(),
        },
        AuthoredDimension {
            kind: AuthoredDimensionKind::Center,
            layer: "F.Fab".to_owned(),
            locked: false,
            uuid: uuid(504),
            start: point(40.0, 40.0),
            end: point(41.0, 41.0),
            format: None,
            style: dimension_style(true),
            text: None,
            custom_properties: Default::default(),
        },
        radial_dimension(),
    ]
}

fn radial_dimension() -> AuthoredDimension {
    AuthoredDimension {
        kind: AuthoredDimensionKind::Radial {
            leader_length_mm: 3.0,
        },
        layer: "F.Fab".to_owned(),
        locked: true,
        uuid: uuid(505),
        start: point(40.0, 40.0),
        end: point(43.0, 44.0),
        format: Some(AuthoredDimensionFormat {
            prefix: "R".to_owned(),
            units: AuthoredDimensionUnits::Automatic,
            ..AuthoredDimensionFormat::default()
        }),
        style: AuthoredDimensionStyle {
            text_position: AuthoredDimensionTextPosition::Inline,
            ..dimension_style(true)
        },
        text: Some(dimension_text("R5.0000 mm", point(46.0, 44.0), 0.0)),
        custom_properties: Default::default(),
    }
}

fn board_circle_graphic() -> AuthoredGraphic {
    AuthoredGraphic {
        geometry: AuthoredGraphicGeometry::Circle {
            center: point(10.0, 10.0),
            end: point(12.0, 10.0),
        },
        layer: "B.SilkS".to_owned(),
        net: None,
        locked: true,
        stroke_width_mm: 0.0,
        stroke_kind: "solid".to_owned(),
        fill: Some("solid".to_owned()),
        start_ending: None,
        end_ending: None,
        uuid: uuid(201),
        custom_properties: Default::default(),
    }
}

fn board() -> AuthoredPcb {
    let mut rotated_footprint = footprint();
    rotated_footprint.text_boxes.clear();
    let mut boxed_footprint = footprint();
    boxed_footprint.properties.clear();
    boxed_footprint.texts.clear();
    boxed_footprint.graphics.clear();
    boxed_footprint.text_boxes[0].uuid = uuid(304);
    AuthoredPcb {
        layers: layers(),
        graphics: vec![board_circle_graphic(), curve_graphic()],
        texts: vec![
            AuthoredBoardText {
                text: "BOARD-TTF".to_owned(),
                at: point(15.0, 10.0),
                angle_degrees: 90.0,
                layer: "F.SilkS".to_owned(),
                locked: true,
                knockout: false,
                effects: ttf_effects(),
                render_cache: Some(cache("BOARD-TTF", 90.0)),
                uuid: uuid(202),
                custom_properties: Default::default(),
            },
            AuthoredBoardText {
                text: "BOARD-NATIVE".to_owned(),
                at: point(15.0, 15.0),
                angle_degrees: -45.0,
                layer: "B.SilkS".to_owned(),
                locked: false,
                knockout: true,
                effects: newstroke_effects(),
                render_cache: None,
                uuid: uuid(203),
                custom_properties: Default::default(),
            },
        ],
        text_boxes: vec![AuthoredTextBox {
            text: "BOARD-BOX".to_owned(),
            geometry: AuthoredTextBoxGeometry::Rectangle {
                start: point(20.0, 10.0),
                end: point(28.0, 14.0),
            },
            margins_mm: [0.1; 4],
            angle_degrees: 30.0,
            layer: "B.SilkS".to_owned(),
            locked: true,
            border: false,
            knockout: true,
            stroke_width_mm: 0.12,
            stroke_kind: "solid".to_owned(),
            effects: newstroke_effects(),
            render_cache: None,
            uuid: uuid(204),
            custom_properties: Default::default(),
        }],
        footprints: vec![
            AuthoredFootprintOccurrence {
                footprint: rotated_footprint,
                layer: "B.Cu".to_owned(),
                at: point(30.0, 20.0),
                angle_degrees: 135.0,
                scale: None,
                uuid: uuid(200),
                locked: false,
                placement_path: None,
                placement_sheet_name: None,
                placement_sheet_file: None,
            },
            AuthoredFootprintOccurrence {
                footprint: boxed_footprint,
                layer: "F.Cu".to_owned(),
                at: point(50.0, 20.0),
                angle_degrees: 0.0,
                scale: None,
                uuid: uuid(300),
                locked: false,
                placement_path: None,
                placement_sheet_name: None,
                placement_sheet_file: None,
            },
        ],
        dimensions: dimensions(),
        ..AuthoredPcb::default()
    }
}

fn standalone() -> AuthoredStandaloneFootprint {
    let mut value = AuthoredStandaloneFootprint::new("Demo_Presentation", "F.Cu");
    value.footprint = footprint();
    value.footprint.name = "Demo_Presentation".to_owned();
    value.footprint.text_boxes[0].locked = false;
    value.footprint.text_boxes[0].geometry = AuthoredTextBoxGeometry::Rectangle {
        start: point(-3.0, -2.0),
        end: point(3.0, 2.0),
    };
    value
}

fn publish(name: &str, source: &str) {
    let Some(directory) = std::env::var_os("KM_PRESENTATION_OUTPUT_DIR") else {
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    std::fs::create_dir_all(&directory).expect("create presentation oracle directory");
    std::fs::write(directory.join(name), source).expect("write presentation source");
}

fn cache_from_range(source: &str, range: std::ops::Range<usize>) -> TextRenderCache {
    read_text_render_cache_a0(&source.as_bytes()[range]).expect("typed cache readback")
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1.0e-12,
        "{actual} != {expected}"
    );
}

#[test]
fn authored_board_and_footprint_presentation_round_trip_exactly() {
    let board_document = board()
        .to_document(PcbAuthoringLimits::default())
        .expect("presentation board");
    publish("native-presentation.kicad_pcb", board_document.source());
    readback::assert_board_graphics(&board_document);
    readback::assert_placed_presentation(&board_document);
    readback::assert_board_dimensions(&board_document, &dimensions());
    let footprint_document = standalone()
        .to_document(PcbAuthoringLimits::default())
        .expect("presentation footprint");
    publish("Demo_Presentation.kicad_mod", footprint_document.source());
    readback::assert_standalone_presentation(&footprint_document);

    let mut disabled_editor_layer = board();
    disabled_editor_layer.footprints[0].footprint.graphics[0].layer = "User.7".to_owned();
    disabled_editor_layer.footprints[0].footprint.properties[0].layer = "User.7".to_owned();
    let source = disabled_editor_layer
        .canonical_text(PcbAuthoringLimits::default())
        .expect("footprint presentation may use a known disabled editor layer");
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    assert!(!view.layers().any(|layer| layer.unwrap().name == "User.7"));
    assert!(source.contains("(layer \"User.7\")"));
    assert!(source.contains("(layer \"User.7\" knockout)"));

    let mut disabled_standard_presentation_layer = board();
    disabled_standard_presentation_layer.footprints[0]
        .footprint
        .graphics[0]
        .layer = "F.Mask".to_owned();
    disabled_standard_presentation_layer.footprints[0]
        .footprint
        .properties[0]
        .layer = "F.Mask".to_owned();
    disabled_standard_presentation_layer
        .canonical_text(PcbAuthoringLimits::default())
        .expect("footprint presentation may use a known disabled standard layer");

    let mut invalid_board_layer = board();
    invalid_board_layer.graphics[0].layer = "User.7".to_owned();
    assert_eq!(
        invalid_board_layer
            .canonical_text(PcbAuthoringLimits::default())
            .unwrap_err()
            .kind,
        ErrorKind::InvalidBuildValue
    );
}

#[test]
fn copper_graphic_net_roundtrips_by_name_and_requires_the_board_binding() {
    let mut value = board();
    let copper_uuid = uuid(401);
    value.nets.push(AuthoredNet {
        code: 1,
        name: "GND".to_owned(),
    });
    value.graphics.push(AuthoredGraphic {
        geometry: AuthoredGraphicGeometry::Polygon {
            points: vec![
                point(1.0, 1.0).into(),
                AuthoredPolygonPoint::Arc {
                    start: point(1.0, 1.0),
                    mid: point(2.0, 0.5),
                    end: point(3.0, 1.0),
                },
                point(2.0, 2.0).into(),
            ],
        },
        layer: "F.Cu".to_owned(),
        net: Some(AuthoredNetRef {
            code: 1,
            name: "GND".to_owned(),
        }),
        locked: false,
        stroke_width_mm: 0.0,
        stroke_kind: "solid".to_owned(),
        fill: Some("solid".to_owned()),
        start_ending: None,
        end_ending: None,
        uuid: copper_uuid.clone(),
        custom_properties: Default::default(),
    });
    let source = value
        .canonical_text(PcbAuthoringLimits::default())
        .expect("net-bearing copper graphic");
    assert!(source.contains("(net \"GND\")"));
    let graphics = PcbView::parse(&source, PcbLimits::default())
        .unwrap()
        .graphics()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let copper = graphics
        .iter()
        .find(|graphic| graphic.uuid.as_deref() == Some(copper_uuid.as_str()))
        .unwrap();
    assert_eq!(
        copper.net.as_ref().and_then(|net| net.name.as_deref()),
        Some("GND")
    );
    assert!(matches!(
        copper.polygon_points[1],
        PcbPolygonPoint::Arc { .. }
    ));

    let mut mismatched = value.clone();
    mismatched
        .graphics
        .last_mut()
        .unwrap()
        .net
        .as_mut()
        .unwrap()
        .name = "OTHER".to_owned();
    assert_eq!(
        mismatched
            .canonical_text(PcbAuthoringLimits::default())
            .unwrap_err()
            .kind,
        ErrorKind::InvalidBuildValue
    );
    let mut non_copper = value;
    non_copper.graphics.last_mut().unwrap().layer = "F.SilkS".to_owned();
    assert_eq!(
        non_copper
            .canonical_text(PcbAuthoringLimits::default())
            .unwrap_err()
            .kind,
        ErrorKind::InvalidBuildValue
    );
}

#[test]
fn stale_or_newstroke_render_caches_and_invalid_effects_fail_before_emission() {
    for (fill, width) in [
        (None, 0.0),
        (Some("none"), 0.0),
        (Some("solid"), -0.1),
        (Some("solid"), f64::NAN),
    ] {
        let mut invalid = board();
        invalid.graphics[0].fill = fill.map(str::to_owned);
        invalid.graphics[0].stroke_width_mm = width;
        assert_eq!(
            invalid
                .canonical_text(PcbAuthoringLimits::default())
                .expect_err("lossy or invalid graphic width")
                .kind,
            ErrorKind::InvalidBuildValue
        );
    }
    let mut stale_text = standalone();
    stale_text.footprint.properties[0]
        .render_cache
        .as_mut()
        .expect("cache")
        .text = "stale".to_owned();

    let mut stale_angle = standalone();
    stale_angle.footprint.properties[0]
        .render_cache
        .as_mut()
        .expect("cache")
        .angle_degrees = 0.0;

    let mut newstroke_cache = standalone();
    newstroke_cache.footprint.texts[0].render_cache = Some(cache("NATIVE~{A}", -30.0));

    let mut invalid_color = standalone();
    invalid_color.footprint.properties[0].effects.color = Some(AuthoredColor {
        red: 10,
        green: 20,
        blue: 30,
        alpha: 0.5,
    });

    let mut unsupported_href = standalone();
    unsupported_href.footprint.properties[0].effects.href =
        Some("https://example.invalid/native".to_owned());

    let mut discarded_standalone_lock = standalone();
    discarded_standalone_lock.footprint.text_boxes[0].locked = true;

    let mut rotated_text_box = board();
    rotated_text_box.footprints[1].angle_degrees = 45.0;

    let mut transformed_overflow = board();
    transformed_overflow.footprints[0].at.x_mm = f64::MAX;
    transformed_overflow.footprints[0].angle_degrees = 0.0;
    transformed_overflow.footprints[0].footprint.properties[0]
        .render_cache
        .as_mut()
        .expect("cache")
        .polygons[0]
        .contours[0]
        .points[0]
        .x = f64::MAX;

    let mut hidden_standalone_text = standalone();
    hidden_standalone_text.footprint.texts[0].hidden = true;

    let mut hidden_embedded_text = board();
    hidden_embedded_text.footprints[0].footprint.texts[0].hidden = true;

    for value in [
        stale_text,
        stale_angle,
        newstroke_cache,
        invalid_color,
        unsupported_href,
        discarded_standalone_lock,
    ] {
        let error = value
            .canonical_text(PcbAuthoringLimits::default())
            .expect_err("invalid presentation source");
        assert_eq!(error.kind, ErrorKind::InvalidBuildValue);
    }
    let error = transformed_overflow
        .canonical_text(PcbAuthoringLimits::default())
        .expect_err("overflowing occurrence cache transform");
    assert_eq!(error.kind, ErrorKind::InvalidBuildValue);
    // Hidden user text is valid source (KiCad 10 shows it as a property when
    // it loads the board): it is written hidden.
    let written = hidden_standalone_text
        .canonical_text(PcbAuthoringLimits::default())
        .expect("hidden standalone user text");
    assert!(written.contains("(hide yes)"), "{written}");
    let written = hidden_embedded_text
        .canonical_text(PcbAuthoringLimits::default())
        .expect("hidden embedded user text");
    assert!(written.contains("(hide yes)"), "{written}");
    let error = rotated_text_box
        .canonical_text(PcbAuthoringLimits::default())
        .expect_err("rotated embedded text-box loss");
    assert_eq!(error.kind, ErrorKind::InvalidBuildValue);
}

#[test]
fn footprint_cache_realization_uses_resolved_text_keep_upright_and_carrier_frames() {
    let mut value = board();
    let reference = &mut value.footprints[0].footprint.properties[0];
    reference.value = "${Value}".to_owned();
    reference.angle_degrees = 180.0;
    reference.unlocked = false;
    reference.render_cache = Some(cache("Demo:Presentation", 0.0));
    let text_box = &mut value.footprints[1].footprint.text_boxes[0];
    text_box.effects = ttf_effects();
    text_box.render_cache = Some(cache("BOX", 45.0));

    let document = value
        .to_document(PcbAuthoringLimits::default())
        .expect("resolved and carrier-aware caches");
    let view = document.view().expect("authored cache board");
    let property = view
        .footprint_properties()
        .next()
        .expect("reference property")
        .expect("typed reference property");
    let property_cache = cache_from_range(
        document.source(),
        property.render_cache_range.expect("property cache range"),
    );
    assert_eq!(property_cache.text, "Demo:Presentation");
    assert_eq!(property_cache.angle_degrees, 0.0);
    assert_close(
        property_cache.polygons[0].contours[0].points[0].x,
        30.70710678118655,
    );
    assert_close(
        property_cache.polygons[0].contours[0].points[0].y,
        15.878679656440358,
    );

    let text_box = view
        .footprint_text_boxes()
        .next()
        .expect("footprint text box")
        .expect("typed footprint text box");
    let text_box_cache = cache_from_range(
        document.source(),
        text_box.render_cache_range.expect("text-box cache range"),
    );
    assert_eq!(text_box_cache.text, "BOX");
    assert_eq!(text_box_cache.angle_degrees, 45.0);
    assert_close(text_box_cache.polygons[0].contours[0].points[0].x, 51.0);
    assert_close(text_box_cache.polygons[0].contours[0].points[0].y, 20.0);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "integration test checks legacy footprint alias cache validation across fragment and board paths"
)]
fn whole_legacy_footprint_alias_caches_share_fragment_and_board_source_validation() {
    for (alias, name) in [("%R", "Reference"), ("%V", "Value")] {
        for display in ["U2", ""] {
            let mut value = board();
            let footprint = &mut value.footprints[0].footprint;
            footprint.properties.clear();
            footprint.graphics.clear();
            footprint.scalar_properties = vec![AuthoredFootprintScalarProperty {
                name: name.to_owned(),
                value: display.to_owned(),
            }];
            let text = &mut footprint.texts[0];
            text.text = alias.to_owned();
            text.effects = ttf_effects();
            text.render_cache = Some(cache(display, text.angle_degrees));
            let before = value.clone();
            let source = value.canonical_text(PcbAuthoringLimits::default()).unwrap();
            let fragment = value.footprints[0]
                .canonical_text(PcbAuthoringLimits::default())
                .unwrap();
            let row = PcbView::parse(&source, PcbLimits::default())
                .unwrap()
                .footprints()
                .next()
                .unwrap()
                .unwrap();
            assert_eq!(
                kicad_monkey_core::sexpr::parse(&fragment).unwrap(),
                kicad_monkey_core::sexpr::parse(&source[row.source_range]).unwrap()
            );
            assert!(fragment.contains(&format!("(fp_text user \"{alias}\"")));
            assert!(fragment.contains(&format!("(render_cache \"{display}\" -30")));
            assert_eq!(value, before);

            for damage in ["scalar", "cache", "missing", "angle"] {
                let mut invalid = value.clone();
                let footprint = &mut invalid.footprints[0].footprint;
                match damage {
                    "scalar" => footprint.scalar_properties[0].value = "changed".to_owned(),
                    "cache" => {
                        footprint.texts[0].render_cache.as_mut().unwrap().text = "stale".to_owned()
                    }
                    "missing" => footprint.scalar_properties.clear(),
                    "angle" => {
                        footprint.texts[0]
                            .render_cache
                            .as_mut()
                            .unwrap()
                            .angle_degrees += 1.0
                    }
                    _ => unreachable!(),
                }
                assert_eq!(
                    invalid
                        .canonical_text(PcbAuthoringLimits::default())
                        .unwrap_err()
                        .kind,
                    ErrorKind::InvalidBuildValue,
                    "{alias}/{display}/{damage}"
                );
                assert_eq!(
                    invalid.footprints[0]
                        .canonical_text(PcbAuthoringLimits::default())
                        .unwrap_err()
                        .kind,
                    ErrorKind::InvalidBuildValue,
                    "fragment {alias}/{display}/{damage}"
                );
            }
            for literal in ["%r", "%v", "%R/%V", "prefix %R", "%X"] {
                let mut literal_value = value.clone();
                let text = &mut literal_value.footprints[0].footprint.texts[0];
                text.text = literal.to_owned();
                text.render_cache.as_mut().unwrap().text = literal.to_owned();
                literal_value
                    .canonical_text(PcbAuthoringLimits::default())
                    .unwrap();
                literal_value.footprints[0]
                    .canonical_text(PcbAuthoringLimits::default())
                    .unwrap();
                literal_value.footprints[0].footprint.texts[0]
                    .render_cache
                    .as_mut()
                    .unwrap()
                    .text = "U2".to_owned();
                assert!(
                    literal_value
                        .canonical_text(PcbAuthoringLimits::default())
                        .is_err()
                );
                assert!(
                    literal_value.footprints[0]
                        .canonical_text(PcbAuthoringLimits::default())
                        .is_err()
                );
            }
        }
    }
    // The fp_text alias rule does not rewrite arbitrary graphical property values.
    let mut property = board();
    property.footprints[0].footprint.properties[1].effects = ttf_effects();
    property.footprints[0].footprint.properties[1].value = "%R".to_owned();
    property.footprints[0].footprint.properties[1].render_cache = Some(cache("%R", -20.0));
    property
        .canonical_text(PcbAuthoringLimits::default())
        .unwrap();
    property.footprints[0].footprint.properties[1]
        .render_cache
        .as_mut()
        .unwrap()
        .text = "R1".to_owned();
    assert!(
        property
            .canonical_text(PcbAuthoringLimits::default())
            .is_err()
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "integration test checks cache rejection across unresolved and mismatched realization contexts"
)]
fn footprint_cache_validation_rejects_unresolved_or_wrong_realization_context() {
    let mut unresolved = board();
    unresolved.footprints[0].footprint.properties[0].value = "${MISSING}".to_owned();
    unresolved.footprints[0].footprint.properties[0]
        .render_cache
        .as_mut()
        .expect("cache")
        .text = "${MISSING}".to_owned();
    assert_eq!(
        unresolved
            .canonical_text(PcbAuthoringLimits::default())
            .expect_err("unresolved cached footprint variable")
            .kind,
        ErrorKind::InvalidBuildValue
    );

    let mut locked_raw_angle = board();
    let reference = &mut locked_raw_angle.footprints[0].footprint.properties[0];
    reference.angle_degrees = 180.0;
    reference.unlocked = false;
    reference
        .render_cache
        .as_mut()
        .expect("cache")
        .angle_degrees = 180.0;
    assert_eq!(
        locked_raw_angle
            .canonical_text(PcbAuthoringLimits::default())
            .expect_err("locked raw cache angle")
            .kind,
        ErrorKind::InvalidBuildValue
    );

    let mut standalone_locked = standalone();
    let reference = &mut standalone_locked.footprint.properties[0];
    reference.angle_degrees = 180.0;
    reference.unlocked = false;
    reference
        .render_cache
        .as_mut()
        .expect("cache")
        .angle_degrees = 0.0;
    standalone_locked
        .canonical_text(PcbAuthoringLimits::default())
        .expect("standalone locked cache folds 180 degrees to zero");

    let mut standalone_raw_angle = standalone_locked;
    standalone_raw_angle.footprint.properties[0]
        .render_cache
        .as_mut()
        .expect("cache")
        .angle_degrees = 180.0;
    assert_eq!(
        standalone_raw_angle
            .canonical_text(PcbAuthoringLimits::default())
            .expect_err("standalone locked raw cache angle")
            .kind,
        ErrorKind::InvalidBuildValue
    );

    let mut unresolved_board = board();
    unresolved_board.texts[0].text = "${PROJECT}".to_owned();
    unresolved_board.texts[0]
        .render_cache
        .as_mut()
        .expect("cache")
        .text = "resolved".to_owned();
    let resolved_source = unresolved_board
        .canonical_text(PcbAuthoringLimits::default())
        .expect("board cache carries resolved display text for a source variable");
    let resolved_view = PcbView::parse(&resolved_source, PcbLimits::default()).unwrap();
    let _resolved_graphic = resolved_view
        .graphics()
        .find(|graphic| {
            graphic
                .as_ref()
                .is_ok_and(|graphic| graphic.text.as_deref() == Some("${PROJECT}"))
        })
        .unwrap()
        .unwrap();
    assert!(resolved_source.contains("(render_cache \"resolved\" 90"));

    unresolved_board.texts[0]
        .render_cache
        .as_mut()
        .expect("cache")
        .text = "${PROJECT}".to_owned();
    assert_eq!(
        unresolved_board
            .canonical_text(PcbAuthoringLimits::default())
            .expect_err("cache display text remains unresolved")
            .kind,
        ErrorKind::InvalidBuildValue
    );

    for (angle, unlocked, cache_angle) in [
        (180.0, false, 0.0),
        (91.0, false, -89.0),
        (180.0, true, 180.0),
    ] {
        let mut angle_case = board();
        let property = &mut angle_case.footprints[0].footprint.properties[0];
        property.angle_degrees = angle;
        property.unlocked = unlocked;
        property
            .render_cache
            .as_mut()
            .expect("property cache")
            .angle_degrees = cache_angle;
        angle_case
            .canonical_text(PcbAuthoringLimits::default())
            .expect("property keep-upright cache angle");

        let mut text_case = board();
        let text = &mut text_case.footprints[0].footprint.texts[0];
        text.angle_degrees = angle;
        text.unlocked = unlocked;
        text.effects = ttf_effects();
        text.render_cache = Some(cache("NATIVE~{A}", cache_angle));
        text_case
            .canonical_text(PcbAuthoringLimits::default())
            .expect("user-text keep-upright cache angle");
    }
}

#[test]
fn presentation_points_obey_an_exact_aggregate_limit() {
    let exact = PcbAuthoringLimits {
        max_points: 19,
        ..PcbAuthoringLimits::default()
    };
    standalone()
        .canonical_text(exact)
        .expect("exact presentation point limit");
    let error = standalone()
        .canonical_text(PcbAuthoringLimits {
            max_points: 18,
            ..PcbAuthoringLimits::default()
        })
        .expect_err("one-under presentation point limit");
    assert_eq!(error.kind, ErrorKind::ResourceLimit);
}

#[test]
fn scalar_footprint_properties_remain_non_graphical() {
    let mut value = AuthoredStandaloneFootprint::new("scalar", "F.Cu");
    value
        .footprint
        .scalar_properties
        .push(AuthoredFootprintScalarProperty {
            name: "Reference".into(),
            value: "U1".into(),
        });
    let source = value.canonical_text(PcbAuthoringLimits::default()).unwrap();
    let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
    let property = view.properties().next().unwrap().unwrap();
    assert_eq!(
        (property.name.as_ref(), property.value.as_ref()),
        ("Reference", "U1")
    );
    let graphical = view.graphical_properties().next().unwrap().unwrap();
    assert!(!graphical.graphical);
    assert!(!source.contains("(at "));
    assert!(!source.contains("(uuid "));
}

#[test]
fn actual_board_text_fragment_keeps_catalogue_cache_identity_and_limits_guards() {
    let input = board();
    let before = input.clone();
    let value = &input.texts[0];
    let text = value
        .canonical_text(&input.layers, PcbAuthoringLimits::default())
        .unwrap();
    let source = format!("(kicad_pcb {text})");
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    let parsed = view.graphics().next().unwrap().unwrap();
    assert_eq!(parsed.text.as_deref(), Some("BOARD-TTF"));
    assert!(text.contains("(render_cache \"BOARD-TTF\" 90"));
    assert_eq!(parsed.layer.as_deref(), Some("F.SilkS"));
    assert_eq!(parsed.uuid.as_deref(), Some(value.uuid.as_str()));
    assert_eq!(input, before);
    assert!(
        value
            .canonical_text(&[], PcbAuthoringLimits::default())
            .is_err()
    );
    let mut invalid = value.clone();
    invalid.uuid = "invalid".into();
    assert!(
        invalid
            .canonical_text(&input.layers, PcbAuthoringLimits::default())
            .is_err()
    );
    let mut invalid = value.clone();
    invalid.at.x_mm = f64::NAN;
    assert!(
        invalid
            .canonical_text(&input.layers, PcbAuthoringLimits::default())
            .is_err()
    );
    let mut invalid = value.clone();
    invalid.render_cache.as_mut().unwrap().angle_degrees += 1.;
    assert!(
        invalid
            .canonical_text(&input.layers, PcbAuthoringLimits::default())
            .is_err()
    );
    assert!(
        value
            .canonical_text(
                &input.layers,
                PcbAuthoringLimits {
                    max_output_bytes: 1,
                    ..Default::default()
                }
            )
            .is_err()
    );
}
