use kicad_monkey_core::{SymbolBooleanField, SymbolLibraryView, parse};

#[path = "support/symbol_library_rename.rs"]
mod rename;

const SOURCE: &str = r#"# library comment survives
(kicad_symbol_lib
  (version 20231120)
  (generator kicad_symbol_editor)
  (symbol "Base"
    (property "Reference" "U")
    (in_bom yes)
    (on_board no)
    (symbol "Base_1_1"
      (pin input line (at 0 0 0) (length 2.54) (name "A") (number "1")))
    (future_extension "preserve me"))
  (symbol "Derived"
    (extends "Base")
    (power local)
    (symbol "Derived_1_1"
      (pin power_in inverted (at 0 0 90) (length 2.54) (name "VCC") (number "2"))
      (pin power_in line (at 0 0 270) (length 2.54) (name "GND") (number "3"))))
)
"#;

#[test]
fn typed_view_iterates_ordered_symbol_summaries_without_a_generic_tree() {
    let view = SymbolLibraryView::parse(SOURCE).expect("view");
    assert_eq!(view.symbol_count(), 2);
    let symbols = view
        .symbols()
        .collect::<Result<Vec<_>, _>>()
        .expect("summaries");
    assert_eq!(symbols[0].name, "Base");
    assert_eq!(symbols[0].extends, None);
    assert!(symbols[0].in_bom);
    assert!(!symbols[0].on_board);
    assert!(!symbols[0].power);
    assert_eq!(
        (
            symbols[0].property_count,
            symbols[0].subsymbol_count,
            symbols[0].pin_count
        ),
        (1, 1, 1)
    );
    assert_eq!(symbols[1].name, "Derived");
    assert_eq!(symbols[1].extends.as_deref(), Some("Base"));
    assert!(symbols[1].in_bom);
    assert!(symbols[1].on_board);
    assert!(symbols[1].power);
    assert_eq!(symbols[1].power_kind.as_deref(), Some("local"));
    assert_eq!(
        (
            symbols[1].property_count,
            symbols[1].subsymbol_count,
            symbols[1].pin_count
        ),
        (0, 1, 2)
    );
}

#[test]
fn focused_existing_and_inserted_flags_preserve_unknown_source_bytes() {
    let view = SymbolLibraryView::parse(SOURCE).expect("view");
    let changed = view
        .set_boolean("Base", SymbolBooleanField::OnBoard, true, usize::MAX)
        .expect("existing flag edit");
    assert!(changed.changed);
    assert!(changed.source.contains("(on_board yes)"));
    assert!(
        changed
            .source
            .contains("(future_extension \"preserve me\")")
    );
    parse(&changed.source).expect("edited source parses");

    let view = SymbolLibraryView::parse(&changed.source).expect("reparse");
    let inserted = view
        .set_boolean("Derived", SymbolBooleanField::InBom, false, usize::MAX)
        .expect("insert defaulted flag");
    assert!(inserted.changed);
    assert!(inserted.source.contains("(in_bom no)"));
    parse(&inserted.source).expect("inserted source parses");

    let second = SymbolLibraryView::parse(&inserted.source)
        .expect("second view")
        .set_boolean("Derived", SymbolBooleanField::InBom, false, usize::MAX)
        .expect("stable second write");
    assert!(!second.changed);
    assert_eq!(second.source, inserted.source);
}

#[test]
fn malformed_lazy_metadata_reports_an_absolute_position() {
    let source = "# prefix\n(kicad_symbol_lib\n  (symbol \"D\" (in_bom maybe)))\n";
    let view = SymbolLibraryView::parse(source).expect("view");
    let error = view
        .symbols()
        .next()
        .expect("symbol")
        .expect_err("bad flag");
    let position = error.position.expect("position");
    assert_eq!(position.offset, source.find("(in_bom").expect("offset"));
    assert_eq!(position.line, 3);
}
