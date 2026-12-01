use kicad_monkey_core::{PcbLimits, PcbView};

fn source(header: &str, declarations: &str) -> String {
    format!(
        r#"(kicad_pcb (footprint "Lock" (layer "F.Cu")
        (fp_circle {header} (center 0 0) (end 1 0) {declarations}
          (stroke (width .12) (type solid)) (fill none) (layer "F.SilkS"))))"#
    )
}

#[test]
fn actual_source_graphic_locks_follow_order_without_modifying_original_source() {
    for (header, declarations, expected) in [
        ("", "", false),
        ("locked", "", true),
        ("", "(locked)", true),
        ("", "(locked yes)", true),
        ("", "(locked true)", true),
        ("", "(locked no)", false),
        ("", "(locked false)", false),
        ("locked", "(locked no)", false),
        ("", "(locked true) (locked false)", false),
        ("", "(locked false) (locked yes)", true),
    ] {
        let source = source(header, declarations);
        let original = source.clone();
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let graphic = view.footprint_graphics().next().unwrap().unwrap().graphic;
        assert_eq!(graphic.locked, expected, "{header} {declarations}");
        assert!(source[graphic.source_range].starts_with("(fp_circle"));
        assert_eq!(source, original);
    }
}

#[test]
fn malformed_graphic_locks_refuse_even_with_valid_prior_or_later_flags() {
    for declarations in [
        "(locked invalid)",
        "(locked yes extra)",
        "(locked 1)",
        "(locked 0)",
        r#"(locked "yes")"#,
        "(locked (yes))",
        "(locked yes (extra))",
        "(locked invalid) (locked no)",
        "(locked yes) (locked invalid)",
        "locked",
    ] {
        for header in ["", "locked"] {
            let source = source(header, declarations);
            let original = source.clone();
            let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
            let error = view.footprint_graphics().next().unwrap().unwrap_err();
            assert!(
                error.to_string().contains("Graphic") && error.to_string().contains("locked"),
                "{error}"
            );
            assert_eq!(source, original);
        }
    }
}
