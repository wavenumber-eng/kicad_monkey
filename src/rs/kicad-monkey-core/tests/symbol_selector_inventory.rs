//! Batch selector metadata must retain the existing single-member semantics.

use kicad_monkey_core::{symbol_plot_selector_inventory, symbol_plot_selectors};

#[test]
fn batch_matches_single_selection_for_sparse_common_inherited_and_cyclic_members() {
    let source = r#"(kicad_symbol_lib
      (symbol "Base" (symbol "Base_0_0") (symbol "Base_3_2") (symbol "Base_7_4"))
      (symbol "Middle" (extends "Base"))
      (symbol "Child" (extends "Middle"))
      (symbol "Own" (extends "Base") (symbol "Own_8_1"))
      (symbol "Common" (symbol "Common_0_0"))
      (symbol "Empty") (symbol "Missing" (extends "Absent"))
      (symbol "CycleA" (extends "CycleB")) (symbol "CycleB" (extends "CycleA"))
      (symbol "Unusual" (symbol "not-a-numeric-body"))
      (symbol "" (symbol "_2_1")) (symbol "EmptyParent" (extends "")))"#;
    let entries = symbol_plot_selector_inventory(source).unwrap();
    assert_eq!(entries.len(), 12);
    for entry in &entries {
        let name = entry.name.as_deref().unwrap();
        assert_eq!(
            entry.selectors,
            symbol_plot_selectors(source, name),
            "{name}"
        );
    }
    let names = entries
        .iter()
        .map(|entry| entry.name.as_deref().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "Base",
            "Middle",
            "Child",
            "Own",
            "Common",
            "Empty",
            "Missing",
            "CycleA",
            "CycleB",
            "Unusual",
            "",
            "EmptyParent"
        ]
    );
    let inherited = entries[2].selectors.as_ref().unwrap();
    assert_eq!(inherited.units, [3, 7]);
    assert_eq!(inherited.styles, [2, 4]);
    assert_eq!(entries[3].selectors.as_ref().unwrap().units, [8]);
}

#[test]
fn duplicate_and_missing_body_names_are_local_and_keep_existing_error_positions() {
    let source = r#"(kicad_symbol_lib
      (symbol "Duplicate" (symbol "Duplicate_1_1")) (symbol "Duplicate")
      (symbol "DuplicateChild" (extends "Duplicate"))
      (symbol "BadBody" (symbol)) (symbol "BadChild" (extends "BadBody"))
      (symbol "Healthy" (symbol "Healthy_6_3")))"#;
    let entries = symbol_plot_selector_inventory(source).unwrap();
    for entry in &entries {
        let name = entry.name.as_deref().unwrap();
        assert_eq!(
            entry.selectors,
            symbol_plot_selectors(source, name),
            "{name}"
        );
    }
    assert!(entries[..5].iter().all(|entry| entry.selectors.is_err()));
    assert_eq!(entries[5].selectors.as_ref().unwrap().units, [6]);
    let malformed = r#"(kicad_symbol_lib (symbol (extends Parent))
        (symbol "Healthy" (symbol "Healthy_6_3")))"#;
    let local = symbol_plot_selector_inventory(malformed).unwrap();
    assert!(local[0].name.is_none());
    assert!(local[0].selectors.is_err());
    assert_eq!(local[1].name.as_deref(), Some("Healthy"));
    assert_eq!(local[1].selectors.as_ref().unwrap().styles, [3]);
}

#[test]
fn invalid_roots_and_malformed_global_syntax_remain_outer_errors() {
    for source in [
        "",
        "(footprint A)",
        "(kicad_symbol_lib)(kicad_symbol_lib)",
        "(kicad_symbol_lib (symbol Incomplete)",
    ] {
        assert!(symbol_plot_selector_inventory(source).is_err(), "{source}");
    }
    assert!(
        symbol_plot_selector_inventory("(kicad_symbol_lib)")
            .unwrap()
            .is_empty()
    );
    let source = r#"(kicad_symbol_lib (symbol NoPlot
      (symbol NoPlot_4_2 (rectangle (start malformed 0))) ))"#;
    let entry = symbol_plot_selector_inventory(source).unwrap().remove(0);
    assert_eq!(
        entry.selectors.unwrap().units,
        [4],
        "metadata does not parse graphic coordinates"
    );
}
