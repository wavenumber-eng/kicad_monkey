use cad_text_realization::ShapingInput;
use kicad_monkey_core::{
    FontOutlineFace, FontOutlineFaceRequest, TextContourErrorKind, TextContourRequest,
    shape_text_contours_a0,
};

const FONT_BYTES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../assets/fonts/kicad-stroke.ttf"
));
const FONT_SHA256: &str = "e12a1ae527c6089914db479f4a30d2b5ff2745953e27b5709d6b933f4be3b487";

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

#[test]
fn reusable_face_extracts_multiple_glyphs_without_revalidating_the_buffer() {
    let face = FontOutlineFace::new(
        FONT_BYTES,
        FontOutlineFaceRequest {
            font_id: "kicad_stroke_regular",
            font_sha256: FONT_SHA256,
            face_index: 0,
            variations: &[],
        },
    )
    .unwrap();
    let glyph_a = face.extract_glyph(34).unwrap();
    let glyph_o = face.extract_glyph(48).unwrap();
    assert_eq!(face.units_per_em(), 1000);
    assert!(!glyph_a.commands.is_empty());
    assert!(!glyph_o.commands.is_empty());
}

#[test]
fn fake_styles_require_the_hinted_outline_path() {
    let shaping = shaping("A");
    for (fake_bold, fake_italic) in [(true, false), (false, true)] {
        let error = shape_text_contours_a0(
            FONT_BYTES,
            TextContourRequest {
                shaping: &shaping,
                em_x: kicad_monkey_core::KICAD_OUTLINE_EM_PER_SIZE,
                em_y: kicad_monkey_core::KICAD_OUTLINE_EM_PER_SIZE,
                origin_x: 0.0,
                origin_y: 0.0,
                max_error: 2.0,
                fake_bold,
                fake_italic,
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, TextContourErrorKind::InvalidInput);
        assert_eq!(error.path, "$.fake_style");
    }
}

#[test]
fn invalid_geometry_inputs_fail_before_font_work() {
    let shaping = shaping("A");
    let error = shape_text_contours_a0(
        FONT_BYTES,
        TextContourRequest {
            shaping: &shaping,
            em_x: f64::INFINITY,
            em_y: kicad_monkey_core::KICAD_OUTLINE_EM_PER_SIZE,
            origin_x: 0.0,
            origin_y: 0.0,
            max_error: 2.0,
            fake_bold: false,
            fake_italic: false,
        },
    )
    .unwrap_err();
    assert_eq!(error.kind, TextContourErrorKind::InvalidInput);
}
