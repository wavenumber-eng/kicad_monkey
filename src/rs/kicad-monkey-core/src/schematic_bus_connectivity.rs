use crate::schematic_bus::expand_schematic_bus_label_from_map;
use crate::schematic_segment_index::{SchematicSegment, SchematicSegmentIndex};
use crate::{
    SchematicBusExpansionErrorKind, SchematicDefinition, SchematicLabelScope, SchematicPoint,
    SourceBundleError, SourceBundleErrorKind, is_schematic_bus_label,
};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(i8)]
pub enum SchematicDriverPriority {
    Invalid = -1,
    None = 0,
    Pin = 1,
    SheetPin = 2,
    HierarchicalLabel = 3,
    LocalLabel = 4,
    LocalPowerPin = 5,
    GlobalPowerPin = 6,
    Global = 7,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicBusDriverKind {
    LocalLabel,
    GlobalLabel,
    HierarchicalLabel,
    SheetPin,
}

impl SchematicBusDriverKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocalLabel => "local_label",
            Self::GlobalLabel => "global_label",
            Self::HierarchicalLabel => "hier_label",
            Self::SheetPin => "sheet_pin",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicBusDriver {
    pub text: String,
    pub at: SchematicPoint,
    pub priority: SchematicDriverPriority,
    pub kind: SchematicBusDriverKind,
    pub source_uuid: String,
    pub source_order: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicBusSubgraph {
    pub coords: Vec<SchematicPoint>,
    pub drivers: Vec<SchematicBusDriver>,
    pub tap_wire_coords: Vec<SchematicPoint>,
    pub chosen_name: String,
    pub chosen_priority: SchematicDriverPriority,
    pub chosen_kind: Option<SchematicBusDriverKind>,
    pub members: Vec<String>,
    /// Aliases the chosen name's expansion met again inside their own
    /// expansion; each is one scalar member of `members`.
    pub repeated_aliases: Vec<String>,
}

pub fn build_schematic_bus_subgraphs(
    definition: &SchematicDefinition,
) -> Result<Vec<SchematicBusSubgraph>, SourceBundleError> {
    let aliases = collect_schematic_bus_aliases(definition)?;
    let mut geometry = SchematicConnectivityGeometry::build(definition)?;
    build_schematic_bus_subgraphs_with_geometry(definition, &aliases, &mut geometry)
}

pub(crate) struct SchematicConnectivityGeometry {
    bus_union: PointUnion,
    bus_index: SchematicSegmentIndex,
    wire_index: SchematicSegmentIndex,
}

impl SchematicConnectivityGeometry {
    pub(crate) fn build(definition: &SchematicDefinition) -> Result<Self, SourceBundleError> {
        let (bus_segments, bus_union) = collect_bus_segments(definition);
        let wire_segments = collect_wire_segments(definition);
        let bus_index = SchematicSegmentIndex::build(bus_segments, &definition.source_path)?;
        let wire_index = SchematicSegmentIndex::build(wire_segments, &definition.source_path)?;
        Ok(Self {
            bus_union,
            bus_index,
            wire_index,
        })
    }

    pub(crate) fn bus_index(&self) -> &SchematicSegmentIndex {
        &self.bus_index
    }

    pub(crate) fn wire_index(&self) -> &SchematicSegmentIndex {
        &self.wire_index
    }
}

pub(crate) fn build_schematic_bus_subgraphs_with_geometry<'a>(
    definition: &'a SchematicDefinition,
    aliases: &HashMap<&'a str, &'a [String]>,
    geometry: &mut SchematicConnectivityGeometry,
) -> Result<Vec<SchematicBusSubgraph>, SourceBundleError> {
    BusBuilder::new(definition, aliases, geometry)?.build()
}

pub(crate) fn collect_schematic_bus_aliases(
    definition: &SchematicDefinition,
) -> Result<HashMap<&str, &[String]>, SourceBundleError> {
    let mut aliases = HashMap::with_capacity(definition.bus_aliases.len());
    for alias in &definition.bus_aliases {
        aliases.insert(alias.name.as_str(), alias.members.as_slice());
    }
    Ok(aliases)
}

struct BusBuilder<'a, 'g> {
    definition: &'a SchematicDefinition,
    aliases: &'g HashMap<&'a str, &'a [String]>,
    bus_union: &'g mut PointUnion,
    bus_index: &'g SchematicSegmentIndex,
    wire_index: &'g SchematicSegmentIndex,
}

impl<'a, 'g> BusBuilder<'a, 'g> {
    fn new(
        definition: &'a SchematicDefinition,
        aliases: &'g HashMap<&'a str, &'a [String]>,
        geometry: &'g mut SchematicConnectivityGeometry,
    ) -> Result<Self, SourceBundleError> {
        Ok(Self {
            definition,
            aliases,
            bus_union: &mut geometry.bus_union,
            bus_index: &geometry.bus_index,
            wire_index: &geometry.wire_index,
        })
    }

    fn build(mut self) -> Result<Vec<SchematicBusSubgraph>, SourceBundleError> {
        let taps = self.collect_taps()?;
        let (mut out, root_to_index) = self.realize_physical_subgraphs(taps)?;
        let mut orphans = Vec::new();
        for driver in self.collect_drivers()? {
            if let Some(index) = self.find_subgraph(driver.at, &root_to_index)? {
                out[index].drivers.push(driver);
            } else if self.is_bus_form(&driver.text)? {
                orphans.push(driver);
            }
        }
        self.add_orphan_subgraphs(&mut out, orphans)?;
        self.resolve_names(&mut out)?;
        Ok(out)
    }

    fn collect_taps(&mut self) -> Result<Vec<(SchematicPoint, SchematicPoint)>, SourceBundleError> {
        let mut taps = Vec::new();
        for entry in &self.definition.bus_entries {
            let a = entry.at;
            let b = entry
                .wire_end()
                .ok_or_else(|| schematic_error(self.definition, "bus-entry endpoint overflows"))?;
            let (bus_side, wire_side) = self.classify_tap(a, b)?;
            let bus_point = self.bus_union.add(bus_side);
            if let Some(segment) = self.first_bus_segment(bus_side)? {
                let endpoint = self.bus_union.add(segment.a);
                self.bus_union.union(bus_point, endpoint);
            }
            taps.push((bus_side, wire_side));
        }
        Ok(taps)
    }

    fn classify_tap(
        &mut self,
        a: SchematicPoint,
        b: SchematicPoint,
    ) -> Result<(SchematicPoint, SchematicPoint), SourceBundleError> {
        let a_bus = self.on_bus(a)?;
        let b_bus = self.on_bus(b)?;
        if a_bus && !b_bus {
            return Ok((a, b));
        }
        if b_bus && !a_bus {
            return Ok((b, a));
        }
        if a_bus && b_bus {
            let a_wire = self.on_wire(a)?;
            let b_wire = self.on_wire(b)?;
            if a_wire && !b_wire {
                return Ok((b, a));
            }
            return Ok((a, b));
        }
        Ok((b, a))
    }

    fn realize_physical_subgraphs(
        &mut self,
        taps: Vec<(SchematicPoint, SchematicPoint)>,
    ) -> Result<(Vec<SchematicBusSubgraph>, HashMap<usize, usize>), SourceBundleError> {
        let groups = self.bus_union.groups();
        let mut out = Vec::with_capacity(groups.len());
        let mut root_to_index = HashMap::with_capacity(groups.len());
        for (root, mut coords) in groups {
            coords.sort_unstable();
            root_to_index.insert(root, out.len());
            out.push(empty_subgraph(coords));
        }
        for (bus_side, wire_side) in taps {
            let root = self
                .bus_union
                .root_for_point(bus_side)
                .ok_or_else(|| schematic_error(self.definition, "bus tap root is missing"))?;
            let index = *root_to_index
                .get(&root)
                .ok_or_else(|| schematic_error(self.definition, "bus tap subgraph is missing"))?;
            out[index].tap_wire_coords.push(wire_side);
        }
        Ok((out, root_to_index))
    }

    fn collect_drivers(&mut self) -> Result<Vec<SchematicBusDriver>, SourceBundleError> {
        let mut drivers = Vec::new();
        for scope in [
            SchematicLabelScope::Local,
            SchematicLabelScope::Global,
            SchematicLabelScope::Hierarchical,
        ] {
            for label in self
                .definition
                .labels
                .iter()
                .filter(|label| label.scope == scope)
            {
                let (priority, kind) = label_driver_type(scope);
                self.push_driver(
                    &mut drivers,
                    &label.text,
                    label.at,
                    priority,
                    kind,
                    &label.uuid,
                )?;
            }
        }
        for sheet in &self.definition.sheets {
            for pin in &sheet.pins {
                self.push_driver(
                    &mut drivers,
                    &pin.name,
                    pin.at,
                    SchematicDriverPriority::SheetPin,
                    SchematicBusDriverKind::SheetPin,
                    &pin.uuid,
                )?;
            }
        }
        Ok(drivers)
    }

    fn push_driver(
        &mut self,
        drivers: &mut Vec<SchematicBusDriver>,
        text: &str,
        at: SchematicPoint,
        priority: SchematicDriverPriority,
        kind: SchematicBusDriverKind,
        source_uuid: &str,
    ) -> Result<(), SourceBundleError> {
        drivers.push(SchematicBusDriver {
            text: text.to_owned(),
            at,
            priority,
            kind,
            source_uuid: source_uuid.to_owned(),
            source_order: drivers.len(),
        });
        Ok(())
    }

    fn find_subgraph(
        &mut self,
        point: SchematicPoint,
        root_to_index: &HashMap<usize, usize>,
    ) -> Result<Option<usize>, SourceBundleError> {
        if let Some(root) = self.bus_union.root_for_point(point) {
            return Ok(root_to_index.get(&root).copied());
        }
        let Some(segment) = self.first_bus_segment(point)? else {
            return Ok(None);
        };
        let root = self
            .bus_union
            .root_for_point(segment.a)
            .ok_or_else(|| schematic_error(self.definition, "bus segment root is missing"))?;
        Ok(root_to_index.get(&root).copied())
    }

    fn add_orphan_subgraphs(
        &mut self,
        out: &mut Vec<SchematicBusSubgraph>,
        orphans: Vec<SchematicBusDriver>,
    ) -> Result<(), SourceBundleError> {
        struct OrphanGroup {
            output_index: usize,
            coords: HashSet<SchematicPoint>,
        }

        let mut by_text = HashMap::<String, OrphanGroup>::new();
        for driver in orphans {
            let index = if let Some(group) = by_text.get_mut(&driver.text) {
                if !group.coords.contains(&driver.at) {
                    group.coords.insert(driver.at);
                    out[group.output_index].coords.push(driver.at);
                }
                group.output_index
            } else {
                let index = out.len();
                by_text.insert(
                    driver.text.clone(),
                    OrphanGroup {
                        output_index: index,
                        coords: HashSet::from([driver.at]),
                    },
                );
                out.push(empty_subgraph(vec![driver.at]));
                index
            };
            out[index].drivers.push(driver);
        }
        for group in by_text.values() {
            out[group.output_index].coords.sort_unstable();
        }
        Ok(())
    }

    fn resolve_names(&mut self, out: &mut [SchematicBusSubgraph]) -> Result<(), SourceBundleError> {
        for subgraph in out {
            let mut best: Option<&SchematicBusDriver> = None;
            for driver in &subgraph.drivers {
                if !self.is_bus_form(&driver.text)? {
                    continue;
                }
                if best.is_none_or(|current| driver_precedes(driver, current)) {
                    best = Some(driver);
                }
            }
            let Some(best) = best else {
                continue;
            };
            let chosen_name = best.text.clone();
            let chosen_priority = best.priority;
            let chosen_kind = best.kind;
            let expansion = expand_schematic_bus_label_from_map(&chosen_name, self.aliases)
                .map_err(|error| bus_expansion_error(self.definition, error))?;
            subgraph.chosen_name = chosen_name;
            subgraph.chosen_priority = chosen_priority;
            subgraph.chosen_kind = Some(chosen_kind);
            subgraph.members = expansion.members;
            subgraph.repeated_aliases = expansion.repeated_aliases;
        }
        Ok(())
    }

    fn is_bus_form(&self, text: &str) -> Result<bool, SourceBundleError> {
        if self.aliases.contains_key(text) {
            return Ok(true);
        }
        is_schematic_bus_label(text).map_err(|error| bus_expansion_error(self.definition, error))
    }

    fn on_bus(&mut self, point: SchematicPoint) -> Result<bool, SourceBundleError> {
        self.bus_index.any_containing(point)
    }

    fn on_wire(&mut self, point: SchematicPoint) -> Result<bool, SourceBundleError> {
        self.wire_index.any_containing(point)
    }

    fn first_bus_segment(
        &mut self,
        point: SchematicPoint,
    ) -> Result<Option<SchematicSegment>, SourceBundleError> {
        self.bus_index.first_containing(point)
    }
}

fn collect_bus_segments(definition: &SchematicDefinition) -> (Vec<SchematicSegment>, PointUnion) {
    let mut segments = Vec::new();
    let mut union = PointUnion::default();
    for bus in &definition.buses {
        let mut previous = None;
        for point in &bus.points {
            let current = union.add(*point);
            if let Some((previous_index, previous_point)) = previous
                && let Some(segment) = SchematicSegment::new(previous_point, *point, segments.len())
            {
                union.union(previous_index, current);
                segments.push(segment);
            }
            previous = Some((current, *point));
        }
    }
    (segments, union)
}

fn collect_wire_segments(definition: &SchematicDefinition) -> Vec<SchematicSegment> {
    let mut segments = Vec::new();
    for wire in &definition.wires {
        for points in wire.points.windows(2) {
            if let Some(segment) = SchematicSegment::new(points[0], points[1], segments.len()) {
                segments.push(segment);
            }
        }
    }
    segments
}

fn label_driver_type(
    scope: SchematicLabelScope,
) -> (SchematicDriverPriority, SchematicBusDriverKind) {
    match scope {
        SchematicLabelScope::Local => (
            SchematicDriverPriority::LocalLabel,
            SchematicBusDriverKind::LocalLabel,
        ),
        SchematicLabelScope::Global => (
            SchematicDriverPriority::Global,
            SchematicBusDriverKind::GlobalLabel,
        ),
        SchematicLabelScope::Hierarchical => (
            SchematicDriverPriority::HierarchicalLabel,
            SchematicBusDriverKind::HierarchicalLabel,
        ),
    }
}

fn driver_precedes(candidate: &SchematicBusDriver, current: &SchematicBusDriver) -> bool {
    candidate.priority > current.priority
        || (candidate.priority == current.priority
            && (candidate.text < current.text
                || (candidate.text == current.text
                    && candidate.source_order < current.source_order)))
}

fn empty_subgraph(coords: Vec<SchematicPoint>) -> SchematicBusSubgraph {
    SchematicBusSubgraph {
        coords,
        drivers: Vec::new(),
        tap_wire_coords: Vec::new(),
        chosen_name: String::new(),
        chosen_priority: SchematicDriverPriority::None,
        chosen_kind: None,
        members: Vec::new(),
        repeated_aliases: Vec::new(),
    }
}

#[derive(Default)]
struct PointUnion {
    index_by_point: HashMap<SchematicPoint, usize>,
    points: Vec<SchematicPoint>,
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl PointUnion {
    fn add(&mut self, point: SchematicPoint) -> usize {
        if let Some(index) = self.index_by_point.get(&point) {
            return *index;
        }
        let index = self.points.len();
        self.index_by_point.insert(point, index);
        self.points.push(point);
        self.parent.push(index);
        self.rank.push(0);
        index
    }

    fn root(&mut self, index: usize) -> usize {
        let mut root = index;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        let mut current = index;
        while self.parent[current] != root {
            let next = self.parent[current];
            self.parent[current] = root;
            current = next;
        }
        root
    }

    fn root_for_point(&mut self, point: SchematicPoint) -> Option<usize> {
        let index = self.index_by_point.get(&point).copied()?;
        Some(self.root(index))
    }

    fn union(&mut self, left: usize, right: usize) {
        let mut left = self.root(left);
        let mut right = self.root(right);
        if left == right {
            return;
        }
        if self.rank[left] < self.rank[right] {
            std::mem::swap(&mut left, &mut right);
        }
        self.parent[right] = left;
        if self.rank[left] == self.rank[right] {
            self.rank[left] = self.rank[left].saturating_add(1);
        }
    }

    fn groups(&mut self) -> Vec<(usize, Vec<SchematicPoint>)> {
        let mut groups = BTreeMap::<usize, Vec<SchematicPoint>>::new();
        for index in 0..self.points.len() {
            let root = self.root(index);
            groups.entry(root).or_default().push(self.points[index]);
        }
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by_key(|(_, points)| points.iter().min().copied());
        groups
    }
}

fn schematic_error(
    definition: &SchematicDefinition,
    message: impl Into<String>,
) -> SourceBundleError {
    SourceBundleError::new(
        SourceBundleErrorKind::Schematic,
        Some(&definition.source_path),
        message,
    )
}

fn bus_expansion_error(
    definition: &SchematicDefinition,
    error: crate::SchematicBusExpansionError,
) -> SourceBundleError {
    let kind = if error.kind == SchematicBusExpansionErrorKind::ResourceLimit {
        SourceBundleErrorKind::ResourceLimit
    } else {
        SourceBundleErrorKind::Schematic
    };
    SourceBundleError::new(kind, Some(&definition.source_path), error.to_string())
}
