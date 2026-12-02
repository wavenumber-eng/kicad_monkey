//! Pad lowering: analytic shapes, per-layer padstacks, custom primitives, mask, and paste.

use crate::geom::{
    AreaKind, AreaShape, ChamferCorners, CoordNm, FabArea, FabLand, FabLayerItems, FabStroke,
    LandKind, LandRole, Placement2D, Ring2D, StrokeKind, StrokePath, circle_from_3pts, mm_to_nm,
    pt_up,
};
use crate::layer_map::LayerMap;
use geo::{Coord, LineString, Polygon as GeoPolygon};
use kicad_monkey_core::pcb::{
    PcbFootprint, PcbPad, PcbPadCustomPrimitive, PcbPadPolygonPoint, PcbPadPrimitiveGeometry,
    PcbResolvedPadCopperLayer, resolve_pad_copper_layer,
};
use std::collections::HashMap;

/// Board-level and footprint-level mask/paste clearance context for lowering pads.
#[derive(Clone, Copy, Debug)]
pub struct PadMarginContext {
    pub board_mask_mm: f64,
    pub board_paste_mm: f64,
    pub board_paste_ratio: f64,
}

/// Emit copper lands, solder mask openings, and solder paste openings for one pad.
#[allow(
    clippy::too_many_arguments,
    reason = "pad lowering shares board margin context, flash facts, owner metadata, and layer buckets"
)]
pub fn emit_pad(
    fp: &PcbFootprint,
    pad: &PcbPad,
    comp_id: &str,
    flashed_cu: Option<&[String]>,
    suppressed_npth: bool,
    net: Option<&str>,
    margins: PadMarginContext,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let kind_lc = pad.kind.to_ascii_lowercase();
    let role = match kind_lc.as_str() {
        "smd" | "non_component" => LandRole::SmdPad,
        "np_thru_hole" => LandRole::NonPlatedPad,
        _ => LandRole::PlatedPad,
    };
    let cu_layers = resolve_pad_cu_layers(pad, &kind_lc, flashed_cu, suppressed_npth, layer_map);
    emit_pad_copper(fp, pad, comp_id, role, &cu_layers, net, layer_map, buckets);
    emit_pad_mask(fp, pad, comp_id, role, margins, buckets);
    emit_pad_paste(fp, pad, comp_id, role, margins, buckets);
}

fn resolve_pad_cu_layers(
    pad: &PcbPad,
    kind_lc: &str,
    flashed_cu: Option<&[String]>,
    suppressed_npth: bool,
    layer_map: &LayerMap,
) -> Vec<String> {
    if kind_lc == "np_thru_hole" {
        if suppressed_npth || pad.npth_hole_covers_copper() {
            return Vec::new();
        }
        return layer_map
            .expand_layers(&pad.layers)
            .into_iter()
            .filter(|l| l.ends_with(".Cu"))
            .collect();
    }
    if let Some(layers) = flashed_cu {
        return layers
            .iter()
            .filter(|l| l.ends_with(".Cu"))
            .cloned()
            .collect();
    }
    layer_map
        .expand_layers(&pad.layers)
        .into_iter()
        .filter(|l| l.ends_with(".Cu"))
        .collect()
}

#[allow(
    clippy::too_many_arguments,
    reason = "pad copper lowering shares board context, footprint owner, and layer buckets"
)]
fn emit_pad_copper(
    fp: &PcbFootprint,
    pad: &PcbPad,
    comp_id: &str,
    role: LandRole,
    cu_layers: &[String],
    net: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    if cu_layers.is_empty() {
        return;
    }
    let pin = non_empty(&pad.number);
    if pad.padstack.is_none() {
        if let Some((shape, placement)) = build_pad_shape(fp, pad, 0, None, None) {
            for klayer in cu_layers {
                let Some(fab_key) = layer_map.fab_key(klayer) else {
                    continue;
                };
                buckets
                    .entry(fab_key.to_owned())
                    .or_default()
                    .lands
                    .push(FabLand {
                        kind: LandKind::PadLand,
                        role,
                        shape: shape.clone(),
                        placement,
                        net: net.map(str::to_owned),
                        component: Some(comp_id.to_owned()),
                        pin: pin.clone(),
                        source: pad.uuid.clone(),
                    });
            }
        }
        if !pad.custom_primitives.is_empty() {
            let fab_keys: Vec<String> = cu_layers
                .iter()
                .filter_map(|kl| layer_map.fab_key(kl).map(str::to_owned))
                .collect();
            emit_custom_primitives(
                fp,
                pad,
                &pad.custom_primitives,
                &fab_keys,
                comp_id,
                net,
                0,
                buckets,
            );
        }
        return;
    }

    for klayer in cu_layers {
        let Some(fab_key) = layer_map.fab_key(klayer) else {
            continue;
        };
        let resolved = resolve_pad_copper_layer(pad, klayer).ok();
        if let Some((shape, placement)) = build_pad_shape(fp, pad, 0, None, resolved.as_ref()) {
            buckets
                .entry(fab_key.to_owned())
                .or_default()
                .lands
                .push(FabLand {
                    kind: LandKind::PadLand,
                    role,
                    shape,
                    placement,
                    net: net.map(str::to_owned),
                    component: Some(comp_id.to_owned()),
                    pin: pin.clone(),
                    source: pad.uuid.clone(),
                });
        }
        let prims = resolved
            .as_ref()
            .map_or(pad.custom_primitives.as_slice(), |r| r.custom_primitives);
        if !prims.is_empty() {
            emit_custom_primitives(
                fp,
                pad,
                prims,
                &[fab_key.to_owned()],
                comp_id,
                net,
                0,
                buckets,
            );
        }
    }
}

fn emit_pad_mask(
    fp: &PcbFootprint,
    pad: &PcbPad,
    comp_id: &str,
    role: LandRole,
    margins: PadMarginContext,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let has_f = pad.layers.iter().any(|l| l == "F.Mask" || l == "*.Mask");
    let has_b = pad.layers.iter().any(|l| l == "B.Mask" || l == "*.Mask");
    if !has_f && !has_b {
        return;
    }
    let eff_mm = pad
        .solder_mask_margin
        .or(fp.solder_mask_margin)
        .unwrap_or(margins.board_mask_mm);
    let margin_nm = mm_to_nm(eff_mm);
    let pin = non_empty(&pad.number);

    for (enabled, mkey, cu_side) in [
        (has_f, "TOPSOLDER", "F.Cu"),
        (has_b, "BOTTOMSOLDER", "B.Cu"),
    ] {
        if !enabled {
            continue;
        }
        let resolved = pad
            .padstack
            .as_ref()
            .and_then(|_| resolve_pad_copper_layer(pad, cu_side).ok());
        if let Some((shape, placement)) =
            build_pad_shape(fp, pad, margin_nm, None, resolved.as_ref())
        {
            buckets
                .entry(mkey.to_owned())
                .or_default()
                .lands
                .push(FabLand {
                    kind: LandKind::MaskLand,
                    role,
                    shape,
                    placement,
                    net: None,
                    component: Some(comp_id.to_owned()),
                    pin: pin.clone(),
                    source: pad.uuid.clone(),
                });
        }
        let prims = resolved
            .as_ref()
            .map_or(pad.custom_primitives.as_slice(), |r| r.custom_primitives);
        if !prims.is_empty() {
            emit_custom_primitives(
                fp,
                pad,
                prims,
                &[mkey.to_owned()],
                comp_id,
                None,
                margin_nm,
                buckets,
            );
        }
    }
}

fn emit_pad_paste(
    fp: &PcbFootprint,
    pad: &PcbPad,
    comp_id: &str,
    role: LandRole,
    margins: PadMarginContext,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let has_f = pad.layers.iter().any(|l| l == "F.Paste" || l == "*.Paste");
    let has_b = pad.layers.iter().any(|l| l == "B.Paste" || l == "*.Paste");
    if !has_f && !has_b {
        return;
    }
    let eff_mm = pad
        .solder_paste_margin
        .or(fp.solder_paste_margin)
        .unwrap_or(margins.board_paste_mm);
    let eff_ratio = pad
        .solder_paste_margin_ratio
        .or(fp.solder_paste_margin_ratio)
        .unwrap_or(margins.board_paste_ratio);
    let margin_nm = mm_to_nm(eff_mm);
    let pin = non_empty(&pad.number);

    for (enabled, pkey, cu_side) in [(has_f, "TOPPASTE", "F.Cu"), (has_b, "BOTTOMPASTE", "B.Cu")] {
        if !enabled {
            continue;
        }
        let resolved = pad
            .padstack
            .as_ref()
            .and_then(|_| resolve_pad_copper_layer(pad, cu_side).ok());
        if let Some((shape, placement)) =
            build_pad_shape(fp, pad, margin_nm, Some(eff_ratio), resolved.as_ref())
        {
            buckets
                .entry(pkey.to_owned())
                .or_default()
                .lands
                .push(FabLand {
                    kind: LandKind::PasteLand,
                    role,
                    shape,
                    placement,
                    net: None,
                    component: Some(comp_id.to_owned()),
                    pin: pin.clone(),
                    source: pad.uuid.clone(),
                });
        }
        let prims = resolved
            .as_ref()
            .map_or(pad.custom_primitives.as_slice(), |r| r.custom_primitives);
        if !prims.is_empty() {
            emit_custom_primitives(
                fp,
                pad,
                prims,
                &[pkey.to_owned()],
                comp_id,
                None,
                margin_nm,
                buckets,
            );
        }
    }
}

/// Build local analytic pad shape and board-space rigid placement (`+Y` up, whole nm).
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "analytic pad-shape builder keeps all KiCad pad shape variants in one auditable dispatch"
)]
pub fn build_pad_shape(
    fp: &PcbFootprint,
    pad: &PcbPad,
    margin_nm: i64,
    ratio: Option<f64>,
    resolved: Option<&PcbResolvedPadCopperLayer<'_>>,
) -> Option<(AreaShape, Placement2D)> {
    let (shape_name, mut sx_mm, mut sy_mm, mut ox_mm, mut oy_mm) = match resolved {
        Some(r) => (
            r.shape.to_ascii_lowercase(),
            r.size.x,
            r.size.y,
            r.offset.x,
            r.offset.y,
        ),
        None => (
            pad.shape.to_ascii_lowercase(),
            pad.size_x,
            pad.size_y,
            pad.offset.x,
            pad.offset.y,
        ),
    };
    let lib_min_mm = sx_mm.min(sy_mm);
    if !fp.is_unit_scale() {
        let rel_orient = pad.angle - fp.angle.unwrap_or(0.0);
        let (lsx, lsy) = fp.conjugate_pad_scale(rel_orient);
        let lin = fp.linear_scale();
        if shape_name == "circle" {
            sx_mm *= lin;
            sy_mm *= lin;
        } else {
            sx_mm *= lsx;
            sy_mm *= lsy;
        }
        ox_mm *= lsx;
        oy_mm *= lsy;
    }
    if let Some(r) = ratio
        && r != 0.0
    {
        sx_mm *= 1.0 + 2.0 * r;
        sy_mm *= 1.0 + 2.0 * r;
    }
    let w_nm = (mm_to_nm(sx_mm) + 2 * margin_nm).max(0);
    let h_nm = (mm_to_nm(sy_mm) + 2 * margin_nm).max(0);
    if w_nm <= 0 || h_nm <= 0 {
        return None;
    }

    let (mut px_mm, mut py_mm) = fp.map_local_mm(pad.at_x, pad.at_y);
    let pad_angle = pad.angle;
    if ox_mm != 0.0 || oy_mm != 0.0 {
        let (s, c) = pad_angle.to_radians().sin_cos();
        px_mm += ox_mm * c + oy_mm * s;
        py_mm += -ox_mm * s + oy_mm * c;
    }
    let center = pt_up(px_mm, py_mm);
    let placement = Placement2D::new(center.x, center.y, pad_angle);

    let result = match shape_name.as_str() {
        "circle" => (
            AreaShape::Disk {
                radius: w_nm.max(h_nm) / 2,
            },
            placement,
        ),
        "oval" => {
            if w_nm >= h_nm {
                (
                    AreaShape::Capsule {
                        length: w_nm,
                        width: h_nm,
                    },
                    placement,
                )
            } else {
                (
                    AreaShape::Capsule {
                        length: h_nm,
                        width: w_nm,
                    },
                    Placement2D::new(center.x, center.y, pad_angle + 90.0),
                )
            }
        }
        "roundrect" => {
            let rratio = resolved
                .map_or(pad.roundrect_rratio.unwrap_or(0.25), |r| r.roundrect_rratio)
                .clamp(0.0, 0.5);
            let radius = if !fp.is_unit_scale() {
                let base_r = ((mm_to_nm(lib_min_mm) as f64) * rratio).round() as i64;
                (base_r + margin_nm).clamp(0, w_nm.min(h_nm) / 2)
            } else {
                ((w_nm.min(h_nm) as f64) * rratio).round() as i64
            };
            if radius <= 0 {
                (
                    AreaShape::Rect {
                        width: w_nm,
                        height: h_nm,
                    },
                    placement,
                )
            } else {
                (
                    AreaShape::RoundedRect {
                        width: w_nm,
                        height: h_nm,
                        radius,
                    },
                    placement,
                )
            }
        }
        "chamfered_rect" => build_chamfered_rect(pad, resolved, w_nm, h_nm, placement),
        "trapezoid" => {
            let (dx, dy) = match resolved {
                Some(r) => (mm_to_nm(r.rect_delta.x), mm_to_nm(r.rect_delta.y)),
                None => (
                    mm_to_nm(pad.rect_delta_x.unwrap_or(0.0)),
                    mm_to_nm(pad.rect_delta_y.unwrap_or(0.0)),
                ),
            };
            (
                AreaShape::Trapezoid {
                    width: w_nm,
                    height: h_nm,
                    delta_x: dx,
                    delta_y: dy,
                },
                placement,
            )
        }
        "custom" => {
            let anchor = resolved.map_or_else(
                || {
                    pad.custom_options
                        .as_ref()
                        .and_then(|o| o.anchor.as_deref())
                        .unwrap_or("rect")
                },
                |r| r.anchor,
            );
            if anchor.eq_ignore_ascii_case("circle") {
                (
                    AreaShape::Disk {
                        radius: w_nm.max(h_nm) / 2,
                    },
                    placement,
                )
            } else {
                (
                    AreaShape::Rect {
                        width: w_nm,
                        height: h_nm,
                    },
                    placement,
                )
            }
        }
        _ => (
            AreaShape::Rect {
                width: w_nm,
                height: h_nm,
            },
            placement,
        ),
    };
    Some(result)
}

fn build_chamfered_rect(
    pad: &PcbPad,
    resolved: Option<&PcbResolvedPadCopperLayer<'_>>,
    w_nm: i64,
    h_nm: i64,
    placement: Placement2D,
) -> (AreaShape, Placement2D) {
    let cratio = resolved
        .map_or(pad.chamfer_ratio.unwrap_or(0.25), |r| r.chamfer_ratio)
        .clamp(0.0, 0.5);
    let chamfer = ((w_nm.min(h_nm) as f64) * cratio).round() as i64;
    let raw_corners = resolved.map_or(pad.chamfer_corners.as_slice(), |r| r.chamfer_corners);
    let mut corners = ChamferCorners::default();
    for c in raw_corners {
        match c.as_str() {
            "top_left" => corners.upper_left = true,
            "top_right" => corners.upper_right = true,
            "bottom_left" => corners.lower_left = true,
            "bottom_right" => corners.lower_right = true,
            _ => {}
        }
    }
    if chamfer > 0 && corners.any() {
        (
            AreaShape::ChamferedRect {
                width: w_nm,
                height: h_nm,
                chamfer,
                corners,
            },
            placement,
        )
    } else {
        (
            AreaShape::Rect {
                width: w_nm,
                height: h_nm,
            },
            placement,
        )
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "custom pad primitive fan-out lowers shapes once across target layers"
)]
fn emit_custom_primitives(
    fp: &PcbFootprint,
    pad: &PcbPad,
    primitives: &[PcbPadCustomPrimitive],
    fab_keys: &[String],
    comp_id: &str,
    net: Option<&str>,
    margin_nm: i64,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    if primitives.is_empty() || fab_keys.is_empty() {
        return;
    }
    let (px_mm, py_mm) = fp.map_local_mm(pad.at_x, pad.at_y);
    let (lsx, lsy) = fp.conjugate_pad_scale(pad.angle - fp.angle.unwrap_or(0.0));
    let pad_center = pt_up(px_mm, py_mm);
    let (s_rot, c_rot) = pad.angle.to_radians().sin_cos();
    let to_board = |lx_mm: f64, ly_mm: f64| -> CoordNm {
        let ux = lx_mm * lsx * 1_000_000.0;
        let uy = -ly_mm * lsy * 1_000_000.0;
        CoordNm::new(
            pad_center.x + (ux * c_rot - uy * s_rot).round() as i64,
            pad_center.y + (ux * s_rot + uy * c_rot).round() as i64,
        )
    };

    let mut built_areas: Vec<(AreaShape, Placement2D)> = Vec::new();
    let mut built_strokes: Vec<(StrokePath, i64)> = Vec::new();

    for prim in primitives {
        lower_one_custom_primitive(
            prim,
            margin_nm,
            &to_board,
            &mut built_areas,
            &mut built_strokes,
        );
    }

    for fk in fab_keys {
        let is_non_cu = matches!(
            fk.as_str(),
            "TOPSOLDER" | "BOTTOMSOLDER" | "TOPPASTE" | "BOTTOMPASTE"
        );
        let net_val = if is_non_cu {
            None
        } else {
            net.map(str::to_owned)
        };
        let area_kind = if is_non_cu {
            AreaKind::Region
        } else {
            AreaKind::PolygonCopper
        };
        let entry = buckets.entry(fk.clone()).or_default();
        for (shape, placement) in &built_areas {
            entry.areas.push(FabArea {
                kind: area_kind,
                shape: shape.clone(),
                placement: *placement,
                net: net_val.clone(),
                component: Some(comp_id.to_owned()),
                source: pad.uuid.clone(),
            });
        }
        for (path, width) in &built_strokes {
            entry.push_stroke_or_dot(FabStroke {
                kind: StrokeKind::Route,
                path: path.clone(),
                width: *width,
                net: net_val.clone(),
                component: Some(comp_id.to_owned()),
                source: pad.uuid.clone(),
            });
        }
    }
}

fn lower_one_custom_primitive(
    prim: &PcbPadCustomPrimitive,
    margin_nm: i64,
    to_board: &impl Fn(f64, f64) -> CoordNm,
    built_areas: &mut Vec<(AreaShape, Placement2D)>,
    built_strokes: &mut Vec<(StrokePath, i64)>,
) {
    let w_nm = mm_to_nm(prim.width.unwrap_or(0.0)).max(0);
    let filled = !matches!(
        prim.fill.as_deref().map(str::to_ascii_lowercase).as_deref(),
        Some("no" | "none" | "false")
    );
    match prim.geometry.as_ref() {
        Some(PcbPadPrimitiveGeometry::Polygon { points }) => {
            let pts = flatten_pad_polygon(points, to_board);
            if pts.len() < 3 {
                return;
            }
            if filled {
                let expand = (w_nm as f64) * 0.5 + (margin_nm as f64);
                let expanded = if expand.abs() > 1.0 {
                    offset_polygon_mitre(&pts, expand)
                } else {
                    pts
                };
                if let Some(ring) = Ring2D::from_points_oriented(&expanded, true) {
                    built_areas.push((
                        AreaShape::Region {
                            outer: ring,
                            holes: Vec::new(),
                        },
                        Placement2D::identity(),
                    ));
                }
            } else {
                let sw = (w_nm + 2 * margin_nm).max(1);
                for idx in 0..pts.len() {
                    built_strokes.push((
                        StrokePath::Line {
                            start: pts[idx],
                            end: pts[(idx + 1) % pts.len()],
                        },
                        sw,
                    ));
                }
            }
        }
        Some(PcbPadPrimitiveGeometry::Line { start, end }) => {
            let sw = (w_nm + 2 * margin_nm).max(1);
            built_strokes.push((
                StrokePath::Line {
                    start: to_board(start.x, start.y),
                    end: to_board(end.x, end.y),
                },
                sw,
            ));
        }
        Some(PcbPadPrimitiveGeometry::Arc { start, mid, end }) => {
            let sw = (w_nm + 2 * margin_nm).max(1);
            let p0 = to_board(start.x, start.y);
            let pm = to_board(mid.x, mid.y);
            let p1 = to_board(end.x, end.y);
            built_strokes.push((swept_arc_path(p0, pm, p1), sw));
        }
        Some(PcbPadPrimitiveGeometry::Circle { center, end }) => {
            let c = to_board(center.x, center.y);
            let e = to_board(end.x, end.y);
            let r_nm = ((e.x - c.x) as f64).hypot((e.y - c.y) as f64).round() as i64;
            let r_eff = (r_nm + margin_nm + w_nm / 2).max(1);
            built_areas.push((
                AreaShape::Disk { radius: r_eff },
                Placement2D::translate(c.x, c.y),
            ));
        }
        Some(PcbPadPrimitiveGeometry::Rect { start, end, .. }) => {
            let corners = [
                to_board(start.x, start.y),
                to_board(end.x, start.y),
                to_board(end.x, end.y),
                to_board(start.x, end.y),
            ];
            let expand = (w_nm as f64) * 0.5 + (margin_nm as f64);
            let expanded = if expand.abs() > 1.0 {
                offset_polygon_mitre(&corners, expand)
            } else {
                corners.to_vec()
            };
            if let Some(ring) = Ring2D::from_points_oriented(&expanded, true) {
                built_areas.push((
                    AreaShape::Region {
                        outer: ring,
                        holes: Vec::new(),
                    },
                    Placement2D::identity(),
                ));
            }
        }
        _ => {}
    }
}

fn flatten_pad_polygon(
    points: &[PcbPadPolygonPoint],
    to_board: &impl Fn(f64, f64) -> CoordNm,
) -> Vec<CoordNm> {
    let mut out = Vec::with_capacity(points.len());
    for item in points {
        match item {
            PcbPadPolygonPoint::Xy(pt) => out.push(to_board(pt.x, pt.y)),
            PcbPadPolygonPoint::Arc { start, mid, end } => {
                let p0 = to_board(start.x, start.y);
                let pm = to_board(mid.x, mid.y);
                let p1 = to_board(end.x, end.y);
                out.push(p0);
                if let Some(((cx, cy), _, ccw)) = circle_from_3pts(
                    (p0.x as f64, p0.y as f64),
                    (pm.x as f64, pm.y as f64),
                    (p1.x as f64, p1.y as f64),
                ) {
                    crate::geom::append_arc_interior_points(
                        &mut out,
                        p0,
                        p1,
                        CoordNm::new(cx.round() as i64, cy.round() as i64),
                        ccw,
                        24,
                    );
                }
                out.push(p1);
            }
        }
    }
    out
}

/// Simple outward mitre polygon offset for convex/simple custom pad polygons.
fn offset_polygon_mitre(pts: &[CoordNm], offset: f64) -> Vec<CoordNm> {
    let Some(ring) = Ring2D::from_points_oriented(pts, true) else {
        return pts.to_vec();
    };
    let n = ring.points.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let p_prev = ring.points[(i + n - 1) % n];
        let p_cur = ring.points[i];
        let p_next = ring.points[(i + 1) % n];
        let e1 = ((p_cur.x - p_prev.x) as f64, (p_cur.y - p_prev.y) as f64);
        let e2 = ((p_next.x - p_cur.x) as f64, (p_next.y - p_cur.y) as f64);
        let l1 = e1.0.hypot(e1.1);
        let l2 = e2.0.hypot(e2.1);
        if l1 < 1e-6 || l2 < 1e-6 {
            out.push(p_cur);
            continue;
        }
        // Outward normal for CCW ring is (dy, -dx) / len
        let n1 = (e1.1 / l1, -e1.0 / l1);
        let n2 = (e2.1 / l2, -e2.0 / l2);
        let bx = n1.0 + n2.0;
        let by = n1.1 + n2.1;
        let denom = n1.0 * bx + n1.1 * by;
        if denom.abs() < 0.25 {
            // Sharp spike fallback: clamp mitre
            let blen = bx.hypot(by).max(1e-6);
            out.push(CoordNm::new(
                p_cur.x + (offset * bx / blen).round() as i64,
                p_cur.y + (offset * by / blen).round() as i64,
            ));
        } else {
            let scale = offset / denom;
            out.push(CoordNm::new(
                p_cur.x + (bx * scale).round() as i64,
                p_cur.y + (by * scale).round() as i64,
            ));
        }
    }
    let _poly_check: GeoPolygon<f64> = GeoPolygon::new(
        LineString::from(
            out.iter()
                .map(|p| Coord {
                    x: p.x as f64,
                    y: p.y as f64,
                })
                .collect::<Vec<_>>(),
        ),
        Vec::new(),
    );
    out
}

/// Build a `StrokePath::Arc` (or `Line` if collinear) from 3 whole-nm points.
#[must_use]
pub fn swept_arc_path(p0: CoordNm, pm: CoordNm, p1: CoordNm) -> StrokePath {
    let Some(((cx, cy), _, ccw)) = circle_from_3pts(
        (p0.x as f64, p0.y as f64),
        (pm.x as f64, pm.y as f64),
        (p1.x as f64, p1.y as f64),
    ) else {
        return StrokePath::Line { start: p0, end: p1 };
    };
    let a0 = (p0.y as f64 - cy).atan2(p0.x as f64 - cx);
    let am = (pm.y as f64 - cy).atan2(pm.x as f64 - cx);
    let a1 = (p1.y as f64 - cy).atan2(p1.x as f64 - cx);
    let tau = std::f64::consts::TAU;
    let sweep = if ccw {
        (am - a0).rem_euclid(tau) + (a1 - am).rem_euclid(tau)
    } else {
        -((a0 - am).rem_euclid(tau) + (am - a1).rem_euclid(tau))
    };
    StrokePath::Arc {
        start: p0,
        end: p1,
        center: CoordNm::new(cx.round() as i64, cy.round() as i64),
        ccw,
        major: sweep.abs() > std::f64::consts::PI,
    }
}

fn non_empty(s: &str) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.to_owned())
    }
}
