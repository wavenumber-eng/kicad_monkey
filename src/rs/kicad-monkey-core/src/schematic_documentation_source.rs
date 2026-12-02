//! Bounded authored sheet documentation. No plot operations or electrical facts.
use crate::sexpr::{ErrorKind, Lexer, Sexp, TokenKind, decode_quoted, parse};
use crate::sexpr_projection::{FormSpan, Selector as FormSelector, scan_form_spans};
use crate::{
    KiCadColor, KiCadTextEffects, SchematicDocument, SchematicNativeLoadedNumber,
    SchematicNativeLoadedPoint, SchematicPoint, SchematicSourceForm, SchematicWireLineStyle,
    SourceBundleError, SourceBundleErrorKind,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

mod facts;
pub use facts::*;
mod native_pose;
mod root_identity;
mod rule_area;
pub use native_pose::SchematicDocumentationNativeTextPose;
pub use rule_area::SchematicDocumentationNativeRuleAreaOutline;
mod image;
pub use image::*;
mod native_box;
pub use native_box::*;
mod native_order;
pub use native_order::*;
mod table;
pub use table::*;
mod table_borders;
pub use table_borders::*;

#[derive(Clone, Copy, Debug)]
pub struct SchematicDocumentationSourceLimits {
    pub max_source_bytes: usize,
    pub max_scan_bytes: usize,
    pub max_list_forms: usize,
    pub max_tokens: usize,
    pub max_rows: usize,
    pub max_points: usize,
    pub max_group_members: usize,
    pub max_native_angle_steps: usize,
    pub max_image_encoded_bytes: usize,
    pub max_image_decoded_bytes: usize,
    pub max_image_total_decoded_bytes: usize,
    pub max_image_pixels: u64,
    pub max_image_total_raster_bytes: u64,
    pub max_table_cells_per_table: usize,
    pub max_table_total_cells: usize,
    pub max_table_dimension_values: usize,
    pub max_table_border_segments: usize,
}
impl Default for SchematicDocumentationSourceLimits {
    fn default() -> Self {
        Self {
            max_source_bytes: 32 * 1024 * 1024,
            max_scan_bytes: 128 * 1024 * 1024,
            max_list_forms: 100_000,
            max_tokens: 2_000_000,
            max_rows: 100_000,
            max_points: 100_000,
            max_group_members: 100_000,
            max_native_angle_steps: 4096,
            max_image_encoded_bytes: 16 * 1024 * 1024,
            max_image_decoded_bytes: 12 * 1024 * 1024,
            max_image_total_decoded_bytes: 24 * 1024 * 1024,
            max_image_pixels: 64 * 1024 * 1024,
            max_image_total_raster_bytes: 256 * 1024 * 1024,
            max_table_cells_per_table: 10_000,
            max_table_total_cells: 10_000,
            max_table_dimension_values: 20_000,
            max_table_border_segments: 25_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SchematicDocumentationKind {
    Text,
    TextBox,
    Polyline,
    Rectangle,
    Circle,
    Arc,
    Bezier,
    Ellipse,
    EllipseArc,
    Image,
    Group,
    Table,
    RuleArea,
}
impl SchematicDocumentationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::TextBox => "text_box",
            Self::Polyline => "polyline",
            Self::Rectangle => "rectangle",
            Self::Circle => "circle",
            Self::Arc => "arc",
            Self::Bezier => "bezier",
            Self::Ellipse => "ellipse",
            Self::EllipseArc => "ellipse_arc",
            Self::Image => "image",
            Self::Group => "group",
            Self::Table => "table",
            Self::RuleArea => "rule_area",
        }
    }
    fn from_head(head: &str) -> Option<Self> {
        Some(match head {
            "text" => Self::Text,
            "text_box" => Self::TextBox,
            "polyline" => Self::Polyline,
            "rectangle" => Self::Rectangle,
            "circle" => Self::Circle,
            "arc" => Self::Arc,
            "bezier" => Self::Bezier,
            "ellipse" => Self::Ellipse,
            "ellipse_arc" => Self::EllipseArc,
            "image" => Self::Image,
            "group" => Self::Group,
            "table" => Self::Table,
            "rule_area" => Self::RuleArea,
            _ => return None,
        })
    }
    fn shape(self) -> bool {
        matches!(
            self,
            Self::Polyline
                | Self::Rectangle
                | Self::Circle
                | Self::Arc
                | Self::Bezier
                | Self::Ellipse
                | Self::EllipseArc
        )
    }
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SchematicDocumentationSelector {
    pub kind: SchematicDocumentationKind,
    pub ordinal: usize,
}

/// Independent selected-child reads. Text, UUID and geometry do not depend on
/// successful parsing of unrelated paint, encoded image data or table cells.
#[derive(Clone, Debug)]
pub struct SchematicDocumentationRecord<'a> {
    pub selector: SchematicDocumentationSelector,
    pub form: SchematicSourceForm<'a>,
    pub uuid: Result<Option<String>, SourceBundleError>,
    pub text: Result<Option<String>, SourceBundleError>,
    pub geometry: Result<Option<SchematicDocumentationGeometry>, SourceBundleError>,
    pub effects: Result<Option<KiCadTextEffects>, SourceBundleError>,
    pub stroke: Result<Option<SchematicDocumentationStroke>, SourceBundleError>,
    pub fill: Result<Option<SchematicDocumentationFill>, SourceBundleError>,
    pub start_shape: Result<Option<crate::line_ending::LineEnding>, SourceBundleError>,
    pub end_shape: Result<Option<crate::line_ending::LineEnding>, SourceBundleError>,
    pub group: Result<Option<SchematicDocumentationGroup>, SourceBundleError>,
    pub flags: Result<SchematicDocumentationFlags, SourceBundleError>,
    pub custom_properties: Result<BTreeMap<String, String>, SourceBundleError>,
    /// Borrowed original form only. No decoded bytes or placement authority yet.
    pub image: Option<SchematicDocumentationImageSource<'a>>,
    /// Borrowed original form only. Cell/border/span reads are separate.
    pub table: Option<SchematicDocumentationTableSource<'a>>,
}
/// UUID facts from every original root child form, before documentation kind,
/// geometry or importer admission filtering. No group/role permission is issued.
#[derive(Clone, Debug)]
pub struct SchematicDocumentationRootUuid<'a> {
    pub original_root_ordinal: usize,
    pub authored_head: Option<String>,
    pub form: SchematicSourceForm<'a>,
    pub uuid: Result<Option<String>, SourceBundleError>,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationImageSource<'a> {
    source: &'a str,
    path: &'a str,
    selector: SchematicDocumentationSelector,
    range: Range<usize>,
}
#[derive(Clone, Debug)]
pub struct SchematicDocumentationTableSource<'a> {
    source: &'a str,
    path: &'a str,
    selector: SchematicDocumentationSelector,
    range: Range<usize>,
}
macro_rules! source_handle {
    ($kind:ident) => {
        impl<'a> $kind<'a> {
            pub fn selector(&self) -> SchematicDocumentationSelector {
                self.selector
            }
            pub fn source_form(&self) -> SchematicSourceForm<'a> {
                SchematicSourceForm {
                    ordinal: self.selector.ordinal,
                    source_range: self.range.clone(),
                    source: &self.source[self.range.clone()],
                }
            }
            pub fn source_path(&self) -> &'a str {
                self.path
            }
        }
    };
}
source_handle!(SchematicDocumentationImageSource);
source_handle!(SchematicDocumentationTableSource);

#[derive(Debug)]
pub struct SchematicDocumentationSourceView<'a> {
    source: &'a str,
    path: &'a str,
    rows: Vec<(SchematicDocumentationSelector, FormSpan)>,
    index: BTreeMap<SchematicDocumentationSelector, usize>,
    limits: SchematicDocumentationSourceLimits,
}
pub struct SchematicDocumentationReader<'v, 'a> {
    view: &'v SchematicDocumentationSourceView<'a>,
    budget: Budget<'a>,
    image_version: Option<Result<u32, SourceBundleError>>,
}

impl SchematicDocument {
    pub fn documentation_sources(
        &self,
        limits: SchematicDocumentationSourceLimits,
    ) -> Result<SchematicDocumentationSourceView<'_>, SourceBundleError> {
        let (source, path) = (self.source(), self.source_path());
        if source.len() > limits.max_source_bytes {
            return Err(resource(path, "documentation source byte ceiling exceeded"));
        }
        let mut budget = Budget::new(path, limits);
        budget.preflight(source)?;
        budget.scan(source.len())?;
        let spans = scan_form_spans(
            source,
            &FormSelector {
                heads: Some(BTreeSet::from(
                    [
                        "text",
                        "text_box",
                        "polyline",
                        "rectangle",
                        "circle",
                        "arc",
                        "bezier",
                        "ellipse",
                        "ellipse_arc",
                        "image",
                        "group",
                        "table",
                        "rule_area",
                    ]
                    .map(str::to_owned),
                )),
                min_depth: Some(1),
                max_depth: Some(1),
                ..Default::default()
            },
        )
        .map_err(|error| sexpr_error(path, error))?;
        if spans.len() > limits.max_rows {
            return Err(resource(path, "documentation row ceiling exceeded"));
        }
        let mut counts = BTreeMap::new();
        let rows = spans
            .into_iter()
            .map(|span| {
                let kind = SchematicDocumentationKind::from_head(
                    span.head.as_deref().expect("selected head"),
                )
                .expect("selected kind");
                let ordinal = counts.entry(kind).or_insert(0);
                let selector = SchematicDocumentationSelector {
                    kind,
                    ordinal: *ordinal,
                };
                *ordinal += 1;
                (selector, span)
            })
            .collect::<Vec<_>>();
        let index = rows
            .iter()
            .enumerate()
            .map(|(index, (selector, _))| (*selector, index))
            .collect();
        Ok(SchematicDocumentationSourceView {
            source,
            path,
            rows,
            index,
            limits,
        })
    }
}
impl<'a> SchematicDocumentationSourceView<'a> {
    pub fn selectors(&self) -> impl ExactSizeIterator<Item = SchematicDocumentationSelector> + '_ {
        self.rows.iter().map(|(selector, _)| *selector)
    }
    /// One session charges all selected rows, including repeated/malformed reads.
    pub fn reader(&self) -> SchematicDocumentationReader<'_, 'a> {
        SchematicDocumentationReader {
            view: self,
            budget: Budget::new(self.path, self.limits),
            image_version: None,
        }
    }
}
impl<'a> SchematicDocumentationReader<'_, 'a> {
    /// A bounded original UUID inventory for cross-kind ambiguity checks.
    /// Includes unreadable UUID facets; consumers must not treat incomplete
    /// identity evidence as proof that a retained member is source-unique.
    pub fn root_uuid_inventory(
        &mut self,
    ) -> Result<Vec<SchematicDocumentationRootUuid<'a>>, SourceBundleError> {
        let count = self.budget.root_rows_before_spans(self.view.source)?;
        let root = Fields::new(self.view.source, self.view.path, &mut self.budget)?;
        if root.spans.len() != count {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "root UUID inventory preflight/span count invariant failed",
            ));
        }
        let mut rows = Vec::new();
        for (ordinal, span) in root.spans.iter().enumerate() {
            self.budget.row()?;
            let fields = Fields::new(
                &self.view.source[span.range.clone()],
                self.view.path,
                &mut self.budget,
            )?;
            let uuid = facet(root_identity::uuid(
                &fields,
                span.head.as_deref(),
                &mut self.budget,
            ))?;
            // Unkeyed headers/data stay charged but need no output row. A
            // malformed UUID remains visible rather than disappearing here.
            if matches!(&uuid, Ok(None)) {
                continue;
            }
            rows.push(SchematicDocumentationRootUuid {
                original_root_ordinal: ordinal,
                authored_head: span.head.clone(),
                form: SchematicSourceForm {
                    ordinal,
                    source_range: span.range.clone(),
                    source: &self.view.source[span.range.clone()],
                },
                uuid,
            });
        }
        Ok(rows)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "documentation record reader decodes each authored form variant explicitly"
    )]
    pub fn record(
        &mut self,
        selector: SchematicDocumentationSelector,
    ) -> Result<Option<SchematicDocumentationRecord<'a>>, SourceBundleError> {
        let Some(&index) = self.view.index.get(&selector) else {
            return Ok(None);
        };
        self.budget.row()?;
        let span = &self.view.rows[index].1;
        let fields = Fields::new(
            &self.view.source[span.range.clone()],
            self.view.path,
            &mut self.budget,
        )?;
        let kind = selector.kind;
        let shape = (|| {
            if kind != SchematicDocumentationKind::RuleArea {
                return Ok(None);
            }
            let mut shapes = fields.spans.iter().filter(|span| {
                span.head
                    .as_deref()
                    .and_then(SchematicDocumentationKind::from_head)
                    .is_some_and(|kind| kind.shape())
            });
            let Some(shape) = shapes.next() else {
                return Err(content(fields.path, "rule area requires one known shape"));
            };
            if shapes.next().is_some() {
                return Err(content(fields.path, "rule area has competing shapes"));
            }
            let kind =
                SchematicDocumentationKind::from_head(shape.head.as_deref().expect("shape head"))
                    .expect("known shape");
            Ok(Some((
                kind,
                Fields::new(
                    &fields.source[shape.range.clone()],
                    fields.path,
                    &mut self.budget,
                )?,
            )))
        })();
        let effective = match &shape {
            Ok(Some((kind, fields))) => Ok((*kind, fields)),
            Ok(None) => Ok((kind, &fields)),
            Err(error) => Err(error.clone()),
        };
        let uuid = facet(
            effective
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|(_, fields)| facts::scalar(fields, "uuid", &mut self.budget)),
        )?;
        let geometry = facet(
            effective
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|(kind, fields)| facts::geometry(fields, *kind, &mut self.budget)),
        )?;
        let stroke = facet(
            effective
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|(_, fields)| facts::stroke(fields, &mut self.budget)),
        )?;
        let fill = facet(
            effective
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|(_, fields)| facts::fill(fields, &mut self.budget)),
        )?;
        let start_shape = facet(
            effective
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|(_, fields)| {
                    facts::line_ending(fields, "start_shape", &mut self.budget)
                }),
        )?;
        let end_shape = facet(
            effective
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|(_, fields)| facts::line_ending(fields, "end_shape", &mut self.budget)),
        )?;
        let text = facet(
            if matches!(
                kind,
                SchematicDocumentationKind::Text | SchematicDocumentationKind::TextBox
            ) {
                facts::leading(&fields, &mut self.budget).map(|text| Some(text.to_owned()))
            } else {
                Ok(None)
            },
        )?;
        let effects = facet(facts::effects(&fields, &mut self.budget))?;
        let group = facet(if kind == SchematicDocumentationKind::Group {
            facts::group(&fields, &mut self.budget).map(Some)
        } else {
            Ok(None)
        })?;
        let flags = facet(facts::flags(&fields, &mut self.budget))?;
        let custom_properties = facet(facts::custom_properties(&fields, &mut self.budget))?;
        Ok(Some(SchematicDocumentationRecord {
            selector,
            form: SchematicSourceForm {
                ordinal: selector.ordinal,
                source_range: span.range.clone(),
                source: &self.view.source[span.range.clone()],
            },
            uuid,
            text,
            geometry,
            effects,
            stroke,
            fill,
            start_shape,
            end_shape,
            group,
            flags,
            custom_properties,
            image: (kind == SchematicDocumentationKind::Image).then(|| {
                SchematicDocumentationImageSource {
                    source: self.view.source,
                    path: self.view.path,
                    selector,
                    range: span.range.clone(),
                }
            }),
            table: (kind == SchematicDocumentationKind::Table).then(|| {
                SchematicDocumentationTableSource {
                    source: self.view.source,
                    path: self.view.path,
                    selector,
                    range: span.range.clone(),
                }
            }),
        }))
    }
}

struct Budget<'a> {
    path: &'a str,
    limits: SchematicDocumentationSourceLimits,
    scanned: usize,
    tokens: usize,
    rows: usize,
    points: usize,
    members: usize,
    angle_steps: usize,
    image_decoded: usize,
    image_raster: u64,
    table_cells: usize,
    table_dimensions: usize,
    table_border_segments: usize,
}
impl<'a> Budget<'a> {
    fn new(path: &'a str, limits: SchematicDocumentationSourceLimits) -> Self {
        Self {
            path,
            limits,
            scanned: 0,
            tokens: 0,
            rows: 0,
            points: 0,
            members: 0,
            angle_steps: 0,
            image_decoded: 0,
            image_raster: 0,
            table_cells: 0,
            table_dimensions: 0,
            table_border_segments: 0,
        }
    }
    fn scan(&mut self, bytes: usize) -> Result<(), SourceBundleError> {
        self.scanned = self
            .scanned
            .checked_add(bytes)
            .ok_or_else(|| resource(self.path, "documentation scan count overflow"))?;
        if self.scanned > self.limits.max_scan_bytes {
            return Err(resource(
                self.path,
                "documentation scan byte ceiling exceeded",
            ));
        }
        Ok(())
    }
    /// Count every root child list, independent of its head, before an
    /// immediate-child span vector or selected UUID AST can be allocated.
    fn root_rows_before_spans(&mut self, source: &str) -> Result<usize, SourceBundleError> {
        self.scan(source.len())?;
        let (mut depth, mut count) = (0usize, 0usize);
        for token in Lexer::new(source) {
            let token = token.map_err(|error| sexpr_error(self.path, error))?;
            self.tokens = self
                .tokens
                .checked_add(1)
                .ok_or_else(|| resource(self.path, "documentation token count overflow"))?;
            if self.tokens > self.limits.max_tokens {
                return Err(resource(
                    self.path,
                    "documentation aggregate token ceiling exceeded",
                ));
            }
            match token.kind {
                TokenKind::Left => {
                    if depth == 1 {
                        count = count
                            .checked_add(1)
                            .ok_or_else(|| resource(self.path, "root UUID row count overflow"))?;
                        if self
                            .rows
                            .checked_add(count)
                            .is_none_or(|total| total > self.limits.max_rows)
                        {
                            return Err(resource(
                                self.path,
                                "root UUID aggregate row ceiling exceeded before span allocation",
                            ));
                        }
                    }
                    depth += 1;
                }
                TokenKind::Right => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        Ok(count)
    }
    fn preflight(&mut self, source: &str) -> Result<(), SourceBundleError> {
        self.scan(source.len())?;
        let mut forms = 0usize;
        let (mut depth, mut head, mut rows) = (0usize, false, 0usize);
        for token in Lexer::new(source) {
            let token = token.map_err(|error| sexpr_error(self.path, error))?;
            self.tokens = self
                .tokens
                .checked_add(1)
                .ok_or_else(|| resource(self.path, "documentation token count overflow"))?;
            if self.tokens > self.limits.max_tokens {
                return Err(resource(
                    self.path,
                    "documentation aggregate token ceiling exceeded",
                ));
            }
            match token.kind {
                TokenKind::Left => {
                    forms += 1;
                    if forms > self.limits.max_list_forms {
                        return Err(resource(
                            self.path,
                            "documentation list ceiling exceeded before allocation",
                        ));
                    }
                    depth += 1;
                    head = true;
                }
                TokenKind::Right => {
                    depth = depth.saturating_sub(1);
                    head = false;
                }
                _ => {
                    if head && depth == 2 {
                        let decoded;
                        let value = if token.kind == TokenKind::QuotedString {
                            decoded = decode_quoted(token.lexeme);
                            decoded.as_str()
                        } else {
                            token.lexeme
                        };
                        if SchematicDocumentationKind::from_head(value).is_some() {
                            rows += 1;
                            if rows > self.limits.max_rows {
                                return Err(resource(
                                    self.path,
                                    "documentation row ceiling exceeded before span allocation",
                                ));
                            }
                        }
                    }
                    head = false;
                }
            }
        }
        Ok(())
    }
    /// Count direct candidate values before allocating their selected AST.
    /// Unknown child lists/scalars count too; malformed rows do not evade caps.
    fn candidates(&mut self, source: &str) -> Result<usize, SourceBundleError> {
        self.scan(source.len())?;
        let (mut depth, mut first, mut count) = (0usize, true, 0usize);
        for token in Lexer::new(source) {
            let token = token.map_err(|error| sexpr_error(self.path, error))?;
            self.tokens = self
                .tokens
                .checked_add(1)
                .ok_or_else(|| resource(self.path, "documentation token count overflow"))?;
            if self.tokens > self.limits.max_tokens {
                return Err(resource(
                    self.path,
                    "documentation aggregate token ceiling exceeded",
                ));
            }
            match token.kind {
                TokenKind::Left => {
                    if depth == 1 {
                        count += 1;
                    }
                    depth += 1;
                }
                TokenKind::Right => {
                    depth = depth.saturating_sub(1);
                }
                _ if depth == 1 => {
                    if first {
                        first = false;
                    } else {
                        count += 1;
                    }
                }
                _ => {}
            }
        }
        Ok(count)
    }
    fn row(&mut self) -> Result<(), SourceBundleError> {
        self.rows += 1;
        if self.rows > self.limits.max_rows {
            return Err(resource(
                self.path,
                "documentation aggregate read ceiling exceeded",
            ));
        }
        Ok(())
    }
    fn angle_step(&mut self) -> Result<(), SourceBundleError> {
        self.angle_steps = self
            .angle_steps
            .checked_add(1)
            .ok_or_else(|| resource(self.path, "documentation native angle step overflow"))?;
        if self.angle_steps > self.limits.max_native_angle_steps {
            return Err(resource(
                self.path,
                "documentation native angle work ceiling exceeded",
            ));
        }
        Ok(())
    }
    fn points(&mut self, count: usize) -> Result<(), SourceBundleError> {
        self.points = self
            .points
            .checked_add(count)
            .ok_or_else(|| resource(self.path, "documentation point count overflow"))?;
        if self.points > self.limits.max_points {
            return Err(resource(
                self.path,
                "documentation aggregate point ceiling exceeded",
            ));
        }
        Ok(())
    }
    fn members(&mut self, count: usize) -> Result<(), SourceBundleError> {
        self.members = self
            .members
            .checked_add(count)
            .ok_or_else(|| resource(self.path, "documentation member count overflow"))?;
        if self.members > self.limits.max_group_members {
            return Err(resource(
                self.path,
                "documentation aggregate member ceiling exceeded",
            ));
        }
        Ok(())
    }
}
struct Fields<'a> {
    source: &'a str,
    path: &'a str,
    spans: Vec<FormSpan>,
}
impl<'a> Fields<'a> {
    fn new(
        source: &'a str,
        path: &'a str,
        budget: &mut Budget<'_>,
    ) -> Result<Self, SourceBundleError> {
        budget.preflight(source)?;
        budget.scan(source.len())?;
        let spans = scan_form_spans(
            source,
            &FormSelector {
                min_depth: Some(1),
                max_depth: Some(1),
                ..Default::default()
            },
        )
        .map_err(|error| sexpr_error(path, error))?;
        Ok(Self {
            source,
            path,
            spans,
        })
    }
    fn form(&self, key: &str, budget: &mut Budget<'_>) -> Result<Option<Sexp>, SourceBundleError> {
        let mut matches = self
            .spans
            .iter()
            .filter(|span| span.head.as_deref() == Some(key));
        let Some(span) = matches.next() else {
            return Ok(None);
        };
        if matches.next().is_some() {
            return Err(content(self.path, format!("ambiguous documentation {key}")));
        }
        let source = &self.source[span.range.clone()];
        budget.preflight(source)?;
        if key == "pts" {
            let count = budget.candidates(source)?;
            budget.points(count)?;
        }
        if key == "members" {
            let count = budget.candidates(source)?;
            budget.members(count)?;
        }
        budget.scan(source.len())?;
        parse(source)
            .map(Some)
            .map_err(|error| sexpr_error(self.path, error))
    }
}
fn failure(path: &str, kind: SourceBundleErrorKind, reason: impl ToString) -> SourceBundleError {
    SourceBundleError::new(kind, Some(path), reason.to_string())
}
fn facet<T>(
    result: Result<T, SourceBundleError>,
) -> Result<Result<T, SourceBundleError>, SourceBundleError> {
    match result {
        Err(error) if error.kind != SourceBundleErrorKind::Schematic => Err(error),
        result => Ok(result),
    }
}
fn content(path: &str, reason: impl ToString) -> SourceBundleError {
    failure(path, SourceBundleErrorKind::Schematic, reason)
}
fn resource(path: &str, reason: impl ToString) -> SourceBundleError {
    failure(path, SourceBundleErrorKind::ResourceLimit, reason)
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
fn number(form: Option<&Sexp>, path: &str) -> Result<f64, SourceBundleError> {
    let value = match form {
        Some(Sexp::Integer(value)) => *value as f64,
        Some(Sexp::Float(value)) => *value,
        _ => return Err(content(path, "documentation numeric scalar required")),
    };
    if !value.is_finite() {
        return Err(content(
            path,
            "documentation finite numeric scalar required",
        ));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn root_uuid_preflight_stops_at_all_root_row_cap_before_later_malformed_input() {
        let mut budget = Budget::new(
            "root.kicad_sch",
            SchematicDocumentationSourceLimits {
                max_rows: 1,
                ..Default::default()
            },
        );
        let error = budget
            .root_rows_before_spans("(kicad_sch (wire) (future_extension) \"unterminated")
            .unwrap_err();
        assert_eq!(error.kind, SourceBundleErrorKind::ResourceLimit);
        assert!(error.message.contains("before span allocation"));
    }
}
