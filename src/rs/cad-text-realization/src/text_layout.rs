//! Bounded KiCad single-line alignment and authored-origin transforms.

use crate::contract::{ShapingInput, TextDirection};
use crate::{
    TextContourError, TextContourErrorKind, TextContourOutput, TextContourRequest,
    shape_text_contours_a0, shape_text_contours_hinted_a0,
};
pub use crate::{TextHorizontalAlignment, TextVerticalAlignment};

/// Outline layout profile (the one KiCad's renderer uses): outline-text height
/// compensation used by vertical alignment.
pub const TEXT_HEIGHT_FUDGE_FACTOR: f64 = 1.17;

/// One plain single-line text layout request.
#[derive(Clone, Copy, Debug)]
pub struct TextLayoutRequest<'a> {
    pub shaping: &'a ShapingInput,
    /// Horizontal em size in caller units.
    pub em_x: f64,
    /// Vertical em size in caller units.
    pub em_y: f64,
    /// The text height vertical alignment measures by, in caller units:
    /// `Top` puts the baseline this far below the position, and `Center` and
    /// `Bottom` use a line box `TEXT_HEIGHT_FUDGE_FACTOR` times it. The source
    /// adapter supplies it (KiCad: the authored text size).
    pub alignment_height: f64,
    pub position_x: f64,
    pub position_y: f64,
    pub angle_degrees: f64,
    pub mirrored: bool,
    pub horizontal_alignment: TextHorizontalAlignment,
    pub vertical_alignment: TextVerticalAlignment,
    pub max_error: f64,
}

/// Render one horizontal plain-text line with KiCad alignment, mirroring, and rotation order.
///
/// Left-to-right and right-to-left shaping are supported. Vertical shaping is
/// rejected because its line metrics and alignment semantics are not yet
/// implemented. The returned `advance_x` and `advance_y` remain the shaped
/// run's pre-layout local advance; only contour points receive the authored
/// position, mirror, and rotation transforms.
pub fn layout_single_line_text_a0(
    font_bytes: &[u8],
    request: TextLayoutRequest<'_>,
) -> Result<TextContourOutput, TextContourError> {
    layout_single_line_text_with_outline_mode(font_bytes, request, false)
}

/// Render one horizontal plain-text line using KiCad-compatible embedded hinting.
pub fn layout_single_line_text_hinted_a0(
    font_bytes: &[u8],
    request: TextLayoutRequest<'_>,
) -> Result<TextContourOutput, TextContourError> {
    layout_single_line_text_with_outline_mode(font_bytes, request, true)
}

fn layout_single_line_text_with_outline_mode(
    font_bytes: &[u8],
    request: TextLayoutRequest<'_>,
    hinted: bool,
) -> Result<TextContourOutput, TextContourError> {
    let transform = validated_transform(request)?;
    let contour_request = TextContourRequest {
        shaping: request.shaping,
        em_x: request.em_x,
        em_y: request.em_y,
        origin_x: 0.0,
        origin_y: 0.0,
        max_error: request.max_error,
        fake_bold: false,
        fake_italic: false,
    };
    let mut output = if hinted {
        shape_text_contours_hinted_a0(font_bytes, contour_request)?
    } else {
        shape_text_contours_a0(font_bytes, contour_request)?
    };
    let translation = aligned_translation(request, output.advance_x)?;
    transform_output(&mut output, translation, transform)?;
    Ok(output)
}

#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct LayoutTransform {
    origin_x: f64,
    origin_y: f64,
    sin_angle: f64,
    cos_angle: f64,
    mirrored: bool,
    rotated: bool,
}

#[doc(hidden)]
pub fn validated_transform(
    request: TextLayoutRequest<'_>,
) -> Result<LayoutTransform, TextContourError> {
    if matches!(
        request.shaping.direction,
        TextDirection::TopToBottom | TextDirection::BottomToTop
    ) {
        return Err(invalid_layout(
            "$.shaping.direction",
            "vertical shaping directions are not supported by single-line horizontal layout",
        ));
    }
    if [
        request.angle_degrees,
        request.position_x,
        request.position_y,
    ]
    .into_iter()
    .any(|value| !value.is_finite())
    {
        return Err(invalid_layout(
            "$.transform",
            "text angle and authored position must be finite",
        ));
    }
    let radians = request.angle_degrees.to_radians();
    let (sin_angle, cos_angle) = radians.sin_cos();
    if [radians, sin_angle, cos_angle]
        .into_iter()
        .any(|value| !value.is_finite())
    {
        return Err(invalid_layout(
            "$.angle_degrees",
            "text angle is outside the finite transform range",
        ));
    }
    Ok(LayoutTransform {
        origin_x: request.position_x,
        origin_y: request.position_y,
        sin_angle,
        cos_angle,
        mirrored: request.mirrored,
        rotated: request.angle_degrees != 0.0,
    })
}

fn aligned_translation(
    request: TextLayoutRequest<'_>,
    line_width: f64,
) -> Result<(f64, f64), TextContourError> {
    let horizontal_offset = match request.horizontal_alignment {
        TextHorizontalAlignment::Left => 0.0,
        TextHorizontalAlignment::Center => -line_width / 2.0,
        TextHorizontalAlignment::Right => -line_width,
    };
    let height = request.alignment_height * TEXT_HEIGHT_FUDGE_FACTOR;
    let vertical_offset = match request.vertical_alignment {
        TextVerticalAlignment::Top => request.alignment_height,
        TextVerticalAlignment::Center => request.alignment_height - height / 2.0,
        TextVerticalAlignment::Bottom => request.alignment_height - height,
    };
    let translation_x = request.position_x + horizontal_offset;
    let translation_y = request.position_y + vertical_offset;
    if [translation_x, translation_y]
        .into_iter()
        .any(|value| !value.is_finite())
    {
        return Err(invalid_layout(
            "$.position",
            "aligned text position is not finite",
        ));
    }
    Ok((translation_x, translation_y))
}

fn transform_output(
    output: &mut TextContourOutput,
    translation: (f64, f64),
    transform: LayoutTransform,
) -> Result<(), TextContourError> {
    transform_contours(&mut output.contours, translation, transform)
}

#[doc(hidden)]
pub fn transform_contours(
    contours: &mut [crate::TextContour],
    translation: (f64, f64),
    transform: LayoutTransform,
) -> Result<(), TextContourError> {
    for contour in contours {
        for point in &mut contour.points {
            let (x, y) =
                transform_point(point.x + translation.0, point.y + translation.1, transform)?;
            point.x = x;
            point.y = y;
        }
    }
    Ok(())
}

/// Mirror and rotate one already-translated point about the authored origin.
#[doc(hidden)]
pub fn transform_point(
    x: f64,
    y: f64,
    transform: LayoutTransform,
) -> Result<(f64, f64), TextContourError> {
    let mut x = x;
    let mut y = y;
    if transform.mirrored {
        x = transform.origin_x - (x - transform.origin_x);
    }
    if transform.rotated {
        let delta_x = x - transform.origin_x;
        let delta_y = y - transform.origin_y;
        x = transform.origin_x + delta_x * transform.cos_angle + delta_y * transform.sin_angle;
        y = transform.origin_y + delta_y * transform.cos_angle - delta_x * transform.sin_angle;
    }
    if [x, y].into_iter().any(|value| !value.is_finite()) {
        return Err(invalid_layout(
            "$.contours",
            "transformed text coordinate is not finite",
        ));
    }
    Ok((x, y))
}

fn invalid_layout(path: &'static str, message: &'static str) -> TextContourError {
    TextContourError {
        kind: TextContourErrorKind::InvalidInput,
        path: path.to_owned(),
        message,
    }
}
