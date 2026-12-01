//! Bounded, deterministic CAD text realization: OpenType shaping, glyph
//! outlines, contour layout and topology, and stroke-font polylines.
//!
//! [`contract`] is the public text contract (shaping input, shaped glyphs,
//! outline commands and their primitives). The built-in stroke font is the
//! Newstroke glyph table; its layout follows the profile KiCad's renderer
//! uses (provenance noted at each rule).

pub mod contract;
mod face_metrics;
mod fake_style;
pub mod font_container;
mod multiline;
pub use multiline::{
    realize_stroke_text_multiline_a0, realize_stroke_text_multiline_profile_a0,
    realize_stroke_text_multiline_spaced_a0,
};
pub mod font_outline;
mod opentype;
mod stroke_font;
pub mod text_bezier;
mod text_box_wrap;
pub mod text_contours;
pub mod text_layout;
mod text_markup;
pub mod text_shaping;
pub mod text_topology;
pub use text_box_wrap::wrap_stroke_text_box;

pub use contract::{
    DefaultIgnorablePolicy, FiniteFloat, FiniteFloatError, FontVariationCoordinate, OpenTypeTag,
    OutlineClose, OutlineCommand, OutlineCurveTo, OutlineLineTo, OutlineMoveTo, OutlineQuadTo,
    SafeInteger, SafeIntegerError, Sha256Hex, ShapedGlyph, ShapingBufferProperties,
    ShapingClusterLevel, ShapingFeature, ShapingInput, StableTextId, StableTextIdError,
    TextDirection, ValidationError, validate_font_sha256, validate_font_variations,
    validate_shaping_input,
};

pub use face_metrics::windows_cell_em;
pub use font_outline::{
    FONT_OUTLINE_ENGINE, FontOutlineError, FontOutlineErrorKind, FontOutlineFace,
    FontOutlineFaceRequest, FontOutlineOutput, FontOutlineRequest, HINTED_FONT_OUTLINE_ENGINE,
    HintedFontOutlineFace, extract_font_outline_a0,
};
pub use text_bezier::{
    TextBezierError, TextBezierErrorKind, TextBezierOutput, TextPoint, flatten_cubic_bezier,
    flatten_quadratic_bezier,
};
pub use text_contours::{
    OUTLINE_FACE_SCALER, SUBSCRIPT_FACE_SCALER, SUBSCRIPT_SUPERSCRIPT_SIZE_RATIO,
    SUBSCRIPT_VERTICAL_OFFSET_RATIO, SUPERSCRIPT_VERTICAL_OFFSET_RATIO, TEXT_BEZIER_ERROR,
    TextContour, TextContourError, TextContourErrorKind, TextContourOutput, TextContourRequest,
    TextContourSession, shape_text_contours_a0, shape_text_contours_hinted_a0,
};
pub use text_layout::{
    TEXT_HEIGHT_FUDGE_FACTOR, TextLayoutRequest, layout_single_line_text_a0,
    layout_single_line_text_hinted_a0,
};
pub use text_shaping::{
    TEXT_SHAPING_ENGINE, TextShapingError, TextShapingErrorKind, TextShapingOutput, shape_text_a0,
};
pub use text_topology::{
    TextContourRegion, TextTopologyOutput, fracture_text_contours_a0, group_text_contours_a0,
};

pub use opentype::{
    OPENTYPE_REALIZATION_ENGINE, OpenTypeContour, OpenTypeError, OpenTypeErrorKind, OpenTypeGlyph,
    OpenTypeOutput, OpenTypePoint, OpenTypeRegion, OpenTypeRequest, realize_opentype,
};

use crate::stroke_font::{NEWSTROKE_GLYPH_DATA, NEWSTROKE_GLYPH_OFFSETS, NEWSTROKE_WIDTH_UNITS};
use std::fmt;

#[doc(hidden)]
pub use crate::text_markup::{
    TextMarkupError, TextMarkupErrorKind, TextMarkupMarker, TextMarkupNode, parse_text_markup,
};

/// Return the built-in stroke font's advance-width units for one supported codepoint.
#[doc(hidden)]
pub fn stroke_width_units(character: char) -> Option<u8> {
    let index = (character as usize).checked_sub(0x20)?;
    NEWSTROKE_WIDTH_UNITS.get(index).copied()
}

const STROKE_SCALE: f64 = 1.0 / 21.0;
const FONT_OFFSET: f64 = -8.0;
const ITALIC_TILT: f64 = 1.0 / 8.0;
const SUPER_SUB_SIZE_MULTIPLIER: f64 = 0.8;
const SUPER_HEIGHT_OFFSET: f64 = 0.35;
const SUB_HEIGHT_OFFSET: f64 = 0.15;
const OVERBAR_POSITION_FACTOR: f64 = 1.23;
const OVERBAR_TRIM_RATIO: f64 = 0.1;

/// Horizontal placement of a single realized text line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextHorizontalAlignment {
    Left,
    Center,
    Right,
}

/// Vertical placement of a single realized text line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextVerticalAlignment {
    Top,
    Center,
    Bottom,
}

/// One stroke-font text realization request in source millimetres.
///
/// Positive source angles use a y-down placement convention (KiCad's). Newlines
/// are not laid out as a text block by this single-line API; an embedded
/// newline follows missing-glyph fallback.
#[derive(Clone, Copy, Debug)]
pub struct StrokeTextRequest<'a> {
    pub text: &'a str,
    pub position_x_mm: f64,
    pub position_y_mm: f64,
    pub size_x_mm: f64,
    pub size_y_mm: f64,
    pub angle_degrees: f64,
    pub horizontal_alignment: TextHorizontalAlignment,
    pub vertical_alignment: TextVerticalAlignment,
    pub mirrored: bool,
    pub italic: bool,
    pub bold: bool,
    /// Authored thickness in millimetres. `None` applies the automatic
    /// normal/bold stroke thickness rule (KiCad's).
    pub stroke_width_mm: Option<f64>,
}

/// How a stroke realization slants italic text: part of a
/// [`StrokeTextProfile`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StrokeItalicSlant {
    /// The realizer's own rule: each placed point moves along x by its y
    /// (millimetres, y down, from the request's position, after the line,
    /// alignment and script offsets) times the tilt.
    #[default]
    PositionLine,
    /// KiCad's: each glyph's scaled point is sheared about the glyph's own
    /// baseline, its top to the right, before the cursor, line and script
    /// offsets move it (`STROKE_GLYPH::Transform`, `point *= aGlyphSize;
    /// point.x -= point.y * aTilt; point += aOffset`, common/font/glyph.cpp,
    /// with `aTilt` `ITALIC_TILT` and `aOffset` the cursor,
    /// common/font/stroke_font.cpp; KiCad 10.0.8).
    GlyphBaseline,
}

/// How a single-line stroke realization places a tab: part of a
/// [`StrokeTextProfile`]. A block's lines
/// ([`realize_stroke_text_multiline_a0`]) always take KiCad's stops.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StrokeTabRule {
    /// The realizer's own rule: a tab is a codepoint the font lacks, drawn
    /// and advanced as `?` and counted in `missing_glyphs`.
    #[default]
    MissingGlyph,
    /// KiCad's: a tab moves the cursor to the next stop, every four columns
    /// of the text's width from the start of its markup run, a space's width
    /// in (`STROKE_FONT::GetTextAsGlyphs`, common/font/stroke_font.cpp:225-240;
    /// KiCad 10.0.8). It draws nothing.
    ColumnStops,
}

/// The rules a stroke realization follows beyond its request. The default
/// keeps the realizer's own rules; [`StrokeTextProfile::kicad`] is the one
/// KiCad draws its stroke font with.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StrokeTextProfile {
    pub italic_slant: StrokeItalicSlant,
    pub tabs: StrokeTabRule,
}

impl StrokeTextProfile {
    /// KiCad's stroke-font rules: italic slanted about each glyph's baseline,
    /// tabs to KiCad's column stops.
    #[must_use]
    pub const fn kicad() -> Self {
        Self {
            italic_slant: StrokeItalicSlant::GlyphBaseline,
            tabs: StrokeTabRule::ColumnStops,
        }
    }
}

/// One placed stroke-text point in source millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeTextPoint {
    pub x_mm: f64,
    pub y_mm: f64,
}

/// One connected pen-down path. Pen-up markers always split polylines.
#[derive(Clone, Debug, PartialEq)]
pub struct StrokeTextPolyline {
    pub points: Vec<StrokeTextPoint>,
}

/// Realized centerlines and source-font metrics.
#[derive(Clone, Debug, PartialEq)]
pub struct StrokeTextOutput {
    pub polylines: Vec<StrokeTextPolyline>,
    /// Centerline bounds `[min_x, min_y, max_x, max_y]` in millimetres.
    /// Stroke-radius expansion is intentionally left to the consumer.
    pub bounds_mm: Option<[f64; 4]>,
    /// Actual cursor advance, including `?` fallback for unsupported glyphs.
    pub advance_width_mm: f64,
    /// Width used for alignment (the KiCad Monkey/Python reference rule).
    /// Unsupported glyphs contribute no width here even though realization
    /// draws and advances by `?`.
    pub alignment_width_mm: f64,
    pub effective_stroke_width_mm: f64,
    pub missing_glyphs: usize,
    pub markup_nodes: usize,
    pub point_count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StrokeTextErrorKind {
    ResourceLimit,
    InvalidInput,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StrokeTextError {
    pub kind: StrokeTextErrorKind,
    pub message: &'static str,
}

impl fmt::Display for StrokeTextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for StrokeTextError {}

/// Realize text in the built-in stroke font as ordered, disconnected polylines.
///
/// The returned coordinates use the same y-down millimetre space as PCB and
/// footprint source values. Alignment is applied before mirroring, the source
/// rotation transform, and translation. A source angle of `+90` maps local
/// `+X` toward global `-Y`. Markup supports the `~{overbar}`, `_{subscript}`,
/// and `^{superscript}` rules (KiCad's markup). Unsupported
/// codepoints are drawn with `?` and counted in `missing_glyphs`.
pub fn realize_stroke_text_a0(
    request: StrokeTextRequest<'_>,
) -> Result<StrokeTextOutput, StrokeTextError> {
    realize_stroke_text_profile_a0(request, StrokeTextProfile::default())
}

/// [`realize_stroke_text_a0`] following `profile`'s rules.
pub fn realize_stroke_text_profile_a0(
    request: StrokeTextRequest<'_>,
    profile: StrokeTextProfile,
) -> Result<StrokeTextOutput, StrokeTextError> {
    realize_stroke_text_line(request, false, false, profile)
}

/// [`realize_stroke_text_a0`] laid out as pcbnew plots board text: the pen is
/// clamped to a quarter of the smaller text size (size 1 mm with thickness
/// 0.3 plots a 0.25 mm pen), left- and right-justified text moves inward
/// by the pen / 1.52 (KiCad `FONT::getLinePositions`; measured with kicad-cli
/// 10.0.5 at every size and angle; centred text has none), and the line sits
/// where `FONT::getLinePositions` puts it for its vertical justification.
pub fn realize_stroke_text_plot_a0(
    request: StrokeTextRequest<'_>,
) -> Result<StrokeTextOutput, StrokeTextError> {
    realize_stroke_text_plot_profile_a0(request, StrokeTextProfile::default())
}

/// [`realize_stroke_text_plot_a0`] following `profile`'s rules.
pub fn realize_stroke_text_plot_profile_a0(
    request: StrokeTextRequest<'_>,
    profile: StrokeTextProfile,
) -> Result<StrokeTextOutput, StrokeTextError> {
    realize_stroke_text_line(request, false, true, profile)
}

fn realize_stroke_text_pcb_line(
    request: StrokeTextRequest<'_>,
    profile: StrokeTextProfile,
) -> Result<StrokeTextOutput, StrokeTextError> {
    realize_stroke_text_line(request, true, true, profile)
}

/// pcbnew's plotted pen: an authored pen clamped to a quarter of the smaller
/// text size.
fn plot_request(request: StrokeTextRequest<'_>) -> StrokeTextRequest<'_> {
    let minimum_size = request.size_x_mm.abs().min(request.size_y_mm.abs());
    StrokeTextRequest {
        stroke_width_mm: request.stroke_width_mm.map(|width| {
            if minimum_size != 0.0 {
                width.min(minimum_size * 0.25)
            } else {
                width
            }
        }),
        ..request
    }
}

fn realize_stroke_text_line(
    request: StrokeTextRequest<'_>,
    pcb_tabs: bool,
    plot: bool,
    profile: StrokeTextProfile,
) -> Result<StrokeTextOutput, StrokeTextError> {
    let request = if plot { plot_request(request) } else { request };
    validate_request(request)?;
    if request.text.is_empty() {
        return Ok(StrokeTextOutput {
            polylines: Vec::new(),
            bounds_mm: None,
            advance_width_mm: 0.0,
            alignment_width_mm: 0.0,
            effective_stroke_width_mm: effective_stroke_width(request),
            missing_glyphs: 0,
            markup_nodes: 0,
            point_count: 0,
        });
    }
    let (nodes, markup_nodes) = parsed_markup(request.text)?;
    let alignment_width_mm = if pcb_tabs {
        pcb_markup_width(request.text, &nodes, request.size_x_mm)?
    } else if profile.tabs == StrokeTabRule::ColumnStops {
        tab_stop_markup_width(request.text, &nodes, request.size_x_mm)?
    } else {
        markup_width(request.text, &nodes) * request.size_x_mm
    };
    if !alignment_width_mm.is_finite() {
        return Err(invalid_geometry_error());
    }
    // KiCad's FONT::getLinePositions moves left- and right-justified stroke
    // text inward by the pen width / 1.52 (measured with kicad-cli 10.0.5:
    // the shift is width / 1.52 at every size and angle; centred text has
    // none).
    let justify_inset = if plot {
        effective_stroke_width(request) / 1.52
    } else {
        0.0
    };
    let cursor = match request.horizontal_alignment {
        TextHorizontalAlignment::Left => justify_inset,
        TextHorizontalAlignment::Center => -alignment_width_mm / 2.0,
        TextHorizontalAlignment::Right => -alignment_width_mm - justify_inset,
    };
    let initial_cursor = cursor;
    let mut state = RealizationState {
        request,
        polylines: Vec::new(),
        point_count: 0,
        missing_glyphs: 0,
        cursor,
        offset_y: if plot {
            plot_vertical_offset(request)
        } else {
            vertical_offset(request)
        },
        pcb_tabs,
        profile,
    };
    state.walk(request.text, &nodes)?;
    let advance_width_mm = state.cursor - initial_cursor;
    if !advance_width_mm.is_finite() {
        return Err(invalid_geometry_error());
    }
    let bounds_mm = bounds(&state.polylines);
    Ok(StrokeTextOutput {
        polylines: state.polylines,
        bounds_mm,
        advance_width_mm,
        alignment_width_mm,
        effective_stroke_width_mm: effective_stroke_width(request),
        missing_glyphs: state.missing_glyphs,
        markup_nodes,
        point_count: state.point_count,
    })
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Style {
    Normal,
    Subscript,
    Superscript,
}

struct Frame<'a> {
    nodes: &'a [TextMarkupNode],
    index: usize,
    marker: Option<TextMarkupMarker>,
    bar_start: f64,
    style: Style,
}

struct RealizationState<'a> {
    request: StrokeTextRequest<'a>,
    polylines: Vec<StrokeTextPolyline>,
    point_count: usize,
    missing_glyphs: usize,
    cursor: f64,
    offset_y: f64,
    pcb_tabs: bool,
    profile: StrokeTextProfile,
}

impl RealizationState<'_> {
    fn walk(&mut self, text: &str, nodes: &[TextMarkupNode]) -> Result<(), StrokeTextError> {
        let mut frames = vec![Frame {
            nodes,
            index: 0,
            marker: None,
            bar_start: self.cursor,
            style: Style::Normal,
        }];
        while let Some(frame) = frames.last_mut() {
            let Some(node) = frame.nodes.get(frame.index) else {
                let closed = frames.pop().expect("frame presence was checked");
                if closed.marker == Some(TextMarkupMarker::Overbar) {
                    self.push_polyline([
                        self.transform(
                            closed.bar_start + self.request.size_x_mm * OVERBAR_TRIM_RATIO,
                            self.offset_y - self.request.size_y_mm * OVERBAR_POSITION_FACTOR,
                            false,
                        )?,
                        self.transform(
                            self.cursor - self.request.size_x_mm * OVERBAR_TRIM_RATIO,
                            self.offset_y - self.request.size_y_mm * OVERBAR_POSITION_FACTOR,
                            false,
                        )?,
                    ])?;
                }
                continue;
            };
            frame.index += 1;
            match node {
                TextMarkupNode::Text(span) => self.emit_chars(&text[span.clone()], frame.style)?,
                TextMarkupNode::Group { marker, children } => {
                    let style = child_style(frame.style, *marker);
                    frames.push(Frame {
                        nodes: children,
                        index: 0,
                        marker: Some(*marker),
                        bar_start: self.cursor,
                        style,
                    });
                }
            }
        }
        Ok(())
    }

    fn emit_chars(&mut self, characters: &str, style: Style) -> Result<(), StrokeTextError> {
        let scale = if style == Style::Normal {
            1.0
        } else {
            SUPER_SUB_SIZE_MULTIPLIER
        };
        let size_x = self.request.size_x_mm * scale;
        let size_y = self.request.size_y_mm * scale;
        let style_y = match style {
            Style::Normal => 0.0,
            Style::Subscript => size_y * SUB_HEIGHT_OFFSET,
            Style::Superscript => -size_y * SUPER_HEIGHT_OFFSET,
        };
        let tab_origin = self.cursor;
        let mut column = 0usize;
        let tab_stops = self.pcb_tabs || self.profile.tabs == StrokeTabRule::ColumnStops;
        for character in characters.chars() {
            if tab_stops && character == '\t' {
                self.cursor =
                    pcb_tab_cursor(tab_origin, self.cursor, self.request.size_x_mm, &mut column)?;
                column += 1;
                continue;
            }
            let Some((glyph, width)) = glyph(character).or_else(|| {
                self.missing_glyphs = self.missing_glyphs.saturating_add(1);
                glyph('?')
            }) else {
                continue;
            };
            if character == ' ' {
                self.cursor += if self.pcb_tabs {
                    pcb_advance(width * size_x)?
                } else {
                    width * size_x
                };
                column += 1;
                continue;
            }
            let start_x = glyph.first().map_or(0.0, |value| {
                (f64::from(*value) - f64::from(b'R')) * STROKE_SCALE
            });
            let mut current = Vec::new();
            let mut index = 2usize;
            while index + 1 < glyph.len() {
                if glyph[index] == b' ' && glyph[index + 1] == b'R' {
                    self.finish_glyph_stroke(&mut current)?;
                    index += 2;
                    continue;
                }
                let x = (f64::from(glyph[index]) - f64::from(b'R')) * STROKE_SCALE - start_x;
                let y =
                    (f64::from(glyph[index + 1]) - f64::from(b'R') + FONT_OFFSET) * STROKE_SCALE;
                current.push(match self.profile.italic_slant {
                    StrokeItalicSlant::PositionLine => self.transform(
                        x * size_x + self.cursor,
                        y * size_y + self.offset_y + style_y,
                        self.request.italic,
                    )?,
                    StrokeItalicSlant::GlyphBaseline => {
                        let mut glyph_x = x * size_x;
                        if self.request.italic {
                            glyph_x -= y * size_y * ITALIC_TILT;
                        }
                        self.transform(
                            glyph_x + self.cursor,
                            y * size_y + self.offset_y + style_y,
                            false,
                        )?
                    }
                });
                index += 2;
            }
            self.finish_glyph_stroke(&mut current)?;
            self.cursor += if self.pcb_tabs {
                pcb_advance(width * size_x)?
            } else {
                width * size_x
            };
            column += 1;
        }
        Ok(())
    }

    fn finish_glyph_stroke(
        &mut self,
        points: &mut Vec<StrokeTextPoint>,
    ) -> Result<(), StrokeTextError> {
        if points.len() >= 2 {
            self.push_polyline(std::mem::take(points))?;
        } else {
            points.clear();
        }
        Ok(())
    }

    fn push_polyline(
        &mut self,
        points: impl IntoIterator<Item = StrokeTextPoint>,
    ) -> Result<(), StrokeTextError> {
        let points = points.into_iter().collect::<Vec<_>>();
        self.point_count = self
            .point_count
            .checked_add(points.len())
            .ok_or_else(|| limit_error("Newstroke points exceed max_points"))?;
        self.polylines.push(StrokeTextPolyline { points });
        Ok(())
    }

    fn transform(
        &self,
        mut x: f64,
        y: f64,
        italic: bool,
    ) -> Result<StrokeTextPoint, StrokeTextError> {
        if italic {
            x += y * ITALIC_TILT;
        }
        if self.request.mirrored {
            x = -x;
        }
        let radians = (-self.request.angle_degrees).to_radians();
        let (sine, cosine) = radians.sin_cos();
        let point = StrokeTextPoint {
            x_mm: x * cosine - y * sine + self.request.position_x_mm,
            y_mm: x * sine + y * cosine + self.request.position_y_mm,
        };
        if !point.x_mm.is_finite() || !point.y_mm.is_finite() {
            return Err(invalid_geometry_error());
        }
        Ok(point)
    }
}

#[doc(hidden)]
pub fn stroke_text_alignment_width_mm(text: &str, size_x_mm: f64) -> Result<f64, StrokeTextError> {
    if !size_x_mm.is_finite() {
        return Err(invalid_geometry_error());
    }
    let (nodes, _) = parsed_markup(text)?;
    let width = markup_width(text, &nodes) * size_x_mm;
    if !width.is_finite() {
        return Err(invalid_geometry_error());
    }
    Ok(width)
}

fn validate_request(request: StrokeTextRequest<'_>) -> Result<(), StrokeTextError> {
    if ![
        request.position_x_mm,
        request.position_y_mm,
        request.size_x_mm,
        request.size_y_mm,
        request.angle_degrees,
    ]
    .into_iter()
    .all(f64::is_finite)
        || request
            .stroke_width_mm
            .is_some_and(|width| !width.is_finite() || width < 0.0)
    {
        return Err(StrokeTextError {
            kind: StrokeTextErrorKind::InvalidInput,
            message: "Newstroke request contains invalid geometry or stroke width",
        });
    }
    Ok(())
}

fn parsed_markup(text: &str) -> Result<(Vec<TextMarkupNode>, usize), StrokeTextError> {
    let mut nodes = 0usize;
    let parsed = parse_text_markup(text, &mut nodes).map_err(|error| StrokeTextError {
        kind: if error.kind == TextMarkupErrorKind::ResourceLimit {
            StrokeTextErrorKind::ResourceLimit
        } else {
            StrokeTextErrorKind::InvalidInput
        },
        message: error.message,
    })?;
    Ok((parsed, nodes))
}

fn vertical_offset(request: StrokeTextRequest<'_>) -> f64 {
    let cap_top = -20.0 / 21.0;
    let cap_bottom = 1.0 / 21.0;
    let cap_center = (cap_top + cap_bottom) / 2.0;
    match request.vertical_alignment {
        TextVerticalAlignment::Center => (-cap_center - cap_bottom + 0.0024) * request.size_y_mm,
        TextVerticalAlignment::Top => (-cap_top + 0.0024) * request.size_y_mm,
        TextVerticalAlignment::Bottom => (-cap_bottom + 0.0024) * request.size_y_mm,
    }
}

/// pcbnew's line origin for stroke text (KiCad `FONT::getLinePositions`):
/// one text height below the anchor less 0.052 of the pen, then up by the
/// line height (1.17 text heights) for bottom-justified text and by half of
/// it for centred text. A block's further lines are placed by
/// `multiline.rs`.
fn plot_vertical_offset(request: StrokeTextRequest<'_>) -> f64 {
    let size = request.size_y_mm;
    let top = size - effective_stroke_width(request) * 0.052;
    let height = size * 1.17;
    match request.vertical_alignment {
        TextVerticalAlignment::Top => top,
        TextVerticalAlignment::Center => top - height / 2.0,
        TextVerticalAlignment::Bottom => top - height,
    }
}

fn effective_stroke_width(request: StrokeTextRequest<'_>) -> f64 {
    let minimum_size = request.size_x_mm.abs().min(request.size_y_mm.abs());
    if let Some(width) = request.stroke_width_mm {
        return width;
    }
    let text_width = if request.size_x_mm.abs() != 0.0 {
        request.size_x_mm.abs()
    } else {
        request.size_y_mm.abs()
    };
    if text_width == 0.0 {
        return 0.15;
    }
    let mut width = if request.bold {
        text_width / 5.0
    } else {
        text_width / 8.0
    };
    if minimum_size != 0.0 {
        width = width.min(minimum_size * 0.25);
    }
    width
}

fn markup_width(text: &str, nodes: &[TextMarkupNode]) -> f64 {
    let mut width = 0.0;
    let mut frames = vec![Frame {
        nodes,
        index: 0,
        marker: None,
        bar_start: 0.0,
        style: Style::Normal,
    }];
    while let Some(frame) = frames.last_mut() {
        let Some(node) = frame.nodes.get(frame.index) else {
            frames.pop();
            continue;
        };
        frame.index += 1;
        match node {
            TextMarkupNode::Text(span) => {
                let scale = if frame.style == Style::Normal {
                    1.0
                } else {
                    SUPER_SUB_SIZE_MULTIPLIER
                };
                width += text[span.clone()]
                    .chars()
                    .filter_map(glyph)
                    .map(|(_, value)| value * scale)
                    .sum::<f64>();
            }
            TextMarkupNode::Group { marker, children } => {
                let style = child_style(frame.style, *marker);
                frames.push(Frame {
                    nodes: children,
                    index: 0,
                    marker: Some(*marker),
                    bar_start: width,
                    style,
                });
            }
        }
    }
    width
}

/// [`markup_width`], millimetres, with [`StrokeTabRule::ColumnStops`]: a tab
/// moves the width to its run's next stop as it moves the cursor.
fn tab_stop_markup_width(
    text: &str,
    nodes: &[TextMarkupNode],
    size_x: f64,
) -> Result<f64, StrokeTextError> {
    let mut width = 0.;
    let mut frames = vec![Frame {
        nodes,
        index: 0,
        marker: None,
        bar_start: 0.,
        style: Style::Normal,
    }];
    while let Some(frame) = frames.last_mut() {
        let Some(node) = frame.nodes.get(frame.index) else {
            frames.pop();
            continue;
        };
        frame.index += 1;
        match node {
            TextMarkupNode::Text(span) => {
                let scale = if frame.style == Style::Normal {
                    1.
                } else {
                    SUPER_SUB_SIZE_MULTIPLIER
                };
                let origin = width;
                let mut column = 0;
                for character in text[span.clone()].chars() {
                    if character == '\t' {
                        width = pcb_tab_cursor(origin, width, size_x, &mut column)?;
                    } else if let Some((_, value)) = glyph(character) {
                        width += value * size_x * scale;
                    }
                    column += 1;
                }
            }
            TextMarkupNode::Group { marker, children } => {
                let style = child_style(frame.style, *marker);
                frames.push(Frame {
                    nodes: children,
                    index: 0,
                    marker: Some(*marker),
                    bar_start: width,
                    style,
                });
            }
        }
    }
    Ok(width)
}

fn pcb_tab_cursor(
    origin: f64,
    cursor: f64,
    size_x: f64,
    column: &mut usize,
) -> Result<f64, StrokeTextError> {
    let space_width = glyph(' ').map_or(0., |(_, width)| width);
    *column = (*column / 4 + 1) * 4 - 1;
    let size_iu = multiline::source_iu(size_x)?;
    let origin_iu = multiline::round_iu(origin * 1e6)?;
    let cursor_iu = multiline::round_iu(cursor * 1e6)?;
    // Source assigns this expression to int: truncation, not KiROUND.
    let raw = origin_iu as f64 + size_iu as f64 * *column as f64 + size_iu as f64 * space_width;
    if !raw.is_finite() || raw.abs() > i32::MAX as f64 {
        return Err(invalid_geometry_error());
    }
    let mut next = raw.trunc() as i64;
    while next <= cursor_iu {
        *column = column.checked_add(4).ok_or_else(invalid_geometry_error)?;
        next = next
            .checked_add(size_iu * 4)
            .ok_or_else(invalid_geometry_error)?;
        if i32::try_from(next).is_err() || size_iu <= 0 {
            return Err(invalid_geometry_error());
        }
    }
    Ok(next as f64 / 1e6)
}

fn pcb_advance(mm: f64) -> Result<f64, StrokeTextError> {
    Ok(multiline::round_iu(mm * 1e6)? as f64 / 1e6)
}

fn pcb_markup_width(
    text: &str,
    nodes: &[TextMarkupNode],
    size_x: f64,
) -> Result<f64, StrokeTextError> {
    let mut width = 0.;
    let mut frames = vec![Frame {
        nodes,
        index: 0,
        marker: None,
        bar_start: 0.,
        style: Style::Normal,
    }];
    while let Some(frame) = frames.last_mut() {
        let Some(node) = frame.nodes.get(frame.index) else {
            frames.pop();
            continue;
        };
        frame.index += 1;
        match node {
            TextMarkupNode::Text(span) => {
                let scale = if frame.style == Style::Normal {
                    1.
                } else {
                    SUPER_SUB_SIZE_MULTIPLIER
                };
                let origin = width;
                let mut column = 0;
                for character in text[span.clone()].chars() {
                    if character == '\t' {
                        width = pcb_tab_cursor(origin, width, size_x, &mut column)?;
                    } else {
                        width += pcb_advance(
                            glyph(character)
                                .or_else(|| glyph('?'))
                                .map_or(0., |(_, value)| value * size_x * scale),
                        )?;
                    }
                    column += 1;
                }
            }
            TextMarkupNode::Group { marker, children } => {
                let style = child_style(frame.style, *marker);
                frames.push(Frame {
                    nodes: children,
                    index: 0,
                    marker: Some(*marker),
                    bar_start: width,
                    style,
                });
            }
        }
    }
    Ok(width)
}

fn child_style(style: Style, marker: TextMarkupMarker) -> Style {
    match marker {
        TextMarkupMarker::Overbar => style,
        TextMarkupMarker::Subscript => Style::Subscript,
        TextMarkupMarker::Superscript if style == Style::Subscript => Style::Subscript,
        TextMarkupMarker::Superscript => Style::Superscript,
    }
}

fn glyph(character: char) -> Option<(&'static [u8], f64)> {
    let index = (character as usize).checked_sub(0x20)?;
    let start = usize::try_from(*NEWSTROKE_GLYPH_OFFSETS.get(index)?).ok()?;
    let end = usize::try_from(*NEWSTROKE_GLYPH_OFFSETS.get(index + 1)?).ok()?;
    Some((
        NEWSTROKE_GLYPH_DATA.as_bytes().get(start..end)?,
        f64::from(*NEWSTROKE_WIDTH_UNITS.get(index)?) * STROKE_SCALE,
    ))
}

fn bounds(polylines: &[StrokeTextPolyline]) -> Option<[f64; 4]> {
    let mut result: Option<[f64; 4]> = None;
    for point in polylines.iter().flat_map(|polyline| &polyline.points) {
        match &mut result {
            Some(value) => {
                value[0] = value[0].min(point.x_mm);
                value[1] = value[1].min(point.y_mm);
                value[2] = value[2].max(point.x_mm);
                value[3] = value[3].max(point.y_mm);
            }
            None => result = Some([point.x_mm, point.y_mm, point.x_mm, point.y_mm]),
        }
    }
    result
}

fn limit_error(message: &'static str) -> StrokeTextError {
    StrokeTextError {
        kind: StrokeTextErrorKind::ResourceLimit,
        message,
    }
}

fn invalid_geometry_error() -> StrokeTextError {
    StrokeTextError {
        kind: StrokeTextErrorKind::InvalidInput,
        message: "Newstroke realization produced nonfinite geometry",
    }
}
