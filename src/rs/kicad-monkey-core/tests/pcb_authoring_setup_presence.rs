use kicad_monkey_core::*;

#[path = "support/source_authoring/fixtures.rs"]
mod fixtures;

fn minimal_setup_board() -> AuthoredPcb {
    AuthoredPcb {
        layers: fixtures::layers(),
        graphics: vec![AuthoredGraphic {
            geometry: AuthoredGraphicGeometry::Line {
                start: AuthoredPoint {
                    x_mm: 0.0,
                    y_mm: 0.0,
                },
                end: AuthoredPoint {
                    x_mm: 1.0,
                    y_mm: 1.0,
                },
            },
            layer: "F.SilkS".into(),
            net: None,
            locked: false,
            stroke_width_mm: 0.12,
            stroke_kind: "solid".into(),
            fill: None,
            start_ending: None,
            end_ending: None,
            uuid: "00000000-0000-4000-8000-000000000001".into(),
            custom_properties: Default::default(),
        }],
        setup: AuthoredSetup {
            grid_origin: AuthoredPoint {
                x_mm: 1.0,
                y_mm: 2.0,
            },
            tenting_front: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn legacy_setup_output_stays_exact_and_optional_grid_keeps_absence_and_zero() {
    let original = minimal_setup_board();
    let legacy = original
        .canonical_text(PcbAuthoringLimits::default())
        .unwrap();
    assert!(legacy.contains("(grid_origin 1 2)"));
    assert!(legacy.contains("(tenting front)"));
    let mut explicit_legacy = original.clone();
    explicit_legacy.setup.emit_grid_origin = None;
    explicit_legacy.setup.tenting_declaration = None;
    assert_eq!(
        legacy,
        explicit_legacy
            .canonical_text(PcbAuthoringLimits::default())
            .unwrap()
    );
    for point in [
        None,
        Some(AuthoredPoint {
            x_mm: 0.0,
            y_mm: 0.0,
        }),
        Some(AuthoredPoint {
            x_mm: 1.25,
            y_mm: -2.5,
        }),
    ] {
        let mut board = original.clone();
        board.setup.set_grid_origin_declaration(point);
        let before = board.clone();
        let source = board.canonical_text(PcbAuthoringLimits::default()).unwrap();
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let setup = view.setup().unwrap().unwrap();
        assert_eq!(setup.has_grid_origin, point.is_some());
        if let Some(point) = point {
            assert_eq!(
                (setup.grid_origin.x, setup.grid_origin.y),
                (point.x_mm, point.y_mm)
            );
        }
        assert_eq!(board, before);
        let suffix = match point {
            None => "absent",
            Some(point) if point.x_mm == 0.0 => "zero",
            Some(_) => "nonzero",
        };
        fixtures::publish_for_independent_oracle(
            &format!("setup-grid-{suffix}.kicad_pcb"),
            &source,
        );
    }
}

#[test]
fn optional_tenting_emits_actual_yes_no_without_filling_absent_sides() {
    for (name, front, back) in [
        ("absent", None, None),
        ("false", Some(false), None),
        ("true", None, Some(true)),
        ("mixed", Some(true), Some(false)),
        ("both-false", Some(false), Some(false)),
    ] {
        let mut board = minimal_setup_board();
        board
            .setup
            .set_tenting_declaration(AuthoredFrontBackPolicy { front, back });
        let source = board.canonical_text(PcbAuthoringLimits::default()).unwrap();
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let flags = view.setup_tenting().unwrap();
        assert_eq!(flags.as_ref().and_then(|value| value.front), front);
        assert_eq!(flags.as_ref().and_then(|value| value.back), back);
        assert_eq!(flags.is_some(), front.is_some() || back.is_some());
        fixtures::publish_for_independent_oracle(
            &format!("setup-tenting-{name}.kicad_pcb"),
            &source,
        );
    }
}
