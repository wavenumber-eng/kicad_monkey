//! Schematic table projection using the canonical text-box renderer and
//! `SCH_TABLE::DrawBorders` (`eeschema/sch_table.cpp:492-612`).

use super::annotation_render::{ki_round_i64, parse_at, render_text_box_with_options};
use super::*;
use crate::plotter_text_cache::PlotterTextCacheSession;

const NOTES_COLOR: &str = "#0000C2FF";

fn checked_add(a: i64, b: i64) -> Result<i64, Error> {
    let sum = a
        .checked_add(b)
        .ok_or_else(|| model_error("Schematic table coordinate overflow"))?;
    ensure_javascript_safe_integer(sum)?;
    Ok(sum)
}

struct CellGeometry {
    x1: i64,
    y1: i64,
    x2: i64,
    y2: i64,
    angle: f64,
    col_span: i64,
    row_span: i64,
}

fn parse_cell_geometry(cell: &Sexp) -> Result<CellGeometry, Error> {
    let at = parse_at(cell)?;
    let [size_x, size_y] = child(cell, "size").map_or(Ok([0, 0]), parse_point)?;
    let x2 = checked_add(at.x, size_x)?;
    let y2 = checked_add(at.y, size_y)?;
    let (col_span, row_span) = child(cell, "span")
        .map(|span_form| {
            (
                integer_at(span_form, 1).unwrap_or(1),
                integer_at(span_form, 2).unwrap_or(1),
            )
        })
        .unwrap_or((1, 1));
    Ok(CellGeometry {
        x1: at.x,
        y1: at.y,
        x2,
        y2,
        angle: at.angle,
        col_span,
        row_span,
    })
}

fn cell_corners_in_sequence(
    cell: &CellGeometry,
    draw_angle_deg: f64,
) -> Result<[[i64; 2]; 4], Error> {
    let left = cell.x1.min(cell.x2);
    let right = cell.x1.max(cell.x2);
    let top = cell.y1.min(cell.y2);
    let bottom = cell.y1.max(cell.y2);

    let norm = draw_angle_deg.rem_euclid(360.0);
    if norm.abs() < 1e-6 || (norm - 360.0).abs() < 1e-6 {
        return Ok([[left, top], [right, top], [right, bottom], [left, bottom]]);
    }
    if (norm - 90.0).abs() < 1e-6 {
        return Ok([[left, bottom], [left, top], [right, top], [right, bottom]]);
    }
    if (norm - 180.0).abs() < 1e-6 {
        return Ok([[right, bottom], [left, bottom], [left, top], [right, top]]);
    }
    if (norm - 270.0).abs() < 1e-6 {
        return Ok([[right, top], [right, bottom], [left, bottom], [left, top]]);
    }

    let cx = (left as f64 + right as f64) / 2.0;
    let cy = (top as f64 + bottom as f64) / 2.0;
    let rad = norm.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let raw = [[left, top], [right, top], [right, bottom], [left, bottom]];
    let mut out = [[0i64; 2]; 4];
    for (idx, [px, py]) in raw.into_iter().enumerate() {
        let dx = px as f64 - cx;
        let dy = py as f64 - cy;
        let rx = cx + dx * cos_a + dy * sin_a;
        let ry = cy + dy * cos_a - dx * sin_a;
        out[idx] = [ki_round_i64(rx)?, ki_round_i64(ry)?];
    }
    Ok(out)
}

fn table_bool_child(form: Option<&Sexp>, head: &str, default: bool) -> bool {
    form.and_then(|parent| child(parent, head))
        .and_then(|value| scalar_at(value, 1))
        .map_or(default, |value| value == "yes")
}

fn resolve_table_stroke(parent: Option<&Sexp>) -> Result<(Stroke, f64), Error> {
    let raw_width = parent
        .and_then(|p| child(p, "stroke"))
        .and_then(|s| child(s, "width"))
        .map_or(Ok(0.0), |v| number_at(v, 1))?;
    let mut stroke = match parent {
        Some(p) => resolve_stroke(p, DEFAULT_WIRE_WIDTH_MM, NOTES_COLOR)?,
        None => Stroke {
            width_nm: mm_to_nm(DEFAULT_WIRE_WIDTH_MM)?.max(MIN_PLOT_PEN_WIDTH_NM),
            style: PlotterLineStyle::Solid,
            color: NOTES_COLOR.to_owned(),
        },
    };
    if stroke.width_nm < MIN_PLOT_PEN_WIDTH_NM {
        stroke.width_nm = MIN_PLOT_PEN_WIDTH_NM;
    }
    if stroke.style == PlotterLineStyle::Default {
        stroke.style = PlotterLineStyle::Solid;
    }
    Ok((stroke, raw_width))
}

fn border_segment_op(pt1: [i64; 2], pt2: [i64; 2], stroke: &Stroke) -> SchematicPlotOperation {
    PlotterOperation::PlotPoly(PlotterPoly {
        points: vec![pt1, pt2],
        fill: PlotterFill::NoFill,
        width_nm: stroke.width_nm,
        layer: None,
        stroke_color: Some(stroke.color.clone()),
        fill_color: None,
        line_style: Some(stroke.style),
    })
    .into()
}

fn append_table_borders(
    form: &Sexp,
    geometries: &[CellGeometry],
    operations: &mut Vec<SchematicPlotOperation>,
) -> Result<(), Error> {
    let col_count = child(form, "column_count")
        .and_then(|value| integer_at(value, 1))
        .unwrap_or(0);
    if geometries.is_empty() || col_count <= 0 {
        return Ok(());
    }
    let col_count = col_count as usize;
    let row_count = geometries.len() / col_count;
    if row_count == 0 {
        return Ok(());
    }

    let border_form = child(form, "border");
    let sep_form = child(form, "separators");
    let stroke_external = table_bool_child(border_form, "external", true);
    let stroke_header = table_bool_child(border_form, "header", true);
    let stroke_rows = table_bool_child(sep_form, "rows", true);
    let stroke_cols = table_bool_child(sep_form, "cols", true);
    let (border_stroke, border_raw_width) = resolve_table_stroke(border_form)?;
    let (sep_stroke, _) = resolve_table_stroke(sep_form)?;

    let draw_angle = geometries[0].angle;
    let cell_at = |row: usize, col: usize| &geometries[row * col_count + col];

    // 1. Column separators (sch_table.cpp:506-530)
    for col in 0..col_count.saturating_sub(1) {
        for row in 0..row_count {
            let stroke = if row == 0 && stroke_header {
                &border_stroke
            } else if stroke_cols {
                &sep_stroke
            } else {
                continue;
            };
            let cell = cell_at(row, col);
            if cell.col_span <= 0 || col + (cell.col_span as usize) >= col_count {
                continue;
            }
            let corners = cell_corners_in_sequence(cell, draw_angle)?;
            operations.push(border_segment_op(corners[1], corners[2], stroke));
        }
    }

    // 2. Row separators (sch_table.cpp:532-556)
    for row in 0..row_count.saturating_sub(1) {
        let stroke = if row == 0 && stroke_header {
            &border_stroke
        } else if stroke_rows {
            &sep_stroke
        } else {
            continue;
        };
        for col in 0..col_count {
            let cell = cell_at(row, col);
            if cell.row_span <= 0 || row + (cell.row_span as usize) >= row_count {
                continue;
            }
            let corners = cell_corners_in_sequence(cell, draw_angle)?;
            operations.push(border_segment_op(corners[2], corners[3], stroke));
        }
    }

    // 3. External border (sch_table.cpp:558-564)
    if stroke_external && border_raw_width >= 0.0 {
        let top_left = cell_corners_in_sequence(cell_at(0, 0), draw_angle)?;
        let bottom_left = cell_corners_in_sequence(cell_at(row_count - 1, 0), draw_angle)?;
        let top_right = cell_corners_in_sequence(cell_at(0, col_count - 1), draw_angle)?;
        let bot_right =
            cell_corners_in_sequence(cell_at(row_count - 1, col_count - 1), draw_angle)?;
        operations.push(border_segment_op(top_left[0], top_right[1], &border_stroke));
        operations.push(border_segment_op(
            top_right[1],
            bot_right[2],
            &border_stroke,
        ));
        operations.push(border_segment_op(
            bot_right[2],
            bottom_left[3],
            &border_stroke,
        ));
        operations.push(border_segment_op(
            bottom_left[3],
            top_left[0],
            &border_stroke,
        ));
    }
    Ok(())
}

pub(super) fn append_table_records(
    source: &str,
    spans: &GraphicSpans,
    variables: &BTreeMap<String, String>,
    metrics: Option<&PlotterTextCacheSession<'_>>,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in &spans.tables {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, span)?;
            let cell_values = child(&form, "cells").and_then(list).unwrap_or(&[]);
            let cells: Vec<&Sexp> = cell_values
                .iter()
                .skip(1)
                .filter(|value| {
                    list(value).and_then(|values| values.first()).and_then(text)
                        == Some("table_cell")
                })
                .collect();
            let mut geometries = Vec::with_capacity(cells.len());
            let mut operations = Vec::new();
            let mut rendered_cells = 0usize;
            for cell in cells {
                let geom = parse_cell_geometry(cell)?;
                let visible = geom.col_span >= 1 && geom.row_span >= 1;
                geometries.push(geom);
                if !visible {
                    continue;
                }
                let rendered = render_text_box_with_options(cell, variables, metrics, true)?;
                operations.extend(rendered.operations);
                rendered_cells += 1;
            }
            append_table_borders(&form, &geometries, &mut operations)?;
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            records.push(SchematicPlotRecord::Table(SchematicTableRecord {
                uuid,
                cell_count: rendered_cells,
                operations,
            }));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, span));
    }
    Ok(())
}
