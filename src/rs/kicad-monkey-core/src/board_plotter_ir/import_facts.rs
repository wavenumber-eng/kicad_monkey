//! Consumed import facts from a current view, without a complete drawing document.
use super::layer_policy::BoardLayerFlashResolver;
use super::{
    BoardFootprintRecord, BoardGraphicRecord, BoardPlotLimits, BoardPlotRecord, BoardTextRecord,
    BoardTextVariables, BudgetTracker, ensure_javascript_safe_integer, footprint, graphic_records,
    input_point_limit_error, input_polygon_limit_error, limit_error, text,
};
use crate::pcb::{PcbFamily, PcbGraphicKind, PcbView};
use crate::plotter_ir::{FootprintPadParseLimits, footprint_pad_operations_from_range};
use crate::sexpr::{Error, ErrorKind};
use std::ops::Range;

/// An affected authored pad's actual plot-block admission, without its drawing.
/// `None` is missing, not an inferred empty copper set. The separate suppression
/// observation lets a consumer retain its existing qualified NPTH exception.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardPadFlashFact {
    /// Actual embedded-footprint occurrence index in the supplied source view.
    pub footprint_index: usize,
    /// Original authored pad UUID; never a canonical model reference.
    pub uuid: Option<String>,
    /// Exact authored pad form in the same source buffer.
    pub source_range: Range<usize>,
    /// Copper layers of an admitted pad block; an emitted non-copper block is `Some([])`.
    pub block_layers: Option<Vec<String>>,
    /// pcbnew plots no copper for this NPTH pad: its hole covers it
    /// (`PcbPad::npth_hole_covers_copper`).
    pub suppressed_npth_flash: bool,
}

/// An affected via's resolved aperture layers; empty is an actual drill-only result.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardViaFlashFact {
    /// Authored via UUID, independent of downstream canonical identities.
    pub uuid: Option<String>,
    /// Exact authored via form in the supplied source buffer.
    pub source_range: Range<usize>,
    /// Resolved copper aperture layers, never the physical drill span.
    pub layers: Vec<String>,
}

/// Source-bound import observations. This is a Rust operation result, not a
/// plot document or saved carrier. Ordinary plots keep their complete output.
pub struct BoardImportFacts<'source> {
    source: &'source str,
    pads: Vec<BoardPadFlashFact>,
    vias: Vec<BoardViaFlashFact>,
    footprint_text: Vec<BoardFootprintRecord>,
    board_text: Vec<BoardTextRecord>,
    patterned_graphics: Vec<BoardGraphicRecord>,
    primary_errors: Vec<Error>,
}

impl std::fmt::Debug for BoardImportFacts<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BoardImportFacts")
            .field("source_bytes", &self.source.len())
            .field("pads", &self.pads.len())
            .field("vias", &self.vias.len())
            .field("footprint_text", &self.footprint_text.len())
            .field("board_text", &self.board_text.len())
            .field("patterned_graphics", &self.patterned_graphics.len())
            .field("primary_errors", &self.primary_errors.len())
            .finish()
    }
}

impl<'source> BoardImportFacts<'source> {
    /// The actual borrowed source of the supplied view, allowing exact caller correspondence.
    pub fn source(&self) -> &'source str {
        self.source
    }
    /// Affected pad admissions, including absent-block evidence.
    pub fn pad_flashes(&self) -> &[BoardPadFlashFact] {
        &self.pads
    }
    /// Affected via aperture memberships, including known empty sets.
    pub fn via_flashes(&self) -> &[BoardViaFlashFact] {
        &self.vias
    }
    /// Existing footprint metadata and only its resolved text operations.
    pub fn footprint_text(&self) -> &[BoardFootprintRecord] {
        &self.footprint_text
    }
    /// Existing board text normalization and authored cache geometry.
    pub fn board_text(&self) -> &[BoardTextRecord] {
        &self.board_text
    }
    /// Existing Source expansion of patterned board lines and arcs only.
    pub fn patterned_graphics(&self) -> &[BoardGraphicRecord] {
        &self.patterned_graphics
    }
    /// Localized primary drawing capability failures; scalar acquisition remains strict.
    pub fn primary_errors(&self) -> &[Error] {
        &self.primary_errors
    }
}

/// Resolve exactly the facts consumed by canonical board import from an already
/// parsed, current Source view. No reparse, standalone wrapper or whole-board
/// plot is constructed. Existing bounds apply to input and retained fact work;
/// operation budgets do not charge omitted route/zone/table/dimension drawings.
/// Required syntax/selected-family errors and consumed text/flash errors remain
/// strict. Unconsumed families must be interpreted by their actual downstream
/// reader; this operation does not qualify their drawing capability.
pub fn board_import_facts_from_view<'source>(
    view: &PcbView<'source>,
    limits: BoardPlotLimits,
) -> Result<BoardImportFacts<'source>, Error> {
    for family in [
        PcbFamily::Layers,
        PcbFamily::Nets,
        PcbFamily::Properties,
        PcbFamily::Footprints,
        PcbFamily::FootprintProperties,
        PcbFamily::FootprintTexts,
        PcbFamily::Pads,
        PcbFamily::Segments,
        PcbFamily::Vias,
        PcbFamily::Arcs,
        PcbFamily::Graphics,
    ] {
        if !view.selection().contains(family) {
            return Err(Error::build(
                ErrorKind::UnexpectedToken,
                "Import facts require their selected source families",
            ));
        }
    }
    if view.source().len() > limits.max_source_bytes {
        return Err(limit_error());
    }
    let reader = view.with_reader_limits(super::limits::board_pcb_limits(limits));
    let view = &reader;
    check_input_limits(view, limits)?;
    let metadata = view.metadata()?;
    ensure_javascript_safe_integer(metadata.version)?;
    let mut budget = BudgetTracker::new(limits);
    let resolver = BoardLayerFlashResolver::from_view(view)?.with_checked_routes(view)?;
    let pads = pad_facts(view, &resolver, limits, &mut budget)?;
    let vias = via_facts(view, &resolver, &mut budget)?;
    let mut graphics = Vec::new();
    for (index, row) in view.graphics().enumerate() {
        if index >= limits.max_graphics {
            return Err(limit_error());
        }
        let row = row?;
        if row.kind == PcbGraphicKind::Text
            || matches!(row.kind, PcbGraphicKind::Line | PcbGraphicKind::Arc)
                && !matches!(row.stroke_kind.as_deref(), None | Some("solid" | "default"))
        {
            graphics.push(row);
        }
    }
    let variables = text::board_variables(view, &graphics, false, &BoardTextVariables::default())?;
    let board_text = text::text_records(
        view.source(),
        &graphics,
        &mut budget,
        &variables,
        None,
        limits,
    )?
    .into_iter()
    .filter_map(|record| {
        if let BoardPlotRecord::Text(text) = record {
            Some(text)
        } else {
            None
        }
    })
    .collect();
    let patterned = graphics
        .into_iter()
        .filter(|row| row.kind != PcbGraphicKind::Text)
        .collect::<Vec<_>>();
    let patterned_graphics = graphic_records(view.source(), &patterned, &mut budget, limits)?
        .into_iter()
        .filter_map(|record| {
            if let BoardPlotRecord::Graphic(graphic) = record {
                Some(graphic)
            } else {
                None
            }
        })
        .collect();
    let mut primary_errors = Vec::new();
    let footprint_text = footprint::import_text_records(
        footprint::FootprintAppendContext {
            source: view.source(),
            view,
            net_classes: &Default::default(),
            text_cache: None,
            board_mask_clearance: metadata.pad_to_mask_clearance,
            limits,
            layer_flash_resolver: &resolver,
        },
        &mut budget,
        &mut primary_errors,
    )?;
    Ok(BoardImportFacts {
        source: view.source(),
        pads,
        vias,
        footprint_text,
        board_text,
        patterned_graphics,
        primary_errors,
    })
}

fn check_input_limits(view: &PcbView<'_>, limits: BoardPlotLimits) -> Result<(), Error> {
    let counts = view.counts();
    if [
        counts.nets,
        counts.footprints,
        counts.footprint_properties,
        counts.footprint_texts,
        counts.pads,
        counts.segments,
        counts.vias,
        counts.arcs,
        counts.graphics,
    ]
    .iter()
    .any(|count| *count > limits.max_graphics)
        || view.top_level_forms().count() > limits.max_parse_nodes
    {
        return Err(limit_error());
    }
    let mut points = 0usize;
    let mut polygons = 0usize;
    for row in view.pads() {
        let pad = row?;
        points = pad
            .custom_primitives
            .iter()
            .try_fold(points, |count, primitive| {
                count.checked_add(primitive.points.len())
            })
            .filter(|count| *count <= limits.max_input_points)
            .ok_or_else(input_point_limit_error)?;
        polygons = polygons
            .checked_add(
                pad.custom_primitives
                    .iter()
                    .filter(|primitive| primitive.kind == "gr_poly")
                    .count(),
            )
            .filter(|count| *count <= limits.max_input_polygons)
            .ok_or_else(input_polygon_limit_error)?;
    }
    Ok(())
}

fn pad_facts(
    view: &PcbView<'_>,
    resolver: &BoardLayerFlashResolver,
    limits: BoardPlotLimits,
    budget: &mut BudgetTracker,
) -> Result<Vec<BoardPadFlashFact>, Error> {
    let footprints = view.footprints().collect::<Result<Vec<_>, _>>()?;
    let mut result = Vec::new();
    for (index, row) in view.pads().enumerate() {
        if index >= limits.max_graphics {
            return Err(limit_error());
        }
        let pad = row?;
        if pad.remove_unused_layers != Some(true) && pad.kind != "np_thru_hole" {
            continue;
        }
        let fp = footprints
            .get(pad.footprint_index)
            .ok_or_else(|| Error::build(ErrorKind::InvalidBuildValue, "Pad owner is absent"))?;
        let parsed = footprint_pad_operations_from_range(
            view.source(),
            pad.source_range.clone(),
            fp.solder_mask_margin
                .unwrap_or(view.metadata()?.pad_to_mask_clearance),
            -fp.angle.unwrap_or(0.),
            FootprintPadParseLimits {
                max_operations: limits.max_operations,
                max_points: limits.max_points,
                max_depth: limits.max_depth,
                max_nodes: limits.max_parse_nodes,
            },
        )?;
        let suppressed_npth_flash = pad.npth_hole_covers_copper();
        let block_layers = if parsed.flash.is_empty() {
            None
        } else {
            footprint::resolved_pad_block_layers(resolver, &pad, false).map(|(layers, _)| {
                layers
                    .into_iter()
                    .filter(|layer| layer.ends_with(".Cu"))
                    .collect()
            })
        };
        budget.ensure_capacity(1, 0)?;
        budget.charge_metadata(
            pad.uuid.as_ref().map_or(0, String::len)
                + block_layers.as_ref().map_or(0, |layers: &Vec<String>| {
                    layers.iter().map(String::len).sum()
                }),
        )?;
        budget.charge(1, 0)?;
        result.push(BoardPadFlashFact {
            footprint_index: pad.footprint_index,
            uuid: pad.uuid,
            source_range: pad.source_range,
            block_layers,
            suppressed_npth_flash,
        });
    }
    Ok(result)
}

fn via_facts(
    view: &PcbView<'_>,
    resolver: &BoardLayerFlashResolver,
    budget: &mut BudgetTracker,
) -> Result<Vec<BoardViaFlashFact>, Error> {
    let mut result = Vec::new();
    for row in view.vias() {
        let via = row?;
        if via.remove_unused_layers != Some(true)
            && via.start_end_only != Some(true)
            && via.keep_end_layers.is_none()
            && via.zone_layer_connections.is_none()
        {
            continue;
        }
        let layers: Vec<String> = resolver
            .via_flash_layers(&via)
            .into_iter()
            .filter(|layer| layer.ends_with(".Cu"))
            .collect();
        budget.ensure_capacity(1, 0)?;
        budget.charge_metadata(
            via.uuid.as_ref().map_or(0, String::len)
                + layers.iter().map(String::len).sum::<usize>(),
        )?;
        budget.charge(1, 0)?;
        result.push(BoardViaFlashFact {
            uuid: via.uuid,
            source_range: via.source_range,
            layers,
        });
    }
    Ok(result)
}
