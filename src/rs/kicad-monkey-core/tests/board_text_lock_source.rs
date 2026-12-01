use kicad_monkey_core::{PcbLimits, PcbView};

fn source(header: &str, fields: &str) -> String {
    format!(
        r#"(kicad_pcb (version 20241229)
      (gr_text {header} (at 2 3 150) (layer "F.SilkS") {fields}
        (effects (font (size 1 1) (thickness .15)))))"#
    )
}

#[test]
fn board_text_value_and_lock_use_exact_source_order_in_both_public_readers() {
    for (header, fields, value, locked) in [
        (r#""ACTUAL""#, "", "ACTUAL", false),
        (r#"locked "ACTUAL""#, "", "ACTUAL", true),
        (r#""locked""#, "", "locked", false),
        (r#"locked "locked""#, "", "locked", true),
        (r#""ACTUAL""#, "(locked yes)", "ACTUAL", true),
        (r#""ACTUAL""#, "(locked no)", "ACTUAL", false),
        (r#"locked "ACTUAL""#, "(locked no)", "ACTUAL", false),
        (
            r#""ACTUAL""#,
            "(locked true) (locked false)",
            "ACTUAL",
            false,
        ),
        (
            r#""ACTUAL""#,
            "(locked false) (locked true)",
            "ACTUAL",
            true,
        ),
    ] {
        let source = source(header, fields);
        let original = source.clone();
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let text = view.board_texts().next().unwrap().unwrap();
        let graphic = view.graphics().next().unwrap().unwrap();
        assert_eq!(text.text, value);
        assert_eq!(graphic.text.as_deref(), Some(value));
        assert_eq!(text.locked, locked);
        assert_eq!(graphic.locked, locked);
        assert_eq!((text.at.x, text.at.y, text.angle), (2., 3., 150.));
        assert_eq!(source, original);
    }
}

#[test]
fn malformed_and_reordered_text_locks_fail_in_both_public_readers() {
    for (header, fields) in [
        (r#""ACTUAL""#, "(locked invalid)"),
        (r#""ACTUAL""#, "(locked yes extra)"),
        (r#""ACTUAL""#, "(locked)"),
        (r#""ACTUAL""#, r#"(locked "yes")"#),
        (r#""ACTUAL""#, "(locked 1)"),
        (r#""ACTUAL""#, "(locked (yes))"),
        (r#""ACTUAL""#, "(locked invalid) (locked no)"),
        (r#""ACTUAL" locked"#, ""),
        (r#"locked locked "ACTUAL""#, ""),
        ("locked", ""),
    ] {
        let source = source(header, fields);
        let original = source.clone();
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        assert!(view.board_texts().next().unwrap().is_err(), "{source}");
        assert!(view.graphics().next().unwrap().is_err(), "{source}");
        assert_eq!(source, original);
    }
}
