//! Bounded authored annotation reads, independent of compact connectivity and
//! plot projections. Native positions use the pinned KiCad10.0.5 loader.
use crate::sexpr::{ErrorKind, Lexer, Sexp, TokenKind, parse};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use crate::{
    KiCadTextEffects, SchematicDocument, SchematicNativeLoadedPoint, SchematicPoint,
    SchematicSourceForm, SourceBundleError, SourceBundleErrorKind,
};
use std::collections::{BTreeMap, BTreeSet};

mod contacts;
mod presentation;
mod sheets;
pub use contacts::{
    SchematicAnnotationContact, SchematicAnnotationContactIssue,
    SchematicAnnotationContactIssueKind, SchematicAnnotationContactTarget,
    SchematicAnnotationContacts, SchematicAnnotationWireContactKind, SchematicNativeWireParameter,
};
pub(crate) use contacts::{
    exact as native_line_exact, native_hit as native_line_hit,
    native_hit_with_accuracy as native_line_hit_with_accuracy, parameter as native_line_parameter,
};
pub use presentation::{
    SchematicDirectiveCircle, SchematicDirectivePresentation, SchematicNamedPresentation,
};
pub use sheets::{
    SchematicAuthoredSheetEntry, SchematicAuthoredSheetRecord, SchematicAuthoredSheetSources,
    SchematicSheetContactTarget, SchematicSheetEntryContact, SchematicSheetEntrySelector,
    SchematicSheetPropertyFacts,
};

#[derive(Clone, Copy, Debug)]
pub struct SchematicAnnotationSourceLimits {
    pub max_source_bytes: usize,
    pub max_scan_bytes: usize,
    /// All list forms, before structural-span or selected AST allocation.
    pub max_list_forms: usize,
    pub max_contact_checks: usize,
    pub max_contacts: usize,
}
impl Default for SchematicAnnotationSourceLimits {
    fn default() -> Self {
        Self {
            max_source_bytes: 32 * 1024 * 1024,
            max_scan_bytes: 64 * 1024 * 1024,
            max_list_forms: 100_000,
            max_contact_checks: 4_000_000,
            max_contacts: 1_000_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SchematicAuthoredAnnotationKind {
    LocalLabel,
    GlobalLabel,
    HierarchicalLabel,
    NoConnect,
    DirectiveLabel,
    /// Early KiCad7 spelling; kept distinct so original rows never merge.
    LegacyNetclassFlag,
}
impl SchematicAuthoredAnnotationKind {
    fn from_head(head: &str) -> Option<Self> {
        Some(match head {
            "label" => Self::LocalLabel,
            "global_label" => Self::GlobalLabel,
            "hierarchical_label" => Self::HierarchicalLabel,
            "no_connect" => Self::NoConnect,
            "directive_label" => Self::DirectiveLabel,
            "netclass_flag" => Self::LegacyNetclassFlag,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicAnnotationSelector {
    pub kind: SchematicAuthoredAnnotationKind,
    pub ordinal: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicAnnotationProperty {
    /// Original direct-child slot in its annotation, before any filtering.
    pub ordinal: usize,
    pub name: String,
    pub value: String,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub position: Result<Option<SchematicNativeLoadedPoint>, SourceBundleError>,
    pub angle_degrees: Result<Option<f64>, SourceBundleError>,
    pub effects: Result<Option<KiCadTextEffects>, SourceBundleError>,
    pub show_name: Result<Option<bool>, SourceBundleError>,
}

/// The source token is preserved, with no electrical-role inference. Native
/// names such as `input` describe label paint here, not a declared port role.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicAnnotationShape {
    Input,
    Output,
    Bidirectional,
    TriState,
    Passive,
    Dot,
    Round,
    Diamond,
    Rectangle,
}

#[derive(Clone, Debug)]
pub struct SchematicNativeAnnotationFacts {
    pub position: SchematicNativeLoadedPoint,
    /// Authored spelling, before variables, native NETNAME escaping or any
    /// consumer display encoding. A no-connect marker has no name.
    pub text: Option<String>,
}

/// Private source ownership and facts cannot be fabricated by a consumer.
/// This packet grants checked authored facts, not electrical contact authority.
#[derive(Clone, Debug)]
pub struct SchematicNativeAnnotation<'a> {
    source: &'a str,
    selector: SchematicAnnotationSelector,
    facts: SchematicNativeAnnotationFacts,
}
impl SchematicNativeAnnotation<'_> {
    pub fn selector(&self) -> SchematicAnnotationSelector {
        self.selector
    }
    pub fn facts(&self) -> &SchematicNativeAnnotationFacts {
        &self.facts
    }
}

/// Each fact is checked independently. Bad UUID/paint does not erase a valid
/// name and anchor; runtime/resource failures are never content omissions.
#[derive(Clone, Debug)]
pub struct SchematicAuthoredAnnotationRecord<'a> {
    pub form: SchematicSourceForm<'a>,
    pub selector: SchematicAnnotationSelector,
    pub uuid: Result<Option<String>, SourceBundleError>,
    /// Loaded authored name, including empty/contextual/aggregate expressions.
    /// It is independent of both contact geometry and optional display facts.
    pub authored_name: Result<Option<String>, SourceBundleError>,
    /// One native contact anchor, independent of the readable naming facet.
    pub site_position: Result<SchematicNativeLoadedPoint, SourceBundleError>,
    /// Pinned constructor size: DEFAULT_NOCONNECT_SIZE=48 mil, 254 IU/mil.
    /// This supplies only marker geometry, never a theme/project pen width.
    pub no_connect_size_iu: Option<i64>,
    pub annotation: Result<SchematicNativeAnnotation<'a>, SourceBundleError>,
    pub angle_degrees: Result<Option<f64>, SourceBundleError>,
    pub shape: Result<Option<SchematicAnnotationShape>, SourceBundleError>,
    pub effects: Result<Option<KiCadTextEffects>, SourceBundleError>,
    pub properties: Vec<Result<SchematicAnnotationProperty, SourceBundleError>>,
}

#[derive(Debug)]
pub struct SchematicAnnotationSourceView<'a> {
    source: &'a str,
    path: &'a str,
    rows: Vec<(SchematicAnnotationSelector, FormSpan)>,
    row_index: BTreeMap<SchematicAnnotationSelector, usize>,
    context_rows: Vec<FormSpan>,
    limits: SchematicAnnotationSourceLimits,
}
impl SchematicDocument {
    pub fn annotation_sources(
        &self,
        limits: SchematicAnnotationSourceLimits,
    ) -> Result<SchematicAnnotationSourceView<'_>, SourceBundleError> {
        let source = self.source();
        let path = self.source_path();
        if source.len() > limits.max_source_bytes {
            return Err(failure(
                path,
                SourceBundleErrorKind::ResourceLimit,
                "annotation source byte budget exceeded",
            ));
        }
        let mut budget = Budget::new(limits, path);
        budget.preflight(source)?;
        budget.scan(source.len())?;
        let spans = scan_form_spans(
            source,
            &Selector {
                heads: Some(BTreeSet::from([
                    "label".into(),
                    "global_label".into(),
                    "hierarchical_label".into(),
                    "no_connect".into(),
                    "directive_label".into(),
                    "netclass_flag".into(),
                    "wire".into(),
                    "bus".into(),
                    "junction".into(),
                    "sheet".into(),
                    "symbol".into(),
                ])),
                min_depth: Some(1),
                max_depth: Some(1),
                ..Default::default()
            },
        )
        .map_err(|error| sexpr_error(path, error))?;
        let mut counts = BTreeMap::new();
        let (annotation_spans, context_rows): (Vec<_>, Vec<_>) =
            spans.into_iter().partition(|span| {
                SchematicAuthoredAnnotationKind::from_head(
                    span.head.as_deref().expect("selected head"),
                )
                .is_some()
            });
        let rows: Vec<_> = annotation_spans
            .into_iter()
            .map(|span| {
                let kind = SchematicAuthoredAnnotationKind::from_head(
                    span.head.as_deref().expect("selected head"),
                )
                .expect("selected annotation kind");
                let ordinal = counts.entry(kind).or_insert(0);
                let selector = SchematicAnnotationSelector {
                    kind,
                    ordinal: *ordinal,
                };
                *ordinal += 1;
                (selector, span)
            })
            .collect();
        let row_index = rows
            .iter()
            .enumerate()
            .map(|(index, (selector, _))| (*selector, index))
            .collect();
        Ok(SchematicAnnotationSourceView {
            source,
            path,
            rows,
            row_index,
            context_rows,
            limits,
        })
    }
}
impl<'a> SchematicAnnotationSourceView<'a> {
    /// Checked original placement absence is independent of pin/root/version
    /// readability. Any original placement makes this context incomplete and
    /// grants no pin target; no selection or pin resolver is invoked here.
    pub fn pin_context_without_selections(
        &self,
    ) -> Result<crate::SchematicNativePinContext<'a>, SourceBundleError> {
        let count = self
            .context_rows
            .iter()
            .filter(|span| span.head.as_deref() == Some("symbol"))
            .count();
        if count > self.limits.max_list_forms {
            return Err(failure(
                self.path,
                SourceBundleErrorKind::ResourceLimit,
                "unselected native pin context row budget exceeded",
            ));
        }
        crate::SchematicNativePinContext::without_selections(self.source, self.path, count)
    }
    pub fn selectors(&self) -> impl ExactSizeIterator<Item = SchematicAnnotationSelector> + '_ {
        self.rows.iter().map(|(selector, _)| *selector)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "annotation record reader decodes each authored annotation variant explicitly"
    )]
    pub fn record(
        &self,
        selector: SchematicAnnotationSelector,
    ) -> Result<Option<SchematicAuthoredAnnotationRecord<'a>>, SourceBundleError> {
        let Some((_, span)) = self
            .row_index
            .get(&selector)
            .map(|&index| &self.rows[index])
        else {
            return Ok(None);
        };
        let source = &self.source[span.range.clone()];
        let mut budget = Budget::new(self.limits, self.path);
        budget.preflight(source)?;
        budget.scan(source.len())?;
        let form = parse(source).map_err(|error| sexpr_error(self.path, error))?;
        let site_position = native_position(&form, selector.kind, self.path);
        let authored_name = if selector.kind == SchematicAuthoredAnnotationKind::NoConnect {
            Ok(None)
        } else {
            leading_text(&form, self.path).map(|value| Some(value.to_owned()))
        };
        let annotation = (|| {
            let position = site_position.clone()?;
            let text = authored_name.clone()?;
            Ok(SchematicNativeAnnotation {
                source: self.source,
                selector,
                facts: SchematicNativeAnnotationFacts { position, text },
            })
        })();
        let uuid = child_scalar(&form, "uuid", self.path);
        let angle_degrees = (|| {
            let Some(at) = child(&form, "at", self.path)? else {
                return Ok(None);
            };
            if selector.kind == SchematicAuthoredAnnotationKind::NoConnect {
                return Ok(None);
            }
            Ok(Some(number(
                list(at).get(3),
                self.path,
                "annotation angle",
            )?))
        })();
        let shape = (|| {
            let Some(value) = child_scalar(&form, "shape", self.path)? else {
                return Ok(None);
            };
            Ok(Some(match value.as_str() {
                "input" => SchematicAnnotationShape::Input,
                "output" => SchematicAnnotationShape::Output,
                "bidirectional" => SchematicAnnotationShape::Bidirectional,
                "tri_state" => SchematicAnnotationShape::TriState,
                "passive" => SchematicAnnotationShape::Passive,
                "dot" => SchematicAnnotationShape::Dot,
                "round" => SchematicAnnotationShape::Round,
                "diamond" => SchematicAnnotationShape::Diamond,
                "rectangle" => SchematicAnnotationShape::Rectangle,
                _ => return Err(content(self.path, "unknown annotation shape")),
            }))
        })();
        let effects = (|| {
            // Reject ambiguous child blocks before the existing shared decoder
            // can choose its first match. Its existing value semantics remain.
            child(&form, "effects", self.path)?;
            crate::text_metadata::parse_text_effects(&form)
                .map_err(|error| sexpr_error(self.path, error))
        })();
        let properties = list(&form)
            .iter()
            .enumerate()
            .filter(|(_, value)| head(value) == Some("property"))
            .map(|(ordinal, value)| {
                let name = list(value)
                    .get(1)
                    .and_then(text)
                    .ok_or_else(|| content(self.path, "property requires a name"))?;
                let text_value = list(value)
                    .get(2)
                    .and_then(text)
                    .ok_or_else(|| content(self.path, "property requires a value"))?;
                Ok(SchematicAnnotationProperty {
                    ordinal,
                    name: name.to_owned(),
                    value: text_value.to_owned(),
                    uuid: child_scalar(value, "uuid", self.path),
                    position: (|| {
                        if child(value, "at", self.path)?.is_none() {
                            return Ok(None);
                        }
                        native_position(
                            value,
                            SchematicAuthoredAnnotationKind::DirectiveLabel,
                            self.path,
                        )
                        .map(Some)
                    })(),
                    angle_degrees: (|| {
                        let Some(at) = child(value, "at", self.path)? else {
                            return Ok(None);
                        };
                        number(list(at).get(3), self.path, "property angle").map(Some)
                    })(),
                    effects: (|| {
                        child(value, "effects", self.path)?;
                        crate::text_metadata::parse_text_effects(value)
                            .map_err(|error| sexpr_error(self.path, error))
                    })(),
                    show_name: (|| {
                        let Some(value) = child_scalar(value, "show_name", self.path)? else {
                            return Ok(None);
                        };
                        match value.as_str() {
                            "yes" => Ok(Some(true)),
                            "no" => Ok(Some(false)),
                            _ => Err(content(self.path, "property show_name requires yes or no")),
                        }
                    })(),
                })
            })
            .collect();
        Ok(Some(SchematicAuthoredAnnotationRecord {
            form: SchematicSourceForm {
                source,
                source_range: span.range.clone(),
                ordinal: selector.ordinal,
            },
            selector,
            uuid,
            authored_name,
            site_position,
            no_connect_size_iu: (selector.kind == SchematicAuthoredAnnotationKind::NoConnect)
                .then_some(48 * 254),
            annotation,
            angle_degrees,
            shape,
            effects,
            properties,
        }))
    }
}

struct Budget<'a> {
    limits: SchematicAnnotationSourceLimits,
    path: &'a str,
    scanned: usize,
}
impl<'a> Budget<'a> {
    fn new(limits: SchematicAnnotationSourceLimits, path: &'a str) -> Self {
        Self {
            limits,
            path,
            scanned: 0,
        }
    }
    fn scan(&mut self, bytes: usize) -> Result<(), SourceBundleError> {
        self.scanned = self.scanned.checked_add(bytes).ok_or_else(|| {
            failure(
                self.path,
                SourceBundleErrorKind::ResourceLimit,
                "annotation scan byte count overflow",
            )
        })?;
        if self.scanned > self.limits.max_scan_bytes {
            return Err(failure(
                self.path,
                SourceBundleErrorKind::ResourceLimit,
                "annotation scan byte budget exceeded",
            ));
        }
        Ok(())
    }
    fn preflight(&mut self, source: &str) -> Result<(), SourceBundleError> {
        self.scan(source.len())?;
        let mut forms = 0usize;
        for token in Lexer::new(source) {
            if token.map_err(|error| sexpr_error(self.path, error))?.kind == TokenKind::Left {
                if forms >= self.limits.max_list_forms {
                    return Err(failure(
                        self.path,
                        SourceBundleErrorKind::ResourceLimit,
                        "annotation list budget exceeded before allocation",
                    ));
                }
                forms += 1;
            }
        }
        Ok(())
    }
}
fn failure(path: &str, kind: SourceBundleErrorKind, reason: impl ToString) -> SourceBundleError {
    SourceBundleError::new(kind, Some(path), reason.to_string())
}
fn content(path: &str, reason: impl ToString) -> SourceBundleError {
    failure(path, SourceBundleErrorKind::Schematic, reason)
}
fn sexpr_error(path: &str, error: crate::sexpr::Error) -> SourceBundleError {
    failure(
        path,
        if error.kind == ErrorKind::ResourceLimit {
            SourceBundleErrorKind::ResourceLimit
        } else {
            SourceBundleErrorKind::Schematic
        },
        error,
    )
}
fn list(form: &Sexp) -> &[Sexp] {
    if let Sexp::List(values) = form {
        values
    } else {
        &[]
    }
}
fn text(form: &Sexp) -> Option<&str> {
    match form {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value),
        _ => None,
    }
}
fn head(form: &Sexp) -> Option<&str> {
    list(form).first().and_then(text)
}
fn child<'a>(form: &'a Sexp, key: &str, path: &str) -> Result<Option<&'a Sexp>, SourceBundleError> {
    let mut values = list(form).iter().filter(|value| head(value) == Some(key));
    let value = values.next();
    if values.next().is_some() {
        return Err(content(path, format!("ambiguous {key}")));
    }
    Ok(value)
}
fn child_scalar(form: &Sexp, key: &str, path: &str) -> Result<Option<String>, SourceBundleError> {
    let Some(value) = child(form, key, path)? else {
        return Ok(None);
    };
    if list(value).len() != 2 {
        return Err(content(path, format!("{key} requires one scalar")));
    }
    list(value)
        .get(1)
        .and_then(text)
        .map(|value| Some(value.to_owned()))
        .ok_or_else(|| content(path, format!("{key} requires a string or atom")))
}
fn leading_text<'a>(form: &'a Sexp, path: &str) -> Result<&'a str, SourceBundleError> {
    let value = list(form)
        .get(1)
        .and_then(text)
        .ok_or_else(|| content(path, "annotation requires leading text"))?;
    if list(form)
        .iter()
        .skip(2)
        .any(|value| !matches!(value, Sexp::List(_)))
    {
        return Err(content(path, "annotation has surplus direct scalar"));
    }
    Ok(value)
}
fn number(value: Option<&Sexp>, path: &str, field: &str) -> Result<f64, SourceBundleError> {
    let number = match value {
        Some(Sexp::Integer(value)) => *value as f64,
        Some(Sexp::Float(value)) => *value,
        _ => return Err(content(path, format!("{field} requires a number"))),
    };
    if !number.is_finite() {
        return Err(content(path, format!("{field} requires a finite number")));
    }
    Ok(number)
}
fn native_position(
    form: &Sexp,
    kind: SchematicAuthoredAnnotationKind,
    path: &str,
) -> Result<SchematicNativeLoadedPoint, SourceBundleError> {
    let Some(at) = child(form, "at", path)? else {
        // Native constructors start at the origin if the field is absent.
        return Ok(SchematicNativeLoadedPoint {
            at: SchematicPoint { x_iu: 0, y_iu: 0 },
            normalized: false,
            clamped: false,
        });
    };
    let count = if kind == SchematicAuthoredAnnotationKind::NoConnect {
        3
    } else {
        4
    };
    if list(at).len() != count {
        return Err(content(
            path,
            "annotation at has invalid coordinate/angle arity",
        ));
    }
    let x = crate::schematic_native_load::loaded_number(
        number(list(at).get(1), path, "annotation x")?,
        path,
    )?;
    let y = crate::schematic_native_load::loaded_number(
        number(list(at).get(2), path, "annotation y")?,
        path,
    )?;
    Ok(SchematicNativeLoadedPoint {
        at: SchematicPoint {
            x_iu: x.iu,
            y_iu: y.iu,
        },
        normalized: x.normalized || y.normalized,
        clamped: x.clamped || y.clamped,
    })
}
