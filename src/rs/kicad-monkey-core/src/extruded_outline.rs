//! KiCad v11 procedural extruded 3D body outline derivation (`GetExtrusionOutline`).
//!
//! Mirrors KiCad's `3d-viewer/3d_rendering/3d_placeholder_utils.cpp`:
//! - `auto` priority: `CrtYd -> Fab -> SilkS -> pad_bbox`
//! - Explicit layer selection with automatic front/back flip for bottom footprints
//! - Closed shapes (`Rect`, `Circle`, `Poly`, `Ellipse`) + chained open shapes (`0.02 mm`
//!   chaining epsilon) with stroked ribbon fallback when chaining does not close
//! - `ApplyExtrusionTransform`: `rotate.z -> scale.x/y -> offset.x/y`
//! - Z span `[standoff, height]` and default material colors (`EXTRUDED_3D_BODY::GetDefaultColor`)

use crate::ellipse_math::sample_ellipse_points_mm;
use crate::pcb::{
    PcbExtrudedLayer, PcbExtrudedModel, PcbFootprint, PcbGraphic, PcbGraphicKind, PcbPad,
};

const CHAIN_EPSILON_MM: f64 = 0.02;

/// Footprint-local KiCad mm (`+Y` down) polygon contours for a KiCad v11 extruded body.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtrudedLocalContours {
    /// Closed polygon rings in footprint-local KiCad mm (`+Y` down).
    pub polygons: Vec<Vec<[f64; 2]>>,
    /// True when the outline came from `F.CrtYd` / `B.CrtYd` (eligible for `-0.005 mm` inset).
    pub is_courtyard: bool,
}

/// Return `[standoff_mm, height_mm]` matching KiCad `exporter_step.cpp`.
#[must_use]
pub fn extruded_z_span_mm(model: &PcbExtrudedModel) -> [f64; 2] {
    let gap = model.body_pcb_gap_mm.unwrap_or(0.0);
    let overall = model.overall_height_mm.unwrap_or(0.0);
    let sz = if model.scale[2].is_finite() && model.scale[2] != 0.0 {
        model.scale[2]
    } else {
        1.0
    };
    let standoff = gap + model.offset[2];
    let thickness = ((overall - gap) * sz).max(0.0);
    [standoff, standoff + thickness]
}

/// Return `[r, g, b, a]` in `[0.0, 1.0]` matching KiCad `EXTRUDED_3D_BODY::GetDefaultColor`.
#[must_use]
pub fn extruded_color_rgba(model: &PcbExtrudedModel) -> [f64; 4] {
    if let Some(c) = model.color {
        return [
            c[0].clamp(0.0, 1.0),
            c[1].clamp(0.0, 1.0),
            c[2].clamp(0.0, 1.0),
            c[3].clamp(0.0, 1.0),
        ];
    }
    match model
        .material
        .as_deref()
        .unwrap_or("plastic")
        .to_ascii_lowercase()
        .as_str()
    {
        "matte" => [0.4, 0.4, 0.4, 1.0],
        "metal" => [0.7, 0.7, 0.7, 1.0],
        "copper" => [0.72, 0.45, 0.2, 1.0],
        _ => [0.2, 0.2, 0.2, 1.0],
    }
}

/// Return `("#rrggbb", alpha)` for a KiCad v11 extruded body.
#[must_use]
pub fn extruded_color_hex(model: &PcbExtrudedModel) -> (String, f64) {
    let [r, g, b, a] = extruded_color_rgba(model);
    let to_u8 = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    (
        format!("#{:02x}{:02x}{:02x}", to_u8(r), to_u8(g), to_u8(b)),
        a,
    )
}

/// Extract raw footprint-local (`+Y` down, mm) contours matching KiCad `GetExtrusionOutline`.
#[must_use]
pub fn extract_extruded_local_contours(
    fp: &PcbFootprint,
    graphics: &[&PcbGraphic],
    pads: &[&PcbPad],
    model: &PcbExtrudedModel,
) -> ExtrudedLocalContours {
    let is_back = fp
        .layer
        .as_deref()
        .is_some_and(|layer| layer.starts_with("B."));

    match &model.layer {
        PcbExtrudedLayer::PadBbox => ExtrudedLocalContours {
            polygons: build_pad_bbox_local_mm(graphics, pads),
            is_courtyard: false,
        },
        PcbExtrudedLayer::Auto => {
            let order = if is_back {
                ["B.CrtYd", "B.Fab", "B.SilkS"]
            } else {
                ["F.CrtYd", "F.Fab", "F.SilkS"]
            };
            for target in order {
                let polys = extract_layer_polygons_local_mm(graphics, target);
                if !polys.is_empty() {
                    return ExtrudedLocalContours {
                        polygons: polys,
                        is_courtyard: target.ends_with(".CrtYd"),
                    };
                }
            }
            ExtrudedLocalContours {
                polygons: build_pad_bbox_local_mm(graphics, pads),
                is_courtyard: false,
            }
        }
        PcbExtrudedLayer::Named(raw) => {
            let mut target = canonical_layer_name(raw).to_owned();
            if (is_back && matches!(target.as_str(), "F.CrtYd" | "F.Fab" | "F.SilkS"))
                || (!is_back && matches!(target.as_str(), "B.CrtYd" | "B.Fab" | "B.SilkS"))
            {
                target = flip_fb_layer(&target);
            }
            let polys = extract_layer_polygons_local_mm(graphics, &target);
            ExtrudedLocalContours {
                is_courtyard: target.ends_with(".CrtYd"),
                polygons: polys,
            }
        }
    }
}

/// Transform a footprint-local KiCad mm point (`+Y` down) to board KiCad mm (`+Y` down),
/// applying KiCad's `ApplyExtrusionTransform` (`rotate.z -> scale.x/y -> offset.x/y`).
#[must_use]
pub fn transform_local_to_board_mm(
    lx: f64,
    ly: f64,
    fp: &PcbFootprint,
    model: &PcbExtrudedModel,
) -> [f64; 2] {
    let fp_x = fp.at_x.unwrap_or(0.0);
    let fp_y = fp.at_y.unwrap_or(0.0);
    let fp_angle = fp.angle.unwrap_or(0.0);
    let (s_fp, c_fp) = fp_angle.to_radians().sin_cos();
    let mut dx = lx * c_fp + ly * s_fp;
    let mut dy = -lx * s_fp + ly * c_fp;

    if model.rotate[2] != 0.0 {
        let (s_rz, c_rz) = model.rotate[2].to_radians().sin_cos();
        let rx = dx * c_rz + dy * s_rz;
        let ry = -dx * s_rz + dy * c_rz;
        dx = rx;
        dy = ry;
    }

    let sx = if model.scale[0] == 0.0 {
        1.0
    } else {
        model.scale[0]
    };
    let sy = if model.scale[1] == 0.0 {
        1.0
    } else {
        model.scale[1]
    };
    dx *= sx;
    dy *= sy;

    [fp_x + dx + model.offset[0], fp_y + dy + model.offset[1]]
}

/// Transform a footprint-local KiCad mm point (`+Y` down) into top-normalized footprint
/// definition space (`+Y` up, mm) with `ApplyExtrusionTransform` baked in (R-42).
#[must_use]
pub fn transform_local_for_definition_up_mm(
    lx: f64,
    ly: f64,
    bottom: bool,
    model: &PcbExtrudedModel,
) -> [f64; 2] {
    // Un-flip bottom footprint local coordinates to library top-frame (+Y down -> +Y up).
    let mut ux = lx;
    let mut uy = if bottom { ly } else { -ly };

    if model.rotate[2] != 0.0 {
        let rz = if bottom {
            -model.rotate[2]
        } else {
            model.rotate[2]
        };
        let (s, c) = rz.to_radians().sin_cos();
        let rx = ux * c - uy * s;
        let ry = ux * s + uy * c;
        ux = rx;
        uy = ry;
    }

    let sx = if model.scale[0] == 0.0 {
        1.0
    } else {
        model.scale[0]
    };
    let sy = if model.scale[1] == 0.0 {
        1.0
    } else {
        model.scale[1]
    };
    ux *= sx;
    uy *= sy;

    let oy = if bottom {
        model.offset[1]
    } else {
        -model.offset[1]
    };
    [ux + model.offset[0], uy + oy]
}

fn canonical_layer_name(name: &str) -> &str {
    match name.trim() {
        "F.Silkscreen" => "F.SilkS",
        "B.Silkscreen" => "B.SilkS",
        other => other,
    }
}

fn flip_fb_layer(name: &str) -> String {
    if let Some(tail) = name.strip_prefix("F.") {
        format!("B.{tail}")
    } else if let Some(tail) = name.strip_prefix("B.") {
        format!("F.{tail}")
    } else {
        name.to_owned()
    }
}

fn layer_matches(graphic: &PcbGraphic, target: &str) -> bool {
    graphic
        .layer
        .as_deref()
        .is_some_and(|l| canonical_layer_name(l) == target)
}

fn extract_layer_polygons_local_mm(graphics: &[&PcbGraphic], target: &str) -> Vec<Vec<[f64; 2]>> {
    let mut closed: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut open: Vec<(Vec<[f64; 2]>, f64)> = Vec::new();

    for g in graphics {
        if !layer_matches(g, target) {
            continue;
        }
        collect_graphic_shape(g, &mut closed, &mut open);
    }

    if !open.is_empty() {
        let segs: Vec<Vec<[f64; 2]>> = open.iter().map(|(pts, _)| pts.clone()).collect();
        let chained = chain_open_polylines(segs);
        if !chained.is_empty() {
            closed.extend(chained);
        } else if !target.ends_with(".CrtYd") {
            for (pts, width) in open {
                closed.extend(stroke_polyline_ribbons(&pts, width.max(0.05) * 0.5));
            }
        }
    }

    closed
}

fn collect_graphic_shape(
    g: &PcbGraphic,
    closed: &mut Vec<Vec<[f64; 2]>>,
    open: &mut Vec<(Vec<[f64; 2]>, f64)>,
) {
    let width = g.stroke_width.unwrap_or(0.1).max(0.01);
    match g.kind {
        PcbGraphicKind::Rect => {
            if let (Some(s), Some(e)) = (g.start, g.end)
                && (e.x - s.x).abs() > 1e-9
                && (e.y - s.y).abs() > 1e-9
            {
                closed.push(vec![[s.x, s.y], [e.x, s.y], [e.x, e.y], [s.x, e.y]]);
            }
        }
        PcbGraphicKind::Circle => {
            if let (Some(c), Some(e)) = (g.center, g.end) {
                let r = (e.x - c.x).hypot(e.y - c.y);
                if r > 1e-6 {
                    let ring = (0..48)
                        .map(|i| {
                            let a = std::f64::consts::TAU * (i as f64) / 48.0;
                            [c.x + r * a.cos(), c.y + r * a.sin()]
                        })
                        .collect();
                    closed.push(ring);
                }
            }
        }
        PcbGraphicKind::Poly => {
            let pts: Vec<[f64; 2]> = g.points.iter().map(|p| [p.x, p.y]).collect();
            if pts.len() >= 3 {
                closed.push(pts);
            }
        }
        PcbGraphicKind::Ellipse => {
            if let (Some(c), Some(maj), Some(min)) = (g.center, g.major_radius, g.minor_radius) {
                let pts = sample_ellipse_points_mm(
                    c.x,
                    c.y,
                    maj,
                    min,
                    g.rotation_angle.unwrap_or(0.0),
                    None,
                    None,
                    0.005,
                    32,
                );
                if pts.len() >= 3 {
                    closed.push(pts);
                }
            }
        }
        PcbGraphicKind::Line => {
            if let (Some(s), Some(e)) = (g.start, g.end) {
                open.push((vec![[s.x, s.y], [e.x, e.y]], width));
            }
        }
        PcbGraphicKind::Arc => {
            if let (Some(s), Some(m), Some(e)) = (g.start, g.mid, g.end) {
                open.push((
                    sample_three_point_arc_mm(s.x, s.y, m.x, m.y, e.x, e.y),
                    width,
                ));
            }
        }
        PcbGraphicKind::Curve => {
            let pts: Vec<[f64; 2]> = g.points.iter().map(|p| [p.x, p.y]).collect();
            if pts.len() >= 2 {
                open.push((sample_bezier_mm(&pts), width));
            }
        }
        PcbGraphicKind::EllipseArc => {
            if let (Some(c), Some(maj), Some(min)) = (g.center, g.major_radius, g.minor_radius) {
                let pts = sample_ellipse_points_mm(
                    c.x,
                    c.y,
                    maj,
                    min,
                    g.rotation_angle.unwrap_or(0.0),
                    g.start_angle,
                    g.end_angle,
                    0.005,
                    32,
                );
                if pts.len() >= 2 {
                    open.push((pts, width));
                }
            }
        }
        PcbGraphicKind::Text | PcbGraphicKind::TextBox => {}
    }
}

fn sample_three_point_arc_mm(
    sx: f64,
    sy: f64,
    mx: f64,
    my: f64,
    ex: f64,
    ey: f64,
) -> Vec<[f64; 2]> {
    let d = 2.0 * (sx * (my - ey) + mx * (ey - sy) + ex * (sy - my));
    if d.abs() < 1e-12 {
        return vec![[sx, sy], [mx, my], [ex, ey]];
    }
    let s2 = sx * sx + sy * sy;
    let m2 = mx * mx + my * my;
    let e2 = ex * ex + ey * ey;
    let cx = (s2 * (my - ey) + m2 * (ey - sy) + e2 * (sy - my)) / d;
    let cy = (s2 * (ex - mx) + m2 * (sx - ex) + e2 * (mx - sx)) / d;
    let r = (sx - cx).hypot(sy - cy);
    if r < 1e-9 {
        return vec![[sx, sy], [ex, ey]];
    }
    let norm = |mut ang: f64| {
        while ang < 0.0 {
            ang += std::f64::consts::TAU;
        }
        while ang >= std::f64::consts::TAU {
            ang -= std::f64::consts::TAU;
        }
        ang
    };
    let a0 = (sy - cy).atan2(sx - cx);
    let am = (my - cy).atan2(mx - cx);
    let a1 = (ey - cy).atan2(ex - cx);
    let ccw_m = norm(am - a0);
    let ccw_1 = norm(a1 - a0);
    let sweep = if ccw_m <= ccw_1 {
        ccw_1
    } else {
        -(std::f64::consts::TAU - ccw_1)
    };
    let steps = ((sweep.abs() / (std::f64::consts::PI / 16.0)).ceil() as usize).clamp(4, 24);
    let mut out = Vec::with_capacity(steps + 1);
    out.push([sx, sy]);
    for i in 1..steps {
        let a = a0 + sweep * (i as f64) / (steps as f64);
        out.push([cx + r * a.cos(), cy + r * a.sin()]);
    }
    out.push([ex, ey]);
    out
}

fn sample_bezier_mm(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if pts.len() != 4 {
        return pts.to_vec();
    }
    let (p0, p1, p2, p3) = (pts[0], pts[1], pts[2], pts[3]);
    let steps = 24usize;
    let mut out = Vec::with_capacity(steps + 1);
    out.push(p0);
    for i in 1..steps {
        let t = (i as f64) / (steps as f64);
        let mt = 1.0 - t;
        let b0 = mt * mt * mt;
        let b1 = 3.0 * mt * mt * t;
        let b2 = 3.0 * mt * t * t;
        let b3 = t * t * t;
        out.push([
            b0 * p0[0] + b1 * p1[0] + b2 * p2[0] + b3 * p3[0],
            b0 * p0[1] + b1 * p1[1] + b2 * p2[1] + b3 * p3[1],
        ]);
    }
    out.push(p3);
    out
}

fn dist2d(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn find_next_chain_segment(end_pt: [f64; 2], remaining: &[Vec<[f64; 2]>]) -> Option<(usize, bool)> {
    let mut best: Option<(usize, bool, f64)> = None;
    for (idx, cand) in remaining.iter().enumerate() {
        let d_start = dist2d(cand[0], end_pt);
        if d_start <= CHAIN_EPSILON_MM && best.is_none_or(|b| d_start < b.2) {
            best = Some((idx, false, d_start));
        }
        let d_end = dist2d(*cand.last().expect("non-empty segment"), end_pt);
        if d_end <= CHAIN_EPSILON_MM && best.is_none_or(|b| d_end < b.2) {
            best = Some((idx, true, d_end));
        }
    }
    best.map(|(idx, rev, _)| (idx, rev))
}

fn chain_open_polylines(segments: Vec<Vec<[f64; 2]>>) -> Vec<Vec<[f64; 2]>> {
    let mut remaining: Vec<Vec<[f64; 2]>> = segments.into_iter().filter(|s| s.len() >= 2).collect();
    let mut polys = Vec::new();
    while !remaining.is_empty() {
        let mut chain = remaining.remove(0);
        while let Some((idx, rev)) = {
            let closed =
                chain.len() >= 3 && dist2d(chain[0], *chain.last().unwrap()) <= CHAIN_EPSILON_MM;
            if closed {
                None
            } else {
                find_next_chain_segment(*chain.last().unwrap(), &remaining)
            }
        } {
            let mut nxt = remaining.remove(idx);
            if rev {
                nxt.reverse();
            }
            chain.extend(nxt.into_iter().skip(1));
        }
        if chain.len() >= 3 && dist2d(chain[0], *chain.last().unwrap()) <= CHAIN_EPSILON_MM {
            if dist2d(chain[0], *chain.last().unwrap()) < 1e-9 {
                chain.pop();
            }
            if chain.len() >= 3 {
                polys.push(chain);
            }
        }
    }
    polys
}

fn stroke_polyline_ribbons(pts: &[[f64; 2]], half_width: f64) -> Vec<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len < 1e-9 {
            continue;
        }
        let nx = -dy / len * half_width;
        let ny = dx / len * half_width;
        out.push(vec![
            [a[0] + nx, a[1] + ny],
            [b[0] + nx, b[1] + ny],
            [b[0] - nx, b[1] - ny],
            [a[0] - nx, a[1] - ny],
        ]);
    }
    out
}

fn extend_bounds(bounds: &mut Option<[f64; 4]>, x0: f64, y0: f64, x1: f64, y1: f64) {
    *bounds = Some(match *bounds {
        Some([bx0, by0, bx1, by1]) => [bx0.min(x0), by0.min(y0), bx1.max(x1), by1.max(y1)],
        None => [x0, y0, x1, y1],
    });
}

fn build_pad_bbox_local_mm(graphics: &[&PcbGraphic], pads: &[&PcbPad]) -> Vec<Vec<[f64; 2]>> {
    let mut bounds: Option<[f64; 4]> = None;

    for pad in pads {
        let px = pad.at_x;
        let py = pad.at_y;
        let hx = pad.size_x.abs() * 0.5;
        let hy = pad.size_y.abs() * 0.5;
        extend_bounds(&mut bounds, px - hx, py - hy, px + hx, py + hy);
    }

    if bounds.is_none() {
        for layer in ["F.Fab", "B.Fab", "F.CrtYd", "B.CrtYd", "F.SilkS", "B.SilkS"] {
            for poly in extract_layer_polygons_local_mm(graphics, layer) {
                for [x, y] in poly {
                    extend_bounds(&mut bounds, x, y, x, y);
                }
            }
        }
    }

    let Some([x0, y0, x1, y1]) = bounds else {
        return Vec::new();
    };
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]]
}
