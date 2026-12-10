//! KiCad schematic hatch-fill polygon generation.
//!
//! Mirrors `EDA_SHAPE::UpdateHatching` (`common/eda_shape.cpp:783-903`),
//! `SCH_SHAPE::GetHatchLineWidth` / `GetHatchLineSpacing`
//! (`eeschema/sch_shape.h:72-80`), and `SHAPE_POLY_SET::GenerateHatchLines`
//! (`libs/kimath/src/geometry/shape_poly_set.cpp:4279-4390`).

use std::f64::consts::PI;

use crate::plotter_types::PlotterFill;

const CIRCLE_SEGMENTS: usize = 64;
const CORNER_SEGMENTS: usize = 8;
const HATCH_CAP_ANGLES_DEG: [f64; 5] = [-90.0, -45.0, 0.0, 45.0, 90.0];

fn ki_round(value: f64) -> i64 {
    if value >= 0.0 {
        (value + 0.5).floor() as i64
    } else {
        (value - 0.5).ceil() as i64
    }
}

pub(super) fn is_hatch_fill(fill: PlotterFill) -> bool {
    matches!(
        fill,
        PlotterFill::Hatch | PlotterFill::ReverseHatch | PlotterFill::CrossHatch
    )
}

fn hatch_slopes(fill: PlotterFill) -> &'static [f64] {
    match fill {
        PlotterFill::Hatch => &[-1.0],
        PlotterFill::ReverseHatch => &[1.0],
        PlotterFill::CrossHatch => &[1.0, -1.0],
        _ => &[],
    }
}

pub(super) fn rect_boundary_nm(
    x1: i64,
    y1: i64,
    x2: i64,
    y2: i64,
    corner_radius_nm: i64,
) -> Vec<[i64; 2]> {
    let (left, right) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
    let (top, bottom) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
    if right <= left || bottom <= top {
        return Vec::new();
    }
    let r = corner_radius_nm
        .max(0)
        .min((right - left) / 2)
        .min((bottom - top) / 2);
    if r <= 0 {
        return vec![[left, top], [right, top], [right, bottom], [left, bottom]];
    }

    let rf = r as f64;
    let corners = [
        (right - r, top + r, -PI / 2.0, 0.0),
        (right - r, bottom - r, 0.0, PI / 2.0),
        (left + r, bottom - r, PI / 2.0, PI),
        (left + r, top + r, PI, 1.5 * PI),
    ];
    let mut pts: Vec<[i64; 2]> = Vec::with_capacity(4 * (CORNER_SEGMENTS + 1));
    for (cx, cy, start_a, end_a) in corners {
        for step in 0..=CORNER_SEGMENTS {
            let a = start_a + (end_a - start_a) * (step as f64 / CORNER_SEGMENTS as f64);
            let pt = [
                ki_round(cx as f64 + rf * a.cos()),
                ki_round(cy as f64 + rf * a.sin()),
            ];
            if pts.last() != Some(&pt) {
                pts.push(pt);
            }
        }
    }
    if pts.len() > 1 && pts.last() == pts.first() {
        pts.pop();
    }
    pts
}

pub(super) fn circle_boundary_nm(cx: i64, cy: i64, diameter_nm: i64) -> Vec<[i64; 2]> {
    if diameter_nm <= 0 {
        return Vec::new();
    }
    let r = diameter_nm as f64 / 2.0;
    let mut pts: Vec<[i64; 2]> = Vec::with_capacity(CIRCLE_SEGMENTS);
    for i in 0..CIRCLE_SEGMENTS {
        let a = (2.0 * PI * i as f64) / CIRCLE_SEGMENTS as f64;
        let pt = [
            ki_round(cx as f64 + r * a.cos()),
            ki_round(cy as f64 + r * a.sin()),
        ];
        if pts.last() != Some(&pt) {
            pts.push(pt);
        }
    }
    if pts.len() > 1 && pts.last() == pts.first() {
        pts.pop();
    }
    pts
}

pub(super) fn polyline_boundary_nm(points: &[[i64; 2]]) -> Vec<[i64; 2]> {
    let mut pts = points.to_vec();
    while pts.len() > 1 && pts.last() == pts.first() {
        pts.pop();
    }
    if pts.len() >= 3 { pts } else { Vec::new() }
}

fn point_on_segment(px: i64, py: i64, ax: i64, ay: i64, bx: i64, by: i64) -> bool {
    if px < ax.min(bx) - 1 || px > ax.max(bx) + 1 {
        return false;
    }
    if py < ay.min(by) - 1 || py > ay.max(by) + 1 {
        return false;
    }
    let dx = (bx - ax) as i128;
    let dy = (by - ay) as i128;
    let seg_len_sq = dx * dx + dy * dy;
    if seg_len_sq == 0 {
        return (px - ax).abs() <= 1 && (py - ay).abs() <= 1;
    }
    let cross = ((px - ax) as i128 * dy - (py - ay) as i128 * dx).abs();
    cross.checked_mul(cross).is_some_and(|sq| sq <= seg_len_sq)
}

fn polygon_contains(ring: &[[i64; 2]], px: i64, py: i64) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let [ax, ay] = ring[i];
        let [bx, by] = ring[(i + 1) % n];
        if point_on_segment(px, py, ax, ay, bx, by) {
            return true;
        }
        if (ay > py) != (by > py) {
            let x_intersect = ax as f64 + (py - ay) as f64 * (bx - ax) as f64 / (by - ay) as f64;
            if (px as f64) < x_intersect {
                inside = !inside;
            }
        }
    }
    inside
}

fn oval_strip_polygon(p1: [i64; 2], p2: [i64; 2], line_width_nm: i64) -> Vec<[i64; 2]> {
    let dx = (p2[0] - p1[0]) as f64;
    let dy = (p2[1] - p1[1]) as f64;
    let length = dx.hypot(dy);
    if length <= 0.0 {
        return Vec::new();
    }
    let ux = dx / length;
    let uy = dy / length;
    let radius = line_width_nm as f64 / 2.0;
    let base_angle = uy.atan2(ux);

    let mut pts: Vec<[i64; 2]> = Vec::with_capacity(11);
    for deg in HATCH_CAP_ANGLES_DEG {
        let a = base_angle + deg.to_radians();
        let pt = [
            ki_round(p2[0] as f64 + radius * a.cos()),
            ki_round(p2[1] as f64 + radius * a.sin()),
        ];
        if pts.last() != Some(&pt) {
            pts.push(pt);
        }
    }
    for deg in HATCH_CAP_ANGLES_DEG {
        let a = base_angle + PI + deg.to_radians();
        let pt = [
            ki_round(p1[0] as f64 + radius * a.cos()),
            ki_round(p1[1] as f64 + radius * a.sin()),
        ];
        if pts.last() != Some(&pt) {
            pts.push(pt);
        }
    }
    if pts.len() < 3 {
        return Vec::new();
    }
    if pts.last() != pts.first() {
        pts.push(pts[0]);
    }
    pts
}

#[derive(Clone, Copy)]
struct HatchBounds {
    min_x: i64,
    max_x: i64,
    min_y: i64,
    max_y: i64,
}

fn collect_scanline_intersections(
    ring: &[[i64; 2]],
    bounds: HatchBounds,
    slope: f64,
    intercept: i64,
    intersections: &mut Vec<[i64; 2]>,
) {
    intersections.clear();
    let n = ring.len();
    for i in 0..n {
        let [x0, y0] = ring[i];
        let [x1, y1] = ring[(i + 1) % n];
        let d0 = y0 as f64 - slope * x0 as f64 - intercept as f64;
        let d1 = y1 as f64 - slope * x1 as f64 - intercept as f64;
        if d0 == 0.0 && d1 == 0.0 {
            continue;
        }
        if (d0 <= 0.0 && d1 >= 0.0) || (d0 >= 0.0 && d1 <= 0.0) {
            let denom = d0 - d1;
            if denom == 0.0 {
                continue;
            }
            let t = d0 / denom;
            let ix = ki_round(x0 as f64 + t * (x1 - x0) as f64);
            let iy = ki_round(y0 as f64 + t * (y1 - y0) as f64);
            if ix >= bounds.min_x && ix <= bounds.max_x && iy >= bounds.min_y && iy <= bounds.max_y
            {
                intersections.push([ix, iy]);
            }
        }
    }
    if intersections.len() > 2 {
        intersections.sort_by(|left, right| right[0].cmp(&left[0]).then(right[1].cmp(&left[1])));
    }
}

fn emit_slope_hatch_strips(
    ring: &[[i64; 2]],
    bounds: HatchBounds,
    slope: f64,
    spacing_nm: i64,
    line_width_nm: i64,
    intersections: &mut Vec<[i64; 2]>,
    strips: &mut Vec<Vec<[i64; 2]>>,
) {
    let (max_a, mut min_a) = if slope > 0.0 {
        (
            ki_round(bounds.max_y as f64 - slope * bounds.min_x as f64),
            ki_round(bounds.min_y as f64 - slope * bounds.max_x as f64),
        )
    } else {
        (
            ki_round(bounds.max_y as f64 - slope * bounds.max_x as f64),
            ki_round(bounds.min_y as f64 - slope * bounds.min_x as f64),
        )
    };
    min_a = (min_a / spacing_nm) * spacing_nm;

    let mut a = min_a;
    while a < max_a {
        collect_scanline_intersections(ring, bounds, slope, a, intersections);
        for pair in intersections.windows(2) {
            let p1 = pair[0];
            let p2 = pair[1];
            if p1 == p2 {
                continue;
            }
            let mid_x = (p1[0] + p2[0]) / 2;
            let mid_y = (p1[1] + p2[1]) / 2;
            if polygon_contains(ring, mid_x, mid_y) {
                let strip = oval_strip_polygon(p1, p2, line_width_nm);
                if strip.len() >= 3 {
                    strips.push(strip);
                }
            }
        }
        a = a.saturating_add(spacing_nm);
    }
}

pub(super) fn generate_hatch_polygons_nm(
    ring: &[[i64; 2]],
    fill: PlotterFill,
    effective_width_nm: i64,
) -> Vec<Vec<[i64; 2]>> {
    let slopes = hatch_slopes(fill);
    if slopes.is_empty() || ring.len() < 3 || effective_width_nm <= 0 {
        return Vec::new();
    }

    let line_width_nm = effective_width_nm / 2;
    let mut spacing_nm = line_width_nm.saturating_mul(40);
    if line_width_nm <= 0 || spacing_nm <= 0 {
        return Vec::new();
    }

    let mut bounds = HatchBounds {
        min_x: ring[0][0],
        max_x: ring[0][0],
        min_y: ring[0][1],
        max_y: ring[0][1],
    };
    for &[x, y] in ring.iter().skip(1) {
        bounds.min_x = bounds.min_x.min(x);
        bounds.max_x = bounds.max_x.max(x);
        bounds.min_y = bounds.min_y.min(y);
        bounds.max_y = bounds.max_y.max(y);
    }
    let major_axis = (bounds.max_x - bounds.min_x).max(bounds.max_y - bounds.min_y);
    if major_axis <= 0 {
        return Vec::new();
    }
    if major_axis / spacing_nm > 100 {
        spacing_nm = major_axis / 100;
    }
    if spacing_nm <= 0 {
        return Vec::new();
    }

    let mut strips = Vec::new();
    let mut intersections: Vec<[i64; 2]> = Vec::new();
    for &slope in slopes {
        emit_slope_hatch_strips(
            ring,
            bounds,
            slope,
            spacing_nm,
            line_width_nm,
            &mut intersections,
            &mut strips,
        );
    }
    strips
}
