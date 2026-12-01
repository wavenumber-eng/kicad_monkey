//! Standalone parent-side sheet drawings and entry sites. No child is opened.
use super::*;
use crate::{KiCadColor, SchematicWireStroke};

#[derive(Clone, Debug)]
pub struct SchematicSheetPropertyFacts<'a> {
    pub form: SchematicSourceForm<'a>,
    pub name: Result<String, SourceBundleError>,
    pub value: Result<String, SourceBundleError>,
    pub position: Result<SchematicNativeLoadedPoint, SourceBundleError>,
    pub angle_degrees: Result<Option<f64>, SourceBundleError>,
    pub effects: Result<Option<KiCadTextEffects>, SourceBundleError>,
}

#[derive(Clone, Debug)]
pub struct SchematicAuthoredSheetEntry<'a> {
    pub form: SchematicSourceForm<'a>,
    pub ordinal: usize,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub name: Result<String, SourceBundleError>,
    /// The native direction token is separate from boundary-facing artwork.
    pub direction: Result<SchematicAnnotationShape, SourceBundleError>,
    pub angle_degrees: Result<f64, SourceBundleError>,
    /// Authored file coordinate, before native SetSide edge constraint.
    pub file_position: Result<SchematicNativeLoadedPoint, SourceBundleError>,
    /// Checked KiCad10.0.5 loaded site. Unqualified field ordering leaves this
    /// facet unavailable while name, file position and presentation survive.
    pub site_position: Result<SchematicNativeLoadedPoint, SourceBundleError>,
    pub effects: Result<Option<KiCadTextEffects>, SourceBundleError>,
}

#[derive(Clone, Debug)]
pub struct SchematicAuthoredSheetRecord<'a> {
    pub form: SchematicSourceForm<'a>,
    pub ordinal: usize,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub position: Result<SchematicNativeLoadedPoint, SourceBundleError>,
    pub size: Result<SchematicNativeLoadedPoint, SourceBundleError>,
    pub name: Result<Option<String>, SourceBundleError>,
    pub document_name: Result<Option<String>, SourceBundleError>,
    pub stroke: Result<Option<SchematicWireStroke>, SourceBundleError>,
    pub fill: Result<Option<KiCadColor>, SourceBundleError>,
    pub properties: Vec<SchematicSheetPropertyFacts<'a>>,
    pub entries: Vec<SchematicAuthoredSheetEntry<'a>>,
}

/// Source-issued original records; equal text in another allocation is not
/// evidence authority. No parent/child definition identity is synthesized.
#[derive(Debug)]
pub struct SchematicAuthoredSheetSources<'a> {
    pub(super) source: &'a str,
    rows: Vec<SchematicAuthoredSheetRecord<'a>>,
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicSheetEntrySelector {
    pub sheet_ordinal: usize,
    pub entry_ordinal: usize,
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SchematicSheetContactTarget {
    WireEndpoint { ordinal: usize, vertex: u8 },
    BusEndpoint { ordinal: usize, vertex: u8 },
    Junction { ordinal: usize },
    Annotation(SchematicAnnotationSelector),
    Pin(crate::SchematicNativePinSelector),
    Entry(SchematicSheetEntrySelector),
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicSheetEntryContact {
    pub entry: SchematicSheetEntrySelector,
    pub target: SchematicSheetContactTarget,
}
impl SchematicAuthoredSheetSources<'_> {
    pub fn belongs_to(&self, document: &SchematicDocument) -> bool {
        self.source.len() == document.source().len()
            && std::ptr::eq(self.source.as_ptr(), document.source().as_ptr())
    }
    pub fn records(&self) -> &[SchematicAuthoredSheetRecord<'_>] {
        &self.rows
    }
    /// Original point-map incidence only. This does not expand an expression,
    /// resolve a child, heal a crossing, or grant arbitrary interior fallback.
    #[allow(
        clippy::cognitive_complexity,
        clippy::too_many_lines,
        reason = "sheet endpoint contact matching checks exact point-map incidence across pins and wires"
    )]
    pub fn endpoint_contacts(
        &self,
        document: &SchematicDocument,
        limits: SchematicAnnotationSourceLimits,
        pin_context: Option<&crate::SchematicNativePinContext<'_>>,
    ) -> Result<Vec<SchematicSheetEntryContact>, SourceBundleError> {
        let path = document.source_path();
        if !self.belongs_to(document)
            || pin_context.is_some_and(|context| !context.belongs_to_source(self.source))
        {
            return Err(failure(
                path,
                SourceBundleErrorKind::Contract,
                "foreign sheet entry contact source",
            ));
        }
        if self.source.len() > limits.max_source_bytes {
            return Err(failure(
                path,
                SourceBundleErrorKind::ResourceLimit,
                "sheet contact source byte limit",
            ));
        }
        let mut budget = Budget::new(limits, path);
        budget.preflight(self.source)?;
        budget.scan(self.source.len())?;
        let spans = scan_form_spans(
            self.source,
            &Selector {
                heads: Some(BTreeSet::from([
                    "wire".into(),
                    "bus".into(),
                    "junction".into(),
                    "label".into(),
                    "global_label".into(),
                    "hierarchical_label".into(),
                    "no_connect".into(),
                    "directive_label".into(),
                    "netclass_flag".into(),
                ])),
                min_depth: Some(1),
                max_depth: Some(1),
                ..Default::default()
            },
        )
        .map_err(|error| sexpr_error(path, error))?;
        let entry_count = self
            .rows
            .iter()
            .map(|sheet| {
                sheet
                    .entries
                    .iter()
                    .filter(|entry| entry.site_position.is_ok())
                    .count()
            })
            .sum::<usize>();
        let target_count = spans
            .iter()
            .try_fold(entry_count, |sum, span| {
                sum.checked_add(if matches!(span.head.as_deref(), Some("wire" | "bus")) {
                    2
                } else {
                    1
                })
            })
            .and_then(|count| {
                count.checked_add(pin_context.map_or(0, |context| context.pins().len()))
            })
            .ok_or_else(|| {
                failure(
                    path,
                    SourceBundleErrorKind::ResourceLimit,
                    "sheet contact workspace overflow",
                )
            })?;
        let work = entry_count.checked_mul(target_count).ok_or_else(|| {
            failure(
                path,
                SourceBundleErrorKind::ResourceLimit,
                "sheet contact work overflow",
            )
        })?;
        if target_count > limits.max_contacts
            || entry_count > limits.max_contacts
            || work > limits.max_contact_checks
        {
            return Err(failure(
                path,
                SourceBundleErrorKind::ResourceLimit,
                "sheet contact workspace/work limit before target allocation",
            ));
        }
        let mut targets = Vec::new();
        targets.try_reserve_exact(target_count).map_err(|_| {
            failure(
                path,
                SourceBundleErrorKind::ResourceLimit,
                "sheet target allocation failed",
            )
        })?;
        let mut counts = BTreeMap::<String, usize>::new();
        for span in spans {
            let key = span.head.as_deref().unwrap();
            if !matches!(key, "wire" | "bus" | "junction") {
                continue;
            }
            let ordinal = counts.entry(key.to_owned()).or_default();
            let current = *ordinal;
            *ordinal += 1;
            let form = parse(&self.source[span.range]).map_err(|error| sexpr_error(path, error))?;
            if key == "junction" {
                if let Ok(point) = independent(coordinate(&form, "at", path))? {
                    targets.push((
                        point.at,
                        SchematicSheetContactTarget::Junction { ordinal: current },
                    ));
                }
                continue;
            }
            let Ok(Some(pts)) = independent(child(&form, "pts", path))? else {
                continue;
            };
            if list(pts).len() != 3 {
                continue;
            }
            for vertex in 0..2 {
                let point = &list(pts)[vertex + 1];
                if head(point) != Some("xy") || list(point).len() != 3 {
                    continue;
                }
                let wrapper = Sexp::List(vec![Sexp::Atom("point".into()), point.clone()]);
                if let Ok(point) = independent(coordinate(&wrapper, "xy", path))? {
                    targets.push((
                        point.at,
                        if key == "wire" {
                            SchematicSheetContactTarget::WireEndpoint {
                                ordinal: current,
                                vertex: vertex as u8,
                            }
                        } else {
                            SchematicSheetContactTarget::BusEndpoint {
                                ordinal: current,
                                vertex: vertex as u8,
                            }
                        },
                    ));
                }
            }
        }
        let annotations = document.annotation_sources(limits)?;
        for selector in annotations.selectors() {
            let row = annotations
                .record(selector)?
                .ok_or_else(|| content(path, "indexed annotation disappeared"))?;
            if let Ok(point) = independent(row.site_position)? {
                targets.push((point.at, SchematicSheetContactTarget::Annotation(selector)));
            }
        }
        if let Some(context) = pin_context {
            for pin in context.pins() {
                targets.push((
                    pin.facts().position.at,
                    SchematicSheetContactTarget::Pin(pin.selector()),
                ));
            }
        }
        let mut entries = Vec::new();
        entries.try_reserve_exact(entry_count).map_err(|_| {
            failure(
                path,
                SourceBundleErrorKind::ResourceLimit,
                "sheet entry contact allocation failed",
            )
        })?;
        for sheet in &self.rows {
            for entry in &sheet.entries {
                if let Ok(point) = &entry.site_position {
                    let selector = SchematicSheetEntrySelector {
                        sheet_ordinal: sheet.ordinal,
                        entry_ordinal: entry.ordinal,
                    };
                    entries.push((selector, point.at));
                    targets.push((point.at, SchematicSheetContactTarget::Entry(selector)));
                }
            }
        }
        let mut out = BTreeSet::new();
        for (entry, point) in entries {
            for (target_point, target) in &targets {
                if *target_point == point && *target != SchematicSheetContactTarget::Entry(entry) {
                    if out.len() >= limits.max_contacts {
                        return Err(failure(
                            path,
                            SourceBundleErrorKind::ResourceLimit,
                            "sheet contact result limit",
                        ));
                    }
                    out.insert(SchematicSheetEntryContact {
                        entry,
                        target: *target,
                    });
                }
            }
        }
        Ok(out.into_iter().collect())
    }
}

impl SchematicDocument {
    pub fn authored_sheet_sources(
        &self,
        limits: SchematicAnnotationSourceLimits,
    ) -> Result<SchematicAuthoredSheetSources<'_>, SourceBundleError> {
        let source = self.source();
        let path = self.source_path();
        if source.len() > limits.max_source_bytes {
            return Err(failure(
                path,
                SourceBundleErrorKind::ResourceLimit,
                "sheet source byte limit",
            ));
        }
        let mut budget = Budget::new(limits, path);
        budget.preflight(source)?;
        budget.scan(source.len())?;
        let spans = scan_form_spans(
            source,
            &Selector {
                heads: Some(BTreeSet::from(["sheet".into()])),
                min_depth: Some(1),
                max_depth: Some(1),
                ..Default::default()
            },
        )
        .map_err(|error| sexpr_error(path, error))?;
        let mut rows = Vec::new();
        for (ordinal, span) in spans.into_iter().enumerate() {
            rows.push(read_sheet(source, path, ordinal, span.range, &mut budget)?);
        }
        Ok(SchematicAuthoredSheetSources { source, rows })
    }
}

fn coordinate(
    form: &Sexp,
    key: &str,
    path: &str,
) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
    let at =
        child(form, key, path)?.ok_or_else(|| content(path, format!("sheet {key} unavailable")))?;
    if list(at).len() < 3 {
        return Err(content(
            path,
            format!("sheet {key} requires two coordinates"),
        ));
    }
    let x = crate::schematic_native_load::loaded_number(number(list(at).get(1), path, key)?, path)?;
    let y = crate::schematic_native_load::loaded_number(number(list(at).get(2), path, key)?, path)?;
    Ok(SchematicNativeLoadedPoint {
        at: SchematicPoint {
            x_iu: x.iu,
            y_iu: y.iu,
        },
        normalized: x.normalized || y.normalized,
        clamped: x.clamped || y.clamped,
    })
}
fn angle(form: &Sexp, path: &str) -> Result<Option<f64>, SourceBundleError> {
    let Some(at) = child(form, "at", path)? else {
        return Ok(None);
    };
    list(at)
        .get(3)
        .map(|value| number(Some(value), path, "sheet text angle"))
        .transpose()
}
fn leading(form: &Sexp, index: usize, path: &str) -> Result<String, SourceBundleError> {
    list(form)
        .get(index)
        .and_then(text)
        .map(str::to_owned)
        .ok_or_else(|| content(path, "sheet text requires an authored string"))
}
fn effects(form: &Sexp, path: &str) -> Result<Option<KiCadTextEffects>, SourceBundleError> {
    child(form, "effects", path)?;
    crate::text_metadata::parse_text_effects(form).map_err(|error| sexpr_error(path, error))
}
fn independent<T>(
    value: Result<T, SourceBundleError>,
) -> Result<Result<T, SourceBundleError>, SourceBundleError> {
    match value {
        Err(error) if error.kind != SourceBundleErrorKind::Schematic => Err(error),
        value => Ok(value),
    }
}
fn property_value(
    form: &Sexp,
    names: &[&str],
    path: &str,
) -> Result<Option<String>, SourceBundleError> {
    let mut found = None;
    for property in list(form)
        .iter()
        .filter(|value| head(value) == Some("property"))
    {
        let Some(name) = list(property).get(1).and_then(text) else {
            continue;
        };
        if names
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
        {
            if found.is_some() {
                return Err(content(path, "competing native sheet identity properties"));
            }
            found = Some(leading(property, 2, path)?);
        }
    }
    Ok(found)
}
fn fill(form: &Sexp, path: &str) -> Result<Option<KiCadColor>, SourceBundleError> {
    let Some(fill) = child(form, "fill", path)? else {
        return Ok(None);
    };
    let Some(color) = child(fill, "color", path)? else {
        return Ok(None);
    };
    if list(color).len() != 5 {
        return Err(content(path, "sheet fill requires RGBA"));
    }
    let byte = |index| {
        let value = number(list(color).get(index), path, "sheet fill color")?;
        if value.fract() != 0. || !(0. ..=255.).contains(&value) {
            return Err(content(path, "sheet RGB outside byte range"));
        }
        Ok(value as i64)
    };
    let alpha = number(list(color).get(4), path, "sheet alpha")?;
    if !(0. ..=1.).contains(&alpha) {
        return Err(content(path, "sheet alpha outside0..1"));
    }
    Ok(Some(KiCadColor {
        red: byte(1)?,
        green: byte(2)?,
        blue: byte(3)?,
        alpha,
    }))
}
#[allow(
    clippy::too_many_lines,
    reason = "sheet decoder validates all authored sheet children and pins in one bounded pass"
)]
fn read_sheet<'a>(
    source: &'a str,
    path: &str,
    ordinal: usize,
    range: std::ops::Range<usize>,
    budget: &mut Budget<'_>,
) -> Result<SchematicAuthoredSheetRecord<'a>, SourceBundleError> {
    let raw = &source[range.clone()];
    budget.scan(raw.len().checked_mul(8).ok_or_else(|| {
        failure(
            path,
            SourceBundleErrorKind::ResourceLimit,
            "sheet scan overflow",
        )
    })?)?;
    let parsed = parse(raw).map_err(|error| sexpr_error(path, error))?;
    let position = independent(coordinate(&parsed, "at", path))?;
    let size = independent(coordinate(&parsed, "size", path))?;
    let mut properties = Vec::new();
    let mut entries = Vec::new();
    let spans = scan_form_spans(
        raw,
        &Selector {
            min_depth: Some(1),
            max_depth: Some(1),
            heads: Some(BTreeSet::from([
                "pin".into(),
                "property".into(),
                "at".into(),
                "size".into(),
            ])),
            ..Default::default()
        },
    )
    .map_err(|error| sexpr_error(path, error))?;
    let mut frame_ready = BTreeSet::new();
    let mut pins_started = false;
    let mut later_frame = false;
    for span in &spans {
        match span.head.as_deref() {
            Some("pin") => pins_started = true,
            Some("at" | "size") => {
                if pins_started {
                    later_frame = true
                } else {
                    frame_ready.insert(span.head.as_deref().unwrap().to_owned());
                }
            }
            _ => {}
        }
    }
    let frame_qualified =
        frame_ready.contains("at") && frame_ready.contains("size") && !later_frame;
    for span in spans {
        if !matches!(span.head.as_deref(), Some("pin" | "property")) {
            continue;
        }
        let entry_source = &raw[span.range.clone()];
        let form = parse(entry_source).map_err(|error| sexpr_error(path, error))?;
        let original = SchematicSourceForm {
            ordinal: if span.head.as_deref() == Some("pin") {
                entries.len()
            } else {
                properties.len()
            },
            source_range: range.start + span.range.start..range.start + span.range.end,
            source: entry_source,
        };
        if span.head.as_deref() == Some("property") {
            properties.push(SchematicSheetPropertyFacts {
                form: original,
                name: independent(leading(&form, 1, path))?,
                value: independent(leading(&form, 2, path))?,
                position: independent(coordinate(&form, "at", path))?,
                angle_degrees: independent(angle(&form, path))?,
                effects: independent(effects(&form, path))?,
            });
            continue;
        }
        let direction = independent((|| {
            Ok(match list(&form).get(2).and_then(text) {
                Some("input") => SchematicAnnotationShape::Input,
                Some("output") => SchematicAnnotationShape::Output,
                Some("bidirectional") => SchematicAnnotationShape::Bidirectional,
                Some("tri_state") => SchematicAnnotationShape::TriState,
                Some("passive") => SchematicAnnotationShape::Passive,
                _ => return Err(content(path, "sheet-pin direction unavailable")),
            })
        })())?;
        let file_position = independent(coordinate(&form, "at", path))?;
        let angle_degrees =
            independent(angle(&form, path).and_then(|value| {
                value.ok_or_else(|| content(path, "sheet-pin side unavailable"))
            }))?;
        let site_position = independent((|| {
            if !frame_qualified {
                return Err(content(
                    path,
                    "sheet frame must precede pins for checked native edge constraint",
                ));
            }
            let frame = position.clone()?;
            let size = size.clone()?;
            let mut point = file_position.clone()?;
            let side = angle_degrees.clone()?;
            match side {
                0. => {
                    point.at.x_iu = frame
                        .at
                        .x_iu
                        .checked_add(size.at.x_iu)
                        .ok_or_else(|| content(path, "sheet right edge overflow"))?
                }
                90. => point.at.y_iu = frame.at.y_iu,
                180. => point.at.x_iu = frame.at.x_iu,
                270. => {
                    point.at.y_iu = frame
                        .at
                        .y_iu
                        .checked_add(size.at.y_iu)
                        .ok_or_else(|| content(path, "sheet bottom edge overflow"))?
                }
                _ => {
                    return Err(content(
                        path,
                        "sheet-pin side must be a native quarter turn",
                    ));
                }
            }
            point.normalized |=
                point.at != file_position.clone()?.at || frame.normalized || size.normalized;
            point.clamped |= frame.clamped || size.clamped;
            Ok(point)
        })())?;
        entries.push(SchematicAuthoredSheetEntry {
            ordinal: entries.len(),
            form: original,
            uuid: independent(child_scalar(&form, "uuid", path))?,
            name: independent(leading(&form, 1, path))?,
            direction,
            angle_degrees,
            file_position,
            site_position,
            effects: independent(effects(&form, path))?,
        });
    }
    Ok(SchematicAuthoredSheetRecord {
        form: SchematicSourceForm {
            ordinal,
            source_range: range,
            source: raw,
        },
        ordinal,
        uuid: independent(child_scalar(&parsed, "uuid", path))?,
        position,
        size,
        name: independent(property_value(&parsed, &["Sheetname", "Sheet name"], path))?,
        document_name: independent(property_value(&parsed, &["Sheetfile", "Sheet file"], path))?,
        stroke: independent(crate::schematic_connection_source::stroke(raw, path))?,
        fill: independent(fill(&parsed, path))?,
        properties,
        entries,
    })
}
