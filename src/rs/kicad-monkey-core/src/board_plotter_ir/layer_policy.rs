//! Board-scoped KiCad PTH pad/via copper-flash resolution.
//!
//! pcbnew's rule (`PCB_VIA::FlashLayer`, `PAD::FlashLayer`,
//! `CONNECTIVITY_DATA::IsConnectedOnLayer`): an item with unused layers
//! removed flashes a conditional layer when an item it connects to (a
//! track, arc, via or pad of its net) spans that layer. Two items connect
//! when their shapes collide on a copper layer both are on, each drawn full
//! where it always flashes and as its hole where it flashes conditionally
//! (`CN_VISITOR`). A via spans its drill's layers, a plated pad every copper
//! layer, a track and any other pad their own copper layer.

mod index;

use crate::pcb::{PcbNetRef, PcbPad, PcbSegment, PcbVia, PcbView};
use crate::sexpr::Error;
use index::{
    BBox, CopperShape, GEOMETRY_TOLERANCE_MM, LayerMask, Point, RoutingLayer, SpatialGrid,
    arc_shapes, shape_sets_intersect, shapes_bbox,
};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum NetKey {
    Ordinal(i64),
    Name(String),
}

type RoutingKey = (NetKey, usize);

/// A via or pad as pcbnew's connectivity sees it.
#[derive(Clone, Debug)]
struct ConnectedItem {
    source_start: usize,
    full_bbox: BBox,
    full_shapes: Vec<CopperShape>,
    hole_bbox: BBox,
    hole_shapes: Vec<CopperShape>,
    /// The copper layers it is on (`GetLayerSet`).
    layers: LayerMask,
    /// The layers it covers as a connection (`CN_ITEM` start to end layer).
    span_layers: LayerMask,
    conditional_layers: LayerMask,
    footprint_owner: Option<usize>,
    is_pad: bool,
    conditional_pad: bool,
}

#[derive(Clone, Debug, Default)]
struct NetItems {
    items: Vec<ConnectedItem>,
    grid: SpatialGrid,
}

impl NetItems {
    fn push(&mut self, item: ConnectedItem) {
        let mut bbox = item.full_bbox;
        bbox.merge(item.hole_bbox);
        let index = self.items.len();
        self.items.push(item);
        self.grid.insert(index, bbox);
    }
}

#[derive(Clone, Copy, Debug)]
struct FootprintPlacement {
    x: f64,
    y: f64,
    angle: f64,
    scale_x: f64,
    scale_y: f64,
}

impl FootprintPlacement {
    fn map_point(self, lx: f64, ly: f64) -> (f64, f64) {
        let sx = lx * self.scale_x;
        let sy = ly * self.scale_y;
        let angle = self.angle.to_radians();
        (
            sx * angle.cos() + sy * angle.sin() + self.x,
            -sx * angle.sin() + sy * angle.cos() + self.y,
        )
    }

    fn conjugate_scale(self, rel_orient_deg: f64) -> (f64, f64) {
        let sx = self.scale_x.abs();
        let sy = self.scale_y.abs();
        let (s, c) = rel_orient_deg.to_radians().sin_cos();
        (sx * c * c + sy * s * s, sx * s * s + sy * c * c)
    }

    fn linear_scale(self) -> f64 {
        0.5 * (self.scale_x.abs() + self.scale_y.abs())
    }
}

impl ConnectedItem {
    fn from_via(
        via: &PcbVia,
        copper_stack: &[String],
        layer_index: &HashMap<String, usize>,
    ) -> Self {
        let indices = copper_span_indices(&via.layers, copper_stack, layer_index);
        let layers = LayerMask::from_indices(&indices);
        let full_shapes = vec![via_shape(via)];
        let hole_shapes = vec![via_hole_shape(via)];
        Self {
            source_start: via.source_range.start,
            full_bbox: shapes_bbox(&full_shapes),
            full_shapes,
            hole_bbox: shapes_bbox(&hole_shapes),
            hole_shapes,
            conditional_layers: via_conditional_mask(via, &indices),
            span_layers: layers.clone(),
            layers,
            footprint_owner: None,
            is_pad: false,
            conditional_pad: false,
        }
    }

    fn from_pad(
        pad: &PcbPad,
        placement: FootprintPlacement,
        copper_stack: &[String],
        layer_index: &HashMap<String, usize>,
    ) -> Self {
        let indices = pad_copper_indices(&pad.layers, copper_stack, layer_index);
        let layers = LayerMask::from_indices(&indices);
        let span_layers = if pad_policy_applies(pad) {
            LayerMask::from_range(copper_stack.len())
        } else {
            LayerMask::from_indices(indices.first().map_or(&[], std::slice::from_ref))
        };
        let full_shapes = pad_shapes(pad, placement);
        let hole_shapes = pad_hole_shapes(pad, placement);
        Self {
            source_start: pad.source_range.start,
            full_bbox: shapes_bbox(&full_shapes),
            full_shapes,
            hole_bbox: shapes_bbox(&hole_shapes),
            hole_shapes,
            conditional_layers: pad_conditional_mask(pad, &indices, copper_stack),
            span_layers,
            layers,
            footprint_owner: Some(pad.footprint_index),
            is_pad: true,
            conditional_pad: pad_policy_applies(pad) && pad.remove_unused_layers == Some(true),
        }
    }

    fn merged_bbox(&self) -> BBox {
        let mut bbox = self.full_bbox;
        bbox.merge(self.hole_bbox);
        bbox
    }

    fn shapes_for(&self, conditional: bool) -> (BBox, &[CopperShape]) {
        if conditional {
            (self.hole_bbox, &self.hole_shapes)
        } else {
            (self.full_bbox, &self.full_shapes)
        }
    }
}

pub(super) struct BoardLayerFlashResolver {
    copper_stack: Vec<String>,
    layer_index: HashMap<String, usize>,
    routing_shapes: HashMap<RoutingKey, RoutingLayer>,
    items_by_net: HashMap<NetKey, NetItems>,
    footprint_placements: Vec<FootprintPlacement>,
    routes_decoded: bool,
}

impl BoardLayerFlashResolver {
    pub(super) fn from_view(view: &PcbView<'_>) -> Result<Self, Error> {
        let copper_stack = view
            .layers()
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|layer| layer.name)
            .filter(|name| name.ends_with(".Cu"))
            .collect::<Vec<_>>();
        // Reversed so a duplicated layer name keeps its first index, as the
        // stack search did before the index existed.
        let layer_index: HashMap<String, usize> = copper_stack
            .iter()
            .enumerate()
            .rev()
            .map(|(index, name)| (name.clone(), index))
            .collect();
        let vias = view.vias().collect::<Result<Vec<_>, _>>()?;
        let pads = view.pads().collect::<Result<Vec<_>, _>>()?;
        if copper_stack.is_empty() || !needs_connectivity_index(&vias, &pads) {
            return Ok(Self {
                copper_stack,
                layer_index,
                routing_shapes: HashMap::new(),
                items_by_net: HashMap::new(),
                footprint_placements: Vec::new(),
                routes_decoded: false,
            });
        }
        let footprint_placements = collect_footprint_placements(view)?;
        let routing_shapes = build_routing_shapes(view, &layer_index)?;
        let items_by_net = build_net_items(
            &vias,
            &pads,
            &footprint_placements,
            &copper_stack,
            &layer_index,
        );
        Ok(Self {
            copper_stack,
            layer_index,
            routing_shapes,
            items_by_net,
            footprint_placements,
            routes_decoded: true,
        })
    }

    /// Reads segments and arcs strictly when no via or pad needed them, so
    /// callers that require those families still see their errors.
    pub(super) fn with_checked_routes(self, view: &PcbView<'_>) -> Result<Self, Error> {
        if !self.routes_decoded {
            view.segments().try_for_each(|row| row.map(drop))?;
            view.arcs().try_for_each(|row| row.map(drop))?;
        }
        Ok(self)
    }

    pub(super) fn via_flash_layers(&self, via: &PcbVia) -> Vec<String> {
        if self.copper_stack.is_empty() {
            return via.layers.clone();
        }
        let connected =
            if via.remove_unused_layers == Some(true) && via.start_end_only != Some(true) {
                let target = ConnectedItem::from_via(via, &self.copper_stack, &self.layer_index);
                self.connected_layers(&via.net, &target)
            } else {
                HashSet::new()
            };
        effective_copper_layers(via, &self.copper_stack, connected)
    }

    pub(super) fn pad_item_layers(&self, pad: &PcbPad) -> Vec<String> {
        if self.copper_stack.is_empty() {
            return pad.layers.clone();
        }
        let connected = if pad_policy_applies(pad) && pad.remove_unused_layers == Some(true) {
            self.footprint_placements
                .get(pad.footprint_index)
                .map_or_else(HashSet::new, |&placement| {
                    let target = ConnectedItem::from_pad(
                        pad,
                        placement,
                        &self.copper_stack,
                        &self.layer_index,
                    );
                    self.connected_layers(&pad.net, &target)
                })
        } else {
            HashSet::new()
        };
        effective_item_layers(pad, &self.copper_stack, connected)
    }

    pub(super) fn pad_drill_layers(&self, pad: &PcbPad) -> Vec<String> {
        if pad.kind == "np_thru_hole" {
            Vec::new()
        } else if self.copper_stack.is_empty() {
            pad.layers.clone()
        } else {
            self.copper_stack.clone()
        }
    }

    /// The target's layers spanned by an item of its net that it connects to.
    fn connected_layers(&self, net: &PcbNetRef, target: &ConnectedItem) -> HashSet<String> {
        let Some(net) = net_key(net) else {
            return HashSet::new();
        };
        let mut connected = self.connected_routing_layers(&net, target);
        if !connected.is_superset_of(&target.layers)
            && let Some(net_items) = self.items_by_net.get(&net)
        {
            net_items.grid.for_each_in(target.merged_bbox(), |index| {
                let other = &net_items.items[index];
                let gain = other.span_layers.intersection(&target.layers);
                if !connected.is_superset_of(&gain)
                    && connection_candidate(target, other)
                    && items_connect(target, other)
                {
                    connected.union_with(&gain);
                }
            });
        }
        self.copper_stack
            .iter()
            .enumerate()
            .filter(|(index, _)| connected.contains(*index))
            .map(|(_, name)| name.clone())
            .collect()
    }

    /// A track or arc spans only its own layer: the target flashes there
    /// when they touch there.
    fn connected_routing_layers(&self, net: &NetKey, target: &ConnectedItem) -> LayerMask {
        let mut connected = LayerMask::empty();
        for index in 0..self.copper_stack.len() {
            if !target.layers.contains(index) {
                continue;
            }
            let Some(routes) = self.routing_shapes.get(&(net.clone(), index)) else {
                continue;
            };
            let (bbox, shapes) = target.shapes_for(target.conditional_layers.contains(index));
            if routes.intersects(bbox, shapes) {
                connected.insert(index);
            }
        }
        connected
    }
}

fn needs_connectivity_index(vias: &[PcbVia], pads: &[PcbPad]) -> bool {
    vias.iter()
        .any(|via| via.remove_unused_layers == Some(true) && via.start_end_only != Some(true))
        || pads
            .iter()
            .any(|pad| pad_policy_applies(pad) && pad.remove_unused_layers == Some(true))
}

fn collect_footprint_placements(view: &PcbView<'_>) -> Result<Vec<FootprintPlacement>, Error> {
    view.footprints()
        .map(|footprint| {
            footprint.map(|footprint| FootprintPlacement {
                x: footprint.at_x.unwrap_or_default(),
                y: footprint.at_y.unwrap_or_default(),
                angle: footprint.angle.unwrap_or_default(),
                scale_x: footprint.effective_scale_x(),
                scale_y: footprint.effective_scale_y(),
            })
        })
        .collect()
}

fn build_routing_shapes(
    view: &PcbView<'_>,
    layer_index: &HashMap<String, usize>,
) -> Result<HashMap<RoutingKey, RoutingLayer>, Error> {
    let mut routing_shapes: HashMap<RoutingKey, RoutingLayer> = HashMap::new();
    for segment in view.segments() {
        let segment = segment?;
        let (Some(net), Some(layer)) = (
            net_key(&segment.net),
            segment
                .layer
                .as_deref()
                .and_then(|name| layer_index.get(name).copied()),
        ) else {
            continue;
        };
        routing_shapes
            .entry((net, layer))
            .or_default()
            .push(segment_shape(&segment));
    }
    for arc in view.arcs() {
        let arc = arc?;
        let (Some(net), Some(layer)) = (
            net_key(&arc.net),
            arc.layer
                .as_deref()
                .and_then(|name| layer_index.get(name).copied()),
        ) else {
            continue;
        };
        let entry = routing_shapes.entry((net, layer)).or_default();
        for shape in arc_shapes(&arc) {
            entry.push(shape);
        }
    }
    Ok(routing_shapes)
}

fn build_net_items(
    vias: &[PcbVia],
    pads: &[PcbPad],
    footprint_placements: &[FootprintPlacement],
    copper_stack: &[String],
    layer_index: &HashMap<String, usize>,
) -> HashMap<NetKey, NetItems> {
    let mut items_by_net: HashMap<NetKey, NetItems> = HashMap::new();
    for via in vias {
        if let Some(net) = net_key(&via.net) {
            items_by_net
                .entry(net)
                .or_default()
                .push(ConnectedItem::from_via(via, copper_stack, layer_index));
        }
    }
    for pad in pads {
        let Some(&placement) = footprint_placements.get(pad.footprint_index) else {
            continue;
        };
        if let Some(net) = net_key(&pad.net) {
            items_by_net
                .entry(net)
                .or_default()
                .push(ConnectedItem::from_pad(
                    pad,
                    placement,
                    copper_stack,
                    layer_index,
                ));
        }
    }
    items_by_net
}

/// pcbnew skips the item itself, a pad's own footprint, and a pad pair that
/// both flash conditionally.
fn connection_candidate(target: &ConnectedItem, other: &ConnectedItem) -> bool {
    let same_source = other.source_start == target.source_start;
    let same_footprint = target
        .footprint_owner
        .is_some_and(|owner| other.footprint_owner == Some(owner));
    let conditional_pad_pair =
        target.is_pad && target.conditional_pad && other.is_pad && other.conditional_pad;
    !same_source && !same_footprint && !conditional_pad_pair
}

/// Two items connect when they collide on any copper layer both are on.
fn items_connect(target: &ConnectedItem, other: &ConnectedItem) -> bool {
    let shared = target.layers.intersection(&other.layers);
    if shared.is_empty() {
        return false;
    }
    let t_cond = shared.intersection(&target.conditional_layers);
    let t_full = shared.difference(&target.conditional_layers);
    let o_cond = shared.intersection(&other.conditional_layers);
    let o_full = shared.difference(&other.conditional_layers);
    let pairs = [
        (t_full.intersects(&o_full), false, false),
        (t_full.intersects(&o_cond), false, true),
        (t_cond.intersects(&o_full), true, false),
        (t_cond.intersects(&o_cond), true, true),
    ];
    pairs.into_iter().any(|(present, t_is_cond, o_is_cond)| {
        if !present {
            return false;
        }
        let (tb, ts) = target.shapes_for(t_is_cond);
        let (ob, os) = other.shapes_for(o_is_cond);
        tb.intersects(&ob) && shape_sets_intersect(ts, os)
    })
}

trait FlashPolicyItem {
    fn layers(&self) -> &[String];
    fn remove_unused_layers(&self) -> Option<bool>;
    fn keep_end_layers(&self) -> Option<bool>;
    fn start_end_only(&self) -> Option<bool> {
        None
    }
    fn forced_layers(&self) -> &[String];
    fn is_via(&self) -> bool {
        false
    }
    fn unused_layer_policy_applies(&self) -> bool {
        true
    }
}

impl FlashPolicyItem for PcbVia {
    fn layers(&self) -> &[String] {
        &self.layers
    }
    fn remove_unused_layers(&self) -> Option<bool> {
        self.remove_unused_layers
    }
    fn keep_end_layers(&self) -> Option<bool> {
        self.keep_end_layers
    }
    fn start_end_only(&self) -> Option<bool> {
        self.start_end_only
    }
    fn forced_layers(&self) -> &[String] {
        self.zone_layer_connections
            .as_ref()
            .map_or(&[], |value| value.forced_layers.as_slice())
    }
    fn is_via(&self) -> bool {
        true
    }
}

impl FlashPolicyItem for PcbPad {
    fn layers(&self) -> &[String] {
        &self.layers
    }
    fn remove_unused_layers(&self) -> Option<bool> {
        self.remove_unused_layers
    }
    fn keep_end_layers(&self) -> Option<bool> {
        self.keep_end_layers
    }
    fn forced_layers(&self) -> &[String] {
        self.zone_layer_connections
            .as_ref()
            .map_or(&[], |value| value.forced_layers.as_slice())
    }
    fn unused_layer_policy_applies(&self) -> bool {
        pad_policy_applies(self)
    }
}

fn effective_copper_layers<T: FlashPolicyItem>(
    item: &T,
    copper_stack: &[String],
    connected: HashSet<String>,
) -> Vec<String> {
    let span = if item.is_via() {
        copper_span_layers(item.layers(), copper_stack)
    } else {
        pad_copper_layers(item.layers(), copper_stack)
    };
    if span.is_empty() {
        return Vec::new();
    }
    if item.start_end_only() == Some(true) {
        return span
            .iter()
            .enumerate()
            .filter(|(index, _)| *index == 0 || *index + 1 == span.len())
            .map(|(_, layer)| layer.clone())
            .collect();
    }
    if item.remove_unused_layers() != Some(true) || !item.unused_layer_policy_applies() {
        return span;
    }
    let mut retained = connected;
    retained.extend(item.forced_layers().iter().cloned());
    if item.keep_end_layers() == Some(true) {
        if item.is_via() {
            retained.insert(span[0].clone());
            retained.insert(span[span.len() - 1].clone());
        } else {
            retained.extend(
                ["F.Cu", "B.Cu"]
                    .into_iter()
                    .filter(|layer| span.iter().any(|candidate| candidate == layer))
                    .map(str::to_owned),
            );
        }
    }
    span.into_iter()
        .filter(|layer| retained.contains(layer))
        .collect()
}

fn effective_item_layers<T: FlashPolicyItem>(
    item: &T,
    copper_stack: &[String],
    connected: HashSet<String>,
) -> Vec<String> {
    let flashed = effective_copper_layers(item, copper_stack, connected);
    let flashed = flashed.into_iter().collect::<HashSet<_>>();
    let mut result = Vec::new();
    for layer in item.layers() {
        append_effective_authored_layer(layer, copper_stack, &flashed, &mut result);
    }
    for layer in copper_stack {
        push_flashed_layer(layer, &flashed, &mut result);
    }
    result
}

fn append_effective_authored_layer(
    layer: &str,
    copper_stack: &[String],
    flashed: &HashSet<String>,
    result: &mut Vec<String>,
) {
    match layer {
        "*.Cu" => {
            for candidate in copper_stack {
                push_flashed_layer(candidate, flashed, result);
            }
        }
        "F&B.Cu" => {
            for candidate in ["F.Cu", "B.Cu"] {
                push_flashed_layer(candidate, flashed, result);
            }
        }
        _ if !layer.ends_with(".Cu") && !result.iter().any(|item| item == layer) => {
            result.push(layer.to_owned());
        }
        _ => {}
    }
}

fn push_flashed_layer(layer: &str, flashed: &HashSet<String>, result: &mut Vec<String>) {
    if flashed.contains(layer) && !result.iter().any(|item| item == layer) {
        result.push(layer.to_owned());
    }
}

fn copper_span_layers(authored: &[String], copper_stack: &[String]) -> Vec<String> {
    if authored.iter().any(|layer| layer == "*.Cu") {
        return copper_stack.to_vec();
    }
    let endpoints = authored
        .iter()
        .filter_map(|layer| copper_stack.iter().position(|candidate| candidate == layer))
        .collect::<Vec<_>>();
    match endpoints.as_slice() {
        [one] => vec![copper_stack[*one].clone()],
        [first, .., last] => {
            let (low, high) = if first <= last {
                (*first, *last)
            } else {
                (*last, *first)
            };
            copper_stack[low..=high].to_vec()
        }
        [] => Vec::new(),
    }
}

fn pad_copper_layers(authored: &[String], copper_stack: &[String]) -> Vec<String> {
    if authored.iter().any(|layer| layer == "*.Cu") {
        return copper_stack.to_vec();
    }
    copper_stack
        .iter()
        .filter(|layer| {
            authored.contains(layer)
                || (authored.iter().any(|item| item == "F&B.Cu")
                    && matches!(layer.as_str(), "F.Cu" | "B.Cu"))
        })
        .cloned()
        .collect()
}

fn net_key(net: &PcbNetRef) -> Option<NetKey> {
    net.ordinal.map(NetKey::Ordinal).or_else(|| {
        net.name
            .as_ref()
            .filter(|name| !name.is_empty())
            .cloned()
            .map(NetKey::Name)
    })
}

fn transformed_pad_position(pad: &PcbPad, placement: FootprintPlacement) -> (f64, f64) {
    placement.map_point(pad.at_x, pad.at_y)
}

fn segment_shape(segment: &PcbSegment) -> CopperShape {
    CopperShape::Capsule {
        start: (segment.start_x, segment.start_y),
        end: (segment.end_x, segment.end_y),
        radius: segment.width.unwrap_or_default().abs() / 2.0,
    }
}

fn via_shape(via: &PcbVia) -> CopperShape {
    CopperShape::Circle {
        center: (via.at_x, via.at_y),
        radius: via.size.abs() / 2.0,
    }
}

fn via_hole_shape(via: &PcbVia) -> CopperShape {
    CopperShape::Circle {
        center: (via.at_x, via.at_y),
        radius: via.drill.abs() / 2.0,
    }
}

fn pad_policy_applies(pad: &PcbPad) -> bool {
    pad.kind == "thru_hole"
}

fn copper_span_indices(
    authored: &[String],
    copper_stack: &[String],
    layer_index: &HashMap<String, usize>,
) -> Vec<usize> {
    if authored.iter().any(|layer| layer == "*.Cu") {
        return (0..copper_stack.len()).collect();
    }
    let mut first = None;
    let mut last = None;
    for layer in authored {
        if let Some(&index) = layer_index.get(layer) {
            first.get_or_insert(index);
            last = Some(index);
        }
    }
    match (first, last) {
        (Some(start), Some(end)) => (start.min(end)..=start.max(end)).collect(),
        _ => Vec::new(),
    }
}

fn pad_copper_indices(
    authored: &[String],
    copper_stack: &[String],
    layer_index: &HashMap<String, usize>,
) -> Vec<usize> {
    if authored.iter().any(|layer| layer == "*.Cu") {
        return (0..copper_stack.len()).collect();
    }
    let has_fb = authored.iter().any(|item| item == "F&B.Cu");
    let mut mask = LayerMask::empty();
    for layer in authored {
        if let Some(&index) = layer_index.get(layer) {
            mask.insert(index);
        }
    }
    if has_fb {
        for name in ["F.Cu", "B.Cu"] {
            if let Some(&index) = layer_index.get(name) {
                mask.insert(index);
            }
        }
    }
    (0..copper_stack.len())
        .filter(|&index| mask.contains(index))
        .collect()
}

fn via_conditional_mask(via: &PcbVia, indices: &[usize]) -> LayerMask {
    let first = indices.first().copied();
    let last = indices.last().copied();
    let is_end = |index: usize| first == Some(index) || last == Some(index);
    let mut mask = LayerMask::empty();
    if via.start_end_only == Some(true) {
        for &index in indices {
            if !is_end(index) {
                mask.insert(index);
            }
        }
        return mask;
    }
    if via.remove_unused_layers != Some(true) {
        return mask;
    }
    for &index in indices {
        if !(via.keep_end_layers == Some(true) && is_end(index)) {
            mask.insert(index);
        }
    }
    mask
}

fn pad_conditional_mask(pad: &PcbPad, indices: &[usize], copper_stack: &[String]) -> LayerMask {
    let mut mask = LayerMask::empty();
    if !pad_policy_applies(pad) || pad.remove_unused_layers != Some(true) {
        return mask;
    }
    for &index in indices {
        if !(pad.keep_end_layers == Some(true)
            && matches!(copper_stack[index].as_str(), "F.Cu" | "B.Cu"))
        {
            mask.insert(index);
        }
    }
    mask
}

fn pad_shapes(pad: &PcbPad, placement: FootprintPlacement) -> Vec<CopperShape> {
    let anchor = transformed_pad_position(pad, placement);
    let angle = -pad.angle.to_radians();
    let (lsx, lsy) = placement.conjugate_scale(pad.angle - placement.angle);
    let lin = placement.linear_scale();
    let center = place_local((pad.offset.x * lsx, pad.offset.y * lsy), anchor, angle);
    let size_x = pad.size_x.abs() * if pad.shape == "circle" { lin } else { lsx };
    let size_y = pad.size_y.abs() * if pad.shape == "circle" { lin } else { lsy };
    match pad.shape.as_str() {
        "circle" => vec![CopperShape::Circle {
            center,
            radius: size_x / 2.0,
        }],
        "oval" => {
            let (start, end, width) = if size_x >= size_y {
                let half = (size_x - size_y) / 2.0;
                ((-half, 0.0), (half, 0.0), size_y)
            } else {
                let half = (size_y - size_x) / 2.0;
                ((0.0, -half), (0.0, half), size_x)
            };
            vec![CopperShape::Capsule {
                start: place_local(start, center, angle),
                end: place_local(end, center, angle),
                radius: width / 2.0,
            }]
        }
        "roundrect" => vec![CopperShape::Polygon(roundrect_points(
            center,
            angle,
            size_x,
            size_y,
            pad.roundrect_rratio.unwrap_or(0.25),
        ))],
        "trapezoid" => vec![CopperShape::Polygon(trapezoid_points(pad, center, angle))],
        "custom" => custom_pad_shapes(pad, center, angle),
        _ => vec![CopperShape::Polygon(rectangle_points(
            center, angle, size_x, size_y,
        ))],
    }
}

fn pad_hole_shapes(pad: &PcbPad, placement: FootprintPlacement) -> Vec<CopperShape> {
    let center = transformed_pad_position(pad, placement);
    let Some(drill) = &pad.drill else {
        return Vec::new();
    };
    let (lsx, lsy) = placement.conjugate_scale(pad.angle - placement.angle);
    let lin = placement.linear_scale();
    let raw_w = drill.width.abs();
    let raw_h = drill.height.unwrap_or(drill.width).abs();
    let is_round = (raw_w - raw_h).abs() <= GEOMETRY_TOLERANCE_MM;
    let width = raw_w * if is_round { lin } else { lsx };
    let height = raw_h * if is_round { lin } else { lsy };
    if width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    if (width - height).abs() <= GEOMETRY_TOLERANCE_MM {
        return vec![CopperShape::Circle {
            center,
            radius: width / 2.0,
        }];
    }
    let angle = -pad.angle.to_radians();
    let (start, end, diameter) = if width >= height {
        let half = (width - height) / 2.0;
        ((-half, 0.0), (half, 0.0), height)
    } else {
        let half = (height - width) / 2.0;
        ((0.0, -half), (0.0, half), width)
    };
    vec![CopperShape::Capsule {
        start: place_local(start, center, angle),
        end: place_local(end, center, angle),
        radius: diameter / 2.0,
    }]
}

fn custom_pad_shapes(pad: &PcbPad, center: Point, angle: f64) -> Vec<CopperShape> {
    let mut shapes = if pad
        .custom_options
        .as_ref()
        .and_then(|options| options.anchor.as_deref())
        == Some("circle")
    {
        vec![CopperShape::Circle {
            center,
            radius: pad.size_x.abs().min(pad.size_y.abs()) / 2.0,
        }]
    } else {
        vec![CopperShape::Polygon(rectangle_points(
            center,
            angle,
            pad.size_x.abs(),
            pad.size_y.abs(),
        ))]
    };
    for primitive in &pad.custom_primitives {
        if primitive.kind != "gr_poly" || primitive.points.len() < 2 {
            continue;
        }
        let points = primitive
            .points
            .iter()
            .map(|point| place_local((point.x, point.y), center, angle))
            .collect::<Vec<_>>();
        if points.len() >= 3 {
            shapes.push(CopperShape::Polygon(points.clone()));
        }
        let radius = primitive.width.unwrap_or_default().abs() / 2.0;
        if radius > 0.0 {
            for edge in points.windows(2) {
                shapes.push(CopperShape::Capsule {
                    start: edge[0],
                    end: edge[1],
                    radius,
                });
            }
        }
    }
    shapes
}

fn rectangle_points(center: Point, angle: f64, size_x: f64, size_y: f64) -> Vec<Point> {
    let half_x = size_x / 2.0;
    let half_y = size_y / 2.0;
    [
        (-half_x, -half_y),
        (half_x, -half_y),
        (half_x, half_y),
        (-half_x, half_y),
    ]
    .into_iter()
    .map(|point| place_local(point, center, angle))
    .collect()
}

fn trapezoid_points(pad: &PcbPad, center: Point, angle: f64) -> Vec<Point> {
    let half_x = pad.size_x.abs() / 2.0;
    let half_y = pad.size_y.abs() / 2.0;
    let delta_x = pad.rect_delta_x.unwrap_or_default() / 2.0;
    let delta_y = pad.rect_delta_y.unwrap_or_default() / 2.0;
    [
        (-half_x - delta_y, half_y + delta_x),
        (half_x + delta_y, half_y - delta_x),
        (half_x - delta_y, -half_y + delta_x),
        (-half_x + delta_y, -half_y - delta_x),
    ]
    .into_iter()
    .map(|point| place_local(point, center, angle))
    .collect()
}

fn roundrect_points(center: Point, angle: f64, size_x: f64, size_y: f64, ratio: f64) -> Vec<Point> {
    let half_x = size_x / 2.0;
    let half_y = size_y / 2.0;
    let radius = (size_x.min(size_y) * ratio).clamp(0.0, half_x.min(half_y));
    if radius <= GEOMETRY_TOLERANCE_MM {
        return rectangle_points(center, angle, size_x, size_y);
    }
    let corners = [
        (-half_x + radius, -half_y + radius, PI),
        (half_x - radius, -half_y + radius, 1.5 * PI),
        (half_x - radius, half_y - radius, 0.0),
        (-half_x + radius, half_y - radius, 0.5 * PI),
    ];
    let mut points = Vec::with_capacity(36);
    for (cx, cy, start) in corners {
        for step in 0..=8 {
            let theta = start + step as f64 * PI / 16.0;
            points.push(place_local(
                (cx + radius * theta.cos(), cy + radius * theta.sin()),
                center,
                angle,
            ));
        }
    }
    points
}

fn place_local(point: Point, center: Point, angle: f64) -> Point {
    (
        center.0 + point.0 * angle.cos() - point.1 * angle.sin(),
        center.1 + point.0 * angle.sin() + point.1 * angle.cos(),
    )
}
