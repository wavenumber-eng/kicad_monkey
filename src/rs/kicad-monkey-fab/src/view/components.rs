//! Component, stackup, and net extraction from `PcbView`.

use crate::geom::{FabComponent, FabStackRow, LayerSide, mm_to_nm, pt_up};
use crate::layer_map::LayerMap;
use kicad_monkey_core::pcb::{PcbFootprint, PcbFootprintProperty, PcbPad, PcbSetup};
use std::collections::{BTreeMap, HashSet};

/// Build placed component metadata for PnP, BOM, IPC-2581, and virtual layers.
#[must_use]
pub fn build_components(
    footprints: &[PcbFootprint],
    pads: &[PcbPad],
    properties: &[PcbFootprintProperty],
) -> Vec<FabComponent> {
    let mut pins_by_fp: Vec<Vec<String>> = vec![Vec::new(); footprints.len()];
    let mut seen_by_fp: Vec<HashSet<String>> = vec![HashSet::new(); footprints.len()];
    for pad in pads {
        let idx = pad.footprint_index;
        if idx >= footprints.len() {
            continue;
        }
        let num = pad.number.trim();
        if !num.is_empty() && seen_by_fp[idx].insert(num.to_owned()) {
            pins_by_fp[idx].push(num.to_owned());
        }
    }

    let mut params_by_fp: Vec<BTreeMap<String, String>> = vec![BTreeMap::new(); footprints.len()];
    for prop in properties {
        let idx = prop.footprint_index;
        if idx >= footprints.len() {
            continue;
        }
        let name = prop.name.trim();
        if !name.is_empty() {
            params_by_fp[idx].insert(name.to_owned(), prop.value.trim().to_owned());
        }
    }

    footprints
        .iter()
        .enumerate()
        .map(|(idx, fp)| {
            let id = fp
                .uuid
                .clone()
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| format!("fp:{idx}"));
            let designator = fp
                .reference
                .clone()
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| format!("FP{}", idx + 1));
            let side = if fp.layer.as_deref().is_some_and(|l| l.starts_with("B.")) {
                LayerSide::Bottom
            } else {
                LayerSide::Top
            };
            let is_dnp = fp.attributes.iter().any(|a| a == "dnp");
            let exclude_bom = fp.attributes.iter().any(|a| a == "exclude_from_bom");
            let exclude_pos = fp.attributes.iter().any(|a| a == "exclude_from_pos_files");
            let board_only = fp.attributes.iter().any(|a| a == "board_only");
            let parameters = std::mem::take(&mut params_by_fp[idx]);
            let description = parameters
                .iter()
                .find(|(k, v)| k.eq_ignore_ascii_case("Description") && !v.is_empty())
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| fp.description.clone());
            FabComponent {
                id,
                designator,
                value: fp.value.clone().unwrap_or_default(),
                footprint: fp.library_link.clone(),
                description,
                side,
                center: pt_up(fp.at_x.unwrap_or(0.0), fp.at_y.unwrap_or(0.0)),
                rotation_deg: fp.angle.unwrap_or(0.0),
                fitted: !is_dnp,
                exclude_from_bom: exclude_bom,
                exclude_from_pos: exclude_pos,
                board_only,
                pins: std::mem::take(&mut pins_by_fp[idx]),
                parameters,
            }
        })
        .collect()
}

/// Build physical stackup rows from `(setup (stackup ...))` or copper stack fallback.
#[must_use]
pub fn build_stackup(setup: Option<&PcbSetup>, layer_map: &LayerMap) -> Vec<FabStackRow> {
    if let Some(stackup) = setup.and_then(|s| s.stackup.as_ref())
        && !stackup.layers.is_empty()
    {
        return stackup
            .layers
            .iter()
            .map(|row| FabStackRow {
                name: row.name.clone(),
                kind: row.type_name.clone(),
                layer_key: layer_map.fab_key(&row.name).map(str::to_owned),
                thickness_nm: mm_to_nm(row.thickness),
                material: row.material.clone(),
            })
            .collect();
    }
    layer_map
        .copper_stack
        .iter()
        .map(|kname| FabStackRow {
            name: kname.clone(),
            kind: "copper".to_owned(),
            layer_key: layer_map.fab_key(kname).map(str::to_owned),
            thickness_nm: 35_000,
            material: "copper".to_owned(),
        })
        .collect()
}
