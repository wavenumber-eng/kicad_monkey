//! All 17 canonical virtual fabrication layers (cutouts, pin-1, component classes, assembly, pad labels).

use crate::FabViewData;
use crate::designator_fit::{DesignatorFitSession, pad_envelope, ring_polygon, subtract_cutouts};
use crate::geom::{
    AreaShape, CoordNm, FabComponent, FabLand, FabLayerItems, FabStroke, LayerSide, RingSeg,
    StrokeKind, StrokePath, mm_to_nm,
};
use crate::view::text::realize_stroke_label;
use geo::{ConvexHull, MultiPolygon, Polygon};
use std::collections::HashMap;

/// All 17 canonical virtual layer keys.
pub const ALL_VIRTUAL_LAYERS: [&str; 17] = [
    "CUTOUTS",
    "PIN1_TOP",
    "PIN1_BOTTOM",
    "DIODES_TOP",
    "DIODES_BOTTOM",
    "CAPACITORS_TOP",
    "CAPACITORS_BOTTOM",
    "INDUCTORS_TOP",
    "INDUCTORS_BOTTOM",
    "RESISTORS_TOP",
    "RESISTORS_BOTTOM",
    "ASSEMBLY_OUTLINES_TOP",
    "ASSEMBLY_OUTLINES_BOTTOM",
    "ASSEMBLY_DESIGNATORS_TOP",
    "ASSEMBLY_DESIGNATORS_BOTTOM",
    "PAD_LABELS_TOP",
    "PAD_LABELS_BOTTOM",
];

/// Resolve a virtual layer name or common alias into one of the 17 canonical keys.
#[must_use]
pub fn resolve_virtual_layer_key(name: &str) -> Option<&'static str> {
    let norm: String = name.trim().to_ascii_uppercase().replace(['-', ' '], "_");
    match norm.as_str() {
        "CUTOUTS" | "BOARD_CUTOUTS" => Some("CUTOUTS"),
        "PIN1_TOP" | "PIN_1_TOP" => Some("PIN1_TOP"),
        "PIN1_BOTTOM" | "PIN_1_BOTTOM" => Some("PIN1_BOTTOM"),
        "DIODES_TOP" => Some("DIODES_TOP"),
        "DIODES_BOTTOM" => Some("DIODES_BOTTOM"),
        "CAPACITORS_TOP" | "CAPS_TOP" => Some("CAPACITORS_TOP"),
        "CAPACITORS_BOTTOM" | "CAPS_BOTTOM" => Some("CAPACITORS_BOTTOM"),
        "INDUCTORS_TOP" => Some("INDUCTORS_TOP"),
        "INDUCTORS_BOTTOM" => Some("INDUCTORS_BOTTOM"),
        "RESISTORS_TOP" => Some("RESISTORS_TOP"),
        "RESISTORS_BOTTOM" => Some("RESISTORS_BOTTOM"),
        "ASSEMBLY_OUTLINES_TOP" | "ASSY_OUTLINES_TOP" => Some("ASSEMBLY_OUTLINES_TOP"),
        "ASSEMBLY_OUTLINES_BOTTOM" | "ASSY_OUTLINES_BOTTOM" => Some("ASSEMBLY_OUTLINES_BOTTOM"),
        "ASSEMBLY_DESIGNATORS_TOP" | "ASSY_DESIGNATORS_TOP" => Some("ASSEMBLY_DESIGNATORS_TOP"),
        "ASSEMBLY_DESIGNATORS_BOTTOM" | "ASSY_DESIGNATORS_BOTTOM" => {
            Some("ASSEMBLY_DESIGNATORS_BOTTOM")
        }
        "PAD_LABELS_TOP" => Some("PAD_LABELS_TOP"),
        "PAD_LABELS_BOTTOM" => Some("PAD_LABELS_BOTTOM"),
        _ => None,
    }
}

/// Synthesize one virtual fabrication layer from `view`.
#[must_use]
pub fn build_virtual_layer(view: &FabViewData, canonical_key: &str) -> FabLayerItems {
    match canonical_key {
        "CUTOUTS" => build_cutouts(view),
        "PIN1_TOP" => crate::pin1::build_pin1_layer(
            view,
            LayerSide::Top,
            &crate::pin1::Pin1Options::default(),
        ),
        "PIN1_BOTTOM" => crate::pin1::build_pin1_layer(
            view,
            LayerSide::Bottom,
            &crate::pin1::Pin1Options::default(),
        ),
        "DIODES_TOP" => crate::diodes::build_diodes_layer(
            view,
            LayerSide::Top,
            &crate::diodes::DiodeOptions::default(),
        ),
        "DIODES_BOTTOM" => crate::diodes::build_diodes_layer(
            view,
            LayerSide::Bottom,
            &crate::diodes::DiodeOptions::default(),
        ),
        "CAPACITORS_TOP" => crate::passives::build_capacitors_layer(view, LayerSide::Top),
        "CAPACITORS_BOTTOM" => crate::passives::build_capacitors_layer(view, LayerSide::Bottom),
        "INDUCTORS_TOP" => crate::passives::build_inductors_layer(view, LayerSide::Top),
        "INDUCTORS_BOTTOM" => crate::passives::build_inductors_layer(view, LayerSide::Bottom),
        "RESISTORS_TOP" => crate::passives::build_resistors_layer(view, LayerSide::Top),
        "RESISTORS_BOTTOM" => crate::passives::build_resistors_layer(view, LayerSide::Bottom),
        "ASSEMBLY_OUTLINES_TOP" => build_assembly_outlines(view, LayerSide::Top),
        "ASSEMBLY_OUTLINES_BOTTOM" => build_assembly_outlines(view, LayerSide::Bottom),
        "ASSEMBLY_DESIGNATORS_TOP" => build_assembly_designators(view, LayerSide::Top),
        "ASSEMBLY_DESIGNATORS_BOTTOM" => build_assembly_designators(view, LayerSide::Bottom),
        "PAD_LABELS_TOP" => build_pad_labels(view, LayerSide::Top),
        "PAD_LABELS_BOTTOM" => build_pad_labels(view, LayerSide::Bottom),
        _ => FabLayerItems::default(),
    }
}

fn build_cutouts(view: &FabViewData) -> FabLayerItems {
    let mut out = FabLayerItems::default();
    let Some(profile) = view.profile.as_ref() else {
        return out;
    };
    for cutout in &profile.cutouts {
        let n = cutout.points.len();
        for i in 0..n {
            let p0 = cutout.points[i];
            let p1 = cutout.points[(i + 1) % n];
            let path = match cutout.segs.get(i).copied().unwrap_or(RingSeg::Line) {
                RingSeg::Line => StrokePath::Line { start: p0, end: p1 },
                RingSeg::Arc { center, ccw, major } => StrokePath::Arc {
                    start: p0,
                    end: p1,
                    center,
                    ccw,
                    major,
                },
            };
            out.strokes.push(FabStroke {
                kind: StrokeKind::Virtual,
                path,
                width: 150_000,
                net: None,
                component: None,
                source: None,
            });
        }
    }
    out
}

fn build_assembly_outlines(view: &FabViewData, side: LayerSide) -> FabLayerItems {
    let fab_mech = if side == LayerSide::Bottom {
        "MECHANICAL2"
    } else {
        "MECHANICAL1"
    };
    let extruded_by_comp = component_extruded_rings(view, side);
    if let Some(items) = view.layers_items.get(fab_mech)
        && !items.is_empty()
    {
        let mut out = items.clone();
        if !extruded_by_comp.is_empty() {
            let covered: std::collections::HashSet<&str> = items
                .strokes
                .iter()
                .filter_map(|s| s.component.as_deref())
                .collect();
            for comp in &view.components {
                if comp.side != side || comp.board_only || covered.contains(comp.id.as_str()) {
                    continue;
                }
                if let Some(rings) = extruded_by_comp.get(comp.id.as_str()) {
                    for ring in rings {
                        push_ring_outline(&mut out, ring, 100_000, Some(&comp.id));
                    }
                }
            }
        }
        return out;
    }
    let mut out = FabLayerItems::default();
    let pads_by_comp = component_pad_bounds(view, side);
    for comp in &view.components {
        if comp.side != side || comp.board_only {
            continue;
        }
        if let Some(rings) = extruded_by_comp.get(comp.id.as_str()) {
            for ring in rings {
                push_ring_outline(&mut out, ring, 100_000, Some(&comp.id));
            }
        } else if let Some(bbox) = pads_by_comp.get(comp.id.as_str()).copied() {
            push_rect_outline(&mut out, bbox, 100_000, Some(&comp.id));
        }
    }
    out
}

fn component_extruded_rings(
    view: &FabViewData,
    side: LayerSide,
) -> HashMap<&str, Vec<&crate::geom::Ring2D>> {
    let mut map: HashMap<&str, Vec<&crate::geom::Ring2D>> = HashMap::new();
    for body in &view.extruded_bodies {
        if body.hidden || body.side != side {
            continue;
        }
        map.entry(body.component_id.as_str())
            .or_default()
            .push(&body.outer);
    }
    map
}

fn push_ring_outline(
    out: &mut FabLayerItems,
    ring: &crate::geom::Ring2D,
    width: i64,
    comp_id: Option<&str>,
) {
    let n = ring.points.len();
    if n < 2 {
        return;
    }
    for i in 0..n {
        out.strokes.push(FabStroke {
            kind: StrokeKind::Virtual,
            path: StrokePath::Line {
                start: ring.points[i],
                end: ring.points[(i + 1) % n],
            },
            width,
            net: None,
            component: comp_id.map(str::to_owned),
            source: None,
        });
    }
}

fn build_assembly_designators(view: &FabViewData, side: LayerSide) -> FabLayerItems {
    let mut out = FabLayerItems::default();
    let mirrored = side == LayerSide::Bottom;
    let cutouts = profile_cutouts_mm(view);
    let outline_polys = component_outline_regions_mm(view, side);
    let pad_polys = component_pad_polygons_mm(view, side);
    let mut session = DesignatorFitSession::default();

    for comp in &view.components {
        if comp.side != side || !is_fitted(comp) || comp.designator.is_empty() {
            continue;
        }
        let region = outline_polys.get(comp.id.as_str()).cloned().or_else(|| {
            pad_polys
                .get(comp.id.as_str())
                .and_then(|ps| pad_envelope(ps))
        });
        let Some(region) = region.and_then(|r| subtract_cutouts(&r, &cutouts)) else {
            continue;
        };
        let Some(fit) = session.fit(
            &comp.designator,
            &region,
            0.78,
            2.4,
            comp.rotation_deg,
            None,
        ) else {
            continue;
        };
        if fit.font_size_mm < 0.08 {
            continue;
        }
        let center = CoordNm::new(mm_to_nm(fit.center_mm[0]), mm_to_nm(fit.center_mm[1]));
        // DesignatorFit normalizes into [-90, 90) (SVG +Y down upright); in +Y up board space,
        // top-side vertical labels must sit at +90° (bottom-to-top), while bottom-side stays at
        // -90° so it reads bottom-to-top after bottom-view X mirroring.
        let angle_deg = if !mirrored && (fit.rotation_degrees + 90.0).abs() <= 1.0e-6 {
            90.0
        } else {
            fit.rotation_degrees
        };
        push_stroke_label_angled(
            &mut out,
            &comp.designator,
            center,
            fit.font_size_mm,
            angle_deg,
            mirrored,
            Some(&comp.id),
        );
    }
    out
}

fn build_pad_labels(view: &FabViewData, side: LayerSide) -> FabLayerItems {
    let mut out = FabLayerItems::default();
    let layer_key = if side == LayerSide::Bottom {
        "BOTTOM"
    } else {
        "TOP"
    };
    let Some(items) = view.layers_items.get(layer_key) else {
        return out;
    };
    let mirrored = side == LayerSide::Bottom;
    for land in &items.lands {
        let Some(pin) = land.pin.as_deref() else {
            continue;
        };
        if pin.is_empty() {
            continue;
        }
        let h_mm = pad_label_height_mm(land);
        push_stroke_label(
            &mut out,
            pin,
            CoordNm::new(land.placement.tx, land.placement.ty),
            h_mm,
            mirrored,
            land.component.as_deref(),
        );
    }
    out
}

fn pad_label_height_mm(land: &FabLand) -> f64 {
    let span_nm = match land.shape {
        AreaShape::Disk { radius } => radius * 2,
        AreaShape::Rect { width, height }
        | AreaShape::RoundedRect { width, height, .. }
        | AreaShape::ChamferedRect { width, height, .. }
        | AreaShape::Trapezoid { width, height, .. } => width.min(height),
        AreaShape::Capsule { width, .. } => width,
        AreaShape::Region { .. } => 800_000,
    };
    ((span_nm as f64 / 1e6) * 0.45).clamp(0.25, 0.9)
}

fn push_stroke_label(
    out: &mut FabLayerItems,
    text: &str,
    center: CoordNm,
    height_mm: f64,
    mirrored: bool,
    comp_id: Option<&str>,
) {
    push_stroke_label_angled(out, text, center, height_mm, 0.0, mirrored, comp_id);
}

fn push_stroke_label_angled(
    out: &mut FabLayerItems,
    text: &str,
    center: CoordNm,
    height_mm: f64,
    angle_deg: f64,
    mirrored: bool,
    comp_id: Option<&str>,
) {
    let (polylines, width) =
        realize_stroke_label(text, center, height_mm, angle_deg, mirrored, None);
    for pl in polylines {
        for pair in pl.windows(2) {
            out.strokes.push(FabStroke {
                kind: StrokeKind::Virtual,
                path: StrokePath::Line {
                    start: pair[0],
                    end: pair[1],
                },
                width,
                net: None,
                component: comp_id.map(str::to_owned),
                source: None,
            });
        }
    }
}

fn profile_cutouts_mm(view: &FabViewData) -> MultiPolygon<f64> {
    let Some(profile) = view.profile.as_ref() else {
        return MultiPolygon::new(Vec::new());
    };
    let polys: Vec<Polygon<f64>> = profile
        .cutouts
        .iter()
        .filter_map(|ring| {
            let pts: Vec<[f64; 2]> = ring
                .flatten_polygon(16)
                .into_iter()
                .map(|p| [p.x as f64 / 1e6, p.y as f64 / 1e6])
                .collect();
            ring_polygon(&pts)
        })
        .collect();
    MultiPolygon::new(polys)
}

fn component_outline_regions_mm(
    view: &FabViewData,
    side: LayerSide,
) -> HashMap<&str, MultiPolygon<f64>> {
    let fab_mech = if side == LayerSide::Bottom {
        "MECHANICAL2"
    } else {
        "MECHANICAL1"
    };
    let mut pts_by_comp: HashMap<&str, Vec<[f64; 2]>> = HashMap::new();
    if let Some(items) = view.layers_items.get(fab_mech) {
        for stroke in &items.strokes {
            let Some(cid) = stroke.component.as_deref() else {
                continue;
            };
            let entry = pts_by_comp.entry(cid).or_default();
            match stroke.path {
                StrokePath::Line { start, end } | StrokePath::Arc { start, end, .. } => {
                    entry.push([start.x as f64 / 1e6, start.y as f64 / 1e6]);
                    entry.push([end.x as f64 / 1e6, end.y as f64 / 1e6]);
                }
                StrokePath::FullCircle { center, radius } => {
                    let cx = center.x as f64 / 1e6;
                    let cy = center.y as f64 / 1e6;
                    let r = radius as f64 / 1e6;
                    entry.push([cx - r, cy - r]);
                    entry.push([cx + r, cy - r]);
                    entry.push([cx + r, cy + r]);
                    entry.push([cx - r, cy + r]);
                }
            }
        }
    }
    let mut regions: HashMap<&str, MultiPolygon<f64>> = pts_by_comp
        .into_iter()
        .filter_map(|(cid, pts)| {
            let mp = geo::MultiPoint::from(pts);
            let hull = mp.convex_hull();
            (hull.exterior().0.len() >= 4).then_some((cid, MultiPolygon::new(vec![hull])))
        })
        .collect();
    for (cid, rings) in component_extruded_rings(view, side) {
        if regions.contains_key(cid) {
            continue;
        }
        let polys: Vec<Polygon<f64>> = rings
            .into_iter()
            .filter_map(|ring| {
                let pts: Vec<[f64; 2]> = ring
                    .flatten_polygon(16)
                    .into_iter()
                    .map(|p| [p.x as f64 / 1e6, p.y as f64 / 1e6])
                    .collect();
                ring_polygon(&pts)
            })
            .collect();
        if !polys.is_empty() {
            regions.insert(cid, MultiPolygon::new(polys));
        }
    }
    regions
}

fn component_pad_polygons_mm(
    view: &FabViewData,
    side: LayerSide,
) -> HashMap<&str, Vec<Polygon<f64>>> {
    let layer_key = if side == LayerSide::Bottom {
        "BOTTOM"
    } else {
        "TOP"
    };
    let mut map: HashMap<&str, Vec<Polygon<f64>>> = HashMap::new();
    let Some(items) = view.layers_items.get(layer_key) else {
        return map;
    };
    for land in &items.lands {
        let Some(cid) = land.component.as_deref() else {
            continue;
        };
        if let Some(poly) = land_polygon_mm(land) {
            map.entry(cid).or_default().push(poly);
        }
    }
    map
}

fn land_polygon_mm(land: &FabLand) -> Option<Polygon<f64>> {
    let (hw, hh) = match &land.shape {
        AreaShape::Disk { radius } => (*radius as f64 / 1e6, *radius as f64 / 1e6),
        AreaShape::Rect { width, height }
        | AreaShape::RoundedRect { width, height, .. }
        | AreaShape::ChamferedRect { width, height, .. }
        | AreaShape::Trapezoid { width, height, .. } => (*width as f64 / 2e6, *height as f64 / 2e6),
        AreaShape::Capsule { length, width } => (*length as f64 / 2e6, *width as f64 / 2e6),
        AreaShape::Region { outer, .. } => {
            let pts: Vec<[f64; 2]> = outer
                .flatten_polygon(12)
                .into_iter()
                .map(|p| {
                    let wp = land.placement.transform(p.x as f64, p.y as f64);
                    [wp.x as f64 / 1e6, wp.y as f64 / 1e6]
                })
                .collect();
            return ring_polygon(&pts);
        }
    };
    if hw <= 0.0 || hh <= 0.0 {
        return None;
    }
    let corners = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]].map(|[lx, ly]| {
        let wp = land.placement.transform(lx * 1e6, ly * 1e6);
        [wp.x as f64 / 1e6, wp.y as f64 / 1e6]
    });
    ring_polygon(&corners)
}

fn component_pad_bounds(view: &FabViewData, side: LayerSide) -> HashMap<&str, [i64; 4]> {
    let layer_key = if side == LayerSide::Bottom {
        "BOTTOM"
    } else {
        "TOP"
    };
    let mut map: HashMap<&str, [i64; 4]> = HashMap::new();
    let Some(items) = view.layers_items.get(layer_key) else {
        return map;
    };
    for land in &items.lands {
        let Some(cid) = land.component.as_deref() else {
            continue;
        };
        let x = land.placement.tx;
        let y = land.placement.ty;
        map.entry(cid)
            .and_modify(|b| {
                b[0] = b[0].min(x);
                b[1] = b[1].min(y);
                b[2] = b[2].max(x);
                b[3] = b[3].max(y);
            })
            .or_insert([x, y, x, y]);
    }
    map
}

fn push_rect_outline(out: &mut FabLayerItems, b: [i64; 4], width: i64, comp_id: Option<&str>) {
    let pts = [
        CoordNm::new(b[0], b[1]),
        CoordNm::new(b[2], b[1]),
        CoordNm::new(b[2], b[3]),
        CoordNm::new(b[0], b[3]),
    ];
    for i in 0..4 {
        out.strokes.push(FabStroke {
            kind: StrokeKind::Virtual,
            path: StrokePath::Line {
                start: pts[i],
                end: pts[(i + 1) % 4],
            },
            width,
            net: None,
            component: comp_id.map(str::to_owned),
            source: None,
        });
    }
}

fn is_fitted(comp: &FabComponent) -> bool {
    comp.fitted && !comp.board_only
}
