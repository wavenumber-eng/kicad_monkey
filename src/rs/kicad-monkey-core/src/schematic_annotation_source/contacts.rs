//! Native point-map incidence and KiCad10.0.5 label interior fallback.
use super::*;
use crate::{SchematicNativePinContext, SchematicNativePinSelector, SchematicNativePowerPin};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicNativeWireParameter {
    pub numerator: i128,
    pub denominator: i128,
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SchematicAnnotationWireContactKind {
    Junction,
    LabelOverlap,
    LabelFallback,
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SchematicAnnotationContactTarget {
    WireEndpoint {
        wire_ordinal: usize,
        vertex: u8,
    },
    /// Original scalar segment 0, before retained source-junction subdivision.
    /// Parameter is the clamped native point projection in source direction.
    WireInterior {
        wire_ordinal: usize,
        source_segment: usize,
        parameter: SchematicNativeWireParameter,
        tolerant: bool,
        authority: SchematicAnnotationWireContactKind,
    },
    Junction {
        junction_ordinal: usize,
    },
    Pin(SchematicNativePinSelector),
    Annotation(SchematicAnnotationSelector),
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicAnnotationContact {
    pub annotation: SchematicAnnotationSelector,
    pub target: SchematicAnnotationContactTarget,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicAnnotationContactIssueKind {
    Wire,
    Bus,
    Junction,
    Annotation,
    Sheet,
    Context,
}
#[derive(Clone, Debug)]
pub struct SchematicAnnotationContactIssue {
    pub kind: SchematicAnnotationContactIssueKind,
    pub ordinal: usize,
    pub source_range: std::ops::Range<usize>,
    pub error: SourceBundleError,
}
#[derive(Clone, Debug, Default)]
pub struct SchematicAnnotationContacts {
    pub contacts: Vec<SchematicAnnotationContact>,
    pub issues: Vec<SchematicAnnotationContactIssue>,
}

#[derive(Clone, Copy)]
struct Line {
    bus: bool,
    ordinal: usize,
    points: [SchematicPoint; 2],
}

impl<'a> SchematicAnnotationSourceView<'a> {
    /// Authorize native incidence before filtering to the caller's retained
    /// targets. Every native source line/annotation participates in context.
    /// No supplied handle, coordinate, UUID or model identity can invent it.
    #[allow(
        clippy::cognitive_complexity,
        clippy::too_many_lines,
        reason = "contact resolution evaluates every annotation, pin, wire, and junction incidence deterministically"
    )]
    pub fn contacts(
        &self,
        annotations: &[&SchematicNativeAnnotation<'a>],
        pins: &[&SchematicNativePowerPin<'a>],
        pin_context: &SchematicNativePinContext<'a>,
        wire_ordinals: &[usize],
        junction_ordinals: &[usize],
    ) -> Result<SchematicAnnotationContacts, SourceBundleError> {
        let mut budget = Budget::new(self.limits, self.path);
        if annotations
            .len()
            .saturating_add(pins.len())
            .saturating_add(wire_ordinals.len())
            .saturating_add(junction_ordinals.len())
            > self.limits.max_list_forms
        {
            return Err(failure(
                self.path,
                SourceBundleErrorKind::ResourceLimit,
                "annotation contact input row budget exceeded",
            ));
        }
        if pin_context.pins().len() > self.limits.max_list_forms {
            return Err(failure(
                self.path,
                SourceBundleErrorKind::ResourceLimit,
                "annotation native pin context row budget exceeded",
            ));
        }
        if !pin_context.belongs_to_source(self.source) {
            return Err(contract(self.path, "foreign native pin context"));
        }
        let native_pins = pin_context
            .pins()
            .iter()
            .map(|pin| (pin.selector(), pin))
            .collect::<BTreeMap<_, _>>();
        let mut selected_pins = BTreeMap::new();
        for &pin in pins {
            if !pin.belongs_to_source(self.source)
                || selected_pins.insert(pin.selector(), pin).is_some()
                || !native_pins
                    .get(&pin.selector())
                    .is_some_and(|context| context.selection() == pin.selection())
            {
                return Err(contract(
                    self.path,
                    "foreign, repeated or context-inconsistent annotation pin target",
                ));
            }
        }
        let indexed_annotations = self
            .rows
            .iter()
            .map(|(selector, _)| *selector)
            .collect::<BTreeSet<_>>();
        let mut selected = BTreeMap::new();
        for &annotation in annotations {
            if annotation.source.len() != self.source.len()
                || !std::ptr::eq(annotation.source.as_ptr(), self.source.as_ptr())
                || !indexed_annotations.contains(&annotation.selector)
                || selected.insert(annotation.selector, annotation).is_some()
            {
                return Err(contract(self.path, "foreign or repeated annotation handle"));
            }
        }
        let retained_wires = ordinals(
            wire_ordinals,
            self.context_rows
                .iter()
                .filter(|span| span.head.as_deref() == Some("wire"))
                .count(),
            self.path,
        )?;
        let retained_junctions = ordinals(
            junction_ordinals,
            self.context_rows
                .iter()
                .filter(|span| span.head.as_deref() == Some("junction"))
                .count(),
            self.path,
        )?;
        if selected.is_empty() {
            return Ok(SchematicAnnotationContacts::default());
        }
        let mut result = SchematicAnnotationContacts::default();
        let mut complete = pin_context.is_complete();
        let mut native_annotations = BTreeMap::new();
        for (selector, span) in &self.rows {
            let form = bounded_form(&self.source[span.range.clone()], &mut budget)?;
            match native_position(&form, selector.kind, self.path) {
                Ok(position) => {
                    native_annotations.insert(*selector, position.at);
                }
                Err(error) => {
                    complete = false;
                    issue(
                        &mut result,
                        SchematicAnnotationContactIssue {
                            kind: SchematicAnnotationContactIssueKind::Annotation,
                            ordinal: selector.ordinal,
                            source_range: span.range.clone(),
                            error,
                        },
                        self.limits,
                        self.path,
                    )?;
                }
            }
        }
        let mut lines = Vec::new();
        let mut junctions = BTreeMap::new();
        let mut counts = BTreeMap::<String, usize>::new();
        for span in &self.context_rows {
            let key = span.head.as_deref().expect("indexed context head");
            let ordinal = *counts.entry(key.to_owned()).or_default();
            *counts.get_mut(key).expect("inserted context head") += 1;
            if key == "symbol" {
                continue;
            }
            if key == "sheet" {
                // Child hierarchy is outside this root-only contact profile.
                // Its native sheet-pin endpoints can veto interior fallback.
                complete = false;
                issue(
                    &mut result,
                    SchematicAnnotationContactIssue {
                        kind: SchematicAnnotationContactIssueKind::Sheet,
                        ordinal,
                        source_range: span.range.clone(),
                        error: content(
                            self.path,
                            "native child sheet-pin context is outside the root-only checked annotation profile",
                        ),
                    },
                    self.limits,
                    self.path,
                )?;
                continue;
            }
            let form = bounded_form(&self.source[span.range.clone()], &mut budget)?;
            let read = if key == "junction" {
                native_position(&form, SchematicAuthoredAnnotationKind::NoConnect, self.path).map(
                    |position| {
                        junctions.insert(ordinal, position.at);
                    },
                )
            } else {
                line_points(&form, self.path).map(|points| {
                    lines.push(Line {
                        bus: key == "bus",
                        ordinal,
                        points,
                    })
                })
            };
            if let Err(error) = read {
                complete = false;
                issue(
                    &mut result,
                    SchematicAnnotationContactIssue {
                        kind: match key {
                            "junction" => SchematicAnnotationContactIssueKind::Junction,
                            "bus" => SchematicAnnotationContactIssueKind::Bus,
                            _ => SchematicAnnotationContactIssueKind::Wire,
                        },
                        ordinal,
                        source_range: span.range.clone(),
                        error,
                    },
                    self.limits,
                    self.path,
                )?;
            }
        }
        let mut checks = 0usize;
        let mut contacts = BTreeSet::new();
        let native_pin_points = native_pins
            .values()
            .map(|pin| pin.facts().position.at)
            .collect::<BTreeSet<_>>();
        let native_junction_points = junctions.values().copied().collect::<BTreeSet<_>>();
        let native_label_points = native_annotations
            .iter()
            .filter(|(selector, _)| selector.kind != SchematicAuthoredAnnotationKind::NoConnect)
            .map(|(_, &point)| point)
            .collect::<BTreeSet<_>>();
        let mut native_annotation_points = BTreeMap::<SchematicPoint, usize>::new();
        for &point in native_annotations.values() {
            *native_annotation_points.entry(point).or_default() += 1;
        }
        for (&selector, annotation) in &selected {
            let point = annotation.facts.position.at;
            let has_junction = native_junction_points.contains(&point);
            let has_label = native_label_points.contains(&point);
            let mut junction_wires = BTreeSet::new();
            for (&pin_selector, pin) in &selected_pins {
                check(&mut checks, self.limits, self.path)?;
                if pin.facts().electrical_type.propagates() && pin.facts().position.at == point {
                    emit(
                        &mut contacts,
                        selector,
                        SchematicAnnotationContactTarget::Pin(pin_selector),
                        self.limits,
                        self.path,
                    )?;
                }
            }
            for (&other, annotation) in &selected {
                check(&mut checks, self.limits, self.path)?;
                if selector < other && annotation.facts.position.at == point {
                    emit(
                        &mut contacts,
                        selector,
                        SchematicAnnotationContactTarget::Annotation(other),
                        self.limits,
                        self.path,
                    )?;
                }
            }
            for &ordinal in &retained_junctions {
                check(&mut checks, self.limits, self.path)?;
                if junctions.get(&ordinal) == Some(&point) {
                    emit(
                        &mut contacts,
                        selector,
                        SchematicAnnotationContactTarget::Junction {
                            junction_ordinal: ordinal,
                        },
                        self.limits,
                        self.path,
                    )?;
                }
            }
            let mut hits = Vec::new();
            let mut hit_context = true;
            for line in &lines {
                check(&mut checks, self.limits, self.path)?;
                if !line.bus && retained_wires.contains(&line.ordinal) {
                    for (vertex, endpoint) in line.points.iter().enumerate() {
                        if *endpoint == point {
                            emit(
                                &mut contacts,
                                selector,
                                SchematicAnnotationContactTarget::WireEndpoint {
                                    wire_ordinal: line.ordinal,
                                    vertex: vertex as u8,
                                },
                                self.limits,
                                self.path,
                            )?;
                        }
                    }
                    // Any original authored junction inserts each exact
                    // passing wire into this point map before label vetoes,
                    // whether or not the junction itself was retained.
                    if has_junction
                        && line.points[0] != line.points[1]
                        && !line.points.contains(&point)
                        && exact(point, line.points)
                    {
                        emit(
                            &mut contacts,
                            selector,
                            SchematicAnnotationContactTarget::WireInterior {
                                wire_ordinal: line.ordinal,
                                source_segment: 0,
                                parameter: parameter(point, line.points),
                                tolerant: false,
                                authority: SchematicAnnotationWireContactKind::Junction,
                            },
                            self.limits,
                            self.path,
                        )?;
                        junction_wires.insert(line.ordinal);
                    }
                }
                if !has_label {
                    continue;
                }
                // One failed native arithmetic context already refuses this
                // label's interior profile. Continue exact endpoint reads,
                // without allocating the same refusal once per later line.
                if !hit_context {
                    continue;
                }
                match native_hit(point, line.points, self.path) {
                    Ok(true) => hits.push(*line),
                    Ok(false) => {}
                    Err(error) => {
                        hit_context = false;
                        issue(
                            &mut result,
                            SchematicAnnotationContactIssue {
                                kind: SchematicAnnotationContactIssueKind::Context,
                                ordinal: selector.ordinal,
                                source_range: self.range(selector),
                                error,
                            },
                            self.limits,
                            self.path,
                        )?;
                    }
                }
            }
            if !has_label {
                continue;
            }
            if !complete || !hit_context {
                if hits.iter().any(|line| {
                    !line.bus
                        && retained_wires.contains(&line.ordinal)
                        && !line.points.contains(&point)
                        && !junction_wires.contains(&line.ordinal)
                }) {
                    issue(
                        &mut result,
                        SchematicAnnotationContactIssue {
                            kind: SchematicAnnotationContactIssueKind::Context,
                            ordinal: selector.ordinal,
                            source_range: self.range(selector),
                            error: content(
                                self.path,
                                "label interior contacts omitted because complete native overlap/veto context is unavailable",
                            ),
                        },
                        self.limits,
                        self.path,
                    )?;
                }
                continue;
            }
            let veto = native_pin_points.contains(&point)
                || native_annotation_points
                    .get(&point)
                    .is_some_and(|&count| count > 1);
            // >=2 native line hits are inserted into the graph point map
            // before dangling fallback, irrespective of coincident pin veto.
            let overlap = hits.len() >= 2;
            if !overlap
                && (selector.kind == SchematicAuthoredAnnotationKind::NoConnect
                    || veto
                    || hits.iter().any(|line| line.bus))
            {
                continue;
            }
            for line in hits {
                if line.bus
                    || !retained_wires.contains(&line.ordinal)
                    || line.points.contains(&point)
                    || junction_wires.contains(&line.ordinal)
                {
                    continue;
                }
                if line.points[0] == line.points[1] {
                    continue;
                }
                let parameter = parameter(point, line.points);
                emit(
                    &mut contacts,
                    selector,
                    SchematicAnnotationContactTarget::WireInterior {
                        wire_ordinal: line.ordinal,
                        source_segment: 0,
                        parameter,
                        tolerant: !exact(point, line.points),
                        authority: if overlap {
                            SchematicAnnotationWireContactKind::LabelOverlap
                        } else {
                            SchematicAnnotationWireContactKind::LabelFallback
                        },
                    },
                    self.limits,
                    self.path,
                )?;
            }
        }
        if contacts.len().saturating_add(result.issues.len()) > self.limits.max_contacts {
            return Err(failure(
                self.path,
                SourceBundleErrorKind::ResourceLimit,
                "annotation combined contact/issue output budget exceeded",
            ));
        }
        result.contacts = contacts.into_iter().collect();
        Ok(result)
    }

    fn range(&self, selector: SchematicAnnotationSelector) -> std::ops::Range<usize> {
        self.rows[*self.row_index.get(&selector).expect("issued selector")]
            .1
            .range
            .clone()
    }
}

fn bounded_form(source: &str, budget: &mut Budget<'_>) -> Result<Sexp, SourceBundleError> {
    budget.preflight(source)?;
    budget.scan(source.len())?;
    parse(source).map_err(|error| sexpr_error(budget.path, error))
}
fn contract(path: &str, message: &str) -> SourceBundleError {
    failure(path, SourceBundleErrorKind::Contract, message)
}
fn issue(
    result: &mut SchematicAnnotationContacts,
    value: SchematicAnnotationContactIssue,
    limits: SchematicAnnotationSourceLimits,
    path: &str,
) -> Result<(), SourceBundleError> {
    if result.issues.len() >= limits.max_contacts {
        return Err(failure(
            path,
            SourceBundleErrorKind::ResourceLimit,
            "annotation issue output budget exceeded",
        ));
    }
    result.issues.push(value);
    Ok(())
}
fn ordinals(
    values: &[usize],
    count: usize,
    path: &str,
) -> Result<BTreeSet<usize>, SourceBundleError> {
    let mut result = BTreeSet::new();
    for &ordinal in values {
        if ordinal >= count || !result.insert(ordinal) {
            return Err(contract(
                path,
                "foreign or repeated annotation carrier target",
            ));
        }
    }
    Ok(result)
}
fn check(
    checks: &mut usize,
    limits: SchematicAnnotationSourceLimits,
    path: &str,
) -> Result<(), SourceBundleError> {
    if *checks >= limits.max_contact_checks {
        return Err(failure(
            path,
            SourceBundleErrorKind::ResourceLimit,
            "annotation contact work budget exceeded",
        ));
    }
    *checks += 1;
    Ok(())
}
fn emit(
    contacts: &mut BTreeSet<SchematicAnnotationContact>,
    annotation: SchematicAnnotationSelector,
    target: SchematicAnnotationContactTarget,
    limits: SchematicAnnotationSourceLimits,
    path: &str,
) -> Result<(), SourceBundleError> {
    let contact = SchematicAnnotationContact { annotation, target };
    if !contacts.contains(&contact) && contacts.len() >= limits.max_contacts {
        return Err(failure(
            path,
            SourceBundleErrorKind::ResourceLimit,
            "annotation contact output budget exceeded",
        ));
    }
    contacts.insert(contact);
    Ok(())
}
fn line_points(form: &Sexp, path: &str) -> Result<[SchematicPoint; 2], SourceBundleError> {
    let pts = child(form, "pts", path)?
        .ok_or_else(|| content(path, "native annotation line is missing pts"))?;
    if list(pts).len() != 3 {
        return Err(content(
            path,
            "native annotation contact requires an original two-point line",
        ));
    }
    let mut result = [SchematicPoint { x_iu: 0, y_iu: 0 }; 2];
    for (index, value) in list(pts).iter().skip(1).enumerate() {
        if head(value) != Some("xy") || list(value).len() != 3 {
            return Err(content(
                path,
                "native annotation line requires two xy points",
            ));
        }
        result[index] = SchematicPoint {
            x_iu: crate::schematic_native_load::loaded_number(
                number(list(value).get(1), path, "line x")?,
                path,
            )?
            .iu,
            y_iu: crate::schematic_native_load::loaded_number(
                number(list(value).get(2), path, "line y")?,
                path,
            )?
            .iu,
        };
    }
    Ok(result)
}
pub(crate) fn parameter(
    point: SchematicPoint,
    [a, b]: [SchematicPoint; 2],
) -> SchematicNativeWireParameter {
    let dx = i128::from(b.x_iu) - i128::from(a.x_iu);
    let dy = i128::from(b.y_iu) - i128::from(a.y_iu);
    let denominator = dx * dx + dy * dy;
    let dot = (i128::from(point.x_iu) - i128::from(a.x_iu)) * dx
        + (i128::from(point.y_iu) - i128::from(a.y_iu)) * dy;
    SchematicNativeWireParameter {
        numerator: dot.clamp(0, denominator),
        denominator,
    }
}
pub(crate) fn exact(point: SchematicPoint, [a, b]: [SchematicPoint; 2]) -> bool {
    if point.x_iu < a.x_iu.min(b.x_iu)
        || point.x_iu > a.x_iu.max(b.x_iu)
        || point.y_iu < a.y_iu.min(b.y_iu)
        || point.y_iu > a.y_iu.max(b.y_iu)
    {
        return false;
    }
    let dx = i128::from(b.x_iu) - i128::from(a.x_iu);
    let dy = i128::from(b.y_iu) - i128::from(a.y_iu);
    (i128::from(point.x_iu) - i128::from(a.x_iu)) * dy
        == (i128::from(point.y_iu) - i128::from(a.y_iu)) * dx
}
/// SCH_LINE::HitTest(point,-1) -> TestSegmentHit(...,1), including the
/// integer-squared-distance rounding used for non-axis-aligned segments.
pub(crate) fn native_hit(
    point: SchematicPoint,
    points: [SchematicPoint; 2],
    path: &str,
) -> Result<bool, SourceBundleError> {
    native_hit_with_accuracy(point, points, 1, path)
}

/// The native TestSegmentHit predicate with an already qualified positive
/// accuracy; callers own any stroke/default settings needed to derive it.
pub(crate) fn native_hit_with_accuracy(
    point: SchematicPoint,
    [a, b]: [SchematicPoint; 2],
    accuracy: i64,
    path: &str,
) -> Result<bool, SourceBundleError> {
    if !(1..i64::from(i32::MAX)).contains(&accuracy) {
        return Err(content(
            path,
            "native hit accuracy is outside checked int32 range",
        ));
    }
    if point == a || point == b {
        return Ok(true);
    }
    let difference = |left: i64, right: i64| -> Result<i64, SourceBundleError> {
        let value = left - right;
        i32::try_from(value).map(i64::from).map_err(|_| {
            content(
                path,
                "native label hit-test int32 subtraction is outside the checked profile",
            )
        })
    };
    let ax = difference(a.x_iu, point.x_iu)?;
    let ay = difference(a.y_iu, point.y_iu)?;
    if difference(a.y_iu.min(b.y_iu), point.y_iu)? > accuracy
        || difference(point.y_iu, a.y_iu.max(b.y_iu))? > accuracy
        || difference(a.x_iu.min(b.x_iu), point.x_iu)? > accuracy
        || difference(point.x_iu, a.x_iu.max(b.x_iu))? > accuracy
    {
        return Ok(false);
    }
    if a.x_iu == b.x_iu && point.y_iu > a.y_iu.min(b.y_iu) && point.y_iu < a.y_iu.max(b.y_iu) {
        return Ok(ax.abs() <= accuracy);
    }
    if a.y_iu == b.y_iu && point.x_iu > a.x_iu.min(b.x_iu) && point.x_iu < a.x_iu.max(b.x_iu) {
        return Ok(ay.abs() <= accuracy);
    }
    let dx = i128::from(b.x_iu) - i128::from(a.x_iu);
    let dy = i128::from(b.y_iu) - i128::from(a.y_iu);
    let px = i128::from(point.x_iu) - i128::from(a.x_iu);
    let py = i128::from(point.y_iu) - i128::from(a.y_iu);
    let e = px * dx + py * dy;
    let f = dx * dx + dy * dy;
    let ap = px * px + py * py;
    if [e, f, ap]
        .into_iter()
        .any(|value| i64::try_from(value).is_err())
    {
        return Err(content(
            path,
            "native label squared-distance arithmetic is outside checked int64 range",
        ));
    }
    let squared = if e <= 0 {
        ap as f64
    } else if e >= f {
        let x = i128::from(point.x_iu) - i128::from(b.x_iu);
        let y = i128::from(point.y_iu) - i128::from(b.y_iu);
        (x * x + y * y) as f64
    } else {
        let g = ap as f64 - (e as f64 * e as f64) / f as f64;
        if g < 0. || g > i64::MAX as f64 {
            0.
        } else {
            g.round()
        }
    };
    let threshold = (accuracy + 1) * (accuracy + 1);
    Ok(squared < threshold as f64)
}
