//! Bounded native schematic Plotter-IR foundation.
//!
//! The plotting decoder intentionally reads exact source millimetres instead
//! of reusing the connectivity model's 100 nm grid. Project variables, page
//! context, and worksheet bytes are explicit sidecars;
//! this module performs no filesystem discovery.

mod annotation_render;
mod graphic_render;
mod hatch;
pub(crate) mod image_decode;
pub(crate) mod owned;
mod sheet_render;
mod symbol_render;
mod table_render;
mod text_metrics;
mod worksheet_render;

use crate::plotter_ir::{ensure_javascript_safe_integer, mm_to_nm};
use crate::plotter_text_cache::{PlotterTextCacheResources, PlotterTextCacheSession};
use crate::plotter_types::{
    PlotterCircle, PlotterFill, PlotterImage, PlotterLineStyle, PlotterOperation, PlotterPoly,
    PlotterText, ThickSegment,
};
use crate::schematic_diagnostics::{KiCadDiagnostic, KiCadDiagnosticCode};
use crate::sexpr::{Error, ErrorKind, ErrorPhase, Position, Sexp, parse};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use annotation_render::{annotation_variables, append_annotation_records};
use graphic_render::{append_graphic_records, append_image_records, append_rule_area_records};
use sheet_render::append_sheet_records;
use symbol_render::append_symbol_records;
use table_render::append_table_records;
use worksheet_render::drawing_sheet_operations;

const DEFAULT_VERSION: i64 = 20_260_306;
const DEFAULT_GENERATOR: &str = "eeschema";
const DEFAULT_GENERATOR_VERSION: &str = "10.0";
pub(super) const DEFAULT_KICAD_VERSION_TEXT: &str = "KiCad E.D.A. 10.0.8";
const MIN_PLOT_PEN_WIDTH_NM: i64 = 84_700;
const DEFAULT_WIRE_WIDTH_MM: f64 = 0.1524;
const DEFAULT_BUS_WIDTH_MM: f64 = 0.3048;
const DEFAULT_JUNCTION_DIAMETER_MM: f64 = 0.9144;
const DEFAULT_NO_CONNECT_HALF_MM: f64 = 0.6096;
const WIRE_COLOR: &str = "#009600FF";
const BUS_COLOR: &str = "#000084FF";
const JUNCTION_COLOR: &str = "#009600FF";
const NO_CONNECT_COLOR: &str = "#000084FF";

/// Opt-in successful-build timings for the bounded schematic Plotter-IR path.
/// Normal builders do not read a clock.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SchematicPlotBuildProfile {
    pub validate_source_parse_ns: u64,
    pub select_and_collect_inputs_ns: u64,
    pub worksheet_header_ns: u64,
    pub connectivity_ns: u64,
    pub text_resource_setup_ns: u64,
    pub annotations_ns: u64,
    pub graphics_and_rule_areas_ns: u64,
    pub images_ns: u64,
    pub tables_ns: u64,
    pub symbols_ns: u64,
    pub sheets_ns: u64,
}

/// Effective project drawing settings supplied by the caller. The transport
/// adapter owns conversion from KiCad's project-file mil representation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchematicDrawingSettings {
    pub text_offset_ratio: f64,
    pub default_line_width_nm: i64,
}

impl Default for SchematicDrawingSettings {
    fn default() -> Self {
        Self {
            text_offset_ratio: 0.15,
            default_line_width_nm: 152_400,
        }
    }
}

/// Caller-supplied project variables. Later duplicate names overwrite earlier
/// ones, matching JSON object semantics.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SchematicPlotVariables {
    values: BTreeMap<String, String>,
}

impl SchematicPlotVariables {
    pub fn from_entries<N, V>(entries: impl IntoIterator<Item = (N, V)>) -> Self
    where
        N: Into<String>,
        V: Into<String>,
    {
        Self {
            values: entries
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }
}

/// Explicit page and project sidecars. `worksheet_source`, when present, is
/// the already-selected, decompressed worksheet file; absence uses KiCad's
/// built-in default drawing sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicPlotContext {
    pub source_path: Option<String>,
    pub document_id: Option<String>,
    pub sheet_index: usize,
    pub sheet_count: usize,
    pub sheet_path: String,
    /// KiCad UUID occurrence path used to select instance-specific references.
    pub sheet_instance_path: String,
    pub sheet_name: String,
    pub project_variables: SchematicPlotVariables,
    pub worksheet_source: Option<Vec<u8>>,
}

impl Default for SchematicPlotContext {
    fn default() -> Self {
        Self {
            source_path: None,
            document_id: None,
            sheet_index: 1,
            sheet_count: 1,
            sheet_path: "/".to_owned(),
            sheet_instance_path: "/".to_owned(),
            sheet_name: String::new(),
            project_variables: SchematicPlotVariables::default(),
            worksheet_source: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SchematicCanvas {
    pub width_nm: i64,
    pub height_nm: i64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SchematicTitleBlock {
    pub title: String,
    pub date: String,
    pub revision: String,
    pub company: String,
    pub comments: BTreeMap<i64, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicSheetHeaderRecord {
    pub uuid: String,
    pub paper_size: String,
    pub paper_width_mm: Option<f64>,
    pub paper_height_mm: Option<f64>,
    pub paper_portrait: bool,
    pub sheet_width_nm: i64,
    pub sheet_height_nm: i64,
    pub version: i64,
    pub generator: String,
    pub generator_version: String,
    pub title_block: Option<SchematicTitleBlock>,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicConnectivityRecordKind {
    Wire,
    Bus,
    BusEntry,
    Junction,
    NoConnect,
}

impl SchematicConnectivityRecordKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wire => "wire",
            Self::Bus => "bus",
            Self::BusEntry => "bus_entry",
            Self::Junction => "junction",
            Self::NoConnect => "no_connect",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicConnectivityRecord {
    pub uuid: String,
    pub kind: SchematicConnectivityRecordKind,
    /// Distinguishes no authored junction color from an authored transparent
    /// color, whose normalized value is `None` but whose extra is present.
    pub junction_color_authored: bool,
    pub junction_color: Option<String>,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicAnnotationRecordKind {
    Label,
    GlobalLabel,
    HierarchicalLabel,
    NetclassFlag,
    Text,
    TextBox,
}

impl SchematicAnnotationRecordKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Label => "label",
            Self::GlobalLabel => "global_label",
            Self::HierarchicalLabel => "hierarchical_label",
            Self::NetclassFlag => "netclass_flag",
            Self::Text => "text",
            Self::TextBox => "text_box",
        }
    }
}

/// Annotation extras are optional only where the corresponding strict record
/// kind does not carry them. Producers populate every required field.
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicAnnotationRecord {
    pub uuid: String,
    pub kind: SchematicAnnotationRecordKind,
    pub object_id: String,
    pub text: Option<String>,
    pub shape: Option<String>,
    pub at_x_nm: Option<i64>,
    pub at_y_nm: Option<i64>,
    pub length_nm: Option<i64>,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicGraphicRecordKind {
    GraphicPolyline,
    GraphicArc,
    GraphicCircle,
    GraphicRectangle,
    GraphicBezier,
}

impl SchematicGraphicRecordKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GraphicPolyline => "graphic_polyline",
            Self::GraphicArc => "graphic_arc",
            Self::GraphicCircle => "graphic_circle",
            Self::GraphicRectangle => "graphic_rectangle",
            Self::GraphicBezier => "graphic_bezier",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicGraphicRecord {
    pub uuid: String,
    pub kind: SchematicGraphicRecordKind,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SchematicRuleAreaShape {
    Polyline,
    Rectangle,
    Arc,
    Circle,
    Bezier,
}

impl SchematicRuleAreaShape {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Polyline => "polyline",
            Self::Rectangle => "rectangle",
            Self::Arc => "arc",
            Self::Circle => "circle",
            Self::Bezier => "bezier",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicRuleAreaRecord {
    pub uuid: String,
    pub shape: SchematicRuleAreaShape,
    pub locked: bool,
    pub exclude_from_sim: bool,
    pub in_bom: bool,
    pub on_board: bool,
    pub dnp: bool,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicImageRecord {
    pub uuid: String,
    pub scale: f64,
    pub image_format: String,
    pub width_nm: i64,
    pub height_nm: i64,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicTableRecord {
    pub uuid: String,
    pub cell_count: usize,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicSymbolInstanceRecord {
    pub uuid: String,
    pub lib_id: String,
    pub lib_name: String,
    pub reference: String,
    pub at_x_nm: i64,
    pub at_y_nm: i64,
    pub at_angle_deg: f64,
    pub mirror: Option<String>,
    pub unit: u32,
    pub convert: u32,
    pub in_bom: bool,
    pub on_board: bool,
    pub dnp: bool,
    pub exclude_from_sim: bool,
    pub in_pos_files: bool,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicSymbolOverplotRecord {
    pub uuid: String,
    pub source_symbol_uuid: String,
    pub lib_id: String,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicSheetRecord {
    pub uuid: String,
    pub sheet_name: String,
    pub sheet_file: String,
    pub at_x_nm: i64,
    pub at_y_nm: i64,
    pub size_x_nm: i64,
    pub size_y_nm: i64,
    pub dnp: bool,
    pub operations: Vec<SchematicPlotOperation>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SchematicSymbolPinAttrs {
    pub primitive: String,
    pub object_type: String,
    pub pin: String,
    pub symbol_uuid: String,
    pub designator: String,
    pub lib_pin_uuid: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicSymbolPinBlock {
    pub label: String,
    pub data_uuid: String,
    pub object_id: String,
    pub extra_attrs: SchematicSymbolPinAttrs,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SchematicSheetPinAttrs {
    pub primitive: String,
    pub object_type: String,
    pub sheet_uuid: String,
    pub sheet_name: String,
    pub sheet_file: String,
    pub pin: String,
    pub pin_name: String,
    pub shape: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicSheetPinBlock {
    pub label: String,
    pub data_uuid: String,
    pub object_id: String,
    pub extra_attrs: SchematicSheetPinAttrs,
}

/// Schematic-only Text wrapper for operation-local hyperlink context without
/// broadening established producer-neutral Text payloads.
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicTextOperation {
    pub text: PlotterText,
    pub hyperlink_href: Option<String>,
}

/// Schematic-only styled segment used by directive/netclass flag markers.
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicStyledThickSegment {
    pub segment: ThickSegment,
    pub stroke_color: String,
}

/// Schematic plotting extends the shared vector vocabulary with worksheet
/// raster placement without changing the established board/footprint ABI.
#[derive(Clone, Debug, PartialEq)]
pub enum SchematicPlotOperation {
    Plotter(PlotterOperation),
    PlotImage(PlotterImage),
    Text(SchematicTextOperation),
    StyledThickSegment(SchematicStyledThickSegment),
    StartSymbolPinBlock(SchematicSymbolPinBlock),
    StartSheetPinBlock(SchematicSheetPinBlock),
    EndBlock,
}

impl From<PlotterOperation> for SchematicPlotOperation {
    fn from(value: PlotterOperation) -> Self {
        Self::Plotter(value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SchematicPlotRecord {
    SheetHeader(SchematicSheetHeaderRecord),
    Connectivity(SchematicConnectivityRecord),
    Annotation(SchematicAnnotationRecord),
    Graphic(SchematicGraphicRecord),
    RuleArea(SchematicRuleAreaRecord),
    Image(SchematicImageRecord),
    Table(SchematicTableRecord),
    SymbolInstance(SchematicSymbolInstanceRecord),
    SymbolOverplot(SchematicSymbolOverplotRecord),
    Sheet(SchematicSheetRecord),
}

impl SchematicPlotRecord {
    pub fn operation_count(&self) -> usize {
        match self {
            Self::SheetHeader(record) => record.operations.len(),
            Self::Connectivity(record) => record.operations.len(),
            Self::Annotation(record) => record.operations.len(),
            Self::Graphic(record) => record.operations.len(),
            Self::RuleArea(record) => record.operations.len(),
            Self::Image(record) => record.operations.len(),
            Self::Table(record) => record.operations.len(),
            Self::SymbolInstance(record) => record.operations.len(),
            Self::SymbolOverplot(record) => record.operations.len(),
            Self::Sheet(record) => record.operations.len(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SchematicPlotDocument {
    pub source_path: Option<String>,
    pub document_id: String,
    pub canvas: SchematicCanvas,
    pub records: Vec<SchematicPlotRecord>,
}

#[derive(Default)]
struct CarrierSpans {
    wires: Vec<FormSpan>,
    buses: Vec<FormSpan>,
    bus_entries: Vec<FormSpan>,
    junctions: Vec<FormSpan>,
    no_connects: Vec<FormSpan>,
    labels: Vec<FormSpan>,
    global_labels: Vec<FormSpan>,
    hierarchical_labels: Vec<FormSpan>,
    netclass_flags: Vec<FormSpan>,
    texts: Vec<FormSpan>,
    text_boxes: Vec<FormSpan>,
    polylines: Vec<FormSpan>,
    arcs: Vec<FormSpan>,
    circles: Vec<FormSpan>,
    rectangles: Vec<FormSpan>,
    beziers: Vec<FormSpan>,
    ellipses: Vec<FormSpan>,
    ellipse_arcs: Vec<FormSpan>,
    rule_areas: Vec<FormSpan>,
    images: Vec<FormSpan>,
    tables: Vec<FormSpan>,
    lib_symbols: Option<FormSpan>,
    symbols: Vec<FormSpan>,
    sheets: Vec<FormSpan>,
}

struct SchematicBuildContext<'a, 'font> {
    source: &'a str,
    plot: &'a SchematicPlotContext,
    scope: SchematicPlotScope,
    drawing: Option<SchematicDrawingSettings>,
    text_resources: Option<&'a PlotterTextCacheResources<'font>>,
}

struct SchematicSourceInputs {
    version: i64,
    generator: String,
    generator_version: String,
    uuid: String,
    paper: Paper,
    title_block: Option<SchematicTitleBlock>,
    carriers: CarrierSpans,
}

struct SchematicHeaderBuild {
    header: SchematicSheetHeaderRecord,
    document_id: String,
    width_nm: i64,
    height_nm: i64,
    budget: PlotBudget,
}

struct ConnectivityPolylineStyle {
    kind: SchematicConnectivityRecordKind,
    default_width_mm: f64,
    default_color: &'static str,
}

pub(super) struct AnnotationSpans {
    labels: Vec<FormSpan>,
    global_labels: Vec<FormSpan>,
    hierarchical_labels: Vec<FormSpan>,
    netclass_flags: Vec<FormSpan>,
    texts: Vec<FormSpan>,
    text_boxes: Vec<FormSpan>,
}

pub(super) struct GraphicSpans {
    polylines: Vec<FormSpan>,
    arcs: Vec<FormSpan>,
    circles: Vec<FormSpan>,
    rectangles: Vec<FormSpan>,
    beziers: Vec<FormSpan>,
    ellipses: Vec<FormSpan>,
    ellipse_arcs: Vec<FormSpan>,
    rule_areas: Vec<FormSpan>,
    images: Vec<FormSpan>,
    tables: Vec<FormSpan>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum SchematicPlotScope {
    Foundation,
    Annotations,
    Graphics,
    Symbols,
    Sheets,
}

pub(crate) struct PlotBudget {
    owned: Option<owned::OwnedPlotCapture>,
    source_path: String,
    pub(crate) diagnostics: Vec<KiCadDiagnostic>,
    /// First object failure, returned by the strict document functions.
    first_error: Option<Error>,
}

/// Output lengths before one object is drawn, so a failure can be undone.
#[derive(Clone, Copy)]
pub(crate) struct ObjectMark {
    records: usize,
    bindings: usize,
}

impl PlotBudget {
    fn new() -> Self {
        Self {
            owned: None,
            source_path: String::new(),
            diagnostics: Vec::new(),
            first_error: None,
        }
    }

    pub(crate) fn mark(&self, records: &[SchematicPlotRecord]) -> ObjectMark {
        ObjectMark {
            records: records.len(),
            bindings: self
                .owned
                .as_ref()
                .map_or(0, |capture| capture.bindings.len()),
        }
    }

    /// Finish one object. A failure removes whatever the object emitted and
    /// leaves it out with an error diagnostic; the page continues.
    pub(crate) fn settle(
        &mut self,
        mark: ObjectMark,
        records: &mut Vec<SchematicPlotRecord>,
        result: Result<(), Error>,
        object: (&str, &FormSpan),
    ) {
        let Err(error) = result else {
            return;
        };
        records.truncate(mark.records);
        if let Some(capture) = self.owned.as_mut() {
            capture.bindings.truncate(mark.bindings);
        }
        let (source, span) = object;
        let kind = span.head.clone().unwrap_or_else(|| "object".to_owned());
        let message = format!("{kind} could not be drawn ({error}); it is left out");
        self.first_error.get_or_insert(error);
        let uuid = source
            .get(span.range.clone())
            .and_then(crate::schematic_diagnostics::direct_uuid);
        self.diagnostics.push(KiCadDiagnostic::new(
            KiCadDiagnosticCode::ObjectNotDrawn,
            self.source_path.clone(),
            kind.clone(),
            uuid,
            message,
        ));
    }
}

/// Produce the P5_060 page header and connectivity families from raw source.
pub fn schematic_plot_document(
    source: &str,
    context: &SchematicPlotContext,
) -> Result<SchematicPlotDocument, Error> {
    schematic_plot_document_impl(
        source,
        context,
        SchematicPlotScope::Foundation,
        None,
        None,
        None,
    )
}

/// Produce the P5_061 page foundation and annotation families. Drawing
/// settings and optional font bytes are explicit sidecars; core never reads a
/// project or discovers a platform font.
pub fn schematic_plot_document_with_annotations(
    source: &str,
    context: &SchematicPlotContext,
    drawing_settings: SchematicDrawingSettings,
    text_resources: Option<&PlotterTextCacheResources<'_>>,
) -> Result<SchematicPlotDocument, Error> {
    validate_drawing_settings(drawing_settings)?;
    schematic_plot_document_impl(
        source,
        context,
        SchematicPlotScope::Annotations,
        Some(drawing_settings),
        text_resources,
        None,
    )
}

/// Produce the complete P5_062 page foundation, annotations, graphics,
/// rule areas, embedded images, and tables. All project and font inputs are
/// explicit sidecars; core performs no path or platform-font discovery.
pub fn schematic_plot_document_with_graphics(
    source: &str,
    context: &SchematicPlotContext,
    drawing_settings: SchematicDrawingSettings,
    text_resources: Option<&PlotterTextCacheResources<'_>>,
) -> Result<SchematicPlotDocument, Error> {
    validate_drawing_settings(drawing_settings)?;
    schematic_plot_document_impl(
        source,
        context,
        SchematicPlotScope::Graphics,
        Some(drawing_settings),
        text_resources,
        None,
    )
}

/// Produce the complete P5_070 page through placed symbols and overlap
/// overplots. Embedded library data, occurrence selection, drawing settings,
/// project variables, and font bytes are all explicit source or sidecars.
pub fn schematic_plot_document_with_symbols(
    source: &str,
    context: &SchematicPlotContext,
    drawing_settings: SchematicDrawingSettings,
    text_resources: Option<&PlotterTextCacheResources<'_>>,
) -> Result<SchematicPlotDocument, Error> {
    validate_drawing_settings(drawing_settings)?;
    schematic_plot_document_impl(
        source,
        context,
        SchematicPlotScope::Symbols,
        Some(drawing_settings),
        text_resources,
        None,
    )
}

/// Produce the complete P5_071 page through terminal hierarchical sheets.
/// Sheet source, drawing settings, page context, and optional font bytes are
/// explicit inputs; core performs no project, path, or platform discovery.
pub fn schematic_plot_document_with_sheets(
    source: &str,
    context: &SchematicPlotContext,
    drawing_settings: SchematicDrawingSettings,
    text_resources: Option<&PlotterTextCacheResources<'_>>,
) -> Result<SchematicPlotDocument, Error> {
    validate_drawing_settings(drawing_settings)?;
    schematic_plot_document_impl(
        source,
        context,
        SchematicPlotScope::Sheets,
        Some(drawing_settings),
        text_resources,
        None,
    )
}

/// Produce a complete schematic page and successful-build phase timings.
pub fn schematic_plot_document_with_sheets_profiled(
    source: &str,
    context: &SchematicPlotContext,
    drawing_settings: SchematicDrawingSettings,
    text_resources: Option<&PlotterTextCacheResources<'_>>,
) -> Result<(SchematicPlotDocument, SchematicPlotBuildProfile), Error> {
    validate_drawing_settings(drawing_settings)?;
    let mut profile = SchematicPlotBuildProfile::default();
    let document = schematic_plot_document_impl(
        source,
        context,
        SchematicPlotScope::Sheets,
        Some(drawing_settings),
        text_resources,
        Some(&mut profile),
    )?;
    Ok((document, profile))
}

fn schematic_plot_document_impl(
    source: &str,
    context: &SchematicPlotContext,
    scope: SchematicPlotScope,
    drawing_settings: Option<SchematicDrawingSettings>,
    text_resources: Option<&PlotterTextCacheResources<'_>>,
    profile: Option<&mut SchematicPlotBuildProfile>,
) -> Result<SchematicPlotDocument, Error> {
    let build = SchematicBuildContext {
        source,
        plot: context,
        scope,
        drawing: drawing_settings,
        text_resources,
    };
    // Strict output is the reporting path with nothing left out: the first
    // object failure is returned instead of a document missing that object.
    build_document(&build, profile, None)
        .and_then(|(document, _, _, first_error)| first_error.map_or(Ok(document), Err))
}

/// A built page: its document, captured source bindings, the diagnostics for
/// objects left out, and the first such failure for the strict functions.
type DocumentBuild = (
    SchematicPlotDocument,
    Vec<owned::NativePlotBinding>,
    Vec<KiCadDiagnostic>,
    Option<Error>,
);

fn build_document(
    build: &SchematicBuildContext<'_, '_>,
    mut profile: Option<&mut SchematicPlotBuildProfile>,
    owned: Option<owned::OwnedPlotInput>,
) -> Result<DocumentBuild, Error> {
    let context = build.plot;
    let validate_started = profile.is_some().then(Instant::now);
    validate_schematic_source(build)?;
    if let Some(profile) = profile.as_deref_mut() {
        profile.validate_source_parse_ns = elapsed_ns(validate_started);
    }
    let collect_started = profile.is_some().then(Instant::now);
    let inputs = collect_schematic_inputs(build)?;
    if let Some(profile) = profile.as_deref_mut() {
        profile.select_and_collect_inputs_ns = elapsed_ns(collect_started);
    }
    let SchematicSourceInputs {
        version,
        generator,
        generator_version,
        uuid,
        paper,
        title_block,
        carriers,
    } = inputs;
    let _file_version_guard = crate::ellipse_math::scoped_file_version(u32::try_from(version).ok());
    let header_started = profile.is_some().then(Instant::now);
    let header = build_schematic_header(
        build,
        version,
        generator,
        generator_version,
        uuid,
        paper,
        title_block,
    )?;
    if let Some(profile) = profile.as_deref_mut() {
        profile.worksheet_header_ns = elapsed_ns(header_started);
    }
    let mut budget = header.budget;
    budget.owned = owned.map(|input| owned::OwnedPlotCapture {
        input,
        bindings: Vec::new(),
    });
    let records = render_schematic_records(build, carriers, header.header, &mut budget, profile)?;
    let diagnostics = std::mem::take(&mut budget.diagnostics);
    let first_error = budget.first_error.take();
    let bindings = budget
        .owned
        .map_or_else(Vec::new, |capture| capture.bindings);
    Ok((
        SchematicPlotDocument {
            source_path: context.source_path.clone(),
            document_id: header.document_id,
            canvas: SchematicCanvas {
                width_nm: header.width_nm,
                height_nm: header.height_nm,
            },
            records,
        },
        bindings,
        diagnostics,
        first_error,
    ))
}

fn elapsed_ns(started: Option<Instant>) -> u64 {
    started.map_or(0, |started| {
        u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
    })
}

fn validate_schematic_source(build: &SchematicBuildContext<'_, '_>) -> Result<(), Error> {
    validate_context(build.plot)?;
    // The page must be one well-formed S-expression before its forms are
    // projected, as KiCad's loader requires.
    parse(build.source)?;
    Ok(())
}

fn collect_schematic_inputs(
    build: &SchematicBuildContext<'_, '_>,
) -> Result<SchematicSourceInputs, Error> {
    let spans = selected_spans(build.source, build.scope)?;
    let roots = spans
        .iter()
        .filter(|span| span.depth == 0)
        .collect::<Vec<_>>();
    if roots.len() != 1 || roots[0].head.as_deref() != Some("kicad_sch") {
        return Err(model_error("Expected exactly one kicad_sch root"));
    }
    let mut version = None;
    let mut generator = None;
    let mut generator_version = None;
    let mut uuid = None;
    let mut paper = None;
    let mut title_block = None;
    let mut carriers = CarrierSpans::default();
    for span in spans.into_iter().filter(|span| span.depth == 1) {
        match span.head.as_deref() {
            Some("version") if version.is_none() => version = Some(form_i64(build.source, &span)?),
            Some("generator") if generator.is_none() => {
                generator = Some(form_string(build.source, &span)?)
            }
            Some("generator_version") if generator_version.is_none() => {
                generator_version = Some(form_string(build.source, &span)?)
            }
            Some("uuid") if uuid.is_none() => uuid = Some(form_string(build.source, &span)?),
            Some("paper") if paper.is_none() => paper = Some(parse_paper(build.source, &span)?),
            Some("title_block") if title_block.is_none() => {
                title_block = Some(parse_title_block(build.source, &span)?)
            }
            Some("wire") => carriers.wires.push(span),
            Some("bus") => carriers.buses.push(span),
            Some("bus_entry") => carriers.bus_entries.push(span),
            Some("junction") => carriers.junctions.push(span),
            Some("no_connect") => carriers.no_connects.push(span),
            Some("label") => carriers.labels.push(span),
            Some("global_label") => carriers.global_labels.push(span),
            Some("hierarchical_label") => carriers.hierarchical_labels.push(span),
            Some("netclass_flag") => carriers.netclass_flags.push(span),
            Some("text") => carriers.texts.push(span),
            Some("text_box") => carriers.text_boxes.push(span),
            Some("polyline") => carriers.polylines.push(span),
            Some("arc") => carriers.arcs.push(span),
            Some("circle") => carriers.circles.push(span),
            Some("rectangle") => carriers.rectangles.push(span),
            Some("bezier") => carriers.beziers.push(span),
            Some("ellipse") => carriers.ellipses.push(span),
            Some("ellipse_arc") => carriers.ellipse_arcs.push(span),
            Some("rule_area") => carriers.rule_areas.push(span),
            Some("image") => carriers.images.push(span),
            Some("table") => carriers.tables.push(span),
            Some("lib_symbols") if carriers.lib_symbols.is_none() => {
                carriers.lib_symbols = Some(span)
            }
            Some("symbol") => carriers.symbols.push(span),
            Some("sheet") => carriers.sheets.push(span),
            _ => {}
        }
    }
    let version = version.unwrap_or(DEFAULT_VERSION);
    ensure_javascript_safe_integer(version)?;
    Ok(SchematicSourceInputs {
        version,
        generator: generator.unwrap_or_else(|| DEFAULT_GENERATOR.to_owned()),
        generator_version: generator_version
            .unwrap_or_else(|| DEFAULT_GENERATOR_VERSION.to_owned()),
        uuid: uuid.unwrap_or_default(),
        paper: paper.unwrap_or_default(),
        title_block,
        carriers,
    })
}

fn build_schematic_header(
    build: &SchematicBuildContext<'_, '_>,
    version: i64,
    generator: String,
    generator_version: String,
    uuid: String,
    paper: Paper,
    title_block: Option<SchematicTitleBlock>,
) -> Result<SchematicHeaderBuild, Error> {
    let document_id = build
        .plot
        .document_id
        .clone()
        .or_else(|| (!uuid.is_empty()).then(|| uuid.clone()))
        .unwrap_or_default();
    let (sheet_width_nm, sheet_height_nm) = paper_dimensions(&paper)?;
    let mut budget = PlotBudget::new();
    budget.source_path = build.plot.source_path.clone().unwrap_or_default();
    let header_operations = drawing_sheet_operations(
        &paper,
        title_block.as_ref(),
        sheet_width_nm,
        sheet_height_nm,
        build.plot,
    )?;
    Ok(SchematicHeaderBuild {
        header: SchematicSheetHeaderRecord {
            uuid,
            paper_size: paper.size,
            paper_width_mm: paper.width,
            paper_height_mm: paper.height,
            paper_portrait: paper.portrait,
            sheet_width_nm,
            sheet_height_nm,
            version,
            generator,
            generator_version,
            title_block,
            operations: header_operations,
        },
        document_id,
        width_nm: sheet_width_nm,
        height_nm: sheet_height_nm,
        budget,
    })
}

fn render_schematic_records(
    build: &SchematicBuildContext<'_, '_>,
    mut carriers: CarrierSpans,
    header: SchematicSheetHeaderRecord,
    budget: &mut PlotBudget,
    mut profile: Option<&mut SchematicPlotBuildProfile>,
) -> Result<Vec<SchematicPlotRecord>, Error> {
    let mut records = vec![SchematicPlotRecord::SheetHeader(header)];
    let connectivity_started = profile.is_some().then(Instant::now);
    append_connectivity_records(build, &mut carriers, budget, &mut records)?;
    if let Some(profile) = profile.as_deref_mut() {
        profile.connectivity_ns = elapsed_ns(connectivity_started);
    }
    append_scoped_records(build, carriers, budget, &mut records, profile)?;
    Ok(records)
}

fn append_connectivity_records(
    build: &SchematicBuildContext<'_, '_>,
    carriers: &mut CarrierSpans,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    append_polyline_records(
        build.source,
        std::mem::take(&mut carriers.wires),
        ConnectivityPolylineStyle {
            kind: SchematicConnectivityRecordKind::Wire,
            default_width_mm: DEFAULT_WIRE_WIDTH_MM,
            default_color: WIRE_COLOR,
        },
        budget,
        records,
    )?;
    append_polyline_records(
        build.source,
        std::mem::take(&mut carriers.buses),
        ConnectivityPolylineStyle {
            kind: SchematicConnectivityRecordKind::Bus,
            default_width_mm: DEFAULT_BUS_WIDTH_MM,
            default_color: BUS_COLOR,
        },
        budget,
        records,
    )?;
    append_bus_entry_records(
        build.source,
        std::mem::take(&mut carriers.bus_entries),
        budget,
        records,
    )?;
    append_junction_records(
        build.source,
        std::mem::take(&mut carriers.junctions),
        budget,
        records,
    )?;
    append_no_connect_records(
        build.source,
        std::mem::take(&mut carriers.no_connects),
        build.drawing.map(|settings| settings.default_line_width_nm),
        budget,
        records,
    )
}

fn append_scoped_records(
    build: &SchematicBuildContext<'_, '_>,
    mut carriers: CarrierSpans,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
    mut profile: Option<&mut SchematicPlotBuildProfile>,
) -> Result<(), Error> {
    let annotation_spans = AnnotationSpans {
        labels: std::mem::take(&mut carriers.labels),
        global_labels: std::mem::take(&mut carriers.global_labels),
        hierarchical_labels: std::mem::take(&mut carriers.hierarchical_labels),
        netclass_flags: std::mem::take(&mut carriers.netclass_flags),
        texts: std::mem::take(&mut carriers.texts),
        text_boxes: std::mem::take(&mut carriers.text_boxes),
    };
    let graphic_spans = GraphicSpans {
        polylines: std::mem::take(&mut carriers.polylines),
        arcs: std::mem::take(&mut carriers.arcs),
        circles: std::mem::take(&mut carriers.circles),
        rectangles: std::mem::take(&mut carriers.rectangles),
        beziers: std::mem::take(&mut carriers.beziers),
        ellipses: std::mem::take(&mut carriers.ellipses),
        ellipse_arcs: std::mem::take(&mut carriers.ellipse_arcs),
        rule_areas: std::mem::take(&mut carriers.rule_areas),
        images: std::mem::take(&mut carriers.images),
        tables: std::mem::take(&mut carriers.tables),
    };
    let setup_started = profile.is_some().then(Instant::now);
    let session = if build.scope >= SchematicPlotScope::Annotations {
        build
            .text_resources
            .map(PlotterTextCacheSession::new)
            .transpose()?
    } else {
        None
    };
    let title_block = records.first().and_then(|record| match record {
        SchematicPlotRecord::SheetHeader(header) => header.title_block.as_ref(),
        _ => None,
    });
    let variables = if build.scope >= SchematicPlotScope::Annotations {
        Some(annotation_variables(build.plot, title_block)?)
    } else {
        None
    };
    if let Some(profile) = profile.as_deref_mut() {
        profile.text_resource_setup_ns = elapsed_ns(setup_started);
    }
    append_annotation_scope(
        build,
        annotation_spans,
        &graphic_spans,
        &carriers,
        variables.as_ref(),
        session.as_ref(),
        (budget, records),
        profile,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "one ordered render pass keeps every bounded family and its opt-in profile together"
)]
fn append_annotation_scope(
    build: &SchematicBuildContext<'_, '_>,
    annotation_spans: AnnotationSpans,
    graphic_spans: &GraphicSpans,
    carriers: &CarrierSpans,
    variables: Option<&BTreeMap<String, String>>,
    session: Option<&PlotterTextCacheSession<'_>>,
    output: (&mut PlotBudget, &mut Vec<SchematicPlotRecord>),
    mut profile: Option<&mut SchematicPlotBuildProfile>,
) -> Result<(), Error> {
    let (budget, records) = output;
    let annotations_started = profile.is_some().then(Instant::now);
    if let Some(drawing) = build.drawing {
        append_annotation_records(
            build.source,
            annotation_spans,
            drawing,
            variables.expect("annotation scope has variables"),
            session,
            (budget, records),
        )?;
    }
    if let Some(profile) = profile.as_deref_mut() {
        profile.annotations_ns = elapsed_ns(annotations_started);
    }
    if build.scope >= SchematicPlotScope::Graphics {
        let graphics_started = profile.is_some().then(Instant::now);
        append_graphic_records(build.source, graphic_spans, budget, records)?;
        append_rule_area_records(build.source, graphic_spans, budget, records)?;
        if let Some(profile) = profile.as_deref_mut() {
            profile.graphics_and_rule_areas_ns = elapsed_ns(graphics_started);
        }
        let images_started = profile.is_some().then(Instant::now);
        let header_version = records
            .first()
            .and_then(|record| match record {
                SchematicPlotRecord::SheetHeader(header) => Some(header.version),
                _ => None,
            })
            .unwrap_or(DEFAULT_VERSION);
        append_image_records(build.source, header_version, graphic_spans, budget, records)?;
        if let Some(profile) = profile.as_deref_mut() {
            profile.images_ns = elapsed_ns(images_started);
        }
        let tables_started = profile.is_some().then(Instant::now);
        append_table_records(
            build.source,
            graphic_spans,
            variables.expect("graphics scope has variables"),
            session,
            budget,
            records,
        )?;
        if let Some(profile) = profile.as_deref_mut() {
            profile.tables_ns = elapsed_ns(tables_started);
        }
    }
    if build.scope >= SchematicPlotScope::Symbols {
        let symbols_started = profile.is_some().then(Instant::now);
        append_symbol_records(
            build.source,
            carriers.lib_symbols.as_ref(),
            &carriers.symbols,
            build.plot,
            build.drawing.expect("symbol scope has drawing settings"),
            variables.expect("symbol scope has variables"),
            session,
            budget,
            records,
        )?;
        if let Some(profile) = profile.as_deref_mut() {
            profile.symbols_ns = elapsed_ns(symbols_started);
        }
    }
    if build.scope >= SchematicPlotScope::Sheets {
        let sheets_started = profile.is_some().then(Instant::now);
        append_sheet_records(
            build.source,
            &carriers.sheets,
            build.drawing.expect("sheet scope has drawing settings"),
            session,
            budget,
            records,
        )?;
        if let Some(profile) = profile {
            profile.sheets_ns = elapsed_ns(sheets_started);
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Paper {
    pub size: String,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub portrait: bool,
}

impl Default for Paper {
    fn default() -> Self {
        Self {
            size: "A4".to_owned(),
            width: None,
            height: None,
            portrait: false,
        }
    }
}

fn selected_spans(source: &str, scope: SchematicPlotScope) -> Result<Vec<FormSpan>, Error> {
    let mut heads = vec![
        "version",
        "generator",
        "generator_version",
        "uuid",
        "paper",
        "title_block",
        "wire",
        "bus",
        "bus_entry",
        "junction",
        "no_connect",
    ];
    if scope >= SchematicPlotScope::Annotations {
        heads.extend([
            "label",
            "global_label",
            "hierarchical_label",
            "netclass_flag",
            "text",
            "text_box",
        ]);
    }
    if scope >= SchematicPlotScope::Graphics {
        heads.extend([
            "polyline",
            "arc",
            "circle",
            "rectangle",
            "bezier",
            "ellipse",
            "ellipse_arc",
            "rule_area",
            "image",
            "table",
        ]);
    }
    if scope >= SchematicPlotScope::Symbols {
        heads.extend(["lib_symbols", "symbol"]);
    }
    if scope >= SchematicPlotScope::Sheets {
        heads.push("sheet");
    }
    let mut paths = BTreeSet::from([vec!["kicad_sch".to_owned()]]);
    paths.extend(
        heads
            .into_iter()
            .map(|head| vec!["kicad_sch".to_owned(), head.to_owned()]),
    );
    scan_form_spans(
        source,
        &Selector {
            paths: Some(paths),
            min_depth: Some(0),
            max_depth: Some(1),
            ..Selector::default()
        },
    )
}

fn parse_span(source: &str, span: &FormSpan) -> Result<Sexp, Error> {
    let text = span.text(source)?;
    parse(text)
}

fn append_polyline_records(
    source: &str,
    spans: Vec<FormSpan>,
    style: ConnectivityPolylineStyle,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for (source_index, span) in spans.into_iter().enumerate() {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, &span)?;
            let points = child(&form, "pts").map_or(Ok(Vec::new()), parse_points)?;
            if points.is_empty() {
                return Ok(());
            }
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            let stroke = resolve_stroke(&form, style.default_width_mm, style.default_color)?;
            if style.kind == SchematicConnectivityRecordKind::Wire {
                budget.capture_source(
                    records.len(),
                    None,
                    owned::NativePlotSource::Wire(source_index),
                );
            }
            records.push(SchematicPlotRecord::Connectivity(
                SchematicConnectivityRecord {
                    uuid,
                    kind: style.kind,
                    junction_color_authored: false,
                    junction_color: None,
                    operations: vec![
                        PlotterOperation::PlotPoly(PlotterPoly {
                            points,
                            fill: PlotterFill::NoFill,
                            width_nm: stroke.width_nm,
                            layer: None,
                            stroke_color: Some(stroke.color),
                            fill_color: None,
                            line_style: Some(stroke.style),
                        })
                        .into(),
                    ],
                },
            ));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, &span));
    }
    Ok(())
}

fn append_bus_entry_records(
    source: &str,
    spans: Vec<FormSpan>,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in spans {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, &span)?;
            let [x, y] = child(&form, "at").map_or(Ok([0, 0]), parse_point)?;
            let [dx, dy] = child(&form, "size")
                .map_or_else(|| Ok([mm_to_nm(2.54)?, mm_to_nm(2.54)?]), parse_point)?;
            let end_x = x.checked_add(dx).ok_or_else(limit_error)?;
            let end_y = y.checked_add(dy).ok_or_else(limit_error)?;
            ensure_javascript_safe_integer(end_x)?;
            ensure_javascript_safe_integer(end_y)?;
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            let stroke = resolve_stroke(&form, DEFAULT_WIRE_WIDTH_MM, WIRE_COLOR)?;
            records.push(SchematicPlotRecord::Connectivity(
                SchematicConnectivityRecord {
                    uuid,
                    kind: SchematicConnectivityRecordKind::BusEntry,
                    junction_color_authored: false,
                    junction_color: None,
                    operations: vec![
                        PlotterOperation::PlotPoly(PlotterPoly {
                            points: vec![[x, y], [end_x, end_y]],
                            fill: PlotterFill::NoFill,
                            width_nm: stroke.width_nm,
                            layer: None,
                            stroke_color: Some(stroke.color),
                            fill_color: None,
                            line_style: Some(stroke.style),
                        })
                        .into(),
                    ],
                },
            ));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, &span));
    }
    Ok(())
}

fn append_junction_records(
    source: &str,
    spans: Vec<FormSpan>,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    for span in spans {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, &span)?;
            let [cx, cy] = child(&form, "at").map_or(Ok([0, 0]), parse_point)?;
            let diameter =
                child(&form, "diameter").map_or(Ok(DEFAULT_JUNCTION_DIAMETER_MM), |value| {
                    let value = number_at(value, 1)?;
                    Ok(if value > 0.0 {
                        value
                    } else {
                        DEFAULT_JUNCTION_DIAMETER_MM
                    })
                })?;
            let authored = child(&form, "color").is_some();
            let authored_color = child(&form, "color")
                .map(parse_color)
                .transpose()?
                .flatten();
            let color = authored_color
                .clone()
                .unwrap_or_else(|| JUNCTION_COLOR.to_owned());
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            records.push(SchematicPlotRecord::Connectivity(
                SchematicConnectivityRecord {
                    uuid,
                    kind: SchematicConnectivityRecordKind::Junction,
                    junction_color_authored: authored,
                    junction_color: authored_color,
                    operations: vec![
                        PlotterOperation::Circle(PlotterCircle {
                            cx,
                            cy,
                            diameter_nm: mm_to_nm(diameter)?,
                            fill: PlotterFill::FilledShape,
                            width_nm: 0,
                            layer: None,
                            role: None,
                            layers: Vec::new(),
                            mask_margin_nm: None,
                            pad_size_x_nm: None,
                            pad_size_y_nm: None,
                            stroke_color: Some(color.clone()),
                            fill_color: Some(color),
                            line_style: None,
                        })
                        .into(),
                    ],
                },
            ));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, &span));
    }
    Ok(())
}

fn append_no_connect_records(
    source: &str,
    spans: Vec<FormSpan>,
    default_line_width_nm: Option<i64>,
    budget: &mut PlotBudget,
    records: &mut Vec<SchematicPlotRecord>,
) -> Result<(), Error> {
    let half = mm_to_nm(DEFAULT_NO_CONNECT_HALF_MM)?;
    let width_nm = match default_line_width_nm {
        Some(width) => width,
        None => mm_to_nm(6.0 * 0.0254)?.max(MIN_PLOT_PEN_WIDTH_NM),
    };
    for span in spans {
        let mark = budget.mark(records);
        let result = (|| -> Result<(), Error> {
            let form = parse_span(source, &span)?;
            let [cx, cy] = child(&form, "at").map_or(Ok([0, 0]), parse_point)?;
            let uuid = child_string(&form, "uuid").unwrap_or_default();
            let coords = [
                cx.checked_sub(half),
                cy.checked_sub(half),
                cx.checked_add(half),
                cy.checked_add(half),
            ];
            if coords.iter().any(Option::is_none) {
                return Err(limit_error());
            }
            let [x0, y0, x1, y1] = coords.map(Option::unwrap);
            for value in [x0, y0, x1, y1] {
                ensure_javascript_safe_integer(value)?;
            }
            let poly = |points| {
                SchematicPlotOperation::Plotter(PlotterOperation::PlotPoly(PlotterPoly {
                    points,
                    fill: PlotterFill::NoFill,
                    width_nm,
                    layer: None,
                    stroke_color: Some(NO_CONNECT_COLOR.to_owned()),
                    fill_color: None,
                    line_style: None,
                }))
            };
            records.push(SchematicPlotRecord::Connectivity(
                SchematicConnectivityRecord {
                    uuid,
                    kind: SchematicConnectivityRecordKind::NoConnect,
                    junction_color_authored: false,
                    junction_color: None,
                    operations: vec![
                        poly(vec![[x0, y0], [x1, y1]]),
                        poly(vec![[x0, y1], [x1, y0]]),
                    ],
                },
            ));
            Ok(())
        })();
        budget.settle(mark, records, result, (source, &span));
    }
    Ok(())
}

#[derive(Clone)]
struct Stroke {
    width_nm: i64,
    style: PlotterLineStyle,
    color: String,
}

fn resolve_stroke(
    form: &Sexp,
    default_width_mm: f64,
    default_color: &str,
) -> Result<Stroke, Error> {
    let stroke = child(form, "stroke");
    let raw_width = stroke
        .and_then(|value| child(value, "width"))
        .map_or(Ok(0.0), |value| number_at(value, 1))?;
    let width_nm = if raw_width < 0.0 {
        0
    } else if raw_width == 0.0 {
        mm_to_nm(default_width_mm)?.max(MIN_PLOT_PEN_WIDTH_NM)
    } else {
        mm_to_nm(raw_width)?.max(MIN_PLOT_PEN_WIDTH_NM)
    };
    let style = match stroke
        .and_then(|value| child_string(value, "type"))
        .as_deref()
        .unwrap_or("default")
    {
        "solid" => PlotterLineStyle::Solid,
        "dash" => PlotterLineStyle::Dash,
        "dot" => PlotterLineStyle::Dot,
        "dash_dot" => PlotterLineStyle::DashDot,
        "dash_dot_dot" => PlotterLineStyle::DashDotDot,
        "default" => PlotterLineStyle::Default,
        _ => return Err(model_error("Unsupported schematic stroke type")),
    };
    let color = stroke
        .and_then(|value| child(value, "color"))
        .map(parse_color)
        .transpose()?
        .flatten()
        .unwrap_or_else(|| default_color.to_owned());
    Ok(Stroke {
        width_nm,
        style,
        color,
    })
}

fn parse_paper(source: &str, span: &FormSpan) -> Result<Paper, Error> {
    let form = parse_span(source, span)?;
    let values = list(&form).ok_or_else(|| model_error("Malformed paper form"))?;
    let size = values.get(1).and_then(text).unwrap_or("A4").to_owned();
    let width = positional_number(values.get(2))?;
    let height = positional_number(values.get(3))?;
    Ok(Paper {
        size,
        width,
        height,
        portrait: values
            .iter()
            .skip(2)
            .any(|value| text(value) == Some("portrait")),
    })
}

fn parse_title_block(source: &str, span: &FormSpan) -> Result<SchematicTitleBlock, Error> {
    let form = parse_span(source, span)?;
    let mut result = SchematicTitleBlock::default();
    let (mut saw_title, mut saw_date, mut saw_revision, mut saw_company) =
        (false, false, false, false);
    for item in list(&form).into_iter().flatten().skip(1) {
        match list(item).and_then(|values| values.first()).and_then(text) {
            Some("title") if !saw_title => {
                saw_title = true;
                result.title = value_at(item, 1).unwrap_or_default();
            }
            Some("date") if !saw_date => {
                saw_date = true;
                result.date = value_at(item, 1).unwrap_or_default();
            }
            Some("rev") if !saw_revision => {
                saw_revision = true;
                result.revision = value_at(item, 1).unwrap_or_default();
            }
            Some("company") if !saw_company => {
                saw_company = true;
                result.company = value_at(item, 1).unwrap_or_default();
            }
            Some("comment") => {
                if let (Some(number), Some(value)) = (integer_at(item, 1), scalar_at(item, 2)) {
                    result.comments.insert(number, value);
                }
            }
            _ => {}
        }
    }
    Ok(result)
}

fn paper_dimensions(paper: &Paper) -> Result<(i64, i64), Error> {
    let standard = |w: f64, h: f64| {
        (
            ((w * 1000.0 / 25.4 + 0.5) as i64 as f64) * 0.0254,
            ((h * 1000.0 / 25.4 + 0.5) as i64 as f64) * 0.0254,
        )
    };
    let (mut width, mut height) = if paper.size == "User" {
        match (paper.width, paper.height) {
            (Some(w), Some(h)) => (w, h),
            _ => standard(297.0, 210.0),
        }
    } else {
        match paper.size.as_str() {
            "A0" => standard(1189.0, 841.0),
            "A1" => standard(841.0, 594.0),
            "A2" => standard(594.0, 420.0),
            "A3" => standard(420.0, 297.0),
            "A4" => standard(297.0, 210.0),
            "A5" => standard(210.0, 148.0),
            "A" | "USLetter" => (279.4, 215.9),
            "B" => (431.8, 279.4),
            "C" => (558.8, 431.8),
            "D" => (863.6, 558.8),
            "E" => (1117.6, 863.6),
            "USLegal" => (355.6, 215.9),
            "USLedger" => (431.8, 279.4),
            _ => standard(297.0, 210.0),
        }
    };
    if paper.portrait {
        std::mem::swap(&mut width, &mut height);
    }
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(model_error("Paper dimensions must be finite and positive"));
    }
    Ok((mm_to_nm(width)?, mm_to_nm(height)?))
}

fn validate_context(context: &SchematicPlotContext) -> Result<(), Error> {
    // KiCad page numbers are positive labels, not dense indexes. A project can
    // contain six concrete sheets numbered 1, 2, 5, 6, 7, and 8.
    if context.sheet_index == 0 || context.sheet_count == 0 {
        return Err(model_error("Invalid schematic page context"));
    }
    Ok(())
}

fn validate_drawing_settings(settings: SchematicDrawingSettings) -> Result<(), Error> {
    if !settings.text_offset_ratio.is_finite() || settings.text_offset_ratio < 0.0 {
        return Err(model_error(
            "Schematic text_offset_ratio must be finite and non-negative",
        ));
    }
    if settings.default_line_width_nm < MIN_PLOT_PEN_WIDTH_NM {
        return Err(model_error(
            "Schematic default_line_width_nm must be at least 84700 nm",
        ));
    }
    ensure_javascript_safe_integer(settings.default_line_width_nm).map(|_| ())
}

fn form_string(source: &str, span: &FormSpan) -> Result<String, Error> {
    Ok(value_at(&parse_span(source, span)?, 1).unwrap_or_default())
}
fn form_i64(source: &str, span: &FormSpan) -> Result<i64, Error> {
    integer_at(&parse_span(source, span)?, 1)
        .ok_or_else(|| model_error("Expected schematic integer"))
}
fn parse_points(form: &Sexp) -> Result<Vec<[i64; 2]>, Error> {
    list(form)
        .into_iter()
        .flatten()
        .skip(1)
        .filter(|value| {
            list(value).and_then(|values| values.first()).and_then(text) == Some("xy")
                && list(value).is_some_and(|values| values.len() >= 3)
        })
        .map(parse_point)
        .collect()
}
fn parse_point(form: &Sexp) -> Result<[i64; 2], Error> {
    Ok([
        mm_to_nm(number_at(form, 1)?)?,
        mm_to_nm(number_at(form, 2)?)?,
    ])
}
fn child<'a>(form: &'a Sexp, head: &str) -> Option<&'a Sexp> {
    list(form)?
        .iter()
        .find(|value| list(value).and_then(|values| values.first()).and_then(text) == Some(head))
}
fn child_string(form: &Sexp, head: &str) -> Option<String> {
    child(form, head).and_then(|value| scalar_at(value, 1))
}
fn list(form: &Sexp) -> Option<&[Sexp]> {
    if let Sexp::List(values) = form {
        Some(values)
    } else {
        None
    }
}
fn text(value: &Sexp) -> Option<&str> {
    match value {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value),
        _ => None,
    }
}
fn scalar_at(form: &Sexp, index: usize) -> Option<String> {
    list(form)?.get(index).map(|value| match value {
        Sexp::Atom(value) | Sexp::Quoted(value) => value.clone(),
        Sexp::Integer(value) => value.to_string(),
        Sexp::Float(value) => value.to_string(),
        Sexp::List(_) => String::new(),
    })
}
fn value_at(form: &Sexp, index: usize) -> Option<String> {
    scalar_at(form, index)
}
fn integer_at(form: &Sexp, index: usize) -> Option<i64> {
    match list(form)?.get(index)? {
        Sexp::Integer(value) => Some(*value),
        Sexp::Atom(value) | Sexp::Quoted(value) => value.parse().ok(),
        Sexp::Float(value) if value.fract() == 0.0 => Some(*value as i64),
        _ => None,
    }
}
fn number_at(form: &Sexp, index: usize) -> Result<f64, Error> {
    let value = match list(form).and_then(|values| values.get(index)) {
        Some(Sexp::Integer(value)) => *value as f64,
        Some(Sexp::Float(value)) => *value,
        Some(Sexp::Atom(value)) | Some(Sexp::Quoted(value)) => value
            .parse()
            .map_err(|_| model_error("Expected finite number"))?,
        _ => return Err(model_error("Expected finite number")),
    };
    if value.is_finite() {
        Ok(value)
    } else {
        Err(model_error("Expected finite number"))
    }
}

fn positional_number(value: Option<&Sexp>) -> Result<Option<f64>, Error> {
    let value = match value {
        Some(Sexp::Integer(value)) => Some(*value as f64),
        Some(Sexp::Float(value)) => Some(*value),
        _ => None,
    };
    if value.is_some_and(|value| !value.is_finite()) {
        Err(model_error("Paper dimensions must be finite"))
    } else {
        Ok(value)
    }
}

pub(crate) fn color_hex(red: i64, green: i64, blue: i64, alpha: f64) -> Option<String> {
    if alpha <= 0.0 {
        return None;
    }
    let component = |value: i64| value.clamp(0, 255);
    let alpha = if alpha <= 1.0 {
        (alpha * 255.0).round_ties_even() as i64
    } else {
        alpha.round_ties_even() as i64
    }
    .clamp(0, 255);
    Some(format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        component(red),
        component(green),
        component(blue),
        alpha
    ))
}
fn parse_color(form: &Sexp) -> Result<Option<String>, Error> {
    Ok(color_hex(
        integer_at(form, 1).unwrap_or(0),
        integer_at(form, 2).unwrap_or(0),
        integer_at(form, 3).unwrap_or(0),
        number_at(form, 4)?,
    ))
}
pub(crate) fn model_error(message: &'static str) -> Error {
    Error::at(
        ErrorPhase::Build,
        ErrorKind::InvalidBuildValue,
        message,
        Position::START,
    )
}
pub(crate) fn limit_error() -> Error {
    Error::at(
        ErrorPhase::Build,
        ErrorKind::ResourceLimit,
        "schematic plot exceeds configured limits",
        Position::START,
    )
}
