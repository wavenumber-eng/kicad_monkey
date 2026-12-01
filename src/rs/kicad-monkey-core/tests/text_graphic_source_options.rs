use kicad_monkey_core::{PcbLimits, PcbView};

#[test]
fn unknown_nested_text_effects_remain_acquired_source_options() {
    for (declaration, expected) in [
        ("(future 1)", "effects.future"),
        ("(font (size 1 1) (future 1))", "effects.font.future"),
        ("(font (size 1 1) future)", "effects.font.future"),
        ("(justify left future)", "effects.justify.future"),
        ("(font (size 1 1) \"bold\")", "effects.font.bold"),
        ("(justify \"left\")", "effects.justify.left"),
    ] {
        let source = format!(
            r#"(kicad_pcb (version 20260101)
          (gr_text "A\nB" (at 1 2) (layer "F.SilkS") (effects {declaration})))"#
        );
        let before = source.clone();
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let graphic = view.graphics().next().unwrap().unwrap();
        assert_eq!(graphic.extra_declarations, [expected]);
        assert_eq!(source, before);
    }
}

#[test]
fn known_text_effects_keep_the_existing_source_projection() {
    let source = r#"(kicad_pcb (version 20260101)
      (gr_text "A\nB" (at 1 2) (layer "F.SilkS")
        (effects (font (face "KiCad Font") (size 1 1) (thickness .15)
          bold (italic yes) (line_spacing 1.3)) (justify left top mirror) hide)))"#;
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    assert!(
        view.graphics()
            .next()
            .unwrap()
            .unwrap()
            .extra_declarations
            .is_empty()
    );
}
