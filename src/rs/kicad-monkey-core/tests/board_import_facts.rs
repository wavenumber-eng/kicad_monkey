use kicad_monkey_core::{
    BoardFootprintOperation, BoardPlotLimits, BoardPlotRecord, BoardViaOperationKind, ErrorKind,
    PcbFamily, PcbLimits, PcbSelection, PcbView, board_import_facts_from_view,
    board_plot_document_with_primary_errors,
};

const BOARD: &str = r#"(kicad_pcb (version 20240108)
  (layers (0 "F.Cu" signal) (2 "In1.Cu" signal) (31 "B.Cu" signal)) (net 1 "N")
  (footprint "Actual:Part" (uuid "fp") (layer "F.Cu") (at 10 20 37)
    (property "Reference" "U1" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1))))
    (property "Value" "REAL" (at 1 0) (layer "F.SilkS") (effects (font (size 1 1))))
    (fp_text user "${VALUE}" (at 0 2) (layer "F.SilkS") (uuid "user") (effects (font (size 1 1))))
    (pad "1" thru_hole circle (uuid "pad") (at 0 0) (size 2 2) (drill 1)
      (layers "*.Cu" "*.Mask") (remove_unused_layers yes) (keep_end_layers no) (net 1 "N"))
    (pad "" np_thru_hole circle (uuid "npth") (at 5 0) (size 1 1) (drill 1) (layers "*.Cu" "*.Mask"))
    (pad "" np_thru_hole rect (uuid "mask") (at 8 0) (size 2 2) (drill 1) (layers "F.Mask")))
  (segment (start 10 20) (end 15 20) (width .2) (layer "F.Cu") (net 1 "N"))
  (via (at 15 20) (size .6) (drill .3) (layers "F.Cu" "B.Cu") (net 1 "N")
    (remove_unused_layers yes) (keep_end_layers no) (uuid "via"))
  (gr_text "BOARD" (at 1 2) (layer "F.SilkS") (uuid "board-text") (effects (font (size 1 1))))
  (gr_line (start 0 0) (end 5 0) (stroke (width .1) (type dash)) (layer "F.SilkS") (uuid "dash"))
  (gr_line (start 0 1) (end 5 1) (stroke (width .1) (type solid)) (layer "F.SilkS") (uuid "ordinary")))"#;

#[test]
fn current_view_facts_match_only_the_consumed_plot_records_and_keep_owner_frames() {
    let view = PcbView::parse(BOARD, PcbLimits::default()).unwrap();
    let facts = board_import_facts_from_view(&view, BoardPlotLimits::default()).unwrap();
    let (plot, errors) =
        board_plot_document_with_primary_errors(BOARD, BoardPlotLimits::default()).unwrap();
    assert!(std::ptr::eq(facts.source().as_ptr(), BOARD.as_ptr()));
    assert_eq!(facts.primary_errors(), errors);
    let text = plot
        .records
        .iter()
        .filter_map(|row| {
            if let BoardPlotRecord::Text(row) = row {
                Some(row.clone())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(facts.board_text(), text);
    let footprint = plot
        .records
        .iter()
        .filter_map(|row| {
            if let BoardPlotRecord::Footprint(row) = row {
                Some(row)
            } else {
                None
            }
        })
        .next()
        .unwrap();
    let mut only_text = footprint.clone();
    only_text
        .operations
        .retain(|row| matches!(row, BoardFootprintOperation::Text { .. }));
    assert_eq!(facts.footprint_text(), [only_text]);
    assert!(facts.footprint_text()[0].operations.iter().any(
        |row| matches!(row, BoardFootprintOperation::Text {operation,..} if operation.text=="REAL")
    ));
    let dash = plot
        .records
        .iter()
        .filter_map(|row| {
            if let BoardPlotRecord::Graphic(row) = row {
                Some(row)
            } else {
                None
            }
        })
        .find(|row| row.uuid == "dash")
        .unwrap();
    assert_eq!(facts.patterned_graphics(), std::slice::from_ref(dash));
    let pad = facts
        .pad_flashes()
        .iter()
        .find(|row| row.uuid.as_deref() == Some("pad"))
        .unwrap();
    let block = footprint
        .operations
        .iter()
        .filter_map(|row| {
            if let BoardFootprintOperation::StartBlock(row) = row {
                Some(row)
            } else {
                None
            }
        })
        .find(|row| row.data_uuid == "pad")
        .unwrap();
    assert_eq!(
        pad.block_layers,
        Some(
            block
                .layers
                .iter()
                .filter(|layer| layer.ends_with(".Cu"))
                .cloned()
                .collect()
        )
    );
    assert_eq!(pad.footprint_index, 0);
    assert!(BOARD[pad.source_range.clone()].starts_with("(pad"));
    let via = plot
        .records
        .iter()
        .find_map(|row| {
            if let BoardPlotRecord::Via(row) = row {
                Some(row)
            } else {
                None
            }
        })
        .unwrap();
    let layers = via
        .operations
        .iter()
        .filter(|op| op.kind == BoardViaOperationKind::Aperture)
        .flat_map(|op| op.layers.iter())
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(facts.via_flashes()[0].layers, layers);
}

#[test]
fn suppressed_npth_missing_blocks_and_emitted_non_copper_blocks_are_distinct() {
    let view = PcbView::parse(BOARD, PcbLimits::default()).unwrap();
    let facts = board_import_facts_from_view(&view, BoardPlotLimits::default()).unwrap();
    let npth = facts
        .pad_flashes()
        .iter()
        .find(|row| row.uuid.as_deref() == Some("npth"))
        .unwrap();
    assert!(npth.suppressed_npth_flash);
    assert_eq!(npth.block_layers, None);
    let mask = facts
        .pad_flashes()
        .iter()
        .find(|row| row.uuid.as_deref() == Some("mask"))
        .unwrap();
    assert!(!mask.suppressed_npth_flash);
    assert_eq!(mask.block_layers, Some(vec![]));
    let isolated = BOARD
        .replace(
            "(segment (start 10 20) (end 15 20) (width .2) (layer \"F.Cu\") (net 1 \"N\"))",
            "",
        )
        .replace(
            "(layers \"*.Cu\" \"*.Mask\") (remove_unused_layers",
            "(layers \"*.Cu\") (remove_unused_layers",
        );
    let view = PcbView::parse(&isolated, PcbLimits::default()).unwrap();
    let facts = board_import_facts_from_view(&view, BoardPlotLimits::default()).unwrap();
    assert_eq!(
        facts
            .pad_flashes()
            .iter()
            .find(|row| row.uuid.as_deref() == Some("pad"))
            .unwrap()
            .block_layers,
        None
    );
    assert!(
        facts.via_flashes()[0].layers.is_empty(),
        "unique drill-only via is known empty"
    );
}

#[test]
fn primary_capability_recovery_keeps_scalar_values_and_other_drawings() {
    let source = r#"(kicad_pcb (version 20240108)
      (footprint "Proof" (uuid fp) (layer "F.Cu") (at 10 20)
        (fp_text reference "OLD" (at 1 2 20) (layer "F.SilkS") (effects (font (size 1 1)))
          (render_cache "OLD" 20 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))))
        (property "Reference" "NEW")
        (property "Value" "GOOD" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1))))))"#;
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    let facts = board_import_facts_from_view(&view, BoardPlotLimits::default()).unwrap();
    let (plot, errors) =
        board_plot_document_with_primary_errors(source, BoardPlotLimits::default()).unwrap();
    assert_eq!(facts.primary_errors(), errors);
    assert_eq!(errors.len(), 1);
    assert_eq!(facts.footprint_text()[0].reference, "NEW");
    let BoardPlotRecord::Footprint(legacy) = &plot.records[0] else {
        panic!("footprint")
    };
    assert_eq!(&facts.footprint_text()[0], legacy);
    assert_eq!(facts.footprint_text()[0].operations.iter().filter(|op|matches!(op,BoardFootprintOperation::Text{operation,..} if operation.text=="GOOD")).count(),1);
    let malformed = source.replace(
        "(property \"Value\" \"GOOD\" (at 0 0)",
        "(property \"Value\" \"GOOD\" (hide invalid) (at 0 0)",
    );
    let view = PcbView::parse(&malformed, PcbLimits::default()).unwrap();
    assert!(
        board_import_facts_from_view(&view, BoardPlotLimits::default()).is_err(),
        "recognized malformed source is not a recoverable absence"
    );
}

#[test]
fn omitted_drawing_outputs_do_not_consume_fact_budgets_or_qualify_their_capability() {
    let source = r#"(kicad_pcb (gr_line (start 0 0) (end 1 0) (stroke (width .1) (type solid)))
      (gr_text_box "A A" (start 0 0) (end 5.19 2) (angle 90) (effects (font (size 1 2.1)))
        (render_cache "A
A" 90 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))))"#;
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    let facts = board_import_facts_from_view(
        &view,
        BoardPlotLimits {
            max_operations: 0,
            max_points: 0,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(facts.patterned_graphics().is_empty() && facts.board_text().is_empty());
    assert!(
        board_plot_document_with_primary_errors(source, BoardPlotLimits::default()).is_err(),
        "ordinary full plot still owns the unsupported text-box drawing"
    );
    assert!(
        PcbView::parse("(kicad_pcb (gr_line", PcbLimits::default()).is_err(),
        "malformed required syntax remains strict"
    );
    for route in [
        "(segment (end 1 0) (width .2) (layer \"F.Cu\"))",
        "(arc (mid 1 1) (end 2 0) (width .2) (layer \"F.Cu\"))",
    ] {
        let source = format!("(kicad_pcb (layers (0 \"F.Cu\" signal)) {route})");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(
            board_import_facts_from_view(&view, BoardPlotLimits::default()).is_err(),
            "a malformed route stays strict when no flash needs routes: {route}"
        );
    }
}

#[test]
fn current_view_selection_and_consumed_fact_limits_are_checked() {
    let incomplete = PcbView::parse_selected(
        BOARD,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::Layers),
    )
    .unwrap();
    assert!(board_import_facts_from_view(&incomplete, BoardPlotLimits::default()).is_err());
    let view = PcbView::parse(BOARD, PcbLimits::default()).unwrap();
    for limits in [
        BoardPlotLimits {
            max_source_bytes: 1,
            ..Default::default()
        },
        BoardPlotLimits {
            max_graphics: 0,
            ..Default::default()
        },
        BoardPlotLimits {
            max_operations: 0,
            ..Default::default()
        },
        BoardPlotLimits {
            max_metadata_bytes: 0,
            ..Default::default()
        },
        BoardPlotLimits {
            max_text_bytes: 0,
            ..Default::default()
        },
    ] {
        assert_eq!(
            board_import_facts_from_view(&view, limits)
                .unwrap_err()
                .kind,
            ErrorKind::ResourceLimit
        );
    }
    let huge = r#"(kicad_pcb (footprint "X" (layer "F.Cu") (pad "1" smd custom (at 0 0) (size 1 1) (layers "F.Cu")
      (options (clearance outline) (anchor rect)) (primitives (gr_poly (pts (xy 0 0) (xy 1 0) (xy 1 1)) (width 0) (fill yes))))))"#;
    let view = PcbView::parse(huge, PcbLimits::default()).unwrap();
    assert_eq!(
        board_import_facts_from_view(
            &view,
            BoardPlotLimits {
                max_input_points: 2,
                ..Default::default()
            }
        )
        .unwrap_err()
        .kind,
        ErrorKind::ResourceLimit
    );
}
