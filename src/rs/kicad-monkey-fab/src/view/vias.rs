//! Via copper lands and solder-mask tenting openings.

use crate::geom::{
    AreaShape, FabLand, FabLayerItems, LandKind, LandRole, Placement2D, mm_to_nm, pt_up,
};
use crate::layer_map::LayerMap;
use kicad_monkey_core::pcb::{PcbFrontBackOptionalBool, PcbVia};
use std::collections::HashMap;

/// Emit copper lands and untented solder-mask openings for one via.
pub fn emit_via(
    via: &PcbVia,
    setup_tenting: Option<&PcbFrontBackOptionalBool>,
    flashed_cu: Option<&[String]>,
    net: Option<&str>,
    board_mask_clearance_mm: f64,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    let center = pt_up(via.at_x, via.at_y);
    let radius = (mm_to_nm(via.size) / 2).max(1);
    let placement = Placement2D::translate(center.x, center.y);
    let disk = AreaShape::Disk { radius };

    let flashed: Vec<String> = match flashed_cu {
        Some(list) => list.to_vec(),
        None => layer_map.copper_span(&via.layers),
    };

    for klayer in &flashed {
        let Some(fab_key) = layer_map.fab_key(klayer) else {
            continue;
        };
        buckets
            .entry(fab_key.to_owned())
            .or_default()
            .lands
            .push(FabLand {
                kind: LandKind::ViaLand,
                role: LandRole::Via,
                shape: disk.clone(),
                placement,
                net: net.map(str::to_owned),
                component: None,
                pin: None,
                source: via.uuid.clone(),
            });
    }

    let (open_front, open_back) = via_tenting_open_sides(via, setup_tenting);
    if open_front || open_back {
        let mask_r = (radius + mm_to_nm(board_mask_clearance_mm)).max(1);
        let mask_disk = AreaShape::Disk { radius: mask_r };
        if open_front && flashed.iter().any(|l| l == "F.Cu") {
            buckets
                .entry("TOPSOLDER".to_owned())
                .or_default()
                .lands
                .push(FabLand {
                    kind: LandKind::MaskLand,
                    role: LandRole::Via,
                    shape: mask_disk.clone(),
                    placement,
                    net: None,
                    component: None,
                    pin: None,
                    source: via.uuid.clone(),
                });
        }
        if open_back && flashed.iter().any(|l| l == "B.Cu") {
            buckets
                .entry("BOTTOMSOLDER".to_owned())
                .or_default()
                .lands
                .push(FabLand {
                    kind: LandKind::MaskLand,
                    role: LandRole::Via,
                    shape: mask_disk,
                    placement,
                    net: None,
                    component: None,
                    pin: None,
                    source: via.uuid.clone(),
                });
        }
    }
}

/// Return `(open_front, open_back)` solder-mask opening flags for a KiCad via,
/// inheriting board-level `(setup (tenting ...))` defaults when per-via flags are unset.
#[must_use]
pub fn via_tenting_open_sides(
    via: &PcbVia,
    setup_tenting: Option<&PcbFrontBackOptionalBool>,
) -> (bool, bool) {
    let front = via
        .tenting
        .as_ref()
        .and_then(|t| t.front)
        .or_else(|| setup_tenting.and_then(|t| t.front));
    let back = via
        .tenting
        .as_ref()
        .and_then(|t| t.back)
        .or_else(|| setup_tenting.and_then(|t| t.back));
    (front == Some(false), back == Some(false))
}
