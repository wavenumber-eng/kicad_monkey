//! Remaining top-level PCB collections and focused shared-field writeback.

use super::*;
use std::collections::BTreeMap;

const DEFAULT_VERSION: i64 = 20_260_206;
const DEFAULT_GENERATOR: &str = "pcbnew";
const DEFAULT_GENERATOR_VERSION: &str = "10.0";
const DEFAULT_PAPER: &str = "A4";
const DEFAULT_THICKNESS: f64 = 1.6;

#[derive(Clone, Debug)]
pub(super) struct IndexedTable {
    span: FormSpan,
    cell_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbBoardMetadata {
    pub version: i64,
    pub generator: String,
    pub generator_version: String,
    pub paper: String,
    pub thickness: f64,
    pub legacy_teardrops: bool,
    pub embedded_fonts: bool,
    pub pad_to_mask_clearance: f64,
    pub pad_to_paste_clearance: f64,
    pub pad_to_paste_clearance_ratio: f64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbBoardVariant {
    pub name: String,
    pub description: Option<String>,
    pub source_range: Range<usize>,
}

/// One participant inside a KiCad 11 (`20260624`) `(constraint ...)` block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbConstraintMember {
    /// Persistent UUID of the referenced board or footprint item.
    pub item_uuid: String,
    /// Anchor feature token on that item (for example `whole`, `start`, `end`, `mid`, `center`, `radius`, `vertex`).
    pub anchor: String,
    /// Optional vertex ordinal when `anchor == "vertex"`.
    pub index: Option<i64>,
}

/// A KiCad 11 (`20260624`) geometric `(constraint ...)` on a board or footprint.
#[derive(Clone, Debug, PartialEq)]
pub struct PcbConstraint {
    /// Constraint type token (for example `coincident`, `fixed_length`, `horizontal`).
    pub constraint_type: String,
    pub uuid: Option<String>,
    pub members: Vec<PcbConstraintMember>,
    /// Optional numeric parameter (millimetres for lengths/radii, degrees for angles).
    pub value: Option<f64>,
    /// Whether the constraint drives geometry (defaults to `true` when omitted).
    pub driving: bool,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

/// A footprint-owned KiCad 11 `(constraint ...)` with its owning footprint index.
#[derive(Clone, Debug, PartialEq)]
pub struct PcbFootprintConstraint {
    pub footprint_index: usize,
    pub constraint: PcbConstraint,
}

/// One typed KiCad v11 (`20260512`) board-level `(net_chain ...)` under `(net_chains ...)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbNetChain {
    pub name: String,
    pub members: Vec<String>,
    pub terminal_pads: Vec<String>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbImage {
    pub at: PcbPoint,
    pub scale: f64,
    pub rotate: f64,
    pub opacity: f64,
    pub layer: String,
    pub locked: bool,
    pub encoded_data_bytes: usize,
    pub uuid: Option<String>,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbBarcode {
    pub at: PcbPoint,
    pub angle: f64,
    pub layer: String,
    pub width: f64,
    pub height: f64,
    pub text: String,
    pub text_height: f64,
    pub kind: String,
    pub ecc_level: Option<String>,
    pub locked: bool,
    pub show_text: bool,
    pub knockout: bool,
    pub margins: PcbPoint,
    pub uuid: Option<String>,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

/// Board table kind distinguishing authored `(table ...)` from KiCad v11
/// generated `(stackup_table ...)` (`20261030`) and `(drill_chart ...)` (`20260901`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PcbTableKind {
    #[default]
    Table,
    StackupTable,
    DrillChart,
}

/// One `(column (id ...) [(name "...")] [(justify ...)] [(width ...)] [(hide yes)])` spec.
#[derive(Clone, Debug, PartialEq)]
pub struct PcbGeneratedTableColumn {
    pub id: String,
    pub name: Option<String>,
    pub justify: Option<String>,
    pub width: Option<f64>,
    pub hide: bool,
}

/// Shared metadata for KiCad v11 generated tables (`stackup_table`, `drill_chart`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PcbGeneratedTableMeta {
    pub units: Option<String>,
    pub precision: Option<i64>,
    pub columns: Vec<PcbGeneratedTableColumn>,
    pub row_keys: Vec<(i64, String)>,
}

/// `(filter ...)` block on a KiCad v11 `(drill_chart ...)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PcbDrillChartFilter {
    pub plated: bool,
    pub npth: bool,
    pub vias: bool,
    pub slots: bool,
    pub backdrill: bool,
    pub castellated: bool,
}

impl Default for PcbDrillChartFilter {
    fn default() -> Self {
        Self {
            plated: true,
            npth: true,
            vias: true,
            slots: true,
            backdrill: true,
            castellated: true,
        }
    }
}

/// Extra metadata specific to KiCad v11 `(drill_chart ...)` (`20260901`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PcbDrillChartMeta {
    pub filter: Option<PcbDrillChartFilter>,
    pub totals: Option<bool>,
    pub symbol_column: Option<i64>,
    pub row_shapes: Vec<(i64, i64)>,
}

/// KiCad v11 `(drill_map ...)` board item (`20260901`; typed object model only).
#[derive(Clone, Debug, PartialEq)]
pub struct PcbDrillMap {
    pub uuid: Option<String>,
    pub locked: bool,
    pub layer: String,
    pub offset: PcbPoint,
    pub size: f64,
    pub span_all: bool,
    pub span_start: Option<String>,
    pub span_end: Option<String>,
    pub span_backdrill: bool,
    pub span_npth: bool,
    pub outline_slots: bool,
    pub guide_cross: bool,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbTable {
    pub kind: PcbTableKind,
    pub locked: bool,
    pub column_count: i64,
    pub layer: String,
    pub border_external: bool,
    pub border_header: bool,
    pub separator_rows: bool,
    pub separator_columns: bool,
    pub column_widths: Vec<f64>,
    pub row_heights: Vec<f64>,
    pub cell_count: usize,
    pub uuid: Option<String>,
    pub generated: Option<PcbGeneratedTableMeta>,
    pub drill_chart: Option<PcbDrillChartMeta>,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PcbTableCell {
    pub table_index: usize,
    pub text: String,
    pub start: PcbPoint,
    pub end: PcbPoint,
    pub margins: [f64; 4],
    pub column_span: i64,
    pub row_span: i64,
    pub angle: f64,
    pub layer: String,
    pub locked: bool,
    pub knockout: bool,
    pub uuid: Option<String>,
    pub custom_properties: BTreeMap<String, String>,
    pub source_range: Range<usize>,
}

impl<'a> PcbView<'a> {
    /// Return the board paper declaration, or KiCad Monkey's Python-compatible
    /// A4 default when the form is absent.
    pub fn paper(&self) -> Result<KiCadPaper, Error> {
        let Some(span) = self.first_top_level("paper") else {
            return Ok(KiCadPaper {
                size: DEFAULT_PAPER.to_owned(),
                width: None,
                height: None,
                portrait: false,
                source_range: None,
            });
        };
        let values = bounded_scalar_values(self.source, span, 4)?;
        let size = values
            .first()
            .map(token_string)
            .unwrap_or_else(|| DEFAULT_PAPER.to_owned());
        let mut numeric = values
            .iter()
            .skip(1)
            .filter(|value| token_string(value) != "portrait");
        let width = numeric
            .next()
            .map(|value| parse_f64(value, span))
            .transpose()?;
        let height = numeric
            .next()
            .map(|value| parse_f64(value, span))
            .transpose()?;
        Ok(KiCadPaper {
            size,
            width,
            height,
            portrait: values.iter().any(|value| token_string(value) == "portrait"),
            source_range: Some(span.range.clone()),
        })
    }

    /// Decode the first board title block using the same close-to-format
    /// record that the schematic reader will consume.
    pub fn title_block(&self) -> Result<Option<KiCadTitleBlock>, Error> {
        self.first_top_level("title_block")
            .map(|span| title_block_from_span(self.source, span, self.limits))
            .transpose()
    }

    /// Exact authored nominal board thickness, without the effective metadata default.
    pub fn declared_board_thickness(&self) -> Result<Option<f64>, Error> {
        let Some(general) = self.first_top_level("general") else {
            return Ok(None);
        };
        let children = direct_children(
            self.source,
            general,
            self.limits.max_object_children,
            self.limits,
        )?;
        let Some(declaration) = child(&children, "thickness") else {
            return Ok(None);
        };
        let [value] = exact_finite_values(
            self.source,
            declaration,
            self.limits,
            "thickness requires exactly one finite numeric value",
        )?;
        Ok(Some(value))
    }

    pub fn metadata(&self) -> Result<PcbBoardMetadata, Error> {
        let general = self.first_top_level("general");
        let setup = self.first_top_level("setup");
        Ok(PcbBoardMetadata {
            version: self.top_level_i64("version")?.unwrap_or(DEFAULT_VERSION),
            generator: self
                .top_level_string("generator")?
                .unwrap_or_else(|| DEFAULT_GENERATOR.to_owned()),
            generator_version: self
                .top_level_string("generator_version")?
                .unwrap_or_else(|| DEFAULT_GENERATOR_VERSION.to_owned()),
            paper: self.paper()?.size,
            thickness: nested_f64(self.source, general, "thickness", self.limits)?
                .unwrap_or(DEFAULT_THICKNESS),
            legacy_teardrops: nested_bool(self.source, general, "legacy_teardrops", self.limits)?,
            embedded_fonts: self
                .top_level_string("embedded_fonts")?
                .is_some_and(|value| value == "yes"),
            pad_to_mask_clearance: nested_f64(
                self.source,
                setup,
                "pad_to_mask_clearance",
                self.limits,
            )?
            .unwrap_or(0.0),
            pad_to_paste_clearance: nested_f64(
                self.source,
                setup,
                "pad_to_paste_clearance",
                self.limits,
            )?
            .unwrap_or(0.0),
            pad_to_paste_clearance_ratio: nested_f64(
                self.source,
                setup,
                "pad_to_paste_clearance_ratio",
                self.limits,
            )?
            .unwrap_or(0.0),
        })
    }

    pub fn variants(&self) -> impl Iterator<Item = Result<PcbBoardVariant, Error>> + '_ {
        self.variants
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::Variants))
            .map(|span| board_variant_from_span(self.source, span, self.limits))
    }

    /// Iterate KiCad 11 board-level `(net_chain ...)` entries in source order.
    pub fn net_chains(&self) -> impl Iterator<Item = Result<PcbNetChain, Error>> + '_ {
        self.net_chains
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::NetChains))
            .map(|span| net_chain_from_span(self.source, span, &self.net_resolver, self.limits))
    }

    pub fn images(&self) -> impl Iterator<Item = Result<PcbImage, Error>> + '_ {
        self.images
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::Images))
            .map(|span| image_from_span(self.source, span, self.limits))
    }

    /// Join one image payload only after enforcing its retained-byte ceiling.
    pub(crate) fn image_data(&self, image: &PcbImage, maximum: usize) -> Result<String, Error> {
        let span = self
            .images
            .iter()
            .find(|span| span.range == image.source_range)
            .ok_or_else(|| {
                Error::at(
                    ErrorPhase::Tree,
                    ErrorKind::InvalidBuildValue,
                    "PCB image does not belong to this view",
                    Position::START,
                )
            })?;
        let children = direct_children(
            self.source,
            span,
            self.limits.max_object_children,
            self.limits,
        )?;
        let Some(data) = child(&children, "data") else {
            return Ok(String::new());
        };
        let values = bounded_scalar_values(self.source, data, self.limits.max_image_data_parts)?;
        let mut output = String::new();
        for token in values {
            let remaining = maximum
                .checked_sub(output.len())
                .ok_or_else(image_limit_error)?;
            let part = if token.kind == TokenKind::QuotedString {
                decode_quoted_with_limit(token.lexeme, remaining).ok_or_else(image_limit_error)?
            } else {
                if token.lexeme.len() > remaining {
                    return Err(image_limit_error());
                }
                token.lexeme.to_owned()
            };
            output.push_str(&part);
        }
        Ok(output)
    }

    pub fn barcodes(&self) -> impl Iterator<Item = Result<PcbBarcode, Error>> + '_ {
        self.barcodes
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::Barcodes))
            .map(|span| barcode_from_span(self.source, span, self.limits))
    }

    /// Iterate board tables (user `(table ...)`, KiCad 11 `(stackup_table ...)`, and `(drill_chart ...)`).
    pub fn tables(&self) -> impl Iterator<Item = Result<PcbTable, Error>> + '_ {
        self.tables
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::Tables))
            .map(|table| table_from_span(self.source, table, self.limits))
    }

    /// Iterate table cells across all board tables in source order.
    pub fn table_cells(&self) -> impl Iterator<Item = Result<PcbTableCell, Error>> + '_ {
        self.table_cells
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::Tables))
            .map(|indexed| table_cell_from_span(self.source, indexed, self.limits))
    }

    /// Iterate KiCad 11 `(stackup_table ...)` entries in source order.
    pub fn stackup_tables(&self) -> impl Iterator<Item = Result<PcbTable, Error>> + '_ {
        self.tables()
            .filter(|res| !matches!(res, Ok(t) if t.kind != PcbTableKind::StackupTable))
    }

    /// Iterate KiCad 11 `(drill_chart ...)` entries in source order.
    pub fn drill_charts(&self) -> impl Iterator<Item = Result<PcbTable, Error>> + '_ {
        self.tables()
            .filter(|res| !matches!(res, Ok(t) if t.kind != PcbTableKind::DrillChart))
    }

    /// Iterate KiCad 11 `(drill_map ...)` entries in source order.
    pub fn drill_maps(&self) -> impl Iterator<Item = Result<PcbDrillMap, Error>> + '_ {
        self.drill_maps
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::DrillMaps))
            .map(|span| drill_map_from_span(self.source, span, self.limits))
    }

    /// Iterate board-level KiCad 11 `(constraint ...)` entries in source order.
    pub fn constraints(&self) -> impl Iterator<Item = Result<PcbConstraint, Error>> + '_ {
        self.constraints
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::Constraints))
            .map(|span| constraint_from_span(self.source, span, self.limits))
    }

    /// Iterate footprint-owned KiCad 11 `(constraint ...)` entries in board and child source order.
    pub fn footprint_constraints(
        &self,
    ) -> impl Iterator<Item = Result<PcbFootprintConstraint, Error>> + '_ {
        self.footprint_constraints
            .iter()
            .filter(move |_| self.selection.contains(PcbFamily::FootprintConstraints))
            .map(|indexed| {
                constraint_from_span(self.source, &indexed.span, self.limits).map(|constraint| {
                    PcbFootprintConstraint {
                        footprint_index: indexed.parent_index,
                        constraint,
                    }
                })
            })
    }

    /// Replace the existing layer of one uniquely identified top-level form.
    pub fn set_top_level_layer_by_id(
        &self,
        identifier: &str,
        layer: &str,
    ) -> Result<PcbEdit, Error> {
        if self.source.len() > self.limits.max_output_bytes {
            return Err(output_limit_error());
        }
        if identifier.is_empty() {
            return Err(source_error(
                "PCB object identifier cannot be empty",
                self.root.start,
            ));
        }
        let matches = self
            .top_level
            .iter()
            .map(|span| Ok((span, top_level_identifier(self.source, span, self.limits)?)))
            .filter_map(|result| match result {
                Ok((span, Some(found))) if found == identifier => Some(Ok(span)),
                Ok(_) => None,
                Err(error) => Some(Err(error)),
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let [target] = matches.as_slice() else {
            return Err(source_error(
                if matches.is_empty() {
                    "PCB object identifier was not found"
                } else {
                    "PCB object identifier is ambiguous"
                },
                self.root.start,
            ));
        };
        let children = direct_children(
            self.source,
            target,
            self.limits.max_object_children,
            self.limits,
        )?;
        let layers: Vec<_> = children
            .iter()
            .filter(|child| child.head.as_deref() == Some("layer"))
            .collect();
        let [layer_span] = layers.as_slice() else {
            return Err(source_error(
                if layers.is_empty() {
                    "PCB object has no layer field"
                } else {
                    "PCB object layer field is ambiguous"
                },
                target.start,
            ));
        };
        let tokens = scalar_values(self.source, layer_span)?;
        let token = tokens
            .first()
            .ok_or_else(|| source_error("PCB object layer has no value", layer_span.end))?;
        if token_string(token) == layer {
            return Ok(PcbEdit {
                source: self.source.to_owned(),
                changed: false,
            });
        }
        let replacement = build_with_limit(
            &Sexp::Quoted(layer.to_owned()),
            self.limits.max_output_bytes,
        )?;
        Ok(PcbEdit {
            source: apply_patches_with_limit(
                self.source,
                &[Patch::new(
                    layer_span.range.start + token.position.offset,
                    layer_span.range.start + token.position.offset + token.lexeme.len(),
                    replacement,
                )],
                self.limits.max_output_bytes,
            )?,
            changed: true,
        })
    }

    pub(super) fn first_top_level(&self, head: &str) -> Option<&FormSpan> {
        self.top_level
            .iter()
            .find(|span| span.head.as_deref() == Some(head))
    }

    fn top_level_string(&self, head: &str) -> Result<Option<String>, Error> {
        self.first_top_level(head)
            .map(|span| first_string(self.source, span))
            .transpose()
            .map(Option::flatten)
    }

    fn top_level_i64(&self, head: &str) -> Result<Option<i64>, Error> {
        let Some(span) = self.first_top_level(head) else {
            return Ok(None);
        };
        let values = scalar_values(self.source, span)?;
        values
            .first()
            .map(|token| parse_i64(token, span))
            .transpose()
    }
}

fn title_block_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<KiCadTitleBlock, Error> {
    let children = direct_children(source, span, limits.max_title_block_children, limits)?;
    let mut comments = BTreeMap::new();
    for comment in children
        .iter()
        .filter(|child| child.head.as_deref() == Some("comment"))
    {
        let values = bounded_scalar_values(source, comment, 2)?;
        if values.len() < 2 {
            continue;
        }
        let number = parse_i64(&values[0], comment)?;
        if !comments.contains_key(&number) && comments.len() >= limits.max_title_block_comments {
            return Err(limit_error());
        }
        comments.insert(number, token_string(&values[1]));
    }
    Ok(KiCadTitleBlock {
        title: optional_child_string(source, &children, "title")?.unwrap_or_default(),
        date: optional_child_string(source, &children, "date")?.unwrap_or_default(),
        revision: optional_child_string(source, &children, "rev")?.unwrap_or_default(),
        company: optional_child_string(source, &children, "company")?.unwrap_or_default(),
        comments,
        source_range: span.range.clone(),
    })
}

pub(super) fn index_variants(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
    index: &mut PcbIndex,
) -> Result<(), Error> {
    let children = direct_children(source, span, limits.max_variants, limits)?;
    for child in children
        .into_iter()
        .filter(|child| child.head.as_deref() == Some("variant"))
    {
        bounded_push(&mut index.variants, child, limits.max_variants)?;
    }
    index.counts.variants = index.variants.len();
    Ok(())
}

pub(super) fn index_net_chains(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
    index: &mut PcbIndex,
) -> Result<(), Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    for child in children
        .into_iter()
        .filter(|child| child.head.as_deref() == Some("net_chain"))
    {
        bounded_push(&mut index.net_chains, child, limits.max_object_children)?;
    }
    index.counts.net_chains = index.net_chains.len();
    Ok(())
}

pub(super) fn index_table(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
    index: &mut PcbIndex,
) -> Result<(), Error> {
    if index.tables.len() >= limits.max_tables {
        return Err(limit_error());
    }
    let table_index = index.tables.len();
    let cell_start = index.table_cells.len();
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let Some(cells) = child(&children, "cells") else {
        bounded_push(
            &mut index.tables,
            IndexedTable {
                span: span.clone(),
                cell_range: cell_start..cell_start,
            },
            limits.max_tables,
        )?;
        index.counts.tables += 1;
        return Ok(());
    };
    for cell in direct_children(source, cells, limits.max_table_cells, limits)?
        .into_iter()
        .filter(|cell| cell.head.as_deref() == Some("table_cell"))
    {
        bounded_push(
            &mut index.table_cells,
            IndexedNestedForm {
                parent_index: table_index,
                span: cell,
            },
            limits.max_table_cells,
        )?;
    }
    let cell_end = index.table_cells.len();
    bounded_push(
        &mut index.tables,
        IndexedTable {
            span: span.clone(),
            cell_range: cell_start..cell_end,
        },
        limits.max_tables,
    )?;
    index.counts.tables += 1;
    index.counts.table_cells = index.table_cells.len();
    Ok(())
}

fn board_variant_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbBoardVariant, Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    Ok(PcbBoardVariant {
        name: optional_child_string(source, &children, "name")?.unwrap_or_default(),
        description: optional_child_string(source, &children, "description")?
            .filter(|value| !value.is_empty()),
        source_range: span.range.clone(),
    })
}

fn net_chain_from_span(
    source: &str,
    span: &FormSpan,
    net_resolver: &NetResolver,
    limits: PcbLimits,
) -> Result<PcbNetChain, Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let name = optional_child_string(source, &children, "name")?.unwrap_or_default();
    let mut members = Vec::new();
    let mut terminal_pads = Vec::new();
    for item in &children {
        match item.head.as_deref() {
            Some("members") => {
                for entry in direct_children(source, item, limits.max_members, limits)? {
                    collect_net_chain_member(source, &entry, net_resolver, limits, &mut members)?;
                }
            }
            Some("terminal_pad") => {
                if let Some(uuid) = first_string(source, item)? {
                    terminal_pads.push(uuid);
                }
            }
            _ => {}
        }
    }
    Ok(PcbNetChain {
        name,
        members,
        terminal_pads,
        source_range: span.range.clone(),
    })
}

fn collect_net_chain_member(
    source: &str,
    entry: &FormSpan,
    net_resolver: &NetResolver,
    limits: PcbLimits,
    members: &mut Vec<String>,
) -> Result<(), Error> {
    match entry.head.as_deref() {
        Some("net") => {
            if let Some(name) = decode_net_chain_net_ref(source, entry, net_resolver)? {
                members.push(name);
            }
        }
        Some("member") => {
            for sub in direct_children(source, entry, limits.max_object_children, limits)? {
                if sub.head.as_deref() == Some("net")
                    && let Some(name) = decode_net_chain_net_ref(source, &sub, net_resolver)?
                {
                    members.push(name);
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn decode_net_chain_net_ref(
    source: &str,
    span: &FormSpan,
    net_resolver: &NetResolver,
) -> Result<Option<String>, Error> {
    let values = bounded_scalar_values(source, span, 2)?;
    let Some(first) = values.first() else {
        return Ok(None);
    };
    if first.kind == TokenKind::Integer {
        let ordinal = parse_i64(first, span)?;
        if let Some(second) = values.get(1) {
            return Ok(Some(token_string(second)));
        }
        let resolved = net_resolver.resolve(PcbNetRef {
            ordinal: Some(ordinal),
            name: None,
        });
        return Ok(Some(resolved.name.unwrap_or_else(|| ordinal.to_string())));
    }
    Ok(Some(token_string(first)))
}

fn image_from_span(source: &str, span: &FormSpan, limits: PcbLimits) -> Result<PcbImage, Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let at = optional_point(source, &children, "at")?.unwrap_or(PcbPoint { x: 0.0, y: 0.0 });
    Ok(PcbImage {
        at,
        scale: optional_child_f64(source, &children, "scale")?.unwrap_or(1.0),
        rotate: optional_child_f64(source, &children, "rotate")?.unwrap_or(0.0),
        opacity: optional_child_f64(source, &children, "opacity")?.unwrap_or(1.0),
        layer: optional_child_string(source, &children, "layer")?
            .unwrap_or_else(|| "F.SilkS".to_owned()),
        locked: nested_bool(source, Some(span), "locked", limits)?,
        encoded_data_bytes: joined_data_bytes(source, &children, limits)?,
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

fn barcode_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbBarcode, Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let at_values = child_values(source, &children, "at")?;
    let size = pair_or(source, &children, "size", [0.0, 0.0])?;
    let margins = pair_or(source, &children, "margins", [0.0, 0.0])?;
    Ok(PcbBarcode {
        at: PcbPoint {
            x: numeric_at(&at_values, 0, 0.0, span)?,
            y: numeric_at(&at_values, 1, 0.0, span)?,
        },
        angle: numeric_at(&at_values, 2, 0.0, span)?,
        layer: optional_child_string(source, &children, "layer")?
            .unwrap_or_else(|| "F.SilkS".to_owned()),
        width: size[0],
        height: size[1],
        text: optional_child_string(source, &children, "text")?.unwrap_or_default(),
        text_height: optional_child_f64(source, &children, "text_height")?.unwrap_or(1.0),
        kind: optional_child_string(source, &children, "type")?
            .unwrap_or_else(|| "code39".to_owned()),
        ecc_level: optional_child_string(source, &children, "ecc_level")?
            .filter(|value| !value.is_empty()),
        locked: nested_bool(source, Some(span), "locked", limits)?,
        show_text: !nested_bool(source, Some(span), "hide", limits)?,
        knockout: nested_bool(source, Some(span), "knockout", limits)?,
        margins: PcbPoint {
            x: margins[0],
            y: margins[1],
        },
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

fn table_from_span(
    source: &str,
    indexed: &IndexedTable,
    limits: PcbLimits,
) -> Result<PcbTable, Error> {
    let span = &indexed.span;
    let kind = match span.head.as_deref() {
        Some("stackup_table") => PcbTableKind::StackupTable,
        Some("drill_chart") => PcbTableKind::DrillChart,
        _ => PcbTableKind::Table,
    };
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let border = child(&children, "border");
    let separators = child(&children, "separators");
    let locked = nested_bool(source, Some(span), "locked", limits)?;
    let generated = if kind != PcbTableKind::Table {
        Some(generated_table_meta_from_children(
            source, &children, limits,
        )?)
    } else {
        None
    };
    let drill_chart = if kind == PcbTableKind::DrillChart {
        Some(drill_chart_meta_from_children(source, &children, limits)?)
    } else {
        None
    };
    Ok(PcbTable {
        kind,
        locked,
        column_count: optional_child_i64(source, &children, "column_count")?.unwrap_or(1),
        layer: optional_child_string(source, &children, "layer")?
            .unwrap_or_else(|| "F.Cu".to_owned()),
        border_external: nested_named_bool(source, border, "external", true, limits)?,
        border_header: nested_named_bool(source, border, "header", false, limits)?,
        separator_rows: nested_named_bool(source, separators, "rows", true, limits)?,
        separator_columns: nested_named_bool(source, separators, "cols", true, limits)?,
        column_widths: numeric_list(source, &children, "column_widths", limits)?,
        row_heights: numeric_list(source, &children, "row_heights", limits)?,
        cell_count: indexed.cell_range.len(),
        uuid: optional_uuid(source, &children)?,
        generated,
        drill_chart,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

fn generated_table_meta_from_children(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<PcbGeneratedTableMeta, Error> {
    let units = optional_child_string(source, children, "units")?;
    let precision = optional_child_i64(source, children, "precision")?;
    let mut columns = Vec::new();
    for col_span in children
        .iter()
        .filter(|c| c.head.as_deref() == Some("column"))
    {
        let c_children = direct_children(source, col_span, limits.max_object_children, limits)?;
        columns.push(PcbGeneratedTableColumn {
            id: optional_child_string(source, &c_children, "id")?.unwrap_or_default(),
            name: optional_child_string(source, &c_children, "name")?,
            justify: optional_child_string(source, &c_children, "justify")?,
            width: optional_child_f64(source, &c_children, "width")?,
            hide: nested_bool(source, Some(col_span), "hide", limits)?,
        });
    }
    let mut row_keys = Vec::new();
    if let Some(rk_span) = child(children, "row_keys") {
        for key_span in direct_children(source, rk_span, limits.max_object_children, limits)?
            .into_iter()
            .filter(|c| c.head.as_deref() == Some("key"))
        {
            let vals = scalar_values(source, &key_span)?;
            if vals.len() >= 2
                && let Ok(row) = token_string(&vals[0]).parse::<i64>()
            {
                row_keys.push((row, token_string(&vals[1])));
            }
        }
    }
    Ok(PcbGeneratedTableMeta {
        units,
        precision,
        columns,
        row_keys,
    })
}

fn drill_chart_meta_from_children(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<PcbDrillChartMeta, Error> {
    let filter = if let Some(f_span) = child(children, "filter") {
        Some(PcbDrillChartFilter {
            plated: nested_named_bool(source, Some(f_span), "plated", true, limits)?,
            npth: nested_named_bool(source, Some(f_span), "npth", true, limits)?,
            vias: nested_named_bool(source, Some(f_span), "vias", true, limits)?,
            slots: nested_named_bool(source, Some(f_span), "slots", true, limits)?,
            backdrill: nested_named_bool(source, Some(f_span), "backdrill", true, limits)?,
            castellated: nested_named_bool(source, Some(f_span), "castellated", true, limits)?,
        })
    } else {
        None
    };
    let totals = child(children, "totals")
        .map(|t| {
            Ok::<_, Error>(
                scalar_values(source, t)?
                    .first()
                    .map(token_string)
                    .is_none_or(|v| v != "no" && v != "false"),
            )
        })
        .transpose()?;
    let mut symbol_column = None;
    let mut row_shapes = Vec::new();
    if let Some(rs_span) = child(children, "row_shapes") {
        let rs_children = direct_children(source, rs_span, limits.max_object_children, limits)?;
        symbol_column = optional_child_i64(source, &rs_children, "column")?;
        for shape_span in rs_children
            .iter()
            .filter(|c| c.head.as_deref() == Some("shape"))
        {
            let vals = scalar_values(source, shape_span)?;
            if vals.len() >= 2
                && let (Ok(row), Ok(idx)) = (
                    token_string(&vals[0]).parse::<i64>(),
                    token_string(&vals[1]).parse::<i64>(),
                )
            {
                row_shapes.push((row, idx));
            }
        }
    }
    Ok(PcbDrillChartMeta {
        filter,
        totals,
        symbol_column,
        row_shapes,
    })
}

fn drill_map_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbDrillMap, Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let offset =
        optional_point(source, &children, "offset")?.unwrap_or(PcbPoint { x: 0.0, y: 0.0 });
    let mut span_all = true;
    let mut span_start = None;
    let mut span_end = None;
    let mut span_backdrill = false;
    let mut span_npth = false;
    if let Some(span_form) = child(&children, "span") {
        let tokens: Vec<String> = scalar_values(source, span_form)?
            .iter()
            .map(token_string)
            .collect();
        if tokens.as_slice() != ["all"] && !tokens.is_empty() {
            span_all = false;
            let mut layers = Vec::new();
            for tok in &tokens {
                match tok.as_str() {
                    "backdrill" => span_backdrill = true,
                    "npth" => span_npth = true,
                    other => layers.push(other.to_owned()),
                }
            }
            span_start = layers.first().cloned();
            span_end = layers.get(1).cloned();
        }
    }
    Ok(PcbDrillMap {
        uuid: optional_uuid(source, &children)?,
        locked: nested_bool(source, Some(span), "locked", limits)?,
        layer: optional_child_string(source, &children, "layer")?
            .unwrap_or_else(|| "F.Fab".to_owned()),
        offset,
        size: optional_child_f64(source, &children, "size")?.unwrap_or(1.5),
        span_all,
        span_start,
        span_end,
        span_backdrill,
        span_npth,
        outline_slots: nested_named_bool(source, Some(span), "outline_slots", true, limits)?,
        guide_cross: nested_named_bool(source, Some(span), "guide_cross", false, limits)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

pub(crate) fn constraint_from_span(
    source: &str,
    span: &FormSpan,
    limits: PcbLimits,
) -> Result<PcbConstraint, Error> {
    let children = direct_children(source, span, limits.max_object_children, limits)?;
    let constraint_type =
        optional_child_string(source, &children, "type")?.unwrap_or_else(|| "undefined".to_owned());
    let uuid = optional_uuid(source, &children)?;
    let mut members = Vec::new();
    for members_span in children
        .iter()
        .filter(|child| child.head.as_deref() == Some("members"))
    {
        for member_span in
            direct_children(source, members_span, limits.max_object_children, limits)?
        {
            if member_span.head.as_deref() != Some("member") {
                continue;
            }
            let values = scalar_values(source, &member_span)?;
            let item_uuid = values.first().map(token_string).unwrap_or_default();
            let anchor = values
                .get(1)
                .map(token_string)
                .unwrap_or_else(|| "whole".to_owned());
            let index = values
                .get(2)
                .and_then(|tok| token_string(tok).parse::<i64>().ok());
            members.push(PcbConstraintMember {
                item_uuid,
                anchor,
                index,
            });
        }
    }
    let value = optional_child_f64(source, &children, "value")?;
    let driving = match child(&children, "driving") {
        None => true,
        Some(field) => {
            let values = scalar_values(source, field)?;
            match values.first() {
                None => true,
                Some(tok) => matches!(
                    token_string(tok).to_ascii_lowercase().as_str(),
                    "yes" | "true" | "1"
                ),
            }
        }
    };
    Ok(PcbConstraint {
        constraint_type,
        uuid,
        members,
        value,
        driving,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: span.range.clone(),
    })
}

fn table_cell_from_span(
    source: &str,
    indexed: &IndexedNestedForm,
    limits: PcbLimits,
) -> Result<PcbTableCell, Error> {
    let header = scalar_values(source, &indexed.span)?;
    let children = direct_children(source, &indexed.span, limits.max_object_children, limits)?;
    let margins = numeric_array(source, &children, "margins", [0.0; 4])?;
    let span_values = integer_pair(source, &children, "span", [1, 1])?;
    Ok(PcbTableCell {
        table_index: indexed.parent_index,
        text: header.first().map(token_string).unwrap_or_default(),
        start: optional_point(source, &children, "start")?.unwrap_or(PcbPoint { x: 0.0, y: 0.0 }),
        end: optional_point(source, &children, "end")?.unwrap_or(PcbPoint { x: 0.0, y: 0.0 }),
        margins,
        column_span: span_values[0],
        row_span: span_values[1],
        angle: optional_child_f64(source, &children, "angle")?.unwrap_or(0.0),
        layer: optional_child_string(source, &children, "layer")?
            .unwrap_or_else(|| "F.Cu".to_owned()),
        locked: nested_bool(source, Some(&indexed.span), "locked", limits)?,
        knockout: nested_bool(source, Some(&indexed.span), "knockout", limits)?,
        uuid: optional_uuid(source, &children)?,
        custom_properties: custom_properties_from_children(source, &children)?,
        source_range: indexed.span.range.clone(),
    })
}

fn nested_f64(
    source: &str,
    parent: Option<&FormSpan>,
    head: &str,
    limits: PcbLimits,
) -> Result<Option<f64>, Error> {
    let Some(parent) = parent else {
        return Ok(None);
    };
    let children = direct_children(source, parent, limits.max_object_children, limits)?;
    optional_child_f64(source, &children, head)
}

fn nested_bool(
    source: &str,
    parent: Option<&FormSpan>,
    head: &str,
    limits: PcbLimits,
) -> Result<bool, Error> {
    nested_named_bool(source, parent, head, false, limits)
}

fn nested_named_bool(
    source: &str,
    parent: Option<&FormSpan>,
    head: &str,
    default: bool,
    limits: PcbLimits,
) -> Result<bool, Error> {
    let Some(parent) = parent else {
        return Ok(default);
    };
    let children = direct_children(source, parent, limits.max_object_children, limits)?;
    let Some(field) = child(&children, head) else {
        return Ok(false);
    };
    let values = scalar_values(source, field)?;
    Ok(values
        .first()
        .is_some_and(|value| matches!(token_string(value).as_str(), "yes" | "true" | "1")))
}

fn optional_point(
    source: &str,
    children: &[FormSpan],
    head: &str,
) -> Result<Option<PcbPoint>, Error> {
    let Some(span) = child(children, head) else {
        return Ok(None);
    };
    let values = scalar_values(source, span)?;
    Ok(Some(PcbPoint {
        x: numeric_at(&values, 0, 0.0, span)?,
        y: numeric_at(&values, 1, 0.0, span)?,
    }))
}

fn child_values<'a>(
    source: &'a str,
    children: &[FormSpan],
    head: &str,
) -> Result<Vec<Token<'a>>, Error> {
    child(children, head)
        .map(|span| scalar_values(source, span))
        .transpose()
        .map(Option::unwrap_or_default)
}

fn numeric_at(
    values: &[Token<'_>],
    index: usize,
    default: f64,
    span: &FormSpan,
) -> Result<f64, Error> {
    optional_f64(values.get(index), span).map(|value| value.unwrap_or(default))
}

fn pair_or(
    source: &str,
    children: &[FormSpan],
    head: &str,
    default: [f64; 2],
) -> Result<[f64; 2], Error> {
    let Some(span) = child(children, head) else {
        return Ok(default);
    };
    let values = scalar_values(source, span)?;
    Ok([
        numeric_at(&values, 0, default[0], span)?,
        numeric_at(&values, 1, default[1], span)?,
    ])
}

fn numeric_array<const N: usize>(
    source: &str,
    children: &[FormSpan],
    head: &str,
    default: [f64; N],
) -> Result<[f64; N], Error> {
    let Some(span) = child(children, head) else {
        return Ok(default);
    };
    let values = scalar_values(source, span)?;
    let mut result = default;
    for (index, output) in result.iter_mut().enumerate() {
        *output = numeric_at(&values, index, *output, span)?;
    }
    Ok(result)
}

fn integer_pair(
    source: &str,
    children: &[FormSpan],
    head: &str,
    default: [i64; 2],
) -> Result<[i64; 2], Error> {
    let Some(span) = child(children, head) else {
        return Ok(default);
    };
    let values = scalar_values(source, span)?;
    Ok([
        values
            .first()
            .map(|value| parse_i64(value, span))
            .transpose()?
            .unwrap_or(default[0]),
        values
            .get(1)
            .map(|value| parse_i64(value, span))
            .transpose()?
            .unwrap_or(default[1]),
    ])
}

fn numeric_list(
    source: &str,
    children: &[FormSpan],
    head: &str,
    limits: PcbLimits,
) -> Result<Vec<f64>, Error> {
    let Some(span) = child(children, head) else {
        return Ok(Vec::new());
    };
    let values = bounded_scalar_values(source, span, limits.max_table_values)?;
    values.iter().map(|value| parse_f64(value, span)).collect()
}

fn joined_data_bytes(
    source: &str,
    children: &[FormSpan],
    limits: PcbLimits,
) -> Result<usize, Error> {
    let Some(data) = child(children, "data") else {
        return Ok(0);
    };
    let values = bounded_scalar_values(source, data, limits.max_image_data_parts)?;
    values.iter().try_fold(0_usize, |total, token| {
        let length = if token.kind == TokenKind::QuotedString {
            token.lexeme.len().saturating_sub(2)
        } else {
            token.lexeme.len()
        };
        total.checked_add(length).ok_or_else(image_limit_error)
    })
}

fn image_limit_error() -> Error {
    Error::at(
        ErrorPhase::Tree,
        ErrorKind::ResourceLimit,
        "PCB image data exceeds configured limits",
        Position::START,
    )
}
