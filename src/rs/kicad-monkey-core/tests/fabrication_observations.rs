use kicad_monkey_core::{PcbLimits, PcbSelection, PcbView, ProjectDocument};

#[test]
fn minimum_rules_preserve_absence_zero_and_exact_authoring_without_mutation() {
    let source = br#"{"board":{"design_settings":{"rules":{"min_clearance":0,
        "min_track_width":0.15,"min_via_annular_width":0.05,"other":"retained"}}}}"#;
    let document = ProjectDocument::from_reader(source.as_slice()).unwrap();
    let before = document.view().raw().clone();
    let rules = document.view().fabrication_design_rules().unwrap();
    assert_eq!(rules.min_clearance, Some(0.0));
    assert_eq!(rules.min_track_width, Some(0.15));
    assert_eq!(rules.min_via_annular_width, Some(0.05));
    assert_eq!(rules.min_via_drill, None);
    assert_eq!(document.view().raw(), &before);
    let missing = ProjectDocument::from_reader(b"{}".as_slice()).unwrap();
    assert_eq!(
        missing
            .view()
            .fabrication_design_rules()
            .unwrap()
            .min_clearance,
        None
    );
    for source in [
        br#"{"board":{"design_settings":{"rules":{"min_clearance":null}}}}"#.as_slice(),
        br#"{"board":{"design_settings":{"rules":{"min_via_drill":-1}}}}"#.as_slice(),
        br#"{"board":{"design_settings":{"rules":{"min_track_width":"0.1"}}}}"#.as_slice(),
    ] {
        let document = ProjectDocument::from_reader(source).unwrap();
        assert!(document.view().fabrication_design_rules().is_err());
    }
}

#[test]
fn effective_datum_and_authored_nominal_presence_are_distinct() {
    for source in [
        "(kicad_pcb)",
        "(kicad_pcb (setup))",
        "(kicad_pcb (setup (aux_axis_origin 0 0)))",
    ] {
        let view = PcbView::parse(source, PcbLimits::default()).unwrap();
        let origin = view.effective_auxiliary_origin().unwrap();
        assert_eq!((origin.x, origin.y), (0.0, 0.0));
        assert_eq!(view.declared_board_thickness().unwrap(), None);
        assert_eq!(view.metadata().unwrap().thickness, 1.6);
    }
    let view = PcbView::parse(
        "(kicad_pcb (general (thickness 1.59)) (setup (aux_axis_origin 12.5 -3.2)))",
        PcbLimits::default(),
    )
    .unwrap();
    let origin = view.effective_auxiliary_origin().unwrap();
    assert_eq!((origin.x, origin.y), (12.5, -3.2));
    assert_eq!(view.declared_board_thickness().unwrap(), Some(1.59));
    let selected = PcbView::parse_selected(
        "(kicad_pcb (setup (aux_axis_origin 1 2)))",
        PcbLimits::default(),
        PcbSelection::none(),
    )
    .unwrap();
    assert!(selected.effective_auxiliary_origin().is_err());
}

#[test]
fn malformed_authored_observations_do_not_become_absent_or_partial_defaults() {
    for field in [
        "(thickness)",
        "(thickness (nested 1.6))",
        "(thickness 1.6 9)",
        "(thickness 1.6 (nested 9))",
    ] {
        let source = format!("(kicad_pcb (general {field}))");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.declared_board_thickness().is_err(), "{field}");
    }
    for field in [
        "(aux_axis_origin)",
        "(aux_axis_origin 1)",
        "(aux_axis_origin 1 2 3)",
        "(aux_axis_origin 1 2 (nested 3))",
    ] {
        let source = format!("(kicad_pcb (setup {field}))");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.effective_auxiliary_origin().is_err(), "{field}");
    }
}
