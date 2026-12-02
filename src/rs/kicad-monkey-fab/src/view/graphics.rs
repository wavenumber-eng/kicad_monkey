//! Board-level and footprint-level non-text graphic lowering (including KiCad 9 multi-layer graphics).

use crate::geom::{
    AreaKind, AreaShape, CoordNm, FabArea, FabLayerItems, FabStroke, Placement2D, Ring2D,
    StrokeKind, StrokePath, circle_from_3pts, mm_to_nm, pt_up,
};
use crate::layer_map::LayerMap;
use crate::view::pads::swept_arc_path;
use kicad_monkey_core::line_ending::{
    LineEnding, arc_tangents_and_shortened, bezier_tangents_and_shortened, has_active_endings,
    polyline_tangents, segment_tangents, shorten_polyline_mm, shorten_segment_mm,
};
use kicad_monkey_core::pcb::{PcbFootprint, PcbGraphic, PcbGraphicKind, PcbPolygonPoint};
use std::collections::HashMap;

fn board_mm(fp: Option<&PcbFootprint>, x: f64, y: f64) -> [f64; 2] {
    match fp {
        Some(owner) => {
            let (bx, by) = owner.map_local_mm(x, y);
            [bx, by]
        }
        None => [x, y],
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "fab line-ending emitter fans out filled regions and strokes across layers"
)]
fn emit_ending_fab(
    point_mm: [f64; 2],
    tangent_rad: f64,
    ending: Option<&LineEnding>,
    lw_mm: f64,
    fk: &str,
    comp_id: Option<&str>,
    source: Option<&str>,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let Some(ending) = ending.filter(|e| e.is_active()) else {
        return;
    };
    let poly_mm = ending.polygon_mm(point_mm, tangent_rad, lw_mm);
    if poly_mm.len() < 2 {
        return;
    }
    let pts: Vec<CoordNm> = poly_mm.iter().map(|[x, y]| pt_up(*x, *y)).collect();
    let bucket = buckets.entry(fk.to_owned()).or_default();
    if ending.is_filled() && pts.len() >= 3 {
        let slice = if pts.first() == pts.last() {
            &pts[..pts.len() - 1]
        } else {
            pts.as_slice()
        };
        if let Some(ring) = Ring2D::from_points_oriented(slice, true) {
            bucket.areas.push(FabArea {
                kind: AreaKind::Region,
                shape: AreaShape::Region {
                    outer: ring,
                    holes: Vec::new(),
                },
                placement: Placement2D::identity(),
                net: None,
                component: comp_id.map(str::to_owned),
                source: source.map(str::to_owned),
            });
        }
    }
    let plot_w = mm_to_nm(ending.plot_stroke_width_mm(lw_mm));
    if plot_w > 0 {
        for win in pts.windows(2) {
            bucket.push_stroke_or_dot(FabStroke {
                kind: StrokeKind::Route,
                path: StrokePath::Line {
                    start: win[0],
                    end: win[1],
                },
                width: plot_w,
                net: None,
                component: comp_id.map(str::to_owned),
                source: source.map(str::to_owned),
            });
        }
    }
}

/// Emit one board or footprint graphic item (skipping `Edge.Cuts`, which is owned by `profile`).
pub fn emit_graphic(
    graphic: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let klayers = graphic_concrete_layers(graphic, layer_map);
    if klayers.is_empty() {
        return;
    }
    let width_scale = fp.map_or(1.0, PcbFootprint::linear_scale);
    let non_uniform = fp.is_some_and(|owner| !owner.is_uniform_scale());
    let xform = |x: f64, y: f64| -> CoordNm {
        let [bx, by] = board_mm(fp, x, y);
        pt_up(bx, by)
    };
    match graphic.kind {
        PcbGraphicKind::Line => emit_line(
            graphic,
            fp,
            &klayers,
            &xform,
            width_scale,
            comp_id,
            layer_map,
            buckets,
        ),
        PcbGraphicKind::Arc => emit_arc(
            graphic,
            fp,
            &klayers,
            &xform,
            width_scale,
            non_uniform,
            comp_id,
            layer_map,
            buckets,
        ),
        PcbGraphicKind::Circle => emit_circle(
            graphic,
            &klayers,
            &xform,
            width_scale,
            non_uniform,
            comp_id,
            layer_map,
            buckets,
        ),
        PcbGraphicKind::Ellipse | PcbGraphicKind::EllipseArc => emit_ellipse(
            graphic,
            fp,
            &klayers,
            &xform,
            width_scale,
            comp_id,
            layer_map,
            buckets,
        ),
        PcbGraphicKind::Rect => emit_rect(
            graphic,
            &klayers,
            &xform,
            width_scale,
            comp_id,
            layer_map,
            buckets,
        ),
        PcbGraphicKind::Poly => emit_poly(
            graphic,
            fp,
            &klayers,
            &xform,
            width_scale,
            comp_id,
            layer_map,
            buckets,
        ),
        PcbGraphicKind::Curve => emit_curve(
            graphic,
            fp,
            &klayers,
            &xform,
            width_scale,
            comp_id,
            layer_map,
            buckets,
        ),
        _ => {}
    }
}

fn graphic_concrete_layers(graphic: &PcbGraphic, layer_map: &LayerMap) -> Vec<String> {
    if let Some(plural) = graphic.layers.as_ref()
        && !plural.is_empty()
    {
        return layer_map
            .expand_layers(plural)
            .into_iter()
            .filter(|l| l != "Edge.Cuts")
            .collect();
    }
    match graphic.layer.as_deref() {
        Some(l) if !l.is_empty() && l != "Edge.Cuts" => vec![l.to_owned()],
        _ => Vec::new(),
    }
}

fn is_filled(graphic: &PcbGraphic, klayer: &str) -> bool {
    !matches!(
        graphic.effective_fill_for_layer(klayer),
        "none" | "no" | "false" | "0"
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_line(
    graphic: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    width_scale: f64,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(start), Some(end)) = (graphic.start, graphic.end) else {
        return;
    };
    if has_active_endings(graphic.start_shape.as_ref(), graphic.end_shape.as_ref()) {
        let b0 = board_mm(fp, start.x, start.y);
        let b1 = board_mm(fp, end.x, end.y);
        let (st, et) = segment_tangents(b0, b1);
        for kl in klayers {
            let Some(fk) = layer_map.fab_key(kl) else {
                continue;
            };
            let lw_mm = (graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0.0);
            let w = mm_to_nm(lw_mm).max(0);
            if let Some((s, e)) = shorten_segment_mm(
                b0,
                b1,
                graphic.start_shape.as_ref(),
                graphic.end_shape.as_ref(),
                lw_mm,
            ) {
                buckets
                    .entry(fk.to_owned())
                    .or_default()
                    .push_stroke_or_dot(FabStroke {
                        kind: StrokeKind::Route,
                        path: StrokePath::Line {
                            start: pt_up(s[0], s[1]),
                            end: pt_up(e[0], e[1]),
                        },
                        width: w,
                        net: None,
                        component: comp_id.map(str::to_owned),
                        source: graphic.uuid.clone(),
                    });
            }
            emit_ending_fab(
                b0,
                st,
                graphic.start_shape.as_ref(),
                lw_mm,
                fk,
                comp_id,
                graphic.uuid.as_deref(),
                buckets,
            );
            emit_ending_fab(
                b1,
                et,
                graphic.end_shape.as_ref(),
                lw_mm,
                fk,
                comp_id,
                graphic.uuid.as_deref(),
                buckets,
            );
        }
        return;
    }
    let path = StrokePath::Line {
        start: xform(start.x, start.y),
        end: xform(end.x, end.y),
    };
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0);
        buckets
            .entry(fk.to_owned())
            .or_default()
            .push_stroke_or_dot(FabStroke {
                kind: StrokeKind::Route,
                path: path.clone(),
                width: w,
                net: None,
                component: comp_id.map(str::to_owned),
                source: graphic.uuid.clone(),
            });
    }
}

fn push_polyline_strokes(
    bucket: &mut FabLayerItems,
    pts: &[CoordNm],
    width: i64,
    comp_id: Option<&str>,
    source: Option<&str>,
    closed: bool,
) {
    if pts.len() < 2 {
        return;
    }
    let count = if closed { pts.len() } else { pts.len() - 1 };
    for idx in 0..count {
        bucket.push_stroke_or_dot(FabStroke {
            kind: StrokeKind::Route,
            path: StrokePath::Line {
                start: pts[idx],
                end: pts[(idx + 1) % pts.len()],
            },
            width,
            net: None,
            component: comp_id.map(str::to_owned),
            source: source.map(str::to_owned),
        });
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_arc(
    graphic: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    width_scale: f64,
    non_uniform: bool,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(start), Some(mid), Some(end)) = (graphic.start, graphic.mid, graphic.end) else {
        return;
    };
    if !non_uniform && has_active_endings(graphic.start_shape.as_ref(), graphic.end_shape.as_ref())
    {
        emit_arc_with_endings(
            graphic,
            fp,
            klayers,
            width_scale,
            comp_id,
            layer_map,
            buckets,
        );
        return;
    }
    if non_uniform
        && let Some(((cx, cy), r, ccw)) =
            circle_from_3pts((start.x, start.y), (mid.x, mid.y), (end.x, end.y))
        && r > 1e-6
    {
        emit_elliptical_arc(
            graphic,
            fp,
            (cx, cy, r, ccw),
            klayers,
            width_scale,
            comp_id,
            layer_map,
            buckets,
        );
        return;
    }
    let path = swept_arc_path(
        xform(start.x, start.y),
        xform(mid.x, mid.y),
        xform(end.x, end.y),
    );
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0);
        buckets
            .entry(fk.to_owned())
            .or_default()
            .push_stroke_or_dot(FabStroke {
                kind: StrokeKind::Route,
                path: path.clone(),
                width: w,
                net: None,
                component: comp_id.map(str::to_owned),
                source: graphic.uuid.clone(),
            });
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_elliptical_arc(
    graphic: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    (cx, cy, r, ccw): (f64, f64, f64, bool),
    klayers: &[String],
    width_scale: f64,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(start), Some(end)) = (graphic.start, graphic.end) else {
        return;
    };
    let a0 = (start.y - cy).atan2(start.x - cx);
    let a1 = (end.y - cy).atan2(end.x - cx);
    let mut sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
    if !ccw {
        sweep -= std::f64::consts::TAU;
    }
    let segs = ((sweep.abs() / std::f64::consts::TAU) * 64.0)
        .ceil()
        .clamp(16.0, 64.0) as usize;
    let pts_board: Vec<[f64; 2]> = (0..=segs)
        .map(|idx| {
            let theta = a0 + sweep * (idx as f64) / (segs as f64);
            let (sin, cos) = theta.sin_cos();
            board_mm(fp, cx + r * cos, cy + r * sin)
        })
        .collect();
    let has_endings = has_active_endings(graphic.start_shape.as_ref(), graphic.end_shape.as_ref());
    let tangents = if has_endings {
        polyline_tangents(&pts_board)
    } else {
        None
    };
    let pts_nm: Vec<CoordNm> = pts_board.iter().map(|[x, y]| pt_up(*x, *y)).collect();
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let lw_mm = (graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0.0);
        let w = mm_to_nm(lw_mm).max(0);
        if has_endings {
            if let Some(short) = shorten_polyline_mm(
                &pts_board,
                graphic.start_shape.as_ref(),
                graphic.end_shape.as_ref(),
                lw_mm,
            ) && short.len() >= 2
            {
                let s_nm: Vec<CoordNm> = short.iter().map(|[x, y]| pt_up(*x, *y)).collect();
                let bucket = buckets.entry(fk.to_owned()).or_default();
                push_polyline_strokes(bucket, &s_nm, w, comp_id, graphic.uuid.as_deref(), false);
            }
            if let Some((st, et)) = tangents {
                emit_ending_fab(
                    pts_board[0],
                    st,
                    graphic.start_shape.as_ref(),
                    lw_mm,
                    fk,
                    comp_id,
                    graphic.uuid.as_deref(),
                    buckets,
                );
                emit_ending_fab(
                    pts_board[pts_board.len() - 1],
                    et,
                    graphic.end_shape.as_ref(),
                    lw_mm,
                    fk,
                    comp_id,
                    graphic.uuid.as_deref(),
                    buckets,
                );
            }
        } else {
            let bucket = buckets.entry(fk.to_owned()).or_default();
            push_polyline_strokes(bucket, &pts_nm, w, comp_id, graphic.uuid.as_deref(), false);
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_arc_with_endings(
    graphic: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    klayers: &[String],
    width_scale: f64,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(start), Some(mid), Some(end)) = (graphic.start, graphic.mid, graphic.end) else {
        return;
    };
    let b0 = board_mm(fp, start.x, start.y);
    let bm = board_mm(fp, mid.x, mid.y);
    let b1 = board_mm(fp, end.x, end.y);
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let lw_mm = (graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0.0);
        let w = mm_to_nm(lw_mm).max(0);
        let (short, st, et) = arc_tangents_and_shortened(
            b0,
            bm,
            b1,
            graphic.start_shape.as_ref(),
            graphic.end_shape.as_ref(),
            lw_mm,
        );
        if let Some((s, m, e)) = short {
            buckets
                .entry(fk.to_owned())
                .or_default()
                .push_stroke_or_dot(FabStroke {
                    kind: StrokeKind::Route,
                    path: swept_arc_path(pt_up(s[0], s[1]), pt_up(m[0], m[1]), pt_up(e[0], e[1])),
                    width: w,
                    net: None,
                    component: comp_id.map(str::to_owned),
                    source: graphic.uuid.clone(),
                });
        }
        emit_ending_fab(
            b0,
            st,
            graphic.start_shape.as_ref(),
            lw_mm,
            fk,
            comp_id,
            graphic.uuid.as_deref(),
            buckets,
        );
        emit_ending_fab(
            b1,
            et,
            graphic.end_shape.as_ref(),
            lw_mm,
            fk,
            comp_id,
            graphic.uuid.as_deref(),
            buckets,
        );
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_circle(
    graphic: &PcbGraphic,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    width_scale: f64,
    non_uniform: bool,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(center), Some(end)) = (graphic.center, graphic.end) else {
        return;
    };
    if non_uniform {
        let r_local = (end.x - center.x).hypot(end.y - center.y);
        if r_local <= 1e-9 {
            return;
        }
        let segs = 48usize;
        let pts: Vec<CoordNm> = (0..segs)
            .map(|idx| {
                let theta = std::f64::consts::TAU * (idx as f64) / (segs as f64);
                let (sin, cos) = theta.sin_cos();
                xform(center.x + r_local * cos, center.y + r_local * sin)
            })
            .collect();
        for kl in klayers {
            let Some(fk) = layer_map.fab_key(kl) else {
                continue;
            };
            let bucket = buckets.entry(fk.to_owned()).or_default();
            if is_filled(graphic, kl) {
                if let Some(ring) = Ring2D::from_points_oriented(&pts, true) {
                    bucket.areas.push(FabArea {
                        kind: AreaKind::Region,
                        shape: AreaShape::Region {
                            outer: ring,
                            holes: Vec::new(),
                        },
                        placement: Placement2D::identity(),
                        net: None,
                        component: comp_id.map(str::to_owned),
                        source: graphic.uuid.clone(),
                    });
                }
            } else {
                let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0);
                for idx in 0..pts.len() {
                    bucket.push_stroke_or_dot(FabStroke {
                        kind: StrokeKind::Route,
                        path: StrokePath::Line {
                            start: pts[idx],
                            end: pts[(idx + 1) % pts.len()],
                        },
                        width: w,
                        net: None,
                        component: comp_id.map(str::to_owned),
                        source: graphic.uuid.clone(),
                    });
                }
            }
        }
        return;
    }
    let c = xform(center.x, center.y);
    let e = xform(end.x, end.y);
    let r = ((e.x - c.x) as f64).hypot((e.y - c.y) as f64).round() as i64;
    if r <= 0 {
        return;
    }
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let bucket = buckets.entry(fk.to_owned()).or_default();
        if is_filled(graphic, kl) {
            bucket.areas.push(FabArea {
                kind: AreaKind::Region,
                shape: AreaShape::Disk { radius: r },
                placement: Placement2D::translate(c.x, c.y),
                net: None,
                component: comp_id.map(str::to_owned),
                source: graphic.uuid.clone(),
            });
        } else {
            let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0);
            bucket.push_stroke_or_dot(FabStroke {
                kind: StrokeKind::Route,
                path: StrokePath::FullCircle {
                    center: c,
                    radius: r,
                },
                width: w,
                net: None,
                component: comp_id.map(str::to_owned),
                source: graphic.uuid.clone(),
            });
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_rect(
    graphic: &PcbGraphic,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    width_scale: f64,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(start), Some(end)) = (graphic.start, graphic.end) else {
        return;
    };
    let corners = [
        xform(start.x, start.y),
        xform(end.x, start.y),
        xform(end.x, end.y),
        xform(start.x, end.y),
    ];
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let bucket = buckets.entry(fk.to_owned()).or_default();
        if is_filled(graphic, kl) {
            if let Some(ring) = Ring2D::from_points_oriented(&corners, true) {
                bucket.areas.push(FabArea {
                    kind: AreaKind::Region,
                    shape: AreaShape::Region {
                        outer: ring,
                        holes: Vec::new(),
                    },
                    placement: Placement2D::identity(),
                    net: None,
                    component: comp_id.map(str::to_owned),
                    source: graphic.uuid.clone(),
                });
            }
        } else {
            let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0);
            for idx in 0..4 {
                bucket.push_stroke_or_dot(FabStroke {
                    kind: StrokeKind::Route,
                    path: StrokePath::Line {
                        start: corners[idx],
                        end: corners[(idx + 1) % 4],
                    },
                    width: w,
                    net: None,
                    component: comp_id.map(str::to_owned),
                    source: graphic.uuid.clone(),
                });
            }
        }
    }
}

fn collect_poly_points(graphic: &PcbGraphic, xform: &impl Fn(f64, f64) -> CoordNm) -> Vec<CoordNm> {
    let mut pts: Vec<CoordNm> =
        Vec::with_capacity(graphic.polygon_points.len().max(graphic.points.len()));
    if !graphic.polygon_points.is_empty() {
        for item in &graphic.polygon_points {
            match item {
                PcbPolygonPoint::Xy(p) => pts.push(xform(p.x, p.y)),
                PcbPolygonPoint::Arc { start, mid, end } => {
                    let p0 = xform(start.x, start.y);
                    let pm = xform(mid.x, mid.y);
                    let p1 = xform(end.x, end.y);
                    pts.push(p0);
                    if let Some(((cx, cy), _, ccw)) = circle_from_3pts(
                        (p0.x as f64, p0.y as f64),
                        (pm.x as f64, pm.y as f64),
                        (p1.x as f64, p1.y as f64),
                    ) {
                        crate::geom::append_arc_interior_points(
                            &mut pts,
                            p0,
                            p1,
                            CoordNm::new(cx.round() as i64, cy.round() as i64),
                            ccw,
                            24,
                        );
                    }
                    pts.push(p1);
                }
            }
        }
    } else {
        pts.extend(graphic.points.iter().map(|p| xform(p.x, p.y)));
    }
    pts
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_poly(
    graphic: &PcbGraphic,
    _fp: Option<&PcbFootprint>,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    width_scale: f64,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let pts = collect_poly_points(graphic, xform);
    if pts.len() < 3 {
        return;
    }
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        if is_filled(graphic, kl) {
            if let Some(ring) = Ring2D::from_points_oriented(&pts, true) {
                buckets
                    .entry(fk.to_owned())
                    .or_default()
                    .areas
                    .push(FabArea {
                        kind: AreaKind::Region,
                        shape: AreaShape::Region {
                            outer: ring,
                            holes: Vec::new(),
                        },
                        placement: Placement2D::identity(),
                        net: None,
                        component: comp_id.map(str::to_owned),
                        source: graphic.uuid.clone(),
                    });
            }
        } else {
            let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0);
            let bucket = buckets.entry(fk.to_owned()).or_default();
            push_polyline_strokes(bucket, &pts, w, comp_id, graphic.uuid.as_deref(), true);
        }
    }
}

fn sample_bezier_points(raw: [[f64; 2]; 4], map: impl Fn(f64, f64) -> CoordNm) -> Vec<CoordNm> {
    const STEPS: usize = 24;
    (0..=STEPS)
        .map(|idx| {
            let t = (idx as f64) / (STEPS as f64);
            let mt = 1.0 - t;
            let x = mt * mt * mt * raw[0][0]
                + 3.0 * mt * mt * t * raw[1][0]
                + 3.0 * mt * t * t * raw[2][0]
                + t * t * t * raw[3][0];
            let y = mt * mt * mt * raw[0][1]
                + 3.0 * mt * mt * t * raw[1][1]
                + 3.0 * mt * t * t * raw[2][1]
                + t * t * t * raw[3][1];
            map(x, y)
        })
        .collect()
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_curve(
    graphic: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    width_scale: f64,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    if graphic.points.len() != 4 {
        return;
    }
    let local = [
        [graphic.points[0].x, graphic.points[0].y],
        [graphic.points[1].x, graphic.points[1].y],
        [graphic.points[2].x, graphic.points[2].y],
        [graphic.points[3].x, graphic.points[3].y],
    ];
    if has_active_endings(graphic.start_shape.as_ref(), graphic.end_shape.as_ref()) {
        let bpts = [
            board_mm(fp, local[0][0], local[0][1]),
            board_mm(fp, local[1][0], local[1][1]),
            board_mm(fp, local[2][0], local[2][1]),
            board_mm(fp, local[3][0], local[3][1]),
        ];
        for kl in klayers {
            let Some(fk) = layer_map.fab_key(kl) else {
                continue;
            };
            let lw_mm = (graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0.0);
            let w = mm_to_nm(lw_mm).max(0);
            let (short, st, et) = bezier_tangents_and_shortened(
                bpts,
                graphic.start_shape.as_ref(),
                graphic.end_shape.as_ref(),
                lw_mm,
            );
            if let Some(sub) = short {
                let pts = sample_bezier_points(sub, pt_up);
                let bucket = buckets.entry(fk.to_owned()).or_default();
                push_polyline_strokes(bucket, &pts, w, comp_id, graphic.uuid.as_deref(), false);
            }
            emit_ending_fab(
                bpts[0],
                st,
                graphic.start_shape.as_ref(),
                lw_mm,
                fk,
                comp_id,
                graphic.uuid.as_deref(),
                buckets,
            );
            emit_ending_fab(
                bpts[3],
                et,
                graphic.end_shape.as_ref(),
                lw_mm,
                fk,
                comp_id,
                graphic.uuid.as_deref(),
                buckets,
            );
        }
        return;
    }
    let pts = sample_bezier_points(local, xform);
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0);
        let bucket = buckets.entry(fk.to_owned()).or_default();
        push_polyline_strokes(bucket, &pts, w, comp_id, graphic.uuid.as_deref(), false);
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphic emitters share layer fan-out and scale context across primitive kinds"
)]
fn emit_ellipse(
    graphic: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    width_scale: f64,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let Some(center) = graphic.center else {
        return;
    };
    let is_arc = graphic.kind == PcbGraphicKind::EllipseArc;
    let (start_deg, end_deg) = if is_arc {
        (
            Some(graphic.start_angle.unwrap_or(0.0)),
            Some(graphic.end_angle.unwrap_or(90.0)),
        )
    } else {
        (None, None)
    };
    let local_pts = kicad_monkey_core::ellipse_math::sample_ellipse_points_mm(
        center.x,
        center.y,
        graphic.major_radius.unwrap_or(0.0),
        graphic.minor_radius.unwrap_or(0.0),
        graphic.rotation_angle.unwrap_or(0.0),
        start_deg,
        end_deg,
        0.01,
        48,
    );
    if local_pts.len() < 2 {
        return;
    }
    let has_endings =
        is_arc && has_active_endings(graphic.start_shape.as_ref(), graphic.end_shape.as_ref());
    if has_endings {
        emit_ellipse_with_endings(
            graphic,
            fp,
            &local_pts,
            klayers,
            width_scale,
            comp_id,
            layer_map,
            buckets,
        );
        return;
    }
    let pts: Vec<CoordNm> = local_pts.iter().map(|p| xform(p[0], p[1])).collect();
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let bucket = buckets.entry(fk.to_owned()).or_default();
        if !is_arc && is_filled(graphic, kl) {
            let ring_pts = if pts.len() >= 4 && pts.first() == pts.last() {
                &pts[..pts.len() - 1]
            } else {
                &pts[..]
            };
            if let Some(ring) = Ring2D::from_points_oriented(ring_pts, true) {
                bucket.areas.push(FabArea {
                    kind: AreaKind::Region,
                    shape: AreaShape::Region {
                        outer: ring,
                        holes: Vec::new(),
                    },
                    placement: Placement2D::identity(),
                    net: None,
                    component: comp_id.map(str::to_owned),
                    source: graphic.uuid.clone(),
                });
            }
        } else {
            let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0);
            push_polyline_strokes(bucket, &pts, w, comp_id, graphic.uuid.as_deref(), false);
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "ellipse arc ending helper shares layer fan-out and scale context"
)]
fn emit_ellipse_with_endings(
    graphic: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    local_pts: &[[f64; 2]],
    klayers: &[String],
    width_scale: f64,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let bpts: Vec<[f64; 2]> = local_pts.iter().map(|p| board_mm(fp, p[0], p[1])).collect();
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let lw_mm = (graphic.effective_stroke_width_for_layer(kl) * width_scale).max(0.0);
        let w = mm_to_nm(lw_mm).max(0);
        if let Some(short) = kicad_monkey_core::line_ending::shorten_polyline_mm(
            &bpts,
            graphic.start_shape.as_ref(),
            graphic.end_shape.as_ref(),
            lw_mm,
        ) && short.len() >= 2
        {
            let pts: Vec<CoordNm> = short.iter().map(|p| pt_up(p[0], p[1])).collect();
            let bucket = buckets.entry(fk.to_owned()).or_default();
            push_polyline_strokes(bucket, &pts, w, comp_id, graphic.uuid.as_deref(), false);
        }
        if let Some((st, et)) = kicad_monkey_core::line_ending::polyline_tangents(&bpts) {
            emit_ending_fab(
                bpts[0],
                st,
                graphic.start_shape.as_ref(),
                lw_mm,
                fk,
                comp_id,
                graphic.uuid.as_deref(),
                buckets,
            );
            emit_ending_fab(
                bpts[bpts.len() - 1],
                et,
                graphic.end_shape.as_ref(),
                lw_mm,
                fk,
                comp_id,
                graphic.uuid.as_deref(),
                buckets,
            );
        }
    }
}
