use cad_text_realization::{ShapingInput, TextDirection};
use kicad_monkey_core::{
    TextContourErrorKind, TextHorizontalAlignment, TextLayoutRequest, TextVerticalAlignment,
    layout_single_line_text_a0,
};

const FONT_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../assets/fonts/kicad-stroke.ttf"
));

fn shaping(text: &str) -> ShapingInput {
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

fn request(shaping: &ShapingInput) -> TextLayoutRequest<'_> {
    TextLayoutRequest {
        shaping,
        em_x: 1.3 * kicad_monkey_core::KICAD_OUTLINE_EM_PER_SIZE,
        em_y: 0.8 * kicad_monkey_core::KICAD_OUTLINE_EM_PER_SIZE,
        alignment_height: 0.8,
        position_x: 2.5,
        position_y: -1.25,
        angle_degrees: 37.0,
        mirrored: false,
        horizontal_alignment: TextHorizontalAlignment::Center,
        vertical_alignment: TextVerticalAlignment::Center,
        max_error: 2.0,
    }
}

#[test]
fn layout_rejects_nonfinite_transforms() {
    let shaping = shaping("AV");
    layout_single_line_text_a0(FONT_BYTES, request(&shaping)).expect("finite transform lays out");
    let error = layout_single_line_text_a0(
        FONT_BYTES,
        TextLayoutRequest {
            angle_degrees: f64::NAN,
            ..request(&shaping)
        },
    )
    .unwrap_err();
    assert_eq!(error.kind, TextContourErrorKind::InvalidInput);
    assert_eq!(error.path, "$.transform");

    let mut vertical_shaping = shaping.clone();
    vertical_shaping.direction = TextDirection::TopToBottom;
    let error = layout_single_line_text_a0(
        FONT_BYTES,
        TextLayoutRequest {
            shaping: &vertical_shaping,
            ..request(&shaping)
        },
    )
    .unwrap_err();
    assert_eq!(error.kind, TextContourErrorKind::InvalidInput);
    assert_eq!(error.path, "$.shaping.direction");
}
