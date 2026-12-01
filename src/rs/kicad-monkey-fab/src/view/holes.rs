//! Drill pair and hole/slot lowering for pads and vias.

use crate::geom::{CoordNm, FabDrillPair, FabHole, mm_to_nm, pt_up};
use crate::layer_map::LayerMap;
use kicad_monkey_core::pcb::{PcbFootprint, PcbHoleShape, PcbPad, PcbVia};
use std::collections::HashMap;

/// Build drill pairs and all pad/via holes (round + routed oval slots).
#[allow(
    clippy::too_many_lines,
    reason = "drill-pair registration and pad/via hole lowering share one mutable pair allocator"
)]
#[must_use]
pub fn build_holes_and_pairs(
    footprints: &[PcbFootprint],
    comp_ids: &[&str],
    pads: &[PcbPad],
    vias: &[PcbVia],
    net_names: &HashMap<i64, String>,
    layer_map: &LayerMap,
) -> (Vec<FabDrillPair>, Vec<FabHole>) {
    let mut pair_map: HashMap<(String, String, bool), usize> = HashMap::new();
    let mut pairs: Vec<FabDrillPair> = Vec::new();
    let mut holes: Vec<FabHole> = Vec::new();

    let mut ensure_pair = |start: &str, end: &str, is_micro: bool| -> usize {
        let key = (start.to_owned(), end.to_owned(), is_micro);
        if let Some(&pid) = pair_map.get(&key) {
            return pid;
        }
        let pid = pairs.len() + 1;
        pairs.push(FabDrillPair {
            id: pid,
            is_micro,
            start_key: start.to_owned(),
            end_key: end.to_owned(),
        });
        pair_map.insert(key, pid);
        pid
    };

    for (p_idx, pad) in pads.iter().enumerate() {
        let Some(drill) = pad.drill.as_ref() else {
            continue;
        };
        if drill.width <= 0.0 {
            continue;
        }
        let Some(fp) = footprints.get(pad.footprint_index) else {
            continue;
        };
        let raw_w = drill.width;
        let raw_h = drill.height.unwrap_or(drill.width);
        let is_oval = drill.shape == PcbHoleShape::Oval || (raw_w - raw_h).abs() > 1e-4;
        let (dw_mm, dh_mm) = if fp.is_unit_scale() {
            (raw_w, raw_h)
        } else if is_oval {
            let (lsx, lsy) = fp.conjugate_pad_scale(pad.angle - fp.angle.unwrap_or(0.0));
            (raw_w * lsx, raw_h * lsy)
        } else {
            let lin = fp.linear_scale();
            (raw_w * lin, raw_h * lin)
        };
        let (px_mm, py_mm) = fp.map_local_mm(pad.at_x, pad.at_y);
        let center = pt_up(px_mm, py_mm);
        let (diameter, slot_rout) = if is_oval {
            let w_nm = mm_to_nm(dw_mm).max(1);
            let h_nm = mm_to_nm(dh_mm).max(1);
            let (slot_angle, half_span, tool) = if w_nm >= h_nm {
                (pad.angle, (w_nm - h_nm) as f64 / 2.0, h_nm)
            } else {
                (pad.angle + 90.0, (h_nm - w_nm) as f64 / 2.0, w_nm)
            };
            let (s, c) = slot_angle.to_radians().sin_cos();
            let dx = (half_span * c).round() as i64;
            let dy = (half_span * s).round() as i64;
            (
                tool,
                Some((
                    CoordNm::new(center.x - dx, center.y - dy),
                    CoordNm::new(center.x + dx, center.y + dy),
                )),
            )
        } else {
            (mm_to_nm(dw_mm).max(1), None)
        };
        let plated = !pad.kind.eq_ignore_ascii_case("np_thru_hole");
        let pair_id = ensure_pair("TOP", "BOTTOM", false);
        let net = if plated {
            resolve_net(pad.net.ordinal, pad.net.name.as_deref(), net_names)
        } else {
            None
        };
        let ref_des = fp.reference.as_deref().unwrap_or("FP");
        let comp_id = comp_ids
            .get(pad.footprint_index)
            .copied()
            .filter(|s| !s.is_empty());
        let pin = (!pad.number.trim().is_empty()).then(|| pad.number.trim().to_owned());
        holes.push(FabHole {
            id: format!("pad-hole:{ref_des}:{}:{p_idx}", pad.number),
            center,
            diameter,
            plated,
            drill_pair: pair_id,
            is_via: false,
            slot_rout,
            net,
            component: comp_id.map(str::to_owned),
            pin,
            source: pad.uuid.clone(),
        });
    }

    for (v_idx, via) in vias.iter().enumerate() {
        if via.drill <= 0.0 {
            continue;
        }
        let diameter = mm_to_nm(via.drill).max(1);
        let center = pt_up(via.at_x, via.at_y);
        let span = layer_map.copper_span(&via.layers);
        let s_key = span
            .first()
            .and_then(|l| layer_map.fab_key(l))
            .unwrap_or("TOP");
        let e_key = span
            .last()
            .and_then(|l| layer_map.fab_key(l))
            .unwrap_or("BOTTOM");
        let is_micro = via.via_type.as_deref() == Some("micro");
        let pair_id = ensure_pair(s_key, e_key, is_micro);
        let net = resolve_net(via.net.ordinal, via.net.name.as_deref(), net_names);
        holes.push(FabHole {
            id: format!("via-hole:{v_idx}"),
            center,
            diameter,
            plated: true,
            drill_pair: pair_id,
            is_via: true,
            slot_rout: None,
            net,
            component: None,
            pin: None,
            source: via.uuid.clone(),
        });
    }

    (pairs, holes)
}

pub(crate) fn resolve_net(
    ordinal: Option<i64>,
    name: Option<&str>,
    net_names: &HashMap<i64, String>,
) -> Option<String> {
    if let Some(n) = name
        && !n.is_empty()
    {
        return Some(n.to_owned());
    }
    ordinal
        .and_then(|ord| net_names.get(&ord))
        .filter(|n| !n.is_empty())
        .cloned()
}
