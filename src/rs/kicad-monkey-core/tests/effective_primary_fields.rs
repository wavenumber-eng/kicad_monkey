use kicad_monkey_core::plotter_types::PlotterOperation;
use kicad_monkey_core::{
    BoardFootprintOperation, BoardPlotLimits, BoardPlotRecord, FootprintLimits,
    FootprintPlotLimits, FootprintView, PcbFamily, PcbLimits, PcbSelection, PcbView,
    board_plot_document, board_plot_document_with_primary_errors, footprint_plot_document,
    footprint_plot_document_with_primary_errors,
};

const LEGACY: &str = r#"(fp_text reference "OLD" (at 1 2 20) (layer "B.SilkS") hide
    (effects (font (face "Arial") (size 2 3) (thickness .2) bold italic)
      (justify left top mirror)))"#;
const PROPERTY: &str = r#"(property "Reference" "NEW" (at 3 4 45) (layer "F.Fab"))"#;

fn footprint(children: &str, version: i64) -> String {
    format!(r#"(footprint "A" (version {version}) (layer "F.Cu") {children})"#)
}

#[test]
fn source_order_whole_replacement_and_property_inheritance_use_existing_records() {
    for (children, value, layer, hidden) in [
        (format!("{LEGACY} {PROPERTY}"), "NEW", "F.Fab", false),
        (format!("{PROPERTY} {LEGACY}"), "OLD", "B.SilkS", true),
    ] {
        let source = footprint(&children, 20240108);
        let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
        let fields = view.effective_primary_fields().unwrap();
        assert_eq!(fields.len(), 1);
        let field = &fields[0];
        assert_eq!(
            (
                field.name.as_str(),
                field.value.as_str(),
                field.layer.as_str()
            ),
            ("Reference", value, layer)
        );
        assert_eq!(field.hidden, hidden);
        assert_eq!(field.effects.font.face.as_deref(), Some("Arial"));
        assert_eq!(
            (field.effects.font.size_x, field.effects.font.size_y),
            (3., 2.)
        );
        assert!(field.effects.font.bold && field.effects.font.italic);
        assert_eq!(field.effects.justify, ["left", "top", "mirror"]);
        assert_eq!(view.effective_primary_values().unwrap()["Reference"], value);
        assert_eq!(view.graphical_properties().count(), 1);
        assert_eq!(view.texts().count(), 1);
        assert!(
            source[field.source_range.clone()].starts_with(if value == "NEW" {
                "(property"
            } else {
                "(fp_text"
            })
        );
    }
}

#[test]
fn board_and_standalone_share_version_visibility_and_raw_exact_names() {
    for (version, hidden) in [(20230619, true), (20230620, false)] {
        let children = format!(
            "{LEGACY} {PROPERTY} (property \" Reference \" \"SPACE\") (property \"reference\" \"LOWER\")"
        );
        let standalone = footprint(&children, version);
        let local = FootprintView::parse(&standalone, FootprintLimits::default()).unwrap();
        let board = format!("(kicad_pcb (version {version}) {standalone})");
        let board = PcbView::parse(&board, PcbLimits::default()).unwrap();
        let local_values = local.effective_primary_values().unwrap();
        let values = board.effective_footprint_primary_values(0).unwrap();
        assert_eq!(local_values, values);
        assert_eq!(values.len(), 1);
        assert_eq!(values["Reference"], "NEW");
        assert_eq!(
            local
                .effective_primary_field("Reference")
                .unwrap()
                .unwrap()
                .hidden,
            hidden
        );
        assert_eq!(
            board
                .effective_footprint_primary_field(0, "Reference")
                .unwrap()
                .unwrap()
                .hidden,
            hidden
        );
    }
}

#[test]
fn partial_effects_reset_size_and_justification_but_retain_unauthored_font_leaves() {
    let property = PROPERTY.strip_suffix(')').unwrap();
    let source = footprint(
        &format!("{LEGACY} {property} (effects (font (thickness .3) (bold no)) (hide no)))"),
        20240108,
    );
    let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
    let field = view.effective_primary_field("Reference").unwrap().unwrap();
    assert_eq!(field.effects.font.face.as_deref(), Some("Arial"));
    assert!(field.effects.font.italic && !field.effects.font.bold);
    assert_eq!(
        (field.effects.font.size_x, field.effects.font.size_y),
        (1.524, 1.524)
    );
    assert_eq!(field.effects.font.thickness, Some(0.3));
    assert!(field.effects.justify.is_empty() && !field.hidden);
}

#[test]
fn empty_metadata_slot_is_present_without_inventing_drawable_constructor_fields() {
    let source = footprint(r#"(property "Reference" "")"#, 20240108);
    let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
    let values = view.effective_primary_values().unwrap();
    assert_eq!(values.get("Reference").map(String::as_str), Some(""));
    assert!(!values.contains_key("Value"));
    let fields = view.effective_primary_fields().unwrap();
    assert_eq!(fields.len(), 1);
    assert!(!fields[0].graphical);
    let empty = FootprintView::parse(r#"(footprint "Empty")"#, FootprintLimits::default()).unwrap();
    assert!(empty.effective_primary_values().unwrap().is_empty());
    assert!(empty.effective_primary_fields().unwrap().is_empty());
}

#[test]
fn unqualified_prior_cache_keeps_original_ranges_and_scalar_values_without_restamping() {
    let cached = LEGACY.strip_suffix(')').unwrap();
    let source = footprint(
        &format!(
            r#"{cached} (render_cache "OLD" 20 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))) {PROPERTY}"#
        ),
        20240108,
    );
    let original = source.clone();
    let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
    assert_eq!(view.effective_primary_values().unwrap()["Reference"], "NEW");
    let error = view.effective_primary_field("Reference").unwrap_err();
    assert!(error.message.contains("original input proof"));
    let raw = view.texts().next().unwrap().unwrap();
    assert!(source[raw.render_cache_range.unwrap()].starts_with("(render_cache \"OLD\""));
    assert_eq!(source, original);
}

#[test]
fn incomplete_source_selection_is_a_capability_failure_not_missing_authorship() {
    let source = "(kicad_pcb (footprint \"A\" (property \"Reference\" \"U1\")))";
    for selection in [
        PcbSelection::none(),
        PcbSelection::only(PcbFamily::FootprintProperties).with(PcbFamily::FootprintTexts),
        PcbSelection::only(PcbFamily::Footprints),
    ] {
        let view = PcbView::parse_selected(source, PcbLimits::default(), selection).unwrap();
        assert!(view.effective_footprint_primary_values(0).is_err());
        assert!(
            view.effective_footprint_primary_field(0, "Reference")
                .is_err()
        );
        assert!(view.effective_footprint_primary_fields(0).is_err());
    }
}

#[test]
fn invalid_footprint_index_is_not_an_empty_authored_primary_map() {
    let source =
        "(kicad_pcb (footprint \"A\" (property \"Reference\" \"U1\")) (footprint \"Empty\"))";
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    assert_eq!(
        view.effective_footprint_primary_values(0).unwrap()["Reference"],
        "U1"
    );
    assert!(
        view.effective_footprint_primary_values(1)
            .unwrap()
            .is_empty()
    );
    assert!(
        view.effective_footprint_primary_fields(1)
            .unwrap()
            .is_empty()
    );
    assert!(
        view.effective_footprint_primary_field(1, "Reference")
            .unwrap()
            .is_none()
    );
    for index in [2, usize::MAX] {
        let error = view.effective_footprint_primary_values(index).unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Build);
        assert!(error.position.is_none());
        assert!(
            view.effective_footprint_primary_field(index, "Reference")
                .is_err()
        );
        assert!(view.effective_footprint_primary_fields(index).is_err());
    }
}

#[test]
fn capability_recovery_never_hides_later_recognized_malformed_source() {
    for children in [
        r#"(property "Reference" "BAD" (at 0 0) (layer "F.Fab") (effects (font (size 1 1))) (effects (font (size 1 1))) (hide invalid))"#,
        r#"(property "Reference" "BAD" (at 0 0) (layer "F.Fab") (effects (font (unknown 1))) (hide yes extra))"#,
        r#"(property "Reference" "BAD" (at 0 0) (layer "F.Fab") (effects (font (size 1 1))) (effects (font (bold invalid))))"#,
        r#"(property "Reference" "BAD" (at 0 0) (layer "F.Fab") (effects (font (unknown 1)))) (property "Reference" "LATER" (hide invalid))"#,
        r#"(property "Reference" "BAD" (at 0 0) (layer "F.Fab") (effects (font (unknown 1)))) (property "Value" "LATER" (effects (font (size inf 1))))"#,
        r#"(property "Reference" "BAD" (at 0 0) (layer "F.Fab") (effects (font (size 1 1))) (effects (font (thickness nan))))"#,
    ] {
        let local = footprint(children, 20240108);
        let error =
            footprint_plot_document_with_primary_errors(&local, FootprintPlotLimits::default())
                .unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Tree);
        assert!(error.position.is_some());
        let board = format!("(kicad_pcb (version 20240108) {local})");
        let error = board_plot_document_with_primary_errors(&board, BoardPlotLimits::default())
            .unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Tree);
        assert!(error.position.is_some());
    }
}

#[test]
fn source_boolean_dialects_and_inline_legacy_rotation_flags_are_preserved() {
    for (at, flags, hidden, bold, italic, unlocked, angle) in [
        ("0 0", "(hide true)", true, false, false, false, 0.),
        ("0 0", "(hide false)", false, false, false, false, 0.),
        (
            "0 0",
            "(effects (font (size 1 1) (bold true) (italic false)))",
            false,
            true,
            false,
            false,
            0.,
        ),
        (
            "0 0",
            "(effects (font (size 1 1) (bold false) (italic true)))",
            false,
            false,
            true,
            false,
            0.,
        ),
        ("0 0", "(unlocked yes)", false, false, false, true, 0.),
        ("0 0", "(unlocked no)", false, false, false, false, 0.),
        ("0 0 unlocked", "", false, false, false, true, 0.),
        ("0 0 150 unlocked", "", false, false, false, true, 150.),
        (
            "0 0 150 unlocked",
            "(unlocked no)",
            false,
            false,
            false,
            false,
            150.,
        ),
    ] {
        for head in ["fp_text reference", "property \"Reference\""] {
            let children = format!(r#"({head} "A" (at {at}) (layer "F.SilkS" knockout) {flags})"#);
            let local = footprint(&children, 20240108);
            let view = FootprintView::parse(&local, FootprintLimits::default()).unwrap();
            let row = view.effective_primary_field("Reference").unwrap().unwrap();
            assert_eq!(
                (
                    row.hidden,
                    row.effects.font.bold,
                    row.effects.font.italic,
                    row.unlocked,
                    row.angle,
                    row.knockout
                ),
                (hidden, bold, italic, unlocked, angle, true)
            );
            let board = format!("(kicad_pcb (version 20240108) {local})");
            let view = PcbView::parse(&board, PcbLimits::default()).unwrap();
            let row = view
                .effective_footprint_primary_field(0, "Reference")
                .unwrap()
                .unwrap();
            assert_eq!(
                (
                    row.hidden,
                    row.effects.font.bold,
                    row.effects.font.italic,
                    row.unlocked,
                    row.angle,
                    row.knockout
                ),
                (hidden, bold, italic, unlocked, angle, true)
            );
        }
    }
}

#[test]
fn malformed_layout_or_strict_boolean_precedes_unsupported_font_recovery() {
    for layout in [
        r#"(at 0 0 45 bogus) (layer "F.SilkS")"#,
        r#"(at 0 0 45 unlocked bogus) (layer "F.SilkS")"#,
        r#"(at 0 0) (layer "F.SilkS" bogus)"#,
        r#"(at 0 0) (layer "F.SilkS" knockout bogus)"#,
        r#"(at 0 0) (layer "F.SilkS") (unlocked true)"#,
        r#"(at 0 0) (layer "F.SilkS") (unlocked false)"#,
        r#"(at 0 0) (layer "F.SilkS") (unlocked)"#,
        r#"(at 0 0) (layer "F.SilkS") (hide "true")"#,
    ] {
        let children =
            format!(r#"(property "Reference" "A" {layout} (effects (font (unknown 1))))"#);
        let local = footprint(&children, 20240108);
        let error =
            footprint_plot_document_with_primary_errors(&local, FootprintPlotLimits::default())
                .unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Tree);
        assert!(error.position.is_some());
        let board = format!("(kicad_pcb (version 20240108) {local})");
        let error = board_plot_document_with_primary_errors(&board, BoardPlotLimits::default())
            .unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Tree);
        assert!(error.position.is_some());
    }
}

#[test]
fn source_plotters_emit_one_effective_primary_and_use_its_actual_alias_value() {
    let children = format!(
        r#"{PROPERTY} {} (fp_text user "%R" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1))))"#,
        LEGACY.replace(" hide", "")
    );
    let local = footprint(&children, 20240108);
    let plotted = footprint_plot_document(&local, FootprintPlotLimits::default()).unwrap();
    let text: Vec<_> = plotted
        .operations
        .iter()
        .filter_map(|op| match op {
            PlotterOperation::Text(row) => Some(row.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, ["OLD", "OLD"]);
    let board = format!("(kicad_pcb (version 20240108) {local})");
    let plotted = board_plot_document(&board, BoardPlotLimits::default()).unwrap();
    let BoardPlotRecord::Footprint(row) = &plotted.records[0] else {
        panic!("footprint")
    };
    assert_eq!(row.reference, "OLD");
    let text: Vec<_> = row
        .operations
        .iter()
        .filter_map(|op| match op {
            BoardFootprintOperation::Text { operation, .. } => Some(operation.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, ["OLD", "OLD"]);
}

#[test]
fn execution_only_recovery_reports_one_bad_primary_and_preserves_good_primary_scalar_and_pad() {
    let cached = LEGACY.strip_suffix(')').unwrap();
    let children = format!(
        r#"{cached} (render_cache "OLD" 20 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))))
        {PROPERTY} (property "Value" "GOOD" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1))))
        (pad "1" smd rect (at 0 0) (size 1 2) (layers "F.Cu"))"#
    );
    let source = footprint(&children, 20240108);
    assert!(footprint_plot_document(&source, FootprintPlotLimits::default()).is_err());
    let (doc, errors) =
        footprint_plot_document_with_primary_errors(&source, FootprintPlotLimits::default())
            .unwrap();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("original input proof"));
    assert_eq!(errors[0].token.as_deref(), Some("Reference"));
    let text: Vec<_> = doc
        .operations
        .iter()
        .filter_map(|op| match op {
            PlotterOperation::Text(row) => Some(row.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, ["GOOD"]);
    assert_eq!(
        doc.operations
            .iter()
            .filter(|op| matches!(op, PlotterOperation::FlashPadRect(_)))
            .count(),
        1
    );
    let source = format!("(kicad_pcb (version 20240108) {source})");
    assert!(board_plot_document(&source, BoardPlotLimits::default()).is_err());
    let (doc, errors) =
        board_plot_document_with_primary_errors(&source, BoardPlotLimits::default()).unwrap();
    assert_eq!(errors.len(), 1);
    let BoardPlotRecord::Footprint(row) = &doc.records[0] else {
        panic!("footprint")
    };
    assert_eq!(
        (row.reference.as_str(), row.value.as_str()),
        ("NEW", "GOOD")
    );
    let text: Vec<_> = row
        .operations
        .iter()
        .filter_map(|op| match op {
            BoardFootprintOperation::Text { operation, .. } => Some(operation.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text, ["GOOD"]);
    assert_eq!(
        row.operations
            .iter()
            .filter(|op| matches!(
                op,
                BoardFootprintOperation::Pad(PlotterOperation::FlashPadRect(_))
            ))
            .count(),
        1
    );
}

#[test]
fn recovery_never_suppresses_malformed_source_booleans() {
    let local = footprint(
        r#"(property "Reference" "R" (at 0 0) (layer "F.Fab") (hide invalid))"#,
        20240108,
    );
    let error = footprint_plot_document_with_primary_errors(&local, FootprintPlotLimits::default())
        .unwrap_err();
    assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Tree);
    assert!(error.position.is_some());
    let board = format!("(kicad_pcb (version 20240108) {local})");
    let error =
        board_plot_document_with_primary_errors(&board, BoardPlotLimits::default()).unwrap_err();
    assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Tree);
    assert!(error.position.is_some());
}

#[test]
fn latest_authored_cache_retains_original_owner_and_cache_ranges() {
    let cached = PROPERTY.strip_suffix(')').unwrap();
    let source = footprint(
        &format!(
            r#"{LEGACY} {cached} (effects (font (size 1 1))) (render_cache "NEW" 45 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))))"#
        ),
        20240108,
    );
    let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
    let effective = view.effective_primary_field("Reference").unwrap().unwrap();
    let original = view.graphical_properties().next().unwrap().unwrap();
    assert_eq!(effective.source_range, original.source_range);
    assert_eq!(effective.render_cache_range, original.render_cache_range);
    assert_eq!(
        effective.read_render_cache(&source).unwrap().unwrap().text,
        "NEW"
    );
}

#[test]
fn nonzero_root_partial_placement_and_duplicate_style_are_local_capability_failures() {
    for children in [
        format!(r#"(at 10 20 90) {LEGACY} (property "Reference" "NEW" (layer "F.Fab"))"#),
        format!(
            r#"{PROPERTY} (property "Reference" "NEW" (at 0 0) (layer "F.Fab") hide (hide no))"#
        ),
        format!(
            r#"{PROPERTY} (property "Reference" "NEW" (at 0 0) (layer "F.Fab") (effects (font bold (bold no))))"#
        ),
    ] {
        let local = footprint(&children, 20240108);
        let view = FootprintView::parse(&local, FootprintLimits::default()).unwrap();
        assert_eq!(view.effective_primary_values().unwrap()["Reference"], "NEW");
        let error = view.effective_primary_field("Reference").unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Build);
        assert!(error.position.is_none());
        let board = format!("(kicad_pcb (version 20240108) {local})");
        let view = PcbView::parse(&board, PcbLimits::default()).unwrap();
        assert_eq!(
            view.effective_footprint_primary_values(0).unwrap()["Reference"],
            "NEW"
        );
        assert!(
            view.effective_footprint_primary_field(0, "Reference")
                .is_err()
        );
    }
}

#[test]
fn description_presence_history_and_raw_custom_names_are_source_owned() {
    for final_value in ["", "NEW"] {
        let source = footprint(
            &format!(
                r#"
          (property "Description" "OLD" (at 1 2 20) (layer "F.SilkS") (effects (font (size 2 3) bold)))
          (property "Description" "{final_value}" (at 3 4 -30) (layer "F.Fab") (hide yes))
          (property "description" "LOWER") (property " Description " "SPACED")"#
            ),
            20240108,
        );
        let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
        let values = view.effective_primary_values().unwrap();
        assert_eq!(values.len(), 1);
        assert_eq!(values["Description"], final_value);
        let fields = view.effective_primary_fields().unwrap();
        assert_eq!(fields.len(), 1);
        let row = &fields[0];
        assert_eq!(
            (row.name.as_str(), row.value.as_str(), row.angle),
            ("Description", final_value, -30.)
        );
        assert!(row.hidden && row.graphical && row.effects.font.bold);
        assert_eq!(
            view.primary_property_name("Description").unwrap(),
            Some("Description")
        );
        assert_eq!(view.primary_property_name("description").unwrap(), None);
        assert_eq!(view.primary_property_name(" Description ").unwrap(), None);
        assert_eq!(view.graphical_properties().count(), 4);
    }
}

#[test]
fn legacy_description_scalar_alias_uses_version_and_preserves_previous_field_state() {
    for (version, primary) in [(20230619, true), (20230620, false)] {
        let source = footprint(r#"(property "ki_description" "")"#, version);
        let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
        assert_eq!(
            view.effective_primary_values()
                .unwrap()
                .get("Description")
                .map(String::as_str),
            primary.then_some("")
        );
        let fields = view.effective_primary_fields().unwrap();
        assert_eq!(fields.len(), usize::from(primary));
        if primary {
            assert!(!fields[0].graphical);
        }
    }
    let source = footprint(
        r#"(property "Description" "OLD" (at 1 2 20) (layer "F.Fab") (hide no)) (property "ki_description" "FINAL")"#,
        20200101,
    );
    let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
    let row = view
        .effective_primary_field("Description")
        .unwrap()
        .unwrap();
    assert_eq!(
        (row.value.as_str(), row.angle, row.hidden, row.graphical),
        ("FINAL", 20., false, true)
    );
    let malformed = footprint(r#"(property "ki_description" "BAD" (at 1 2))"#, 20200101);
    assert!(
        FootprintView::parse(&malformed, FootprintLimits::default())
            .unwrap()
            .effective_primary_values()
            .is_err()
    );
}

#[test]
fn board_description_history_is_resolved_before_plotter_acquisition() {
    let source = r#"(kicad_pcb (version 20240108) (generator pcbnew)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user))
      (footprint "A" (layer "F.Cu") (at 0 0)
        (property "Description" "OLD" (at 0 0) (layer "F.SilkS"))
        (property "Description" "NEW" (at 1 2) (layer "F.SilkS"))))"#;
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    assert_eq!(
        view.effective_footprint_primary_values(0).unwrap()["Description"],
        "NEW"
    );
    let rows = view.effective_footprint_primary_fields(0).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Description");
    assert!(board_plot_document(source, BoardPlotLimits::default()).is_ok());
}

#[test]
fn legacy_monkey_primary_color_replays_without_normalizing_source_evidence() {
    let colored = r#"(fp_text reference "OLD" (at 0 0) (layer "F.SilkS")
      (effects (font (size 1 1) (color 10 20 30 0.5))))"#;
    let update = r#"(property "Reference" "NEW" (at 0 0) (layer "F.SilkS"))"#;
    let partial = r#"(property "Reference" "PARTIAL" (effects (font (thickness .2))))"#;
    let replaced = r#"(property "Reference" "COLOR" (effects (font (color -10 300 30 128))))"#;
    let plain_legacy =
        r#"(fp_text reference "RESET" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1))))"#;
    for (children, expected) in [
        (format!("{colored} {update}"), Some((10, 20, 30, 0.5))),
        (
            format!("{colored} {update} {partial}"),
            Some((10, 20, 30, 0.5)),
        ),
        (format!("{colored} {replaced}"), Some((-10, 300, 30, 128.))),
        (format!("{replaced} {plain_legacy}"), None),
        (format!("{plain_legacy} {colored}"), Some((10, 20, 30, 0.5))),
    ] {
        let source = footprint(&children, 20240108);
        let before = source.clone();
        let local = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
        let row = local.effective_primary_field("Reference").unwrap().unwrap();
        let actual = row
            .effects
            .font
            .color
            .map(|v| (v.red, v.green, v.blue, v.alpha));
        assert_eq!(actual, expected, "{children}");
        let board_source = format!("(kicad_pcb (version 20240108) {source})");
        let board = PcbView::parse(&board_source, PcbLimits::default()).unwrap();
        let board_row = board
            .effective_footprint_primary_field(0, "Reference")
            .unwrap()
            .unwrap();
        assert_eq!(board_row.effects.font.color, row.effects.font.color);
        assert_eq!(source, before);
        let authored = local.texts().collect::<Result<Vec<_>, _>>().unwrap();
        if children.starts_with(colored) {
            assert_eq!(authored[0].effects.font.color.unwrap().red, 10);
        }
    }
}

#[test]
fn primary_color_uses_existing_plotter_normalization_and_no_recovery_diagnostic() {
    for (rgba, expected) in [
        ("10 20 30 0.5", "#0A141E80"),
        ("-10 300 30 128", "#00FF1E80"),
    ] {
        let source = footprint(
            &format!(
                r#"(property "Reference" "R1" (at 0 0) (layer "F.SilkS")
          (effects (font (size 1 1) (color {rgba}))))"#
            ),
            20240108,
        );
        let document = footprint_plot_document(&source, FootprintPlotLimits::default()).unwrap();
        let colors = document
            .operations
            .iter()
            .filter_map(|operation| match operation {
                PlotterOperation::Text(text) => Some(text.color.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(colors, [expected]);
        let (recovered, diagnostics) =
            footprint_plot_document_with_primary_errors(&source, FootprintPlotLimits::default())
                .unwrap();
        assert!(diagnostics.is_empty());
        assert_eq!(recovered.operations, document.operations);
    }
}

#[test]
fn malformed_primary_color_is_not_hidden_by_earlier_unqualified_history() {
    for color in [
        "(color)",
        "(color 1 2 3)",
        "(color 1 2 3 .5 9)",
        "(color 1.5 2 3 .5)",
        "(color \"1\" 2 3 .5)",
        "(color 1 2 3 nan)",
        "(color 9223372036854775808 2 3 .5)",
        "(color 1 2 3 .5 (future 9))",
        "color",
    ] {
        let children = format!(
            r#"(property "Reference" "OLD" (at 0 0) (layer "F.SilkS") (effects (font (unknown 1))))
          (property "Reference" "BAD" (effects (font {color})))"#
        );
        let source = footprint(&children, 20240108);
        let error =
            footprint_plot_document_with_primary_errors(&source, FootprintPlotLimits::default())
                .unwrap_err();
        assert_eq!(
            error.phase,
            kicad_monkey_core::sexpr::ErrorPhase::Tree,
            "{color}"
        );
        assert!(error.position.is_some(), "{color}");
        let board = format!("(kicad_pcb (version 20240108) {source})");
        let error = board_plot_document_with_primary_errors(&board, BoardPlotLimits::default())
            .unwrap_err();
        assert_eq!(
            error.phase,
            kicad_monkey_core::sexpr::ErrorPhase::Tree,
            "{color}"
        );
        assert!(error.position.is_some());
    }
}

#[test]
fn primary_color_does_not_qualify_duplicate_font_history_or_unknown_leaves() {
    for effects in [
        "(effects (font (color 1 2 3 .5) (color 4 5 6 .6)))",
        "(effects (font (color 1 2 3 .5)) (font (color 4 5 6 .6)))",
        "(effects (font (color 1 2 3 .5))) (effects (font (color 4 5 6 .6)))",
        "(effects (font (color 1 2 3 .5) (future 1)))",
    ] {
        let source = footprint(
            &format!(r#"(property "Reference" "R1" (at 0 0) (layer "F.SilkS") {effects})"#),
            20240108,
        );
        let error = footprint_plot_document(&source, FootprintPlotLimits::default()).unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Build);
        assert!(error.position.is_none());
    }
}

#[test]
fn primary_color_respects_the_existing_font_child_budget() {
    let source = "(kicad_pcb (version 20240108) (footprint \"A\" (layer \"F.Cu\")
      (property \"Reference\" \"R1\" (at 0 0) (layer \"F.SilkS\") (effects (font (color 1 2 3 .5))))))";
    let view = PcbView::parse(
        source,
        PcbLimits {
            max_text_font_children: 3,
            ..PcbLimits::default()
        },
    )
    .unwrap();
    let error = view
        .effective_footprint_primary_field(0, "Reference")
        .unwrap_err();
    assert_eq!(
        error.kind,
        kicad_monkey_core::sexpr::ErrorKind::ResourceLimit
    );
}

#[test]
fn reading_legacy_color_does_not_qualify_native_source_authoring() {
    use kicad_monkey_core::{
        AuthoredColor, AuthoredFootprintProperty, AuthoredPoint, AuthoredStandaloneFootprint,
        AuthoredTextEffects, PcbAuthoringLimits,
    };
    let mut authored = AuthoredStandaloneFootprint::new("A", "F.Cu");
    authored
        .footprint
        .properties
        .push(AuthoredFootprintProperty {
            name: "Reference".into(),
            value: "R1".into(),
            at: AuthoredPoint::default(),
            angle_degrees: 0.,
            layer: "F.SilkS".into(),
            knockout: false,
            hidden: false,
            unlocked: false,
            effects: AuthoredTextEffects {
                color: Some(AuthoredColor {
                    red: 10,
                    green: 20,
                    blue: 30,
                    alpha: 0.5,
                }),
                ..AuthoredTextEffects::default()
            },
            render_cache: None,
            uuid: "019a0df0-0000-7000-8000-000000000001".into(),
            custom_properties: Default::default(),
        });
    let error = authored
        .canonical_text(PcbAuthoringLimits::default())
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("authored text color is unsupported")
    );
    authored.footprint.properties[0].effects.color = None;
    assert!(
        authored
            .canonical_text(PcbAuthoringLimits::default())
            .is_ok()
    );
}

#[test]
fn shared_vectors_keep_final_legacy_winners_exact_names_and_unshadowed_color() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../tests/L1_parsing/vectors/footprint_primary_field_sources.json"
    ))
    .unwrap();
    let source = |id: &str| vectors["sources"][id].as_str().unwrap();
    let original = source("standalone-properties-text-and-text-box");
    let view = FootprintView::parse(original, FootprintLimits::default()).unwrap();
    let reference = view.effective_primary_field("Reference").unwrap().unwrap();
    let value = view.effective_primary_field("Value").unwrap().unwrap();
    assert_eq!(
        (reference.value.as_str(), value.value.as_str()),
        ("raw", "raw")
    );
    assert_eq!(
        (reference.at_x, reference.at_y, reference.angle),
        (3., 4., 15.)
    );
    assert_eq!(
        (reference.effects.font.size_x, reference.effects.font.size_y),
        (1., 1.)
    );
    assert!(reference.effects.font.color.is_none());
    assert!(!reference.effects.font.bold && !reference.effects.font.italic);
    assert_eq!(value.layer, "F.Fab");
    assert!(!value.hidden);
    let authored = view
        .graphical_properties()
        .map(Result::unwrap)
        .find(|p| p.name == "Reference")
        .unwrap();
    assert_eq!(authored.value, "R${Value}");
    let color = authored.effects.font.color.unwrap();
    assert_eq!(
        (color.red, color.green, color.blue, color.alpha),
        (10, 20, 30, 0.5)
    );
    let edges = FootprintView::parse(
        source("standalone-text-alias-and-polygon-box-edges"),
        FootprintLimits::default(),
    )
    .unwrap();
    let values = edges.effective_primary_values().unwrap();
    assert_eq!(
        (values["Reference"].as_str(), values["Value"].as_str()),
        ("raw", "raw")
    );
    let raw_names = edges
        .graphical_properties()
        .map(Result::unwrap)
        .map(|p| (p.name, p.value))
        .collect::<Vec<_>>();
    assert_eq!(
        raw_names,
        [
            ("reference".into(), "LOW".into()),
            ("value".into(), "lowv".into())
        ]
    );
    let color = footprint_plot_document(
        source("unshadowed-primary-color-read-compatibility"),
        FootprintPlotLimits::default(),
    )
    .unwrap();
    let [PlotterOperation::Text(text)] = color.operations.as_slice() else {
        panic!("one unshadowed primary color");
    };
    assert_eq!(
        (
            text.text.as_str(),
            text.color.as_str(),
            text.orient_deg,
            text.bold,
            text.italic
        ),
        ("R${Value}", "#0A141E80", 30., true, true)
    );
}
