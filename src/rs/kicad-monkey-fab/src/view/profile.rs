//! Board profile (`Edge.Cuts`) loop chaining with a 200 um spatial grid index.

use crate::geom::{CoordNm, FabProfile, Ring2D, RingSeg, circle_from_3pts, pt_up};
use geo::{Contains, Coord, Intersects, LineString, Polygon as GeoPolygon};
use kicad_monkey_core::pcb::{PcbFootprint, PcbFootprintGraphic, PcbGraphic, PcbGraphicKind};
use std::collections::HashMap;

const TOL_NM: i64 = 100_000;
const CELL_NM: i64 = 200_000;

#[derive(Clone, Copy)]
struct OpenSeg {
    p0: CoordNm,
    p1: CoordNm,
    center: Option<CoordNm>,
    ccw: bool,
}

/// Build the board's closed outer boundary (CCW) and interior cutouts (CW) from `Edge.Cuts`.
#[must_use]
pub fn build_profile(
    board_graphics: &[PcbGraphic],
    fp_graphics: &[PcbFootprintGraphic],
    footprints: &[PcbFootprint],
) -> Option<FabProfile> {
    let mut rings: Vec<Ring2D> = Vec::new();
    let mut open_segs: Vec<OpenSeg> = Vec::new();

    for g in board_graphics {
        if is_edge_cuts(g) {
            collect_edge_graphic(g, None, &mut rings, &mut open_segs);
        }
    }
    for fpg in fp_graphics {
        if is_edge_cuts(&fpg.graphic) {
            let fp = footprints.get(fpg.footprint_index);
            collect_edge_graphic(&fpg.graphic, fp, &mut rings, &mut open_segs);
        }
    }

    chain_open_segments(&open_segs, &mut rings);
    if rings.is_empty() {
        return None;
    }

    let mut scored: Vec<(f64, GeoPolygon<f64>, Ring2D)> = Vec::new();
    for ring in rings {
        let area = ring.signed_area().abs();
        if area <= 1.0 {
            continue;
        }
        let poly = ring_to_geo_polygon(&ring);
        scored.push((area, poly, ring));
    }
    if scored.is_empty() {
        return None;
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut iter = scored.into_iter();
    let (_, outer_poly, outer_ring) = iter.next()?;
    let outer = outer_ring.ensure_orientation(true);
    let mut cutouts = Vec::new();
    for (_, poly, ring) in iter {
        if outer_poly.contains(&poly) || outer_poly.intersects(&poly) {
            cutouts.push(ring.ensure_orientation(false));
        }
    }
    Some(FabProfile { outer, cutouts })
}

fn is_edge_cuts(g: &PcbGraphic) -> bool {
    if g.layer.as_deref() == Some("Edge.Cuts") {
        return true;
    }
    g.layers
        .as_ref()
        .is_some_and(|ls| ls.iter().any(|l| l == "Edge.Cuts"))
}

fn collect_edge_graphic(
    g: &PcbGraphic,
    fp: Option<&PcbFootprint>,
    rings: &mut Vec<Ring2D>,
    open_segs: &mut Vec<OpenSeg>,
) {
    let xf = |x: f64, y: f64| -> CoordNm {
        match fp {
            Some(owner) => {
                let (bx, by) = owner.map_local_mm(x, y);
                pt_up(bx, by)
            }
            None => pt_up(x, y),
        }
    };
    match g.kind {
        PcbGraphicKind::Line => {
            if let (Some(s), Some(e)) = (g.start, g.end) {
                let p0 = xf(s.x, s.y);
                let p1 = xf(e.x, e.y);
                if p0 != p1 {
                    open_segs.push(OpenSeg {
                        p0,
                        p1,
                        center: None,
                        ccw: false,
                    });
                }
            }
        }
        PcbGraphicKind::Arc => {
            if let (Some(s), Some(m), Some(e)) = (g.start, g.mid, g.end) {
                let p0 = xf(s.x, s.y);
                let pm = xf(m.x, m.y);
                let p1 = xf(e.x, e.y);
                if p0 != p1 {
                    let circ = circle_from_3pts(
                        (p0.x as f64, p0.y as f64),
                        (pm.x as f64, pm.y as f64),
                        (p1.x as f64, p1.y as f64),
                    );
                    let (center, ccw) = match circ {
                        Some(((cx, cy), _, ccw)) => (
                            Some(CoordNm::new(cx.round() as i64, cy.round() as i64)),
                            ccw,
                        ),
                        None => (None, false),
                    };
                    open_segs.push(OpenSeg {
                        p0,
                        p1,
                        center,
                        ccw,
                    });
                }
            }
        }
        PcbGraphicKind::Circle => {
            if let (Some(c_mm), Some(e_mm)) = (g.center, g.end) {
                let c = xf(c_mm.x, c_mm.y);
                let e = xf(e_mm.x, e_mm.y);
                let r = ((e.x - c.x) as f64).hypot((e.y - c.y) as f64).round() as i64;
                if r > 0 {
                    rings.push(Ring2D {
                        points: vec![CoordNm::new(c.x + r, c.y), CoordNm::new(c.x - r, c.y)],
                        segs: vec![
                            RingSeg::Arc {
                                center: c,
                                ccw: true,
                                major: false,
                            },
                            RingSeg::Arc {
                                center: c,
                                ccw: true,
                                major: false,
                            },
                        ],
                    });
                }
            }
        }
        PcbGraphicKind::Ellipse | PcbGraphicKind::EllipseArc => {
            collect_edge_ellipse(g, &xf, rings, open_segs);
        }
        PcbGraphicKind::Rect => {
            if let (Some(s), Some(e)) = (g.start, g.end) {
                let corners = [xf(s.x, s.y), xf(e.x, s.y), xf(e.x, e.y), xf(s.x, e.y)];
                if let Some(ring) = Ring2D::from_points_oriented(&corners, true) {
                    rings.push(ring);
                }
            }
        }
        PcbGraphicKind::Poly => {
            let pts: Vec<CoordNm> = g.points.iter().map(|p| xf(p.x, p.y)).collect();
            if let Some(ring) = Ring2D::from_points_oriented(&pts, true) {
                rings.push(ring);
            }
        }
        _ => {}
    }
}

fn collect_edge_ellipse(
    g: &PcbGraphic,
    xf: &impl Fn(f64, f64) -> CoordNm,
    rings: &mut Vec<Ring2D>,
    open_segs: &mut Vec<OpenSeg>,
) {
    let Some(c_mm) = g.center else {
        return;
    };
    let (start_deg, end_deg) = if g.kind == PcbGraphicKind::EllipseArc {
        (
            Some(g.start_angle.unwrap_or(0.0)),
            Some(g.end_angle.unwrap_or(90.0)),
        )
    } else {
        (None, None)
    };
    let pts_mm = kicad_monkey_core::ellipse_math::sample_ellipse_points_mm(
        c_mm.x,
        c_mm.y,
        g.major_radius.unwrap_or(0.0),
        g.minor_radius.unwrap_or(0.0),
        g.rotation_angle.unwrap_or(0.0),
        start_deg,
        end_deg,
        0.01,
        48,
    );
    let pts: Vec<CoordNm> = pts_mm.iter().map(|p| xf(p[0], p[1])).collect();
    if g.kind == PcbGraphicKind::Ellipse {
        if pts.len() >= 4
            && let Some(ring) = Ring2D::from_points_oriented(&pts[..pts.len() - 1], true)
        {
            rings.push(ring);
        }
        return;
    }
    for win in pts.windows(2) {
        if win[0] != win[1] {
            open_segs.push(OpenSeg {
                p0: win[0],
                p1: win[1],
                center: None,
                ccw: false,
            });
        }
    }
}

fn chain_open_segments(open_segs: &[OpenSeg], rings: &mut Vec<Ring2D>) {
    if open_segs.len() < 2 {
        return;
    }
    let mut grid: HashMap<(i64, i64), Vec<(usize, bool)>> = HashMap::new();
    for (j, seg) in open_segs.iter().enumerate() {
        grid.entry((seg.p0.x.div_euclid(CELL_NM), seg.p0.y.div_euclid(CELL_NM)))
            .or_default()
            .push((j, false));
        grid.entry((seg.p1.x.div_euclid(CELL_NM), seg.p1.y.div_euclid(CELL_NM)))
            .or_default()
            .push((j, true));
    }

    let mut used = vec![false; open_segs.len()];
    for start_idx in 0..open_segs.len() {
        if used[start_idx] {
            continue;
        }
        used[start_idx] = true;
        let first = open_segs[start_idx];
        let mut chain = vec![first];
        let loop_start = first.p0;
        let mut cur_end = first.p1;
        let mut closed = false;

        loop {
            if chain.len() >= 2 && close_enough(cur_end, loop_start) {
                closed = true;
                break;
            }
            let Some((best_idx, best_rev)) = find_next_seg(cur_end, open_segs, &used, &grid) else {
                break;
            };
            used[best_idx] = true;
            let seg = open_segs[best_idx];
            if best_rev {
                chain.push(OpenSeg {
                    p0: seg.p1,
                    p1: seg.p0,
                    center: seg.center,
                    ccw: !seg.ccw,
                });
                cur_end = seg.p0;
            } else {
                chain.push(seg);
                cur_end = seg.p1;
            }
        }

        if closed && chain.len() >= 2 {
            let points = chain.iter().map(|s| s.p0).collect();
            let segs = chain
                .iter()
                .map(|s| match s.center {
                    Some(center) => RingSeg::Arc {
                        center,
                        ccw: s.ccw,
                        major: false,
                    },
                    None => RingSeg::Line,
                })
                .collect();
            rings.push(Ring2D { points, segs });
        }
    }
}

fn find_next_seg(
    cur_end: CoordNm,
    open_segs: &[OpenSeg],
    used: &[bool],
    grid: &HashMap<(i64, i64), Vec<(usize, bool)>>,
) -> Option<(usize, bool)> {
    let gx = cur_end.x.div_euclid(CELL_NM);
    let gy = cur_end.y.div_euclid(CELL_NM);
    let mut best: Option<(usize, bool, i64)> = None;
    for dx in -1..=1 {
        for dy in -1..=1 {
            let Some(bucket) = grid.get(&(gx + dx, gy + dy)) else {
                continue;
            };
            for &(j, is_end) in bucket {
                if used[j] {
                    continue;
                }
                let pt = if is_end {
                    open_segs[j].p1
                } else {
                    open_segs[j].p0
                };
                let dist = (cur_end.x - pt.x).abs().max((cur_end.y - pt.y).abs());
                if dist <= TOL_NM && best.is_none_or(|(_, _, bd)| dist < bd) {
                    best = Some((j, is_end, dist));
                }
            }
        }
    }
    best.map(|(j, rev, _)| (j, rev))
}

fn close_enough(a: CoordNm, b: CoordNm) -> bool {
    (a.x - b.x).abs() <= TOL_NM && (a.y - b.y).abs() <= TOL_NM
}

fn ring_to_geo_polygon(ring: &Ring2D) -> GeoPolygon<f64> {
    let coords: Vec<Coord<f64>> = ring
        .flatten_polygon(24)
        .into_iter()
        .map(|p| Coord {
            x: p.x as f64,
            y: p.y as f64,
        })
        .collect();
    GeoPolygon::new(LineString::from(coords), Vec::new())
}
