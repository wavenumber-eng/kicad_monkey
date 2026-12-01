//! Top-level schematic graphics, rule-area, and image projection.

use super::*;
use crate::plotter_types::{ArcThreePoint, BezierCurve, PlotterRect};

const NOTES_COLOR: &str = "#0000C2FF";
const BACKGROUND_COLOR: &str = "#F5F4EFFF";
const DEFAULT_GRAPHIC_WIDTH_MM: f64 = 0.1524;

#[derive(Clone)]
struct GraphicStyle {
    fill: PlotterFill,
    stroke: Stroke,
    fill_color: Option<String>,
}

pub(super) fn append_graphic_records(
    source: &str,
    spans: &GraphicSpans,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    append_shape_family(
        source,
        &spans.polylines,
        SchematicGraphicRecordKind::GraphicPolyline,
        budget,
        records,
    )?;
    append_shape_family(
        source,
        &spans.arcs,
        SchematicGraphicRecordKind::GraphicArc,
        budget,
        records,
    )?;
    append_shape_family(
        source,
        &spans.circles,
        SchematicGraphicRecordKind::GraphicCircle,
        budget,
        records,
    )?;
    append_shape_family(
        source,
        &spans.rectangles,
        SchematicGraphicRecordKind::GraphicRectangle,
        budget,
        records,
    )?;
    append_shape_family(
        source,
        &spans.beziers,
        SchematicGraphicRecordKind::GraphicBezier,
        budget,
        records,
    )
}

fn append_shape_family(
    source: &str,
    spans: &[FormSpan],
    kind: SchematicGraphicRecordKind,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in spans {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, span)?;
            let operations = shape_operations(&form, kind, false)?;
            if operations.is_empty() {
                return Ok(());
            }
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            records.push(SchematicPlotRecord::Graphic(SchematicGraphicRecord {
                uuid,
                kind,
                operations,
            }));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, span));
    }
    Ok(())
}

pub(super) fn append_rule_area_records(
    source: &str,
    spans: &GraphicSpans,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in &spans.rule_areas {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, span)?;
            let Some((shape_form, shape, kind)) = first_rule_shape(&form) else {
                return Ok(());
            };
            let operations = shape_operations(shape_form, kind, true)?;
            if operations.is_empty() {
                return Ok(());
            }
            let uuid = child_string(shape_form, "uuid").unwrap_or_default();
            records.push(SchematicPlotRecord::RuleArea(SchematicRuleAreaRecord {
                uuid,
                shape,
                locked: bool_child(&form, "locked", false),
                exclude_from_sim: bool_child(&form, "exclude_from_sim", false),
                in_bom: bool_child(&form, "in_bom", true),
                on_board: bool_child(&form, "on_board", true),
                dnp: bool_child(&form, "dnp", false),
                operations,
            }));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, span));
    }
    Ok(())
}

pub(super) fn append_image_records(
    source: &str,
    spans: &GraphicSpans,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in &spans.images {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, span)?;
            let [x, y] = child(&form, "at").map_or(Ok([0, 0]), parse_point)?;
            let scale = child(&form, "scale").map_or(Ok(1.0), |value| number_at(value, 1))?;
            if !scale.is_finite() || scale <= 0.0 {
                return Err(model_error(
                    "Schematic image scale must be finite and positive",
                ));
            }
            let data_values = child(&form, "data").and_then(list).unwrap_or(&[]);
            let encoded = data_values
                .iter()
                .skip(1)
                .filter_map(text)
                .map(str::trim)
                .collect::<String>();
            let decoded = image_decode::decode_base64(&encoded)?;
            let metadata = image_decode::image_metadata(&decoded)?;
            let width_nm = image_decode::extent_nm(metadata.width, scale, metadata.ppi_x)?;
            let height_nm = image_decode::extent_nm(metadata.height, scale, metadata.ppi_y)?;
            if width_nm < 0 || height_nm < 0 {
                return Err(model_error("Schematic image extents must be non-negative"));
            }
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            let image_format = metadata.format.as_str().to_owned();
            records.push(SchematicPlotRecord::Image(SchematicImageRecord {
                uuid,
                scale,
                image_format: image_format.clone(),
                width_nm,
                height_nm,
                operations: vec![SchematicPlotOperation::PlotImage(PlotterImage {
                    x,
                    y,
                    width_nm,
                    height_nm,
                    scale,
                    image_data_b64: encoded,
                    image_format,
                    stroke_color: Some(NOTES_COLOR.to_owned()),
                })],
            }));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, span));
    }
    Ok(())
}

fn first_rule_shape(
    form: &Sexp,
) -> Option<(&Sexp, SchematicRuleAreaShape, SchematicGraphicRecordKind)> {
    list(form)?.iter().skip(1).find_map(|value| {
        let head = list(value)?.first().and_then(text)?;
        match head {
            "polyline" => Some((
                value,
                SchematicRuleAreaShape::Polyline,
                SchematicGraphicRecordKind::GraphicPolyline,
            )),
            "rectangle" => Some((
                value,
                SchematicRuleAreaShape::Rectangle,
                SchematicGraphicRecordKind::GraphicRectangle,
            )),
            "arc" => Some((
                value,
                SchematicRuleAreaShape::Arc,
                SchematicGraphicRecordKind::GraphicArc,
            )),
            "circle" => Some((
                value,
                SchematicRuleAreaShape::Circle,
                SchematicGraphicRecordKind::GraphicCircle,
            )),
            "bezier" => Some((
                value,
                SchematicRuleAreaShape::Bezier,
                SchematicGraphicRecordKind::GraphicBezier,
            )),
            _ => None,
        }
    })
}

fn shape_operations(
    form: &Sexp,
    kind: SchematicGraphicRecordKind,
    close_rule_polyline: bool,
) -> Result<Vec<SchematicPlotOperation>, Error> {
    let style = graphic_style(form)?;
    let built = match kind {
        SchematicGraphicRecordKind::GraphicPolyline => {
            polyline_shape(form, &style, close_rule_polyline)?
        }
        SchematicGraphicRecordKind::GraphicArc => Some(arc_shape(form, &style)?),
        SchematicGraphicRecordKind::GraphicCircle => Some(circle_shape(form, &style)?),
        SchematicGraphicRecordKind::GraphicRectangle => Some(rectangle_shape(form, &style)?),
        SchematicGraphicRecordKind::GraphicBezier => bezier_shape(form, &style)?,
    };
    Ok(built.map_or_else(Vec::new, |operation| {
        split_fill_outline(operation)
            .into_iter()
            .map(Into::into)
            .collect()
    }))
}

fn polyline_shape(
    form: &Sexp,
    style: &GraphicStyle,
    close_rule_polyline: bool,
) -> Result<Option<PlotterOperation>, Error> {
    let mut points = child(form, "pts").map_or(Ok(Vec::new()), parse_points)?;
    if points.len() < 2 {
        return Ok(None);
    }
    if close_rule_polyline && points.last() != points.first() {
        points.push(points[0]);
    }
    Ok(Some(PlotterOperation::PlotPoly(PlotterPoly {
        points,
        fill: style.fill,
        width_nm: style.stroke.width_nm,
        layer: None,
        stroke_color: Some(style.stroke.color.clone()),
        fill_color: style.fill_color.clone(),
        line_style: Some(style.stroke.style),
    })))
}

fn arc_shape(form: &Sexp, style: &GraphicStyle) -> Result<PlotterOperation, Error> {
    let [start_x, start_y] = child(form, "start").map_or(Ok([0, 0]), parse_point)?;
    let [mid_x, mid_y] = child(form, "mid").map_or(Ok([0, 0]), parse_point)?;
    let [end_x, end_y] = child(form, "end").map_or(Ok([0, 0]), parse_point)?;
    Ok(PlotterOperation::ArcThreePoint(ArcThreePoint {
        start_x,
        start_y,
        mid_x,
        mid_y,
        end_x,
        end_y,
        fill: style.fill,
        width_nm: style.stroke.width_nm,
        layer: None,
        stroke_color: Some(style.stroke.color.clone()),
        fill_color: style.fill_color.clone(),
        line_style: Some(style.stroke.style),
    }))
}

fn circle_shape(form: &Sexp, style: &GraphicStyle) -> Result<PlotterOperation, Error> {
    let [cx, cy] = child(form, "center").map_or(Ok([0, 0]), parse_point)?;
    let radius = child(form, "radius").map_or(Ok(0.0), |value| number_at(value, 1))?;
    if radius < 0.0 {
        return Err(model_error("Schematic circle radius must be non-negative"));
    }
    Ok(PlotterOperation::Circle(PlotterCircle {
        cx,
        cy,
        diameter_nm: mm_to_nm(radius * 2.0)?,
        fill: style.fill,
        width_nm: style.stroke.width_nm,
        layer: None,
        role: None,
        layers: Vec::new(),
        mask_margin_nm: None,
        pad_size_x_nm: None,
        pad_size_y_nm: None,
        stroke_color: Some(style.stroke.color.clone()),
        fill_color: style.fill_color.clone(),
        line_style: Some(style.stroke.style),
    }))
}

fn rectangle_shape(form: &Sexp, style: &GraphicStyle) -> Result<PlotterOperation, Error> {
    let [x1, y1] = child(form, "start").map_or(Ok([0, 0]), parse_point)?;
    let [x2, y2] = child(form, "end").map_or(Ok([0, 0]), parse_point)?;
    let radius = child(form, "radius").map_or(Ok(0.0), |value| number_at(value, 1))?;
    if radius < 0.0 {
        return Err(model_error(
            "Schematic rectangle radius must be non-negative",
        ));
    }
    Ok(PlotterOperation::Rect(PlotterRect {
        x1,
        y1,
        x2,
        y2,
        fill: style.fill,
        width_nm: style.stroke.width_nm,
        corner_radius_nm: mm_to_nm(radius)?,
        layer: None,
        stroke_color: Some(style.stroke.color.clone()),
        fill_color: style.fill_color.clone(),
        line_style: Some(style.stroke.style),
    }))
}

fn bezier_shape(form: &Sexp, style: &GraphicStyle) -> Result<Option<PlotterOperation>, Error> {
    let points = child(form, "pts").map_or(Ok(Vec::new()), parse_points)?;
    if points.len() < 2 {
        return Ok(None);
    }
    let operation = if points.len() == 4 {
        PlotterOperation::BezierCurve(BezierCurve {
            start_x: points[0][0],
            start_y: points[0][1],
            ctrl1_x: points[1][0],
            ctrl1_y: points[1][1],
            ctrl2_x: points[2][0],
            ctrl2_y: points[2][1],
            end_x: points[3][0],
            end_y: points[3][1],
            width_nm: style.stroke.width_nm,
            tolerance_nm: 0,
            layer: None,
            stroke_color: Some(style.stroke.color.clone()),
            line_style: Some(style.stroke.style),
        })
    } else {
        PlotterOperation::PlotPoly(PlotterPoly {
            points,
            fill: style.fill,
            width_nm: style.stroke.width_nm,
            layer: None,
            stroke_color: Some(style.stroke.color.clone()),
            fill_color: style.fill_color.clone(),
            line_style: Some(style.stroke.style),
        })
    };
    Ok(Some(operation))
}

fn parse_points(form: &Sexp) -> Result<Vec<[i64; 2]>, Error> {
    let values = list(form).unwrap_or(&[]);
    let count = values
        .iter()
        .skip(1)
        .filter(|value| {
            list(value).and_then(|items| items.first()).and_then(text) == Some("xy")
                && list(value).is_some_and(|items| items.len() >= 3)
        })
        .count();
    let mut points = Vec::with_capacity(count);
    for value in values.iter().skip(1).filter(|value| {
        list(value).and_then(|items| items.first()).and_then(text) == Some("xy")
            && list(value).is_some_and(|items| items.len() >= 3)
    }) {
        points.push(parse_point(value)?);
    }
    Ok(points)
}

fn graphic_style(form: &Sexp) -> Result<GraphicStyle, Error> {
    let stroke = resolve_stroke(form, DEFAULT_GRAPHIC_WIDTH_MM, NOTES_COLOR)?;
    let fill_form = child(form, "fill");
    let fill_name = fill_form
        .and_then(|fill| child_string(fill, "type"))
        .unwrap_or_else(|| "none".to_owned());
    let fill = match fill_name.as_str() {
        "outline" => PlotterFill::FilledShape,
        "background" => PlotterFill::FilledWithBackgroundBodyColor,
        "color" => PlotterFill::FilledWithColor,
        "hatch" => PlotterFill::Hatch,
        "reverse_hatch" => PlotterFill::ReverseHatch,
        "cross_hatch" => PlotterFill::CrossHatch,
        _ => PlotterFill::NoFill,
    };
    let explicit = fill_form
        .and_then(|value| child(value, "color"))
        .map(parse_color)
        .transpose()?
        .flatten();
    let fill_color = explicit.or_else(|| match fill_name.as_str() {
        "background" => Some(BACKGROUND_COLOR.to_owned()),
        "outline" => Some(stroke.color.clone()),
        "color" | "hatch" | "reverse_hatch" | "cross_hatch" => Some(NOTES_COLOR.to_owned()),
        _ => None,
    });
    Ok(GraphicStyle {
        fill,
        stroke,
        fill_color,
    })
}

fn split_fill_outline(operation: PlotterOperation) -> Vec<PlotterOperation> {
    let fill = match &operation {
        PlotterOperation::ArcThreePoint(value) => value.fill,
        PlotterOperation::Circle(value) => value.fill,
        PlotterOperation::Rect(value) => value.fill,
        PlotterOperation::PlotPoly(value) => value.fill,
        _ => return vec![operation],
    };
    if matches!(fill, PlotterFill::NoFill | PlotterFill::FilledShape) {
        return vec![operation];
    }
    macro_rules! split {
        ($value:ident, $variant:ident) => {{
            let color = $value
                .fill_color
                .clone()
                .or_else(|| $value.stroke_color.clone());
            let mut fill_pass = $value.clone();
            fill_pass.width_nm = 0;
            fill_pass.stroke_color = color.clone();
            fill_pass.fill_color = color;
            let mut outline = $value;
            outline.fill = PlotterFill::NoFill;
            outline.fill_color = None;
            vec![
                PlotterOperation::$variant(fill_pass),
                PlotterOperation::$variant(outline),
            ]
        }};
    }
    match operation {
        PlotterOperation::ArcThreePoint(value) => split!(value, ArcThreePoint),
        PlotterOperation::Circle(value) => split!(value, Circle),
        PlotterOperation::Rect(value) => split!(value, Rect),
        PlotterOperation::PlotPoly(value) => split!(value, PlotPoly),
        _ => unreachable!(),
    }
}

fn bool_child(form: &Sexp, head: &str, default: bool) -> bool {
    child(form, head)
        .and_then(|value| scalar_at(value, 1))
        .map_or(default, |value| value == "yes")
}
