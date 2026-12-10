//! KiCad knockout text geometry lowering and layer punch-through booleans.
//!
//! Coordinates inside this module are whole-nm `+Y`-up (`f64` for `geo` planar
//! booleans) except for the KiCad 10.0.8 `knockout_hull` call which operates
//! in KiCad's native `+Y`-down whole-nm frame before negating Y.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::ops::Range;

use geo::BooleanOps;
use geo::algorithm::area::Area;
use geo::algorithm::bounding_rect::BoundingRect;
use geo::{Coord, LineString, MultiPolygon, Polygon, Rect, unary_union};
use kicad_monkey_core::board_plotter_ir::{KnockoutFrame, knockout_hull};

use crate::geom::{
    AreaKind, AreaShape, CoordNm, FabArea, FabLayerItems, FabStroke, Placement2D, Ring2D,
    StrokeKind, StrokePath,
};
use crate::gerber::shape_to_board_polygon;

/// Minimum surviving polygon area in nm² (`1e4 nm² = 1e-8 mm²`).
const MIN_AREA_NM2: f64 = 1e4;

/// Convert a ring of `+Y`-up nm points to a closed `geo::LineString<f64>`.
fn coords_to_linestring(pts: &[CoordNm]) -> Option<LineString<f64>> {
    if pts.len() < 3 {
        return None;
    }
    let mut coords: Vec<Coord<f64>> = Vec::with_capacity(pts.len() + 1);
    for pt in pts {
        let c = Coord {
            x: pt.x as f64,
            y: pt.y as f64,
        };
        if coords.last() != Some(&c) {
            coords.push(c);
        }
    }
    if coords.len() < 3 {
        return None;
    }
    if coords.first() != coords.last() {
        coords.push(coords[0]);
    }
    Some(LineString::new(coords))
}

/// One knockout text's glyph union and the `bucket.areas` index range of its own emitted regions.
pub(crate) struct KnockoutEntry {
    pub glyph: MultiPolygon<f64>,
    pub own_areas: Range<usize>,
}

/// Orient a ring of `+Y`-up nm points (CCW if `ccw == true`, CW if `false`).
fn oriented_linestring(pts: &[CoordNm], ccw: bool) -> Option<LineString<f64>> {
    let ring = Ring2D::from_points_oriented(pts, ccw)?;
    coords_to_linestring(&ring.points)
}

/// Normalize one raw polygon (which may contain KiCad slit-connected holes or
/// multi-contour outer+holes with arbitrary winding) into clean simple `geo::Polygon`s.
#[must_use]
pub(crate) fn normalize_polygon_nm(outer: &[CoordNm], holes: &[Vec<CoordNm>]) -> MultiPolygon<f64> {
    let Some(ext) = oriented_linestring(outer, true) else {
        return MultiPolygon::new(Vec::new());
    };
    let ints: Vec<LineString<f64>> = holes
        .iter()
        .filter_map(|h| oriented_linestring(h, false))
        .collect();
    let poly = Polygon::new(ext, ints);
    let cleaned = unary_union([&poly]);
    MultiPolygon::new(
        cleaned
            .0
            .into_iter()
            .filter(|p| p.unsigned_area() >= MIN_AREA_NM2)
            .collect(),
    )
}

/// Build a rounded-cap capsule polygon around segment `p0 -> p1` in `+Y`-up nm.
#[must_use]
pub(crate) fn capsule_polygon_nm(p0: CoordNm, p1: CoordNm, radius_nm: f64) -> Option<Polygon<f64>> {
    if !radius_nm.is_finite() || radius_nm <= 0.0 {
        return None;
    }
    let x0 = p0.x as f64;
    let y0 = p0.y as f64;
    let x1 = p1.x as f64;
    let y1 = p1.y as f64;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = dx.hypot(dy);
    const CAP_STEPS: usize = 12;
    let mut coords: Vec<Coord<f64>> = Vec::with_capacity(CAP_STEPS * 2 + 3);
    if len < 1.0 {
        let steps = CAP_STEPS * 2;
        for i in 0..=steps {
            let ang = TAU * (i as f64) / (steps as f64);
            coords.push(Coord {
                x: x0 + radius_nm * ang.cos(),
                y: y0 + radius_nm * ang.sin(),
            });
        }
    } else {
        let base = dy.atan2(dx);
        for i in 0..=CAP_STEPS {
            let ang = base - FRAC_PI_2 + PI * (i as f64) / (CAP_STEPS as f64);
            coords.push(Coord {
                x: x1 + radius_nm * ang.cos(),
                y: y1 + radius_nm * ang.sin(),
            });
        }
        for i in 0..=CAP_STEPS {
            let ang = base + FRAC_PI_2 + PI * (i as f64) / (CAP_STEPS as f64);
            coords.push(Coord {
                x: x0 + radius_nm * ang.cos(),
                y: y0 + radius_nm * ang.sin(),
            });
        }
        if let Some(&first) = coords.first() {
            coords.push(first);
        }
    }
    Some(Polygon::new(LineString::new(coords), Vec::new()))
}

/// Convert a `geo::Polygon<f64>` in `+Y`-up nm into an `AreaShape::Region`.
#[must_use]
pub(crate) fn geo_polygon_to_region(poly: &Polygon<f64>) -> Option<AreaShape> {
    if poly.unsigned_area() < MIN_AREA_NM2 {
        return None;
    }
    let ext_pts: Vec<CoordNm> = poly
        .exterior()
        .coords()
        .map(|c| CoordNm::new(c.x.round() as i64, c.y.round() as i64))
        .collect();
    let outer = Ring2D::from_points_oriented(&ext_pts, true)?;
    let mut holes = Vec::with_capacity(poly.interiors().len());
    for hole_ls in poly.interiors() {
        let h_pts: Vec<CoordNm> = hole_ls
            .coords()
            .map(|c| CoordNm::new(c.x.round() as i64, c.y.round() as i64))
            .collect();
        if let Some(ring) = Ring2D::from_points_oriented(&h_pts, false) {
            holes.push(ring);
        }
    }
    Some(AreaShape::Region { outer, holes })
}

/// Build KiCad's rotated knockout box in `+Y`-up nm from `+Y`-down nm glyph points.
#[must_use]
pub(crate) fn build_knockout_hull_up_nm(
    points_down_nm: impl IntoIterator<Item = [i64; 2]>,
    frame_down_nm: KnockoutFrame,
    margin_nm: i64,
) -> Option<Polygon<f64>> {
    let corners_down = knockout_hull(points_down_nm, frame_down_nm, margin_nm).ok()??;
    if corners_down.len() < 3 {
        return None;
    }
    let pts_up: Vec<CoordNm> = corners_down
        .into_iter()
        .map(|[x, y]| CoordNm::new(x, -y))
        .collect();
    let ring = Ring2D::from_points_oriented(&pts_up, true)?;
    let ls = coords_to_linestring(&ring.points)?;
    Some(Polygon::new(ls, Vec::new()))
}

/// Emit `hull \ glyph_union` as clean `FabArea` regions (including interior counter islands),
/// returning the `bucket.areas` index range of the newly emitted regions if non-empty.
pub(crate) fn emit_knockout_regions(
    hull: &Polygon<f64>,
    glyph_union: &MultiPolygon<f64>,
    kind: AreaKind,
    component: Option<&str>,
    source: Option<&str>,
    bucket: &mut FabLayerItems,
) -> Option<Range<usize>> {
    let start = bucket.areas.len();
    let result = MultiPolygon::new(vec![hull.clone()]).difference(glyph_union);
    for poly in &result.0 {
        if let Some(shape) = geo_polygon_to_region(poly) {
            bucket.areas.push(FabArea {
                kind,
                shape,
                placement: Placement2D::identity(),
                net: None,
                component: component.map(str::to_owned),
                source: source.map(str::to_owned),
            });
        }
    }
    let end = bucket.areas.len();
    (end > start).then_some(start..end)
}

fn rects_overlap(a: Rect<f64>, b: Rect<f64>) -> bool {
    a.max().x >= b.min().x
        && a.min().x <= b.max().x
        && a.max().y >= b.min().y
        && a.min().y <= b.max().y
}

fn area_to_multipolygon(area: &FabArea) -> MultiPolygon<f64> {
    match &area.shape {
        AreaShape::Region { outer, holes } => {
            let ext: Vec<CoordNm> = outer
                .flatten_polygon(24)
                .into_iter()
                .map(|p| area.placement.transform(p.x as f64, p.y as f64))
                .collect();
            let hole_vecs: Vec<Vec<CoordNm>> = holes
                .iter()
                .map(|h| {
                    h.flatten_polygon(24)
                        .into_iter()
                        .map(|p| area.placement.transform(p.x as f64, p.y as f64))
                        .collect()
                })
                .collect();
            normalize_polygon_nm(&ext, &hole_vecs)
        }
        other => {
            let pts = shape_to_board_polygon(other, area.placement);
            normalize_polygon_nm(&pts, &[])
        }
    }
}

fn area_approx_bbox(area: &FabArea) -> Option<Rect<f64>> {
    match &area.shape {
        AreaShape::Region { outer, .. } => {
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for p in outer.flatten_polygon(24) {
                let tp = area.placement.transform(p.x as f64, p.y as f64);
                let (x, y) = (tp.x as f64, tp.y as f64);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            (min_x <= max_x && min_y <= max_y)
                .then(|| Rect::new(Coord { x: min_x, y: min_y }, Coord { x: max_x, y: max_y }))
        }
        AreaShape::Disk { radius } => {
            let cx = area.placement.tx as f64;
            let cy = area.placement.ty as f64;
            let r = (*radius as f64).abs();
            Some(Rect::new(
                Coord {
                    x: cx - r,
                    y: cy - r,
                },
                Coord {
                    x: cx + r,
                    y: cy + r,
                },
            ))
        }
        other => {
            let pts = shape_to_board_polygon(other, area.placement);
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for p in pts {
                let (x, y) = (p.x as f64, p.y as f64);
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            (min_x <= max_x && min_y <= max_y)
                .then(|| Rect::new(Coord { x: min_x, y: min_y }, Coord { x: max_x, y: max_y }))
        }
    }
}

fn stroke_approx_bbox(stroke: &FabStroke) -> Option<Rect<f64>> {
    let radius = (stroke.width as f64) * 0.5;
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    match stroke.path {
        StrokePath::Line { start, end } => {
            let min_x = (start.x.min(end.x) as f64) - radius;
            let min_y = (start.y.min(end.y) as f64) - radius;
            let max_x = (start.x.max(end.x) as f64) + radius;
            let max_y = (start.y.max(end.y) as f64) + radius;
            Some(Rect::new(
                Coord { x: min_x, y: min_y },
                Coord { x: max_x, y: max_y },
            ))
        }
        StrokePath::Arc { start, center, .. } => {
            let r = ((start.x - center.x) as f64).hypot((start.y - center.y) as f64) + radius;
            let cx = center.x as f64;
            let cy = center.y as f64;
            Some(Rect::new(
                Coord {
                    x: cx - r,
                    y: cy - r,
                },
                Coord {
                    x: cx + r,
                    y: cy + r,
                },
            ))
        }
        StrokePath::FullCircle { center, radius: cr } => {
            let r = (cr as f64).abs() + radius;
            let cx = center.x as f64;
            let cy = center.y as f64;
            Some(Rect::new(
                Coord {
                    x: cx - r,
                    y: cy - r,
                },
                Coord {
                    x: cx + r,
                    y: cy + r,
                },
            ))
        }
    }
}

fn stroke_to_multipolygon(stroke: &FabStroke) -> Option<MultiPolygon<f64>> {
    let radius = (stroke.width as f64) * 0.5;
    if radius <= 0.0 {
        return None;
    }
    let mut capsules: Vec<Polygon<f64>> = Vec::new();
    match stroke.path {
        StrokePath::Line { start, end } => {
            if let Some(cap) = capsule_polygon_nm(start, end, radius) {
                capsules.push(cap);
            }
        }
        StrokePath::Arc {
            start,
            end,
            center,
            ccw,
            ..
        } => {
            let r = ((start.x - center.x) as f64).hypot((start.y - center.y) as f64);
            if r < 1.0 {
                if let Some(cap) = capsule_polygon_nm(start, end, radius) {
                    capsules.push(cap);
                }
            } else {
                let a0 = ((start.y - center.y) as f64).atan2((start.x - center.x) as f64);
                let a1 = ((end.y - center.y) as f64).atan2((end.x - center.x) as f64);
                let mut sweep = if ccw { a1 - a0 } else { a0 - a1 };
                while sweep <= 0.0 {
                    sweep += TAU;
                }
                let steps = ((sweep / (TAU / 32.0)).ceil() as usize).clamp(4, 64);
                let mut prev = start;
                for i in 1..=steps {
                    let frac = (i as f64) / (steps as f64);
                    let ang = if ccw {
                        a0 + sweep * frac
                    } else {
                        a0 - sweep * frac
                    };
                    let cur = if i == steps {
                        end
                    } else {
                        CoordNm::new(
                            center.x + (r * ang.cos()).round() as i64,
                            center.y + (r * ang.sin()).round() as i64,
                        )
                    };
                    if let Some(cap) = capsule_polygon_nm(prev, cur, radius) {
                        capsules.push(cap);
                    }
                    prev = cur;
                }
            }
        }
        StrokePath::FullCircle { center, radius: cr } => {
            let r = cr as f64;
            let steps = 32usize;
            let mut prev = CoordNm::new(center.x + cr, center.y);
            for i in 1..=steps {
                let ang = TAU * (i as f64) / (steps as f64);
                let cur = CoordNm::new(
                    center.x + (r * ang.cos()).round() as i64,
                    center.y + (r * ang.sin()).round() as i64,
                );
                if let Some(cap) = capsule_polygon_nm(prev, cur, radius) {
                    capsules.push(cap);
                }
                prev = cur;
            }
        }
    }
    if capsules.is_empty() {
        return None;
    }
    let mp = unary_union(capsules.iter());
    Some(mp)
}

fn area_kind_for_stroke(kind: StrokeKind) -> AreaKind {
    match kind {
        StrokeKind::Route | StrokeKind::Virtual => AreaKind::Region,
        StrokeKind::TextStroke => AreaKind::TextOutline,
        StrokeKind::SolderMaskText => AreaKind::SolderMaskText,
        StrokeKind::PasteText => AreaKind::PasteText,
    }
}

/// Subtract knockout glyph shapes from any overlapping solid areas or strokes on
/// the same layer so knockout text placed over a solid `gr_rect`/`gr_poly`/filled
/// `zone` or thick graphic stroke punches cleanly through across Gerber, IPC-2581,
/// SVG, `pcb-svg`, `toon`, and 3D exports.
pub(crate) fn apply_knockout_glyph_subtractions(
    buckets: &mut HashMap<String, FabLayerItems>,
    knockout_glyphs: &HashMap<String, Vec<KnockoutEntry>>,
) {
    for (fab_key, glyph_list) in knockout_glyphs {
        if glyph_list.is_empty() {
            continue;
        }
        let Some(bucket) = buckets.get_mut(fab_key) else {
            continue;
        };
        let glyph_entries: Vec<(Rect<f64>, &KnockoutEntry)> = glyph_list
            .iter()
            .filter_map(|entry| entry.glyph.bounding_rect().map(|bb| (bb, entry)))
            .collect();
        if glyph_entries.is_empty() {
            continue;
        }

        let mut updated_areas: Vec<FabArea> = Vec::with_capacity(bucket.areas.len());
        for (area_idx, area) in std::mem::take(&mut bucket.areas).into_iter().enumerate() {
            let Some(abbox) = area_approx_bbox(&area) else {
                updated_areas.push(area);
                continue;
            };
            let overlapping: Vec<&Polygon<f64>> = glyph_entries
                .iter()
                .filter(|(gbb, entry)| {
                    !entry.own_areas.contains(&area_idx) && rects_overlap(abbox, *gbb)
                })
                .flat_map(|(_, entry)| entry.glyph.0.iter())
                .collect();
            if overlapping.is_empty() {
                updated_areas.push(area);
                continue;
            }
            let local_glyphs = unary_union(overlapping);
            let area_mp = area_to_multipolygon(&area);
            if area_mp.unsigned_area() < MIN_AREA_NM2
                || area_mp.intersection(&local_glyphs).unsigned_area() < MIN_AREA_NM2
            {
                updated_areas.push(area);
                continue;
            }
            let diff = area_mp.difference(&local_glyphs);
            for poly in &diff.0 {
                if let Some(shape) = geo_polygon_to_region(poly) {
                    updated_areas.push(FabArea {
                        kind: area.kind,
                        shape,
                        placement: Placement2D::identity(),
                        net: area.net.clone(),
                        component: area.component.clone(),
                        source: area.source.clone(),
                    });
                }
            }
        }

        let mut updated_strokes: Vec<FabStroke> = Vec::with_capacity(bucket.strokes.len());
        for stroke in std::mem::take(&mut bucket.strokes) {
            let Some(sbbox) = stroke_approx_bbox(&stroke) else {
                updated_strokes.push(stroke);
                continue;
            };
            let overlapping: Vec<&Polygon<f64>> = glyph_entries
                .iter()
                .filter(|(gbb, _)| rects_overlap(sbbox, *gbb))
                .flat_map(|(_, entry)| entry.glyph.0.iter())
                .collect();
            if overlapping.is_empty() {
                updated_strokes.push(stroke);
                continue;
            }
            let Some(stroke_mp) = stroke_to_multipolygon(&stroke) else {
                updated_strokes.push(stroke);
                continue;
            };
            let local_glyphs = unary_union(overlapping);
            if stroke_mp.intersection(&local_glyphs).unsigned_area() < MIN_AREA_NM2 {
                updated_strokes.push(stroke);
                continue;
            }
            let diff = stroke_mp.difference(&local_glyphs);
            let area_kind = area_kind_for_stroke(stroke.kind);
            for poly in &diff.0 {
                if let Some(shape) = geo_polygon_to_region(poly) {
                    updated_areas.push(FabArea {
                        kind: area_kind,
                        shape,
                        placement: Placement2D::identity(),
                        net: stroke.net.clone(),
                        component: stroke.component.clone(),
                        source: stroke.source.clone(),
                    });
                }
            }
        }
        bucket.areas = updated_areas;
        bucket.strokes = updated_strokes;
    }
}
