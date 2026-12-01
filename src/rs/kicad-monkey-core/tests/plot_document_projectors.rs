use kicad_monkey_contracts::{
    validate_footprint_plot_document, validate_schematic_plot_document,
    validate_symbol_plot_document,
};
use kicad_monkey_core::{
    BoardDimensionRecord, BoardNetClassAssignments, BoardPlotLimits, BoardPlotRecord,
    BoardTextVariables, FootprintPlotLimits, PcbLimits, PlotDocumentMetadata,
    PlotProjectionErrorKind, PlotterOperation, SchematicPlotContext, SchematicPlotOperation,
    SchematicPlotRecord, SchematicStyledThickSegment, SymbolTextVariables, ThickSegment,
    board_plot_artifact_with_sidecars, board_plot_document, footprint_plot_document,
    project_board_plot_artifact_a0, project_board_plot_document_with_metadata_a0,
    project_footprint_plot_document_a0, project_plotter_operation_a0,
    project_schematic_plot_document_a0, project_symbol_plot_document_a0, schematic_plot_document,
    symbol_plot_document_with_text_variables,
};

const FOOTPRINT: &str = r#"(footprint "Direct"
  (version 20240108) (generator pcbnew) (generator_version "9.0")
  (layer "F.Cu")
  (fp_line (start 0 0) (end 2 0) (stroke (width 0.2) (type solid)) (layer "F.SilkS"))
  (pad "1" thru_hole circle (at 1 1) (size 1 1) (drill 0.5) (layers "*.Cu" "*.Mask")))"#;

const SYMBOL_LIBRARY: &str = r#"(kicad_symbol_lib (version 20241209)
  (symbol "Direct" (in_bom yes) (on_board yes)
    (symbol "Direct_1_1"
      (rectangle (start -1 1) (end 1 -1)
        (stroke (width 0.2) (type solid)) (fill (type background))))))"#;

const BOARD: &str = r#"(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6)) (paper "A4")
  (layers (0 "F.Cu" signal) (2 "In1.Cu" power) (31 "B.Cu" signal)
    (36 "B.SilkS" user "Back Silk Screen"))
  (segment (start 0 0) (end 1 0) (width 0.2) (layer "F.Cu") (net 0) (uuid "s")))"#;

const SCHEMATIC: &str = r#"(kicad_sch (version 20250114) (generator eeschema)
  (generator_version "9.0") (uuid direct-schematic) (paper "A4")
  (wire (pts (xy 0 0) (xy 2 0))
    (stroke (width 0) (type default)) (uuid wire-1)))"#;

#[test]
fn direct_footprint_projector_is_typed_and_validated() {
    let plot = footprint_plot_document(FOOTPRINT, FootprintPlotLimits::default()).unwrap();
    let metadata = PlotDocumentMetadata {
        document_id: "direct-mod".to_owned(),
        source_path: Some("Direct.kicad_mod".to_owned()),
    };
    let document = project_footprint_plot_document_a0(plot.clone(), metadata.clone()).unwrap();
    validate_footprint_plot_document(&document).unwrap();
    assert_eq!(document.document_id, "direct-mod");
    assert_eq!(document.total_operations as usize, plot.operations.len());
}

#[test]
fn direct_symbol_projector_numbers_operations_across_subsymbols_without_json() {
    let plot = symbol_plot_document_with_text_variables(
        SYMBOL_LIBRARY,
        "Direct",
        Some(1),
        1,
        &SymbolTextVariables::default(),
    )
    .unwrap();
    let operation_count = plot
        .records
        .iter()
        .map(|record| record.operations.len())
        .sum::<usize>();
    let document = project_symbol_plot_document_a0(
        plot,
        PlotDocumentMetadata {
            document_id: "direct-sym".to_owned(),
            source_path: Some("Direct.kicad_sym".to_owned()),
        },
    )
    .unwrap();
    validate_symbol_plot_document(&document).unwrap();
    assert_eq!(document.total_operations as usize, operation_count);
    assert_eq!(document.records.len(), 2);
    let indexes = document
        .records
        .iter()
        .flat_map(|record| match record {
            kicad_monkey_contracts::generated::symbol_plot_document::SymbolPlotRecord::SymbolHeaderPlotRecord(value) => value.operations.iter(),
            kicad_monkey_contracts::generated::symbol_plot_document::SymbolPlotRecord::LibSubsymbolPlotRecord(value) => value.operations.iter(),
        })
        .map(symbol_operation_index)
        .collect::<Vec<_>>();
    assert_eq!(indexes, (0..operation_count as u32).collect::<Vec<_>>());
}

#[test]
fn board_projection_keeps_complete_layer_facts_atomically_bound() {
    let source = board_plot_artifact_with_sidecars(
        BOARD,
        BoardPlotLimits::default(),
        PcbLimits::default(),
        &BoardNetClassAssignments::default(),
        &BoardTextVariables::default(),
    )
    .unwrap();
    assert_eq!(
        source.render_facts().enabled_layers(),
        ["F.Cu", "In1.Cu", "B.Cu", "B.SilkS"]
    );
    assert_eq!(
        source.render_facts().copper_stack(),
        ["F.Cu", "In1.Cu", "B.Cu"]
    );
    let projected = project_board_plot_artifact_a0(
        source,
        PlotDocumentMetadata {
            document_id: "board-facts".to_owned(),
            source_path: Some("board.kicad_pcb".to_owned()),
        },
    )
    .unwrap();
    assert_eq!(projected.document().document_id, "board-facts");
    assert_eq!(
        projected.render_facts().enabled_layers(),
        ["F.Cu", "In1.Cu", "B.Cu", "B.SilkS"]
    );
}

#[test]
fn projected_board_can_select_one_footprint_without_losing_layer_facts() {
    let board = r#"(kicad_pcb (version 20240108) (generator pcbnew)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user "Front Silk Screen"))
      (footprint "One" (layer "F.Cu") (at 10 20)
        (property "Reference" "R1" (at 0 -1 0) (layer "F.SilkS"))
        (fp_line (start -1 0) (end 1 0) (stroke (width 0.2) (type solid)) (layer "F.SilkS")))
      (footprint "Two" (layer "F.Cu") (at 30 20)
        (property "Reference" "R2" (at 0 -1 0) (layer "F.SilkS"))
        (fp_line (start -2 0) (end 2 0) (stroke (width 0.2) (type solid)) (layer "F.SilkS"))))"#;
    let source = board_plot_artifact_with_sidecars(
        board,
        BoardPlotLimits::default(),
        PcbLimits::default(),
        &BoardNetClassAssignments::default(),
        &BoardTextVariables::default(),
    )
    .unwrap();
    let projected = project_board_plot_artifact_a0(
        source,
        PlotDocumentMetadata {
            document_id: "footprint-selection".to_owned(),
            source_path: None,
        },
    )
    .unwrap();
    let selected = projected.select_footprint_reference("R2");
    assert_eq!(selected.document().records.len(), 1);
    let kicad_monkey_contracts::generated::board_plot_document::BoardPlotRecord::BoardFootprintPlotRecord(record) =
        &selected.document().records[0]
    else {
        panic!("selected record is a footprint");
    };
    assert_eq!(record.reference, "R2");
    assert_eq!(selected.document().total_operations, record.operation_count);
    assert_eq!(
        selected.render_facts().enabled_layers(),
        projected.render_facts().enabled_layers()
    );
}

#[test]
fn typed_board_projection_preserves_numeric_and_model_error_kinds() {
    let metadata = PlotDocumentMetadata {
        document_id: "typed-board-errors".to_owned(),
        source_path: Some("board.kicad_pcb".to_owned()),
    };
    let document = board_plot_document(BOARD, BoardPlotLimits::default()).unwrap();
    // A zero-valued projection ceiling no longer exists (#612); the empty
    // limits project the document.
    project_board_plot_document_with_metadata_a0(document.clone(), metadata.clone())
        .expect("board projects without ceilings");

    let mut numeric_document = document.clone();
    numeric_document.version = i64::MAX;
    let numeric = project_board_plot_document_with_metadata_a0(numeric_document, metadata.clone())
        .unwrap_err();
    assert_eq!(numeric.kind, PlotProjectionErrorKind::NumericRange);

    let mut invalid_document = document;
    invalid_document
        .records
        .push(BoardPlotRecord::Dimension(BoardDimensionRecord {
            uuid: "invalid-dimension".to_owned(),
            layers: vec!["F.Cu".to_owned()],
            dimension_type: "future-kind".to_owned(),
            text: None,
            operations: Vec::new(),
        }));
    let invalid =
        project_board_plot_document_with_metadata_a0(invalid_document, metadata).unwrap_err();
    assert_eq!(invalid.kind, PlotProjectionErrorKind::InvalidModel);
}

#[test]
fn direct_schematic_projector_is_typed_validated_and_fail_closed() {
    let plot = schematic_plot_document(SCHEMATIC, &SchematicPlotContext::default()).unwrap();
    let document = project_schematic_plot_document_a0(&plot).unwrap();
    validate_schematic_plot_document(&document).unwrap();
    assert_eq!(document.document_id, "direct-schematic");

    let mut numeric_plot = plot.clone();
    numeric_plot.canvas.width_nm = i64::MAX;
    let numeric = project_schematic_plot_document_a0(&numeric_plot).unwrap_err();
    assert_eq!(numeric.kind, PlotProjectionErrorKind::NumericRange);

    let mut invalid_plot = plot;
    let SchematicPlotRecord::SheetHeader(header) = &mut invalid_plot.records[0] else {
        panic!("sheet header");
    };
    header.operations.push(SchematicPlotOperation::Plotter(
        PlotterOperation::FlashPadCircle(kicad_monkey_core::FlashPadCircle {
            x: 0,
            y: 0,
            diameter_nm: 1,
            layers: Vec::new(),
            mask_margin_nm: 0,
        }),
    ));
    let invalid = project_schematic_plot_document_a0(&invalid_plot).unwrap_err();
    assert_eq!(invalid.kind, PlotProjectionErrorKind::InvalidModel);
}

#[test]
fn styled_schematic_segment_rejects_metadata_the_legacy_wrapper_dropped() {
    let mut plot = schematic_plot_document(SCHEMATIC, &SchematicPlotContext::default()).unwrap();
    let SchematicPlotRecord::SheetHeader(header) = &mut plot.records[0] else {
        panic!("sheet header");
    };
    header
        .operations
        .push(SchematicPlotOperation::StyledThickSegment(
            SchematicStyledThickSegment {
                segment: ThickSegment {
                    start_x: 0,
                    start_y: 0,
                    end_x: 1,
                    end_y: 1,
                    width_nm: 1,
                    layer: Some("F.Cu".to_owned()),
                    role: None,
                    layers: Vec::new(),
                    mask_margin_nm: None,
                    pad_size_x_nm: None,
                    pad_size_y_nm: None,
                },
                stroke_color: "#000000FF".to_owned(),
            },
        ));
    let error = project_schematic_plot_document_a0(&plot).unwrap_err();
    assert_eq!(error.kind, PlotProjectionErrorKind::InvalidModel);
}

#[test]
fn operation_index_overflow_fails_instead_of_clamping() {
    let plot = footprint_plot_document(FOOTPRINT, FootprintPlotLimits::default()).unwrap();
    let error = project_plotter_operation_a0(usize::MAX, plot.operations[0].clone()).unwrap_err();
    assert!(error.contains("index exceeds uint32"));
}

#[test]
fn direct_projector_classifies_unsafe_coordinates_as_numeric_range() {
    let mut plot = footprint_plot_document(FOOTPRINT, FootprintPlotLimits::default()).unwrap();
    let PlotterOperation::ThickSegment(segment) = &mut plot.operations[0] else {
        panic!("first fixture operation must be a segment");
    };
    segment.start_x = 9_007_199_254_740_992;
    let error = project_footprint_plot_document_a0(
        plot,
        PlotDocumentMetadata {
            document_id: "unsafe-coordinate".to_owned(),
            source_path: None,
        },
    )
    .unwrap_err();
    assert_eq!(error.kind, PlotProjectionErrorKind::NumericRange);
}

fn symbol_operation_index(
    operation: &kicad_monkey_contracts::generated::symbol_plot_document::PlotterOperation,
) -> u32 {
    use kicad_monkey_contracts::generated::symbol_plot_document::PlotterOperation;
    match operation {
        PlotterOperation::ThickSegmentOperation(value) => value.index,
        PlotterOperation::ArcThreePointOperation(value) => value.index,
        PlotterOperation::CircleOperation(value) => value.index,
        PlotterOperation::RectOperation(value) => value.index,
        PlotterOperation::PlotPolyOperation(value) => value.index,
        PlotterOperation::BezierCurveOperation(value) => value.index,
        PlotterOperation::TextOperation(value) => value.index,
        PlotterOperation::PlotImageOperation(value) => value.index,
        PlotterOperation::FlashPadCircleOperation(value) => value.index,
        PlotterOperation::FlashPadOvalOperation(value) => value.index,
        PlotterOperation::FlashPadRectOperation(value) => value.index,
        PlotterOperation::FlashPadRoundRectOperation(value) => value.index,
        PlotterOperation::FlashPadCustomOperation(value) => value.index,
        PlotterOperation::FlashPadTrapezOperation(value) => value.index,
    }
}
