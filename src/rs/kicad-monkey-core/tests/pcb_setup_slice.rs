use kicad_monkey_core::{PcbFamily, PcbLimits, PcbSelection, PcbView};

const SOURCE: &str = r#"(kicad_pcb
  (setup
    (stackup
      (layer "F.Cu" (type "copper") (thickness 0.035 locked))
      (layer "dielectric 1" (type "core") (color "natural")
        (thickness 1.5) (material "FR4") (epsilon_r 4.6) (loss_tangent 0.02))
      (copper_finish "ENIG") (dielectric_constraints yes)
      (edge_connector bevelled) (edge_plating yes))
    (allow_soldermask_bridges_in_footprints no)
    (tenting front back)
    (covering (front yes) (back no))
    (plugging (front no) (back yes))
    (capping yes) (filling no)
    (aux_axis_origin 10 20) (grid_origin 1.5 2.5))
)"#;

#[test]
fn setup_and_stackup_match_close_to_format_semantics() {
    let view = PcbView::parse(SOURCE, PcbLimits::default()).expect("board");
    let setup = view.setup().expect("decode").expect("setup");
    assert_setup(&setup);
    assert_stackup(setup.stackup.as_ref().expect("stackup"));
}

fn assert_setup(setup: &kicad_monkey_core::PcbSetup) {
    assert!(setup.has_aux_axis_origin && setup.has_grid_origin);
    assert_eq!(
        (setup.aux_axis_origin.x, setup.aux_axis_origin.y),
        (10.0, 20.0)
    );
    assert_eq!((setup.grid_origin.x, setup.grid_origin.y), (1.5, 2.5));
    assert!(!setup.allow_soldermask_bridges_in_footprints);
    assert!(setup.tenting_front && setup.tenting_back);
    assert!(setup.covering_front && !setup.covering_back);
    assert!(!setup.plugging_front && setup.plugging_back);
    assert!(setup.capping && !setup.filling);
    assert_eq!(&SOURCE[setup.source_range.clone()][..6], "(setup");
}

fn assert_stackup(stackup: &kicad_monkey_core::PcbStackup) {
    assert_eq!(stackup.copper_finish, "ENIG");
    assert!(stackup.dielectric_constraints);
    assert_eq!(stackup.edge_connector, "bevelled");
    assert!(stackup.edge_plating);
    assert_eq!(stackup.layers.len(), 2);
    assert_eq!(stackup.layers[0].name, "F.Cu");
    assert_eq!(stackup.layers[0].type_name, "copper");
    assert!(stackup.layers[0].has_thickness);
    assert_eq!(stackup.layers[0].thickness, 0.035);
    assert!(stackup.layers[0].thickness_locked);
    assert_eq!(stackup.layers[1].material, "FR4");
    assert_eq!(stackup.layers[1].epsilon_r, Some(4.6));
    assert_eq!(stackup.layers[1].loss_tangent, Some(0.02));
}

#[test]
fn stackup_thickness_distinguishes_absent_zero_and_positive_declarations() {
    for (declaration, present, value, locked) in [
        ("", false, 0.0, false),
        ("(thickness 0)", true, 0.0, false),
        ("(thickness 0 locked)", true, 0.0, true),
        ("(thickness 0.035)", true, 0.035, false),
    ] {
        let source = format!(
            "(kicad_pcb (setup (stackup (layer \"F.Cu\" (type \"copper\") {declaration}))))"
        );
        let setup = PcbView::parse_selected(
            &source,
            PcbLimits::default(),
            PcbSelection::only(PcbFamily::Setup),
        )
        .expect("board")
        .setup()
        .expect("decode")
        .expect("setup");
        let layer = &setup.stackup.as_ref().expect("stackup").layers[0];
        assert_eq!(layer.has_thickness, present);
        assert_eq!(layer.thickness, value);
        assert_eq!(layer.thickness_locked, locked);
        assert!(source[layer.source_range.clone()].contains(declaration));
    }
}

#[test]
fn malformed_stackup_thickness_is_not_an_authored_zero() {
    for declaration in ["(thickness)", "(thickness locked)", "(thickness NaN)"] {
        let source = format!(
            "(kicad_pcb (setup (stackup (layer \"F.Cu\" (type \"copper\") {declaration}))))"
        );
        PcbView::parse(&source, PcbLimits::default())
            .expect("board")
            .setup()
            .expect_err("malformed thickness must fail");
    }
}

#[test]
fn setup_selection_is_explicit_and_stackup_limits_fail_before_growth() {
    let hidden = PcbView::parse_selected(SOURCE, PcbLimits::default(), PcbSelection::none())
        .expect("hidden setup");
    assert!(hidden.setup().expect("hidden").is_none());
    let selected = PcbView::parse_selected(
        SOURCE,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::Setup),
    )
    .expect("selected");
    assert_eq!(
        selected.setup().expect("selected setup"),
        PcbView::parse(SOURCE, PcbLimits::default())
            .expect("full")
            .setup()
            .expect("full setup")
    );

    let limited = PcbView::parse(
        SOURCE,
        PcbLimits {
            max_stackup_layers: 1,
            ..PcbLimits::default()
        },
    )
    .expect("stackup is lazy");
    limited.setup().expect_err("layer limit");
}

#[test]
fn absent_setup_and_stackup_use_python_defaults() {
    let board = PcbView::parse("(kicad_pcb)", PcbLimits::default()).expect("board");
    assert!(board.setup().expect("absent").is_none());
    let setup = PcbView::parse("(kicad_pcb (setup))", PcbLimits::default())
        .expect("board")
        .setup()
        .expect("decode")
        .expect("setup");
    assert_eq!(
        (setup.aux_axis_origin.x, setup.aux_axis_origin.y),
        (0.0, 0.0)
    );
    assert_eq!((setup.grid_origin.x, setup.grid_origin.y), (0.0, 0.0));
    assert!(!setup.has_aux_axis_origin && !setup.has_grid_origin);
    assert!(setup.stackup.is_none());

    for (declarations, aux_present, grid_present) in [
        ("(aux_axis_origin 0 0)", true, false),
        ("(grid_origin 0 0)", false, true),
        ("(aux_axis_origin 0 0) (grid_origin 0 0)", true, true),
    ] {
        let source = format!("(kicad_pcb (setup {declarations}))");
        let setup = PcbView::parse(&source, PcbLimits::default())
            .expect("board")
            .setup()
            .expect("decode")
            .expect("setup");
        assert_eq!(setup.has_aux_axis_origin, aux_present);
        assert_eq!(setup.has_grid_origin, grid_present);
        assert_eq!(
            (setup.aux_axis_origin.x, setup.aux_axis_origin.y),
            (0.0, 0.0)
        );
        assert_eq!((setup.grid_origin.x, setup.grid_origin.y), (0.0, 0.0));
    }
}

#[test]
fn bare_sublayers_keep_order_scope_presence_and_source_ranges() {
    let source = r#"(kicad_pcb (setup (stackup
      (layer "dielectric 1" (type "prepreg")
        (material "FR4 main") (epsilon_r 4.6) (loss_tangent 0)
        addsublayer (thickness 0 locked) (material "zero ply") (epsilon_r 0)
        addsublayer (thickness 0.25) (material "玻璃") (color "natural")
          (epsilon_r 3.7) (loss_tangent 0.02)))))"#;
    let setup = PcbView::parse(source, PcbLimits::default())
        .unwrap()
        .setup()
        .unwrap()
        .unwrap();
    let layer = &setup.stackup.as_ref().unwrap().layers[0];
    assert_main_and_zero_sublayer(layer);
    let ply = &layer.sublayers[1];
    assert!(ply.has_thickness && !ply.thickness_locked);
    assert_eq!(ply.thickness, 0.25);
    assert_eq!(ply.material, "玻璃");
    assert_eq!(ply.color, "natural");
    assert_eq!(ply.epsilon_r, Some(3.7));
    assert_eq!(ply.loss_tangent, Some(0.02));
    for sublayer in &layer.sublayers {
        assert!(source[sublayer.source_range.clone()].starts_with("addsublayer"));
    }
}

fn assert_main_and_zero_sublayer(layer: &kicad_monkey_core::PcbStackupLayer) {
    assert!(!layer.has_thickness);
    assert_eq!(layer.thickness, 0.0);
    assert_eq!(layer.material, "FR4 main");
    assert_eq!(layer.loss_tangent, Some(0.0));
    assert_eq!(layer.sublayers.len(), 2);
    let zero = &layer.sublayers[0];
    assert!(zero.has_thickness && zero.thickness_locked);
    assert_eq!(zero.thickness, 0.0);
    assert_eq!(zero.material, "zero ply");
    assert_eq!(zero.epsilon_r, Some(0.0));
    assert_eq!(zero.loss_tangent, None);
}

#[test]
fn malformed_sublayer_thickness_and_nested_separator_fail() {
    for declaration in [
        "addsublayer (thickness)",
        "addsublayer (thickness NaN)",
        "(addsublayer (thickness 0.2))",
    ] {
        let source = format!(
            "(kicad_pcb (setup (stackup (layer \"dielectric 1\" (type \"core\") {declaration}))))"
        );
        assert!(
            PcbView::parse(&source, PcbLimits::default())
                .unwrap()
                .setup()
                .is_err()
        );
    }
}

#[test]
fn sublayer_scalar_and_child_limits_bound_growth() {
    for fields in [
        "addsublayer ".repeat(31),
        "addsublayer (thickness 0.1) ".repeat(31),
    ] {
        let source = format!(
            "(kicad_pcb (setup (stackup (layer \"dielectric 1\" (type \"core\") {fields}))))"
        );
        let setup = PcbView::parse(&source, PcbLimits::default())
            .unwrap()
            .setup()
            .unwrap()
            .unwrap();
        assert_eq!(setup.stackup.unwrap().layers[0].sublayers.len(), 31);
    }
    for fields in [
        "addsublayer ".repeat(32),
        "addsublayer (thickness 0.1) ".repeat(32),
    ] {
        let source = format!(
            "(kicad_pcb (setup (stackup (layer \"dielectric 1\" (type \"core\") {fields}))))"
        );
        let error = PcbView::parse(&source, PcbLimits::default())
            .unwrap()
            .setup()
            .unwrap_err();
        assert_eq!(error.kind, kicad_monkey_core::ErrorKind::ResourceLimit);
    }
}

#[test]
fn quoted_marker_and_name_do_not_create_sublayers() {
    let source = r#"(kicad_pcb (setup (stackup (layer "addsublayer" (type "core")
      "addsublayer" (thickness 0.1) (material "addsublayer")))))"#;
    let setup = PcbView::parse(source, PcbLimits::default())
        .unwrap()
        .setup()
        .unwrap()
        .unwrap();
    let layer = &setup.stackup.as_ref().unwrap().layers[0];
    assert_eq!(layer.name, "addsublayer");
    assert_eq!(layer.material, "addsublayer");
    assert!(layer.sublayers.is_empty());
}

#[test]
fn authored_tenting_optional_flags_do_not_become_effective_setup_defaults() {
    for (setup, expected) in [
        ("", None),
        ("(setup)", None),
        ("(setup (tenting))", None),
        (
            "(setup (tenting front back))",
            Some((Some(true), Some(true))),
        ),
        ("(setup (tenting front))", Some((Some(true), None))),
        ("(setup (tenting (front no)))", Some((Some(false), None))),
        ("(setup (tenting (back yes)))", Some((None, Some(true)))),
        (
            "(setup (tenting (front yes) (back no)))",
            Some((Some(true), Some(false))),
        ),
        (
            "(setup (tenting (front no) (back no)))",
            Some((Some(false), Some(false))),
        ),
        ("(setup (tenting (front none) (back none)))", None),
    ] {
        let source = format!("(kicad_pcb (version 20240108) {setup})");
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let flags = view.setup_tenting().unwrap();
        assert_eq!(flags.map(|row| (row.front, row.back)), expected);
    }
}

#[test]
fn authored_tenting_malformed_policy_is_fatal_before_multiplicity_refusal() {
    for declaration in [
        r#"(tenting (front invalid))"#,
        r#"(tenting (front yes extra))"#,
        r#"(tenting (front))"#,
        r#"(tenting (front "yes"))"#,
        r#"(tenting "front")"#,
        r#"(tenting (right yes))"#,
        r#"(tenting (front true))"#,
        r#"(tenting (front yes (extra)))"#,
        r#"(tenting front) (tenting (front invalid))"#,
    ] {
        let source = format!("(kicad_pcb (version 20240108) (setup {declaration}))");
        let error = PcbView::parse(&source, PcbLimits::default())
            .unwrap()
            .setup_tenting()
            .unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Tree);
        assert!(error.position.is_some());
    }
    for declaration in [
        "(tenting front front)",
        "(tenting front (front no))",
        "(tenting (front no) (front yes))",
        "(tenting front) (tenting back)",
    ] {
        let source = format!("(kicad_pcb (version 20240108) (setup {declaration}))");
        let error = PcbView::parse(&source, PcbLimits::default())
            .unwrap()
            .setup_tenting()
            .unwrap_err();
        assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Build);
        assert!(error.message.contains("duplicate or mixed"));
    }
}

#[test]
fn a_board_with_no_setup_or_layers_has_kicads_defaults() {
    // kicad-cli 10.0.5 `pcb upgrade` of such a board writes these defaults.
    let board = PcbView::parse(
        r#"(kicad_pcb (version 20241229) (generator "pcbnew"))"#,
        PcbLimits::default(),
    )
    .expect("empty board");
    let setup = board.effective_setup().expect("default setup");
    assert!(setup.tenting_front && setup.tenting_back);
    assert!(!setup.covering_front && !setup.plugging_back && !setup.capping);
    assert!(setup.stackup.is_none());
    let layers = board.effective_layers().expect("default layers");
    let copper: Vec<_> = layers
        .iter()
        .filter(|layer| layer.name.ends_with(".Cu"))
        .map(|layer| (layer.ordinal, layer.name.as_str()))
        .collect();
    assert_eq!(copper, [(0, "F.Cu"), (2, "B.Cu")]);
    assert!(layers.iter().any(|layer| layer.name == "Edge.Cuts"));
    // Declared layers are kept as stored.
    let declared = PcbView::parse(
        r#"(kicad_pcb (layers (0 "F.Cu" signal) (31 "B.Cu" signal)))"#,
        PcbLimits::default(),
    )
    .expect("declared");
    assert_eq!(declared.effective_layers().expect("declared").len(), 2);
}
