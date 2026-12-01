use kicad_monkey_core::sexpr::ErrorPhase;
use kicad_monkey_core::{
    BoardPlotLimits, ErrorKind, PcbFamily, PcbLimits, PcbSelection, PcbView,
    board_import_facts_from_view, board_plot_document_with_primary_errors,
};

fn board(children: &str, version: i64) -> String {
    format!(r#"(kicad_pcb (version {version}) (footprint "Actual" (layer "F.Cu") {children}))"#)
}

#[test]
fn batch_matches_singular_history_blank_alias_and_original_ranges() {
    let legacy = r#"(fp_text reference "OLD" (at 1 2 20) (layer "B.SilkS") hide
      (effects (font (face "Arial") (size 2 3) (thickness .2) bold italic)))"#;
    let property = r#"(property "Reference" "NEW" (at 3 4 45) (layer "F.Fab"))"#;
    for version in [20230619, 20230620] {
        for (history, expected) in [
            (format!("{legacy} {property}"), "NEW"),
            (format!("{property} {legacy}"), "OLD"),
        ] {
            let source = board(
                &format!(
                    r#"{history} (property "Value" "") (property "ki_description" "ALIAS")
                    (property "Description" "") (property "description" "CUSTOM")"#
                ),
                version,
            );
            let original = source.clone();
            let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
            let batch = view.effective_footprint_primary_batch(0).unwrap();
            assert_eq!(batch.version(), version);
            assert_eq!(
                batch.values(),
                &view.effective_footprint_primary_values(0).unwrap()
            );
            assert_eq!(batch.values()["Reference"], expected);
            assert_eq!(batch.values()["Value"], "");
            assert_eq!(batch.values()["Description"], "");
            let (_, fields) = batch.into_parts();
            assert_eq!(
                fields.each_ref().map(|(name, _)| *name),
                ["Reference", "Value", "Description"]
            );
            for (name, result) in fields {
                assert_eq!(result, view.effective_footprint_primary_field(0, name));
                let row = result.unwrap().unwrap();
                assert!(source[row.source_range].starts_with(
                    if name == "Reference" && expected == "OLD" {
                        "(fp_text"
                    } else {
                        "(property"
                    }
                ));
            }
            assert_eq!(source, original);
        }
    }
}

#[test]
fn batch_is_current_owner_scoped_and_distinguishes_missing_fields() {
    let source = r#"(kicad_pcb (version 20240108)
      (footprint "First" (property "Reference" "A") (property "Value" ""))
      (footprint "Second" (property "Reference" "B")) (footprint "Empty"))"#;
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    for (index, reference, value) in [
        (0, Some("A"), Some("")),
        (1, Some("B"), None),
        (2, None, None),
    ] {
        let batch = view.effective_footprint_primary_batch(index).unwrap();
        assert_eq!(
            batch.values().get("Reference").map(String::as_str),
            reference
        );
        assert_eq!(batch.values().get("Value").map(String::as_str), value);
        let (_, fields) = batch.into_parts();
        for (name, result) in fields {
            assert_eq!(result, view.effective_footprint_primary_field(index, name));
            if let Some(field) = result.unwrap() {
                assert_eq!(field.footprint_index, index);
            }
        }
    }
}

#[test]
fn independent_drawing_failures_keep_all_scalars_and_supported_sibling() {
    let source = board(
        r#"(property "Reference" "R1" (at 0 0) (layer "F.SilkS")
          (effects (font (unknown 1))))
        (property "Value" "GOOD" (at 1 0) (layer "F.SilkS") (effects (font (size 1 1))))
        (property "Description" "DESCRIPTION" (at 2 0) (layer "F.Fab")
          (effects (font (size 1 1)) (justify unknown)))"#,
        20240108,
    );
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    let batch = view.effective_footprint_primary_batch(0).unwrap();
    assert_eq!(batch.values()["Reference"], "R1");
    assert_eq!(batch.values()["Value"], "GOOD");
    assert_eq!(batch.values()["Description"], "DESCRIPTION");
    let (_, fields) = batch.into_parts();
    for (name, result) in fields {
        assert_eq!(result, view.effective_footprint_primary_field(0, name));
        if name == "Value" {
            assert_eq!(result.unwrap().unwrap().value, "GOOD");
        } else {
            let error = result.unwrap_err();
            assert_eq!(
                (error.phase, error.kind, error.position),
                (ErrorPhase::Build, ErrorKind::UnexpectedToken, None)
            );
        }
    }
}

#[test]
fn malformed_later_slot_remains_fatal_before_graphic_recovery() {
    for bad in [r#"(hide invalid)"#, r#"(effects (font (size inf 1)))"#] {
        let source = board(
            &format!(
                r#"(property "Reference" "R1" (at 0 0) (layer "F.SilkS")
              (effects (font (unknown 1)))) (property "Value" "BAD" {bad})"#
            ),
            20240108,
        );
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let expected = view.effective_footprint_primary_values(0).unwrap_err();
        let actual = view.effective_footprint_primary_batch(0).unwrap_err();
        assert_eq!(actual, expected);
        assert_eq!(actual.phase, ErrorPhase::Tree);
        assert!(actual.position.is_some());
    }
}

#[test]
fn reader_limit_is_not_a_recoverable_field_capability() {
    let source = board(
        r#"(property "Reference" "R1" (at 0 0) (layer "F.SilkS")
          (effects (font (size 1 1) (bold yes))))"#,
        20240108,
    );
    let view = PcbView::parse(
        &source,
        PcbLimits {
            max_text_font_children: 1,
            ..PcbLimits::default()
        },
    )
    .unwrap();
    let expected = view.effective_footprint_primary_values(0).unwrap_err();
    assert_eq!(
        view.effective_footprint_primary_batch(0).unwrap_err(),
        expected
    );
    assert_eq!(expected.kind, ErrorKind::ResourceLimit);
}

#[test]
fn unavailable_family_or_owner_is_not_an_empty_batch() {
    let source = board(r#"(property "Reference" "R1")"#, 20240108);
    for selection in [
        PcbSelection::none(),
        PcbSelection::only(PcbFamily::Footprints),
    ] {
        let view = PcbView::parse_selected(&source, PcbLimits::default(), selection).unwrap();
        assert_eq!(
            view.effective_footprint_primary_batch(0).unwrap_err(),
            view.effective_footprint_primary_values(0).unwrap_err()
        );
    }
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    for index in [1, usize::MAX] {
        assert_eq!(
            view.effective_footprint_primary_batch(index).unwrap_err(),
            view.effective_footprint_primary_values(index).unwrap_err()
        );
    }
}

#[test]
fn import_facts_batch_keeps_ordinary_plot_primary_recovery_and_order() {
    let source = board(
        r#"(property "Reference" "R1" (at 0 0) (layer "F.SilkS")
          (effects (font (unknown 1))))
        (property "Value" "GOOD" (at 1 0) (layer "F.SilkS") (effects (font (size 1 1))))
        (property "Description" "D" (at 2 0) (layer "F.Fab")
          (effects (font (size 1 1)) (justify unknown)))"#,
        20240108,
    );
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    let facts = board_import_facts_from_view(&view, BoardPlotLimits::default()).unwrap();
    let (ordinary, errors) =
        board_plot_document_with_primary_errors(&source, BoardPlotLimits::default()).unwrap();
    assert_eq!(facts.primary_errors(), errors);
    assert_eq!(
        errors
            .iter()
            .map(|error| error.token.as_deref())
            .collect::<Vec<_>>(),
        [Some("Reference"), Some("Description")]
    );
    let kicad_monkey_core::BoardPlotRecord::Footprint(expected) = &ordinary.records[0] else {
        panic!("actual footprint")
    };
    assert_eq!(facts.footprint_text(), std::slice::from_ref(expected));
}
