use cad_text_realization::{
    OUTLINE_FACE_SCALER, SUBSCRIPT_FACE_SCALER, SUBSCRIPT_VERTICAL_OFFSET_RATIO,
    SUPERSCRIPT_VERTICAL_OFFSET_RATIO, ShapingInput,
};
use kicad_monkey_core::{
    KICAD_TEXT_INTERLINE_FACTOR, KICAD_TEXT_OVERBAR_HEIGHT_RATIO, KICAD_TEXT_TAB_WIDTH_FACTOR,
    TextBlockLayoutRequest, TextHorizontalAlignment, TextVerticalAlignment,
    generate_text_render_cache_block_hinted_a0, layout_text_block_hinted_a0,
};

const FONT_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../assets/fonts/kicad-stroke.ttf"
));

fn base_shaping(text: &str) -> ShapingInput {
    serde_json::from_value(serde_json::json!({
        "font_id": "kicad_stroke_regular",
        "font_sha256": "e12a1ae527c6089914db479f4a30d2b5ff2745953e27b5709d6b933f4be3b487",
        "face_index": 0,
        "text": text,
        "text_index_unit": "utf8_byte_offset",
        "direction": "left_to_right",
        "script": "Latn",
        "language": "en",
        "scale_x": 1000,
        "scale_y": 1000,
        "features": [],
        "variations": [],
        "buffer_properties": {
            "beginning_of_text": true,
            "end_of_text": true,
            "cluster_level": "monotone_graphemes",
            "default_ignorables": "normal",
            "do_not_insert_dotted_circle": false,
            "produce_unsafe_to_concat": false,
            "produce_safe_to_insert_tatweel": false
        }
    }))
    .expect("kicad-stroke shaping input")
}

fn request(shaping: &ShapingInput) -> TextBlockLayoutRequest<'_> {
    TextBlockLayoutRequest {
        shaping,
        size_x: 2.0,
        size_y: 2.0,
        position_x: 10.0,
        position_y: 20.0,
        angle_degrees: 0.0,
        mirrored: false,
        horizontal_alignment: TextHorizontalAlignment::Left,
        vertical_alignment: TextVerticalAlignment::Top,
        line_spacing: 1.0,
        stroke_width: 0.0,
        max_error: 2.0,
        fake_bold: false,
        fake_italic: false,
    }
}

#[test]
fn multiline_and_tabs_follow_kicad_block_metrics() {
    let single_shaping = base_shaping("S");
    let single = layout_text_block_hinted_a0(FONT_BYTES, request(&single_shaping)).unwrap();

    let multiline_shaping = base_shaping("S\nS");
    let multiline = layout_text_block_hinted_a0(FONT_BYTES, request(&multiline_shaping)).unwrap();
    assert_eq!(multiline.line_widths, vec![single.width, single.width]);
    assert_eq!(multiline.glyphs, single.glyphs * 2);
    assert_eq!(multiline.contours.len(), single.contours.len() * 2);
    assert_close(
        multiline.height,
        2.0 * 1.17 + 2.0 * KICAD_TEXT_INTERLINE_FACTOR,
    );

    let tabbed_shaping = base_shaping("S\tS");
    let tabbed = layout_text_block_hinted_a0(FONT_BYTES, request(&tabbed_shaping)).unwrap();
    let tab_width = 2.0 * KICAD_TEXT_TAB_WIDTH_FACTOR;
    let expected_width =
        single.width + (tab_width - single.width.rem_euclid(tab_width)) + single.width;
    assert_close(tabbed.width, expected_width);
    assert_eq!(tabbed.glyphs, single.glyphs * 2);
}

#[test]
fn trailing_newline_adds_no_line_like_wx_string_split() {
    // KiCad's `getLinePositions` splits with `wxStringSplit`, which never
    // emits a trailing empty segment, so "S\n" aligns exactly like "S".
    // Bottom alignment makes a phantom second line observable as a full
    // interline offset.
    let single_shaping = base_shaping("S");
    let single = layout_text_block_hinted_a0(
        FONT_BYTES,
        TextBlockLayoutRequest {
            vertical_alignment: TextVerticalAlignment::Bottom,
            ..request(&single_shaping)
        },
    )
    .unwrap();

    let trailing_shaping = base_shaping("S\n");
    let trailing = layout_text_block_hinted_a0(
        FONT_BYTES,
        TextBlockLayoutRequest {
            vertical_alignment: TextVerticalAlignment::Bottom,
            ..request(&trailing_shaping)
        },
    )
    .unwrap();

    assert_eq!(trailing.line_widths, single.line_widths);
    assert_close(trailing.height, single.height);
    let points = |contours: &[kicad_monkey_core::TextContour]| {
        contours
            .iter()
            .map(|contour| {
                contour
                    .points
                    .iter()
                    .map(|point| (point.x, point.y))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(points(&trailing.contours), points(&single.contours));
}

#[test]
fn line_spacing_alignment_and_authored_origin_transform_compose() {
    let shaping = base_shaping("S\nSS");
    let baseline = layout_text_block_hinted_a0(
        FONT_BYTES,
        TextBlockLayoutRequest {
            line_spacing: 2.0,
            horizontal_alignment: TextHorizontalAlignment::Center,
            vertical_alignment: TextVerticalAlignment::Center,
            angle_degrees: 90.0,
            mirrored: true,
            ..request(&shaping)
        },
    )
    .unwrap();
    assert_eq!(baseline.line_widths.len(), 2);
    assert!(baseline.line_widths[1] > baseline.line_widths[0]);
    assert_close(
        baseline.height,
        2.0 * 1.17 + 2.0 * KICAD_TEXT_INTERLINE_FACTOR * 2.0,
    );
    assert!(
        baseline
            .contours
            .iter()
            .flat_map(|contour| &contour.points)
            .all(|point| point.x.is_finite() && point.y.is_finite())
    );
}

#[test]
fn block_cache_composition_preserves_text() {
    let shaping = base_shaping("S\nS");
    let cache = generate_text_render_cache_block_hinted_a0(FONT_BYTES, request(&shaping)).unwrap();
    assert_eq!(cache.text, shaping.text);
    assert!(!cache.polygons.is_empty());
}

#[test]
fn markup_markers_are_consumed_and_styled_runs_shrink() {
    let plain_shaping = base_shaping("VIN");
    let plain = layout_text_block_hinted_a0(FONT_BYTES, request(&plain_shaping)).unwrap();

    let subscript_shaping = base_shaping("V_{IN}");
    let subscript = layout_text_block_hinted_a0(FONT_BYTES, request(&subscript_shaping)).unwrap();
    // The marker and braces shape no glyphs of their own.
    assert_eq!(subscript.glyphs, plain.glyphs);
    // The styled run advances on the 917-unit face, so the line narrows.
    assert!(subscript.width < plain.width);
    assert!(subscript.width > plain.width * 0.5);
}

#[test]
fn subscript_and_superscript_offsets_match_reference_ratios_exactly() {
    let subscript_shaping = base_shaping("_{S}");
    let subscript = layout_text_block_hinted_a0(FONT_BYTES, request(&subscript_shaping)).unwrap();
    let superscript_shaping = base_shaping("^{S}");
    let superscript =
        layout_text_block_hinted_a0(FONT_BYTES, request(&superscript_shaping)).unwrap();
    // Both styles reuse the same styled outline, so every point differs by
    // exactly the two baseline offsets on the shared 917-unit face.
    let internal_to_y = 2.0 * kicad_monkey_core::KICAD_OUTLINE_EM_PER_SIZE / OUTLINE_FACE_SCALER;
    let expected_delta = (SUPERSCRIPT_VERTICAL_OFFSET_RATIO - SUBSCRIPT_VERTICAL_OFFSET_RATIO)
        * SUBSCRIPT_FACE_SCALER
        * internal_to_y;
    assert_eq!(subscript.contours.len(), superscript.contours.len());
    assert!(!subscript.contours.is_empty());
    for (subscript_contour, superscript_contour) in
        subscript.contours.iter().zip(&superscript.contours)
    {
        assert_eq!(
            subscript_contour.points.len(),
            superscript_contour.points.len()
        );
        for (subscript_point, superscript_point) in subscript_contour
            .points
            .iter()
            .zip(&superscript_contour.points)
        {
            assert_close(subscript_point.x, superscript_point.x);
            assert_close(subscript_point.y - superscript_point.y, expected_delta);
        }
    }
}

#[test]
fn nested_superscript_markers_keep_subscript_precedence() {
    // `_{^{S}}` keeps the subscript flag set, so the nested superscript marker
    // must not lift the run back up.
    let nested_shaping = base_shaping("_{^{S}}");
    let nested = layout_text_block_hinted_a0(FONT_BYTES, request(&nested_shaping)).unwrap();
    let subscript_shaping = base_shaping("_{S}");
    let subscript = layout_text_block_hinted_a0(FONT_BYTES, request(&subscript_shaping)).unwrap();
    assert_eq!(nested.contours.len(), subscript.contours.len());
    for (nested_contour, subscript_contour) in nested.contours.iter().zip(&subscript.contours) {
        for (nested_point, subscript_point) in
            nested_contour.points.iter().zip(&subscript_contour.points)
        {
            assert_close(nested_point.x, subscript_point.x);
            assert_close(nested_point.y, subscript_point.y);
        }
    }
}

#[test]
fn overbar_appends_reference_oval_polygon_after_children() {
    let overbar_shaping = base_shaping("~{S}");
    let stroked_request = TextBlockLayoutRequest {
        stroke_width: 0.3,
        ..request(&overbar_shaping)
    };
    let with_bar = layout_text_block_hinted_a0(FONT_BYTES, stroked_request).unwrap();
    let plain_shaping = base_shaping("S");
    let plain = layout_text_block_hinted_a0(
        FONT_BYTES,
        TextBlockLayoutRequest {
            stroke_width: 0.3,
            ..request(&plain_shaping)
        },
    )
    .unwrap();
    // The bar advances nothing and is appended after the group's children.
    assert_close(with_bar.width, plain.width);
    assert_eq!(with_bar.contours.len(), plain.contours.len() + 1);
    let bar = with_bar.contours.last().unwrap();
    // strokeWidth / 180 error yields KiCad's constant 24-segment oval.
    assert_eq!(bar.points.len(), 28);
    let radius = 0.3 / 2.0;
    let trim = 2.0 * 0.1;
    let bar_y = 20.0 + 2.0 - 2.0 * KICAD_TEXT_OVERBAR_HEIGHT_RATIO;
    let min_x = bar
        .points
        .iter()
        .map(|point| point.x)
        .fold(f64::MAX, f64::min);
    let max_x = bar
        .points
        .iter()
        .map(|point| point.x)
        .fold(f64::MIN, f64::max);
    let min_y = bar
        .points
        .iter()
        .map(|point| point.y)
        .fold(f64::MAX, f64::min);
    let max_y = bar
        .points
        .iter()
        .map(|point| point.y)
        .fold(f64::MIN, f64::max);
    // With 24 segments the cap vertices closest to the axis sit at 82.5°.
    let cap_reach = radius * 82.5_f64.to_radians().sin();
    assert_close(min_x, 10.0 + trim - cap_reach);
    assert_close(max_x, 10.0 + plain.width - trim + cap_reach);
    assert_close(min_y, bar_y - radius);
    assert_close(max_y, bar_y + radius);

    // A non-positive stroke width suppresses the bar entirely.
    let without_bar = layout_text_block_hinted_a0(FONT_BYTES, request(&overbar_shaping)).unwrap();
    assert_eq!(without_bar.contours.len(), plain.contours.len());
}

#[test]
fn fake_italic_applies_the_truncated_freetype_shear_to_glyph_points() {
    let shaping = base_shaping("S");
    let plain = layout_text_block_hinted_a0(FONT_BYTES, request(&shaping)).unwrap();
    let italic = layout_text_block_hinted_a0(
        FONT_BYTES,
        TextBlockLayoutRequest {
            fake_italic: true,
            ..request(&shaping)
        },
    )
    .unwrap();
    // The shear runs after shaping, so advances and block metrics are equal.
    assert_eq!(italic.width, plain.width);
    assert_eq!(italic.height, plain.height);
    assert_eq!(italic.contours.len(), plain.contours.len());

    // `FT_Set_Transform` with `yx = 0`, `yy = 0x10000` leaves y untouched, so
    // curve flattening subdivides identically and points pair up one-to-one.
    let plain_points: Vec<_> = plain
        .contours
        .iter()
        .flat_map(|contour| &contour.points)
        .collect();
    let italic_points: Vec<_> = italic
        .contours
        .iter()
        .flat_map(|contour| &contour.points)
        .collect();
    assert_eq!(plain_points.len(), italic_points.len());
    for (plain_point, italic_point) in plain_points.iter().zip(&italic_points) {
        assert_eq!(italic_point.y, plain_point.y);
    }

    // Between any two points of the same glyph the shear displacement obeys
    // `x' = x cos 12 + y sin 12` up to per-point 26.6 rounding: final y grows
    // downward, so higher points (smaller y) lean further right.
    let angle = 12.0_f64.to_radians();
    let (sin_tilt, cos_tilt) = angle.sin_cos();
    let base_plain = plain_points[0];
    let base_shift = italic_points[0].x - base_plain.x;
    // One 26.6 step per rounded term, in millimetres.
    let rounding = 2.0 / 1433.0 * 1.4 / 16.0 * 2.0;
    for (plain_point, italic_point) in plain_points.iter().zip(&italic_points) {
        let shift = italic_point.x - plain_point.x;
        let expected = base_shift + (cos_tilt - 1.0) * (plain_point.x - base_plain.x)
            - sin_tilt * (plain_point.y - base_plain.y);
        assert!(
            (shift - expected).abs() <= rounding,
            "shear delta {shift} != {expected} at ({}, {})",
            plain_point.x,
            plain_point.y
        );
    }
    assert!(
        plain_points
            .iter()
            .zip(&italic_points)
            .any(|(plain_point, italic_point)| italic_point.x != plain_point.x),
        "the shear must move at least one point"
    );
}

#[test]
fn fake_bold_grows_the_glyph_by_the_freetype_embolden_strength() {
    let shaping = base_shaping("S");
    let plain = layout_text_block_hinted_a0(FONT_BYTES, request(&shaping)).unwrap();
    let bold = layout_text_block_hinted_a0(
        FONT_BYTES,
        TextBlockLayoutRequest {
            fake_bold: true,
            ..request(&shaping)
        },
    )
    .unwrap();
    // Embolden does not touch advances, so block metrics stay equal.
    assert_eq!(bold.width, plain.width);
    assert_eq!(bold.contours.len(), plain.contours.len());

    let bounds = |contours: &[kicad_monkey_core::TextContour]| {
        let mut min_x = f64::MAX;
        let mut max_x = f64::MIN;
        let mut min_y = f64::MAX;
        let mut max_y = f64::MIN;
        for point in contours.iter().flat_map(|contour| &contour.points) {
            min_x = min_x.min(point.x);
            max_x = max_x.max(point.x);
            min_y = min_y.min(point.y);
            max_y = max_y.max(point.y);
        }
        (min_x, max_x, min_y, max_y)
    };
    let (plain_min_x, plain_max_x, plain_min_y, plain_max_y) = bounds(&plain.contours);
    let (bold_min_x, bold_max_x, bold_min_y, bold_max_y) = bounds(&bold.contours);
    // `FT_Outline_Embolden(outline, 1 << 6)` grows the outline by about one
    // hinted pixel (4 internal units) toward +x and glyph-up (-y here).
    let pixel = 4.0 * 2.0 / 1433.0 * 1.4;
    let growth_x = (bold_max_x - bold_min_x) - (plain_max_x - plain_min_x);
    let growth_y = (bold_max_y - bold_min_y) - (plain_max_y - plain_min_y);
    assert!(
        growth_x > 0.25 * pixel && growth_x < 3.0 * pixel,
        "x growth {growth_x} outside the embolden band around {pixel}"
    );
    assert!(
        growth_y > 0.25 * pixel && growth_y < 3.0 * pixel,
        "y growth {growth_y} outside the embolden band around {pixel}"
    );
    assert!(bold_min_y < plain_min_y, "bold must grow glyph-up");
    assert!(bold_max_x > plain_max_x, "bold must grow to the right");
}

fn assert_close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() <= 1e-9, "{actual} != {expected}");
}
