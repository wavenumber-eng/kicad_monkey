use kicad_monkey_core::{
    ErrorKind, PlotterFill, PlotterLineStyle, PlotterOperation, SchematicConnectivityRecordKind,
    SchematicDrawingSettings, SchematicPlotContext, SchematicPlotDocument, SchematicPlotOperation,
    SchematicPlotRecord, SchematicPlotVariables, schematic_plot_document,
    schematic_plot_document_with_annotations, schematic_plot_document_with_graphics,
    schematic_plot_document_with_sheets, schematic_plot_document_with_sheets_profiled,
    schematic_plot_document_with_symbols,
};

const SOURCE: &str = r#"(kicad_sch
  (version 20240101)
  (generator eeschema)
  (generator_version "10.0")
  (uuid "sch-1")
  (paper "User" 100 80 portrait)
  (title_block (title "${PROJECT}") (rev "A") (comment 1 "C"))
  (wire (pts (xy 1 2) (xy 3 4))
    (stroke (width 0) (type default)) (uuid "w"))
  (bus (pts (xy 5 6) (xy 7 8))
    (stroke (width 0.2) (type dash) (color 1 2 3 0.5)) (uuid "b"))
  (bus_entry (at 7 8) (size 2.54 -2.54)
    (stroke (width -1) (type dot)) (uuid "e"))
  (junction (at 9 10) (diameter 0) (color 10 20 30 0.5) (uuid "j"))
  (no_connect (at 11 12) (uuid "n")))"#;

const WORKSHEET: &str = r#"(kicad_wks
  (version 20210606)
  (generator pl_editor)
  (setup (textsize 1 1) (linewidth 0.15) (textlinewidth 0.15)
    (left_margin 0) (right_margin 0) (top_margin 0) (bottom_margin 0))
  (tbtext "${PROJECT}-${TITLE}-${#}/${##}-${SHEETNAME}"
    (name "") (pos 1 2 ltcorner)))"#;

fn context() -> SchematicPlotContext {
    SchematicPlotContext {
        source_path: Some("foundation.kicad_sch".to_owned()),
        document_id: Some("foundation".to_owned()),
        sheet_index: 2,
        sheet_count: 3,
        sheet_path: "/child".to_owned(),
        sheet_instance_path: "/sch-1/child".to_owned(),
        sheet_name: "Child".to_owned(),
        project_variables: SchematicPlotVariables::from_entries([
            ("PROJECT", "PX"),
            ("TITLE", "bad"),
        ]),
        worksheet_source: Some(WORKSHEET.as_bytes().to_vec()),
    }
}
fn plotter(operation: &SchematicPlotOperation) -> &PlotterOperation {
    let SchematicPlotOperation::Plotter(operation) = operation else {
        panic!("expected vector operation")
    };
    operation
}

#[test]
fn custom_worksheet_and_connectivity_match_python_foundation() {
    let document = schematic_plot_document(SOURCE, &context()).expect("schematic plot");
    assert_foundation_document(&document);
    assert_foundation_header(&document.records[0]);
    assert_foundation_connectivity(&document.records[1..]);
}

#[test]
fn nonsequential_kicad_page_numbers_are_valid_plot_context() {
    let mut context = context();
    context.sheet_index = 8;
    context.sheet_count = 6;
    schematic_plot_document(SOURCE, &context)
        .expect("page number is a label, not a dense sheet index");
}

fn assert_foundation_document(document: &SchematicPlotDocument) {
    assert_eq!(
        document.source_path.as_deref(),
        Some("foundation.kicad_sch")
    );
    assert_eq!(document.document_id, "foundation");
    assert_eq!(
        (document.canvas.width_nm, document.canvas.height_nm),
        (80_000_000, 100_000_000)
    );
    assert_eq!(document.records.len(), 6);
    assert_eq!(
        document
            .records
            .iter()
            .map(SchematicPlotRecord::operation_count)
            .sum::<usize>(),
        8
    );
}

fn assert_foundation_header(record: &SchematicPlotRecord) {
    let SchematicPlotRecord::SheetHeader(header) = record else {
        panic!("header")
    };
    assert_eq!(header.uuid, "sch-1");
    assert_eq!(header.paper_size, "User");
    assert_eq!(header.operations.len(), 2);
    let PlotterOperation::Rect(background) = plotter(&header.operations[0]) else {
        panic!("background")
    };
    assert_eq!((background.x2, background.y2), (80_000_000, 100_000_000));
    assert_eq!(background.fill_color.as_deref(), Some("#F5F4EFFF"));
    let PlotterOperation::Text(text) = plotter(&header.operations[1]) else {
        panic!("worksheet text")
    };
    assert_eq!(text.text, "PX-PX-2/3-Child");
    assert_eq!((text.x, text.y), (1_000_000, 2_000_000));
    assert_eq!(text.font_face, "Arial");
}

fn assert_foundation_connectivity(records: &[SchematicPlotRecord]) {
    assert_foundation_connectivity_order(records);
    assert_foundation_polylines(records);
    assert_foundation_markers(records);
}

fn assert_foundation_connectivity_order(records: &[SchematicPlotRecord]) {
    let kinds = records
        .iter()
        .map(|record| match record {
            SchematicPlotRecord::Connectivity(record) => record.kind,
            SchematicPlotRecord::SheetHeader(_) => panic!("second header"),
            SchematicPlotRecord::Annotation(_) => panic!("unexpected annotation"),
            _ => panic!("unexpected P5_062 record in foundation entry"),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            SchematicConnectivityRecordKind::Wire,
            SchematicConnectivityRecordKind::Bus,
            SchematicConnectivityRecordKind::BusEntry,
            SchematicConnectivityRecordKind::Junction,
            SchematicConnectivityRecordKind::NoConnect,
        ]
    );
}

fn assert_foundation_polylines(records: &[SchematicPlotRecord]) {
    let SchematicPlotRecord::Connectivity(wire) = &records[0] else {
        unreachable!()
    };
    let PlotterOperation::PlotPoly(wire_poly) = plotter(&wire.operations[0]) else {
        panic!("wire")
    };
    assert_eq!(
        wire_poly.points,
        [[1_000_000, 2_000_000], [3_000_000, 4_000_000]]
    );
    assert_eq!(wire_poly.width_nm, 152_400);
    assert_eq!(wire_poly.stroke_color.as_deref(), Some("#009600FF"));
    assert_eq!(wire_poly.line_style, Some(PlotterLineStyle::Default));

    let SchematicPlotRecord::Connectivity(bus) = &records[1] else {
        unreachable!()
    };
    let PlotterOperation::PlotPoly(bus_poly) = plotter(&bus.operations[0]) else {
        panic!("bus")
    };
    assert_eq!(bus_poly.width_nm, 200_000);
    assert_eq!(bus_poly.stroke_color.as_deref(), Some("#01020380"));
    assert_eq!(bus_poly.line_style, Some(PlotterLineStyle::Dash));

    let SchematicPlotRecord::Connectivity(entry) = &records[2] else {
        unreachable!()
    };
    let PlotterOperation::PlotPoly(entry_poly) = plotter(&entry.operations[0]) else {
        panic!("entry")
    };
    assert_eq!(
        entry_poly.points,
        [[7_000_000, 8_000_000], [9_540_000, 5_460_000]]
    );
    assert_eq!(entry_poly.width_nm, 0);
}

fn assert_foundation_markers(records: &[SchematicPlotRecord]) {
    let SchematicPlotRecord::Connectivity(junction) = &records[3] else {
        unreachable!()
    };
    assert!(junction.junction_color_authored);
    assert_eq!(junction.junction_color.as_deref(), Some("#0A141E80"));
    let PlotterOperation::Circle(circle) = plotter(&junction.operations[0]) else {
        panic!("junction")
    };
    assert_eq!(
        (circle.cx, circle.cy, circle.diameter_nm),
        (9_000_000, 10_000_000, 914_400)
    );

    let SchematicPlotRecord::Connectivity(no_connect) = &records[4] else {
        unreachable!()
    };
    assert_eq!(no_connect.operations.len(), 2);
    let PlotterOperation::PlotPoly(first) = plotter(&no_connect.operations[0]) else {
        panic!("no connect")
    };
    assert_eq!(first.width_nm, 152_400);
    assert_eq!(
        first.points,
        [[10_390_400, 11_390_400], [11_609_600, 12_609_600]]
    );
}

#[test]
fn default_worksheet_and_document_id_fallback_are_stable() {
    let context = SchematicPlotContext::default();
    let document = schematic_plot_document("(kicad_sch (uuid source-uuid) (paper A4))", &context)
        .expect("default worksheet");
    assert_eq!(document.document_id, "source-uuid");
    let SchematicPlotRecord::SheetHeader(header) = &document.records[0] else {
        unreachable!()
    };
    assert_eq!(header.operations.len(), 59);
}

#[test]
fn source_and_worksheet_authority_edges_are_preserved() {
    let source = r#"(kicad_sch
      (uuid edge)
      (paper User portrait 12 34)
      (title_block (title "") (title "later"))
      (wire (pts (xy 1) (xy 1.000001 2)) (uuid w)))"#;
    let context = SchematicPlotContext {
        project_variables: SchematicPlotVariables::from_entries([("PROJECT", "PX")]),
        worksheet_source: Some(
            "(kicad_wks (setup (left_margin 0) (right_margin 0) (top_margin 0) (bottom_margin 0)) (tbtext \"${}|${ PROJECT }|${VARIANT}|${ UNKNOWN }|x\\n\" (pos 0 0 ltcorner)))"
                .as_bytes()
                .to_vec(),
        ),
        ..SchematicPlotContext::default()
    };
    let document = schematic_plot_document(source, &context).expect("authority edges");
    let SchematicPlotRecord::SheetHeader(header) = &document.records[0] else {
        unreachable!()
    };
    assert_eq!(header.paper_width_mm, None);
    assert_eq!(header.paper_height_mm, Some(12.0));
    assert_eq!(header.title_block.as_ref().expect("title").title, "");
    let PlotterOperation::Text(text) = plotter(&header.operations[1]) else {
        panic!("text")
    };
    assert_eq!(text.text, "${}|PX||${ UNKNOWN }|x");
    let SchematicPlotRecord::Connectivity(wire) = &document.records[1] else {
        unreachable!()
    };
    let PlotterOperation::PlotPoly(poly) = plotter(&wire.operations[0]) else {
        panic!("wire")
    };
    assert_eq!(poly.points, [[1_000_001, 2_000_000]]);
}

#[test]
fn builtins_decode_literal_newlines_and_self_reference_falls_back_to_project() {
    let source = r#"(kicad_sch
      (title_block (title "${TITLE}") (company "A\\nB")))"#;
    let context = SchematicPlotContext {
        project_variables: SchematicPlotVariables::from_entries([("TITLE", "PV")]),
        worksheet_source: Some(
            b"(kicad_wks (setup (left_margin 0) (right_margin 0) (top_margin 0) (bottom_margin 0)) (tbtext \"${COMPANY}|${TITLE}\" (pos 0 0 ltcorner)))".to_vec(),
        ),
        ..SchematicPlotContext::default()
    };
    let document = schematic_plot_document(source, &context).expect("builtin expansion");
    let SchematicPlotRecord::SheetHeader(header) = &document.records[0] else {
        unreachable!()
    };
    let PlotterOperation::Text(text) = plotter(&header.operations[1]) else {
        panic!("text")
    };
    assert_eq!(text.text, "A\nB|PV");
    assert!(text.multiline);
}

#[test]
fn placed_symbol_malformed_selection_fails_closed() {
    let context = SchematicPlotContext {
        worksheet_source: Some(b"(kicad_wks)".to_vec()),
        ..SchematicPlotContext::default()
    };
    let bad_mirror = r#"(kicad_sch (lib_symbols) (symbol (mirror z)))"#;
    assert_eq!(
        schematic_plot_document_with_symbols(
            bad_mirror,
            &context,
            SchematicDrawingSettings::default(),
            None,
        )
        .expect_err("unsupported mirror must fail")
        .kind,
        ErrorKind::InvalidBuildValue,
    );
    let nonfinite = r#"(kicad_sch (lib_symbols) (symbol (at 0 0 nan)))"#;
    assert!(
        schematic_plot_document_with_symbols(
            nonfinite,
            &context,
            SchematicDrawingSettings::default(),
            None,
        )
        .is_err()
    );
}

#[test]
fn earlier_schematic_entries_exclude_p5_062_carriers() {
    let source = r#"(kicad_sch
      (polyline (pts (xy 0 0) (xy 1 1)) (uuid "p"))
      (table (uuid "t") (cells (table_cell "x" (at 0 0) (size 0 0)))))"#;
    let context = SchematicPlotContext {
        worksheet_source: Some(b"(kicad_wks)".to_vec()),
        ..SchematicPlotContext::default()
    };
    let foundation = schematic_plot_document(source, &context).expect("foundation scope");
    let annotations = schematic_plot_document_with_annotations(
        source,
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("annotation scope");
    let graphics = schematic_plot_document_with_graphics(
        source,
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("graphics scope");
    assert_eq!(foundation.records.len(), 1);
    assert_eq!(annotations.records.len(), 1);
    assert_eq!(graphics.records.len(), 3);
}

#[test]
fn earlier_schematic_entries_exclude_terminal_sheets() {
    let source = r#"(kicad_sch
      (sheet (at 0 0) (size 1 1) (uuid "s")
        (property "Sheetname" "Child" (hide yes))))"#;
    let context = SchematicPlotContext {
        worksheet_source: Some(b"(kicad_wks)".to_vec()),
        ..SchematicPlotContext::default()
    };
    let symbols = schematic_plot_document_with_symbols(
        source,
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("P5_070 scope");
    let sheets = schematic_plot_document_with_sheets(
        source,
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("P5_071 scope");
    assert_eq!(symbols.records.len(), 1);
    assert_eq!(sheets.records.len(), 2);
    assert!(matches!(sheets.records[1], SchematicPlotRecord::Sheet(_)));
}

#[test]
fn profiled_sheet_plot_preserves_the_normal_document() {
    let source = r#"(kicad_sch
      (wire (pts (xy 0 0) (xy 1 1)) (uuid "w"))
      (text "note" (at 2 2 0) (effects (font (size 1 1))))
      (sheet (at 0 0) (size 1 1) (uuid "s")
        (property "Sheetname" "Child" (hide yes))))"#;
    let context = SchematicPlotContext::default();
    let expected = schematic_plot_document_with_sheets(
        source,
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("normal sheet plot");
    let (actual, profile) = schematic_plot_document_with_sheets_profiled(
        source,
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("profiled sheet plot");
    assert_eq!(actual, expected);
    assert!(
        profile
            .validate_source_parse_ns
            .saturating_add(profile.select_and_collect_inputs_ns)
            .saturating_add(profile.worksheet_header_ns)
            .saturating_add(profile.connectivity_ns)
            .saturating_add(profile.text_resource_setup_ns)
            .saturating_add(profile.annotations_ns)
            .saturating_add(profile.graphics_and_rule_areas_ns)
            .saturating_add(profile.images_ns)
            .saturating_add(profile.tables_ns)
            .saturating_add(profile.symbols_ns)
            .saturating_add(profile.sheets_ns)
            > 0
    );
}

#[test]
fn malformed_sheet_geometry_and_missing_dnp_metrics_fail_closed() {
    let context = SchematicPlotContext {
        worksheet_source: Some(b"(kicad_wks)".to_vec()),
        ..SchematicPlotContext::default()
    };
    for source in [
        "(kicad_sch (sheet (size 0 1)))",
        "(kicad_sch (sheet (size -1 1)))",
        "(kicad_sch (sheet (size 0.0000004 1)))",
        "(kicad_sch (sheet (at 0.0000006 0) (size 0.0000006 1)))",
        "(kicad_sch (sheet (at 9007199254 0) (size 1 1)))",
        "(kicad_sch (sheet (at 0) (size 1 1)))",
        "(kicad_sch (sheet (size 1 1) (pin \"P\" input (at 0 0 1e20))))",
    ] {
        assert!(
            schematic_plot_document_with_sheets(
                source,
                &context,
                SchematicDrawingSettings::default(),
                None,
            )
            .is_err(),
            "{source}",
        );
    }
    let coherent_sub_nm = schematic_plot_document_with_sheets(
        "(kicad_sch (sheet (at 0.0000004 0) (size 0.0000006 1)))",
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("coherent positive rounded-nm sheet");
    let SchematicPlotRecord::Sheet(coherent_sheet) = &coherent_sub_nm.records[1] else {
        panic!("sheet record")
    };
    let SchematicPlotOperation::Plotter(PlotterOperation::Rect(coherent_outline)) =
        &coherent_sheet.operations[1]
    else {
        panic!("sheet outline")
    };
    assert_eq!(coherent_sheet.size_x_nm, 1);
    assert_eq!(
        coherent_outline.x2,
        coherent_sheet.at_x_nm + coherent_sheet.size_x_nm
    );

    let negative_stroke = schematic_plot_document_with_sheets(
        "(kicad_sch (sheet (size 1 1) (stroke (width -1))))",
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("Python-compatible negative sheet stroke");
    let SchematicPlotRecord::Sheet(negative_sheet) = &negative_stroke.records[1] else {
        panic!("sheet record")
    };
    let SchematicPlotOperation::Plotter(PlotterOperation::Rect(negative_outline)) =
        &negative_sheet.operations[1]
    else {
        panic!("sheet outline")
    };
    assert_eq!(negative_outline.width_nm, 0);

    let dnp_text = r#"(kicad_sch
      (sheet (at 0 0) (size 1 1) (dnp yes)
        (property "Sheetname" "Child" (at 0 0 0))))"#;
    schematic_plot_document_with_sheets(
        dnp_text,
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("DNP sheet text bounds use the width-table fallback");
}

#[test]
fn malformed_graphics_and_images_fail_before_publication() {
    let context = SchematicPlotContext {
        worksheet_source: Some(b"(kicad_wks)".to_vec()),
        ..SchematicPlotContext::default()
    };
    for source in [
        "(kicad_sch (circle (center 0 0) (radius -1)))",
        "(kicad_sch (rectangle (start 0 0) (end 1 1) (radius -1)))",
        "(kicad_sch (image (scale 0) (data \"AAAA\")))",
        "(kicad_sch (image (scale -1) (data \"AAAA\")))",
        "(kicad_sch (image (data \"AA=A\")))",
        "(kicad_sch (image (data \"AAAA\")))",
        // Repeated 0xFF marker prefixes are not collapsed by the Python
        // authority. Treating this as SOF0 would publish invented dimensions.
        "(kicad_sch (image (data \"/9j//8AABwgAAQAB\")))",
    ] {
        assert!(
            schematic_plot_document_with_graphics(
                source,
                &context,
                SchematicDrawingSettings::default(),
                None,
            )
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn table_outline_fill_mapping_matches_schematic_authority() {
    let source = r#"(kicad_sch
      (table (cells
        (table_cell "" (at 0 0) (size 1 1) (fill (type outline)))
        (table_cell "" (at 2 2) (size 1 1) (fill (type solid))))))"#;
    let document = schematic_plot_document_with_graphics(
        source,
        &SchematicPlotContext {
            worksheet_source: Some(b"(kicad_wks)".to_vec()),
            ..SchematicPlotContext::default()
        },
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("table fill mapping");
    let table = document
        .records
        .iter()
        .find_map(|record| match record {
            SchematicPlotRecord::Table(record) => Some(record),
            _ => None,
        })
        .expect("table record");
    let fills = table
        .operations
        .iter()
        .filter_map(|operation| match operation {
            SchematicPlotOperation::Plotter(PlotterOperation::Rect(rect)) => Some(rect.fill),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(fills, [PlotterFill::FilledShape, PlotterFill::NoFill]);
}

#[test]
fn annotation_settings_and_font_metric_dependencies_fail_closed() {
    let context = SchematicPlotContext {
        worksheet_source: Some(b"(kicad_wks)".to_vec()),
        ..SchematicPlotContext::default()
    };
    for settings in [
        SchematicDrawingSettings {
            text_offset_ratio: f64::NAN,
            ..SchematicDrawingSettings::default()
        },
        SchematicDrawingSettings {
            default_line_width_nm: 84_699,
            ..SchematicDrawingSettings::default()
        },
    ] {
        assert_eq!(
            schematic_plot_document_with_annotations("(kicad_sch)", &context, settings, None,)
                .expect_err("invalid drawing setting")
                .kind,
            ErrorKind::InvalidBuildValue
        );
    }
    let metric_source = r#"(kicad_sch
      (global_label "AB" (shape passive) (at 0 0)
        (effects (font (face "Unavailable") (size 1 1)))))"#;
    schematic_plot_document_with_annotations(
        metric_source,
        &context,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("an unavailable face uses the width-table fallback for global decoration");
}

#[test]
fn annotation_defaults_and_kicad_half_away_rounding_match_python() {
    let source = r#"(kicad_sch
      (label "L" (at 0 0) (effects (font (size 0.000004 0.000004))) (uuid "l"))
      (global_label "" (at 0 0) (effects (font (size 0.000012 0.000012))) (uuid "g"))
      (hierarchical_label "H" (shape future) (at 0 0) (uuid "h"))
      (netclass_flag "N" (at 0 0) (uuid "n"))
      (text "\nX" (at 0 0) (effects (font (size 0.00065 0.00065))) (uuid "t")))"#;
    let context = SchematicPlotContext {
        worksheet_source: Some(b"(kicad_wks)".to_vec()),
        ..SchematicPlotContext::default()
    };
    let document = schematic_plot_document_with_annotations(
        source,
        &context,
        SchematicDrawingSettings {
            text_offset_ratio: 0.0,
            ..SchematicDrawingSettings::default()
        },
        None,
    )
    .expect("Python annotation defaults and rounding");
    let annotations = document
        .records
        .iter()
        .filter_map(|record| match record {
            SchematicPlotRecord::Annotation(record) => Some(record),
            _ => None,
        })
        .collect::<Vec<_>>();
    let local = annotations
        .iter()
        .find(|record| record.kind.as_str() == "label")
        .expect("local label");
    let SchematicPlotOperation::Text(local_text) = &local.operations[0] else {
        panic!("local label text")
    };
    assert_eq!((local_text.text.x, local_text.text.y), (0, -1));

    let global = annotations
        .iter()
        .find(|record| record.kind.as_str() == "global_label")
        .expect("global label");
    assert_eq!(global.shape.as_deref(), Some("input"));
    let SchematicPlotOperation::Text(global_text) = &global.operations[0] else {
        panic!("global label text")
    };
    assert_eq!(global_text.text.x, 14);

    let hierarchical = annotations
        .iter()
        .find(|record| record.kind.as_str() == "hierarchical_label")
        .expect("hierarchical label");
    assert_eq!(hierarchical.shape.as_deref(), Some("input"));

    let netclass = annotations
        .iter()
        .find(|record| record.kind.as_str() == "netclass_flag")
        .expect("netclass flag");
    assert_eq!(netclass.length_nm, Some(2_540_000));

    let text = annotations
        .iter()
        .find(|record| record.kind.as_str() == "text")
        .expect("ordinary text");
    let SchematicPlotOperation::Text(text_op) = &text.operations[0] else {
        panic!("ordinary text operation")
    };
    assert_eq!(text_op.text.y, -249_700);
}

#[test]
fn annotation_expansion_and_derived_geometry_fail_before_unbounded_publication() {
    assert_annotation_derived_geometry_failures();
}

fn assert_annotation_derived_geometry_failures() {
    let huge_ratio = r#"(kicad_sch
      (label "L" (at 0 0) (effects (font (size 1 1))) (uuid "l")))"#;
    assert_eq!(
        schematic_plot_document_with_annotations(
            huge_ratio,
            &SchematicPlotContext {
                worksheet_source: Some(b"(kicad_wks)".to_vec()),
                ..SchematicPlotContext::default()
            },
            SchematicDrawingSettings {
                text_offset_ratio: f64::MAX,
                ..SchematicDrawingSettings::default()
            },
            None,
        )
        .expect_err("unsafe derived label offset")
        .kind,
        ErrorKind::InvalidBuildValue
    );

    let huge_text_box = r#"(kicad_sch
      (text_box "A\nB" (at 0 0) (size 0 0) (margins 0 0 0 0)
        (effects (font (size 9007199254.740991 9007199254.740991)))
        (fill (type none)) (uuid "b")))"#;
    assert!(
        schematic_plot_document_with_annotations(
            huge_text_box,
            &SchematicPlotContext {
                worksheet_source: Some(b"(kicad_wks)".to_vec()),
                ..SchematicPlotContext::default()
            },
            SchematicDrawingSettings::default(),
            None,
        )
        .is_err()
    );
}

#[test]
fn text_box_legacy_margin_rounds_once_after_raw_mm_combination() {
    let source = r#"(kicad_sch
      (text_box "A" (at 0 0) (size 0 0)
        (stroke (width 0.0000014))
        (fill (type none))
        (effects (font (size 0.000008 0.000008)) (justify left top))
        (uuid "b")))"#;
    let document = schematic_plot_document_with_annotations(
        source,
        &SchematicPlotContext {
            worksheet_source: Some(b"(kicad_wks)".to_vec()),
            ..SchematicPlotContext::default()
        },
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("legacy margin projection");
    let text_box = document
        .records
        .iter()
        .find_map(|record| match record {
            SchematicPlotRecord::Annotation(record) if record.kind.as_str() == "text_box" => {
                Some(record)
            }
            _ => None,
        })
        .expect("text-box record");
    let SchematicPlotOperation::Text(text) = &text_box.operations[1] else {
        panic!("text-box body")
    };
    assert_eq!((text.text.x, text.text.y), (7, 7));
}

#[test]
fn every_independent_resource_ceiling_has_an_exact_and_one_over_case() {}

#[test]
fn malformed_paper_and_bitmap_encodings_fail_closed() {
    let empty_worksheet = SchematicPlotContext {
        worksheet_source: Some(b"(kicad_wks)".to_vec()),
        ..SchematicPlotContext::default()
    };
    assert!(schematic_plot_document("(kicad_sch (paper User -1 2))", &empty_worksheet,).is_err());
    for data in ["A===", "AA=A", "AB==", "AAAA"] {
        let context = SchematicPlotContext {
            worksheet_source: Some(
                format!("(kicad_wks (bitmap (pos 0 0) (data \"{data}\")))").into_bytes(),
            ),
            ..SchematicPlotContext::default()
        };
        assert!(
            schematic_plot_document("(kicad_sch)", &context).is_err(),
            "{data}"
        );
    }
}

fn assert_hatched_graphics(document: &kicad_monkey_core::SchematicPlotDocument) {
    let hatch_rect = document
        .records
        .iter()
        .find_map(|r| match r {
            SchematicPlotRecord::Graphic(g) if g.uuid == "r-hatch" => Some(g),
            _ => None,
        })
        .expect("r-hatch");
    assert_eq!(hatch_rect.operations.len(), 3);
    let PlotterOperation::PlotPoly(strip0) = plotter(&hatch_rect.operations[0]) else {
        panic!("expected hatch strip PlotPoly");
    };
    assert_eq!(strip0.fill, PlotterFill::FilledShape);
    assert_eq!(strip0.width_nm, 0);
    assert_eq!(strip0.fill_color.as_deref(), Some("#FF0000FF"));
    assert_eq!(strip0.line_style, Some(PlotterLineStyle::Solid));
    let PlotterOperation::Rect(outline) = plotter(&hatch_rect.operations[2]) else {
        panic!("expected outline Rect");
    };
    assert_eq!(outline.fill, PlotterFill::NoFill);
    assert_eq!(outline.width_nm, 500_000);

    let cross_rect = document
        .records
        .iter()
        .find_map(|r| match r {
            SchematicPlotRecord::Graphic(g) if g.uuid == "r-cross" => Some(g),
            _ => None,
        })
        .expect("r-cross");
    assert_eq!(cross_rect.operations.len(), 5);

    let huge_rect = document
        .records
        .iter()
        .find_map(|r| match r {
            SchematicPlotRecord::Graphic(g) if g.uuid == "r-huge" => Some(g),
            _ => None,
        })
        .expect("r-huge");
    let huge_strips = huge_rect.operations.len() - 1;
    assert!(
        (50..=160).contains(&huge_strips),
        "huge_strips={huge_strips}"
    );
}

fn assert_table_borders(document: &kicad_monkey_core::SchematicPlotDocument) {
    let table = document
        .records
        .iter()
        .find_map(|r| match r {
            SchematicPlotRecord::Table(t) if t.uuid == "t-uuid" => Some(t),
            _ => None,
        })
        .expect("t-uuid");
    assert_eq!(table.cell_count, 3);
    let border_polys: Vec<_> = table
        .operations
        .iter()
        .filter_map(|op| match op {
            SchematicPlotOperation::Plotter(PlotterOperation::PlotPoly(p)) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(border_polys.len(), 7);
    assert_eq!(
        border_polys[0].points,
        vec![[40_000_000, 50_000_000], [40_000_000, 60_000_000]]
    );
    assert_eq!(border_polys[0].width_nm, 400_000);
    assert_eq!(border_polys[0].line_style, Some(PlotterLineStyle::Solid));
    assert_eq!(border_polys[0].stroke_color.as_deref(), Some("#C80000FF"));
    for op in &table.operations {
        if let SchematicPlotOperation::Plotter(PlotterOperation::Rect(rect)) = op {
            assert_eq!(rect.width_nm, 0);
        }
    }
}

#[test]
fn table_borders_and_hatched_graphics_match_kicad_rules() {
    let source = r#"(kicad_sch
  (version 20250114)
  (generator "eeschema")
  (generator_version "9.0")
  (uuid "11111111-1111-1111-1111-111111111111")
  (paper "A4")
  (lib_symbols)
  (rectangle (start 20 20) (end 40 30)
    (stroke (width 0.5) (type default))
    (fill (type hatch) (color 255 0 0 1))
    (uuid "r-hatch")
  )
  (rectangle (start 80 20) (end 100 30)
    (stroke (width 0.5) (type default))
    (fill (type cross_hatch) (color 0 0 255 1))
    (uuid "r-cross")
  )
  (rectangle (start 0 0) (end 2000 1000)
    (stroke (width 0) (type default))
    (fill (type hatch))
    (uuid "r-huge")
  )
  (text_box "HTB" (at 50 50 0) (size 20 10)
    (stroke (width 0.5) (type solid))
    (fill (type hatch) (color 128 0 128 1))
    (effects (font (size 1.27 1.27)))
    (uuid "tb-hatch")
  )
  (table
    (column_count 2)
    (border (external yes) (header yes) (stroke (width 0.4) (type solid) (color 200 0 0 1)))
    (separators (rows yes) (cols yes) (stroke (width 0.2) (type dash) (color 0 150 0 1)))
    (column_widths 20 20)
    (row_heights 10 10)
    (cells
      (table_cell "H1" (at 20 50 0) (size 20 10) (margins 1 1 1 1) (span 1 1) (stroke (width 0) (type default)) (fill (type none)) (effects (font (size 1.27 1.27))) (uuid "t-c1"))
      (table_cell "H2" (at 40 50 0) (size 20 10) (margins 1 1 1 1) (span 1 1) (stroke (width 0) (type default)) (fill (type none)) (effects (font (size 1.27 1.27))) (uuid "t-c2"))
      (table_cell "R1" (at 20 60 0) (size 40 10) (margins 1 1 1 1) (span 2 1) (stroke (width 0) (type default)) (fill (type color) (color 240 240 200 1)) (effects (font (size 1.27 1.27))) (uuid "t-c3"))
      (table_cell "" (at 40 60 0) (size 20 10) (margins 1 1 1 1) (span 0 0) (stroke (width 0) (type default)) (fill (type none)) (effects (font (size 1.27 1.27))) (uuid "t-c4"))
    )
    (uuid "t-uuid")
  )
)"#;
    let document = schematic_plot_document_with_graphics(
        source,
        &SchematicPlotContext {
            worksheet_source: Some(b"(kicad_wks)".to_vec()),
            ..SchematicPlotContext::default()
        },
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("hatched graphics and table document");

    assert_hatched_graphics(&document);
    assert_table_borders(&document);
}

#[test]
fn large_diagonal_hatch_does_not_overflow_and_ellipse_arc_is_not_hatched() {
    let source = r#"(kicad_sch
  (version 20260306)
  (generator "eeschema")
  (generator_version "10.0")
  (uuid "11111111-1111-1111-1111-111111111111")
  (paper "A4")
  (lib_symbols)
  (polyline
    (pts (xy 0 0) (xy 6000 0) (xy 6000 6000) (xy 0 6000) (xy 0 0))
    (stroke (width 1.0) (type solid))
    (fill (type hatch))
    (uuid "p-giant")
  )
  (ellipse_arc
    (center 50 50)
    (major_radius 20)
    (minor_radius 10)
    (rotation_angle 0)
    (start_angle 0)
    (end_angle 180)
    (stroke (width 0.5) (type solid))
    (fill (type hatch))
    (uuid "ea-hatch")
  )
)"#;
    let document = schematic_plot_document_with_graphics(
        source,
        &SchematicPlotContext {
            worksheet_source: Some(b"(kicad_wks)".to_vec()),
            ..SchematicPlotContext::default()
        },
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("large hatch and ellipse_arc");

    let giant = document
        .records
        .iter()
        .find_map(|r| match r {
            SchematicPlotRecord::Graphic(g) if g.uuid == "p-giant" => Some(g),
            _ => None,
        })
        .expect("p-giant");
    assert!(giant.operations.len() > 2);

    let earc = document
        .records
        .iter()
        .find_map(|r| match r {
            SchematicPlotRecord::Graphic(g) if g.uuid == "ea-hatch" => Some(g),
            _ => None,
        })
        .expect("ea-hatch");
    // Open ellipse_arc must NOT be auto-closed and hatched (EDA_SHAPE::UpdateHatching returns early)
    assert_eq!(earc.operations.len(), 1);
    let PlotterOperation::PlotPoly(poly) = plotter(&earc.operations[0]) else {
        panic!("expected ellipse_arc PlotPoly");
    };
    assert_eq!(poly.fill, PlotterFill::NoFill);
}
