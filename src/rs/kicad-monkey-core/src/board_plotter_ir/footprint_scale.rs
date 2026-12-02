//! KiCad v11 (`20260616`) footprint affine scale lowering for board Plotter IR.
//!
//! Scales footprint-local graphics, text, and pads in pre-rotation footprint
//! coordinates so rigid board renderers (`translate(x, y) rotate(-angle)`)
//! produce isotropic stroke widths `(sx + sy) / 2`, non-uniform ellipse/arc
//! tessellations, and pad-local conjugated dimensions matching KiCad C++.

use crate::KiCadTextEffects;
use crate::pcb::PcbFootprint;
use crate::plotter_types::{
    ArcThreePoint, PlotterCircle, PlotterFill, PlotterOperation, PlotterPoly,
};

const ELLIPSE_SEGMENTS: usize = 64;
const ARC_MIN_SEGMENTS: usize = 16;
const ARC_MAX_SEGMENTS: usize = 64;

fn scale_nm(value: i64, factor: f64) -> i64 {
    ((value as f64) * factor).round() as i64
}

pub(super) fn scale_text_effects(
    effects: &KiCadTextEffects,
    footprint: &PcbFootprint,
) -> KiCadTextEffects {
    if footprint.is_unit_scale() {
        return effects.clone();
    }
    let sx = footprint.effective_scale_x().abs();
    let sy = footprint.effective_scale_y().abs();
    let lin = footprint.linear_scale().abs();
    let mut scaled = effects.clone();
    scaled.font.size_x *= sx;
    scaled.font.size_y *= sy;
    if let Some(thickness) = scaled.font.thickness {
        scaled.font.thickness = Some(thickness * lin);
    }
    scaled
}

pub(super) fn scale_graphic_operation(
    operation: PlotterOperation,
    footprint: &PcbFootprint,
) -> PlotterOperation {
    if footprint.is_unit_scale() {
        return operation;
    }
    let sx = footprint.effective_scale_x();
    let sy = footprint.effective_scale_y();
    let lin = footprint.linear_scale();
    let uniform = footprint.is_uniform_scale();
    match operation {
        PlotterOperation::ThickSegment(mut seg) => {
            seg.start_x = scale_nm(seg.start_x, sx);
            seg.start_y = scale_nm(seg.start_y, sy);
            seg.end_x = scale_nm(seg.end_x, sx);
            seg.end_y = scale_nm(seg.end_y, sy);
            seg.width_nm = scale_nm(seg.width_nm, lin).max(0);
            PlotterOperation::ThickSegment(seg)
        }
        PlotterOperation::Rect(mut rect) => {
            rect.x1 = scale_nm(rect.x1, sx);
            rect.y1 = scale_nm(rect.y1, sy);
            rect.x2 = scale_nm(rect.x2, sx);
            rect.y2 = scale_nm(rect.y2, sy);
            rect.width_nm = scale_nm(rect.width_nm, lin).max(0);
            rect.corner_radius_nm = scale_nm(rect.corner_radius_nm, lin).max(0);
            PlotterOperation::Rect(rect)
        }
        PlotterOperation::Circle(circle) => scale_circle(circle, sx, sy, lin, uniform),
        PlotterOperation::ArcThreePoint(arc) => scale_arc(arc, sx, sy, lin, uniform),
        PlotterOperation::PlotPoly(mut poly) => {
            for point in &mut poly.points {
                point[0] = scale_nm(point[0], sx);
                point[1] = scale_nm(point[1], sy);
            }
            poly.width_nm = scale_nm(poly.width_nm, lin).max(0);
            PlotterOperation::PlotPoly(poly)
        }
        PlotterOperation::BezierCurve(mut bez) => {
            bez.start_x = scale_nm(bez.start_x, sx);
            bez.start_y = scale_nm(bez.start_y, sy);
            bez.ctrl1_x = scale_nm(bez.ctrl1_x, sx);
            bez.ctrl1_y = scale_nm(bez.ctrl1_y, sy);
            bez.ctrl2_x = scale_nm(bez.ctrl2_x, sx);
            bez.ctrl2_y = scale_nm(bez.ctrl2_y, sy);
            bez.end_x = scale_nm(bez.end_x, sx);
            bez.end_y = scale_nm(bez.end_y, sy);
            bez.width_nm = scale_nm(bez.width_nm, lin).max(0);
            PlotterOperation::BezierCurve(bez)
        }
        other => other,
    }
}

fn scale_circle(
    mut circle: PlotterCircle,
    sx: f64,
    sy: f64,
    lin: f64,
    uniform: bool,
) -> PlotterOperation {
    if uniform {
        circle.cx = scale_nm(circle.cx, sx);
        circle.cy = scale_nm(circle.cy, sy);
        circle.diameter_nm = scale_nm(circle.diameter_nm, lin).max(0);
        circle.width_nm = scale_nm(circle.width_nm, lin).max(0);
        return PlotterOperation::Circle(circle);
    }
    let rx = (circle.diameter_nm as f64) * 0.5 * sx.abs();
    let ry = (circle.diameter_nm as f64) * 0.5 * sy.abs();
    let cx = (circle.cx as f64) * sx;
    let cy = (circle.cy as f64) * sy;
    let mut points = Vec::with_capacity(ELLIPSE_SEGMENTS + 1);
    for idx in 0..=ELLIPSE_SEGMENTS {
        let theta = std::f64::consts::TAU * (idx as f64) / (ELLIPSE_SEGMENTS as f64);
        let (sin, cos) = theta.sin_cos();
        points.push([
            (cx + rx * cos).round() as i64,
            (cy + ry * sin).round() as i64,
        ]);
    }
    PlotterOperation::PlotPoly(PlotterPoly {
        points,
        fill: circle.fill,
        width_nm: scale_nm(circle.width_nm, lin).max(0),
        layer: circle.layer,
        stroke_color: circle.stroke_color,
        fill_color: circle.fill_color,
        line_style: circle.line_style,
    })
}

fn scale_arc(
    mut arc: ArcThreePoint,
    sx: f64,
    sy: f64,
    lin: f64,
    uniform: bool,
) -> PlotterOperation {
    if uniform {
        arc.start_x = scale_nm(arc.start_x, sx);
        arc.start_y = scale_nm(arc.start_y, sy);
        arc.mid_x = scale_nm(arc.mid_x, sx);
        arc.mid_y = scale_nm(arc.mid_y, sy);
        arc.end_x = scale_nm(arc.end_x, sx);
        arc.end_y = scale_nm(arc.end_y, sy);
        arc.width_nm = scale_nm(arc.width_nm, lin).max(0);
        return PlotterOperation::ArcThreePoint(arc);
    }
    let Some((cx, cy, radius, start_ang, sweep)) = arc_circle_params(
        [arc.start_x as f64, arc.start_y as f64],
        [arc.mid_x as f64, arc.mid_y as f64],
        [arc.end_x as f64, arc.end_y as f64],
    ) else {
        return PlotterOperation::PlotPoly(PlotterPoly {
            points: vec![
                [scale_nm(arc.start_x, sx), scale_nm(arc.start_y, sy)],
                [scale_nm(arc.mid_x, sx), scale_nm(arc.mid_y, sy)],
                [scale_nm(arc.end_x, sx), scale_nm(arc.end_y, sy)],
            ],
            fill: PlotterFill::NoFill,
            width_nm: scale_nm(arc.width_nm, lin).max(0),
            layer: arc.layer,
            stroke_color: arc.stroke_color,
            fill_color: arc.fill_color,
            line_style: arc.line_style,
        });
    };
    let segs = ((sweep.abs() / std::f64::consts::TAU) * (ARC_MAX_SEGMENTS as f64))
        .ceil()
        .clamp(ARC_MIN_SEGMENTS as f64, ARC_MAX_SEGMENTS as f64) as usize;
    let mut points = Vec::with_capacity(segs + 1);
    for idx in 0..=segs {
        let theta = start_ang + sweep * (idx as f64) / (segs as f64);
        let (sin, cos) = theta.sin_cos();
        let px = (cx + radius * cos) * sx;
        let py = (cy + radius * sin) * sy;
        points.push([px.round() as i64, py.round() as i64]);
    }
    PlotterOperation::PlotPoly(PlotterPoly {
        points,
        fill: arc.fill,
        width_nm: scale_nm(arc.width_nm, lin).max(0),
        layer: arc.layer,
        stroke_color: arc.stroke_color,
        fill_color: arc.fill_color,
        line_style: arc.line_style,
    })
}

fn arc_circle_params(
    start: [f64; 2],
    mid: [f64; 2],
    end: [f64; 2],
) -> Option<(f64, f64, f64, f64, f64)> {
    let ax = start[0];
    let ay = start[1];
    let bx = mid[0];
    let by = mid[1];
    let cx = end[0];
    let cy = end[1];
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1e-6 {
        return None;
    }
    let a2 = ax * ax + ay * ay;
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d;
    let uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d;
    let radius = (ax - ux).hypot(ay - uy);
    if !radius.is_finite() || radius < 1e-3 {
        return None;
    }
    let a0 = (ay - uy).atan2(ax - ux);
    let am = (by - uy).atan2(bx - ux);
    let a1 = (cy - uy).atan2(cx - ux);
    let ccw_m = (am - a0).rem_euclid(std::f64::consts::TAU);
    let ccw_1 = (a1 - a0).rem_euclid(std::f64::consts::TAU);
    let sweep = if ccw_m <= ccw_1 {
        ccw_1
    } else {
        ccw_1 - std::f64::consts::TAU
    };
    Some((ux, uy, radius, a0, sweep))
}

pub(super) fn scale_pad_operation(
    operation: PlotterOperation,
    footprint: &PcbFootprint,
    rel_orient_deg: f64,
) -> PlotterOperation {
    if footprint.is_unit_scale() {
        return operation;
    }
    let sx = footprint.effective_scale_x();
    let sy = footprint.effective_scale_y();
    let lin = footprint.linear_scale();
    let (lsx, lsy) = footprint.conjugate_pad_scale(rel_orient_deg);
    match operation {
        PlotterOperation::FlashPadCircle(mut pad) => {
            pad.x = scale_nm(pad.x, sx);
            pad.y = scale_nm(pad.y, sy);
            pad.diameter_nm = scale_nm(pad.diameter_nm, lin).max(0);
            PlotterOperation::FlashPadCircle(pad)
        }
        PlotterOperation::FlashPadOval(mut pad) => {
            pad.x = scale_nm(pad.x, sx);
            pad.y = scale_nm(pad.y, sy);
            pad.size_x_nm = scale_nm(pad.size_x_nm, lsx).max(0);
            pad.size_y_nm = scale_nm(pad.size_y_nm, lsy).max(0);
            PlotterOperation::FlashPadOval(pad)
        }
        PlotterOperation::FlashPadRect(mut pad) => {
            pad.x = scale_nm(pad.x, sx);
            pad.y = scale_nm(pad.y, sy);
            pad.size_x_nm = scale_nm(pad.size_x_nm, lsx).max(0);
            pad.size_y_nm = scale_nm(pad.size_y_nm, lsy).max(0);
            PlotterOperation::FlashPadRect(pad)
        }
        PlotterOperation::FlashPadRoundRect(mut pad) => {
            pad.x = scale_nm(pad.x, sx);
            pad.y = scale_nm(pad.y, sy);
            pad.size_x_nm = scale_nm(pad.size_x_nm, lsx).max(0);
            pad.size_y_nm = scale_nm(pad.size_y_nm, lsy).max(0);
            // KiCad PAD::GetRoundRectCornerRadius keeps unscaled lib radius (clamped to half min side).
            pad.corner_radius_nm = pad
                .corner_radius_nm
                .min(pad.size_x_nm.min(pad.size_y_nm) / 2)
                .max(0);
            PlotterOperation::FlashPadRoundRect(pad)
        }
        PlotterOperation::FlashPadCustom(mut pad) => {
            pad.x = scale_nm(pad.x, sx);
            pad.y = scale_nm(pad.y, sy);
            pad.size_x_nm = scale_nm(pad.size_x_nm, lsx).max(0);
            pad.size_y_nm = scale_nm(pad.size_y_nm, lsy).max(0);
            for poly in &mut pad.polygons {
                for pt in poly {
                    pt[0] = scale_nm(pt[0], lsx);
                    pt[1] = scale_nm(pt[1], lsy);
                }
            }
            if let Some(widths) = &mut pad.polygon_widths_nm {
                for w in widths {
                    *w = scale_nm(*w, lin).max(0);
                }
            }
            PlotterOperation::FlashPadCustom(pad)
        }
        PlotterOperation::FlashPadTrapez(mut pad) => {
            pad.x = scale_nm(pad.x, sx);
            pad.y = scale_nm(pad.y, sy);
            pad.size_x_nm = scale_nm(pad.size_x_nm, lsx).max(0);
            pad.size_y_nm = scale_nm(pad.size_y_nm, lsy).max(0);
            for corner in &mut pad.corners {
                corner[0] = scale_nm(corner[0], lsx);
                corner[1] = scale_nm(corner[1], lsy);
            }
            PlotterOperation::FlashPadTrapez(pad)
        }
        PlotterOperation::Circle(mut hole) => {
            hole.cx = scale_nm(hole.cx, sx);
            hole.cy = scale_nm(hole.cy, sy);
            hole.diameter_nm = scale_nm(hole.diameter_nm, lin).max(0);
            hole.pad_size_x_nm = hole.pad_size_x_nm.map(|v| scale_nm(v, lsx).max(0));
            hole.pad_size_y_nm = hole.pad_size_y_nm.map(|v| scale_nm(v, lsy).max(0));
            PlotterOperation::Circle(hole)
        }
        PlotterOperation::ThickSegment(mut slot) => {
            let mid_x = 0.5 * (slot.start_x as f64 + slot.end_x as f64);
            let mid_y = 0.5 * (slot.start_y as f64 + slot.end_y as f64);
            let half_dx = 0.5 * (slot.end_x as f64 - slot.start_x as f64);
            let half_dy = 0.5 * (slot.end_y as f64 - slot.start_y as f64);
            let new_mid_x = mid_x * sx;
            let new_mid_y = mid_y * sy;
            let new_dx = half_dx * sx;
            let new_dy = half_dy * sy;
            slot.start_x = (new_mid_x - new_dx).round() as i64;
            slot.start_y = (new_mid_y - new_dy).round() as i64;
            slot.end_x = (new_mid_x + new_dx).round() as i64;
            slot.end_y = (new_mid_y + new_dy).round() as i64;
            slot.width_nm = scale_nm(slot.width_nm, lin).max(0);
            slot.pad_size_x_nm = slot.pad_size_x_nm.map(|v| scale_nm(v, lsx).max(0));
            slot.pad_size_y_nm = slot.pad_size_y_nm.map(|v| scale_nm(v, lsy).max(0));
            PlotterOperation::ThickSegment(slot)
        }
        other => other,
    }
}
