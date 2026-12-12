//! Standalone Rust core for KiCad Monkey.
//!
//! `kicad-monkey-core` provides zero-`unsafe` parsing, typed models,
//! hierarchical compilation, Plotter IR generation, and lossless patching
//! for KiCad 7–11 design files (including KiCad 11 ellipses, extruded 3D
//! bodies, geometric constraints, live tables, drill maps, net chains,
//! rule-area variants, custom properties, and pin-to-pad maps):
//!
//! - **S-expression tools** ([`sexpr`], [`sexpr_mutation`], [`sexpr_projection`]):
//!   byte-accurate lexer, parser, formatter, and span-preserving patcher.
//! - **Source models** ([`pcb`], [`footprint`], [`project`], [`symbol_library`],
//!   [`worksheet`], [`schematic_bundle`], [`schematic_page`], [`pin_maps`],
//!   [`ellipse_math`], [`extruded_outline`], [`model_resolution`]): typed
//!   readers for `.kicad_pcb`, `.kicad_sch`, `.kicad_sym`, `.kicad_mod`,
//!   `.kicad_pro`, and `.kicad_wks`.
//! - **Hierarchical compilation & netlists** ([`schematic_compilation`],
//!   [`compiled_schematic_graph`], [`kicad_netlist`], [`design_json`]): flat
//!   and multi-sheet connectivity, bus/alias expansion, and per-instance
//!   design JSON.
//! - **Plotter IR & text** ([`board_plotter_ir`], [`schematic_plotter_ir`],
//!   [`symbol_plotter_ir`], [`plotter_ir`], [`plotter_text_cache`],
//!   [`text_block_layout`]): reproducible rendering IR backed by
//!   `cad-text-realization`.
//! - **File writing & library edits** ([`pcb_authoring`], [`symbol_authoring`],
//!   [`library_edits`]): validated fresh KiCad 9/10/11 PCB and footprint
//!   authoring, symbol output, and targeted patch edits.

#![forbid(unsafe_code)]
mod assembly_variant_reader;

/// Version of the Rust KiCad Monkey engine producing reusable core artifacts.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod board_plot_contract;
pub mod board_plotter_ir;
pub mod compiled_schematic_graph;
pub mod configuration;
pub mod design_json;
pub mod document_metadata;
pub mod ellipse_math;
mod embedded_resource;
pub mod extruded_outline;
pub mod schematic_annotation_source;
pub mod schematic_connection_source;
pub mod schematic_documentation_source;
pub mod schematic_native_load;
pub mod schematic_page;
pub mod schematic_power_source;
pub mod schematic_symbol_source;
pub mod font_outline {
    pub use cad_text_realization::font_outline::*;
}
pub mod footprint;
pub mod footprint_plot_contract;
mod footprint_plotter_text;
mod footprint_text;
pub mod line_ending;
pub mod pin_maps;
mod source_arc;
mod source_dimension;
mod source_font;
mod source_shape_arc;
pub use pcb::{footprint_primary_property_name, is_standalone_footprint_custom_property};
pub use source_arc::effective_pcb_arc_geometry;
pub use source_dimension::{resolved_dimension_measurement_mm, resolved_dimension_points_iu};
pub use source_font::is_builtin_stroke_font_face;
pub use source_shape_arc::{effective_pcb_shape_arc_geometry, pcb_shape_arc_input_points};
mod kicad_layout;
pub use kicad_layout::prettify_kicad_source;
pub mod kicad_netlist;
pub mod library_edits;
pub mod manufacturing_output_observations;
pub mod model_host;
pub mod model_resolution;
pub(crate) mod parallel;
pub mod pcb;
pub mod pcb_authoring;
mod pcb_feature_locators;
pub use pcb_feature_locators::{
    PcbFeatureDiagnostic, PcbFeatureDiagnosticKind, PcbFootprintFeatureSelector, PcbLocatedFeature,
    PcbLocatedFeatures, PcbLocatedFootprint,
};
pub mod plot_document_contract;
mod plotter_contract;
pub mod plotter_ir;
pub mod plotter_text_cache;
pub mod plotter_types;
pub mod project;
pub mod schematic_bundle;
mod schematic_bundle_indexes;
pub mod schematic_bus;
pub mod schematic_bus_connectivity;
pub mod schematic_bus_source;
pub mod schematic_compilation;
pub mod schematic_connectivity;
pub mod schematic_design;
pub mod schematic_diagnostics;
mod schematic_effective;
#[cfg(feature = "embedded-resource-zstd")]
pub mod schematic_embedded;
pub mod schematic_netlist;
mod schematic_page_plot;
pub mod schematic_plot_contract;
mod schematic_plot_projector;
pub mod schematic_plotter_ir;
mod schematic_project;
mod schematic_segment_index;
mod schematic_source;
mod schematic_terminals;
pub mod sexpr;
pub mod sexpr_mutation;
pub mod sexpr_projection;
pub mod source_bundle;
pub mod symbol_authoring;
pub mod symbol_library;
mod symbol_pin;
pub mod symbol_plot_contract;
pub mod symbol_plotter_ir;
mod symbol_text;
pub mod testing;
pub mod text_bezier {
    pub use cad_text_realization::text_bezier::*;
}
pub mod text_block_layout;
pub mod text_contours {
    pub use cad_text_realization::text_contours::*;
}
pub mod text_layout {
    pub use cad_text_realization::text_layout::*;
}
pub mod text_linebreak;
pub mod text_metadata;
pub mod text_render_cache;
pub mod text_shaping {
    pub use cad_text_realization::text_shaping::*;
}
pub mod text_topology {
    pub use cad_text_realization::text_topology::*;
}
pub mod worksheet;

pub use board_plot_contract::{
    BoardPlotContractLimits, ProjectedBoardPlotArtifact, project_board_plot_artifact_a0,
    project_board_plot_document_a0, project_board_plot_document_with_metadata_a0,
};
pub use board_plotter_ir::{
    BoardBoundsLimits, BoardDimensionOperation, BoardDimensionRecord, BoardFootprintBlock,
    BoardFootprintBlockAttributes, BoardFootprintChildAttributes, BoardFootprintChildMetadata,
    BoardFootprintOperation, BoardFootprintPlacement, BoardFootprintRecord, BoardGraphicRecord,
    BoardGraphicRecordKind, BoardImportFacts, BoardNetClassAssignments, BoardNetClassExtras,
    BoardPadFlashFact, BoardPlotBuildProfile, BoardPlotDocument, BoardPlotFacts,
    BoardPlotFactsBuildProfile, BoardPlotLimits, BoardPlotRecord, BoardPlotSourceArtifact,
    BoardRenderFacts, BoardSegmentRecord, BoardTableOperation, BoardTableRecord,
    BoardTextBoxOperation, BoardTextBoxRecord, BoardTextHAlign, BoardTextOperation,
    BoardTextRecord, BoardTextRenderCache, BoardTextRenderCacheCoordinateSpace,
    BoardTextRenderCacheSource, BoardTextVAlign, BoardTextVariables, BoardTrackArcRecord,
    BoardViaFabrication, BoardViaFlashFact, BoardViaOperation, BoardViaOperationKind,
    BoardViaRecord, BoardViaType, BoardZoneRecord, board_import_facts_from_view,
    board_outline_page_bounds, board_plot_artifact_with_sidecars,
    board_plot_artifact_with_text_cache_sidecar, board_plot_document,
    board_plot_document_with_net_classes, board_plot_document_with_primary_errors,
    board_plot_document_with_sidecars, board_plot_document_with_text_cache_sidecar,
    board_plot_facts_with_sidecars, board_plot_facts_with_sidecars_profiled,
};
pub use compiled_schematic_graph::{
    CompiledGraphIdentityAllocator, CompiledGraphIdentityError, IdentityMapping,
    build_compiled_schematic_graph, compiled_schematic_graph_design_scope,
    validate_compiled_schematic_graph,
};
pub use design_json::{
    KiCadDesignFacts, KiCadDesignFactsBuildProfile, KiCadDesignJsonBuildProfile,
    KiCadDesignJsonError, KiCadDesignJsonPaths, KiCadDesignPcb, KiCadDesignSourcePath,
    KiCadSchematicInstance, build_kicad_design_facts, build_kicad_design_facts_profiled,
    build_kicad_design_json, build_kicad_design_json_profiled,
};
pub use document_metadata::{KiCadPaper, KiCadTitleBlock};
pub use embedded_resource::{EmbeddedDataPresence, EmbeddedFile, EmbeddedFileOwner};
pub use font_outline::{
    FONT_OUTLINE_ENGINE, FontOutlineError, FontOutlineErrorKind, FontOutlineFace,
    FontOutlineFaceRequest, FontOutlineOutput, FontOutlineRequest, HINTED_FONT_OUTLINE_ENGINE,
    HintedFontOutlineFace, extract_font_outline_a0,
};
pub use footprint::{
    ExtractedPcbFootprint, ExtractedPcbFootprints, FootprintDocument, FootprintEdit,
    FootprintLimits, FootprintProperty, FootprintView, extract_pcb_footprints,
    extract_standalone_footprint,
};
pub use footprint_plot_contract::project_footprint_plot_document_a0;
pub use footprint_text::{
    FootprintGraphicalProperty, FootprintText, FootprintTextBox, keep_upright_draw_angle,
};
pub use kicad_netlist::{
    KiCadDesignSheet, KiCadLibPart, KiCadLibPartPin, KiCadNet, KiCadNetClass, KiCadNetlist,
    KiCadNetlistComponent, KiCadNetlistComponentUnit, KiCadNetlistEndpoint,
    KiCadNetlistGraphicalIds, KiCadNetlistJsonMetadata, KiCadNetlistTerminal, build_kicad_netlist,
    build_kicad_netlist_json, emit_kicad_netlist,
};
pub use model_resolution::{
    KiCadModelResolution, KiCadModelResolutionStatus, KiCadModelResolver, KiCadModelSearchContext,
};
pub use pcb::{
    PcbAnnularRingStats, PcbBarcode, PcbBoardMetadata, PcbBoardText, PcbBoardVariant,
    PcbComponentClassRef, PcbConstraint, PcbConstraintMember, PcbCounts, PcbDimension, PcbDocument,
    PcbDrillChartFilter, PcbDrillChartMeta, PcbDrillLayerSpan, PcbDrillMap, PcbDrillProperties,
    PcbDrillSymbolAssignment, PcbDrillSymbolProfile, PcbEdit, PcbEmbeddedFile, PcbExtrudedLayer,
    PcbExtrudedModel, PcbFamily, PcbFootprint, PcbFootprintConstraint, PcbFootprintGraphic,
    PcbFootprintMemberOwner, PcbFootprintPrimaryBatch, PcbFootprintPrimaryFieldResults,
    PcbFootprintProperty, PcbFootprintText, PcbFootprintTextBox, PcbFootprintTransform,
    PcbFootprintZone, PcbFrontBackOptionalBool, PcbGeneratedItem, PcbGeneratedTableColumn,
    PcbGeneratedTableMeta, PcbGraphic, PcbGraphicKind, PcbGroup, PcbHole, PcbHoleOwner,
    PcbHoleShape, PcbImage, PcbLayer, PcbLimits, PcbModelReference, PcbNet, PcbNetChain, PcbNetRef,
    PcbPad, PcbPadCustomOptions, PcbPadCustomPrimitive, PcbPadDrill, PcbPadNameGroup,
    PcbPadPolygonPoint, PcbPadPrimitiveGeometry, PcbPadstack, PcbPadstackLayer, PcbPoint,
    PcbPolygonPoint, PcbPostMachiningProperties, PcbProfileOwner, PcbProfilePrimitive, PcbProperty,
    PcbResolvedPadCopperLayer, PcbRoutingArc, PcbSegment, PcbSelection, PcbSetup, PcbStackup,
    PcbStackupLayer, PcbStackupSubLayer, PcbTable, PcbTableCell, PcbTableKind,
    PcbTeardropParameters, PcbVia, PcbViaStack, PcbViaStackLayer, PcbView, PcbZone,
    PcbZoneFilledPolygon, PcbZoneKeepout, PcbZoneLayerConnections, PcbZoneLayerProperty,
    PcbZonePlacement, PcbZonePlacementLink, PcbZonePlacementSource, PcbZonePolygon,
    resolve_pad_copper_layer,
};
pub use pcb_authoring::{
    AuthoredBackdrill, AuthoredBarcode, AuthoredBarcodeEccLevel, AuthoredBarcodeKind,
    AuthoredBoardText, AuthoredChamferCorner, AuthoredColor, AuthoredConstraint,
    AuthoredConstraintAnchor, AuthoredConstraintMember, AuthoredConstraintType,
    AuthoredCustomPadClearance, AuthoredDimension, AuthoredDimensionArrowDirection,
    AuthoredDimensionFormat, AuthoredDimensionKind, AuthoredDimensionOrientation,
    AuthoredDimensionStyle, AuthoredDimensionText, AuthoredDimensionTextFrame,
    AuthoredDimensionTextPosition, AuthoredDimensionUnits, AuthoredDimensionUnitsFormat,
    AuthoredDrill, AuthoredEmbeddedFile, AuthoredExtrudedLayer, AuthoredExtrudedMaterial,
    AuthoredExtrudedModel, AuthoredFootprint, AuthoredFootprintOccurrence,
    AuthoredFootprintProperty, AuthoredFootprintScalarProperty, AuthoredFootprintText,
    AuthoredFrontBackPolicy, AuthoredGraphic, AuthoredGraphicGeometry, AuthoredGroup,
    AuthoredKeepout, AuthoredLayer, AuthoredModel, AuthoredNet, AuthoredNetChain, AuthoredNetRef,
    AuthoredPad, AuthoredPadAnchor, AuthoredPadKind, AuthoredPadPolygonPoint, AuthoredPadPrimitive,
    AuthoredPadPrimitiveFill, AuthoredPadPrimitiveGeometry, AuthoredPadShape, AuthoredPadstack,
    AuthoredPadstackLayer, AuthoredPadstackLayerSelector, AuthoredPadstackMode,
    AuthoredPadstackZoneConnection, AuthoredPcb, AuthoredPlacementConstraint,
    AuthoredPlacementLink, AuthoredPlacementSource, AuthoredPoint, AuthoredPolygonPoint,
    AuthoredProperty, AuthoredResourceData, AuthoredRestriction, AuthoredRoutingArc,
    AuthoredRuleArea, AuthoredSegment, AuthoredSetup, AuthoredStackup, AuthoredStackupLayer,
    AuthoredStackupSubLayer, AuthoredStandaloneFootprint, AuthoredTextBox, AuthoredTextBoxGeometry,
    AuthoredTextEffects, AuthoredTextHorizontalJustification, AuthoredTextVerticalJustification,
    AuthoredVia, AuthoredViaKind, AuthoredViaStack, AuthoredViaStackLayer, AuthoredZone,
    AuthoredZoneConnection, AuthoredZoneFill, AuthoredZoneFilledPolygon, AuthoredZoneHatch,
    AuthoredZoneHatchBorder, AuthoredZoneHatchedFill, AuthoredZonePadConnection,
    AuthoredZonePolygon, KICAD_SOURCE_VERSION_2024_12_29, KICAD_SOURCE_VERSION_2026_02_06,
    KICAD_SOURCE_VERSION_2026_10_31, PcbAuthoredText, PcbAuthoringLimits, PcbAuthoringWarning,
    PcbAuthoringWarningCode, recover_board_text_knockout_cache,
};
pub use plot_document_contract::{
    PlotDocumentMetadata, PlotProjectionError, PlotProjectionErrorKind,
};
pub use plotter_contract::contract_plotter_operation as project_plotter_operation_a0;
pub use plotter_ir::{
    FootprintPlotDocument, FootprintPlotLimits, footprint_plot_document,
    footprint_plot_document_with_primary_errors,
};
pub use plotter_text_cache::{PLOTTER_TEXT_MAX_ERROR, PlotterTextCacheResources, PlotterTextFont};
pub use plotter_types::{
    ArcThreePoint, BezierCurve, FlashPadCircle, FlashPadCustom, FlashPadOval, FlashPadRect,
    FlashPadRoundRect, FlashPadTrapez, PlotterCircle, PlotterFill, PlotterImage, PlotterLineStyle,
    PlotterOperation, PlotterPoly, PlotterRect, PlotterText, PlotterTextHAlign, PlotterTextVAlign,
    ThickSegment,
};
pub use project::{
    ProjectBoardDesignSettings, ProjectBusAlias, ProjectDiffPairDimensions, ProjectDocument,
    ProjectError, ProjectErrorKind, ProjectFabricationRules, ProjectNetClass,
    ProjectNetClassPattern, ProjectNetSettings, ProjectTuningDefaults, ProjectTuningSettings,
    ProjectVariant, ProjectView,
};
pub use schematic_annotation_source::{
    SchematicAnnotationContact, SchematicAnnotationContactIssue,
    SchematicAnnotationContactIssueKind, SchematicAnnotationContactTarget,
    SchematicAnnotationContacts, SchematicAnnotationProperty, SchematicAnnotationSelector,
    SchematicAnnotationShape, SchematicAnnotationSourceLimits, SchematicAnnotationSourceView,
    SchematicAnnotationWireContactKind, SchematicAuthoredAnnotationKind,
    SchematicAuthoredAnnotationRecord, SchematicAuthoredSheetEntry, SchematicAuthoredSheetRecord,
    SchematicAuthoredSheetSources, SchematicNativeAnnotation, SchematicNativeAnnotationFacts,
    SchematicNativeWireParameter, SchematicSheetContactTarget, SchematicSheetEntryContact,
    SchematicSheetEntrySelector, SchematicSheetPropertyFacts,
};
pub use schematic_bundle::{
    KiCadAssemblyVariantContext, KiCadAuthoredVariant, KiCadVariantDiagnostic, KiCadVariantField,
    KiCadVariantFlags, KiCadVariantFootprint, KiCadVariantInstance, KiCadVariantSheet,
    KiCadVariantSymbol, MAX_SCHEMATIC_DEFINITION_CACHE_BYTES, ParsedSchematicDefinition,
    SchematicBundleIndex, SchematicBundleIndexBuildProfile, SchematicDefinition,
    SchematicDefinitionCacheError, SchematicDocument, SchematicImportRead, SchematicOccurrence,
    SchematicPageInstance, SchematicSheet,
};
pub use schematic_bus::{
    SchematicBusExpansionError, SchematicBusExpansionErrorKind, SchematicBusPattern,
    canonical_bus_member_name, expand_schematic_bus_label, is_schematic_bus_label,
    parse_schematic_bus_group, parse_schematic_bus_vector,
};
pub use schematic_bus_connectivity::{
    SchematicBusDriver, SchematicBusDriverKind, SchematicBusSubgraph, SchematicDriverPriority,
    build_schematic_bus_subgraphs,
};
pub use schematic_bus_source::{
    SchematicAuthoredBusGroupFacts, SchematicBusAliasDeclarationRecord,
    SchematicBusAliasDeclarations, SchematicBusContactAuthority, SchematicBusContactSite,
    SchematicBusEntryArtworkFacts, SchematicBusEntryArtworkRole, SchematicBusGeometry,
    SchematicBusGroupFacts, SchematicBusJunctionFacts, SchematicBusJunctionRole,
    SchematicBusLabelFacts, SchematicBusLineContact, SchematicBusMemberNameLink,
    SchematicBusSourceIssue, SchematicBusSourceKind, SchematicBusSourceLimits,
    SchematicBusSourceRecord, SchematicBusSourceSelector, SchematicBusVectorFacts,
    SchematicStandaloneBusSource,
};
pub use schematic_compilation::*;
pub use schematic_connection_source::{
    SchematicCarrierIssue, SchematicCarrierIssueKind, SchematicConnectionSourceView,
    SchematicJunctionRecord, SchematicWireGeometryIndex, SchematicWireGeometryOmission,
    SchematicWireGeometryOmissionReason, SchematicWireLineStyle, SchematicWireRecord,
    SchematicWireStroke,
};
pub use schematic_connectivity::{
    SchematicGraphicalIds, SchematicLabelDriver, SchematicPinDriver, SchematicSubpartSettings,
    SchematicWireDriverKind, SchematicWireSubgraph, build_schematic_occurrence_subgraphs,
    build_schematic_occurrence_subgraphs_with_settings,
};
pub use schematic_design::{
    SchematicDesignNet, SchematicDesignNetMember, SchematicDesignNetTerminal,
    SchematicHierarchyNetBinding, SchematicScalarDesignNetlist, build_schematic_scalar_design_nets,
    build_schematic_scalar_design_nets_with_settings,
};
pub use schematic_diagnostics::{
    KiCadDiagnostic, KiCadDiagnosticCode, KiCadDiagnosticSeverity, RepeatedUuid,
    effective_uuid_text, increment_uuid_text, sorted_diagnostics,
};
pub use schematic_effective::SchematicEffectiveSymbol;
pub use schematic_native_load::{
    SchematicNativeLoadedJunctionRecord, SchematicNativeLoadedNumber, SchematicNativeLoadedPoint,
    SchematicNativeLoadedPose, SchematicNativeLoadedWireRecord, SchematicNativeWireGeometryIndex,
    native_loaded_library_pin_point,
};
pub use schematic_netlist::{
    SchematicLocalNet, SchematicLocalNetTerminal, build_schematic_occurrence_nets,
    build_schematic_occurrence_nets_with_settings,
};
pub use schematic_page_plot::{
    ProjectedSchematicPagePlotArtifact, SchematicOccurrenceSelector, SchematicPageContextOverrides,
    SchematicPagePlotError, SchematicPagePlotErrorKind, SchematicPagePlotRequest,
    SchematicPagePlotSourceArtifact, project_schematic_page_plot_artifact_a0,
    schematic_page_plot_document,
};
pub use schematic_plot_contract::{
    SchematicPlotContractBudget, SchematicPlotContractError, schematic_plot_document_budget,
    schematic_plot_document_json,
};
pub use schematic_plot_projector::project_schematic_plot_document_a0;
pub use schematic_plotter_ir::{
    SchematicAnnotationRecord, SchematicAnnotationRecordKind, SchematicCanvas,
    SchematicConnectivityRecord, SchematicConnectivityRecordKind, SchematicDrawingSettings,
    SchematicGraphicRecord, SchematicGraphicRecordKind, SchematicImageRecord,
    SchematicPlotBuildProfile, SchematicPlotContext, SchematicPlotDocument, SchematicPlotOperation,
    SchematicPlotRecord, SchematicPlotVariables, SchematicRuleAreaRecord, SchematicRuleAreaShape,
    SchematicSheetHeaderRecord, SchematicSheetPinAttrs, SchematicSheetPinBlock,
    SchematicSheetRecord, SchematicStyledThickSegment, SchematicSymbolInstanceRecord,
    SchematicSymbolOverplotRecord, SchematicSymbolPinAttrs, SchematicSymbolPinBlock,
    SchematicTableRecord, SchematicTextOperation, SchematicTitleBlock, schematic_plot_document,
    schematic_plot_document_with_annotations, schematic_plot_document_with_graphics,
    schematic_plot_document_with_sheets, schematic_plot_document_with_sheets_profiled,
    schematic_plot_document_with_symbols,
};
pub use schematic_power_source::{
    SchematicJumperGroupRecord, SchematicJumperPin, SchematicJumperPinSelector,
    SchematicLibraryJumperGroups, SchematicNativeJumperGroup, SchematicNativePinContact,
    SchematicNativePinContactTarget, SchematicNativePinContacts, SchematicNativePinContext,
    SchematicNativePinContextIssue, SchematicNativePinElectricalType, SchematicNativePinSelector,
    SchematicNativePowerKind, SchematicNativePowerPin, SchematicNativePowerPinFacts,
    SchematicNativePowerPinRecord, SchematicPowerContactIssue, SchematicPowerContactIssueKind,
    SchematicPowerNameSource, SchematicPowerParent, SchematicPowerPinSelection,
    SchematicPowerPlacement, SchematicPowerSelectionInventory, SchematicPowerSourceLimits,
    SchematicPowerSourceView,
};
pub use schematic_source::{
    SCHEMATIC_IU_PER_MM, SchematicBusAlias, SchematicBusEntry, SchematicConnectivity,
    SchematicJunction, SchematicLabel, SchematicLabelScope, SchematicLegacySymbolInstance,
    SchematicLibraryPin, SchematicLibrarySubsymbol, SchematicLibrarySymbol, SchematicNetChain,
    SchematicNoConnect, SchematicPinShape, SchematicPlacedSymbol, SchematicPoint,
    SchematicPolyline, SchematicSheetPin, SchematicSymbolInstance,
    SchematicSymbolInstanceLookupError, SchematicSymbolInstanceVariant, SchematicSymbolPin,
    SchematicSymbolProperty, SchematicSymbolVariantField,
};
pub use schematic_symbol_source::{
    SchematicFieldFrame, SchematicFieldNativeTextSize, SchematicFieldRecord,
    SchematicFieldWithNativeTextSize, SchematicLibrarySource, SchematicPinRecord,
    SchematicPlacedField, SchematicSourceForm, SchematicSymbolSourceView,
};
pub use schematic_terminals::SchematicSymbolTerminal;
pub use source_bundle::{SourceBundle, SourceBundleError, SourceBundleErrorKind, SourceFile};
pub use symbol_authoring::{
    AuthoredPinAlternate, AuthoredPinElectricalType, AuthoredPinGraphicStyle,
    AuthoredPinOrientation, AuthoredSymbol, AuthoredSymbolBodyStyles, AuthoredSymbolColor,
    AuthoredSymbolFill, AuthoredSymbolItem, AuthoredSymbolLibrary, AuthoredSymbolLineStyle,
    AuthoredSymbolPin, AuthoredSymbolPoint, AuthoredSymbolPowerKind, AuthoredSymbolProperty,
    AuthoredSymbolShape, AuthoredSymbolShapeGeometry, AuthoredSymbolStroke, AuthoredSymbolText,
    AuthoredSymbolTextBox, AuthoredSymbolTextEffects, AuthoredSymbolTextHorizontal,
    AuthoredSymbolTextVertical, AuthoredSymbolUnit, KICAD_DEFAULT_PIN_NAME_OFFSET_NM,
    KICAD_DEFAULT_TEXT_SIZE_NM, KICAD_SYMBOL_LIBRARY_VERSION_2025_10_24, SymbolAuthoringLimits,
    escape_lib_item_name, unescape_lib_item_name, unescape_string,
};
pub use symbol_library::{
    ExtractedSchematicSymbol, ExtractedSchematicSymbols, SymbolBooleanField, SymbolLibraryEdit,
    SymbolLibraryView, SymbolSummary, extract_schematic_library_symbols, extract_standalone_symbol,
};
pub use symbol_plot_contract::project_symbol_plot_document_a0;
pub use symbol_plotter_ir::{
    SymbolPlotDocument, SymbolPlotRecord, SymbolPlotSelectorEntry, SymbolPlotSelectors,
    symbol_plot_document, symbol_plot_document_with_text_variables, symbol_plot_selector_inventory,
    symbol_plot_selectors,
};
pub use symbol_text::SymbolTextVariables;
pub use text_bezier::{
    TextBezierError, TextBezierErrorKind, TextBezierOutput, TextPoint, flatten_cubic_bezier,
    flatten_quadratic_bezier,
};
pub use text_block_layout::{
    KICAD_OUTLINE_EM_PER_SIZE, KICAD_TEXT_INTERLINE_FACTOR, KICAD_TEXT_OVERBAR_HEIGHT_RATIO,
    KICAD_TEXT_TAB_WIDTH_FACTOR, PlainTextLayoutOutput, TextBlockLayoutOutput,
    TextBlockLayoutRequest, layout_plain_text_hinted_a0, layout_text_block_hinted_a0,
};
pub use text_contours::{
    TextContour, TextContourError, TextContourErrorKind, TextContourOutput, TextContourRequest,
    shape_text_contours_a0, shape_text_contours_hinted_a0,
};
pub use text_layout::{
    TextHorizontalAlignment, TextLayoutRequest, TextVerticalAlignment, layout_single_line_text_a0,
    layout_single_line_text_hinted_a0,
};
pub use text_linebreak::linebreak_text_block_hinted_a0;
pub use text_metadata::{KiCadColor, KiCadFont, KiCadTextEffects};
pub use text_render_cache::{
    TextRenderCache, TextRenderCacheError, TextRenderCacheErrorKind, TextRenderCachePolygon,
    generate_text_render_cache_a0, generate_text_render_cache_block_hinted_a0,
    generate_text_render_cache_hinted_a0, read_text_render_cache_a0, write_text_render_cache_a0,
};
pub use text_shaping::{
    TEXT_SHAPING_ENGINE, TextShapingError, TextShapingErrorKind, TextShapingOutput, shape_text_a0,
};
pub use text_topology::{TextTopologyOutput, fracture_text_contours_a0};
pub use worksheet::{
    WorksheetBitmap, WorksheetColor, WorksheetCorner, WorksheetDocument, WorksheetFont,
    WorksheetFormat, WorksheetItem, WorksheetLine, WorksheetMetadata, WorksheetPoint,
    WorksheetPolygon, WorksheetRect, WorksheetRepeat, WorksheetSetup, WorksheetText, WorksheetView,
};

pub use sexpr::{
    Error, ErrorKind, ErrorPhase, FormatOptions, Lexer, Patch, Position, Sexp, Token, TokenKind,
    apply_patches, apply_patches_with_limit, build, build_with_limit, format, lex, parse,
    parse_bytes, utf8_text,
};
pub use sexpr_mutation::{
    Walk, find_path, remove_all_elements, remove_element, replace_element, set_value,
    transform_descendants, walk,
};
pub use sexpr_projection::{
    FormSpan, Selector, StructuralIndex, parse_form, read_form_bytes, scan_form_spans,
    scan_reader_form_spans,
};
#[cfg(feature = "measurement")]
#[doc(hidden)]
pub use sexpr_projection::{measure_form_span_sort, measure_reader_form_span_sort};
