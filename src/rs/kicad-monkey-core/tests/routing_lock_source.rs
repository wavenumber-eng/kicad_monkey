use kicad_monkey_core::{PcbLimits, PcbView};

fn read(kind: &str, flags: &str) -> Result<bool, String> {
    let mid = if kind == "arc" { "(mid .5 1)" } else { "" };
    let source = format!(
        "(kicad_pcb ({kind} (start 0 0) {mid} (end 1 0) {flags} (width .1) (layer \"F.Cu\")))"
    );
    let original = source.clone();
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    let result = if kind == "segment" {
        view.segments().next().unwrap().map(|row| row.locked)
    } else {
        view.arcs().next().unwrap().map(|row| row.locked)
    };
    assert_eq!(source, original);
    result.map_err(|error| error.to_string())
}

#[test]
fn routing_locks_follow_actual_order_in_both_routing_families() {
    for kind in ["segment", "arc"] {
        for (flags, expected) in [
            ("", false),
            ("locked", true),
            ("(locked)", true),
            ("locked (locked no)", false),
            ("(locked no) locked", true),
            ("(locked true) (locked false)", false),
            ("(locked false) (locked yes)", true),
        ] {
            assert_eq!(read(kind, flags).unwrap(), expected, "{kind}: {flags}");
        }
    }
}

#[test]
fn malformed_routing_locks_are_fatal_even_after_valid_flags() {
    for kind in ["segment", "arc"] {
        for invalid in [
            "(locked invalid)",
            "(locked yes extra)",
            "(locked 1)",
            "(locked \"yes\")",
            "(locked (yes))",
            "locked locked",
        ] {
            let error = read(kind, &format!("(locked yes) {invalid}")).unwrap_err();
            assert!(error.contains("locked"), "{error}");
        }
        let source = format!(
            "(kicad_pcb ({kind} (start 0 0) (mid .5 1) (end 1 0) (width .1) (layer \"F.Cu\") locked))"
        );
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let failed = if kind == "segment" {
            view.segments().next().unwrap().is_err()
        } else {
            view.arcs().next().unwrap().is_err()
        };
        assert!(failed);
    }
}

#[test]
fn richer_shape_leaves_retain_source_order_without_affecting_text_fields() {
    let source = "(kicad_pcb (gr_rect (start 0 0) (end 1 1) (effects) (future 0) (render_cache) (hide no) (layer \"F.SilkS\")) (gr_text \"ACTUAL\" (at 1 1) (effects (font (size 1 1))) (layer \"F.SilkS\")))";
    let view = PcbView::parse(source, PcbLimits::default()).unwrap();
    let rows = view.graphics().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(
        rows[0].extra_declarations,
        ["effects", "future", "render_cache", "hide"]
    );
    assert!(rows[1].extra_declarations.is_empty());
}
