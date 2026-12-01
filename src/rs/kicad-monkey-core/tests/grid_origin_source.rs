use kicad_monkey_core::{PcbLimits, PcbView};

#[test]
fn authored_grid_presence_and_last_winning_coordinate_are_source_owned() {
    for (declarations, present, expected) in [
        ("", false, (0.0, 0.0)),
        ("(grid_origin 0 0)", true, (0.0, 0.0)),
        ("(grid_origin .0000001 -2)", true, (0.0000001, -2.0)),
        ("(grid_origin -3.5 4.25)", true, (-3.5, 4.25)),
        ("(grid_origin 1 2) (grid_origin 0 0)", true, (0.0, 0.0)),
        ("(grid_origin 0 0) (grid_origin 1 2)", true, (1.0, 2.0)),
    ] {
        let source = format!("(kicad_pcb (setup {declarations}))");
        let original = source.clone();
        let setup = PcbView::parse(&source, PcbLimits::default())
            .unwrap()
            .setup()
            .unwrap()
            .unwrap();
        assert_eq!(setup.has_grid_origin, present);
        assert_eq!((setup.grid_origin.x, setup.grid_origin.y), expected);
        assert_eq!(source, original);
    }
    assert!(
        PcbView::parse("(kicad_pcb)", PcbLimits::default())
            .unwrap()
            .setup()
            .unwrap()
            .is_none()
    );
}

#[test]
fn every_malformed_grid_row_refuses_before_any_later_value_can_hide_it() {
    for declaration in [
        "(grid_origin)",
        "(grid_origin 1)",
        "(grid_origin 1 2 3)",
        "(grid_origin yes 2)",
        r#"(grid_origin "1" 2)"#,
        "(grid_origin (x 1) 2)",
        "(grid_origin NaN 2)",
        "(grid_origin inf 2)",
        "(grid_origin 1e999 2)",
    ] {
        for declarations in [
            declaration.to_owned(),
            format!("{declaration} (grid_origin 0 0)"),
            format!("(grid_origin 0 0) {declaration}"),
        ] {
            let source = format!("(kicad_pcb (setup {declarations}))");
            let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
            assert!(view.setup().is_err(), "{declarations}");
        }
    }
}
