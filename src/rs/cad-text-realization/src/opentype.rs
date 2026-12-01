//! Thin PCB-facing adapter over the shared deterministic OpenType engine.

use crate::contract::{
    DefaultIgnorablePolicy, Sha256Hex, ShapingBufferProperties, ShapingClusterLevel, ShapingInput,
    TextDirection,
};
use crate::{
    OUTLINE_FACE_SCALER, TextContour, TextContourError, TextContourErrorKind,
    TextHorizontalAlignment, TextLayoutRequest, TextPoint, TextVerticalAlignment,
    group_text_contours_a0, layout_single_line_text_a0,
};
use sha2::{Digest, Sha256};
use std::fmt;

/// Output-affecting engine/version receipt for the qualified plain-text subset.
pub const OPENTYPE_REALIZATION_ENGINE: &str =
    "harfrust-0.13.0+ttf-parser-0.25.1+layout-v1+topology-v1";

#[derive(Clone, Copy, Debug)]
pub struct OpenTypeRequest<'a> {
    pub text: &'a str,
    pub font_sha256: &'a str,
    pub face_index: u32,
    pub position_x_mm: f64,
    pub position_y_mm: f64,
    /// Horizontal em size.
    pub em_x_mm: f64,
    /// Vertical em size.
    pub em_y_mm: f64,
    /// The height vertical alignment measures by (`TextLayoutRequest::alignment_height`).
    pub alignment_height_mm: f64,
    pub angle_degrees: f64,
    pub horizontal_alignment: TextHorizontalAlignment,
    pub vertical_alignment: TextVerticalAlignment,
    pub mirrored: bool,
    pub max_error_mm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenTypePoint {
    pub x_mm: f64,
    pub y_mm: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenTypeContour {
    pub points: Vec<OpenTypePoint>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenTypeRegion {
    pub outer: OpenTypeContour,
    pub holes: Vec<OpenTypeContour>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenTypeGlyph {
    pub regions: Vec<OpenTypeRegion>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenTypeOutput {
    pub glyphs: Vec<OpenTypeGlyph>,
    pub advance_width_mm: f64,
    pub missing_glyphs: usize,
    pub contour_count: usize,
    pub point_count: usize,
    pub curve_work_items: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenTypeErrorKind {
    ResourceLimit,
    HashMismatch,
    InvalidFont,
    InvalidInput,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenTypeError {
    pub kind: OpenTypeErrorKind,
    pub message: &'static str,
}

impl fmt::Display for OpenTypeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for OpenTypeError {}

/// Shape, outline, place, and classify one plain horizontal text line.
///
/// All engine behavior is delegated to the same bounded authority used by the
/// KiCad text-cache pipeline. This adapter only constructs the governed input
/// and exposes explicit outer/hole regions to PCB model operations.
pub fn realize_opentype(
    font_bytes: &[u8],
    request: OpenTypeRequest<'_>,
) -> Result<OpenTypeOutput, OpenTypeError> {
    validate_request(font_bytes, request)?;
    validate_hash(font_bytes, request.font_sha256)?;
    let shaping = ShapingInput {
        buffer_properties: ShapingBufferProperties {
            beginning_of_text: true,
            cluster_level: ShapingClusterLevel::MonotoneGraphemes,
            default_ignorables: DefaultIgnorablePolicy::Normal,
            do_not_insert_dotted_circle: false,
            end_of_text: true,
            produce_safe_to_insert_tatweel: false,
            produce_unsafe_to_concat: false,
        },
        direction: TextDirection::LeftToRight,
        face_index: request.face_index,
        features: Vec::new(),
        font_id: "embedded_font"
            .parse()
            .map_err(|_| invalid("embedded font identifier is invalid"))?,
        font_sha256: Sha256Hex(request.font_sha256.to_owned()),
        language: None,
        scale_x: OUTLINE_FACE_SCALER as i32,
        scale_y: OUTLINE_FACE_SCALER as i32,
        script: None,
        text: request.text.to_owned(),
        text_index_unit: "utf8_byte_offset".to_owned(),
        variations: Vec::new(),
    };
    let output = layout_single_line_text_a0(
        font_bytes,
        TextLayoutRequest {
            shaping: &shaping,
            em_x: request.em_x_mm,
            em_y: request.em_y_mm,
            alignment_height: request.alignment_height_mm,
            position_x: request.position_x_mm,
            position_y: request.position_y_mm,
            angle_degrees: request.angle_degrees,
            mirrored: request.mirrored,
            horizontal_alignment: request.horizontal_alignment,
            vertical_alignment: request.vertical_alignment,
            max_error: request.max_error_mm,
        },
    )
    .map_err(map_engine_error)?;
    if output.outline_less_glyphs != 0 {
        return Err(invalid(
            "exact OpenType realization encountered a non-whitespace glyph without an outline",
        ));
    }

    let contour_count = output.contours.len();
    let point_count = output
        .contours
        .iter()
        .try_fold(0usize, |total, contour| {
            total.checked_add(contour.points.len())
        })
        .ok_or_else(|| limit("OpenType point count overflowed"))?;
    let mut glyphs = Vec::new();
    let mut start = 0usize;
    for size in &output.contour_group_sizes {
        let end = start + *size;
        let regions = group_text_contours_a0(&output.contours[start..end])
            .map_err(map_engine_error)?
            .into_iter()
            .map(|region| OpenTypeRegion {
                outer: convert_contour(region.outer),
                holes: region.holes.into_iter().map(convert_contour).collect(),
            })
            .collect::<Vec<_>>();
        if !regions.is_empty() {
            glyphs.push(OpenTypeGlyph { regions });
        }
        start = end;
    }
    if start != output.contours.len() {
        return Err(invalid(
            "shared text engine returned incomplete glyph grouping",
        ));
    }

    Ok(OpenTypeOutput {
        glyphs,
        advance_width_mm: output.advance_x,
        missing_glyphs: output.missing_glyphs,
        contour_count,
        point_count,
        curve_work_items: output.bezier_work_items,
    })
}

fn convert_contour(contour: TextContour) -> OpenTypeContour {
    OpenTypeContour {
        points: contour
            .points
            .into_iter()
            .map(|TextPoint { x, y }| OpenTypePoint { x_mm: x, y_mm: y })
            .collect(),
    }
}

fn validate_request(_font_bytes: &[u8], request: OpenTypeRequest<'_>) -> Result<(), OpenTypeError> {
    if !request.text.is_ascii() {
        return Err(invalid(
            "exact OpenType realization currently supports ASCII left-to-right text only",
        ));
    }
    if request.font_sha256.len() != 64
        || !request
            .font_sha256
            .bytes()
            .all(|value| value.is_ascii_digit() || (b'a'..=b'f').contains(&value))
    {
        return Err(invalid(
            "font SHA-256 must be 64 lowercase hexadecimal characters",
        ));
    }
    Ok(())
}

fn validate_hash(font_bytes: &[u8], expected: &str) -> Result<(), OpenTypeError> {
    let actual = sha256_hex(font_bytes);
    if actual == expected {
        Ok(())
    } else {
        Err(OpenTypeError {
            kind: OpenTypeErrorKind::HashMismatch,
            message: "font bytes do not match the declared SHA-256",
        })
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn map_engine_error(error: TextContourError) -> OpenTypeError {
    OpenTypeError {
        kind: match error.kind {
            TextContourErrorKind::ResourceLimit => OpenTypeErrorKind::ResourceLimit,
            TextContourErrorKind::Shaping | TextContourErrorKind::Outline => {
                OpenTypeErrorKind::InvalidFont
            }
            TextContourErrorKind::InvalidInput => OpenTypeErrorKind::InvalidInput,
        },
        message: error.message,
    }
}

fn limit(message: &'static str) -> OpenTypeError {
    OpenTypeError {
        kind: OpenTypeErrorKind::ResourceLimit,
        message,
    }
}

fn invalid(message: &'static str) -> OpenTypeError {
    OpenTypeError {
        kind: OpenTypeErrorKind::InvalidInput,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Copies of KiCad Monkey's assets/fonts/kicad-stroke.{ttf,otf} (same blobs).
    const FONT: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/stroke_font/kicad-stroke.ttf"
    ));
    const CFF_FONT: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/stroke_font/kicad-stroke.otf"
    ));

    fn digest(bytes: &[u8]) -> String {
        sha256_hex(bytes)
    }

    fn request<'a>(text: &'a str, font_sha256: &'a str) -> OpenTypeRequest<'a> {
        OpenTypeRequest {
            text,
            font_sha256,
            face_index: 0,
            position_x_mm: 2.0,
            position_y_mm: 3.0,
            // A KiCad text of size 1 mm: em 1.4 mm.
            em_x_mm: 1.4,
            em_y_mm: 1.4,
            alignment_height_mm: 1.0,
            angle_degrees: 0.0,
            horizontal_alignment: TextHorizontalAlignment::Center,
            vertical_alignment: TextVerticalAlignment::Center,
            mirrored: false,
            max_error_mm: 0.002,
        }
    }

    #[test]
    fn exact_font_realization_is_deterministic() {
        let digest = digest(FONT);
        let request = request("A0", &digest);
        let first = realize_opentype(FONT, request).unwrap();
        let second = realize_opentype(FONT, request).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.missing_glyphs, 0);
        assert!(!first.glyphs.is_empty());
        assert!(first.contour_count > 0);
        assert!(first.point_count > first.contour_count);
    }

    #[test]
    fn exact_font_hash_is_required() {
        let zeros = "0".repeat(64);
        let error = realize_opentype(FONT, request("A", &zeros)).unwrap_err();
        assert_eq!(error.kind, OpenTypeErrorKind::HashMismatch);
    }

    #[test]
    fn exact_otf_cff_outline_is_supported() {
        let digest = digest(CFF_FONT);
        let output = realize_opentype(CFF_FONT, request("A", &digest)).unwrap();
        assert_eq!(output.missing_glyphs, 0);
        assert!(!output.glyphs.is_empty());
    }

    #[test]
    fn exact_subset_rejects_unqualified_unicode_but_accepts_outline_less_space() {
        let digest = digest(FONT);
        let error = realize_opentype(FONT, request("café", &digest)).unwrap_err();
        assert_eq!(error.kind, OpenTypeErrorKind::InvalidInput);

        let output = realize_opentype(FONT, request("   ", &digest)).unwrap();
        assert!(output.glyphs.is_empty());
        assert_eq!(output.missing_glyphs, 0);
        assert!(output.advance_width_mm > 0.0);
    }
}
