//! KiCad v11 extruded 3D body lowering into canonical `+Y`-up nm [`FabExtrudedBody`] islands.

use crate::geom::{CoordNm, FabComponent, Ring2D, mm_to_nm, pt_up};
use crate::pose::FabExtrudedBody;
use geo::{BooleanOps, Coord, LineString, MultiPolygon, Polygon};
use kicad_monkey_core::extruded_outline::{
    extract_extruded_local_contours, extruded_color_rgba, extruded_z_span_mm,
    transform_local_to_board_mm,
};
use kicad_monkey_core::pcb::{
    PcbExtrudedModel, PcbFootprint, PcbFootprintGraphic, PcbGraphic, PcbPad,
};
use std::collections::HashMap;

/// Build all canonical board-space extruded 3D body islands from parsed KiCad extruded models.
#[must_use]
pub fn build_extruded_bodies(
    footprints: &[PcbFootprint],
    components: &[FabComponent],
    fp_graphics: &[PcbFootprintGraphic],
    pads: &[PcbPad],
    extruded_models: &[PcbExtrudedModel],
) -> Vec<FabExtrudedBody> {
    if extruded_models.is_empty() {
        return Vec::new();
    }
    let mut graphics_by_fp: HashMap<usize, Vec<&PcbGraphic>> = HashMap::new();
    for fpg in fp_graphics {
        graphics_by_fp
            .entry(fpg.footprint_index)
            .or_default()
            .push(&fpg.graphic);
    }
    let mut pads_by_fp: HashMap<usize, Vec<&PcbPad>> = HashMap::new();
    for pad in pads {
        pads_by_fp.entry(pad.footprint_index).or_default().push(pad);
    }

    let mut out = Vec::new();
    for model in extruded_models {
        let (Some(fp), Some(comp)) = (
            footprints.get(model.footprint_index),
            components.get(model.footprint_index),
        ) else {
            continue;
        };
        let graphics = graphics_by_fp
            .get(&model.footprint_index)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let fp_pads = pads_by_fp
            .get(&model.footprint_index)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let contours = extract_extruded_local_contours(fp, graphics, fp_pads, model);
        if contours.polygons.is_empty() {
            continue;
        }
        let islands = union_board_polygons_nm(&contours.polygons, fp, model);
        if islands.is_empty() {
            continue;
        }
        let [standoff_mm, height_mm] = extruded_z_span_mm(model);
        let standoff_nm = mm_to_nm(standoff_mm);
        let height_nm = mm_to_nm(height_mm).max(standoff_nm);
        let color_rgba = extruded_color_rgba(model);
        let hidden = model.hidden == Some(true);
        for (outer, holes) in islands {
            out.push(FabExtrudedBody {
                component_id: comp.id.clone(),
                side: comp.side,
                outer,
                holes,
                standoff_nm,
                height_nm,
                color_rgba,
                hidden,
            });
        }
    }
    out
}

fn union_board_polygons_nm(
    local_polys: &[Vec<[f64; 2]>],
    fp: &PcbFootprint,
    model: &PcbExtrudedModel,
) -> Vec<(Ring2D, Vec<Ring2D>)> {
    let mut acc: Option<MultiPolygon<f64>> = None;
    for ring in local_polys {
        let Some(poly) = board_geo_polygon(ring, fp, model) else {
            continue;
        };
        let single = MultiPolygon::new(vec![poly]);
        acc = Some(match acc {
            Some(prev) => prev.union(&single),
            None => single,
        });
    }
    let Some(merged) = acc else {
        return Vec::new();
    };
    let mut islands = Vec::new();
    for poly in merged.0 {
        let Some(outer) = linestring_to_ring(&poly.exterior().0, true) else {
            continue;
        };
        let holes: Vec<Ring2D> = poly
            .interiors()
            .iter()
            .filter_map(|h| linestring_to_ring(&h.0, false))
            .collect();
        islands.push((outer, holes));
    }
    islands
}

fn board_geo_polygon(
    local_ring: &[[f64; 2]],
    fp: &PcbFootprint,
    model: &PcbExtrudedModel,
) -> Option<Polygon<f64>> {
    if local_ring.len() < 3 {
        return None;
    }
    let mut coords: Vec<Coord<f64>> = local_ring
        .iter()
        .map(|&[lx, ly]| {
            let [bx, by] = transform_local_to_board_mm(lx, ly, fp, model);
            let p = pt_up(bx, by);
            Coord {
                x: p.x as f64,
                y: p.y as f64,
            }
        })
        .collect();
    if let Some(&first) = coords.first()
        && coords.last() != Some(&first)
    {
        coords.push(first);
    }
    if coords.len() < 4 {
        return None;
    }
    Some(Polygon::new(LineString::new(coords), Vec::new()))
}

fn linestring_to_ring(coords: &[Coord<f64>], ccw: bool) -> Option<Ring2D> {
    let pts: Vec<CoordNm> = coords
        .iter()
        .map(|c| CoordNm::new(c.x.round() as i64, c.y.round() as i64))
        .collect();
    Ring2D::from_points_oriented(&pts, ccw)
}
