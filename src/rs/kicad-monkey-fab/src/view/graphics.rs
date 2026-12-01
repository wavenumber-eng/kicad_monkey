//! Board-level and footprint-level non-text graphic lowering (including KiCad 9 multi-layer graphics).

use crate::geom::{
    AreaKind, AreaShape, CoordNm, FabArea, FabLayerItems, FabStroke, Placement2D, Ring2D,
    StrokeKind, StrokePath, circle_from_3pts, fp_local_to_board_mm, mm_to_nm, pt_up,
};
use crate::layer_map::LayerMap;
use crate::view::pads::swept_arc_path;
use kicad_monkey_core::pcb::{PcbFootprint, PcbGraphic, PcbGraphicKind, PcbPolygonPoint};
use std::collections::HashMap;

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
    let xform = |x: f64, y: f64| -> CoordNm {
        match fp {
            Some(owner) => {
                let (bx, by) = fp_local_to_board_mm(
                    owner.at_x.unwrap_or(0.0),
                    owner.at_y.unwrap_or(0.0),
                    owner.angle.unwrap_or(0.0),
                    x,
                    y,
                );
                pt_up(bx, by)
            }
            None => pt_up(x, y),
        }
    };
    match graphic.kind {
        PcbGraphicKind::Line => emit_line(graphic, &klayers, &xform, comp_id, layer_map, buckets),
        PcbGraphicKind::Arc => emit_arc(graphic, &klayers, &xform, comp_id, layer_map, buckets),
        PcbGraphicKind::Circle => {
            emit_circle(graphic, &klayers, &xform, comp_id, layer_map, buckets);
        }
        PcbGraphicKind::Rect => emit_rect(graphic, &klayers, &xform, comp_id, layer_map, buckets),
        PcbGraphicKind::Poly => emit_poly(graphic, &klayers, &xform, comp_id, layer_map, buckets),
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

fn emit_line(
    graphic: &PcbGraphic,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(start), Some(end)) = (graphic.start, graphic.end) else {
        return;
    };
    let path = StrokePath::Line {
        start: xform(start.x, start.y),
        end: xform(end.x, end.y),
    };
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl)).max(0);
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

fn emit_arc(
    graphic: &PcbGraphic,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(start), Some(mid), Some(end)) = (graphic.start, graphic.mid, graphic.end) else {
        return;
    };
    let path = swept_arc_path(
        xform(start.x, start.y),
        xform(mid.x, mid.y),
        xform(end.x, end.y),
    );
    for kl in klayers {
        let Some(fk) = layer_map.fab_key(kl) else {
            continue;
        };
        let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl)).max(0);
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

fn emit_circle(
    graphic: &PcbGraphic,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let (Some(center), Some(end)) = (graphic.center, graphic.end) else {
        return;
    };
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
            let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl)).max(0);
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

fn emit_rect(
    graphic: &PcbGraphic,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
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
            let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl)).max(0);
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

fn emit_poly(
    graphic: &PcbGraphic,
    klayers: &[String],
    xform: &impl Fn(f64, f64) -> CoordNm,
    comp_id: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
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
    if pts.len() < 3 {
        return;
    }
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
            let w = mm_to_nm(graphic.effective_stroke_width_for_layer(kl)).max(0);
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
}
