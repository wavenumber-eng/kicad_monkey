//! Source-selected library-symbol geometry and text plotter producer.

use crate::plotter_ir::{
    ArcThreePoint, BezierCurve, PlotterCircle, PlotterFill, PlotterLineStyle, PlotterOperation,
    PlotterPoly, PlotterRect,
};
use crate::sexpr::{
    Error, ErrorKind, ErrorPhase, Lexer, Position, Sexp, TokenKind, decode_quoted, parse,
};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use crate::symbol_pin::pin_operations;
use crate::symbol_text::{
    SymbolTextBudget, SymbolTextSettings, SymbolTextVariables, body_text_operation,
    pin_text_operations,
};
use std::collections::{BTreeMap, BTreeSet};

mod selector_inventory;
pub use selector_inventory::{SymbolPlotSelectorEntry, symbol_plot_selector_inventory};

const DEFAULT_BODY_WIDTH_NM: i64 = 152_400;
const DEFAULT_POLYLINE_WIDTH_NM: i64 = 152_400;
const MIN_PLOT_WIDTH_NM: i64 = 84_700;
const DEVICE_COLOR: &str = "#840000FF";
const DEVICE_BACKGROUND_COLOR: &str = "#FFFFC2FF";
const JS_SAFE_MAX: f64 = 9_007_199_254_740_991.0;

/// One selected unit/style body from a library symbol.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolPlotRecord {
    pub name: String,
    pub unit: u32,
    pub style: u32,
    pub operations: Vec<PlotterOperation>,
}

/// Typed facts needed to serialize the symbol geometry and text plotter subset.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolPlotDocument {
    pub name: String,
    pub extends: Option<String>,
    pub unit: Option<u32>,
    pub style: u32,
    pub in_bom: bool,
    pub on_board: bool,
    pub power: bool,
    pub records: Vec<SymbolPlotRecord>,
}

/// Positive authored unit and body-style selectors for the Source plotter.
///
/// IDs are sorted and unique; gaps are retained. Common unit/style 0 is not a
/// separate selection: the plotter includes it with every positive selection.
/// Empty or common-only geometry has the stable unit/style selection 1.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolPlotSelectors {
    pub units: Vec<u32>,
    pub styles: Vec<u32>,
}

/// Read selector facts without plotting graphics or realizing text. Exact
/// member lookup, inheritance and unrecognized subsymbol names follow the
/// same Source rules as [`symbol_plot_document`]. In particular, an authored
/// child body overrides inherited geometry; missing/cyclic inheritance has
/// no inherited geometry. No generic-model import is required.
///
/// Returned style IDs are positive authored IDs. Plot requests additionally
/// accept style 0 as an alias of standard style 1; authored style-0 bodies
/// themselves are common and are included with every style.
pub fn symbol_plot_selectors(
    source: &str,
    symbol_name: &str,
) -> Result<SymbolPlotSelectors, Error> {
    validate_limits(source, symbol_name)?;
    validate_library_root(source)?;
    let spans = select_symbol_spans(source)?;
    let index = index_symbol_spans(source, &spans)?;
    let span = find_symbol_span(&spans, &index, symbol_name)?
        .ok_or_else(|| model_error("Requested library symbol was not found", Position::START))?;
    let form = parse_selected_symbol(source, span)?;
    let inherited = inherited_geometry(source, &spans, &index, &form, symbol_name)?;
    let geometry = inherited.as_ref().unwrap_or(&form);
    selector_ids(geometry).map_err(|()| model_error("Subsymbol name is missing", span.start))
}

fn selector_ids(geometry: &Sexp) -> Result<SymbolPlotSelectors, ()> {
    let mut units = BTreeSet::new();
    let mut styles = BTreeSet::new();
    for body in children(geometry, "symbol") {
        let name = value_at(body, 1).ok_or(())?;
        let (unit, style) = subsymbol_identity(name);
        if unit > 0 {
            units.insert(unit);
        }
        if style > 0 {
            styles.insert(style);
        }
    }
    if units.is_empty() {
        units.insert(1);
    }
    if styles.is_empty() {
        styles.insert(1);
    }
    Ok(SymbolPlotSelectors {
        units: units.into_iter().collect(),
        styles: styles.into_iter().collect(),
    })
}

#[derive(Clone, Copy, Debug)]
enum SymbolSpanLookup {
    Unique(usize),
    Duplicate(Position),
}

/// Select and convert one symbol without materializing the complete library.
pub fn symbol_plot_document(
    source: &str,
    symbol_name: &str,
    unit: Option<u32>,
    style: u32,
) -> Result<SymbolPlotDocument, Error> {
    symbol_plot_document_with_text_variables(
        source,
        symbol_name,
        unit,
        style,
        &SymbolTextVariables::default(),
    )
}

/// Select and convert one symbol with bounded caller-supplied project text variables.
pub fn symbol_plot_document_with_text_variables(
    source: &str,
    symbol_name: &str,
    unit: Option<u32>,
    style: u32,
    text_variables: &SymbolTextVariables,
) -> Result<SymbolPlotDocument, Error> {
    validate_limits(source, symbol_name)?;
    validate_library_root(source)?;
    let spans = select_symbol_spans(source)?;
    let index = index_symbol_spans(source, &spans)?;
    let span = find_symbol_span(&spans, &index, symbol_name)?
        .ok_or_else(|| model_error("Requested library symbol was not found", Position::START))?;
    let form = parse_selected_symbol(source, span)?;
    let inherited = inherited_geometry(source, &spans, &index, &form, symbol_name)?;
    let geometry = inherited.as_ref().unwrap_or(&form);
    build_document(
        &form,
        geometry,
        SymbolBuildContext {
            symbol_name,
            unit,
            style,
            position: span.start,
            text_variables,
        },
    )
}

fn validate_limits(_source: &str, symbol_name: &str) -> Result<(), Error> {
    if symbol_name.is_empty() {
        return Err(model_error(
            "symbol_name must not be empty",
            Position::START,
        ));
    }
    Ok(())
}

fn validate_library_root(source: &str) -> Result<(), Error> {
    let roots = scan_form_spans(
        source,
        &Selector {
            min_depth: Some(0),
            max_depth: Some(0),
            ..Selector::default()
        },
    )?;
    if roots.len() != 1 || roots[0].head.as_deref() != Some("kicad_symbol_lib") {
        return Err(model_error(
            "Expected exactly one kicad_symbol_lib root",
            roots.first().map_or(Position::START, |root| root.start),
        ));
    }
    Ok(())
}

fn select_symbol_spans(source: &str) -> Result<Vec<FormSpan>, Error> {
    scan_form_spans(
        source,
        &Selector {
            paths: Some(
                [vec!["kicad_symbol_lib".to_owned(), "symbol".to_owned()]]
                    .into_iter()
                    .collect(),
            ),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )
}

fn index_symbol_spans(
    source: &str,
    spans: &[FormSpan],
) -> Result<BTreeMap<String, SymbolSpanLookup>, Error> {
    let mut index = BTreeMap::new();
    for (span_index, span) in spans.iter().enumerate() {
        let name = selected_name(source, span)?;
        index
            .entry(name)
            .and_modify(|entry| *entry = SymbolSpanLookup::Duplicate(span.start))
            .or_insert(SymbolSpanLookup::Unique(span_index));
    }
    Ok(index)
}

fn find_symbol_span<'a>(
    spans: &'a [FormSpan],
    index: &BTreeMap<String, SymbolSpanLookup>,
    symbol_name: &str,
) -> Result<Option<&'a FormSpan>, Error> {
    match index.get(symbol_name) {
        Some(SymbolSpanLookup::Unique(span_index)) => Ok(spans.get(*span_index)),
        Some(SymbolSpanLookup::Duplicate(position)) => {
            Err(model_error("Duplicate library symbol name", *position))
        }
        None => Ok(None),
    }
}

fn inherited_geometry(
    source: &str,
    spans: &[FormSpan],
    index: &BTreeMap<String, SymbolSpanLookup>,
    target: &Sexp,
    target_name: &str,
) -> Result<Option<Sexp>, Error> {
    if children(target, "symbol").next().is_some() {
        return Ok(None);
    }
    let mut base_name = extends_name(target);
    let mut seen = BTreeSet::from([target_name.to_owned()]);
    while let Some(name) = base_name {
        if !seen.insert(name.clone()) {
            return Ok(None);
        }
        let Some(span) = find_symbol_span(spans, index, &name)? else {
            return Ok(None);
        };
        let form = parse_selected_symbol(source, span)?;
        if children(&form, "symbol").next().is_some() {
            return Ok(Some(form));
        }
        base_name = extends_name(&form);
    }
    Ok(None)
}

fn extends_name(form: &Sexp) -> Option<String> {
    child(form, "extends")
        .and_then(|value| value_at(value, 1))
        .map(str::to_owned)
}

fn selected_name(source: &str, span: &FormSpan) -> Result<String, Error> {
    let text = span.text(source)?;
    (|| {
        let mut lexer = Lexer::new(text);
        let _left = lexer.next().transpose()?;
        let _head = lexer.next().transpose()?;
        let token = lexer
            .next()
            .transpose()?
            .ok_or_else(|| model_error("Library symbol name is missing", Position::START))?;
        match token.kind {
            TokenKind::QuotedString => Ok(decode_quoted(token.lexeme)),
            TokenKind::Atom => Ok(token.lexeme.to_owned()),
            _ => Err(model_error(
                "Library symbol name is invalid",
                token.position,
            )),
        }
    })()
    .map_err(|error| rebase_error(error, span))
}

fn parse_selected_symbol(source: &str, span: &FormSpan) -> Result<Sexp, Error> {
    parse(span.text(source)?).map_err(|error| rebase_error(error, span))
}

#[derive(Clone, Copy)]
struct SymbolBuildContext<'a> {
    symbol_name: &'a str,
    unit: Option<u32>,
    style: u32,
    position: Position,
    text_variables: &'a SymbolTextVariables,
}

fn build_document(
    header: &Sexp,
    geometry: &Sexp,
    context: SymbolBuildContext<'_>,
) -> Result<SymbolPlotDocument, Error> {
    let SymbolBuildContext {
        symbol_name,
        unit,
        style,
        position,
        text_variables,
    } = context;
    let forms = list(header).ok_or_else(|| model_error("Expected symbol list", position))?;
    let mut point_count = 0usize;
    let mut records = Vec::new();
    let mut subsymbol_count = 0usize;
    let mut operation_count = 0usize;
    let settings = SymbolTextSettings::from_header(geometry, position)?;
    let mut text_budget = SymbolTextBudget::new();
    for subsymbol in children(geometry, "symbol") {
        subsymbol_count = subsymbol_count.saturating_add(1);
        let name = value_at(subsymbol, 1)
            .ok_or_else(|| model_error("Subsymbol name is missing", position))?;
        let (sub_unit, sub_style) = subsymbol_identity(name);
        if !selected_subsymbol(sub_unit, sub_style, unit, style) {
            continue;
        }
        let remaining_operations = usize::MAX.saturating_sub(operation_count);
        let operations = convert_subsymbol(
            subsymbol,
            SubsymbolContext {
                max_operations: remaining_operations,
                max_points: usize::MAX,
                position,
                settings,
                text_variables,
            },
            &mut point_count,
            &mut text_budget,
        )?;
        operation_count = operation_count.saturating_add(operations.len());
        records.push(SymbolPlotRecord {
            name: name.to_owned(),
            unit: sub_unit,
            style: sub_style,
            operations,
        });
    }
    let _ = forms;
    Ok(SymbolPlotDocument {
        name: symbol_name.to_owned(),
        extends: child(header, "extends")
            .and_then(|value| value_at(value, 1))
            .map(str::to_owned),
        unit,
        style,
        in_bom: yes_flag(header, "in_bom", true),
        on_board: yes_flag(header, "on_board", true),
        power: child(header, "power").is_some() || has_atom(header, "power"),
        records,
    })
}

pub(crate) fn selected_subsymbol(
    sub_unit: u32,
    sub_style: u32,
    unit: Option<u32>,
    style: u32,
) -> bool {
    let style_matches = sub_style == 0 || sub_style == style || (style == 0 && sub_style == 1);
    let unit_matches = unit.is_none_or(|requested| sub_unit == 0 || sub_unit == requested);
    style_matches && unit_matches
}

pub(crate) fn subsymbol_identity(name: &str) -> (u32, u32) {
    let mut suffix = name.rsplitn(3, '_');
    let style = suffix.next().and_then(|value| value.parse().ok());
    let unit = suffix.next().and_then(|value| value.parse().ok());
    match (unit, style) {
        (Some(unit), Some(style)) => (unit, style),
        _ => (1, 0),
    }
}

#[derive(Clone, Copy)]
struct SubsymbolContext<'a> {
    max_operations: usize,
    max_points: usize,
    position: Position,
    settings: SymbolTextSettings,
    text_variables: &'a SymbolTextVariables,
}

fn convert_subsymbol(
    form: &Sexp,
    context: SubsymbolContext<'_>,
    point_count: &mut usize,
    text_budget: &mut SymbolTextBudget,
) -> Result<Vec<PlotterOperation>, Error> {
    let SubsymbolContext {
        max_operations,
        max_points,
        position,
        settings,
        text_variables,
    } = context;
    let mut fills = Vec::new();
    let mut outlines = Vec::new();
    for head in [
        "rectangle",
        "circle",
        "arc",
        "polyline",
        "bezier",
        "ellipse",
        "ellipse_arc",
    ] {
        for shape in children(form, head) {
            for operation in convert_shape(shape, head, max_points, point_count, position)? {
                let (fill, outline) = split_filled_outline(operation);
                push_operation(&mut fills, fill, max_operations)?;
                if let Some(outline) = outline {
                    push_operation(&mut outlines, outline, max_operations)?;
                }
            }
        }
    }
    for text in children(form, "text") {
        if let Some(operation) = body_text_operation(text, text_variables, text_budget, position)? {
            push_operation(&mut fills, operation, max_operations)?;
        }
    }
    for pin in children(form, "pin") {
        for operation in pin_operations(pin, max_points, point_count, position)? {
            push_operation(&mut fills, operation, max_operations)?;
        }
        for operation in pin_text_operations(pin, settings, None, text_budget, position)? {
            push_operation(&mut fills, operation, max_operations)?;
        }
    }
    fills.extend(outlines);
    Ok(fills)
}

pub(crate) fn convert_shape(
    form: &Sexp,
    head: &str,
    max_points: usize,
    point_count: &mut usize,
    position: Position,
) -> Result<Vec<PlotterOperation>, Error> {
    let stroke = stroke_spec(form, head == "polyline", position)?;
    let mut fill = fill_spec(form, position)?;
    if fill.kind == PlotterFill::FilledShape && fill.color.is_none() {
        fill.color = Some(stroke.color.clone());
    }
    let operations = match head {
        "rectangle" => vec![rectangle(form, stroke, fill, position)?],
        "circle" => vec![circle(form, stroke, fill, position)?],
        "arc" => arc_shapes(form, stroke, fill, position)?,
        "polyline" => polyline_shapes(form, stroke, fill, max_points, point_count, position)?,
        "bezier" => bezier_shapes(form, stroke, fill, max_points, point_count, position)?,
        "ellipse" => ellipse_shapes(form, stroke, fill, false, max_points, point_count, position)?,
        "ellipse_arc" => {
            ellipse_shapes(form, stroke, fill, true, max_points, point_count, position)?
        }
        _ => Vec::new(),
    };
    Ok(operations)
}

#[derive(Clone, Debug)]
struct StrokeSpec {
    width_nm: i64,
    color: String,
    style: PlotterLineStyle,
}

#[derive(Clone, Debug)]
struct FillSpec {
    kind: PlotterFill,
    color: Option<String>,
}

fn stroke_spec(form: &Sexp, polyline: bool, position: Position) -> Result<StrokeSpec, Error> {
    let stroke = child(form, "stroke");
    let width = stroke
        .and_then(|value| child(value, "width"))
        .map_or(Ok(0.0), |value| numeric_at(value, 1, position))?;
    let default_width = if polyline {
        DEFAULT_POLYLINE_WIDTH_NM
    } else {
        DEFAULT_BODY_WIDTH_NM
    };
    let width_nm = if width < 0.0 {
        0
    } else if width == 0.0 {
        default_width.max(MIN_PLOT_WIDTH_NM)
    } else {
        mm_to_nm(width)?.max(MIN_PLOT_WIDTH_NM)
    };
    let style = match stroke
        .and_then(|value| child(value, "type"))
        .and_then(|value| value_at(value, 1))
        .unwrap_or("default")
    {
        "default" => PlotterLineStyle::Default,
        "solid" => PlotterLineStyle::Solid,
        "dash" => PlotterLineStyle::Dash,
        "dot" => PlotterLineStyle::Dot,
        "dash_dot" => PlotterLineStyle::DashDot,
        "dash_dot_dot" => PlotterLineStyle::DashDotDot,
        _ => return Err(model_error("Unsupported symbol stroke type", position)),
    };
    Ok(StrokeSpec {
        width_nm,
        color: color(stroke.and_then(|value| child(value, "color")), position)?
            .unwrap_or_else(|| DEVICE_COLOR.to_owned()),
        style,
    })
}

fn fill_spec(form: &Sexp, position: Position) -> Result<FillSpec, Error> {
    let fill = child(form, "fill");
    let kind = match fill
        .and_then(|value| child(value, "type"))
        .and_then(|value| value_at(value, 1))
        .unwrap_or("none")
    {
        "outline" => PlotterFill::FilledShape,
        "background" => PlotterFill::FilledWithBackgroundBodyColor,
        "color" => PlotterFill::FilledWithColor,
        "hatch" => PlotterFill::Hatch,
        "reverse_hatch" => PlotterFill::ReverseHatch,
        "cross_hatch" => PlotterFill::CrossHatch,
        _ => PlotterFill::NoFill,
    };
    let explicit = color(fill.and_then(|value| child(value, "color")), position)?;
    let color = explicit.or_else(|| match kind {
        PlotterFill::FilledWithBackgroundBodyColor => Some(DEVICE_BACKGROUND_COLOR.to_owned()),
        PlotterFill::FilledWithColor => Some(DEVICE_COLOR.to_owned()),
        _ => None,
    });
    Ok(FillSpec { kind, color })
}

fn rectangle(
    form: &Sexp,
    stroke: StrokeSpec,
    fill: FillSpec,
    position: Position,
) -> Result<PlotterOperation, Error> {
    let start = required_child(form, "start", position)?;
    let end = required_child(form, "end", position)?;
    Ok(PlotterOperation::Rect(PlotterRect {
        x1: coordinate(start, 1, false, position)?,
        y1: coordinate(start, 2, true, position)?,
        x2: coordinate(end, 1, false, position)?,
        y2: coordinate(end, 2, true, position)?,
        fill: fill.kind,
        width_nm: stroke.width_nm,
        corner_radius_nm: 0,
        layer: None,
        stroke_color: Some(stroke.color),
        fill_color: fill.color,
        line_style: Some(stroke.style),
    }))
}

fn circle(
    form: &Sexp,
    stroke: StrokeSpec,
    fill: FillSpec,
    position: Position,
) -> Result<PlotterOperation, Error> {
    let center = required_child(form, "center", position)?;
    let radius = required_child(form, "radius", position)?;
    Ok(PlotterOperation::Circle(PlotterCircle {
        cx: coordinate(center, 1, false, position)?,
        cy: coordinate(center, 2, true, position)?,
        diameter_nm: mm_to_nm(numeric_at(radius, 1, position)? * 2.0)?,
        fill: fill.kind,
        width_nm: stroke.width_nm,
        layer: None,
        role: None,
        layers: Vec::new(),
        mask_margin_nm: None,
        pad_size_x_nm: None,
        pad_size_y_nm: None,
        stroke_color: Some(stroke.color),
        fill_color: fill.color,
        line_style: Some(stroke.style),
    }))
}

fn arc_shapes(
    form: &Sexp,
    stroke: StrokeSpec,
    fill: FillSpec,
    position: Position,
) -> Result<Vec<PlotterOperation>, Error> {
    let start = required_child(form, "start", position)?;
    let end = required_child(form, "end", position)?;
    let [start, mid, end] = if let Some(mid) = child(form, "mid") {
        [
            point(start, position)?,
            point(mid, position)?,
            point(end, position)?,
        ]
    } else {
        legacy_arc(
            form,
            point(start, position)?,
            point(end, position)?,
            position,
        )?
    };
    let (start_shape, end_shape) = crate::line_ending::parse_line_endings_from_form(form);
    if crate::line_ending::has_active_endings(start_shape.as_ref(), end_shape.as_ref()) {
        let s_mm = [start[0] as f64 / 1_000_000.0, start[1] as f64 / 1_000_000.0];
        let m_mm = [mid[0] as f64 / 1_000_000.0, mid[1] as f64 / 1_000_000.0];
        let e_mm = [end[0] as f64 / 1_000_000.0, end[1] as f64 / 1_000_000.0];
        let lw_mm = stroke.width_nm as f64 / 1_000_000.0;
        let (short, st, et) = crate::line_ending::arc_tangents_and_shortened(
            s_mm,
            m_mm,
            e_mm,
            start_shape.as_ref(),
            end_shape.as_ref(),
            lw_mm,
        );
        let mut ops = Vec::new();
        if let Some((sh_s, sh_m, sh_e)) = short {
            ops.push(PlotterOperation::ArcThreePoint(ArcThreePoint {
                start_x: mm_to_nm(sh_s[0])?,
                start_y: mm_to_nm(sh_s[1])?,
                mid_x: mm_to_nm(sh_m[0])?,
                mid_y: mm_to_nm(sh_m[1])?,
                end_x: mm_to_nm(sh_e[0])?,
                end_y: mm_to_nm(sh_e[1])?,
                fill: fill.kind,
                width_nm: stroke.width_nm,
                layer: None,
                stroke_color: Some(stroke.color.clone()),
                fill_color: fill.color,
                line_style: Some(stroke.style),
            }));
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            s_mm,
            st,
            start_shape.as_ref(),
            lw_mm,
            None,
            Some(stroke.color.clone()),
        ) {
            ops.push(op);
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            e_mm,
            et,
            end_shape.as_ref(),
            lw_mm,
            None,
            Some(stroke.color),
        ) {
            ops.push(op);
        }
        return Ok(ops);
    }
    Ok(vec![PlotterOperation::ArcThreePoint(ArcThreePoint {
        start_x: start[0],
        start_y: start[1],
        mid_x: mid[0],
        mid_y: mid[1],
        end_x: end[0],
        end_y: end[1],
        fill: fill.kind,
        width_nm: stroke.width_nm,
        layer: None,
        stroke_color: Some(stroke.color),
        fill_color: fill.color,
        line_style: Some(stroke.style),
    })])
}

fn polyline_shapes(
    form: &Sexp,
    stroke: StrokeSpec,
    fill: FillSpec,
    max_points: usize,
    point_count: &mut usize,
    position: Position,
) -> Result<Vec<PlotterOperation>, Error> {
    let points = crate::ellipse_math::normalize_filled_polyline_points(
        points(form, max_points, point_count, position)?,
        fill.kind != PlotterFill::NoFill,
    );
    let (start_shape, end_shape) = crate::line_ending::parse_line_endings_from_form(form);
    let raw_mm: Vec<[f64; 2]> = points
        .iter()
        .map(|[x, y]| [*x as f64 / 1_000_000.0, *y as f64 / 1_000_000.0])
        .collect();
    if crate::line_ending::has_active_endings(start_shape.as_ref(), end_shape.as_ref())
        && let Some((st, et)) = crate::line_ending::polyline_tangents(&raw_mm)
    {
        let lw_mm = stroke.width_nm as f64 / 1_000_000.0;
        let mut ops = Vec::new();
        if let Some(short) = crate::line_ending::shorten_polyline_mm(
            &raw_mm,
            start_shape.as_ref(),
            end_shape.as_ref(),
            lw_mm,
        ) && short.len() >= 2
        {
            let short_nm = short
                .into_iter()
                .map(|[x, y]| Ok([mm_to_nm(x)?, mm_to_nm(y)?]))
                .collect::<Result<Vec<_>, Error>>()?;
            ops.push(PlotterOperation::PlotPoly(PlotterPoly {
                points: short_nm,
                fill: fill.kind,
                width_nm: stroke.width_nm,
                layer: None,
                stroke_color: Some(stroke.color.clone()),
                fill_color: fill.color,
                line_style: Some(stroke.style),
            }));
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            raw_mm[0],
            st,
            start_shape.as_ref(),
            lw_mm,
            None,
            Some(stroke.color.clone()),
        ) {
            ops.push(op);
        }
        if let Some(op) = crate::line_ending::ending_plot_poly_op(
            raw_mm[raw_mm.len() - 1],
            et,
            end_shape.as_ref(),
            lw_mm,
            None,
            Some(stroke.color),
        ) {
            ops.push(op);
        }
        return Ok(ops);
    }
    Ok(vec![PlotterOperation::PlotPoly(PlotterPoly {
        points,
        fill: fill.kind,
        width_nm: stroke.width_nm,
        layer: None,
        stroke_color: Some(stroke.color),
        fill_color: fill.color,
        line_style: Some(stroke.style),
    })])
}

fn bezier_shapes(
    form: &Sexp,
    stroke: StrokeSpec,
    fill: FillSpec,
    max_points: usize,
    point_count: &mut usize,
    position: Position,
) -> Result<Vec<PlotterOperation>, Error> {
    let points = points(form, max_points, point_count, position)?;
    if let [start, ctrl1, ctrl2, end] = points.as_slice() {
        let (start_shape, end_shape) = crate::line_ending::parse_line_endings_from_form(form);
        if crate::line_ending::has_active_endings(start_shape.as_ref(), end_shape.as_ref()) {
            let raw_mm = [
                [start[0] as f64 / 1_000_000.0, start[1] as f64 / 1_000_000.0],
                [ctrl1[0] as f64 / 1_000_000.0, ctrl1[1] as f64 / 1_000_000.0],
                [ctrl2[0] as f64 / 1_000_000.0, ctrl2[1] as f64 / 1_000_000.0],
                [end[0] as f64 / 1_000_000.0, end[1] as f64 / 1_000_000.0],
            ];
            let lw_mm = stroke.width_nm as f64 / 1_000_000.0;
            let (short, st, et) = crate::line_ending::bezier_tangents_and_shortened(
                raw_mm,
                start_shape.as_ref(),
                end_shape.as_ref(),
                lw_mm,
            );
            let mut ops = Vec::new();
            if let Some(sub) = short {
                ops.push(PlotterOperation::BezierCurve(BezierCurve {
                    start_x: mm_to_nm(sub[0][0])?,
                    start_y: mm_to_nm(sub[0][1])?,
                    ctrl1_x: mm_to_nm(sub[1][0])?,
                    ctrl1_y: mm_to_nm(sub[1][1])?,
                    ctrl2_x: mm_to_nm(sub[2][0])?,
                    ctrl2_y: mm_to_nm(sub[2][1])?,
                    end_x: mm_to_nm(sub[3][0])?,
                    end_y: mm_to_nm(sub[3][1])?,
                    width_nm: stroke.width_nm,
                    tolerance_nm: 0,
                    layer: None,
                    stroke_color: Some(stroke.color.clone()),
                    line_style: Some(stroke.style),
                }));
            }
            if let Some(op) = crate::line_ending::ending_plot_poly_op(
                raw_mm[0],
                st,
                start_shape.as_ref(),
                lw_mm,
                None,
                Some(stroke.color.clone()),
            ) {
                ops.push(op);
            }
            if let Some(op) = crate::line_ending::ending_plot_poly_op(
                raw_mm[3],
                et,
                end_shape.as_ref(),
                lw_mm,
                None,
                Some(stroke.color),
            ) {
                ops.push(op);
            }
            return Ok(ops);
        }
        return Ok(vec![PlotterOperation::BezierCurve(BezierCurve {
            start_x: start[0],
            start_y: start[1],
            ctrl1_x: ctrl1[0],
            ctrl1_y: ctrl1[1],
            ctrl2_x: ctrl2[0],
            ctrl2_y: ctrl2[1],
            end_x: end[0],
            end_y: end[1],
            width_nm: stroke.width_nm,
            tolerance_nm: 0,
            layer: None,
            stroke_color: Some(stroke.color),
            line_style: Some(stroke.style),
        })]);
    }
    if points.len() < 2 {
        return Ok(Vec::new());
    }
    Ok(vec![PlotterOperation::PlotPoly(PlotterPoly {
        points,
        fill: fill.kind,
        width_nm: stroke.width_nm,
        layer: None,
        stroke_color: Some(stroke.color),
        fill_color: fill.color,
        line_style: Some(stroke.style),
    })])
}

#[allow(
    clippy::too_many_arguments,
    reason = "symbol shape converter carries shared stroke, fill, arc flag, and point budget"
)]
fn ellipse_shapes(
    form: &Sexp,
    stroke: StrokeSpec,
    fill: FillSpec,
    is_arc: bool,
    _max_points: usize,
    point_count: &mut usize,
    position: Position,
) -> Result<Vec<PlotterOperation>, Error> {
    let center = required_child(form, "center", position)?;
    let cx = numeric_at(center, 1, position)?;
    // KiCad symbol center is Y-up; IR is Y-down. Angles are NOT negated.
    let cy = -numeric_at(center, 2, position)?;
    let major_r = child(form, "major_radius")
        .map(|v| numeric_at(v, 1, position))
        .transpose()?
        .unwrap_or(0.0);
    let minor_r = child(form, "minor_radius")
        .map(|v| numeric_at(v, 1, position))
        .transpose()?
        .unwrap_or(0.0);
    let rot_deg = child(form, "rotation_angle")
        .map(|v| numeric_at(v, 1, position))
        .transpose()?
        .unwrap_or(0.0);
    let (start_deg, end_deg) = if is_arc {
        (
            Some(
                child(form, "start_angle")
                    .map(|v| numeric_at(v, 1, position))
                    .transpose()?
                    .unwrap_or(0.0),
            ),
            Some(
                child(form, "end_angle")
                    .map(|v| numeric_at(v, 1, position))
                    .transpose()?
                    .unwrap_or(90.0),
            ),
        )
    } else {
        (None, None)
    };
    let pts_mm = crate::ellipse_math::sample_ellipse_points_mm(
        cx, cy, major_r, minor_r, rot_deg, start_deg, end_deg, 0.01, 48,
    );
    if pts_mm.len() < 2 {
        return Ok(Vec::new());
    }
    *point_count = point_count.saturating_add(pts_mm.len());
    let (start_shape, end_shape) = crate::line_ending::parse_line_endings_from_form(form);
    crate::ellipse_math::ellipse_points_to_plotter_ops(
        &pts_mm,
        is_arc,
        start_shape.as_ref(),
        end_shape.as_ref(),
        &crate::ellipse_math::EllipsePolyStyle {
            fill: fill.kind,
            width_nm: stroke.width_nm,
            layer: None,
            stroke_color: Some(stroke.color),
            fill_color: fill.color,
            line_style: Some(stroke.style),
        },
    )
}

fn points(
    form: &Sexp,
    _max_points: usize,
    point_count: &mut usize,
    position: Position,
) -> Result<Vec<[i64; 2]>, Error> {
    let pts = required_child(form, "pts", position)?;
    let mut output = Vec::new();
    for point in children(pts, "xy") {
        *point_count = point_count.saturating_add(1);
        output.push([
            coordinate(point, 1, false, position)?,
            coordinate(point, 2, true, position)?,
        ]);
    }
    Ok(output)
}

pub(crate) fn split_filled_outline(
    mut operation: PlotterOperation,
) -> (PlotterOperation, Option<PlotterOperation>) {
    let fill = operation_fill(&operation);
    if matches!(
        fill,
        None | Some(PlotterFill::NoFill | PlotterFill::FilledShape)
    ) {
        return (operation, None);
    }
    let mut outline = operation.clone();
    set_fill_pass(&mut operation);
    set_outline_pass(&mut outline);
    (operation, Some(outline))
}

fn operation_fill(operation: &PlotterOperation) -> Option<PlotterFill> {
    match operation {
        PlotterOperation::ArcThreePoint(value) => Some(value.fill),
        PlotterOperation::Circle(value) => Some(value.fill),
        PlotterOperation::Rect(value) => Some(value.fill),
        PlotterOperation::PlotPoly(value) => Some(value.fill),
        _ => None,
    }
}

fn set_fill_pass(operation: &mut PlotterOperation) {
    macro_rules! apply {
        ($value:ident) => {{
            $value.width_nm = 0;
            if let Some(color) = $value
                .fill_color
                .clone()
                .or_else(|| $value.stroke_color.clone())
            {
                $value.stroke_color = Some(color.clone());
                $value.fill_color = Some(color);
            }
        }};
    }
    match operation {
        PlotterOperation::ArcThreePoint(value) => apply!(value),
        PlotterOperation::Circle(value) => apply!(value),
        PlotterOperation::Rect(value) => apply!(value),
        PlotterOperation::PlotPoly(value) => apply!(value),
        _ => {}
    }
}

fn set_outline_pass(operation: &mut PlotterOperation) {
    macro_rules! apply {
        ($value:ident) => {{
            $value.fill = PlotterFill::NoFill;
            $value.fill_color = None;
        }};
    }
    match operation {
        PlotterOperation::ArcThreePoint(value) => apply!(value),
        PlotterOperation::Circle(value) => apply!(value),
        PlotterOperation::Rect(value) => apply!(value),
        PlotterOperation::PlotPoly(value) => apply!(value),
        _ => {}
    }
}

fn push_operation(
    operations: &mut Vec<PlotterOperation>,
    operation: PlotterOperation,
    _max_operations: usize,
) -> Result<(), Error> {
    operations.push(operation);
    Ok(())
}

fn color(form: Option<&Sexp>, position: Position) -> Result<Option<String>, Error> {
    let Some(form) = form else { return Ok(None) };
    let r = color_channel(form, 1, position)?;
    let g = color_channel(form, 2, position)?;
    let b = color_channel(form, 3, position)?;
    let alpha = numeric_at(form, 4, position)?;
    if alpha <= 0.0 {
        return Ok(None);
    }
    let scaled = if alpha <= 1.0 { alpha * 255.0 } else { alpha };
    let a = scaled.clamp(0.0, 255.0).round_ties_even() as u8;
    Ok(Some(format!("#{r:02X}{g:02X}{b:02X}{a:02X}")))
}

fn color_channel(form: &Sexp, index: usize, position: Position) -> Result<u8, Error> {
    Ok(numeric_at(form, index, position)?.clamp(0.0, 255.0) as u8)
}

/// One `(xy ...)`-style point in KiCad's internal Y-down orientation.
fn point(form: &Sexp, position: Position) -> Result<[i64; 2], Error> {
    Ok([
        coordinate(form, 1, false, position)?,
        coordinate(form, 2, true, position)?,
    ])
}

/// Start, mid and end of an arc stored the pre-7.0 way, as
/// `(radius (at cx cy) (length r) (angles a1 a2))` with no mid point.
/// KiCad keeps the center, swaps the stored ends, and swaps them back when the
/// arc would exceed 180 degrees; the mid point sits half way along the sweep
/// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:1766-1792;
/// common/eda_shape.cpp:1346-1372).
fn legacy_arc(
    form: &Sexp,
    start: [i64; 2],
    end: [i64; 2],
    position: Position,
) -> Result<[[i64; 2]; 3], Error> {
    let radius = required_child(form, "radius", position)?;
    let center = point(required_child(radius, "at", position)?, position)?;
    let sweep = |from: [i64; 2], to: [i64; 2]| {
        let angle = |value: [i64; 2]| {
            ((value[1] - center[1]) as f64)
                .atan2((value[0] - center[0]) as f64)
                .to_degrees()
                .rem_euclid(360.0)
        };
        let first = angle(from);
        let mut last = angle(to);
        if last == first {
            last = first + 360.0;
        }
        while last < first {
            last += 360.0;
        }
        (first, last - first)
    };
    let (mut arc_start, mut arc_end) = (end, start);
    let (mut first, mut span) = sweep(arc_start, arc_end);
    if span > 180.0 {
        (arc_start, arc_end) = (start, end);
        (first, span) = sweep(arc_start, arc_end);
    }
    let radius = ((arc_start[0] - center[0]) as f64).hypot((arc_start[1] - center[1]) as f64);
    let middle = (first + span / 2.0).to_radians();
    let mid = [
        center[0] + (radius * middle.cos()).round() as i64,
        center[1] + (radius * middle.sin()).round() as i64,
    ];
    Ok([arc_start, mid, arc_end])
}

fn coordinate(form: &Sexp, index: usize, flip_y: bool, position: Position) -> Result<i64, Error> {
    let value = numeric_at(form, index, position)?;
    mm_to_nm(if flip_y { -value } else { value })
}

fn mm_to_nm(value: f64) -> Result<i64, Error> {
    let scaled = value * 1_000_000.0;
    if !scaled.is_finite() || !(-JS_SAFE_MAX..=JS_SAFE_MAX).contains(&scaled) {
        return Err(model_error(
            "Symbol coordinate exceeds JavaScript safe-integer range",
            Position::START,
        ));
    }
    Ok(scaled.round_ties_even() as i64)
}

fn yes_flag(form: &Sexp, head: &str, default: bool) -> bool {
    child(form, head)
        .and_then(|value| value_at(value, 1))
        .map_or(default, |value| value == "yes")
}

fn has_atom(form: &Sexp, expected: &str) -> bool {
    list(form).is_some_and(|values| values.iter().any(|value| text(value) == Some(expected)))
}

fn required_child<'a>(form: &'a Sexp, head: &str, position: Position) -> Result<&'a Sexp, Error> {
    child(form, head)
        .ok_or_else(|| model_error("Required symbol geometry form is missing", position))
}

fn children<'a>(form: &'a Sexp, head: &'a str) -> impl Iterator<Item = &'a Sexp> + 'a {
    list(form).into_iter().flatten().filter(move |candidate| {
        list(candidate)
            .and_then(|values| values.first())
            .and_then(text)
            == Some(head)
    })
}

fn child<'a>(form: &'a Sexp, head: &str) -> Option<&'a Sexp> {
    list(form)?.iter().find(|candidate| {
        list(candidate)
            .and_then(|values| values.first())
            .and_then(text)
            == Some(head)
    })
}

fn list(form: &Sexp) -> Option<&[Sexp]> {
    match form {
        Sexp::List(values) => Some(values),
        _ => None,
    }
}

fn text(value: &Sexp) -> Option<&str> {
    match value {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value),
        _ => None,
    }
}

fn value_at(form: &Sexp, index: usize) -> Option<&str> {
    list(form)?.get(index).and_then(text)
}

fn numeric_at(form: &Sexp, index: usize, position: Position) -> Result<f64, Error> {
    let value = list(form)
        .and_then(|values| values.get(index))
        .ok_or_else(|| model_error("Expected numeric symbol value", position))?;
    let number = match value {
        Sexp::Integer(value) => *value as f64,
        Sexp::Float(value) => *value,
        Sexp::Atom(value) => value
            .parse()
            .map_err(|_| model_error("Expected numeric symbol value", position))?,
        _ => return Err(model_error("Expected numeric symbol value", position)),
    };
    if !number.is_finite() {
        return Err(model_error("Symbol numeric value must be finite", position));
    }
    Ok(number)
}

fn rebase_error(mut error: Error, span: &FormSpan) -> Error {
    if let Some(position) = error.position {
        error.position = Some(Position {
            offset: span.start.offset.saturating_add(position.offset),
            line: span
                .start
                .line
                .saturating_add(position.line.saturating_sub(1)),
            column: if position.line == 1 {
                span.start
                    .column
                    .saturating_add(position.column.saturating_sub(1))
            } else {
                position.column
            },
        });
    }
    error
}

fn model_error(message: &'static str, position: Position) -> Error {
    Error::at(
        ErrorPhase::Tree,
        ErrorKind::UnexpectedToken,
        message,
        position,
    )
}
