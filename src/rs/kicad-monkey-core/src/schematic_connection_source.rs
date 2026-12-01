//! Checked, borrowed scalar-wire and junction facts from exact authored rows.
//! These facts do not establish electrical contact or resolve drawing defaults.
use crate::schematic_segment_index::{SchematicSegment, SchematicSegmentIndex};
use crate::schematic_source::parse_iu;
use crate::sexpr::{Lexer, Token, TokenKind, decode_quoted};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use crate::{KiCadColor, SchematicDocument, SchematicPoint, SchematicSourceForm};
use crate::{SourceBundleError, SourceBundleErrorKind};
use std::collections::BTreeSet;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicCarrierIssueKind {
    Wire,
    Junction,
}

/// One original wire/junction row omitted by import-only compact projection.
/// Its original ordinal is not an index into the retained compact subset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicCarrierIssue {
    pub kind: SchematicCarrierIssueKind,
    pub ordinal: usize,
    pub source_range: Range<usize>,
    pub error: SourceBundleError,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicWireLineStyle {
    Default,
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
}

/// Raw native settings. Missing, zero and negative widths remain distinct;
/// interpreting defaults is the consumer's separate source-qualified decision.
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicWireStroke {
    pub width_iu: Option<i64>,
    pub style: Option<SchematicWireLineStyle>,
    pub color: Option<KiCadColor>,
}

#[derive(Clone, Debug)]
pub struct SchematicWireRecord<'a> {
    pub form: SchematicSourceForm<'a>,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub points: Result<[SchematicPoint; 2], SourceBundleError>,
    pub stroke: Result<Option<SchematicWireStroke>, SourceBundleError>,
}

#[derive(Clone, Debug)]
pub struct SchematicJunctionRecord<'a> {
    pub form: SchematicSourceForm<'a>,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub at: Result<SchematicPoint, SourceBundleError>,
    pub diameter_iu: Result<Option<i64>, SourceBundleError>,
    pub color: Result<Option<KiCadColor>, SourceBundleError>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SchematicWireGeometryOmissionReason {
    Malformed(SourceBundleError),
    ZeroLength,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicWireGeometryOmission {
    pub ordinal: usize,
    pub reason: SchematicWireGeometryOmissionReason,
}

/// Exact geometric containment over a selected original-row subset. Neither
/// this index nor a successful query grants electrical-contact authority.
#[derive(Debug)]
pub struct SchematicWireGeometryIndex {
    index: SchematicSegmentIndex,
    omissions: Vec<SchematicWireGeometryOmission>,
}

impl SchematicWireGeometryIndex {
    pub fn omissions(&self) -> &[SchematicWireGeometryOmission] {
        &self.omissions
    }

    /// Original wire ordinals in source order. Uses the existing Source exact
    /// integer segment predicate, including its checked-overflow errors.
    pub fn containing(&self, point: SchematicPoint) -> Result<Vec<usize>, SourceBundleError> {
        let mut ordinals = Vec::new();
        self.index.for_each_containing(point, |segment| {
            ordinals.push(segment.ordinal);
            true
        })?;
        ordinals.sort_unstable();
        Ok(ordinals)
    }
}

/// One structural scan; each query checks only its original row. Ordinals are
/// per kind, include malformed rows, and never stand in for an authored UUID.
#[derive(Debug)]
pub struct SchematicConnectionSourceView<'a> {
    source: &'a str,
    path: &'a str,
    wires: Vec<FormSpan>,
    junctions: Vec<FormSpan>,
}

impl SchematicDocument {
    pub fn connection_sources(
        &self,
    ) -> Result<SchematicConnectionSourceView<'_>, SourceBundleError> {
        SchematicConnectionSourceView::new(self.source(), self.source_path())
    }
}

impl<'a> SchematicConnectionSourceView<'a> {
    pub(crate) fn source_path(&self) -> &str {
        self.path
    }
    pub(crate) fn new(source: &'a str, path: &'a str) -> Result<Self, SourceBundleError> {
        let spans = scan_form_spans(
            source,
            &Selector {
                heads: Some(BTreeSet::from(["wire".into(), "junction".into()])),
                min_depth: Some(1),
                max_depth: Some(1),
                ..Selector::default()
            },
        )
        .map_err(|e| failure(path, e))?;
        let (wires, junctions) = spans
            .into_iter()
            .partition(|s| s.head.as_deref() == Some("wire"));
        Ok(Self {
            source,
            path,
            wires,
            junctions,
        })
    }

    pub fn wire_count(&self) -> usize {
        self.wires.len()
    }
    pub fn junction_count(&self) -> usize {
        self.junctions.len()
    }

    /// Borrow an indexed original form without invoking its eager fact readers.
    /// Focused consumers can enforce their invocation budget before those reads.
    pub(crate) fn wire_source_form(&self, ordinal: usize) -> Option<SchematicSourceForm<'a>> {
        Some(self.form(self.wires.get(ordinal)?, ordinal))
    }

    pub(crate) fn junction_source_form(&self, ordinal: usize) -> Option<SchematicSourceForm<'a>> {
        Some(self.form(self.junctions.get(ordinal)?, ordinal))
    }

    /// Index only caller-selected original wire ordinals, for example after
    /// model-coordinate representability checks. Unknown/repeated selectors
    /// are caller contract errors; selected malformed/zero rows are omissions.
    pub fn wire_geometry_index(
        &self,
        original_ordinals: &[usize],
    ) -> Result<SchematicWireGeometryIndex, SourceBundleError> {
        let mut selected = BTreeSet::new();
        for ordinal in original_ordinals {
            if *ordinal >= self.wires.len() || !selected.insert(*ordinal) {
                return Err(SourceBundleError::new(
                    SourceBundleErrorKind::Contract,
                    Some(self.path),
                    format!("wire geometry selector {ordinal} is foreign or repeated"),
                ));
            }
        }
        let mut segments = Vec::new();
        let mut omissions = Vec::new();
        for ordinal in selected {
            let span = &self.wires[ordinal];
            match wire_points(&self.source[span.range.clone()], self.path) {
                Ok([a, b]) => match SchematicSegment::new(a, b, ordinal) {
                    Some(segment) => segments.push(segment),
                    None => omissions.push(SchematicWireGeometryOmission {
                        ordinal,
                        reason: SchematicWireGeometryOmissionReason::ZeroLength,
                    }),
                },
                Err(error) => omissions.push(SchematicWireGeometryOmission {
                    ordinal,
                    reason: SchematicWireGeometryOmissionReason::Malformed(error),
                }),
            }
        }
        Ok(SchematicWireGeometryIndex {
            index: SchematicSegmentIndex::build(segments, self.path)?,
            omissions,
        })
    }

    pub fn wire(&self, ordinal: usize) -> Option<SchematicWireRecord<'a>> {
        let form = self.form(self.wires.get(ordinal)?, ordinal);
        Some(SchematicWireRecord {
            uuid: optional_uuid(form.source, self.path),
            points: wire_points(form.source, self.path),
            stroke: stroke(form.source, self.path),
            form,
        })
    }

    pub fn junction(&self, ordinal: usize) -> Option<SchematicJunctionRecord<'a>> {
        let form = self.form(self.junctions.get(ordinal)?, ordinal);
        Some(SchematicJunctionRecord {
            uuid: optional_uuid(form.source, self.path),
            at: selected(form.source, "at", self.path).and_then(|at| {
                point(
                    at.ok_or_else(|| failure(self.path, "junction is missing at"))?,
                    self.path,
                )
            }),
            diameter_iu: optional_number(form.source, "diameter", self.path),
            color: optional_color(form.source, self.path),
            form,
        })
    }

    fn form(&self, span: &FormSpan, ordinal: usize) -> SchematicSourceForm<'a> {
        SchematicSourceForm {
            ordinal,
            source_range: span.range.clone(),
            source: &self.source[span.range.clone()],
        }
    }
}

fn failure(path: &str, message: impl std::fmt::Display) -> SourceBundleError {
    SourceBundleError::new(
        SourceBundleErrorKind::Schematic,
        Some(path),
        message.to_string(),
    )
}

fn children(source: &str, path: &str) -> Result<Vec<FormSpan>, SourceBundleError> {
    scan_form_spans(
        source,
        &Selector {
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )
    .map_err(|e| failure(path, e))
}

pub(crate) fn selected<'a>(
    source: &'a str,
    key: &str,
    path: &str,
) -> Result<Option<&'a str>, SourceBundleError> {
    Ok(selected_range(source, key, path)?.map(|range| &source[range]))
}

pub(crate) fn selected_range(
    source: &str,
    key: &str,
    path: &str,
) -> Result<Option<Range<usize>>, SourceBundleError> {
    let mut selected = None;
    for span in children(source, path)?
        .into_iter()
        .filter(|s| s.head.as_deref() == Some(key))
    {
        if selected.is_some() {
            return Err(failure(path, format!("duplicate {key} form")));
        }
        selected = Some(span.range);
    }
    Ok(selected)
}

/// Exactly N direct scalars: nested forms and surplus values cannot slide into
/// a valid shape by being ignored during projection.
pub(crate) fn scalars<'a>(
    source: &'a str,
    count: usize,
    path: &str,
) -> Result<Vec<Token<'a>>, SourceBundleError> {
    let mut lexer = Lexer::new(source);
    let mut next = || {
        lexer
            .next()
            .transpose()
            .map_err(|e| failure(path, e))?
            .ok_or_else(|| failure(path, "incomplete scalar form"))
    };
    if next()?.kind != TokenKind::Left || next()?.kind != TokenKind::Atom {
        return Err(failure(path, "expected a named scalar form"));
    }
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let token = next()?;
        if matches!(token.kind, TokenKind::Left | TokenKind::Right) {
            return Err(failure(path, "expected direct scalar value"));
        }
        values.push(token);
    }
    if next()?.kind != TokenKind::Right {
        return Err(failure(path, "unexpected extra scalar or nested form"));
    }
    if lexer
        .next()
        .transpose()
        .map_err(|e| failure(path, e))?
        .is_some()
    {
        return Err(failure(path, "unexpected trailing source"));
    }
    Ok(values)
}

fn text(token: &Token<'_>, path: &str) -> Result<String, SourceBundleError> {
    match token.kind {
        TokenKind::Atom => Ok(token.lexeme.to_owned()),
        TokenKind::QuotedString => Ok(decode_quoted(token.lexeme)),
        _ => Err(failure(path, "expected string or atom")),
    }
}

fn number(token: &Token<'_>, path: &str) -> Result<i64, SourceBundleError> {
    if !matches!(token.kind, TokenKind::Integer | TokenKind::Float) {
        return Err(failure(path, "expected numeric coordinate"));
    }
    parse_iu(token.lexeme, path)
}

pub(crate) fn optional_uuid(source: &str, path: &str) -> Result<Option<String>, SourceBundleError> {
    selected(source, "uuid", path)?
        .map(|s| text(&scalars(s, 1, path)?[0], path))
        .transpose()
}

fn optional_number(source: &str, key: &str, path: &str) -> Result<Option<i64>, SourceBundleError> {
    selected(source, key, path)?
        .map(|s| number(&scalars(s, 1, path)?[0], path))
        .transpose()
}

fn point(source: &str, path: &str) -> Result<SchematicPoint, SourceBundleError> {
    let values = scalars(source, 2, path)?;
    Ok(SchematicPoint {
        x_iu: number(&values[0], path)?,
        y_iu: number(&values[1], path)?,
    })
}

fn wire_points(source: &str, path: &str) -> Result<[SchematicPoint; 2], SourceBundleError> {
    let points = wire_point_sources(source, path)?;
    Ok([point(points[0], path)?, point(points[1], path)?])
}

pub(crate) fn wire_point_sources<'a>(
    source: &'a str,
    path: &str,
) -> Result<[&'a str; 2], SourceBundleError> {
    let pts = selected(source, "pts", path)?.ok_or_else(|| failure(path, "wire is missing pts"))?;
    let points = children(pts, path)?;
    if points.len() != 2 || points.iter().any(|s| s.head.as_deref() != Some("xy")) {
        return Err(failure(path, "scalar wire requires exactly two xy forms"));
    }
    container(pts, path)?;
    Ok([&pts[points[0].range.clone()], &pts[points[1].range.clone()]])
}

/// A named container accepts child forms, never a direct value after its head.
fn container(source: &str, path: &str) -> Result<(), SourceBundleError> {
    let mut lexer = Lexer::new(source);
    let mut depth = 0usize;
    let mut root_head = false;
    while let Some(token) = lexer.next().transpose().map_err(|e| failure(path, e))? {
        match token.kind {
            TokenKind::Left => depth += 1,
            TokenKind::Right => depth -= 1,
            _ if depth == 1 && !root_head => root_head = true,
            _ if depth == 1 => return Err(failure(path, "unexpected direct value in container")),
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn stroke(
    source: &str,
    path: &str,
) -> Result<Option<SchematicWireStroke>, SourceBundleError> {
    selected(source, "stroke", path)?
        .map(|source| {
            container(source, path)?;
            let style = selected(source, "type", path)?
                .map(|s| {
                    let values = scalars(s, 1, path)?;
                    Ok(match text(&values[0], path)?.as_str() {
                        "default" => SchematicWireLineStyle::Default,
                        "solid" => SchematicWireLineStyle::Solid,
                        "dash" => SchematicWireLineStyle::Dash,
                        "dot" => SchematicWireLineStyle::Dot,
                        "dash_dot" => SchematicWireLineStyle::DashDot,
                        "dash_dot_dot" => SchematicWireLineStyle::DashDotDot,
                        other => {
                            return Err(failure(
                                path,
                                format!("unsupported wire stroke type {other}"),
                            ));
                        }
                    })
                })
                .transpose()?;
            Ok(SchematicWireStroke {
                width_iu: optional_number(source, "width", path)?,
                style,
                color: optional_color(source, path)?,
            })
        })
        .transpose()
}

fn optional_color(source: &str, path: &str) -> Result<Option<KiCadColor>, SourceBundleError> {
    selected(source, "color", path)?
        .map(|s| {
            let values = scalars(s, 4, path)?;
            let channel = |token: &Token<'_>| {
                if token.kind != TokenKind::Integer {
                    return Err(failure(path, "color channel requires integer"));
                }
                token
                    .lexeme
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (0..=255).contains(n))
                    .ok_or_else(|| failure(path, "color channel outside 0..255"))
            };
            if !matches!(values[3].kind, TokenKind::Integer | TokenKind::Float) {
                return Err(failure(path, "color alpha requires number"));
            }
            let alpha = values[3]
                .lexeme
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                .ok_or_else(|| failure(path, "color alpha outside 0..1"))?;
            Ok(KiCadColor {
                red: channel(&values[0])?,
                green: channel(&values[1])?,
                blue: channel(&values[2])?,
                alpha,
            })
        })
        .transpose()
}
