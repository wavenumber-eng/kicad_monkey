//! PCB stroke-text block placement over the existing single-line engine.
//!
//! Behavioural authority: KiCad caf7377e9cb6fa1535ec3596dcb8c99bf44a996e,
//! EDA_TEXT::GetLinePositions and BRDITEMS_PLOTTER::PlotText. Font pitch is
//! METRICS::Default().m_InterlinePitch * STROKE_FONT's legacy adjustment.
//! This does not change the single-line API or infer custom layout policies.

use crate::*;

const PCB_IU_PER_MM: f64 = 1_000_000.;
const PCB_INT_LIMIT: i64 = i32::MAX as i64 - 10;

fn invalid(message: &'static str) -> StrokeTextError {
    StrokeTextError {
        kind: StrokeTextErrorKind::InvalidInput,
        message,
    }
}

pub(super) fn round_iu(value: f64) -> Result<i64, StrokeTextError> {
    if !value.is_finite() || value.abs() > i32::MAX as f64 {
        return Err(invalid(
            "PCB multiline coordinate exceeds defined Source integer arithmetic",
        ));
    }
    // llround's tie rule, without adding 0.5 to an already rounded float.
    let floor = value.abs().floor();
    Ok((floor as i64 + i64::from(value.abs() - floor >= 0.5)) * if value < 0. { -1 } else { 1 })
}

pub(super) fn source_iu(mm: f64) -> Result<i64, StrokeTextError> {
    if !mm.is_finite() {
        return Err(invalid("PCB multiline coordinate is nonfinite"));
    }
    round_iu((mm * PCB_IU_PER_MM).clamp(-(PCB_INT_LIMIT as f64), PCB_INT_LIMIT as f64))
}

fn checked(value: i64) -> Result<i64, StrokeTextError> {
    i32::try_from(value)
        .map(i64::from)
        .map_err(|_| invalid("PCB multiline coordinate exceeds defined Source integer arithmetic"))
}

fn rotate(point: [i64; 2], angle: f64) -> Result<[i64; 2], StrokeTextError> {
    if !angle.is_finite() {
        return Err(invalid("PCB multiline angle is nonfinite"));
    }
    let angle = angle.rem_euclid(360.);
    let [x, y] = point;
    Ok(match angle {
        0. => point,
        90. => [y, checked(-x)?],
        180. => [checked(-x)?, checked(-y)?],
        270. => [checked(-y)?, x],
        _ => {
            let (s, c) = angle.to_radians().sin_cos();
            [
                round_iu(x as f64 * c + y as f64 * s)?,
                round_iu(y as f64 * c - x as f64 * s)?,
            ]
        }
    })
}

fn baseline(
    request: StrokeTextRequest<'_>,
    line_count: usize,
    line_spacing: Option<f64>,
) -> Result<([i64; 2], [i64; 2]), StrokeTextError> {
    let x = source_iu(request.position_x_mm)?;
    let y = source_iu(request.position_y_mm)?;
    let height = source_iu(request.size_y_mm)?;
    // A line spacing scales the font's pitch (KiCad `TEXT_ATTRIBUTES::
    // m_LineSpacing`, `FONT::getLinePositions`, common/font/font.cpp:192).
    let interline = match line_spacing {
        None => round_iu((height as f64 * 1.68) * 0.9583)?,
        Some(spacing) => round_iu((height as f64 * 1.68) * 0.9583 * spacing)?,
    };
    let span = checked(
        i64::try_from(line_count.saturating_sub(1))
            .ok()
            .and_then(|count| count.checked_mul(interline))
            .ok_or_else(|| invalid("PCB multiline baseline span overflow"))?,
    )?;
    let offset = match request.vertical_alignment {
        TextVerticalAlignment::Top => 0,
        TextVerticalAlignment::Center => -span / 2,
        TextVerticalAlignment::Bottom => -span,
    };
    // Source first forms the absolute unrotated point, then rotates about its
    // actual text origin. Guard that intermediate too, not only its result.
    checked(y + offset)?;
    let shifted = rotate([0, offset], request.angle_degrees)?;
    let first = [checked(x + shifted[0])?, checked(y + shifted[1])?];
    Ok((first, rotate([0, interline], request.angle_degrees)?))
}

/// Realize a PCB multiline block using Source integer baseline placement.
///
/// Literal newlines delimit ordered lines, including a trailing empty line.
/// Each line keeps the supplied Source horizontal and vertical justification;
/// mirroring, angle, style and automatic width remain owned by the glyph engine.
/// Width fields report the greatest per-line width, while bounds/point
/// counts cover the complete block. CR is an ordinary glyph
/// under the pinned newline-only Source split and may remain unqualified.
pub fn realize_stroke_text_multiline_a0(
    request: StrokeTextRequest<'_>,
) -> Result<StrokeTextOutput, StrokeTextError> {
    realize_stroke_text_multiline_profile_a0(request, None, StrokeTextProfile::default())
}

/// [`realize_stroke_text_multiline_a0`] with the font's line pitch scaled by
/// `line_spacing` (a positive, finite multiplier; 1 is the font's own pitch).
pub fn realize_stroke_text_multiline_spaced_a0(
    request: StrokeTextRequest<'_>,
    line_spacing: f64,
) -> Result<StrokeTextOutput, StrokeTextError> {
    realize_stroke_text_multiline_profile_a0(
        request,
        Some(line_spacing),
        StrokeTextProfile::default(),
    )
}

/// [`realize_stroke_text_multiline_a0`] with the font's line pitch scaled by
/// `line_spacing` when one is given (as
/// [`realize_stroke_text_multiline_spaced_a0`]), following `profile`'s rules.
pub fn realize_stroke_text_multiline_profile_a0(
    request: StrokeTextRequest<'_>,
    line_spacing: Option<f64>,
    profile: StrokeTextProfile,
) -> Result<StrokeTextOutput, StrokeTextError> {
    if line_spacing.is_some_and(|spacing| !spacing.is_finite() || spacing <= 0.) {
        return Err(invalid(
            "multiline line spacing must be positive and finite",
        ));
    }
    validate_request(request)?;
    if request.text.is_empty() {
        return realize_stroke_text_profile_a0(request, profile);
    }
    let request = StrokeTextRequest {
        size_x_mm: source_iu(request.size_x_mm)? as f64 / PCB_IU_PER_MM,
        size_y_mm: source_iu(request.size_y_mm)? as f64 / PCB_IU_PER_MM,
        ..request
    };
    if request.size_x_mm <= 0. || request.size_y_mm <= 0. {
        return Err(invalid(
            "PCB multiline text size must be positive after Source rounding",
        ));
    }
    let count = request.text.split('\n').count();
    let (mut position, step) = baseline(request, count, line_spacing)?;
    let mut result = StrokeTextOutput {
        polylines: Vec::new(),
        bounds_mm: None,
        advance_width_mm: 0.,
        alignment_width_mm: 0.,
        effective_stroke_width_mm: effective_stroke_width(request),
        missing_glyphs: 0,
        markup_nodes: 0,
        point_count: 0,
    };
    for (index, line) in request.text.split('\n').enumerate() {
        let output = realize_stroke_text_pcb_line(
            StrokeTextRequest {
                text: line,
                position_x_mm: position[0] as f64 / PCB_IU_PER_MM,
                position_y_mm: position[1] as f64 / PCB_IU_PER_MM,
                ..request
            },
            profile,
        )?;
        if let Some([a, b, c, d]) = output.bounds_mm {
            result.bounds_mm = Some(match result.bounds_mm {
                Some([x, y, z, w]) => [x.min(a), y.min(b), z.max(c), w.max(d)],
                None => [a, b, c, d],
            });
        }
        result.advance_width_mm = result.advance_width_mm.max(output.advance_width_mm);
        result.alignment_width_mm = result.alignment_width_mm.max(output.alignment_width_mm);
        result.markup_nodes += output.markup_nodes;
        result.point_count += output.point_count;
        result.missing_glyphs += output.missing_glyphs;
        result.polylines.extend(output.polylines);
        if index + 1 < count {
            position = [
                checked(position[0] + step[0])?,
                checked(position[1] + step[1])?,
            ];
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(text: &str) -> StrokeTextRequest<'_> {
        StrokeTextRequest {
            text,
            position_x_mm: 1.,
            position_y_mm: 2.,
            size_x_mm: 1.,
            size_y_mm: 1.,
            angle_degrees: 0.,
            horizontal_alignment: TextHorizontalAlignment::Left,
            vertical_alignment: TextVerticalAlignment::Center,
            mirrored: false,
            italic: false,
            bold: false,
            stroke_width_mm: Some(0.15),
        }
    }

    #[test]
    fn baseline_positions_match_all_copied_pinned_cpp_vectors() {
        for row in include_str!("../tests/pcb_multiline_line_positions.txt").lines() {
            let (input, expected) = row.split_once('|').unwrap();
            let input = input
                .split(',')
                .map(|value| value.parse::<f64>().unwrap())
                .collect::<Vec<_>>();
            let mut req = request("unused");
            req.position_x_mm = input[0] / 1e6;
            req.position_y_mm = input[1] / 1e6;
            req.size_y_mm = input[2] / 1e6;
            req.vertical_alignment = match input[4] as i64 {
                0 => TextVerticalAlignment::Top,
                1 => TextVerticalAlignment::Center,
                _ => TextVerticalAlignment::Bottom,
            };
            req.angle_degrees = input[5];
            let count = input[3] as usize;
            let (mut position, step) = baseline(req, count, None).unwrap();
            let mut actual = Vec::new();
            for index in 0..count {
                actual.push(position);
                if index + 1 < count {
                    position = [
                        checked(position[0] + step[0]).unwrap(),
                        checked(position[1] + step[1]).unwrap(),
                    ];
                }
            }
            let expected = expected
                .split(';')
                .map(|point| {
                    let mut values = point.split(',').map(|value| value.parse::<i64>().unwrap());
                    [values.next().unwrap(), values.next().unwrap()]
                })
                .collect::<Vec<_>>();
            assert_eq!(actual, expected, "{input:?}");
        }
    }

    #[test]
    fn empty_lines_and_trailing_newlines_affect_baselines_without_missing_glyph_fallback() {
        let block = realize_stroke_text_multiline_a0(request("A\n\nB\n")).unwrap();
        assert_eq!(block.missing_glyphs, 0);
        let (positions, step) = baseline(request("unused"), 4, None).unwrap();
        // A block line is laid out as pcbnew plots it (pen clamp, justify
        // inset): the single-line plot realizer at the line's baseline.
        let first = realize_stroke_text_plot_a0(StrokeTextRequest {
            text: "A",
            position_x_mm: positions[0] as f64 / 1e6,
            position_y_mm: positions[1] as f64 / 1e6,
            ..request("A")
        })
        .unwrap();
        assert_eq!(&block.polylines[..first.polylines.len()], first.polylines);
        assert!(step[1] > 0);
        assert!(
            realize_stroke_text_a0(request("A\nB"))
                .unwrap()
                .missing_glyphs
                > 0
        );
    }

    #[test]
    fn plotted_lines_sit_where_kicad_font_line_positions_put_them() {
        // FONT::getLinePositions: the line origin is the anchor + size -
        // 0.052 pen, less the line height 1.17 size for bottom-justified text
        // (half for centred). kicad-cli 10.0.5 plots EEZ DCP405plus's
        // 0.9144/0.1016 mm bottom-justified layer numbers there, 0.119 mm
        // (0.1248 size + 0.052 pen) above the cap-height rule's line.
        let top_of = |vertical, size: f64, pen: f64| {
            realize_stroke_text_plot_a0(StrokeTextRequest {
                vertical_alignment: vertical,
                size_x_mm: size,
                size_y_mm: size,
                stroke_width_mm: Some(pen),
                ..request("H")
            })
            .unwrap()
            .bounds_mm
            .unwrap()[1]
        };
        let close = |left: f64, right: f64| (left - right).abs() < 1e-9;
        let (size, pen) = (1.5, 0.3);
        let top = top_of(TextVerticalAlignment::Top, size, pen);
        assert!(close(
            top - top_of(TextVerticalAlignment::Center, size, pen),
            1.17 * size / 2.0
        ));
        assert!(close(
            top - top_of(TextVerticalAlignment::Bottom, size, pen),
            1.17 * size
        ));
        assert!(close(
            top_of(TextVerticalAlignment::Top, size, 0.2) - top,
            0.052 * (pen - 0.2)
        ));
        // A block's first line is the single-line rule at the block's first
        // baseline.
        let mut block = request("A\nB");
        block.vertical_alignment = TextVerticalAlignment::Bottom;
        let (positions, _) = baseline(block, 2, None).unwrap();
        let line = realize_stroke_text_plot_a0(StrokeTextRequest {
            text: "A",
            position_x_mm: positions[0] as f64 / 1e6,
            position_y_mm: positions[1] as f64 / 1e6,
            ..block
        })
        .unwrap();
        let realized = realize_stroke_text_multiline_a0(block).unwrap();
        assert_eq!(&realized.polylines[..line.polylines.len()], line.polylines);
    }

    #[test]
    fn source_rounding_clamp_and_undefined_integer_intermediates_are_explicit() {
        assert_eq!(round_iu(f64::from_bits(0.5f64.to_bits() - 1)).unwrap(), 0);
        assert_eq!(round_iu(0.5).unwrap(), 1);
        assert_eq!(round_iu(-0.5).unwrap(), -1);
        assert_eq!(source_iu(1e100).unwrap(), PCB_INT_LIMIT);
        let mut request = request("A\nB");
        request.position_y_mm = -2147.483637;
        request.vertical_alignment = TextVerticalAlignment::Bottom;
        assert!(realize_stroke_text_multiline_a0(request).is_err());
        request.position_y_mm = 0.;
        request.size_y_mm = f64::NAN;
        assert!(realize_stroke_text_multiline_a0(request).is_err());
    }

    #[test]
    fn tab_cursor_and_column_match_all_pinned_cpp_trajectories() {
        for row in include_str!("../tests/pcb_tab_cursor.txt").lines() {
            let fields = row.split('|').collect::<Vec<_>>();
            let origin = fields[0].parse::<i64>().unwrap();
            let size = fields[1].parse::<i64>().unwrap();
            let scale = fields[3].parse::<f64>().unwrap();
            let mut cursor = origin as f64 / 1e6;
            let mut column = 0;
            let expected = fields[5]
                .split_whitespace()
                .map(|point| {
                    let values = point
                        .split(',')
                        .map(|value| value.parse::<i64>().unwrap())
                        .collect::<Vec<_>>();
                    [values[0], values[1]]
                })
                .collect::<Vec<_>>();
            for (index, token) in fields[4].split(',').enumerate() {
                if token == "T" {
                    cursor =
                        pcb_tab_cursor(origin as f64 / 1e6, cursor, size as f64 / 1e6, &mut column)
                            .unwrap();
                } else {
                    cursor +=
                        pcb_advance(token.parse::<f64>().unwrap() * size as f64 / 1e6 * scale)
                            .unwrap();
                }
                column += 1;
                assert_eq!(
                    [round_iu(cursor * 1e6).unwrap(), column as i64],
                    expected[index],
                    "{row}"
                );
            }
        }
    }

    #[test]
    fn new_pcb_operation_handles_tabs_while_single_line_api_keeps_fallback_behavior() {
        let value = request("W\t\tM\nA");
        let block = realize_stroke_text_multiline_a0(value).unwrap();
        assert_eq!(block.missing_glyphs, 0);
        assert!(block.point_count > 0);
        assert!(realize_stroke_text_a0(value).unwrap().missing_glyphs >= 3);
    }

    #[test]
    fn markup_runs_reset_source_tab_columns_at_their_actual_cursor() {
        // Copied Source GetTextAsGlyphs cursor oracle, called at each markup
        // run: A=857143 IU, B=1000000 IU (800000 for super/subscript),
        // followed by a fresh tab/C run. Original C++ outputs are retained in
        // the pinned Source evidence packet; no whole-string column counting.
        for (text, expected) in [
            ("A~{B}\tC", 6_619_047),
            ("A^{B}\tC", 6_419_047),
            ("A_{B}\tC", 6_419_047),
        ] {
            let output = realize_stroke_text_multiline_a0(request(text)).unwrap();
            assert_eq!(round_iu(output.advance_width_mm * 1e6).unwrap(), expected);
            assert_eq!(round_iu(output.alignment_width_mm * 1e6).unwrap(), expected);
            assert_eq!(output.missing_glyphs, 0);
            assert!(output.point_count > 0);
        }
    }
}
