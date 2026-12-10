//! Canonical fabrication view construction over `kicad-monkey-core::PcbView`.

pub mod components;
pub mod extruded;
pub mod graphics;
pub mod holes;
pub(crate) mod knockout;
pub mod pads;
pub mod profile;
pub mod text;
pub mod vias;
pub mod zones;

use crate::FabError;
use crate::geom::{
    CoordNm, FabComponent, FabDrillPair, FabHole, FabLayer, FabLayerItems, FabProfile, FabStackRow,
    FabStroke, StrokeKind, StrokePath, mm_to_nm, pt_up,
};
use crate::layer_map::LayerMap;
use crate::pose::{FabBody3D, FabExtrudedBody, normalize_scale};
use kicad_monkey_core::pcb::{PcbLimits, PcbRoutingArc, PcbSegment, PcbView};
use kicad_monkey_core::{BoardPlotLimits, board_import_facts_from_view};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Canonical whole-nm, `+Y`-up fabrication model built from a KiCad PCB.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FabViewData {
    pub name: String,
    pub source_version: i64,
    pub copper_count: usize,
    pub thickness_nm: i64,
    pub aux_origin: CoordNm,
    pub layers: Vec<FabLayer>,
    pub layers_items: BTreeMap<String, FabLayerItems>,
    pub profile: Option<FabProfile>,
    pub drill_pairs: Vec<FabDrillPair>,
    pub holes: Vec<FabHole>,
    pub components: Vec<FabComponent>,
    #[serde(default)]
    pub bodies: Vec<FabBody3D>,
    #[serde(default)]
    pub extruded_bodies: Vec<FabExtrudedBody>,
    #[serde(default)]
    pub designator_sources: BTreeSet<String>,
    pub stackup: Vec<FabStackRow>,
    pub nets: BTreeMap<i64, String>,
}

impl FabViewData {
    /// Parse KiCad `.kicad_pcb` source text and build a canonical `FabViewData`.
    pub fn from_pcb_source(source: &str, name: impl Into<String>) -> Result<Self, FabError> {
        let view = PcbView::parse(source, PcbLimits::default())
            .map_err(|e| FabError::Parse(e.to_string()))?;
        Self::from_pcb_view(&view, name)
    }

    /// Build a canonical `FabViewData` from an already-parsed `PcbView`.
    #[allow(
        clippy::cognitive_complexity,
        clippy::too_many_lines,
        reason = "top-level board lowering wires all PCB families sequentially into one canonical FabViewData"
    )]
    pub fn from_pcb_view(view: &PcbView<'_>, name: impl Into<String>) -> Result<Self, FabError> {
        let meta = view
            .metadata()
            .map_err(|e| FabError::Parse(e.to_string()))?;
        let _file_version_guard =
            kicad_monkey_core::ellipse_math::scoped_file_version(u32::try_from(meta.version).ok());
        let setup = view.setup().map_err(|e| FabError::Parse(e.to_string()))?;

        let pcb_layers = collect_ok(view.layers())?;
        let layer_map = LayerMap::from_pcb_layers(&pcb_layers);
        let nets_list = collect_ok(view.nets())?;
        let mut net_names: HashMap<i64, String> = HashMap::with_capacity(nets_list.len());
        let mut nets: BTreeMap<i64, String> = BTreeMap::new();
        for net in nets_list {
            if !net.name.is_empty() {
                net_names.insert(net.code, net.name.clone());
                nets.insert(net.code, net.name);
            }
        }

        let footprints = collect_ok(view.footprints())?;
        let pads_list = collect_ok(view.pads())?;
        let segments = collect_ok(view.segments())?;
        let arcs = collect_ok(view.arcs())?;
        let vias_list = collect_ok(view.vias())?;
        let zones_list = collect_ok(view.zones())?;
        let fp_zones = collect_ok(view.footprint_zones())?;
        let board_graphics = collect_ok(view.graphics())?;
        let fp_graphics = collect_ok(view.footprint_graphics())?;
        let board_texts = collect_ok(view.board_texts())?;
        let fp_texts = collect_ok(view.footprint_texts())?;
        let fp_props = collect_ok(view.footprint_properties())?;
        let pcb_models = collect_ok(view.models())?;
        let pcb_extruded_models = collect_ok(view.extruded_models())?;

        let needs_flash_facts = pads_list
            .iter()
            .any(|p| p.remove_unused_layers == Some(true))
            || vias_list
                .iter()
                .any(|v| v.remove_unused_layers == Some(true));
        let import_facts = if needs_flash_facts {
            board_import_facts_from_view(view, BoardPlotLimits::default()).ok()
        } else {
            None
        };
        let (pad_flash_map, via_flash_map) = build_flash_maps(import_facts.as_ref());

        let components_list = components::build_components(&footprints, &pads_list, &fp_props);
        let comp_ids: Vec<&str> = components_list.iter().map(|c| c.id.as_str()).collect();
        let margins = pads::PadMarginContext {
            board_mask_mm: meta.pad_to_mask_clearance,
            board_paste_mm: meta.pad_to_paste_clearance,
            board_paste_ratio: meta.pad_to_paste_clearance_ratio,
        };

        let mut buckets: HashMap<String, FabLayerItems> = HashMap::new();
        emit_segments(&segments, &net_names, &layer_map, &mut buckets);
        emit_arcs(&arcs, &net_names, &layer_map, &mut buckets);

        let setup_tenting = view.setup_tenting().ok().flatten();
        for via in &vias_list {
            let key = (via.source_range.start, via.source_range.end);
            let flashed = via_flash_map.get(&key).map(Vec::as_slice);
            let net = holes::resolve_net(via.net.ordinal, via.net.name.as_deref(), &net_names);
            vias::emit_via(
                via,
                setup_tenting.as_ref(),
                flashed,
                net.as_deref(),
                meta.pad_to_mask_clearance,
                &layer_map,
                &mut buckets,
            );
        }

        for zone in &zones_list {
            let net = holes::resolve_net(zone.net.ordinal, zone.net.name.as_deref(), &net_names);
            zones::emit_zone(zone, net.as_deref(), None, &layer_map, &mut buckets);
        }
        for fpz in &fp_zones {
            let net = holes::resolve_net(
                fpz.zone.net.ordinal,
                fpz.zone.net.name.as_deref(),
                &net_names,
            );
            let comp_id = comp_ids.get(fpz.footprint_index).copied();
            zones::emit_zone(&fpz.zone, net.as_deref(), comp_id, &layer_map, &mut buckets);
        }

        for pad in &pads_list {
            let Some(fp) = footprints.get(pad.footprint_index) else {
                continue;
            };
            let comp_id = comp_ids.get(pad.footprint_index).copied().unwrap_or("");
            let key = (pad.source_range.start, pad.source_range.end);
            let (flashed, suppressed_npth) = match pad_flash_map.get(&key) {
                Some((layers_opt, sup)) => (layers_opt.as_deref(), *sup),
                None => (None, false),
            };
            let net = holes::resolve_net(pad.net.ordinal, pad.net.name.as_deref(), &net_names);
            pads::emit_pad(
                fp,
                pad,
                comp_id,
                flashed,
                suppressed_npth,
                net.as_deref(),
                margins,
                &layer_map,
                &mut buckets,
            );
        }

        for g in &board_graphics {
            graphics::emit_graphic(g, None, None, &layer_map, &mut buckets);
        }
        for fpg in &fp_graphics {
            let fp = footprints.get(fpg.footprint_index);
            let comp_id = comp_ids.get(fpg.footprint_index).copied();
            graphics::emit_graphic(&fpg.graphic, fp, comp_id, &layer_map, &mut buckets);
        }

        let source = view.source();
        let mut designator_sources: BTreeSet<String> = BTreeSet::new();
        let mut knockout_glyphs = text::KnockoutGlyphMap::new();
        for bt in &board_texts {
            text::emit_board_text(source, bt, &layer_map, &mut buckets, &mut knockout_glyphs);
        }
        // Mirror Python's primary-field resolution: skip legacy `fp_text reference`/`value`
        // when the footprint already carries a graphical `(property "Reference"/"Value" ...)`.
        let mut graphical_primary_props: HashSet<(usize, &'static str)> = HashSet::new();
        for prop in &fp_props {
            if prop.graphical {
                if prop.name == "Reference" {
                    graphical_primary_props.insert((prop.footprint_index, "reference"));
                } else if prop.name == "Value" {
                    graphical_primary_props.insert((prop.footprint_index, "value"));
                }
            }
        }
        for ft in &fp_texts {
            if ft.kind.eq_ignore_ascii_case("reference")
                && graphical_primary_props.contains(&(ft.footprint_index, "reference"))
            {
                continue;
            }
            if ft.kind.eq_ignore_ascii_case("value")
                && graphical_primary_props.contains(&(ft.footprint_index, "value"))
            {
                continue;
            }
            if let Some(fp) = footprints.get(ft.footprint_index) {
                let comp_id = comp_ids.get(ft.footprint_index).copied().unwrap_or("");
                text::emit_footprint_text(
                    source,
                    fp,
                    ft,
                    comp_id,
                    &layer_map,
                    &mut buckets,
                    &mut designator_sources,
                    &mut knockout_glyphs,
                );
            }
        }
        for prop in &fp_props {
            if let Some(fp) = footprints.get(prop.footprint_index) {
                let comp_id = comp_ids.get(prop.footprint_index).copied().unwrap_or("");
                text::emit_footprint_property(
                    source,
                    fp,
                    prop,
                    comp_id,
                    &layer_map,
                    &mut buckets,
                    &mut designator_sources,
                    &mut knockout_glyphs,
                );
            }
        }
        knockout::apply_knockout_glyph_subtractions(&mut buckets, &knockout_glyphs);

        let profile_data = profile::build_profile(&board_graphics, &fp_graphics, &footprints);
        let (drill_pairs, holes_list) = holes::build_holes_and_pairs(
            &footprints,
            &comp_ids,
            &pads_list,
            &vias_list,
            &net_names,
            &layer_map,
        );
        let stackup = components::build_stackup(setup.as_ref(), &layer_map);
        let aux_origin = setup
            .as_ref()
            .filter(|s| s.has_aux_axis_origin)
            .map_or(CoordNm::new(0, 0), |s| {
                pt_up(s.aux_axis_origin.x, s.aux_axis_origin.y)
            });

        let bodies: Vec<FabBody3D> = pcb_models
            .iter()
            .filter_map(|m| {
                let comp = components_list.get(m.footprint_index)?;
                Some(FabBody3D {
                    component_id: comp.id.clone(),
                    path: m.path.clone(),
                    side: comp.side,
                    offset_mm: m.offset,
                    rotate_deg: m.rotate,
                    scale: normalize_scale(m.scale),
                    hidden: m.hidden == Some(true),
                })
            })
            .collect();

        let extruded_bodies = extruded::build_extruded_bodies(
            &footprints,
            &components_list,
            &fp_graphics,
            &pads_list,
            &pcb_extruded_models,
        );

        let layers_items: BTreeMap<String, FabLayerItems> = buckets.into_iter().collect();
        Ok(Self {
            name: name.into(),
            source_version: meta.version,
            copper_count: layer_map.copper_stack.len(),
            thickness_nm: mm_to_nm(if meta.thickness > 0.0 {
                meta.thickness
            } else {
                1.6
            }),
            aux_origin,
            layers: layer_map.standard_layers(),
            layers_items,
            profile: profile_data,
            drill_pairs,
            holes: holes_list,
            components: components_list,
            bodies,
            extruded_bodies,
            designator_sources,
            stackup,
            nets,
        })
    }

    /// Resolve a KiCad layer name (e.g. `F.Cu`, `F.SilkS`, `F.Mask`) to its canonical FabView key.
    #[must_use]
    pub fn fab_key_for_kicad(&self, kicad_name: &str) -> Option<&str> {
        let trimmed = kicad_name.trim();
        if let Some(layer) = self
            .layers
            .iter()
            .find(|l| l.kicad_name.eq_ignore_ascii_case(trimmed))
        {
            return Some(layer.key.as_str());
        }
        match trimmed {
            "F.Cu" => Some("TOP"),
            "B.Cu" => Some("BOTTOM"),
            "F.Mask" => Some("TOPSOLDER"),
            "B.Mask" => Some("BOTTOMSOLDER"),
            "F.Paste" => Some("TOPPASTE"),
            "B.Paste" => Some("BOTTOMPASTE"),
            "F.SilkS" | "F.Silkscreen" => Some("TOPOVERLAY"),
            "B.SilkS" | "B.Silkscreen" => Some("BOTTOMOVERLAY"),
            "F.Fab" => Some("MECHANICAL1"),
            "B.Fab" => Some("MECHANICAL2"),
            "F.CrtYd" => Some("MECHANICAL3"),
            "B.CrtYd" => Some("MECHANICAL4"),
            "User.Drawings" | "Dwgs.User" => Some("MECHANICAL5"),
            "User.Comments" | "Cmts.User" => Some("MECHANICAL6"),
            "User.Eco1" | "Eco1.User" => Some("MECHANICAL7"),
            "User.Eco2" | "Eco2.User" => Some("MECHANICAL8"),
            "F.Adhes" => Some("MECHANICAL9"),
            "B.Adhes" => Some("MECHANICAL10"),
            "Margin" => Some("MECHANICAL11"),
            "User.1" => Some("MECHANICAL12"),
            "User.2" => Some("MECHANICAL13"),
            "User.3" => Some("MECHANICAL14"),
            "User.4" => Some("MECHANICAL15"),
            "User.5" => Some("MECHANICAL16"),
            "User.6" => Some("MECHANICAL17"),
            "User.7" => Some("MECHANICAL18"),
            "User.8" => Some("MECHANICAL19"),
            "User.9" => Some("MECHANICAL20"),
            _ => None,
        }
    }

    /// Return true when `source` belongs to a footprint Reference designator text item.
    #[must_use]
    pub fn is_designator_source(&self, source: Option<&str>) -> bool {
        source.is_some_and(|s| self.designator_sources.contains(s))
    }

    /// Axis-aligned board bounding box `[min_x, min_y, max_x, max_y]` in whole nm (`+Y` up).
    #[must_use]
    pub fn bounds_nm(&self) -> Option<[i64; 4]> {
        if let Some(profile) = self.profile.as_ref()
            && let Some(b) = profile.outer.bounds()
        {
            return Some(b);
        }
        let mut acc: Option<[i64; 4]> = None;
        for items in self.layers_items.values() {
            for land in &items.lands {
                extend_bounds(&mut acc, land.placement.tx, land.placement.ty);
            }
            for stroke in &items.strokes {
                match stroke.path {
                    StrokePath::Line { start, end } | StrokePath::Arc { start, end, .. } => {
                        extend_bounds(&mut acc, start.x, start.y);
                        extend_bounds(&mut acc, end.x, end.y);
                    }
                    StrokePath::FullCircle { center, radius } => {
                        extend_bounds(&mut acc, center.x - radius, center.y - radius);
                        extend_bounds(&mut acc, center.x + radius, center.y + radius);
                    }
                }
            }
        }
        acc
    }
}

type PadFlashMap = HashMap<(usize, usize), (Option<Vec<String>>, bool)>;
type ViaFlashMap = HashMap<(usize, usize), Vec<String>>;

fn build_flash_maps(
    facts: Option<&kicad_monkey_core::BoardImportFacts<'_>>,
) -> (PadFlashMap, ViaFlashMap) {
    let mut pad_map = HashMap::new();
    let mut via_map = HashMap::new();
    let Some(facts) = facts else {
        return (pad_map, via_map);
    };
    for pf in facts.pad_flashes() {
        pad_map.insert(
            (pf.source_range.start, pf.source_range.end),
            (pf.block_layers.clone(), pf.suppressed_npth_flash),
        );
    }
    for vf in facts.via_flashes() {
        via_map.insert(
            (vf.source_range.start, vf.source_range.end),
            vf.layers.clone(),
        );
    }
    (pad_map, via_map)
}

fn emit_segments(
    segments: &[PcbSegment],
    net_names: &HashMap<i64, String>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    for seg in segments {
        let width = mm_to_nm(seg.width.unwrap_or(0.0));
        if width <= 0 {
            continue;
        }
        let klayers = route_layers(seg.layer.as_deref(), seg.layers.as_deref(), layer_map);
        let p0 = pt_up(seg.start_x, seg.start_y);
        let p1 = pt_up(seg.end_x, seg.end_y);
        let net = holes::resolve_net(seg.net.ordinal, seg.net.name.as_deref(), net_names);
        for kl in klayers {
            let Some(fk) = layer_map.fab_key(&kl) else {
                continue;
            };
            buckets
                .entry(fk.to_owned())
                .or_default()
                .push_stroke_or_dot(FabStroke {
                    kind: StrokeKind::Route,
                    path: StrokePath::Line { start: p0, end: p1 },
                    width,
                    net: net.clone(),
                    component: None,
                    source: seg.uuid.clone(),
                });
        }
    }
}

fn emit_arcs(
    arcs: &[PcbRoutingArc],
    net_names: &HashMap<i64, String>,
    layer_map: &LayerMap,
    buckets: &mut HashMap<String, FabLayerItems>,
) {
    for arc in arcs {
        let width = mm_to_nm(arc.width.unwrap_or(0.0));
        if width <= 0 {
            continue;
        }
        let klayers = route_layers(arc.layer.as_deref(), arc.layers.as_deref(), layer_map);
        let path = pads::swept_arc_path(
            pt_up(arc.start.x, arc.start.y),
            pt_up(arc.mid.x, arc.mid.y),
            pt_up(arc.end.x, arc.end.y),
        );
        let net = holes::resolve_net(arc.net.ordinal, arc.net.name.as_deref(), net_names);
        for kl in klayers {
            let Some(fk) = layer_map.fab_key(&kl) else {
                continue;
            };
            buckets
                .entry(fk.to_owned())
                .or_default()
                .push_stroke_or_dot(FabStroke {
                    kind: StrokeKind::Route,
                    path: path.clone(),
                    width,
                    net: net.clone(),
                    component: None,
                    source: arc.uuid.clone(),
                });
        }
    }
}

fn route_layers(
    single: Option<&str>,
    plural: Option<&[String]>,
    layer_map: &LayerMap,
) -> Vec<String> {
    if let Some(ls) = plural
        && !ls.is_empty()
    {
        return layer_map.expand_layers(ls);
    }
    match single {
        Some(l) if !l.is_empty() => vec![l.to_owned()],
        _ => Vec::new(),
    }
}

fn collect_ok<T, E: std::fmt::Display>(
    iter: impl Iterator<Item = Result<T, E>>,
) -> Result<Vec<T>, FabError> {
    iter.collect::<Result<Vec<_>, _>>()
        .map_err(|e| FabError::Parse(e.to_string()))
}

fn extend_bounds(acc: &mut Option<[i64; 4]>, x: i64, y: i64) {
    match acc {
        Some(b) => {
            b[0] = b[0].min(x);
            b[1] = b[1].min(y);
            b[2] = b[2].max(x);
            b[3] = b[3].max(y);
        }
        None => *acc = Some([x, y, x, y]),
    }
}

#[cfg(test)]
mod tests {
    use super::FabViewData;

    #[test]
    fn footprint_zone_preserves_component_and_stackup_colors() {
        let pcb = r#"(kicad_pcb (version 20240108) (generator test)
          (general (thickness 1.6))
          (layers
            (0 "F.Cu" signal)
            (31 "B.Cu" signal)
            (37 "F.SilkS" user)
            (39 "F.Mask" user)
            (44 "Edge.Cuts" user)
          )
          (setup
            (stackup
              (layer "F.SilkS" (type "Top Silk Screen") (color "White"))
              (layer "F.Mask" (type "Top Solder Mask") (color "Blue") (thickness 0.015))
              (layer "F.Cu" (type "copper") (thickness 0.035))
            )
          )
          (gr_rect (start 0 0) (end 20 10) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
          (zone (net 0) (net_name "") (layer "F.Cu") (uuid "board-zone-1")
            (polygon (pts (xy 1 1) (xy 5 1) (xy 5 5) (xy 1 5)))
            (filled_polygon (layer "F.Cu") (pts (xy 1 1) (xy 5 1) (xy 5 5) (xy 1 5)))
          )
          (footprint "Test:FP" (layer "F.Cu") (at 10 5) (uuid "fp-uuid-1")
            (property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
            (zone (net 0) (net_name "") (layer "F.Cu") (uuid "fp-zone-1")
              (polygon (pts (xy 8 3) (xy 12 3) (xy 12 7) (xy 8 7)))
              (filled_polygon (layer "F.Cu") (pts (xy 8 3) (xy 12 3) (xy 12 7) (xy 8 7)))
            )
          )
        )"#;
        let view = FabViewData::from_pcb_source(pcb, "test").expect("parse");
        let top = view.layers_items.get("TOP").expect("TOP items");
        let board_zone = top
            .areas
            .iter()
            .find(|a| a.source.as_deref() == Some("board-zone-1"))
            .expect("board zone");
        assert!(board_zone.component.is_none());
        let fp_zone = top
            .areas
            .iter()
            .find(|a| a.source.as_deref() == Some("fp-zone-1"))
            .expect("footprint zone");
        assert_eq!(fp_zone.component.as_deref(), Some("fp-uuid-1"));

        let mask_row = view
            .stackup
            .iter()
            .find(|r| r.name == "F.Mask")
            .expect("F.Mask stackup row");
        assert_eq!(mask_row.color.as_deref(), Some("Blue"));
    }
}
