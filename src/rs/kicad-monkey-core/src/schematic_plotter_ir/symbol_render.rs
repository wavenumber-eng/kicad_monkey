//! Bounded placed-symbol composition from embedded schematic library data.

use super::annotation_render::{apply_center_defaults, schematic_text, text_style};
use super::{
    PlotBudget, SchematicDrawingSettings, SchematicPlotContext, SchematicPlotOperation,
    SchematicPlotRecord, SchematicStyledThickSegment, SchematicSymbolInstanceRecord,
    SchematicSymbolOverplotRecord, SchematicSymbolPinAttrs, SchematicSymbolPinBlock,
    SchematicTextOperation, child, child_string, list, mm_to_nm, model_error, number_at,
    parse_span, scalar_at, text, value_at,
};
use crate::plotter_text_cache::{PlotterTextCacheSession, PlotterTextLayout};
use crate::plotter_types::{
    PlotterOperation, PlotterText, PlotterTextHAlign, PlotterTextVAlign, ThickSegment,
};
use crate::sexpr::{Error, Position, Sexp};
use crate::sexpr_projection::FormSpan;
use crate::symbol_pin::pin_operations;
use crate::symbol_plotter_ir::{convert_shape, split_filled_outline, subsymbol_identity};
use crate::symbol_text::{
    SymbolTextBudget, SymbolTextSettings, SymbolTextVariables, body_text_operation,
    placed_pin_text_operations,
};
use crate::{TextHorizontalAlignment, TextVerticalAlignment};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

const REFERENCE_COLOR: &str = "#006464FF";
const VALUE_COLOR: &str = "#006464FF";
const FIELDS_COLOR: &str = "#840084FF";
const DNP_COLOR: &str = "#DC090DD9";
const BACKGROUND_COLOR: &str = "#F5F4EFFF";
const DNP_WIDTH_NM: i64 = 457_200;
const JS_SAFE_MAX: i64 = 9_007_199_254_740_991;

#[derive(Clone)]
struct PlacedSymbol {
    lib_id: String,
    lib_name: String,
    at_x_nm: i64,
    at_y_nm: i64,
    angle: f64,
    mirror: Option<String>,
    unit: u32,
    convert: u32,
    in_bom: bool,
    on_board: bool,
    dnp: bool,
    exclude_from_sim: bool,
    in_pos_files: bool,
    uuid: String,
    properties: Vec<Sexp>,
    placed_pins: BTreeMap<String, PlacedPin>,
    /// Saved `(number, uuid)` pin entries in file order.
    saved_pins: Vec<(String, String)>,
    references: Vec<(String, String)>,
    effective_reference: Option<String>,
    effective_suffix: Option<String>,
}

#[derive(Clone)]
struct PlacedPin {
    alternate: Option<String>,
}

#[derive(Clone, Copy)]
struct Transform {
    offset_x: i64,
    offset_y: i64,
    rotation: f64,
    mirror_x: bool,
    mirror_y: bool,
}

struct PrimaryEntry {
    source_index: usize,
    symbol: PlacedSymbol,
    library_index: Option<usize>,
    dnp_markers: Vec<SchematicPlotOperation>,
    record: SchematicSymbolInstanceRecord,
    overlap_bbox: Option<Bbox>,
    unit_count: u32,
    pin_blocks: Vec<PinSourceBlock>,
    property_sources: Vec<PropertySource>,
}

struct PropertySource {
    operation_index: usize,
    name: String,
    whole_value: bool,
}

struct PinSourceBlock {
    start: usize,
    end: usize,
    number: String,
    source_pin_uuid: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) struct Bbox {
    pub(super) left: i64,
    pub(super) top: i64,
    pub(super) right: i64,
    pub(super) bottom: i64,
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the terminal symbol phase shares one bounded parse, font, and overlap session"
)]
pub(super) fn append_symbol_records(
    source: &str,
    library_span: Option<&FormSpan>,
    symbol_spans: &[FormSpan],
    context: &SchematicPlotContext,
    drawing: SchematicDrawingSettings,
    variables: &BTreeMap<String, String>,
    metrics: Option<&PlotterTextCacheSession<'_>>,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    let library = library_span
        .map(|span| parse_span(source, span))
        .transpose()?;
    let libraries = library.as_ref().map_or(Vec::new(), direct_symbols);
    let mut entries = Vec::with_capacity(symbol_spans.len());
    for (source_index, span) in symbol_spans.iter().enumerate() {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, span)?;
            let mut symbol = parse_placed_symbol(&form)?;
            apply_owned_symbol(&mut symbol, source_index, budget)?;
            let library_index = if let Some(capture) = &budget.owned {
                capture.input.symbols[source_index].library_index
            } else {
                resolve_library(&libraries, &symbol.lib_name, &symbol.lib_id)
            };
            let mut body_ops = Vec::new();
            let mut pin_ops = Vec::new();
            let mut pin_root_bboxes = Vec::new();
            let mut unit_count = 1u32;
            let mut pin_blocks = Vec::new();
            if let Some(index) = library_index {
                let header = libraries
                    .get(index)
                    .copied()
                    .ok_or_else(|| model_error("owned library index is absent"))?;
                let geometry = if let Some(capture) = &budget.owned {
                    let pin_index = capture.input.symbols[source_index]
                        .pin_library_index
                        .ok_or_else(|| model_error("owned pin library is absent"))?;
                    libraries
                        .get(pin_index)
                        .copied()
                        .ok_or_else(|| model_error("owned pin library index is absent"))?
                } else {
                    resolve_geometry(&libraries, index)
                };
                let subsymbols = direct_symbols(geometry);
                unit_count = subsymbols
                    .iter()
                    .map(|sub| subsymbol_identity(value_at(sub, 1).unwrap_or_default().as_str()).0)
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let pin_uuids = placed_pin_uuids(&symbol, &subsymbols);
                let selected = subsymbols
                    .into_iter()
                    .filter(|sub| {
                        let (unit, style) =
                            subsymbol_identity(value_at(sub, 1).unwrap_or_default().as_str());
                        selected_subsymbol(unit, style, symbol.unit, symbol.convert)
                    })
                    .collect::<Vec<_>>();
                let transform = placement_transform(&symbol);
                pin_root_bboxes = placed_pin_root_bboxes(&selected, transform)?;
                body_ops = body_operations(&selected, variables, transform)?;
                (pin_ops, pin_blocks) = placed_pin_operations(
                    &symbol, header, &selected, &pin_uuids, transform, drawing, budget, "",
                )?;
            }
            for block in &mut pin_blocks {
                block.start += body_ops.len();
                block.end += body_ops.len();
            }
            let dnp_markers = if symbol.dnp {
                dnp_marker_operations(&body_ops, &pin_ops, &pin_root_bboxes, metrics)?
            } else {
                Vec::new()
            };
            let estimated_operations = body_ops
                .len()
                .checked_add(pin_ops.len())
                .and_then(|value| value.checked_add(dnp_markers.len()))
                .unwrap_or_default();
            let mut operations = Vec::with_capacity(estimated_operations);
            operations.append(&mut body_ops);
            operations.append(&mut pin_ops);
            let property_sources = append_properties(
                &symbol,
                unit_count,
                context,
                drawing.default_line_width_nm,
                metrics,
                budget,
                &mut operations,
            )?;
            if symbol.dnp {
                dim_operations(&mut operations);
                operations.extend(dnp_markers.iter().cloned());
            }
            let reference = instance_reference(&symbol, &context.sheet_instance_path);
            let record = SchematicSymbolInstanceRecord {
                uuid: symbol.uuid.clone(),
                lib_id: symbol.lib_id.clone(),
                lib_name: symbol.lib_name.clone(),
                reference,
                at_x_nm: symbol.at_x_nm,
                at_y_nm: symbol.at_y_nm,
                at_angle_deg: symbol.angle,
                mirror: symbol.mirror.clone(),
                unit: symbol.unit,
                convert: symbol.convert,
                in_bom: symbol.in_bom,
                on_board: symbol.on_board,
                dnp: symbol.dnp,
                exclude_from_sim: symbol.exclude_from_sim,
                in_pos_files: symbol.in_pos_files,
                operations,
            };
            let overlap_bbox = symbol_overlap_bbox(&record.operations, metrics)?;
            entries.push(PrimaryEntry {
                source_index,
                symbol,
                library_index,
                dnp_markers,
                record,
                overlap_bbox,
                unit_count,
                pin_blocks,
                property_sources,
            });
            Ok(())
        })();
        budget.settle(mark, records, result, (source, span));
    }
    let overlapping = overlapping_indices(&entries);
    let mut overplot_records = Vec::new();
    for index in overlapping {
        let entry = &entries[index];
        let Some(library_index) = entry.library_index else {
            continue;
        };
        let header = libraries[library_index];
        let geometry = if let Some(capture) = &budget.owned {
            let pin_index = capture.input.symbols[entry.source_index]
                .pin_library_index
                .ok_or_else(|| model_error("owned overplot pin library is absent"))?;
            libraries
                .get(pin_index)
                .copied()
                .ok_or_else(|| model_error("owned overplot library index is absent"))?
        } else {
            resolve_geometry(&libraries, library_index)
        };
        let subsymbols = direct_symbols(geometry);
        let pin_uuids = placed_pin_uuids(&entry.symbol, &subsymbols);
        let selected = subsymbols
            .into_iter()
            .filter(|sub| {
                let (unit, style) =
                    subsymbol_identity(value_at(sub, 1).unwrap_or_default().as_str());
                selected_subsymbol(unit, style, entry.symbol.unit, entry.symbol.convert)
            })
            .collect::<Vec<_>>();
        let mut operations = Vec::new();
        let property_sources = append_properties(
            &entry.symbol,
            entry.unit_count,
            context,
            drawing.default_line_width_nm,
            metrics,
            budget,
            &mut operations,
        )?;
        let (mut overplot_pins, mut pin_blocks) = placed_pin_operations(
            &entry.symbol,
            header,
            &selected,
            &pin_uuids,
            placement_transform(&entry.symbol),
            drawing,
            budget,
            "__overplot",
        )?;
        for block in &mut pin_blocks {
            block.start += operations.len();
            block.end += operations.len();
        }
        operations.append(&mut overplot_pins);
        if entry.symbol.dnp {
            dim_operations(&mut operations);
            operations.extend(entry.dnp_markers.iter().cloned());
        }
        if operations.is_empty() {
            continue;
        }
        let uuid = format!("{}:overplot", entry.symbol.uuid);
        overplot_records.push((
            SchematicPlotRecord::SymbolOverplot(SchematicSymbolOverplotRecord {
                uuid,
                source_symbol_uuid: entry.symbol.uuid.clone(),
                lib_id: entry.symbol.lib_id.clone(),
                operations,
            }),
            entry.source_index,
            pin_blocks,
            property_sources,
        ));
    }
    for entry in entries {
        append_owned_record(
            SchematicPlotRecord::SymbolInstance(entry.record),
            entry.source_index,
            entry.pin_blocks,
            entry.property_sources,
            budget,
            records,
        )?;
    }
    for (record, source_index, blocks, properties) in overplot_records {
        append_owned_record(record, source_index, blocks, properties, budget, records)?;
    }
    Ok(())
}

fn direct_symbols(form: &Sexp) -> Vec<&Sexp> {
    children(form, "symbol").collect()
}

fn children<'a>(form: &'a Sexp, head: &'a str) -> impl Iterator<Item = &'a Sexp> {
    list(form).into_iter().flatten().filter(move |child| {
        list(child).and_then(|values| values.first()).and_then(text) == Some(head)
    })
}

fn resolve_library(libraries: &[&Sexp], lib_name: &str, lib_id: &str) -> Option<usize> {
    [lib_name, lib_id]
        .into_iter()
        .filter(|value| !value.is_empty())
        .find_map(|key| {
            libraries.iter().position(|library| {
                let name = value_at(library, 1).unwrap_or_default();
                name == key
                    || name.ends_with(&format!(":{key}"))
                    || key.rsplit_once(':').is_some_and(|(_, short)| {
                        name == short || name.ends_with(&format!(":{short}"))
                    })
            })
        })
}

fn resolve_geometry<'a>(libraries: &[&'a Sexp], start: usize) -> &'a Sexp {
    let mut current = start;
    let mut seen = BTreeSet::new();
    loop {
        let library = libraries[current];
        if children(library, "symbol").next().is_some() || !seen.insert(current) {
            return library;
        }
        let Some(base) = child_string(library, "extends") else {
            return library;
        };
        let Some(next) = resolve_library(libraries, "", &base) else {
            return library;
        };
        current = next;
    }
}

/// Each library pin form's own saved placed-pin UUID.
///
/// KiCad gives every library pin its own placed pin. `SCH_SYMBOL::updatePins`
/// (eeschema/sch_symbol.cpp:1201-1286) hands the saved `(pin "N" (uuid ..))`
/// entries of one number, in saved order, to the library pins of that number,
/// over every unit of the placed body style. Pins that share a number keep
/// separate UUIDs; a pin left without a saved entry gets none.
fn placed_pin_uuids<'a>(
    symbol: &'a PlacedSymbol,
    subsymbols: &[&Sexp],
) -> HashMap<*const Sexp, &'a str> {
    let mut saved = HashMap::<&str, VecDeque<&str>>::new();
    for (number, uuid) in &symbol.saved_pins {
        saved
            .entry(number.as_str())
            .or_default()
            .push_back(uuid.as_str());
    }
    let mut found = HashMap::new();
    for subsymbol in subsymbols {
        let (_, style) = subsymbol_identity(value_at(subsymbol, 1).unwrap_or_default().as_str());
        if symbol.convert != 0 && style != 0 && style != symbol.convert {
            continue;
        }
        for pin in children(subsymbol, "pin") {
            let number = child(pin, "number")
                .and_then(|value| value_at(value, 1))
                .unwrap_or_default();
            if let Some(uuid) = saved.get_mut(number.as_str()).and_then(VecDeque::pop_front) {
                found.insert(std::ptr::from_ref(pin), uuid);
            }
        }
    }
    found
}

fn selected_subsymbol(unit: u32, style: u32, requested_unit: u32, requested_style: u32) -> bool {
    let unit_matches = unit == 0 || unit == requested_unit;
    let style_matches = style == 0 || requested_style == 0 || style == requested_style;
    unit_matches && style_matches
}

fn parse_placed_symbol(form: &Sexp) -> Result<PlacedSymbol, Error> {
    let at = child(form, "at");
    let at_x_nm = at.map_or(Ok(0), |at| mm_to_nm(number_at(at, 1)?))?;
    let at_y_nm = at.map_or(Ok(0), |at| mm_to_nm(number_at(at, 2)?))?;
    let angle = at
        .filter(|at| list(at).is_some_and(|values| values.len() > 3))
        .map_or(Ok(0.0), |at| number_at(at, 3))?;
    let properties = children(form, "property").cloned().collect::<Vec<_>>();
    let mut placed_pins = BTreeMap::new();
    let mut saved_pins = Vec::new();
    for pin in children(form, "pin") {
        let number = value_at(pin, 1).unwrap_or_default();
        saved_pins.push((
            number.clone(),
            child_string(pin, "uuid").unwrap_or_default(),
        ));
        placed_pins.insert(
            number,
            PlacedPin {
                alternate: child_string(pin, "alternate"),
            },
        );
    }
    let mut references = Vec::new();
    if let Some(instances) = child(form, "instances") {
        for project in children(instances, "project") {
            for path in children(project, "path") {
                let value = value_at(path, 1).unwrap_or_default();
                let reference = child_string(path, "reference").unwrap_or_default();
                if !reference.is_empty() {
                    references.push((value.trim_end_matches('/').to_owned(), reference));
                }
            }
        }
    }
    let mirror = child_string(form, "mirror");
    if mirror
        .as_deref()
        .is_some_and(|value| value != "x" && value != "y")
    {
        return Err(model_error("Unsupported schematic symbol mirror"));
    }
    let symbol = PlacedSymbol {
        lib_id: child_string(form, "lib_id").unwrap_or_default(),
        lib_name: child_string(form, "lib_name").unwrap_or_default(),
        at_x_nm,
        at_y_nm,
        angle,
        mirror,
        unit: child_u32(form, "unit", 1)?,
        convert: child_body_style(form, 1)?,
        in_bom: child_yes(form, "in_bom", true),
        on_board: child_yes(form, "on_board", true),
        dnp: child_yes(form, "dnp", false),
        exclude_from_sim: child_yes(form, "exclude_from_sim", false),
        in_pos_files: child_yes(form, "in_pos_files", true),
        uuid: child_string(form, "uuid").unwrap_or_default(),
        properties,
        placed_pins,
        saved_pins,
        references,
        effective_reference: None,
        effective_suffix: None,
    };
    Ok(symbol)
}

fn child_u32(form: &Sexp, head: &str, default: u32) -> Result<u32, Error> {
    let Some(value) = child(form, head) else {
        return Ok(default);
    };
    scalar_at(value, 1)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| model_error("Expected schematic symbol integer"))
}

fn child_body_style(form: &Sexp, default: u32) -> Result<u32, Error> {
    let mut style = default;
    for item in list(form).into_iter().flatten().skip(1) {
        if matches!(
            list(item).and_then(|values| values.first()).and_then(text),
            Some("convert" | "body_style")
        ) {
            style = scalar_at(item, 1)
                .and_then(|value| value.parse().ok())
                .ok_or_else(|| model_error("Expected schematic symbol integer"))?;
        }
    }
    Ok(style)
}

fn child_yes(form: &Sexp, head: &str, default: bool) -> bool {
    child(form, head)
        .and_then(|value| scalar_at(value, 1))
        .map_or(default, |value| value == "yes")
}

fn body_operations(
    subsymbols: &[&Sexp],
    variables: &BTreeMap<String, String>,
    transform: Transform,
) -> Result<Vec<SchematicPlotOperation>, Error> {
    let symbol_variables = SymbolTextVariables::from_entries(
        variables
            .iter()
            .map(|(name, value)| (name.clone(), value.clone())),
    );
    let mut text_budget = SymbolTextBudget::new();
    let mut point_count = 0usize;
    let mut operations = Vec::new();
    let mut outlines = Vec::new();
    for subsymbol in subsymbols {
        for head in ["rectangle", "circle", "arc", "polyline", "bezier"] {
            for shape in children(subsymbol, head) {
                for operation in
                    convert_shape(shape, head, usize::MAX, &mut point_count, Position::START)?
                {
                    let (fill, outline) = split_filled_outline(operation);
                    operations.push(transform_operation(fill, transform)?);
                    if let Some(outline) = outline {
                        outlines.push(transform_operation(outline, transform)?);
                    }
                }
            }
        }
        for body_text in children(subsymbol, "text") {
            if let Some(operation) = body_text_operation(
                body_text,
                &symbol_variables,
                &mut text_budget,
                Position::START,
            )? {
                operations.push(transform_operation(operation, transform)?);
            }
        }
    }
    operations.extend(outlines);
    Ok(operations)
}

#[allow(
    clippy::too_many_arguments,
    reason = "pin rendering requires the placed carrier, selected library unit, and shared budgets"
)]
fn placed_pin_operations(
    symbol: &PlacedSymbol,
    header: &Sexp,
    subsymbols: &[&Sexp],
    pin_uuids: &HashMap<*const Sexp, &str>,
    transform: Transform,
    drawing: SchematicDrawingSettings,
    budget: &mut PlotBudget,
    suffix: &str,
) -> Result<(Vec<SchematicPlotOperation>, Vec<PinSourceBlock>), Error> {
    let default_line_width_nm = drawing.default_line_width_nm;
    let settings = SymbolTextSettings::from_header(header, Position::START)?
        .with_pin_text_offset_nm(pin_text_offset_nm(drawing.text_offset_ratio)?);
    let mut text_budget = SymbolTextBudget::new();
    let mut point_count = 0usize;
    let mut result = Vec::new();
    let mut seen = BTreeMap::<String, usize>::new();
    let mut blocks = Vec::new();
    for subsymbol in subsymbols {
        for pin in children(subsymbol, "pin") {
            if hidden(pin) {
                continue;
            }
            let number = child(pin, "number")
                .and_then(|value| value_at(value, 1))
                .unwrap_or_default();
            let source_uuid = pin_uuids
                .get(&std::ptr::from_ref(pin))
                .copied()
                .unwrap_or_default();
            let placed = symbol.placed_pins.get(&number);
            let pin = selected_alternate_pin(pin, placed.and_then(|pin| pin.alternate.as_deref()));
            let mut inner = Vec::new();
            for operation in pin_operations(&pin, usize::MAX, &mut point_count, Position::START)? {
                inner.push(transform_operation(operation, transform)?);
            }
            for operation in placed_pin_text_operations(
                &pin,
                settings,
                Some(default_line_width_nm),
                &mut text_budget,
                Position::START,
                |point| transform_point(point, transform),
            )? {
                inner.push(placed_pin_text(operation)?);
            }
            if inner.is_empty() {
                continue;
            }
            let base = pin_group_id(&symbol.uuid, &number, source_uuid);
            if base.is_empty() {
                result.extend(inner);
                continue;
            }
            let candidate = format!("{base}{suffix}");
            let count = seen.entry(candidate.clone()).or_default();
            *count += 1;
            let label = if *count == 1 {
                candidate
            } else {
                format!("{candidate}__{}", *count)
            };
            let lib_pin_uuid = child_string(&pin, "uuid").unwrap_or_default();
            let block = SchematicSymbolPinBlock {
                label: label.clone(),
                data_uuid: label,
                object_id: if source_uuid.is_empty() {
                    base
                } else {
                    source_uuid.to_owned()
                },
                extra_attrs: SchematicSymbolPinAttrs {
                    primitive: "pin".to_owned(),
                    object_type: "pin".to_owned(),
                    pin: number,
                    symbol_uuid: symbol.uuid.clone(),
                    designator: authored_reference(symbol),
                    lib_pin_uuid,
                },
            };
            let start = result.len();
            result.push(SchematicPlotOperation::StartSymbolPinBlock(block));
            result.extend(inner);
            result.push(SchematicPlotOperation::EndBlock);
            capture_pin_block(&result, start, source_uuid, budget, &mut blocks)?;
        }
    }
    Ok((result, blocks))
}

fn capture_pin_block(
    operations: &[SchematicPlotOperation],
    start: usize,
    source_uuid: &str,
    budget: &mut PlotBudget,
    blocks: &mut Vec<PinSourceBlock>,
) -> Result<(), Error> {
    if budget.owned.is_none() {
        return Ok(());
    }
    let Some(SchematicPlotOperation::StartSymbolPinBlock(block)) = operations.get(start) else {
        return Err(model_error(
            "native pin capture does not address its emitted block",
        ));
    };
    blocks.push(PinSourceBlock {
        start,
        end: operations.len() - 1,
        number: block.extra_attrs.pin.clone(),
        source_pin_uuid: (!source_uuid.is_empty()).then(|| source_uuid.to_owned()),
    });
    Ok(())
}

fn append_owned_record(
    record: SchematicPlotRecord,
    source_index: usize,
    blocks: Vec<PinSourceBlock>,
    properties: Vec<PropertySource>,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    budget.capture_source(
        records.len(),
        None,
        super::owned::NativePlotSource::Symbol(source_index),
    );
    for property in properties {
        budget.capture_source(
            records.len(),
            None,
            super::owned::NativePlotSource::Property {
                symbol_index: source_index,
                operation_index: property.operation_index,
                name: property.name,
                whole_value: property.whole_value,
            },
        );
    }
    for block in blocks {
        budget.capture_source(
            records.len(),
            Some((block.start, block.end)),
            super::owned::NativePlotSource::Pin {
                symbol_index: source_index,
                number: block.number,
                source_pin_uuid: block.source_pin_uuid,
            },
        );
    }
    records.push(record);
    Ok(())
}

fn apply_owned_symbol(
    symbol: &mut PlacedSymbol,
    source_index: usize,
    budget: &PlotBudget,
) -> Result<(), Error> {
    let Some(capture) = &budget.owned else {
        return Ok(());
    };
    let source = capture
        .input
        .symbols
        .get(source_index)
        .ok_or_else(|| model_error("owned symbol source is absent"))?;
    let effective = &source.effective;
    if effective.symbol_index != source_index
        || effective.uuid != symbol.uuid
        || effective.lib_id != symbol.lib_id
    {
        return Err(model_error(
            "owned symbol source contradicts renderer placement",
        ));
    }
    symbol.unit = u32::try_from(effective.unit)
        .map_err(|_| model_error("effective symbol unit is outside renderer range"))?;
    symbol.convert = u32::try_from(effective.convert)
        .map_err(|_| model_error("effective symbol convert is outside renderer range"))?;
    symbol.in_bom = effective.in_bom;
    symbol.on_board = effective.on_board;
    symbol.dnp = effective.dnp;
    symbol.exclude_from_sim = effective.exclude_from_sim;
    symbol.in_pos_files = effective.in_pos_files;
    symbol.effective_reference = Some(effective.reference.clone());
    symbol.effective_suffix = Some(
        crate::schematic_connectivity::subpart_reference(effective.unit, capture.input.subparts)
            .map_err(model_error)?,
    );
    for property in &mut symbol.properties {
        let key = value_at(property, 1).unwrap_or_default();
        let value = if key == "Reference" {
            Some(&effective.reference)
        } else {
            effective.fields.get(&key)
        };
        if let Some(value) = value
            && let Sexp::List(parts) = property
            && parts.len() > 2
        {
            parts[2] = Sexp::Quoted(value.clone());
        }
    }
    Ok(())
}

fn placed_pin_root_bboxes(subsymbols: &[&Sexp], transform: Transform) -> Result<Vec<Bbox>, Error> {
    let mut result = Vec::new();
    for subsymbol in subsymbols {
        for pin in children(subsymbol, "pin") {
            if hidden(pin) {
                continue;
            }
            let at = child(pin, "at");
            let x_mm = at.map_or(Ok(0.0), |value| number_at(value, 1))?;
            let y_mm = at.map_or(Ok(0.0), |value| number_at(value, 2))?;
            let angle = at
                .filter(|value| list(value).is_some_and(|values| values.len() > 3))
                .map_or(Ok(0.0), |value| number_at(value, 3))?;
            let length_mm = child(pin, "length").map_or(Ok(0.0), |value| number_at(value, 1))?;
            let rounded = angle.round_ties_even() as i64;
            let root = match rounded.rem_euclid(360) {
                0 => [mm_to_nm(x_mm + length_mm)?, mm_to_nm(-y_mm)?],
                180 => [mm_to_nm(x_mm - length_mm)?, mm_to_nm(-y_mm)?],
                90 => [mm_to_nm(x_mm)?, mm_to_nm(-(y_mm + length_mm))?],
                270 => [mm_to_nm(x_mm)?, mm_to_nm(-(y_mm - length_mm))?],
                _ => {
                    let radians = angle.to_radians();
                    [
                        mm_to_nm(x_mm + length_mm * radians.cos())?,
                        mm_to_nm(-(y_mm + length_mm * radians.sin()))?,
                    ]
                }
            };
            let [x, y] = transform_point(root, transform)?;
            result.push(Bbox {
                left: x,
                top: y,
                right: x,
                bottom: y,
            });
        }
    }
    Ok(result)
}

fn selected_alternate_pin(pin: &Sexp, alternate: Option<&str>) -> Sexp {
    let Some(alternate) = alternate else {
        return pin.clone();
    };
    let mut output = pin.clone();
    let Sexp::List(values) = &mut output else {
        return output;
    };
    for alt in children(pin, "alternate") {
        if value_at(alt, 1).as_deref() == Some(alternate) {
            if let Some(style) = scalar_at(alt, 3)
                && values.len() > 2
            {
                values[2] = Sexp::Atom(style);
            }
            if let Some(name) = values.iter_mut().find(|value| {
                list(value).and_then(|values| values.first()).and_then(text) == Some("name")
            }) && let Sexp::List(name_values) = name
                && name_values.len() > 1
            {
                name_values[1] = Sexp::Quoted(alternate.to_owned());
            }
            break;
        }
    }
    output
}

fn placement_transform(symbol: &PlacedSymbol) -> Transform {
    Transform {
        offset_x: symbol.at_x_nm,
        offset_y: symbol.at_y_nm,
        rotation: -symbol.angle,
        mirror_x: symbol.mirror.as_deref() == Some("x"),
        mirror_y: symbol.mirror.as_deref() == Some("y"),
    }
}

fn transform_point(point: [i64; 2], transform: Transform) -> Result<[i64; 2], Error> {
    let angle = transform.rotation.rem_euclid(360.0);
    let (mut x, mut y) = match angle {
        0.0 => (point[0] as f64, point[1] as f64),
        90.0 => (-(point[1] as f64), point[0] as f64),
        180.0 => (-(point[0] as f64), -(point[1] as f64)),
        270.0 => (point[1] as f64, -(point[0] as f64)),
        _ => {
            let radians = angle.to_radians();
            (
                point[0] as f64 * radians.cos() - point[1] as f64 * radians.sin(),
                point[0] as f64 * radians.sin() + point[1] as f64 * radians.cos(),
            )
        }
    };
    if transform.mirror_x {
        y = -y;
    }
    if transform.mirror_y {
        x = -x;
    }
    checked_point(
        rounded_coordinate(x, transform.offset_x)?,
        rounded_coordinate(y, transform.offset_y)?,
    )
}

fn rounded_coordinate(value: f64, offset: i64) -> Result<i64, Error> {
    if !value.is_finite() || value < i64::MIN as f64 || value > i64::MAX as f64 {
        return Err(model_error(
            "Derived schematic symbol coordinate is invalid",
        ));
    }
    let rounded = value.round_ties_even() as i64;
    rounded
        .checked_add(offset)
        .filter(|value| (-JS_SAFE_MAX..=JS_SAFE_MAX).contains(value))
        .ok_or_else(|| model_error("Derived schematic symbol coordinate is unsafe"))
}

fn transform_orient(angle: f64, transform: Transform) -> Result<f64, Error> {
    let mut value = angle + transform.rotation;
    if transform.mirror_x {
        value = -value;
    }
    if transform.mirror_y {
        value = -value;
    }
    if value.is_finite() {
        Ok(value)
    } else {
        Err(model_error("Derived schematic symbol angle is invalid"))
    }
}

fn transform_operation(
    operation: PlotterOperation,
    transform: Transform,
) -> Result<SchematicPlotOperation, Error> {
    let transformed = match operation {
        PlotterOperation::ThickSegment(mut value) => {
            [value.start_x, value.start_y] =
                transform_point([value.start_x, value.start_y], transform)?;
            [value.end_x, value.end_y] = transform_point([value.end_x, value.end_y], transform)?;
            PlotterOperation::ThickSegment(value)
        }
        PlotterOperation::ArcThreePoint(mut value) => {
            [value.start_x, value.start_y] =
                transform_point([value.start_x, value.start_y], transform)?;
            [value.mid_x, value.mid_y] = transform_point([value.mid_x, value.mid_y], transform)?;
            [value.end_x, value.end_y] = transform_point([value.end_x, value.end_y], transform)?;
            PlotterOperation::ArcThreePoint(value)
        }
        PlotterOperation::Circle(mut value) => {
            [value.cx, value.cy] = transform_point([value.cx, value.cy], transform)?;
            PlotterOperation::Circle(value)
        }
        PlotterOperation::Rect(mut value) => {
            [value.x1, value.y1] = transform_point([value.x1, value.y1], transform)?;
            [value.x2, value.y2] = transform_point([value.x2, value.y2], transform)?;
            PlotterOperation::Rect(value)
        }
        PlotterOperation::PlotPoly(mut value) => {
            value.points = value
                .points
                .into_iter()
                .map(|point| transform_point(point, transform))
                .collect::<Result<Vec<_>, _>>()?;
            PlotterOperation::PlotPoly(value)
        }
        PlotterOperation::BezierCurve(mut value) => {
            [value.start_x, value.start_y] =
                transform_point([value.start_x, value.start_y], transform)?;
            [value.ctrl1_x, value.ctrl1_y] =
                transform_point([value.ctrl1_x, value.ctrl1_y], transform)?;
            [value.ctrl2_x, value.ctrl2_y] =
                transform_point([value.ctrl2_x, value.ctrl2_y], transform)?;
            [value.end_x, value.end_y] = transform_point([value.end_x, value.end_y], transform)?;
            PlotterOperation::BezierCurve(value)
        }
        PlotterOperation::Text(mut value) => {
            [value.x, value.y] = transform_point([value.x, value.y], transform)?;
            let local = value.orient_deg;
            value.orient_deg = transform_orient(local, transform)?;
            apply_device_text_attributes(&mut value, local, transform);
            return Ok(SchematicPlotOperation::Text(SchematicTextOperation {
                text: value,
                hyperlink_href: None,
            }));
        }
        unsupported => unsupported,
    };
    Ok(SchematicPlotOperation::Plotter(transformed))
}

/// Pin text and stacked-pin icon bars are laid out on the page already
/// (`placed_pin_text_operations`).
fn placed_pin_text(operation: PlotterOperation) -> Result<SchematicPlotOperation, Error> {
    match operation {
        PlotterOperation::Text(text) => Ok(SchematicPlotOperation::Text(SchematicTextOperation {
            text,
            hyperlink_href: None,
        })),
        PlotterOperation::Rect(rect) => Ok(SchematicPlotOperation::Plotter(
            PlotterOperation::Rect(rect),
        )),
        _ => Err(model_error("pin text emitted an unsupported operation")),
    }
}

fn apply_device_text_attributes(text: &mut PlotterText, local_angle: f64, transform: Transform) {
    let (x1, y1, x2, y2) = transform_matrix(transform);
    let original_horizontal = rounded_angle(local_angle) % 180 == 0;
    let screen_horizontal = (x1 != 0) ^ !original_horizontal;
    text.orient_deg = if screen_horizontal { 0.0 } else { 90.0 };
    let flip_horizontal = if original_horizontal {
        if screen_horizontal { x1 < 0 } else { x2 > 0 }
    } else if screen_horizontal {
        y1 > 0
    } else {
        y2 < 0
    };
    if flip_horizontal {
        text.h_align = flip_h(text.h_align);
    }
    let determinant = x1 * y2 - x2 * y1;
    if determinant < 0 && (original_horizontal == (x1 > 0)) {
        text.v_align = flip_v(text.v_align);
    }
}

fn transform_matrix(transform: Transform) -> (i64, i64, i64, i64) {
    let mut matrix = match rounded_angle(-transform.rotation) {
        90 => (0, 1, -1, 0),
        180 => (-1, 0, 0, -1),
        270 => (0, -1, 1, 0),
        _ => (1, 0, 0, 1),
    };
    if transform.mirror_x {
        matrix = compose_matrix(matrix, (1, 0, 0, -1));
    }
    if transform.mirror_y {
        matrix = compose_matrix(matrix, (-1, 0, 0, 1));
    }
    matrix
}

fn compose_matrix(
    (x1, y1, x2, y2): (i64, i64, i64, i64),
    (tx1, ty1, tx2, ty2): (i64, i64, i64, i64),
) -> (i64, i64, i64, i64) {
    (
        x1 * tx1 + x2 * ty1,
        y1 * tx1 + y2 * ty1,
        x1 * tx2 + x2 * ty2,
        y1 * tx2 + y2 * ty2,
    )
}

fn flip_h(value: PlotterTextHAlign) -> PlotterTextHAlign {
    match value {
        PlotterTextHAlign::Left => PlotterTextHAlign::Right,
        PlotterTextHAlign::Right => PlotterTextHAlign::Left,
        PlotterTextHAlign::Center => PlotterTextHAlign::Center,
    }
}

fn flip_v(value: PlotterTextVAlign) -> PlotterTextVAlign {
    match value {
        PlotterTextVAlign::Top => PlotterTextVAlign::Bottom,
        PlotterTextVAlign::Bottom => PlotterTextVAlign::Top,
        PlotterTextVAlign::Center => PlotterTextVAlign::Center,
    }
}

fn rounded_angle(value: f64) -> i64 {
    (value.round_ties_even() as i64).rem_euclid(360)
}

#[allow(
    clippy::too_many_arguments,
    reason = "field emission shares placed-symbol geometry, occurrence context, metrics, and budgets"
)]
fn append_properties(
    symbol: &PlacedSymbol,
    unit_count: u32,
    context: &SchematicPlotContext,
    default_line_width_nm: i64,
    metrics: Option<&PlotterTextCacheSession<'_>>,
    budget: &mut PlotBudget,
    operations: &mut Vec<SchematicPlotOperation>,
) -> Result<Vec<PropertySource>, Error> {
    let mut property_sources = Vec::new();
    let mut property_counts = BTreeMap::new();
    if budget.owned.is_some() {
        for property in &symbol.properties {
            *property_counts
                .entry(value_at(property, 1).unwrap_or_default())
                .or_insert(0usize) += 1;
        }
    }
    let suffix = if unit_count > 1 {
        symbol
            .effective_suffix
            .clone()
            .unwrap_or_else(|| unit_suffix(symbol.unit))
    } else {
        String::new()
    };
    for property in &symbol.properties {
        if hidden(property) {
            continue;
        }
        let key = value_at(property, 1).unwrap_or_default();
        let mut value = resolved_property_value(property, symbol);
        if key == "Reference" {
            value = instance_reference(symbol, &context.sheet_instance_path);
            if !value.is_empty()
                && !suffix.is_empty()
                && (symbol.effective_suffix.is_some() || !value.ends_with(&suffix))
            {
                value.push_str(&suffix);
            }
        }
        if value == "~" {
            continue;
        }
        if child_yes(property, "show_name", false) {
            value = format!("{key}: {value}");
        }
        if value.is_empty() {
            continue;
        }
        let color = match key.as_str() {
            "Reference" => REFERENCE_COLOR,
            "Value" => VALUE_COLOR,
            _ => FIELDS_COLOR,
        };
        let at = super::annotation_render::parse_at(property)?;
        let mut style = text_style(property, color, Some(default_line_width_nm))?;
        apply_center_defaults(property, &mut style);
        style.h_align = PlotterTextHAlign::Center;
        style.v_align = PlotterTextVAlign::Center;
        let orient = if rounded_angle(symbol.angle) % 180 == 90 {
            if rounded_angle(at.angle) % 180 == 0 {
                90.0
            } else {
                0.0
            }
        } else {
            at.angle
        };
        let (x, y) = property_center(property, symbol, &value, &style, metrics)?;
        if budget.owned.is_some() {
            let raw = value_at(property, 2).unwrap_or_default();
            property_sources.push(PropertySource {
                operation_index: operations.len(),
                name: key.clone(),
                whole_value: key != "Reference"
                    && !child_yes(property, "show_name", false)
                    && !raw.contains("${")
                    && !raw.contains(['\r', '\n'])
                    && property_counts.get(&key) == Some(&1),
            });
        }
        operations.push(schematic_text(x, y, value, orient, style, false));
    }
    Ok(property_sources)
}

fn resolved_property_value(property: &Sexp, symbol: &PlacedSymbol) -> String {
    let raw = value_at(property, 2).unwrap_or_default();
    if !(raw.starts_with("${") && raw.ends_with('}')) {
        return raw;
    }
    let token = raw[2..raw.len() - 1].trim().to_lowercase();
    symbol
        .properties
        .iter()
        .find(|candidate| {
            value_at(candidate, 1).is_some_and(|key| key.trim().to_lowercase() == token)
        })
        .and_then(|candidate| value_at(candidate, 2))
        .unwrap_or(raw)
}

fn property_center(
    property: &Sexp,
    symbol: &PlacedSymbol,
    value: &str,
    style: &super::annotation_render::TextStyle,
    metrics: Option<&PlotterTextCacheSession<'_>>,
) -> Result<(i64, i64), Error> {
    let at = super::annotation_render::parse_at(property)?;
    let (h, v) = authored_justify(property);
    if h == PlotterTextHAlign::Center && v == PlotterTextVAlign::Center {
        return Ok((at.x, at.y));
    }
    let measured = measure_text(metrics, value, style)?;
    let mut local_x = 0i64;
    if h == PlotterTextHAlign::Left {
        local_x = half_round(measured.0)?;
    } else if h == PlotterTextHAlign::Right {
        local_x = -half_round(measured.0)?;
    }
    let mut local_y = 0i64;
    let line_height_iu = measured.1 / 100;
    let center_offset = if metrics.is_none() {
        style.size_y_nm / 2
    } else {
        checked_add(
            (line_height_iu / 2)
                .checked_sub(ki_round(line_height_iu as f64 * 0.17)?)
                .and_then(|value| value.checked_mul(100))
                .ok_or_else(|| model_error("Schematic symbol field offset overflowed"))?,
            if value.contains("~{") {
                ((line_height_iu as f64 * (1.0 / 6.0)) as i64 / 2)
                    .checked_mul(100)
                    .ok_or_else(|| model_error("Schematic symbol overbar offset overflowed"))?
            } else {
                0
            },
        )?
    };
    if v == PlotterTextVAlign::Top {
        local_y = center_offset;
    } else if v == PlotterTextVAlign::Bottom {
        local_y = -center_offset;
    }
    let rotated = rotate_screen(local_x, local_y, at.angle)?;
    let matrix = transform_matrix(placement_transform(symbol));
    let dx = matrix.0 * rotated[0] + matrix.1 * rotated[1];
    let dy = matrix.2 * rotated[0] + matrix.3 * rotated[1];
    Ok((checked_add(at.x, dx)?, checked_add(at.y, dy)?))
}

fn authored_justify(form: &Sexp) -> (PlotterTextHAlign, PlotterTextVAlign) {
    let mut horizontal = PlotterTextHAlign::Center;
    let mut vertical = PlotterTextVAlign::Center;
    if let Some(justify) = child(form, "effects").and_then(|effects| child(effects, "justify")) {
        for token in list(justify).into_iter().flatten().skip(1).filter_map(text) {
            match token {
                "left" => horizontal = PlotterTextHAlign::Left,
                "right" => horizontal = PlotterTextHAlign::Right,
                "top" => vertical = PlotterTextVAlign::Top,
                "bottom" => vertical = PlotterTextVAlign::Bottom,
                _ => {}
            }
        }
    }
    (horizontal, vertical)
}

fn measure_text(
    metrics: Option<&PlotterTextCacheSession<'_>>,
    text: &str,
    style: &super::annotation_render::TextStyle,
) -> Result<(i64, i64), Error> {
    let Some(metrics) = metrics else {
        return Ok((
            super::text_metrics::width_nm(text, style.size_x_nm)?,
            style.size_y_nm,
        ));
    };
    let measured = metrics.measure(PlotterTextLayout {
        text,
        face: &style.font_face,
        bold: style.bold,
        italic: style.italic,
        size_x: style.size_x_nm as f64 / 1_000_000.0,
        size_y: style.size_y_nm as f64 / 1_000_000.0,
        position_x: 0.0,
        position_y: 0.0,
        angle_degrees: 0.0,
        mirrored: false,
        horizontal_alignment: TextHorizontalAlignment::Left,
        vertical_alignment: TextVerticalAlignment::Bottom,
        line_spacing: 1.0,
        stroke_width: style.pen_width_nm as f64 / 1_000_000.0,
    })?;
    Ok((
        round_to_100(measured.width * 1_000_000.0)?,
        round_to_100(measured.line_height * 1_000_000.0)?,
    ))
}

fn instance_reference(symbol: &PlacedSymbol, path: &str) -> String {
    if let Some(reference) = &symbol.effective_reference {
        return reference.clone();
    }
    let target = path.trim_end_matches('/');
    symbol
        .references
        .iter()
        .find(|(candidate, _)| candidate == target)
        .or_else(|| symbol.references.first())
        .map(|(_, reference)| reference.clone())
        .unwrap_or_else(|| authored_reference(symbol))
}

fn authored_reference(symbol: &PlacedSymbol) -> String {
    symbol
        .properties
        .iter()
        .find(|property| value_at(property, 1).as_deref() == Some("Reference"))
        .and_then(|property| value_at(property, 2))
        .unwrap_or_default()
}

fn unit_suffix(mut unit: u32) -> String {
    if unit == 0 {
        return String::new();
    }
    let mut letters = Vec::new();
    while unit > 0 {
        unit -= 1;
        letters.push((b'A' + (unit % 26) as u8) as char);
        unit /= 26;
    }
    letters.into_iter().rev().collect()
}

fn pin_group_id(symbol_uuid: &str, pin_number: &str, source_uuid: &str) -> String {
    if !source_uuid.is_empty() {
        return source_uuid.to_owned();
    }
    if symbol_uuid.is_empty() || pin_number.is_empty() {
        return String::new();
    }
    let mut token = String::new();
    let mut pending = false;
    for character in pin_number.trim().chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | ':' | '-') {
            if pending && !token.is_empty() {
                token.push('_');
            }
            token.push(character);
            pending = false;
        } else {
            pending = true;
        }
    }
    if token.is_empty() {
        token.push_str("pin");
    }
    format!("{symbol_uuid}__pin__{token}")
}

fn hidden(form: &Sexp) -> bool {
    child_yes(form, "hide", false)
        || list(form)
            .into_iter()
            .flatten()
            .skip(1)
            .filter_map(text)
            .any(|value| value == "hide")
        || child(form, "effects").is_some_and(|effects| child_yes(effects, "hide", false))
}

pub(super) fn dim_operations(operations: &mut [SchematicPlotOperation]) {
    for operation in operations {
        match operation {
            SchematicPlotOperation::Plotter(operation) => dim_plotter(operation),
            SchematicPlotOperation::Text(operation) => {
                operation.text.color = dim_color(&operation.text.color);
            }
            SchematicPlotOperation::StyledThickSegment(operation) => {
                operation.stroke_color = dim_color(&operation.stroke_color);
            }
            _ => {}
        }
    }
}

fn dim_plotter(operation: &mut PlotterOperation) {
    macro_rules! dim {
        ($value:expr) => {
            if let Some(color) = $value.as_mut() {
                *color = dim_color(color);
            }
        };
    }
    match operation {
        PlotterOperation::ArcThreePoint(value) => {
            dim!(value.stroke_color);
            dim!(value.fill_color);
        }
        PlotterOperation::Circle(value) => {
            dim!(value.stroke_color);
            dim!(value.fill_color);
        }
        PlotterOperation::Rect(value) => {
            dim!(value.stroke_color);
            dim!(value.fill_color);
        }
        PlotterOperation::PlotPoly(value) => {
            dim!(value.stroke_color);
            dim!(value.fill_color);
        }
        PlotterOperation::BezierCurve(value) => dim!(value.stroke_color),
        PlotterOperation::Text(value) => value.color = dim_color(&value.color),
        _ => {}
    }
}

fn dim_color(color: &str) -> String {
    let Some((r, g, b, a)) = parse_rgba(color) else {
        return color.to_owned();
    };
    let (br, bg, bb, _) = parse_rgba(BACKGROUND_COLOR).expect("constant color");
    let lightness = (r.max(g).max(b) + r.min(g).min(b)) / 2.0;
    rgba_hex(
        (br + lightness) / 2.0,
        (bg + lightness) / 2.0,
        (bb + lightness) / 2.0,
        a,
    )
}

fn parse_rgba(value: &str) -> Option<(f64, f64, f64, f64)> {
    let body = value.strip_prefix('#')?;
    if body.len() != 8 {
        return None;
    }
    let channel = |start| {
        u8::from_str_radix(&body[start..start + 2], 16)
            .ok()
            .map(|v| f64::from(v) / 255.0)
    };
    Some((channel(0)?, channel(2)?, channel(4)?, channel(6)?))
}

fn rgba_hex(r: f64, g: f64, b: f64, a: f64) -> String {
    let channel = |value: f64| ((value * 255.0).round() as i64).clamp(0, 255);
    format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        channel(r),
        channel(g),
        channel(b),
        channel(a)
    )
}

fn dnp_marker_operations(
    body: &[SchematicPlotOperation],
    pins: &[SchematicPlotOperation],
    pin_root_bboxes: &[Bbox],
    metrics: Option<&PlotterTextCacheSession<'_>>,
) -> Result<Vec<SchematicPlotOperation>, Error> {
    let mut body_bbox = operations_bbox(body, metrics, false)?;
    for pin_root in pin_root_bboxes {
        body_bbox = union_bbox(body_bbox, Some(*pin_root));
    }
    let Some(body_bbox) = body_bbox else {
        return Ok(Vec::new());
    };
    let full_bbox =
        union_bbox(Some(body_bbox), operations_bbox(pins, metrics, false)?).unwrap_or(body_bbox);
    dnp_marker_operations_for_bboxes(body_bbox, full_bbox)
}

pub(super) fn dnp_marker_operations_for_bboxes(
    body_bbox: Bbox,
    full_bbox: Bbox,
) -> Result<Vec<SchematicPlotOperation>, Error> {
    let margin_x = (body_bbox.left - full_bbox.left).max(full_bbox.right - body_bbox.right) as f64;
    let margin_y = (body_bbox.top - full_bbox.top).max(full_bbox.bottom - body_bbox.bottom) as f64;
    let margin_x = (margin_x * 0.6).max(margin_y * 0.3);
    let margin_y = (margin_y * 0.6).max(margin_x * 0.3);
    let left = checked_sub(body_bbox.left, ki_round(margin_x)?)?;
    let top = checked_sub(body_bbox.top, ki_round(margin_y)?)?;
    let right = checked_add(body_bbox.right, ki_round(margin_x)?)?;
    let bottom = checked_add(body_bbox.bottom, ki_round(margin_y)?)?;
    Ok(vec![
        styled_segment(left, top, right, bottom),
        styled_segment(right, top, left, bottom),
    ])
}

fn styled_segment(start_x: i64, start_y: i64, end_x: i64, end_y: i64) -> SchematicPlotOperation {
    SchematicPlotOperation::StyledThickSegment(SchematicStyledThickSegment {
        segment: ThickSegment {
            start_x,
            start_y,
            end_x,
            end_y,
            width_nm: DNP_WIDTH_NM,
            layer: None,
            role: None,
            layers: Vec::new(),
            mask_margin_nm: None,
            pad_size_x_nm: None,
            pad_size_y_nm: None,
        },
        stroke_color: DNP_COLOR.to_owned(),
    })
}

fn symbol_overlap_bbox(
    operations: &[SchematicPlotOperation],
    metrics: Option<&PlotterTextCacheSession<'_>>,
) -> Result<Option<Bbox>, Error> {
    let mut bbox = None;
    let mut pin_block = false;
    for operation in operations {
        match operation {
            SchematicPlotOperation::StartSymbolPinBlock(_) => {
                pin_block = true;
                continue;
            }
            SchematicPlotOperation::EndBlock => {
                pin_block = false;
                continue;
            }
            SchematicPlotOperation::Text(_) if pin_block => continue,
            _ => {}
        }
        bbox = union_bbox(bbox, operation_bbox(operation, metrics)?);
    }
    Ok(bbox)
}

pub(super) fn operations_bbox(
    operations: &[SchematicPlotOperation],
    metrics: Option<&PlotterTextCacheSession<'_>>,
    include_text: bool,
) -> Result<Option<Bbox>, Error> {
    let mut bbox = None;
    for operation in operations {
        if !include_text && matches!(operation, SchematicPlotOperation::Text(_)) {
            continue;
        }
        bbox = union_bbox(bbox, operation_bbox(operation, metrics)?);
    }
    Ok(bbox)
}

fn operation_bbox(
    operation: &SchematicPlotOperation,
    metrics: Option<&PlotterTextCacheSession<'_>>,
) -> Result<Option<Bbox>, Error> {
    let (bbox, width) = match operation {
        SchematicPlotOperation::Plotter(PlotterOperation::PlotPoly(value)) => {
            (bbox_points(&value.points), value.width_nm)
        }
        SchematicPlotOperation::Plotter(PlotterOperation::Rect(value)) => (
            Some(Bbox::new(value.x1, value.y1, value.x2, value.y2)),
            value.width_nm,
        ),
        SchematicPlotOperation::Plotter(PlotterOperation::Circle(value)) => {
            let radius = value.diameter_nm / 2;
            (
                Some(Bbox::new(
                    checked_sub(value.cx, radius)?,
                    checked_sub(value.cy, radius)?,
                    checked_add(value.cx, radius)?,
                    checked_add(value.cy, radius)?,
                )),
                value.width_nm,
            )
        }
        SchematicPlotOperation::Plotter(PlotterOperation::ArcThreePoint(value)) => (
            bbox_points(&[
                [value.start_x, value.start_y],
                [value.mid_x, value.mid_y],
                [value.end_x, value.end_y],
            ]),
            value.width_nm,
        ),
        SchematicPlotOperation::Plotter(PlotterOperation::BezierCurve(value)) => (
            bbox_points(&[
                [value.start_x, value.start_y],
                [value.ctrl1_x, value.ctrl1_y],
                [value.ctrl2_x, value.ctrl2_y],
                [value.end_x, value.end_y],
            ]),
            value.width_nm,
        ),
        SchematicPlotOperation::Text(value) => {
            let style = super::annotation_render::TextStyle {
                color: value.text.color.clone(),
                size_x_nm: value.text.size_x_nm,
                size_y_nm: value.text.size_y_nm,
                h_align: value.text.h_align,
                v_align: value.text.v_align,
                pen_width_nm: value.text.pen_width_nm,
                italic: value.text.italic,
                bold: value.text.bold,
                mirror: value.text.mirror,
                font_face: value.text.font_face.clone(),
                hyperlink_href: value.hyperlink_href.clone(),
            };
            let (width, _) = measure_text(metrics, &value.text.text, &style)?;
            let horizontal = rounded_angle(value.text.orient_deg) % 180 == 0;
            let (half_x, half_y) = if horizontal {
                (width / 2, value.text.size_y_nm / 2)
            } else {
                (value.text.size_y_nm / 2, width / 2)
            };
            (
                Some(Bbox::new(
                    checked_sub(value.text.x, half_x)?,
                    checked_sub(value.text.y, half_y)?,
                    checked_add(value.text.x, half_x)?,
                    checked_add(value.text.y, half_y)?,
                )),
                // Python's schematic `_op_bbox_nm` uses the Text glyph box
                // directly; Text has `pen_width_nm`, not the generic
                // geometry `width_nm` that participates in bbox inflation.
                0,
            )
        }
        SchematicPlotOperation::StyledThickSegment(value) => (
            Some(Bbox::new(
                value.segment.start_x,
                value.segment.start_y,
                value.segment.end_x,
                value.segment.end_y,
            )),
            value.segment.width_nm,
        ),
        _ => (None, 0),
    };
    bbox.map(|bbox| bbox.inflate(width / 2)).transpose()
}

impl Bbox {
    pub(super) fn new(x1: i64, y1: i64, x2: i64, y2: i64) -> Self {
        Self {
            left: x1.min(x2),
            top: y1.min(y2),
            right: x1.max(x2),
            bottom: y1.max(y2),
        }
    }

    fn inflate(self, amount: i64) -> Result<Self, Error> {
        if amount <= 0 {
            return Ok(self);
        }
        Ok(Self {
            left: checked_sub(self.left, amount)?,
            top: checked_sub(self.top, amount)?,
            right: checked_add(self.right, amount)?,
            bottom: checked_add(self.bottom, amount)?,
        })
    }
}

fn bbox_points(points: &[[i64; 2]]) -> Option<Bbox> {
    let first = points.first()?;
    Some(points.iter().skip(1).fold(
        Bbox::new(first[0], first[1], first[0], first[1]),
        |bbox, point| Bbox {
            left: bbox.left.min(point[0]),
            top: bbox.top.min(point[1]),
            right: bbox.right.max(point[0]),
            bottom: bbox.bottom.max(point[1]),
        },
    ))
}

pub(super) fn union_bbox(left: Option<Bbox>, right: Option<Bbox>) -> Option<Bbox> {
    match (left, right) {
        (None, value) | (value, None) => value,
        (Some(left), Some(right)) => Some(Bbox {
            left: left.left.min(right.left),
            top: left.top.min(right.top),
            right: left.right.max(right.right),
            bottom: left.bottom.max(right.bottom),
        }),
    }
}

fn overlapping_indices(entries: &[PrimaryEntry]) -> Vec<usize> {
    let mut overlapping = BTreeSet::new();
    for left in 0..entries.len() {
        let Some(a) = entries[left].overlap_bbox else {
            continue;
        };
        for (right, entry) in entries.iter().enumerate().skip(left + 1) {
            let Some(b) = entry.overlap_bbox else {
                continue;
            };
            if !(a.right < b.left || b.right < a.left || a.bottom < b.top || b.bottom < a.top) {
                overlapping.insert(left);
                overlapping.insert(right);
            }
        }
    }
    overlapping.into_iter().collect()
}

fn checked_add(left: i64, right: i64) -> Result<i64, Error> {
    left.checked_add(right)
        .filter(|value| (-JS_SAFE_MAX..=JS_SAFE_MAX).contains(value))
        .ok_or_else(|| model_error("Derived schematic symbol coordinate is unsafe"))
}

fn checked_sub(left: i64, right: i64) -> Result<i64, Error> {
    left.checked_sub(right)
        .filter(|value| (-JS_SAFE_MAX..=JS_SAFE_MAX).contains(value))
        .ok_or_else(|| model_error("Derived schematic symbol coordinate is unsafe"))
}

fn checked_point(x: i64, y: i64) -> Result<[i64; 2], Error> {
    if (-JS_SAFE_MAX..=JS_SAFE_MAX).contains(&x) && (-JS_SAFE_MAX..=JS_SAFE_MAX).contains(&y) {
        Ok([x, y])
    } else {
        Err(model_error("Derived schematic symbol coordinate is unsafe"))
    }
}

fn half_round(value: i64) -> Result<i64, Error> {
    ki_round(value as f64 / 100.0)?
        .div_euclid(2)
        .checked_mul(100)
        .ok_or_else(|| model_error("Schematic symbol half-width overflowed"))
}

fn round_to_100(value: f64) -> Result<i64, Error> {
    if !value.is_finite() {
        return Err(model_error("Schematic symbol metric is invalid"));
    }
    // KiCad's outline-font bbox bridge truncates the scaled metric to the
    // schematic IU grid before converting that integer back to nanometres.
    let rounded = (value / 100.0)
        .trunc()
        .clamp(i64::MIN as f64, i64::MAX as f64) as i64;
    rounded
        .checked_mul(100)
        .and_then(|value| checked_add(value, 0).ok())
        .ok_or_else(|| model_error("Schematic symbol metric is unsafe"))
}

/// KiCad 10.0.8 `SCH_PIN::PlotPinTexts` (eeschema/sch_pin.cpp:910-914, KiCad
/// 9773c27e0f, issue 24796) adds the painter's pin-text clearance,
/// `KiROUND(24 * text_offset_ratio)` mils, to the plotted pin-number and
/// outside pin-name offsets: 4 mil at the default ratio 0.15, 7 mil at 0.3.
fn pin_text_offset_nm(text_offset_ratio: f64) -> Result<i64, Error> {
    const NM_PER_MIL: i64 = 25_400;
    ki_round(24.0 * text_offset_ratio)?
        .checked_mul(NM_PER_MIL)
        .ok_or_else(|| model_error("Schematic pin text offset is unsafe"))
}

fn ki_round(value: f64) -> Result<i64, Error> {
    if !value.is_finite() || value < i64::MIN as f64 || value > i64::MAX as f64 {
        return Err(model_error("Schematic symbol rounding is invalid"));
    }
    Ok(if value >= 0.0 {
        (value + 0.5).floor() as i64
    } else {
        (value - 0.5).ceil() as i64
    })
}

fn rotate_screen(x: i64, y: i64, angle: f64) -> Result<[i64; 2], Error> {
    match rounded_angle(angle) {
        0 => Ok([x, y]),
        90 => Ok([y, checked_sub(0, x)?]),
        180 => Ok([checked_sub(0, x)?, checked_sub(0, y)?]),
        270 => Ok([checked_sub(0, y)?, x]),
        _ => {
            let radians = angle.to_radians();
            checked_point(
                ki_round(y as f64 * radians.sin() + x as f64 * radians.cos())?,
                ki_round(y as f64 * radians.cos() - x as f64 * radians.sin())?,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{child_body_style, selected_subsymbol};
    use crate::sexpr::parse;

    #[test]
    fn selected_subsymbol_treats_body_style_zero_as_unfiltered() {
        assert!(selected_subsymbol(1, 0, 1, 0));
        assert!(selected_subsymbol(1, 1, 1, 0));
        assert!(selected_subsymbol(1, 2, 1, 0));
        assert!(!selected_subsymbol(2, 1, 1, 0));
        assert!(selected_subsymbol(1, 0, 1, 1));
        assert!(selected_subsymbol(1, 1, 1, 1));
        assert!(!selected_subsymbol(1, 2, 1, 1));
    }

    #[test]
    fn child_body_style_respects_authored_order_and_zero() {
        for (src, expected) in [
            ("(symbol (unit 1))", 1),
            ("(symbol (body_style 0))", 0),
            ("(symbol (convert 0))", 0),
            ("(symbol (convert 2) (body_style 3))", 3),
            ("(symbol (body_style 2) (convert 3))", 3),
            ("(symbol (body_style 0) (convert 1))", 1),
            ("(symbol (convert 1) (body_style 0))", 0),
        ] {
            let parsed = parse(src).expect("valid sexp");
            assert_eq!(child_body_style(&parsed, 1).unwrap(), expected, "{src}");
        }
    }
}
