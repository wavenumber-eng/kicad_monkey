//! Filled zone polygon lowering.

use crate::geom::{AreaKind, AreaShape, FabArea, FabLayerItems, Placement2D, Ring2D, pt_up};
use crate::layer_map::LayerMap;
use kicad_monkey_core::pcb::PcbZone;
use std::collections::HashMap;

/// Emit cached filled polygons of one non-keepout zone onto their canonical FabView layers.
pub fn emit_zone(
    zone: &PcbZone,
    net: Option<&str>,
    component: Option<&str>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    if zone.keepout.is_some() {
        return;
    }
    let fallback_layer = zone.layers.first().map(String::as_str).unwrap_or("");
    for fp_poly in &zone.filled_polygons {
        let klayer = if fp_poly.layer.is_empty() {
            fallback_layer
        } else {
            fp_poly.layer.as_str()
        };
        if klayer == "Edge.Cuts" {
            continue;
        }
        let Some(fab_key) = layer_map.fab_key(klayer) else {
            continue;
        };
        let pts: Vec<_> = fp_poly.points.iter().map(|p| pt_up(p.x, p.y)).collect();
        let Some(ring) = Ring2D::from_points_oriented(&pts, true) else {
            continue;
        };
        let is_cu = klayer.ends_with(".Cu");
        buckets
            .entry(fab_key.to_owned())
            .or_default()
            .areas
            .push(FabArea {
                kind: if is_cu {
                    AreaKind::PolygonCopper
                } else {
                    AreaKind::Region
                },
                shape: AreaShape::Region {
                    outer: ring,
                    holes: Vec::new(),
                },
                placement: Placement2D::identity(),
                net: if is_cu { net.map(str::to_owned) } else { None },
                component: component.map(str::to_owned),
                source: zone.uuid.clone(),
            });
    }
}
