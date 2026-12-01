use kicad_monkey_core::library_edits::{
    SymbolPropertyUpdate, materialize_symbol_unit, symbol_property_values, upsert_symbol_properties,
};
use kicad_monkey_core::symbol_authoring::{AuthoredSymbolProperty, SymbolAuthoringLimits};
use kicad_monkey_core::{SymbolLibraryView, symbol_plot_document};

const MAX: usize = 1_000_000;

fn limits() -> SymbolAuthoringLimits {
    SymbolAuthoringLimits {
        max_output_bytes: MAX,
        ..Default::default()
    }
}

#[test]
fn property_update_preserves_exact_scalar_neighbors_and_unrelated_members() {
    let source = r#"(kicad_symbol_lib
 (symbol "Chosen"
  (property private "mFg" "Old" (at 4.000 5.000 90) (vendor  9.00)
    (effects (font (face "Custom") (size 3 4)) (hide yes)))
  (property "Value" "A\\B")
  (symbol "Chosen_1_1" (unknown  1.00)))
 (symbol "Other" (property "mFg" "Untouched")))"#;
    let inventory = symbol_property_values(source, "Chosen").unwrap();
    assert_eq!(inventory.len(), 2);
    assert_eq!(inventory[0].name, "mFg");
    assert_eq!(inventory[0].value, "Old");
    let mut next = AuthoredSymbolProperty::new("Application spelling", "Acme \"Inc\"");
    next.at.x_nm = 800;
    let edit = upsert_symbol_properties(
        source,
        "Chosen",
        &[SymbolPropertyUpdate {
            existing_name: Some("mFg"),
            property: &next,
        }],
        limits(),
    )
    .unwrap();
    assert_eq!(edit.changed_forms, 1);
    assert_eq!(
        edit.source,
        source.replacen("\"Old\"", "\"Acme \\\"Inc\\\"\"", 1)
    );
    assert_eq!(
        symbol_property_values(&edit.source, "Chosen").unwrap()[0].value,
        next.value
    );
    assert_eq!(
        upsert_symbol_properties(
            &edit.source,
            "Chosen",
            &[SymbolPropertyUpdate {
                existing_name: Some("mFg"),
                property: &next
            }],
            limits()
        )
        .unwrap()
        .changed_forms,
        0
    );
}

#[test]
fn insertion_uses_caller_typed_presentation_and_precedes_owned_bodies() {
    let source = r#"(kicad_symbol_lib (symbol "Chosen"
 (property "Reference" "U" (at 7 8 0))
 (unknown  1.2300)
 (symbol "Chosen_1_1")) (symbol "Other" (unknown  9.000)))"#;
    let mut property = AuthoredSymbolProperty::new("Vendor", "");
    property.hidden = true;
    property.at.x_nm = 2_000_000;
    property.at.y_nm = 3_000_000;
    property.effects.bold = true;
    let edit = upsert_symbol_properties(
        source,
        "Chosen",
        &[SymbolPropertyUpdate {
            existing_name: None,
            property: &property,
        }],
        limits(),
    )
    .unwrap();
    assert_eq!(
        symbol_property_values(&edit.source, "Chosen").unwrap()[1].value,
        ""
    );
    assert!(edit.source.contains("(unknown  1.2300)"));
    assert!(edit.source.contains("(symbol \"Other\" (unknown  9.000))"));
    assert!(edit.source.find("\"Vendor\"").unwrap() < edit.source.find("\"Chosen_1_1\"").unwrap());
    assert!(edit.source.contains("(at 2 3 0)"));
    assert!(edit.source.contains("(hide yes)"));
    assert!(edit.source.contains("(bold yes)"));
    SymbolLibraryView::parse(&edit.source).unwrap();
}

#[test]
fn property_edits_refuse_ambiguous_stale_duplicate_and_invalid_insertions() {
    let source = r#"(kicad_symbol_lib (symbol "A" (property "Value" "old")))"#;
    let property = AuthoredSymbolProperty::new("Value", "new");
    for existing_name in [None, Some("Missing")] {
        assert!(
            upsert_symbol_properties(
                source,
                "A",
                &[SymbolPropertyUpdate {
                    existing_name,
                    property: &property
                }],
                limits()
            )
            .is_err()
        );
    }
    assert!(
        upsert_symbol_properties(
            source,
            "A",
            &[
                SymbolPropertyUpdate {
                    existing_name: Some("Value"),
                    property: &property
                },
                SymbolPropertyUpdate {
                    existing_name: Some("Value"),
                    property: &property
                },
            ],
            limits()
        )
        .is_err()
    );
    let duplicate =
        r#"(kicad_symbol_lib (symbol "A" (property "Value" "1") (property "Value" "2")))"#;
    assert_eq!(symbol_property_values(duplicate, "A").unwrap().len(), 2);
    assert!(
        upsert_symbol_properties(
            duplicate,
            "A",
            &[SymbolPropertyUpdate {
                existing_name: Some("Value"),
                property: &property
            }],
            limits()
        )
        .is_err()
    );
    let mut bad = AuthoredSymbolProperty::new("Added", "data");
    bad.angle_deg = f64::NAN;
    assert!(
        upsert_symbol_properties(
            source,
            "A",
            &[SymbolPropertyUpdate {
                existing_name: None,
                property: &bad
            }],
            limits()
        )
        .is_err()
    );
    assert!(symbol_property_values("(kicad_symbol_lib (symbol A) (symbol A))", "A").is_err());
    assert!(symbol_property_values(source, "a").is_err());
}

#[test]
fn inherited_unit_selection_keeps_shared_bodies_styles_and_unknown_source() {
    let source = r#"(kicad_symbol_lib
 (symbol "Base"
   (unknown  1.2000)
   (symbol "Base_0_0" (circle (center 0 0) (radius 1) (stroke (width 0.1) (type default)) (fill (type none))))
   (symbol "Base_1_1" (unknown first))
   (symbol "Base_2_0" (unknown shared-style))
   (symbol "Base_2_1" (unknown alternate-one))
   (symbol "Base_2_2" (unknown alternate-two)))
 (symbol "Child" (extends "Base")
   (symbol "Child_0_1" (unknown child-shared))
   (symbol "vendor-body" (unknown unclassified)))
 (symbol "Other" (symbol "Other_2_1" (unknown  5.000))))"#;
    let edit = materialize_symbol_unit(source, "Child", 2, MAX).unwrap();
    assert!(edit.source.contains("(unknown  1.2000)"));
    assert!(edit.source.contains("(symbol \"Base_0_0\""));
    assert!(
        edit.source
            .contains("(symbol \"Base_1_0\" (unknown shared-style))")
    );
    assert!(
        edit.source
            .contains("(symbol \"Base_1_1\" (unknown alternate-one))")
    );
    assert!(
        edit.source
            .contains("(symbol \"Base_1_2\" (unknown alternate-two))")
    );
    assert!(!edit.source.contains("(unknown first)"));
    assert!(
        edit.source
            .contains("(symbol \"Child_0_1\" (unknown child-shared))")
    );
    assert!(
        edit.source
            .contains("(symbol \"vendor-body\" (unknown unclassified))")
    );
    assert!(
        edit.source
            .contains("(symbol \"Other\" (symbol \"Other_2_1\" (unknown  5.000)))")
    );
    assert_eq!(
        materialize_symbol_unit(&edit.source, "Child", 1, MAX)
            .unwrap()
            .source,
        edit.source
    );
}

#[test]
fn selected_unit_materializes_then_exact_rename_preserves_parent_resolution() {
    let source = r#"(kicad_symbol_lib
 (symbol "Base"
   (symbol "Base_0_0" (circle (center 0 0) (radius 1) (stroke (width 0.1) (type default)) (fill (type none))))
   (symbol "Base_2_1" (circle (center 3 0) (radius 1) (stroke (width 0.1) (type default)) (fill (type none)))))
 (symbol "Child" (extends "Base")))"#;
    let selected = materialize_symbol_unit(source, "Child", 2, MAX).unwrap();
    let renamed = SymbolLibraryView::parse(&selected.source)
        .unwrap()
        .rename_symbol("Child", "Placed", MAX)
        .unwrap();
    assert!(renamed.source.contains("(extends \"Base\")"));
    assert!(
        renamed
            .source
            .contains("(symbol \"Placed\" (extends \"Base\"))")
    );
    assert!(renamed.source.contains("(symbol \"Base_1_1\""));
    let plot = symbol_plot_document(&renamed.source, "Placed", Some(1), 1).unwrap();
    assert_eq!(plot.extends.as_deref(), Some("Base"));
    assert!(
        plot.records
            .iter()
            .any(|record| record.unit == 0 && !record.operations.is_empty())
    );
}

#[test]
fn unit_materialization_reuses_kicad_item_projection_and_preserves_actual_prefix() {
    let source = r#"(kicad_symbol_lib
 (symbol "Lib:Foo{slash}Bar"
   (symbol "Foo/Bar_0_0")
   (symbol "Foo/Bar_1_1")
   (symbol "Foo{slash}Bar_2_1")))"#;
    let edit = materialize_symbol_unit(source, "Lib:Foo{slash}Bar", 2, MAX).unwrap();
    assert!(edit.source.contains("(symbol \"Lib:Foo{slash}Bar\""));
    assert!(edit.source.contains("(symbol \"Foo/Bar_0_0\")"));
    assert!(edit.source.contains("(symbol \"Foo{slash}Bar_1_1\")"));
    assert!(!edit.source.contains("(symbol \"Foo/Bar_1_1\")"));
    let renamed = SymbolLibraryView::parse(&edit.source)
        .unwrap()
        .rename_symbol("Lib:Foo{slash}Bar", "Placed", MAX)
        .unwrap();
    assert!(renamed.source.contains("(symbol \"Placed_1_1\")"));
}

#[test]
fn unit_edits_refuse_missing_ambiguous_cyclic_and_colliding_selections() {
    for source in [
        "(kicad_symbol_lib (symbol A (extends Missing)))",
        "(kicad_symbol_lib (symbol A (extends B)) (symbol B (extends A)))",
        "(kicad_symbol_lib (symbol A (extends B) (extends B)) (symbol B))",
        "(kicad_symbol_lib (symbol A) (symbol A))",
        "(kicad_symbol_lib (symbol A (symbol A_2_1) (symbol A_02_1)))",
        "(kicad_symbol_lib (symbol A (symbol A_1_1)))",
    ] {
        assert!(
            materialize_symbol_unit(source, "A", 2, MAX).is_err(),
            "{source}"
        );
    }
    let source = "(kicad_symbol_lib (symbol A (symbol A_1_1) (symbol A_2_1)))";
    assert_eq!(
        materialize_symbol_unit(source, "A", 1, MAX).unwrap().source,
        source
    );
    assert!(materialize_symbol_unit(source, "A", 0, MAX).is_err());
    assert!(materialize_symbol_unit(source, "a", 2, MAX).is_err());
    assert!(materialize_symbol_unit(source, "A", 2, 1).is_err());
}
