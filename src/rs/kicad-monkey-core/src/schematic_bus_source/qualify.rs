use super::*;
use crate::schematic_annotation_source::{
    native_line_exact as exact, native_line_hit as hit,
    native_line_hit_with_accuracy as hit_with_accuracy, native_line_parameter as parameter,
};

#[derive(Clone, Copy)]
struct Line {
    row: usize,
    points: [SchematicPoint; 2],
}
struct Union {
    parent: Vec<usize>,
    rank: Vec<u8>,
}
impl Union {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }
    fn root(
        &mut self,
        mut index: usize,
        budget: &mut Budget<'_>,
    ) -> Result<usize, SourceBundleError> {
        while self.parent[index] != index {
            budget.work(1)?;
            self.parent[index] = self.parent[self.parent[index]];
            index = self.parent[index];
        }
        Ok(index)
    }
    fn join(
        &mut self,
        a: usize,
        b: usize,
        budget: &mut Budget<'_>,
    ) -> Result<(), SourceBundleError> {
        let (mut a, mut b) = (self.root(a, budget)?, self.root(b, budget)?);
        if a != b {
            if self.rank[a] < self.rank[b] {
                std::mem::swap(&mut a, &mut b);
            }
            self.parent[b] = a;
            if self.rank[a] == self.rank[b] {
                self.rank[a] += 1;
            }
        }
        Ok(())
    }
}
fn issue(
    out: &mut SchematicStandaloneBusSource<'_>,
    row: usize,
    reason: impl ToString,
    budget: &mut Budget<'_>,
) -> Result<(), SourceBundleError> {
    budget.slots(1)?;
    let source = &out.records[row];
    out.issues.push(SchematicBusSourceIssue {
        selector: source.selector,
        source_range: source.form.source_range.clone(),
        reason: reason.to_string(),
    });
    Ok(())
}
fn contact(
    line: Line,
    point: SchematicPoint,
    records: &[SchematicBusSourceRecord<'_>],
) -> SchematicBusLineContact {
    SchematicBusLineContact {
        bus: records[line.row].selector,
        vertex: line
            .points
            .iter()
            .position(|p| *p == point)
            .map(|v| v as u8),
        parameter: parameter(point, line.points),
        tolerant: !exact(point, line.points),
    }
}
fn hits(
    lines: &[Line],
    point: SchematicPoint,
    budget: &mut Budget<'_>,
) -> Result<Result<Vec<usize>, SourceBundleError>, SourceBundleError> {
    let mut result = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        budget.work(1)?;
        match hit(point, line.points, budget.path) {
            Ok(true) => {
                budget.slots(1)?;
                result.push(index);
            }
            Ok(false) => {}
            Err(error) if error.kind == SourceBundleErrorKind::Schematic => return Ok(Err(error)),
            Err(error) => return Err(error),
        }
    }
    Ok(Ok(result))
}

// GetBus asks only for the first native RTree hit. We issue existence, never
// its arbitrary candidate identity. Stored endpoints always hit; otherwise an
// explicit positive native-loaded width must supply the stroke-aware radius.
// A bus of no width resolves its pen later, but never past the widest pen it
// can resolve to: a point beyond that pen's reach is off it.
fn get_bus_presence(
    buses: &[Line],
    records: &[SchematicBusSourceRecord<'_>],
    point: SchematicPoint,
    geometry_complete: bool,
    budget: &mut Budget<'_>,
) -> Result<Result<Option<bool>, SourceBundleError>, SourceBundleError> {
    let widest_reach = budget
        .limits
        .widest_default_bus_pen_iu
        .max(0)
        .saturating_div(2)
        .saturating_add(1);
    let mut unknown = !geometry_complete;
    for bus in buses {
        budget.work(1)?;
        if bus.points.contains(&point) {
            return Ok(Ok(Some(true)));
        }
        // The raw standalone/native-default profile has no external width
        // overrides. Fresh default pen widths are nonnegative, so zero exact
        // centerline distance proves presence at every permitted radius. It
        // selects no RTree candidate, near hit, absence or numeric style.
        let default_width = matches!(&records[bus.row].native_bus_hit_radius_iu, Ok(None))
            && matches!(
                &records[bus.row].stroke,
                Ok(None)
                    | Ok(Some(SchematicWireStroke {
                        width_iu: None | Some(0),
                        ..
                    }))
            );
        if default_width && exact(point, bus.points) {
            return Ok(Ok(Some(true)));
        }
        let (radius, resolved) = match &records[bus.row].native_bus_hit_radius_iu {
            Ok(Some(radius)) => (*radius, true),
            Ok(None) if widest_reach < i64::from(i32::MAX) => (widest_reach, false),
            Ok(None) | Err(_) => {
                unknown = true;
                continue;
            }
        };
        match hit_with_accuracy(point, bus.points, radius, budget.path) {
            Ok(true) if resolved => return Ok(Ok(Some(true))),
            Ok(true) => unknown = true,
            Ok(false) => {}
            Err(error) if error.kind == SourceBundleErrorKind::Schematic => return Ok(Err(error)),
            Err(error) => return Err(error),
        }
    }
    Ok(Ok((!unknown).then_some(false)))
}

#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "standalone bus qualification evaluates bus lines, entries, junctions, and pin vetoes together"
)]
pub(super) fn apply(
    out: &mut SchematicStandaloneBusSource<'_>,
    budget: &mut Budget<'_>,
    pin_context: Option<&crate::SchematicNativePinContext<'_>>,
    qualify_vectors: bool,
) -> Result<(), SourceBundleError> {
    use SchematicBusSourceKind as Kind;
    let (mut buses, mut wires, mut complete) = (Vec::new(), Vec::new(), true);
    let mut bus_geometry_complete = true;
    let mut symbol_count = 0usize;
    let mut sheets = false;
    for index in 0..out.records.len() {
        budget.work(1)?;
        let row = &out.records[index];
        symbol_count += usize::from(row.selector.kind == Kind::Symbol);
        sheets |= row.selector.kind == Kind::Sheet;
        let mut reasons = Vec::new();
        if let Err(error) = &row.uuid {
            reasons.push(format!("independent source UUID unavailable: {error}"));
        }
        if matches!(row.selector.kind, Kind::Bus | Kind::Wire) {
            match &row.geometry {
                Ok(Some(SchematicBusGeometry::Line(points))) if points[0].at != points[1].at => {
                    let line = Line {
                        row: index,
                        points: points.map(|p| p.at),
                    };
                    if row.selector.kind == Kind::Bus {
                        buses.push(line);
                    } else {
                        wires.push(line);
                    }
                }
                Ok(_) => {
                    complete = false;
                    bus_geometry_complete &= row.selector.kind != Kind::Bus;
                    reasons.push(
                        "zero-length original line leaves native point-map context unqualified"
                            .into(),
                    );
                }
                Err(error) => {
                    complete = false;
                    bus_geometry_complete &= row.selector.kind != Kind::Bus;
                    reasons.push(format!("original line context unavailable: {error}"));
                }
            }
        } else if let Err(error) = &row.geometry {
            complete = false;
            reasons.push(format!("original point/entry context unavailable: {error}"));
        }
        if let Err(error) = &row.stroke {
            reasons.push(format!("independent entry/bus stroke unavailable: {error}"));
        }
        if let Err(error) = &row.native_bus_hit_radius_iu {
            reasons.push(format!(
                "explicit native GetBus radius unavailable: {error}"
            ));
        }
        if let Err(error) = &row.label {
            reasons.push(format!("literal bus/member label unavailable: {error}"));
        }
        if row.selector.kind == Kind::Alias {
            reasons.push(
                "alias declarations/grouped buses remain outside the fixed-vector profile".into(),
            );
        }
        for reason in reasons {
            issue(out, index, reason, budget)?;
        }
    }
    let pin_count = pin_context.map_or(0, |context| context.pins().len());
    budget.work(pin_count)?;
    budget.slots(pin_count)?;
    let pins = pin_context
        .map(|context| {
            context
                .pins()
                .iter()
                .map(|pin| pin.facts().position.at)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let pin_complete = pin_context.map_or(symbol_count == 0, |context| context.is_complete());
    complete &= pin_complete && !sheets;
    let mut union = Union::new(buses.len());
    let mut bad = BTreeSet::new();
    let mut sites = Vec::<(Vec<usize>, SchematicBusContactSite)>::new();
    let mut endpoints = BTreeMap::<SchematicPoint, Vec<usize>>::new();
    for (index, line) in buses.iter().enumerate() {
        for point in line.points {
            budget.work(1)?;
            endpoints.entry(point).or_default().push(index);
        }
    }
    for (point, indices) in &endpoints {
        let first = indices[0];
        for index in indices {
            union.join(first, *index, budget)?;
        }
        budget.slots(
            indices
                .len()
                .checked_mul(2)
                .ok_or_else(|| resource(budget.path, "bus endpoint site overflow"))?,
        )?;
        sites.push((
            indices.clone(),
            SchematicBusContactSite {
                source: out.records[buses[first].row].selector,
                position: *point,
                authority: SchematicBusContactAuthority::StoredEndpoint,
                contacts: indices
                    .iter()
                    .map(|i| contact(buses[*i], *point, &out.records))
                    .collect(),
            },
        ));
    }
    for (index, line) in buses.iter().enumerate() {
        for pin in &pins {
            budget.work(1)?;
            if line.points.contains(pin) {
                bad.insert(index);
                issue(
                    out,
                    line.row,
                    "native scalar pin coincides with a bus endpoint; mixed signal context remains unqualified",
                    budget,
                )?;
            }
        }
    }
    // Native junctions insert exact passing lines into the point map. Bus/wire
    // mixtures and native GetBus-only near hits are deliberately not guessed.
    for row_index in 0..out.records.len() {
        if out.records[row_index].selector.kind != Kind::Junction {
            continue;
        }
        let selector = out.records[row_index].selector;
        let point = match &out.records[row_index].geometry {
            Ok(Some(SchematicBusGeometry::Point(point))) => point.at,
            _ => {
                out.junctions.push(SchematicBusJunctionFacts {
                    junction: selector,
                    role: SchematicBusJunctionRole::Unqualified,
                });
                continue;
            }
        };
        let candidates = match hits(&buses, point, budget)? {
            Ok(hits) => hits,
            Err(error) => {
                out.junctions.push(SchematicBusJunctionFacts {
                    junction: selector,
                    role: SchematicBusJunctionRole::Unqualified,
                });
                bad.extend(0..buses.len());
                issue(out, row_index, error, budget)?;
                continue;
            }
        };
        let bus_presence =
            match get_bus_presence(&buses, &out.records, point, bus_geometry_complete, budget)? {
                Ok(presence) => presence,
                Err(error) => {
                    issue(out, row_index, error, budget)?;
                    None
                }
            };
        if candidates.is_empty() && bus_presence == Some(false) {
            out.junctions.push(SchematicBusJunctionFacts {
                junction: selector,
                role: SchematicBusJunctionRole::Scalar,
            });
            continue;
        }
        let mut mixed = false;
        for line in &wires {
            budget.work(1)?;
            mixed |= exact(point, line.points);
        }
        for pin in &pins {
            budget.work(1)?;
            mixed |= *pin == point;
        }
        mixed |= candidates.iter().any(|i| !exact(point, buses[*i].points));
        let role = if mixed || !complete || candidates.is_empty() || bus_presence != Some(true) {
            bad.extend(&candidates);
            issue(
                out,
                row_index,
                "mixed/unqualified bus-junction context; no scalar or vector junction authority issued",
                budget,
            )?;
            SchematicBusJunctionRole::Unqualified
        } else {
            let first = candidates[0];
            for i in &candidates {
                union.join(first, *i, budget)?;
            }
            budget.slots(
                candidates
                    .len()
                    .checked_mul(2)
                    .ok_or_else(|| resource(budget.path, "bus junction site overflow"))?,
            )?;
            sites.push((
                candidates.clone(),
                SchematicBusContactSite {
                    source: selector,
                    position: point,
                    authority: SchematicBusContactAuthority::Junction,
                    contacts: candidates
                        .iter()
                        .map(|i| contact(buses[*i], point, &out.records))
                        .collect(),
                },
            ));
            SchematicBusJunctionRole::Bus
        };
        out.junctions.push(SchematicBusJunctionFacts {
            junction: selector,
            role,
        });
    }
    let mut providers = Vec::<(usize, Vec<usize>, Option<SchematicBusVectorFacts>)>::new();
    for row_index in 0..out.records.len() {
        if !out.records[row_index].selector.kind.label_anchor() {
            continue;
        }
        let point = match &out.records[row_index].geometry {
            Ok(Some(SchematicBusGeometry::Point(point))) => point.at,
            _ => continue,
        };
        let candidates = match hits(&buses, point, budget)? {
            Ok(hits) => hits,
            Err(error) => {
                bad.extend(0..buses.len());
                issue(out, row_index, error, budget)?;
                continue;
            }
        };
        let vector = out.records[row_index]
            .label
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .and_then(|label| label.vector.clone());
        if !qualify_vectors && !matches!(&out.records[row_index].label, Ok(Some(_))) {
            // A malformed label does not erase independent bus geometry, and
            // cannot issue an attachment carrying unavailable literal meaning.
            continue;
        }
        if candidates.is_empty() {
            if vector.is_some() {
                issue(
                    out,
                    row_index,
                    "orphan vector label has no qualified fixed-vector carrier",
                    budget,
                )?;
            }
            continue;
        }
        if (qualify_vectors && vector.is_none()) || !out.records[row_index].selector.kind.label() {
            bad.extend(&candidates);
            issue(
                out,
                row_index,
                "scalar, grouped or unqualified label touches a native bus; mixed signal profile refused",
                budget,
            )?;
            continue;
        }
        let wire_hit = match hits(&wires, point, budget)? {
            Ok(hits) => !hits.is_empty(),
            Err(error) => {
                issue(out, row_index, error, budget)?;
                true
            }
        };
        let mut pin_at_point = false;
        for pin in &pins {
            budget.work(1)?;
            pin_at_point |= *pin == point;
        }
        let mut veto = pin_at_point;
        for other in &out.records {
            budget.work(1)?;
            if other.selector != out.records[row_index].selector
                && (other.selector.kind.label_anchor() || other.selector.kind == Kind::NoConnect)
                && matches!(&other.geometry,Ok(Some(SchematicBusGeometry::Point(p))) if p.at==point)
            {
                veto = true;
            }
        }
        let direct = candidates.iter().any(|i| buses[*i].points.contains(&point));
        let overlap = candidates.len() >= 2;
        if !complete || wire_hit || pin_at_point || (!direct && !overlap && veto) {
            bad.extend(&candidates);
            issue(
                out,
                row_index,
                "complete native bus label point-map/fallback context is outside the qualified profile",
                budget,
            )?;
            continue;
        }
        let first = candidates[0];
        for i in &candidates {
            union.join(first, *i, budget)?;
        }
        budget.slots(
            candidates
                .len()
                .checked_mul(2)
                .ok_or_else(|| resource(budget.path, "bus label site overflow"))?,
        )?;
        sites.push((
            candidates.clone(),
            SchematicBusContactSite {
                source: out.records[row_index].selector,
                position: point,
                authority: if overlap {
                    SchematicBusContactAuthority::LabelOverlap
                } else if direct {
                    SchematicBusContactAuthority::StoredEndpoint
                } else {
                    SchematicBusContactAuthority::LabelFallback
                },
                contacts: candidates
                    .iter()
                    .map(|i| contact(buses[*i], point, &out.records))
                    .collect(),
            },
        ));
        providers.push((row_index, candidates, vector));
    }
    let mut grouped = BTreeMap::<usize, Vec<usize>>::new();
    let mut line_roots = Vec::with_capacity(buses.len());
    for index in 0..buses.len() {
        let root = union.root(index, budget)?;
        line_roots.push(root);
        grouped.entry(root).or_default().push(index);
    }
    let mut bad_roots = BTreeSet::new();
    for index in bad {
        bad_roots.insert(union.root(index, budget)?);
    }
    for (root, indices) in grouped {
        budget.work(providers.len())?;
        budget.slots(providers.len())?;
        let candidates = providers
            .iter()
            .filter(|(_, targets, _)| line_roots[targets[0]] == root)
            .collect::<Vec<_>>();
        if !qualify_vectors {
            let mut group_sites = Vec::new();
            for (targets, site) in &sites {
                budget.work(1)?;
                if line_roots[targets[0]] == root {
                    budget.slots(site.contacts.len() + 1)?;
                    group_sites.push(site.clone());
                }
            }
            budget.slots(indices.len() + candidates.len())?;
            out.authored_groups.push(SchematicAuthoredBusGroupFacts {
                buses: indices
                    .iter()
                    .map(|i| out.records[buses[*i].row].selector)
                    .collect(),
                labels: candidates
                    .iter()
                    .map(|(row, _, _)| out.records[*row].selector)
                    .collect(),
                sites: group_sites,
            });
            continue;
        }
        let Some((_, _, Some(vector))) = candidates.first().copied() else {
            for i in &indices {
                issue(
                    out,
                    buses[*i].row,
                    "unlabelled bus has no proven fixed width; no width invented",
                    budget,
                )?;
            }
            continue;
        };
        let coherent = candidates.iter().all(|(_, _, other)| {
            other.as_ref().is_some_and(|other| {
                other.prefix == vector.prefix
                    && other.low_index == vector.low_index
                    && other.high_index == vector.high_index
            })
        });
        if bad_roots.contains(&root) || !complete || !coherent {
            for i in &indices {
                issue(
                    out,
                    buses[*i].row,
                    "bus group has mixed, incomplete or conflicting vector providers; no electrical group issued",
                    budget,
                )?;
            }
            continue;
        }
        let slots = indices
            .len()
            .checked_add(candidates.len())
            .and_then(|n| n.checked_mul(vector.width as usize))
            .ok_or_else(|| resource(budget.path, "bus group expansion overflow"))?;
        budget.slots(slots)?;
        let mut group_sites = Vec::new();
        for (targets, site) in &sites {
            budget.work(1)?;
            if line_roots[targets[0]] == root {
                budget.slots(site.contacts.len() + 1)?;
                group_sites.push(site.clone());
            }
        }
        out.groups.push(SchematicBusGroupFacts {
            buses: indices
                .iter()
                .map(|i| out.records[buses[*i].row].selector)
                .collect(),
            vector: vector.clone(),
            providers: candidates
                .iter()
                .map(|(row, _, _)| out.records[*row].selector)
                .collect(),
            sites: group_sites,
        });
    }
    if qualify_vectors {
        member_links(out, budget)?;
    }
    entries(
        out,
        budget,
        &buses,
        &wires,
        &pins,
        complete,
        bus_geometry_complete,
    )?;
    Ok(())
}

fn member_links(
    out: &mut SchematicStandaloneBusSource<'_>,
    budget: &mut Budget<'_>,
) -> Result<(), SourceBundleError> {
    let mut links = Vec::new();
    for group in &out.groups {
        for provider in &group.providers {
            for row in &out.records {
                budget.work(1)?;
                let Some(label) = row
                    .label
                    .as_ref()
                    .ok()
                    .and_then(Option::as_ref)
                    .filter(|label| label.vector.is_none())
                else {
                    continue;
                };
                budget.work(label.text.len().saturating_add(group.vector.prefix.len()))?;
                let Some(index) = label
                    .text
                    .strip_prefix(&group.vector.prefix)
                    .and_then(|text| text.parse::<i32>().ok())
                else {
                    continue;
                };
                if index < group.vector.low_index
                    || index > group.vector.high_index
                    || label.text != format!("{}{index}", group.vector.prefix)
                {
                    continue;
                }
                budget.slots(1)?;
                links.push(SchematicBusMemberNameLink {
                    provider: *provider,
                    scalar_label: row.selector,
                    index,
                });
            }
        }
    }
    out.links = links;
    Ok(())
}

#[allow(
    clippy::cognitive_complexity,
    reason = "bus-entry matching classifies every bus-entry endpoint against bus and wire segments"
)]
fn entries(
    out: &mut SchematicStandaloneBusSource<'_>,
    budget: &mut Budget<'_>,
    buses: &[Line],
    wires: &[Line],
    pins: &[SchematicPoint],
    complete: bool,
    bus_geometry_complete: bool,
) -> Result<(), SourceBundleError> {
    for row_index in 0..out.records.len() {
        if out.records[row_index].selector.kind != SchematicBusSourceKind::Entry {
            continue;
        }
        let endpoints = match &out.records[row_index].geometry {
            Ok(Some(SchematicBusGeometry::Entry(points))) => *points,
            _ => continue,
        };
        // Geometry is independent of electrical admission. Retain artwork and
        // publish an explicit unqualified role when native connectivity cannot
        // safely disappear with this source mark.
        let mut candidates = [Vec::new(), Vec::new()];
        let mut presence = [None, None];
        for end in 0..2 {
            match hits(buses, endpoints[end].at, budget)? {
                Ok(hits) => candidates[end] = hits,
                Err(error) => {
                    issue(out, row_index, error, budget)?;
                }
            }
            match get_bus_presence(
                buses,
                &out.records,
                endpoints[end].at,
                bus_geometry_complete,
                budget,
            )? {
                Ok(value) => presence[end] = value,
                Err(error) => issue(out, row_index, error, budget)?,
            }
        }
        let role = if let Some(endpoint) = presence.iter().position(|value| *value == Some(true)) {
            SchematicBusEntryArtworkRole::NativeBusVeto {
                endpoint: endpoint as u8,
            }
        } else {
            let mut occupied = [false, false];
            for end in 0..2 {
                for line in wires {
                    budget.work(1)?;
                    occupied[end] |= line.points.contains(&endpoints[end].at);
                }
                for pin in pins {
                    budget.work(1)?;
                    occupied[end] |= *pin == endpoints[end].at;
                }
                for row in &out.records {
                    budget.work(1)?;
                    if (row.selector.kind.label_anchor()
                        || matches!(
                            row.selector.kind,
                            SchematicBusSourceKind::Junction | SchematicBusSourceKind::NoConnect
                        ))
                        && matches!(&row.geometry,Ok(Some(SchematicBusGeometry::Point(p))) if p.at==endpoints[end].at)
                    {
                        occupied[end] = true;
                    }
                }
            }
            if !complete || (occupied[0] && occupied[1]) {
                issue(
                    out,
                    row_index,
                    "entry may bridge scalar endpoints, or its native context is incomplete; artwork-only lowering has no connectivity authority",
                    budget,
                )?;
                SchematicBusEntryArtworkRole::UnqualifiedConnectivity
            } else {
                SchematicBusEntryArtworkRole::ElectricallyInert
            }
        };
        budget.slots(1 + candidates[0].len() + candidates[1].len())?;
        out.entries.push(SchematicBusEntryArtworkFacts {
            entry: out.records[row_index].selector,
            endpoints,
            role,
            bus_line_witnesses: candidates
                .into_iter()
                .flatten()
                .map(|i| out.records[buses[i].row].selector)
                .collect(),
        });
    }
    Ok(())
}
