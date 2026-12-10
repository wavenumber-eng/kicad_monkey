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
    )?;
    append_ellipse_family(source, &spans.ellipses, false, budget, records)?;
    append_ellipse_family(source, &spans.ellipse_arcs, true, budget, records)
}

fn append_ellipse_family(
    source: &str,
    spans: &[FormSpan],
    is_arc: bool,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in spans {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, span)?;
            let style = graphic_style(&form)?;
            let built = ellipse_shapes(&form, &style, is_arc)?;
            let mut operations = Vec::with_capacity(built.len());
            for operation in built {
                operations.extend(split_fill_outline(operation).into_iter().map(Into::into));
            }
            if operations.is_empty() {
                return Ok(());
            }
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            records.push(SchematicPlotRecord::Graphic(SchematicGraphicRecord {
                uuid,
                kind: SchematicGraphicRecordKind::GraphicPolyline,
                operations,
            }));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, span));
    }
    Ok(())
}

fn ellipse_shapes(
    form: &Sexp,
    style: &GraphicStyle,
    is_arc: bool,
) -> Result<Vec<PlotterOperation>, Error> {
    let center =
        child(form, "center").ok_or_else(|| model_error("Schematic ellipse requires center"))?;
    let cx = number_at(center, 1)?;
    let cy = number_at(center, 2)?;
    let major_r = child(form, "major_radius")
        .map(|v| number_at(v, 1))
        .transpose()?
        .unwrap_or(0.0);
    let minor_r = child(form, "minor_radius")
        .map(|v| number_at(v, 1))
        .transpose()?
        .unwrap_or(0.0);
    let rot_deg = child(form, "rotation_angle")
        .map(|v| number_at(v, 1))
        .transpose()?
        .unwrap_or(0.0);
    let (start_deg, end_deg) = if is_arc {
        (
            Some(
                child(form, "start_angle")
                    .map(|v| number_at(v, 1))
                    .transpose()?
                    .unwrap_or(0.0),
            ),
            Some(
                child(form, "end_angle")
                    .map(|v| number_at(v, 1))
                    .transpose()?
                    .unwrap_or(90.0),
            ),
        )
    } else {
        (None, None)
    };
    let pts_mm = crate::ellipse_math::sample_ellipse_points_mm(
        cx, cy, major_r, minor_r, rot_deg, start_deg, end_deg, 0.01, 48,
    );
    if pts_mm.len() < 2 {
        return Ok(Vec::new());
    }
    let (start_shape, end_shape) = crate::line_ending::parse_line_endings_from_form(form);
    let (fill, fill_color) = if is_arc && super::hatch::is_hatch_fill(style.fill) {
        (PlotterFill::NoFill, None)
    } else {
        (style.fill, style.fill_color.clone())
    };
    crate::ellipse_math::ellipse_points_to_plotter_ops(
        &pts_mm,
        is_arc,
        start_shape.as_ref(),
        end_shape.as_ref(),
        &crate::ellipse_math::EllipsePolyStyle {
            fill,
            width_nm: style.stroke.width_nm,
            layer: None,
            stroke_color: Some(style.stroke.color.clone()),
            fill_color,
            line_style: Some(style.stroke.style),
        },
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
    version: i64,
    spans: &GraphicSpans,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in &spans.images {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, span)?;
            let [x, y] = child(&form, "at").map_or(Ok([0, 0]), parse_point)?;
            let raw_scale = child(&form, "scale").map_or(Ok(1.0), |value| number_at(value, 1))?;
            if !raw_scale.is_finite() || raw_scale <= 0.0 {
                return Err(model_error(
                    "Schematic image scale must be finite and positive",
                ));
            }
            let rotate = child(&form, "rotate").map_or(Ok(0.0), |value| number_at(value, 1))?;
            if !rotate.is_finite() {
                return Err(model_error("Schematic image rotate must be finite"));
            }
            let raw_opacity =
                child(&form, "opacity").map_or(Ok(1.0), |value| number_at(value, 1))?;
            if !raw_opacity.is_finite() {
                return Err(model_error("Schematic image opacity must be finite"));
            }
            let opacity = raw_opacity.clamp(0.0, 1.0);
            let data_values = child(&form, "data").and_then(list).unwrap_or(&[]);
            let encoded = data_values
                .iter()
                .skip(1)
                .filter_map(text)
                .map(str::trim)
                .collect::<String>();
            let decoded = image_decode::decode_base64(&encoded)?;
            let metadata = image_decode::image_metadata(&decoded)?;
            let scale = image_decode::migrated_schematic_scale(raw_scale, version, &metadata);
            let ppi = Some(metadata.effective_ppi());
            let width_nm = image_decode::extent_nm(metadata.width, scale, ppi)?;
            let height_nm = image_decode::extent_nm(metadata.height, scale, ppi)?;
            if width_nm < 0 || height_nm < 0 {
                return Err(model_error("Schematic image extents must be non-negative"));
            }
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            let image_format = metadata.format.as_str().to_owned();
            let rotate_deg = (rotate.abs() > 1e-9).then_some(rotate);
            let opacity_opt = (opacity < 1.0 - 1e-9).then_some(opacity);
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
                    rotate_deg,
                    opacity: opacity_opt,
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
    let built: Vec<PlotterOperation> = match kind {
        SchematicGraphicRecordKind::GraphicPolyline => {
            polyline_shapes(form, &style, close_rule_polyline)?
        }
        SchematicGraphicRecordKind::GraphicArc => arc_shapes(form, &style)?,
        SchematicGraphicRecordKind::GraphicCircle => vec![circle_shape(form, &style)?],
        SchematicGraphicRecordKind::GraphicRectangle => vec![rectangle_shape(form, &style)?],
        SchematicGraphicRecordKind::GraphicBezier => bezier_shapes(form, &style)?,
    };
    let mut out = Vec::with_capacity(built.len());
    for operation in built {
        out.extend(split_fill_outline(operation).into_iter().map(Into::into));
    }
    Ok(out)
}

fn polyline_shapes(
    form: &Sexp,
    style: &GraphicStyle,
    close_rule_polyline: bool,
) -> Result<Vec<PlotterOperation>, Error> {
    let mut points = child(form, "pts").map_or(Ok(Vec::new()), parse_points)?;
    if points.len() < 2 {
        return Ok(Vec::new());
    }
    points = crate::ellipse_math::normalize_filled_polyline_points(
        points,
        style.fill != PlotterFill::NoFill,
    );
    if close_rule_polyline && points.last() != points.first() {
        points.push(points[0]);
    }
    let (start_shape, end_shape) = crate::line_ending::parse_line_endings_from_form(form);
    let raw_mm: Vec<[f64; 2]> = points
        .iter()
        .map(|[x, y]| [*x as f64 / 1_000_000.0, *y as f64 / 1_000_000.0])
        .collect();
    if crate::line_ending::has_active_endings(start_shape.as_ref(), end_shape.as_ref())
        && let Some((st, et)) = crate::line_ending::polyline_tangents(&raw_mm)
    {
        let lw_mm = style.stroke.width_nm as f64 / 1_000_000.0;
        let mut ops = Vec::new();
        if let Some(short) = crate::line_ending::shorten_polyline_mm(
            &raw_mm,
            start_shape.as_ref(),
            end_shape.as_ref(),
            lw_mm,
        ) && short.len() >= 2
        {
            let short_nm = short
                .into_iter()
                .map(|[x, y]| Ok([mm_to_nm(x)?, mm_to_nm(y)?]))
                .collect::<Result<Vec<_>, Error>>()?;
            ops.push(PlotterOperation::PlotPoly(PlotterPoly {
                points: short_nm,
                fill: style.fill,
                width_nm: style.stroke.width_nm,
                layer: None,
                stroke_color: Some(style.stroke.color.clone()),
                fill_color: style.fill_color.clone(),
                line_style: Some(style.stroke.style),
            }));
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            raw_mm[0],
            st,
            start_shape.as_ref(),
            lw_mm,
            None,
            Some(style.stroke.color.clone()),
        ) {
            ops.push(op);
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            raw_mm[raw_mm.len() - 1],
            et,
            end_shape.as_ref(),
            lw_mm,
            None,
            Some(style.stroke.color.clone()),
        ) {
            ops.push(op);
        }
        return Ok(ops);
    }
    Ok(vec![PlotterOperation::PlotPoly(PlotterPoly {
        points,
        fill: style.fill,
        width_nm: style.stroke.width_nm,
        layer: None,
        stroke_color: Some(style.stroke.color.clone()),
        fill_color: style.fill_color.clone(),
        line_style: Some(style.stroke.style),
    })])
}

fn arc_shapes(form: &Sexp, style: &GraphicStyle) -> Result<Vec<PlotterOperation>, Error> {
    let [start_x, start_y] = child(form, "start").map_or(Ok([0, 0]), parse_point)?;
    let [mid_x, mid_y] = child(form, "mid").map_or(Ok([0, 0]), parse_point)?;
    let [end_x, end_y] = child(form, "end").map_or(Ok([0, 0]), parse_point)?;
    let (start_shape, end_shape) = crate::line_ending::parse_line_endings_from_form(form);
    if crate::line_ending::has_active_endings(start_shape.as_ref(), end_shape.as_ref()) {
        let s_mm = [start_x as f64 / 1_000_000.0, start_y as f64 / 1_000_000.0];
        let m_mm = [mid_x as f64 / 1_000_000.0, mid_y as f64 / 1_000_000.0];
        let e_mm = [end_x as f64 / 1_000_000.0, end_y as f64 / 1_000_000.0];
        let lw_mm = style.stroke.width_nm as f64 / 1_000_000.0;
        let (short, st, et) = crate::line_ending::arc_tangents_and_shortened(
            s_mm,
            m_mm,
            e_mm,
            start_shape.as_ref(),
            end_shape.as_ref(),
            lw_mm,
        );
        let mut ops = Vec::new();
        if let Some((sh_s, sh_m, sh_e)) = short {
            ops.push(PlotterOperation::ArcThreePoint(ArcThreePoint {
                start_x: mm_to_nm(sh_s[0])?,
                start_y: mm_to_nm(sh_s[1])?,
                mid_x: mm_to_nm(sh_m[0])?,
                mid_y: mm_to_nm(sh_m[1])?,
                end_x: mm_to_nm(sh_e[0])?,
                end_y: mm_to_nm(sh_e[1])?,
                fill: style.fill,
                width_nm: style.stroke.width_nm,
                layer: None,
                stroke_color: Some(style.stroke.color.clone()),
                fill_color: style.fill_color.clone(),
                line_style: Some(style.stroke.style),
            }));
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            s_mm,
            st,
            start_shape.as_ref(),
            lw_mm,
            None,
            Some(style.stroke.color.clone()),
        ) {
            ops.push(op);
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            e_mm,
            et,
            end_shape.as_ref(),
            lw_mm,
            None,
            Some(style.stroke.color.clone()),
        ) {
            ops.push(op);
        }
        return Ok(ops);
    }
    Ok(vec![PlotterOperation::ArcThreePoint(ArcThreePoint {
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
    })])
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

fn schematic_bezier_op(pts: [[i64; 2]; 4], style: &GraphicStyle) -> PlotterOperation {
    PlotterOperation::BezierCurve(BezierCurve {
        start_x: pts[0][0],
        start_y: pts[0][1],
        ctrl1_x: pts[1][0],
        ctrl1_y: pts[1][1],
        ctrl2_x: pts[2][0],
        ctrl2_y: pts[2][1],
        end_x: pts[3][0],
        end_y: pts[3][1],
        width_nm: style.stroke.width_nm,
        tolerance_nm: 0,
        layer: None,
        stroke_color: Some(style.stroke.color.clone()),
        line_style: Some(style.stroke.style),
    })
}

fn bezier_shapes(form: &Sexp, style: &GraphicStyle) -> Result<Vec<PlotterOperation>, Error> {
    let points = child(form, "pts").map_or(Ok(Vec::new()), parse_points)?;
    if points.len() < 2 {
        return Ok(Vec::new());
    }
    let (start_shape, end_shape) = crate::line_ending::parse_line_endings_from_form(form);
    if points.len() == 4
        && crate::line_ending::has_active_endings(start_shape.as_ref(), end_shape.as_ref())
    {
        let nm_to_mm = |p: [i64; 2]| [p[0] as f64 / 1_000_000.0, p[1] as f64 / 1_000_000.0];
        let raw_mm = [
            nm_to_mm(points[0]),
            nm_to_mm(points[1]),
            nm_to_mm(points[2]),
            nm_to_mm(points[3]),
        ];
        let lw_mm = style.stroke.width_nm as f64 / 1_000_000.0;
        let (short, st, et) = crate::line_ending::bezier_tangents_and_shortened(
            raw_mm,
            start_shape.as_ref(),
            end_shape.as_ref(),
            lw_mm,
        );
        let mut ops = Vec::new();
        if let Some(sub) = short {
            let sub_nm = [
                [mm_to_nm(sub[0][0])?, mm_to_nm(sub[0][1])?],
                [mm_to_nm(sub[1][0])?, mm_to_nm(sub[1][1])?],
                [mm_to_nm(sub[2][0])?, mm_to_nm(sub[2][1])?],
                [mm_to_nm(sub[3][0])?, mm_to_nm(sub[3][1])?],
            ];
            ops.push(schematic_bezier_op(sub_nm, style));
        }
        for (pt, ang, ending) in [
            (raw_mm[0], st, start_shape.as_ref()),
            (raw_mm[3], et, end_shape.as_ref()),
        ] {
            if let Some(op) = crate::line_ending::ending_plot_poly_op(
                pt,
                ang,
                ending,
                lw_mm,
                None,
                Some(style.stroke.color.clone()),
            ) {
                ops.push(op);
            }
        }
        return Ok(ops);
    }
    let operation = if points.len() == 4 {
        schematic_bezier_op([points[0], points[1], points[2], points[3]], style)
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
    Ok(vec![operation])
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

fn split_hatch_outline(operation: PlotterOperation, fill: PlotterFill) -> Vec<PlotterOperation> {
    let (ring, effective_width_nm, hatch_color, outline_op) = match operation {
        PlotterOperation::Rect(mut value) => {
            let ring = super::hatch::rect_boundary_nm(
                value.x1,
                value.y1,
                value.x2,
                value.y2,
                value.corner_radius_nm,
            );
            let width = value.width_nm;
            let color = value
                .fill_color
                .take()
                .unwrap_or_else(|| NOTES_COLOR.to_owned());
            value.fill = PlotterFill::NoFill;
            (ring, width, color, PlotterOperation::Rect(value))
        }
        PlotterOperation::Circle(mut value) => {
            let ring = super::hatch::circle_boundary_nm(value.cx, value.cy, value.diameter_nm);
            let width = value.width_nm;
            let color = value
                .fill_color
                .take()
                .unwrap_or_else(|| NOTES_COLOR.to_owned());
            value.fill = PlotterFill::NoFill;
            (ring, width, color, PlotterOperation::Circle(value))
        }
        PlotterOperation::PlotPoly(mut value) => {
            let ring = super::hatch::polyline_boundary_nm(&value.points);
            let width = value.width_nm;
            let color = value
                .fill_color
                .take()
                .unwrap_or_else(|| NOTES_COLOR.to_owned());
            value.fill = PlotterFill::NoFill;
            (ring, width, color, PlotterOperation::PlotPoly(value))
        }
        PlotterOperation::ArcThreePoint(mut value) => {
            let width = value.width_nm;
            let color = value
                .fill_color
                .take()
                .unwrap_or_else(|| NOTES_COLOR.to_owned());
            value.fill = PlotterFill::NoFill;
            (
                Vec::new(),
                width,
                color,
                PlotterOperation::ArcThreePoint(value),
            )
        }
        _ => unreachable!(),
    };
    let strips = super::hatch::generate_hatch_polygons_nm(&ring, fill, effective_width_nm);
    let mut ops = Vec::with_capacity(strips.len() + 1);
    for strip in strips {
        ops.push(PlotterOperation::PlotPoly(PlotterPoly {
            points: strip,
            fill: PlotterFill::FilledShape,
            width_nm: 0,
            layer: None,
            stroke_color: Some(hatch_color.clone()),
            fill_color: Some(hatch_color.clone()),
            line_style: Some(PlotterLineStyle::Solid),
        }));
    }
    ops.push(outline_op);
    ops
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
    if super::hatch::is_hatch_fill(fill) {
        return split_hatch_outline(operation, fill);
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
