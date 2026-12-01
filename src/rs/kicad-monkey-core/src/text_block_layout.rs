//! Bounded KiCad multiline, tabbed, and markup outline-text layout.

use crate::text_contours::{HintedTextContourSession, TextRunStyle};
use crate::text_layout::{transform_contours, transform_point, validated_transform};
use crate::{
    TextContour, TextContourError, TextContourErrorKind, TextContourOutput,
    TextHorizontalAlignment, TextLayoutRequest, TextPoint, TextVerticalAlignment,
};
use cad_text_realization::{ShapingFeature, ShapingInput};
use cad_text_realization::{
    TextMarkupErrorKind, TextMarkupMarker, TextMarkupNode, parse_text_markup,
};
use std::ops::Range;

/// KiCad draws an outline (TrueType) text's em at 1.4 times its authored
/// size (`OUTLINE_FONT`'s size compensation, so its capitals stand about as
/// tall as the stroke font's). The shared realizer takes the em; this is the
/// one place KiCad's size convention meets it.
pub const KICAD_OUTLINE_EM_PER_SIZE: f64 = 1.4;
/// KiCad's baseline-to-baseline multiplier for outline text.
pub const KICAD_TEXT_INTERLINE_FACTOR: f64 = 1.68;
/// KiCad's four-character tab stop using an average character width of 0.6.
pub const KICAD_TEXT_TAB_WIDTH_FACTOR: f64 = 2.4;
/// KiCad's overbar baseline offset as a fraction of the character height.
pub const KICAD_TEXT_OVERBAR_HEIGHT_RATIO: f64 = 1.23;
// KiCad trims the overbar by one tenth of the character width at each end.
const OVERBAR_TRIM_RATIO: f64 = 0.1;
// `CALLBACK_GAL::DrawGlyph()` strokes ovals with error `strokeWidth / 180`.
const OVERBAR_STROKE_ERROR_DIVISOR: f64 = 180.0;

/// One multiline text request including fake bold/italic synthesis flags.
#[derive(Clone, Copy, Debug)]
pub struct TextBlockLayoutRequest<'a> {
    pub shaping: &'a ShapingInput,
    pub size_x: f64,
    pub size_y: f64,
    pub position_x: f64,
    pub position_y: f64,
    pub angle_degrees: f64,
    pub mirrored: bool,
    pub horizontal_alignment: TextHorizontalAlignment,
    pub vertical_alignment: TextVerticalAlignment,
    pub line_spacing: f64,
    pub stroke_width: f64,
    pub max_error: f64,
    pub fake_bold: bool,
    pub fake_italic: bool,
}

/// Positioned block contours and bounded construction accounting.
#[derive(Clone, Debug)]
pub struct TextBlockLayoutOutput {
    pub contours: Vec<TextContour>,
    /// Contiguous per-glyph (and per-overbar) contour counts in draw order,
    /// summing to `contours.len()`.
    pub contour_group_sizes: Vec<usize>,
    pub line_widths: Vec<f64>,
    pub width: f64,
    pub height: f64,
    pub glyphs: usize,
    pub outline_commands: usize,
    pub bezier_work_items: usize,
    pub peak_temporary_bezier_points: usize,
}

/// Plain baseline-local ink and source-owned placement for compact consumers.
/// Contours are a transient metric bridge; callers need not normalize or emit
/// them. Markup, tabs, multiple lines and synthetic faces use the block API.
pub struct PlainTextLayoutOutput {
    pub local: TextContourOutput,
    pub baseline: [f64; 2],
    /// Source Y-down linear basis, before glyph em compensation.
    pub x_axis: [f64; 2],
    pub y_axis: [f64; 2],
    pub em_compensation: f64,
}

/// Reuse the native hinted plain-run metrics and block alignment, without an
/// adapter-private copy of baseline, mirror or rotation conventions.
pub fn layout_plain_text_hinted_a0(
    font_bytes: &[u8],
    request: TextBlockLayoutRequest<'_>,
) -> Result<PlainTextLayoutOutput, TextContourError> {
    validate_request(request)?;
    if request.fake_bold
        || request.fake_italic
        || request.shaping.text.contains(['\n', '\r', '\t'])
        || ["_{", "^{", "~{"]
            .iter()
            .any(|marker| request.shaping.text.contains(*marker))
    {
        return Err(invalid(
            "$.text",
            "plain layout requires one unstyled text run",
        ));
    }
    let line = build_plain_line(font_bytes, request)?;
    let lines = [line];
    let metrics = block_metrics(request, &lines)?;
    let [line] = lines;
    assert_eq!(line.items.len(), 1, "one literal plain-text run");
    let PendingItem::Run(run) = line.items.into_iter().next().expect("plain run present") else {
        unreachable!("plain run contains no decoration")
    };
    let local = run.output;
    let transform = validated_transform(single_line_request(request, request.shaping))?;
    let baseline = transform_point(
        request.position_x + horizontal_offset(request.horizontal_alignment, metrics.width),
        request.position_y + metrics.vertical_offset,
        transform,
    )?;
    let linear = TextBlockLayoutRequest {
        position_x: 0.0,
        position_y: 0.0,
        ..request
    };
    let linear = validated_transform(single_line_request(linear, request.shaping))?;
    let x_axis = transform_point(1.0, 0.0, linear)?;
    let y_axis = transform_point(0.0, 1.0, linear)?;
    Ok(PlainTextLayoutOutput {
        local,
        baseline: [baseline.0, baseline.1],
        x_axis: [x_axis.0, x_axis.1],
        y_axis: [y_axis.0, y_axis.1],
        em_compensation: KICAD_OUTLINE_EM_PER_SIZE,
    })
}

fn build_plain_line(
    font_bytes: &[u8],
    request: TextBlockLayoutRequest<'_>,
) -> Result<PendingLine, TextContourError> {
    if request.shaping.text.is_empty() {
        return Err(invalid("$.text", "plain layout requires nonempty text"));
    }
    let spans = delimited_spans(&request.shaping.text, '\n', "$.lines")?;
    let mut work = AggregateWork::default();
    charge(
        &mut work.feature_inspections,
        request.shaping.features.len(),
        "$.features.inspections",
        "aggregate feature inspection limit exceeded",
    )?;
    let run_metadata_bytes = shaping_metadata_bytes(request.shaping)?;
    let session = HintedTextContourSession::new(font_bytes, request.shaping)?;
    let inputs = LineBuildInputs {
        session: &session,
        request,
        run_metadata_bytes,
    };
    build_line(&inputs, spans[0].clone(), &mut 0, &mut work)
}

struct PendingRun {
    x: f64,
    output: TextContourOutput,
}

/// One line item retained in markup source order for deferred placement.
enum PendingItem {
    Run(PendingRun),
    /// Overbar endpoints in unaligned line-local x coordinates.
    Bar {
        start_x: f64,
        end_x: f64,
    },
}

pub(crate) struct PendingLine {
    items: Vec<PendingItem>,
    pub(crate) width: f64,
}

struct BlockMetrics {
    interline: f64,
    height: f64,
    vertical_offset: f64,
    width: f64,
    line_widths: Vec<f64>,
}

#[derive(Default)]
pub(crate) struct AggregateWork {
    runs: usize,
    run_metadata_bytes: usize,
    feature_inspections: usize,
    feature_applications: usize,
    glyphs: usize,
    outline_commands: usize,
    bezier_work_items: usize,
    contours: usize,
    points: usize,
    peak_temporary_bezier_points: usize,
}

/// Render multiline/tabbed/markup text with one reusable shaping and hinted face.
pub fn layout_text_block_hinted_a0(
    font_bytes: &[u8],
    request: TextBlockLayoutRequest<'_>,
) -> Result<TextBlockLayoutOutput, TextContourError> {
    validate_request(request)?;
    let mut line_spans = delimited_spans(&request.shaping.text, '\n', "$.lines")?;
    // KiCad's `getLinePositions` splits with `wxStringSplit`, which never
    // emits a trailing empty segment: text ending in '\n' contributes no
    // extra line to the count used for vertical alignment.
    if line_spans.last().is_some_and(|span| span.is_empty()) {
        line_spans.pop();
    }
    let mut work = AggregateWork::default();
    charge(
        &mut work.feature_inspections,
        request.shaping.features.len(),
        "$.features.inspections",
        "aggregate feature inspection limit exceeded",
    )?;
    let run_metadata_bytes = shaping_metadata_bytes(request.shaping)?;
    let session = HintedTextContourSession::new(font_bytes, request.shaping)?;
    let inputs = LineBuildInputs {
        session: &session,
        request,
        run_metadata_bytes,
    };
    let mut markup_budget = 0usize;
    let mut lines = Vec::with_capacity(line_spans.len().min(256));
    for line_span in line_spans {
        lines.push(build_line(
            &inputs,
            line_span,
            &mut markup_budget,
            &mut work,
        )?);
    }

    let metrics = block_metrics(request, &lines)?;
    place_lines(request, lines, work, metrics)
}

fn block_metrics(
    request: TextBlockLayoutRequest<'_>,
    lines: &[PendingLine],
) -> Result<BlockMetrics, TextContourError> {
    let interline = request.size_y * KICAD_TEXT_INTERLINE_FACTOR * request.line_spacing;
    let height = request.size_y * cad_text_realization::TEXT_HEIGHT_FUDGE_FACTOR
        + interline * lines.len().saturating_sub(1) as f64;
    let vertical_offset = match request.vertical_alignment {
        TextVerticalAlignment::Top => request.size_y,
        TextVerticalAlignment::Center => request.size_y - height / 2.0,
        TextVerticalAlignment::Bottom => request.size_y - height,
    };
    if !interline.is_finite() || !height.is_finite() || !vertical_offset.is_finite() {
        return Err(invalid(
            "$.line_spacing",
            "derived text block metrics are not finite",
        ));
    }
    let width = lines.iter().map(|line| line.width).fold(0.0_f64, f64::max);
    let line_widths = lines.iter().map(|line| line.width).collect::<Vec<_>>();
    Ok(BlockMetrics {
        interline,
        height,
        vertical_offset,
        width,
        line_widths,
    })
}

fn place_lines(
    request: TextBlockLayoutRequest<'_>,
    lines: Vec<PendingLine>,
    work: AggregateWork,
    metrics: BlockMetrics,
) -> Result<TextBlockLayoutOutput, TextContourError> {
    let single_request = single_line_request(request, request.shaping);
    let transform = validated_transform(single_request)?;
    let mut contours = Vec::with_capacity(work.contours.min(256));
    let mut contour_group_sizes = Vec::new();
    for (line_index, line) in lines.into_iter().enumerate() {
        let horizontal_offset = horizontal_offset(request.horizontal_alignment, line.width);
        let line_y =
            request.position_y + metrics.vertical_offset + line_index as f64 * metrics.interline;
        for item in line.items {
            match item {
                PendingItem::Run(mut run) => {
                    let translation = (request.position_x + horizontal_offset + run.x, line_y);
                    if !translation.0.is_finite() || !translation.1.is_finite() {
                        return Err(invalid(
                            "$.position",
                            "aligned text run position is not finite",
                        ));
                    }
                    transform_contours(&mut run.output.contours, translation, transform)?;
                    contour_group_sizes.extend(run.output.contour_group_sizes);
                    contours.extend(run.output.contours);
                }
                PendingItem::Bar { start_x, end_x } => {
                    // The reference transforms the bar endpoints and then
                    // strokes the oval in final coordinates, so mirrored bars
                    // keep the reference's normalized point order.
                    let bar_y = line_y - request.size_y * KICAD_TEXT_OVERBAR_HEIGHT_RATIO;
                    let bar_x = request.position_x + horizontal_offset;
                    if !(bar_x + start_x).is_finite() || !(bar_x + end_x).is_finite() {
                        return Err(invalid(
                            "$.position",
                            "aligned overbar position is not finite",
                        ));
                    }
                    let start = transform_point(bar_x + start_x, bar_y, transform)?;
                    let end = transform_point(bar_x + end_x, bar_y, transform)?;
                    let points = stroke_segment_to_polygon(start, end, request.stroke_width);
                    if !points.is_empty() {
                        contours.push(TextContour { points });
                        contour_group_sizes.push(1);
                    }
                }
            }
        }
    }
    Ok(TextBlockLayoutOutput {
        contours,
        contour_group_sizes,
        line_widths: metrics.line_widths,
        width: metrics.width,
        height: metrics.height,
        glyphs: work.glyphs,
        outline_commands: work.outline_commands,
        bezier_work_items: work.bezier_work_items,
        peak_temporary_bezier_points: work.peak_temporary_bezier_points,
    })
}

fn horizontal_offset(alignment: TextHorizontalAlignment, width: f64) -> f64 {
    match alignment {
        TextHorizontalAlignment::Left => 0.0,
        TextHorizontalAlignment::Center => -width / 2.0,
        TextHorizontalAlignment::Right => -width,
    }
}

/// Shared read-only inputs threaded through one block layout.
pub(crate) struct LineBuildInputs<'a> {
    pub(crate) session: &'a HintedTextContourSession<'a>,
    pub(crate) request: TextBlockLayoutRequest<'a>,
    pub(crate) run_metadata_bytes: usize,
}

/// One open markup group on the explicit walk stack.
struct MarkupFrame<'a> {
    nodes: &'a [TextMarkupNode],
    index: usize,
    marker: Option<TextMarkupMarker>,
    bar_start: f64,
    style: TextRunStyle,
}

pub(crate) fn build_line(
    inputs: &LineBuildInputs<'_>,
    line_span: Range<usize>,
    markup_budget: &mut usize,
    work: &mut AggregateWork,
) -> Result<PendingLine, TextContourError> {
    let text = &inputs.request.shaping.text;
    let nodes = parse_text_markup(&text[line_span.clone()], markup_budget).map_err(|error| {
        TextContourError {
            kind: match error.kind {
                TextMarkupErrorKind::ResourceLimit => TextContourErrorKind::ResourceLimit,
                TextMarkupErrorKind::InvalidInput => TextContourErrorKind::InvalidInput,
            },
            path: error.path.to_owned(),
            message: error.message,
        }
    })?;
    let mut line = PendingLine {
        items: Vec::with_capacity(nodes.len().min(32)),
        width: 0.0,
    };
    // Group frames were already charged one markup node each by the parser, so
    // this explicit stack cannot outgrow the shared markup ceiling.
    let mut frames = vec![MarkupFrame {
        nodes: &nodes,
        index: 0,
        marker: None,
        bar_start: 0.0,
        style: TextRunStyle::Normal,
    }];
    while let Some(frame) = frames.last_mut() {
        let Some(node) = frame.nodes.get(frame.index) else {
            let closed = frames.pop().expect("frame presence was checked");
            if closed.marker == Some(TextMarkupMarker::Overbar) {
                append_overbar(inputs.request, closed.bar_start, &mut line, work)?;
            }
            continue;
        };
        frame.index += 1;
        match node {
            TextMarkupNode::Text(span) => {
                let style = frame.style;
                let text_span = (line_span.start + span.start)..(line_span.start + span.end);
                build_text_runs(inputs, text_span, style, &mut line, work)?;
            }
            TextMarkupNode::Group { marker, children } => {
                let style = child_style(frame.style, *marker);
                frames.push(MarkupFrame {
                    nodes: children,
                    index: 0,
                    marker: Some(*marker),
                    bar_start: line.width,
                    style,
                });
            }
        }
    }
    Ok(line)
}

/// Combine one parent style with a group marker exactly like the reference's
/// subscript/superscript flag pair: subscript wins once set, an overbar keeps
/// the surrounding style, and offsets never accumulate across nesting.
fn child_style(style: TextRunStyle, marker: TextMarkupMarker) -> TextRunStyle {
    match marker {
        TextMarkupMarker::Overbar => style,
        TextMarkupMarker::Subscript => TextRunStyle::Subscript,
        TextMarkupMarker::Superscript => {
            if style == TextRunStyle::Subscript {
                TextRunStyle::Subscript
            } else {
                TextRunStyle::Superscript
            }
        }
    }
}

fn build_text_runs(
    inputs: &LineBuildInputs<'_>,
    text_span: Range<usize>,
    style: TextRunStyle,
    line: &mut PendingLine,
    work: &mut AggregateWork,
) -> Result<(), TextContourError> {
    let LineBuildInputs {
        session,
        request,
        run_metadata_bytes,
    } = *inputs;
    let text = &request.shaping.text;
    let run_spans = delimited_spans(&text[text_span.clone()], '\t', "$.runs")?;
    let tab_width = request.size_x * KICAD_TEXT_TAB_WIDTH_FACTOR;
    for (run_index, local_span) in run_spans.iter().enumerate() {
        charge(&mut work.runs, 1, "$.runs", "text run limit exceeded")?;
        let run_span = (text_span.start + local_span.start)..(text_span.start + local_span.end);
        charge(
            &mut work.run_metadata_bytes,
            run_metadata_bytes,
            "$.runs.metadata",
            "aggregate text run metadata limit exceeded",
        )?;
        let run_input = shaping_run(request.shaping, run_span.clone(), work)?;
        let output = session.shape_input_styled(
            crate::TextContourRequest {
                shaping: &run_input,
                em_x: request.size_x * KICAD_OUTLINE_EM_PER_SIZE,
                em_y: request.size_y * KICAD_OUTLINE_EM_PER_SIZE,
                origin_x: 0.0,
                origin_y: 0.0,
                max_error: request.max_error,
                fake_bold: request.fake_bold,
                fake_italic: request.fake_italic,
            },
            style,
        )?;
        charge_output(work, &output)?;
        let advance = output.advance_x;
        line.items.push(PendingItem::Run(PendingRun {
            x: line.width,
            output,
        }));
        line.width += advance;
        if run_index + 1 < run_spans.len() {
            let intrusion = line.width.rem_euclid(tab_width);
            line.width += tab_width - intrusion;
        }
        if !line.width.is_finite() {
            return Err(invalid("$.runs", "derived tabbed line width is not finite"));
        }
    }
    Ok(())
}

fn append_overbar(
    request: TextBlockLayoutRequest<'_>,
    bar_start: f64,
    line: &mut PendingLine,
    work: &mut AggregateWork,
) -> Result<(), TextContourError> {
    if request.stroke_width <= 0.0 {
        return Ok(());
    }
    let trim = request.size_x * OVERBAR_TRIM_RATIO;
    let start_x = bar_start + trim;
    let end_x = line.width - trim;
    if !start_x.is_finite() || !end_x.is_finite() {
        return Err(invalid("$.markup", "derived overbar span is not finite"));
    }
    charge(
        &mut work.contours,
        1,
        "$.contours",
        "aggregate contour limit exceeded",
    )?;
    charge(
        &mut work.points,
        oval_polygon_point_count(request.stroke_width),
        "$.points",
        "aggregate point limit exceeded",
    )?;
    line.items.push(PendingItem::Bar { start_x, end_x });
    Ok(())
}

/// Port of the reference `_round_to_int`, KiCad's `KiROUND` for finite input.
fn round_to_int(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

/// Port of the reference `_arc_segment_count` for one full circle.
fn arc_segment_count(radius: f64, error: f64) -> i64 {
    let radius = radius.max(1e-9);
    let error = error.max(1e-9);
    let relative_error = error / radius;
    let arc_increment =
        (180.0 / std::f64::consts::PI * (1.0 - relative_error).max(-1.0).acos() * 2.0)
            .min(360.0 / 8.0);
    round_to_int(360.0 / arc_increment).max(2)
}

/// Full-circle segment count for one stroked oval of the given width.
fn oval_segment_count(width: f64) -> usize {
    let segments = arc_segment_count(width / 2.0, width / OVERBAR_STROKE_ERROR_DIVISOR).max(8);
    usize::try_from(segments)
        .expect("segment count is positive")
        .div_ceil(8)
        * 8
}

/// Retained point count for one positive-width stroked oval polygon.
fn oval_polygon_point_count(width: f64) -> usize {
    oval_segment_count(width) + 4
}

/// Port KiCad's ERROR_INSIDE `TransformOvalToPolygon()` point order.
fn stroke_segment_to_polygon(start: (f64, f64), end: (f64, f64), width: f64) -> Vec<TextPoint> {
    if width <= 0.0 {
        return Vec::new();
    }
    let (mut start_x, mut start_y) = start;
    let (mut end_x, mut end_y) = end;
    let mut delta_x = end_x - start_x;
    let mut delta_y = end_y - start_y;
    if delta_x < 0.0 {
        std::mem::swap(&mut start_x, &mut end_x);
        std::mem::swap(&mut start_y, &mut end_y);
        delta_x = end_x - start_x;
        delta_y = end_y - start_y;
    }
    let segment_length = delta_x.hypot(delta_y);
    let radius = width / 2.0;
    let segments = oval_segment_count(width);
    let delta = std::f64::consts::PI * 2.0 / segments as f64;
    let (unit_x, unit_y) = if segment_length > 1e-12 {
        (delta_x / segment_length, delta_y / segment_length)
    } else {
        (1.0, 0.0)
    };
    let place = |local_x: f64, local_y: f64| TextPoint {
        x: start_x + local_x * unit_x - local_y * unit_y,
        y: start_y + local_x * unit_y + local_y * unit_x,
    };
    let mut points = Vec::with_capacity(segments + 4);
    for index in 0..segments / 2 {
        let angle = delta / 2.0 + index as f64 * delta;
        points.push(place(
            segment_length + radius * angle.sin(),
            -radius * angle.cos(),
        ));
    }
    points.push(place(segment_length, radius));
    points.push(place(0.0, radius));
    for index in 0..segments / 2 {
        let angle = delta / 2.0 + index as f64 * delta;
        points.push(place(-radius * angle.sin(), radius * angle.cos()));
    }
    points.push(place(0.0, -radius));
    points.push(place(segment_length, -radius));
    points
}

fn single_line_request<'a>(
    request: TextBlockLayoutRequest<'a>,
    shaping: &'a ShapingInput,
) -> TextLayoutRequest<'a> {
    TextLayoutRequest {
        shaping,
        em_x: request.size_x * KICAD_OUTLINE_EM_PER_SIZE,
        em_y: request.size_y * KICAD_OUTLINE_EM_PER_SIZE,
        alignment_height: request.size_y,
        position_x: request.position_x,
        position_y: request.position_y,
        angle_degrees: request.angle_degrees,
        mirrored: request.mirrored,
        horizontal_alignment: request.horizontal_alignment,
        vertical_alignment: request.vertical_alignment,
        max_error: request.max_error,
    }
}

pub(crate) fn validate_request(
    request: TextBlockLayoutRequest<'_>,
) -> Result<(), TextContourError> {
    if !request.line_spacing.is_finite() || request.line_spacing <= 0.0 {
        return Err(invalid(
            "$.line_spacing",
            "line spacing must be positive and finite",
        ));
    }
    let tab_width = request.size_x * KICAD_TEXT_TAB_WIDTH_FACTOR;
    if !tab_width.is_finite() || tab_width <= 0.0 {
        return Err(invalid(
            "$.size_x",
            "derived tab width must be positive and finite",
        ));
    }
    if !request.stroke_width.is_finite() {
        return Err(invalid("$.stroke_width", "stroke width must be finite"));
    }
    Ok(())
}

fn delimited_spans(
    text: &str,
    delimiter: char,
    path: &'static str,
) -> Result<Vec<Range<usize>>, TextContourError> {
    let _ = path;
    let mut spans = Vec::new();
    let mut start = 0usize;
    for (index, character) in text.char_indices() {
        if character == delimiter {
            spans.push(start..index);
            start = index + character.len_utf8();
        }
    }
    spans.push(start..text.len());
    Ok(spans)
}

fn shaping_run(
    base: &ShapingInput,
    span: Range<usize>,
    work: &mut AggregateWork,
) -> Result<ShapingInput, TextContourError> {
    Ok(ShapingInput {
        buffer_properties: base.buffer_properties.clone(),
        direction: base.direction,
        face_index: base.face_index,
        features: rebase_features(&base.features, span.clone(), work)?,
        font_id: base.font_id.clone(),
        font_sha256: base.font_sha256.clone(),
        language: base.language.clone(),
        scale_x: base.scale_x,
        scale_y: base.scale_y,
        script: base.script.clone(),
        text: base.text[span].to_owned(),
        text_index_unit: base.text_index_unit.clone(),
        variations: base.variations.clone(),
    })
}

fn rebase_features(
    features: &[ShapingFeature],
    span: Range<usize>,
    work: &mut AggregateWork,
) -> Result<Vec<ShapingFeature>, TextContourError> {
    charge(
        &mut work.feature_inspections,
        features.len(),
        "$.features.inspections",
        "aggregate feature inspection limit exceeded",
    )?;
    let run_start = u32::try_from(span.start)
        .map_err(|_| resource("$.features", "text feature offset exceeds uint32"))?;
    let run_end = u32::try_from(span.end)
        .map_err(|_| resource("$.features", "text feature offset exceeds uint32"))?;
    let mut rebased_features = Vec::with_capacity(features.len().min(16));
    for feature in features {
        if feature.end <= run_start || feature.start >= run_end {
            continue;
        }
        charge(
            &mut work.feature_applications,
            1,
            "$.features.applications",
            "aggregate feature application limit exceeded",
        )?;
        let mut rebased = feature.clone();
        rebased.start = feature.start.max(run_start) - run_start;
        rebased.end = if feature.end == u32::MAX {
            u32::MAX
        } else {
            feature.end.min(run_end) - run_start
        };
        rebased_features.push(rebased);
    }
    Ok(rebased_features)
}

pub(crate) fn shaping_metadata_bytes(input: &ShapingInput) -> Result<usize, TextContourError> {
    let mut total = input.font_id.len().checked_add(input.font_sha256.0.len());
    total = total.and_then(|value| value.checked_add(input.text_index_unit.len()));
    total =
        total.and_then(|value| value.checked_add(input.language.as_deref().map_or(0, str::len)));
    total = total.and_then(|value| {
        value.checked_add(input.script.as_ref().map_or(0, |script| script.0.len()))
    });
    for feature in &input.features {
        total = total.and_then(|value| value.checked_add(feature.tag.0.len()));
    }
    for variation in &input.variations {
        total = total.and_then(|value| value.checked_add(variation.axis.0.len()));
    }
    total.ok_or_else(|| resource("$.runs.metadata", "text run metadata byte count overflowed"))
}

fn charge_output(
    work: &mut AggregateWork,
    output: &TextContourOutput,
) -> Result<(), TextContourError> {
    charge(
        &mut work.glyphs,
        output.glyphs,
        "$.glyphs",
        "aggregate shaped glyph limit exceeded",
    )?;
    charge(
        &mut work.outline_commands,
        output.outline_commands,
        "$.outline_commands",
        "aggregate outline command limit exceeded",
    )?;
    charge(
        &mut work.bezier_work_items,
        output.bezier_work_items,
        "$.bezier_work",
        "aggregate Bezier work limit exceeded",
    )?;
    charge(
        &mut work.contours,
        output.contours.len(),
        "$.contours",
        "aggregate contour limit exceeded",
    )?;
    let points = output
        .contours
        .iter()
        .try_fold(0usize, |total, contour| {
            total.checked_add(contour.points.len())
        })
        .ok_or_else(|| resource("$.points", "aggregate point count overflowed"))?;
    charge(
        &mut work.points,
        points,
        "$.points",
        "aggregate point limit exceeded",
    )?;
    work.peak_temporary_bezier_points = work
        .peak_temporary_bezier_points
        .max(output.peak_temporary_bezier_points);
    Ok(())
}

fn charge(
    total: &mut usize,
    amount: usize,
    _path: &'static str,
    _message: &'static str,
) -> Result<(), TextContourError> {
    let next = *total + amount;
    *total = next;
    Ok(())
}

fn invalid(path: &'static str, message: &'static str) -> TextContourError {
    TextContourError {
        kind: TextContourErrorKind::InvalidInput,
        path: path.to_owned(),
        message,
    }
}

fn resource(path: &'static str, message: &'static str) -> TextContourError {
    TextContourError {
        kind: TextContourErrorKind::ResourceLimit,
        path: path.to_owned(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_text_realization::OpenTypeTag;

    fn feature(tag: &str, start: u32, end: u32) -> ShapingFeature {
        ShapingFeature {
            end,
            start,
            tag: OpenTypeTag(tag.to_owned()),
            value: 0,
        }
    }

    #[test]
    fn utf8_and_global_feature_ranges_rebase_in_source_order_under_exact_work() {
        let features = vec![
            feature("kern", 0, u32::MAX),
            feature("liga", 0, 2),
            feature("calt", 3, 4),
        ];
        let mut work = AggregateWork::default();
        let first = rebase_features(&features, 0..2, &mut work).unwrap();
        let second = rebase_features(&features, 3..4, &mut work).unwrap();

        assert_eq!(
            first
                .iter()
                .map(|item| (item.tag.0.as_str(), item.start, item.end))
                .collect::<Vec<_>>(),
            [("kern", 0, u32::MAX), ("liga", 0, 2)]
        );
        assert_eq!(
            second
                .iter()
                .map(|item| (item.tag.0.as_str(), item.start, item.end))
                .collect::<Vec<_>>(),
            [("kern", 0, u32::MAX), ("calt", 0, 1)]
        );
        assert_eq!(work.feature_inspections, 6);
        assert_eq!(work.feature_applications, 4);
    }
}
