use super::*;

pub(super) fn assert_board_graphics(board_document: &kicad_monkey_core::PcbDocument) {
    let board_view = board_document.view().expect("board view");
    let board_graphics = board_view
        .graphics()
        .collect::<Result<Vec<_>, _>>()
        .expect("board graphics");
    assert_eq!(
        board_graphics
            .iter()
            .map(|graphic| graphic.kind)
            .collect::<Vec<_>>(),
        [
            PcbGraphicKind::Circle,
            PcbGraphicKind::Curve,
            PcbGraphicKind::Text,
            PcbGraphicKind::Text,
            PcbGraphicKind::TextBox,
        ]
    );
    assert_eq!(board_graphics[0].layer.as_deref(), Some("B.SilkS"));
    assert_eq!(board_graphics[0].stroke_width, Some(0.0));
    assert_eq!(board_graphics[0].fill.as_deref(), Some("solid"));
    assert!(board_graphics[0].locked);
    assert_eq!(
        board_graphics[1]
            .points
            .iter()
            .map(|point| (point.x, point.y))
            .collect::<Vec<_>>(),
        [(1.0, 2.0), (3.0, 4.0), (5.0, 6.0), (7.0, 8.0)]
    );
    let footprint_graphics = board_view
        .footprint_graphics()
        .collect::<Result<Vec<_>, _>>()
        .expect("footprint graphics");
    assert_eq!(footprint_graphics[1].graphic.stroke_width, Some(0.0));
    assert_eq!(footprint_graphics[1].graphic.fill.as_deref(), Some("solid"));
    assert!(!footprint_graphics[1].graphic.locked);
    assert_eq!(footprint_graphics[2].graphic.kind, PcbGraphicKind::Curve);
    assert_eq!(
        footprint_graphics[2]
            .graphic
            .points
            .iter()
            .map(|point| (point.x, point.y))
            .collect::<Vec<_>>(),
        [(1.0, 2.0), (3.0, 4.0), (5.0, 6.0), (7.0, 8.0)]
    );
    assert_eq!(board_graphics[2].text.as_deref(), Some("BOARD-TTF"));
    assert_eq!(board_graphics[3].at.expect("native text position").x, 15.0);
    assert_eq!(board_graphics[4].border, Some(false));
}

pub(super) fn assert_placed_presentation(board_document: &kicad_monkey_core::PcbDocument) {
    let board_view = board_document.view().expect("board view");
    let board_properties = board_view
        .footprint_properties()
        .collect::<Result<Vec<_>, _>>()
        .expect("board footprint properties");
    assert_eq!(board_properties[0].name, "Reference");
    assert_eq!(board_properties[0].layer, "B.SilkS");
    assert!(board_properties[0].unlocked);
    assert_eq!(
        board_properties[0].effects.font.face.as_deref(),
        Some("Arial")
    );
    assert_eq!(board_properties[0].effects.font.line_spacing, Some(1.1));
    assert_eq!(
        board_properties[0].effects.justify,
        ["right", "top", "mirror"]
    );
    let occurrence_cache = cache_from_range(
        board_document.source(),
        board_properties[0]
            .render_cache_range
            .clone()
            .expect("occurrence cache"),
    );
    assert_eq!(
        (
            occurrence_cache.text.as_str(),
            occurrence_cache.angle_degrees
        ),
        ("R1", 15.0)
    );
    let expected_board_points = [
        (30.707_106_781_186_55, 15.878_679_656_440_358),
        (31.957_106_781_186_553, 18.878_679_656_440_358),
        (33.707_106_781_186_55, 21.378_679_656_440_358),
        (31.207_106_781_186_553, 16.878_679_656_440_358),
        (31.457_106_781_186_553, 17.378_679_656_440_358),
        (31.707_106_781_186_553, 16.878_679_656_440_358),
    ];
    for (actual, expected) in occurrence_cache
        .polygons
        .iter()
        .flat_map(|polygon| &polygon.contours)
        .flat_map(|contour| &contour.points)
        .zip(expected_board_points)
    {
        assert_close(actual.x, expected.0);
        assert_close(actual.y, expected.1);
    }
    assert_placed_text_and_boxes(&board_view);
}

fn assert_placed_text_and_boxes(board_view: &kicad_monkey_core::PcbView<'_>) {
    let board_texts = board_view
        .footprint_texts()
        .collect::<Result<Vec<_>, _>>()
        .expect("board footprint texts");
    assert!(board_texts[0].knockout);
    assert!(board_texts[0].unlocked);
    assert_eq!(board_texts[0].effects.font.face, None);
    let board_boxes = board_view
        .footprint_text_boxes()
        .collect::<Result<Vec<_>, _>>()
        .expect("board footprint boxes");
    assert_eq!(board_boxes[0].margins, [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(
        board_boxes[0]
            .polygon_points
            .iter()
            .map(|point| (point.x, point.y))
            .collect::<Vec<_>>(),
        [(-3.0, -2.0), (3.0, -2.0), (3.0, 2.0), (-3.0, 2.0)]
    );
    assert_eq!(board_boxes[0].stroke_kind.as_deref(), Some("dash"));
    assert_eq!(board_boxes[0].border, Some(true));
}

pub(super) fn assert_standalone_presentation(
    footprint_document: &kicad_monkey_core::FootprintDocument,
) {
    let footprint_view = footprint_document.view().expect("footprint view");
    let properties = footprint_view
        .graphical_properties()
        .collect::<Result<Vec<_>, _>>()
        .expect("properties");
    let reference = &properties[0];
    assert_eq!(
        (reference.at_x, reference.at_y, reference.angle),
        (1.0, 2.0, 15.0)
    );
    assert_eq!(reference.effects.font.size_x, 1.2);
    assert_eq!(reference.effects.font.size_y, 0.8);
    assert_eq!(reference.effects.font.color, None);
    assert_eq!(reference.effects.href, None);
    assert!(reference.knockout);
    let reference_cache = cache_from_range(
        footprint_document.source(),
        reference
            .render_cache_range
            .clone()
            .expect("reference cache"),
    );
    assert_eq!(reference_cache, cache("R1", 15.0));

    let curve = footprint_view
        .graphics()
        .collect::<Result<Vec<_>, _>>()
        .expect("standalone graphics")
        .into_iter()
        .find(|graphic| graphic.kind == PcbGraphicKind::Curve)
        .expect("standalone footprint curve");
    assert_eq!(
        curve
            .points
            .iter()
            .map(|point| (point.x, point.y))
            .collect::<Vec<_>>(),
        [(1.0, 2.0), (3.0, 4.0), (5.0, 6.0), (7.0, 8.0)]
    );

    assert_standalone_text_and_boxes(&footprint_view);
}

/// Every authored dimension reads back field for field, in the forms KiCad
/// 10.0.8 writes (pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr.cpp:886-998).
#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "integration test readback helper verifies every authored dimension field against parsed board output"
)]
pub(super) fn assert_board_dimensions(
    board_document: &kicad_monkey_core::PcbDocument,
    authored: &[AuthoredDimension],
) {
    let view = board_document.view().expect("board view");
    let rows = view
        .dimensions()
        .collect::<Result<Vec<_>, _>>()
        .expect("board dimensions");
    assert_eq!(rows.len(), authored.len());
    for (index, (row, value)) in rows.iter().zip(authored).enumerate() {
        assert_eq!(row.kind, value.kind.source_token());
        assert_eq!(row.layer, value.layer);
        assert_eq!(row.locked, value.locked);
        assert_eq!(row.uuid.as_deref(), Some(value.uuid.as_str()));
        for (actual, expected) in row.points.iter().zip([value.start, value.end]) {
            assert_close(actual.x, expected.x_mm);
            assert_close(actual.y, expected.y_mm);
        }
        match &value.kind {
            AuthoredDimensionKind::Aligned {
                height_mm,
                extension_height_mm,
                arrow_direction,
            } => {
                assert_close(row.height, *height_mm);
                assert_close(row.style.extension_height, *extension_height_mm);
                assert_eq!(row.style.arrow_direction, arrow_direction.source_token());
                assert_eq!(row.orientation, None);
            }
            AuthoredDimensionKind::Orthogonal {
                height_mm,
                extension_height_mm,
                arrow_direction,
                orientation,
            } => {
                assert_close(row.height, *height_mm);
                assert_close(row.style.extension_height, *extension_height_mm);
                assert_eq!(row.style.arrow_direction, arrow_direction.source_token());
                assert_eq!(row.orientation, Some(orientation.source_code()));
            }
            AuthoredDimensionKind::Leader { text_frame } => {
                assert_eq!(row.style.text_frame, Some(text_frame.source_code()));
            }
            AuthoredDimensionKind::Center => assert_eq!(row.style.text_frame, None),
            AuthoredDimensionKind::Radial { leader_length_mm } => {
                assert_close(row.leader_length.expect("leader length"), *leader_length_mm);
            }
        }
        let format = value.format.clone().unwrap_or_default();
        assert_eq!(row.format.prefix, format.prefix);
        assert_eq!(row.format.suffix, format.suffix);
        assert_eq!(row.format.units, format.units.source_code());
        assert_eq!(row.format.units_format, format.units_format.source_code());
        assert_eq!(row.format.precision, format.precision);
        assert_eq!(row.format.override_value, format.override_value);
        assert_eq!(row.format.suppress_zeroes, format.suppress_zeroes);
        assert_close(row.style.thickness, value.style.thickness_mm);
        assert_close(row.style.arrow_length, value.style.arrow_length_mm);
        assert_close(row.style.extension_offset, value.style.extension_offset_mm);
        assert_eq!(
            row.style.text_position_mode,
            value.style.text_position.source_code()
        );
        assert_eq!(row.style.keep_text_aligned, value.style.keep_text_aligned);
        let text = view.dimension_text(index).expect("dimension text");
        match (&value.text, text) {
            (None, None) => {}
            (Some(expected), Some(actual)) => {
                assert_eq!(actual.text, expected.text);
                assert_close(actual.at.x, expected.at.x_mm);
                assert_close(actual.at.y, expected.at.y_mm);
                assert_close(actual.angle, expected.angle_degrees);
                assert_eq!(actual.layer, value.layer);
                assert_eq!(actual.knockout, expected.knockout);
                assert_eq!(actual.locked, value.locked);
                assert_eq!(actual.uuid.as_deref(), Some(value.uuid.as_str()));
                assert_eq!(actual.effects.font.face, expected.effects.face);
                assert_eq!(
                    actual.render_cache_range.is_some(),
                    expected.render_cache.is_some()
                );
            }
            (expected, actual) => panic!("dimension {index} text {expected:?} read as {actual:?}"),
        }
    }
    // KiCad's own field order, compared as trees: a center mark whole, and
    // a locked aligned dimension up to its text's effects.
    let source = board_document.source();
    let parse = |text: &str| kicad_monkey_core::sexpr::parse(text).expect("dimension tree");
    assert_eq!(
        parse(&source[rows[3].source_range.clone()]),
        parse(&format!(
            "(dimension (type center) (layer \"F.Fab\") (uuid \"{}\") (pts (xy 40 40) (xy 41 41)) \
             (style (thickness 0.15) (arrow_length 1.27) (text_position_mode 0) \
             (extension_offset 0.5) (keep_text_aligned yes)))",
            authored[3].uuid
        ))
    );
    let list = |tree: &kicad_monkey_core::sexpr::Sexp| match tree {
        kicad_monkey_core::sexpr::Sexp::List(values) => values.clone(),
        other => panic!("expected a list, read {other:?}"),
    };
    let mut aligned = list(&parse(&source[rows[0].source_range.clone()]));
    let mut text = list(&aligned.pop().expect("aligned dimension ends with its text"));
    text.truncate(6);
    assert_eq!(
        kicad_monkey_core::sexpr::Sexp::List(aligned),
        parse(&format!(
            "(dimension (type aligned) (locked yes) (layer \"F.Fab\") (uuid \"{0}\") \
             (pts (xy 10 10) (xy 20 15)) (height 2.5) \
             (format (prefix \"L=\") (suffix \"\") (units 2) (units_format 2) (precision 2) \
             (suppress_zeroes yes)) \
             (style (thickness 0.15) (arrow_length 1.27) (text_position_mode 0) \
             (arrow_direction inward) (extension_height 0.58642) (extension_offset 0.5) \
             (keep_text_aligned yes)))",
            authored[0].uuid
        ))
    );
    assert_eq!(
        kicad_monkey_core::sexpr::Sexp::List(text),
        parse(&format!(
            "(gr_text \"L=11.18 (mm)\" (locked yes) (at 14 9 0) (layer \"F.Fab\") (uuid \"{}\"))",
            authored[0].uuid
        ))
    );
}

fn assert_standalone_text_and_boxes(footprint_view: &kicad_monkey_core::FootprintView<'_>) {
    let texts = footprint_view
        .texts()
        .collect::<Result<Vec<_>, _>>()
        .expect("texts");
    assert_eq!(texts[0].text, "NATIVE~{A}");
    assert_eq!(texts[0].angle, -30.0);
    assert_eq!(texts[0].effects.font.face, None);
    assert_eq!(texts[0].effects.justify, ["left", "bottom", "mirror"]);
    assert!(texts[0].knockout);
    assert!(texts[0].render_cache_range.is_none());

    let boxes = footprint_view
        .text_boxes()
        .collect::<Result<Vec<_>, _>>()
        .expect("text boxes");
    assert_eq!((boxes[0].start_x, boxes[0].end_x), (-3.0, 3.0));
    assert!(!boxes[0].locked);
    assert_eq!(boxes[0].knockout, Some(false));
    assert!(boxes[0].render_cache_range.is_none());
}
