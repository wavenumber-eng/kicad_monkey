use kicad_monkey_core::{
    BoardNetClassAssignments, BoardPlotLimits, BoardPlotRecord, BoardTableOperation,
    BoardTextVariables, PcbLimits, PcbTableKind, PcbView, PlotDocumentMetadata,
    board_plot_artifact_with_sidecars, board_plot_document, project_board_plot_artifact_a0,
};
use kicad_monkey_svg::{SvgFitOptions, SvgRenderContextA1, ViewportPolicy, render_board_svg};

const V11_LIVE_TABLES_PCB: &str = r#"(kicad_pcb
  (version 20261123)
  (generator "pcbnew")
  (generator_version "10.99")
  (general (thickness 1.6))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (49 "F.Fab" user)
    (44 "Edge.Cuts" user)
  )
  (setup
    (drill_symbol_profile
      (name "FabProfile")
      (group_by size plating)
      (default_marks shapes_only)
      (size 1.8)
      (width 0.12)
      (freeze_assignments no)
      (assignment (key "0.3mm_pth") (mark shape 0) (descr "0.3mm via"))
      (assignment (key "0.8mm_npth") (mark letter "B"))
    )
    (pad_to_mask_clearance 0)
  )
  (net 0 "")
  (stackup_table
    (uuid "11111111-1111-4111-8111-111111111111")
    (locked yes)
    (layer "F.Fab")
    (units mm)
    (precision 3)
    (column (id layer) (name "Layer") (justify left) (width 15))
    (column (id thickness) (name "Thickness") (justify right) (width 12) (hide yes))
    (row_keys
      (key 0 "F.Cu")
      (key 1 "dielectric 1")
    )
    (column_count 2)
    (border
      (external yes)
      (header yes)
      (stroke (width 0.15) (type solid))
    )
    (separators
      (rows yes)
      (cols yes)
      (stroke (width 0.15) (type solid))
    )
    (column_widths 15 12)
    (row_heights 4 4)
    (cells
      (table_cell "Layer" (start 10 10) (end 25 14) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "11111111-1111-4111-8111-111111111101")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
        (render_cache "Layer" 0 (polygon (pts (xy 10.5 11) (xy 11.5 11) (xy 11.5 12)))))
      (table_cell "Thickness" (start 25 10) (end 37 14) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "11111111-1111-4111-8111-111111111102")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
        (render_cache "Thickness" 0 (polygon (pts (xy 25.5 11) (xy 26.5 11) (xy 26.5 12)))))
      (table_cell "F.Cu" (start 10 14) (end 25 18) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "11111111-1111-4111-8111-111111111103")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
        (render_cache "F.Cu" 0 (polygon (pts (xy 10.5 15) (xy 11.5 15) (xy 11.5 16)))))
      (table_cell "0.035mm" (start 25 14) (end 37 18) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "11111111-1111-4111-8111-111111111104")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
        (render_cache "0.035mm" 0 (polygon (pts (xy 25.5 15) (xy 26.5 15) (xy 26.5 16)))))
    )
    (custom_property "Rev" "A")
  )
  (drill_chart
    (uuid "22222222-2222-4222-8222-222222222222")
    (layer "F.Fab")
    (units mm)
    (precision 2)
    (column (id symbol) (name "Sym") (width 6))
    (column (id diameter) (name "Dia") (width 12))
    (row_keys
      (key 1 "0.3mm_pth")
      (key 2 "0.8mm_npth")
    )
    (filter
      (plated yes)
      (npth no)
      (vias yes)
      (slots yes)
      (backdrill no)
      (castellated no)
    )
    (totals yes)
    (row_shapes
      (column 0)
      (shape 1 0)
      (shape 2 1)
    )
    (column_count 2)
    (border
      (external yes)
      (header yes)
      (stroke (width 0.15) (type solid))
    )
    (separators
      (rows yes)
      (cols yes)
      (stroke (width 0.15) (type solid))
    )
    (column_widths 6 12)
    (row_heights 4 4 4)
    (cells
      (table_cell "Sym" (start 50 10) (end 56 14) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "22222222-2222-4222-8222-222222222201")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
        (render_cache "Sym" 0 (polygon (pts (xy 50.5 11) (xy 51.5 11) (xy 51.5 12)))))
      (table_cell "Dia" (start 56 10) (end 68 14) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "22222222-2222-4222-8222-222222222202")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
        (render_cache "Dia" 0 (polygon (pts (xy 56.5 11) (xy 57.5 11) (xy 57.5 12)))))
      (table_cell "" (start 50 14) (end 56 18) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "22222222-2222-4222-8222-222222222203")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15))))
      (table_cell "0.30mm" (start 56 14) (end 68 18) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "22222222-2222-4222-8222-222222222204")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
        (render_cache "0.30mm" 0 (polygon (pts (xy 56.5 15) (xy 57.5 15) (xy 57.5 16)))))
      (table_cell "" (start 50 18) (end 56 22) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "22222222-2222-4222-8222-222222222205")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15))))
      (table_cell "0.80mm" (start 56 18) (end 68 22) (margins 0.5 0.5 0.5 0.5) (layer "F.Fab")
        (uuid "22222222-2222-4222-8222-222222222206")
        (effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
        (render_cache "0.80mm" 0 (polygon (pts (xy 56.5 19) (xy 57.5 19) (xy 57.5 20)))))
    )
    (custom_property "Owner" "Fab")
  )
  (drill_map
    (uuid "33333333-3333-4333-8333-333333333333")
    (locked yes)
    (layer "F.Fab")
    (offset 80 10)
    (size 1.5)
    (span all)
    (outline_slots yes)
    (guide_cross no)
    (custom_property "View" "All")
  )
  (drill_map
    (uuid "44444444-4444-4444-8444-444444444444")
    (layer "F.Fab")
    (offset 120 10)
    (size 2.0)
    (span "F.Cu" "B.Cu" backdrill npth)
    (outline_slots no)
    (guide_cross yes)
  )
)"#;

#[test]
fn v11_drill_symbol_profile_parses_cleanly() {
    let view = PcbView::parse(V11_LIVE_TABLES_PCB, PcbLimits::default()).expect("parse pcb");
    assert_eq!((view.counts().tables, view.counts().drill_maps), (2, 2));
    let setup = view.setup().expect("setup").expect("some setup");
    let profile = setup.drill_symbol_profile.expect("drill_symbol_profile");
    assert_eq!(
        (
            profile.name.as_str(),
            profile.default_marks.as_str(),
            profile.size,
            profile.width,
            profile.freeze_assignments
        ),
        ("FabProfile", "shapes_only", 1.8, 0.12, false)
    );
    assert_eq!(profile.group_by, vec!["size", "plating"]);
    assert_eq!(profile.assignments.len(), 2);
    assert_eq!(
        (
            profile.assignments[0].key.as_str(),
            profile.assignments[0].mark_mode.as_str(),
            profile.assignments[0].shape_index,
            profile.assignments[0].descr.as_deref()
        ),
        ("0.3mm_pth", "shape", Some(0), Some("0.3mm via"))
    );
    assert_eq!(
        (
            profile.assignments[1].key.as_str(),
            profile.assignments[1].mark_mode.as_str(),
            profile.assignments[1].letter.as_deref()
        ),
        ("0.8mm_npth", "letter", Some("B"))
    );
}

#[test]
fn v11_stackup_table_and_drill_chart_parse_cleanly() {
    let view = PcbView::parse(V11_LIVE_TABLES_PCB, PcbLimits::default()).expect("parse pcb");
    let stackups = view
        .stackup_tables()
        .collect::<Result<Vec<_>, _>>()
        .expect("stackup tables");
    assert_eq!(stackups.len(), 1);
    let st = &stackups[0];
    let st_gen = st.generated.as_ref().expect("generated metadata");
    assert_eq!(
        (
            st.kind,
            st.locked,
            st.custom_properties.get("Rev").map(String::as_str),
            st_gen.units.as_deref(),
            st_gen.precision,
            st_gen.columns.len(),
            st_gen.columns[0].id.as_str(),
            st_gen.columns[1].hide,
            st_gen.row_keys.len()
        ),
        (
            PcbTableKind::StackupTable,
            true,
            Some("A"),
            Some("mm"),
            Some(3),
            2,
            "layer",
            true,
            2
        )
    );

    let charts = view
        .drill_charts()
        .collect::<Result<Vec<_>, _>>()
        .expect("drill charts");
    assert_eq!(charts.len(), 1);
    let dc = &charts[0];
    let dc_meta = dc.drill_chart.as_ref().expect("drill chart metadata");
    let filter = dc_meta.filter.as_ref().expect("drill chart filter");
    assert_eq!(
        (
            dc.kind,
            dc.custom_properties.get("Owner").map(String::as_str),
            dc_meta.totals,
            dc_meta.symbol_column
        ),
        (PcbTableKind::DrillChart, Some("Fab"), Some(true), Some(0))
    );
    assert_eq!(dc_meta.row_shapes, vec![(1, 0), (2, 1)]);
    assert_eq!(
        (
            filter.plated,
            filter.npth,
            filter.vias,
            filter.slots,
            filter.backdrill,
            filter.castellated
        ),
        (true, false, true, true, false, false)
    );
}

#[test]
fn v11_drill_maps_parse_cleanly() {
    let view = PcbView::parse(V11_LIVE_TABLES_PCB, PcbLimits::default()).expect("parse pcb");
    let maps = view
        .drill_maps()
        .collect::<Result<Vec<_>, _>>()
        .expect("drill maps");
    assert_eq!(maps.len(), 2);
    assert_eq!(
        (
            maps[0].locked,
            maps[0].span_all,
            maps[0].offset.x,
            maps[0].offset.y,
            maps[0].size,
            maps[0].outline_slots,
            maps[0].guide_cross,
            maps[0].custom_properties.get("View").map(String::as_str)
        ),
        (true, true, 80.0, 10.0, 1.5, true, false, Some("All"))
    );
    assert_eq!(
        (
            maps[1].span_all,
            maps[1].span_start.as_deref(),
            maps[1].span_end.as_deref(),
            maps[1].span_backdrill,
            maps[1].span_npth,
            maps[1].outline_slots,
            maps[1].guide_cross
        ),
        (false, Some("F.Cu"), Some("B.Cu"), true, true, false, true)
    );
}

#[test]
fn v11_stackup_table_and_drill_chart_lower_to_svg_while_drill_map_is_skipped() {
    let artifact = board_plot_artifact_with_sidecars(
        V11_LIVE_TABLES_PCB,
        BoardPlotLimits::default(),
        PcbLimits::default(),
        &BoardNetClassAssignments::default(),
        &BoardTextVariables::default(),
    )
    .expect("board artifact");
    let tables: Vec<_> = artifact
        .document()
        .records
        .iter()
        .filter_map(|r| match r {
            BoardPlotRecord::Table(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(tables.len(), 2);

    let st_texts: Vec<&str> = tables[0]
        .operations
        .iter()
        .filter_map(|op| match op {
            BoardTableOperation::Text(t) => Some(t.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(st_texts.contains(&"Layer"));
    assert!(st_texts.contains(&"0.035mm"));

    // Check drill_chart marker strokes (+18 segments: shape 0 -> 2, shape 1 -> 16)
    let dc_with = tables[1];
    let seg_with = dc_with
        .operations
        .iter()
        .filter(|op| matches!(op, BoardTableOperation::Segment(_)))
        .count();

    let no_shapes_src = V11_LIVE_TABLES_PCB.replace(
        "(row_shapes\n      (column 0)\n      (shape 1 0)\n      (shape 2 1)\n    )",
        "",
    );
    let artifact_no_shapes = board_plot_artifact_with_sidecars(
        &no_shapes_src,
        BoardPlotLimits::default(),
        PcbLimits::default(),
        &BoardNetClassAssignments::default(),
        &BoardTextVariables::default(),
    )
    .expect("artifact no shapes");
    let dc_without = artifact_no_shapes
        .document()
        .records
        .iter()
        .filter_map(|r| match r {
            BoardPlotRecord::Table(t) => Some(t),
            _ => None,
        })
        .nth(1)
        .expect("drill chart without shapes");
    let seg_without = dc_without
        .operations
        .iter()
        .filter(|op| matches!(op, BoardTableOperation::Segment(_)))
        .count();
    assert_eq!(seg_with - seg_without, 18);

    // Project to BoardPlotDocumentA0 (strict Phase 1 / Phase 2 contract check) & render SVG
    let projected = project_board_plot_artifact_a0(
        artifact,
        PlotDocumentMetadata {
            document_id: "v11-live-tables".to_owned(),
            source_path: Some("v11_live_tables.kicad_pcb".to_owned()),
        },
    )
    .expect("strict board plot contract validation");
    let context = SvgRenderContextA1::default().validate().unwrap();
    let rendered = render_board_svg(
        &projected,
        ViewportPolicy::Fit(SvgFitOptions {
            padding_nm: 0,
            min_extent_nm: 1,
            fallback: None,
        }),
        &context,
    )
    .expect("render board svg");
    assert!(rendered.svg.contains("<svg"));
    assert!(rendered.svg.contains("data-ref=\"table\""));

    // Explicit scope check: drill_map only board produces zero records
    let drill_map_only = r#"(kicad_pcb
      (version 20261123)
      (generator "pcbnew")
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (49 "F.Fab" user))
      (drill_map
        (uuid "55555555-5555-4555-8555-555555555555")
        (layer "F.Fab")
        (offset 10 10)
        (size 1.5)
        (span all)
        (outline_slots yes)
        (guide_cross yes)
      )
    )"#;
    let dm_doc =
        board_plot_document(drill_map_only, BoardPlotLimits::default()).expect("drill map only");
    assert!(dm_doc.records.is_empty());
}
