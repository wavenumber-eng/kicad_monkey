use kicad_monkey_core::SymbolLibraryView;

fn rename(source: &str, old: &str, new: &str) -> String {
    let edit = SymbolLibraryView::parse(source)
        .unwrap()
        .rename_symbol(old, new, usize::MAX)
        .unwrap();
    assert!(edit.changed);
    edit.source
}

#[test]
fn rename_changes_only_selected_root_and_direct_owned_unit_scalars() {
    let source = concat!(
        "# Old survives\r\n(kicad_symbol_lib\r\n",
        " (symbol \"Old\" (property \"Value\" \"Old\")\r\n",
        "  (symbol \"Old_0_1\" (unit_name \"Old\") (text \"Old_1_1\"))\r\n",
        "  (symbol \"Old_2_2\" (pin input line (name \"Old\")))\r\n",
        "  (future (symbol \"Old_9_9\")))\r\n",
        " (symbol \"Other\" (extends \"Old\") (symbol \"Other_1_1\")))\r\n",
    );
    let expected = concat!(
        "# Old survives\r\n(kicad_symbol_lib\r\n",
        " (symbol \"New\" (property \"Value\" \"Old\")\r\n",
        "  (symbol \"New_0_1\" (unit_name \"Old\") (text \"Old_1_1\"))\r\n",
        "  (symbol \"New_2_2\" (pin input line (name \"Old\")))\r\n",
        "  (future (symbol \"Old_9_9\")))\r\n",
        " (symbol \"Other\" (extends \"Old\") (symbol \"Other_1_1\")))\r\n",
    );
    assert_eq!(rename(source, "Old", "New"), expected);
}

#[test]
fn qualified_and_slash_escaped_roots_follow_pinned_item_prefix_semantics() {
    for (source, old, new, expected) in [
        (
            r#"(kicad_symbol_lib (symbol "Lib:Old" (symbol "Old_0_1")))"#,
            "Lib:Old",
            "Other:New",
            r#"(kicad_symbol_lib (symbol "Other:New" (symbol "New_0_1")))"#,
        ),
        (
            r#"(kicad_symbol_lib (symbol "A{slash}B" (symbol "A/B_1_2")))"#,
            "A{slash}B",
            "C{slash}D",
            r#"(kicad_symbol_lib (symbol "C{slash}D" (symbol "C/D_1_2")))"#,
        ),
        (
            r#"(kicad_symbol_lib (symbol "A{slash}B" (symbol "A{slash}B_1_1")))"#,
            "A{slash}B",
            "C/D",
            r#"(kicad_symbol_lib (symbol "C/D" (symbol "C/D_1_1")))"#,
        ),
    ] {
        assert_eq!(rename(source, old, new), expected);
    }
}

#[test]
fn unicode_literal_braces_quotes_and_suffix_looking_root_remain_stored_scalars() {
    let source = r#"(kicad_symbol_lib (symbol "Old_1_1" (symbol "Old_1_1_0_1")))"#;
    let expected =
        r#"(kicad_symbol_lib (symbol "库\"名:新{colon}_2_3" (symbol "新{colon}_2_3_0_1")))"#;
    assert_eq!(rename(source, "Old_1_1", "库\"名:新{colon}_2_3"), expected);
    let names = SymbolLibraryView::parse(expected)
        .unwrap()
        .symbols()
        .map(|entry| entry.unwrap().name.into_owned())
        .collect::<Vec<_>>();
    assert_eq!(names, ["库\"名:新{colon}_2_3"]);
}

#[test]
fn malformed_owned_units_and_duplicate_roots_refuse_without_changing_read_admission() {
    for source in [
        r#"(kicad_symbol_lib (symbol "Old" (symbol "Other_1_1")))"#,
        r#"(kicad_symbol_lib (symbol "Old" (symbol "Old_bad_1")))"#,
        r#"(kicad_symbol_lib (symbol "Old" (symbol "Old_1_1_extra")))"#,
        r#"(kicad_symbol_lib (symbol "Old" (symbol "Old_1_1") (symbol "Old_1_1")))"#,
        r#"(kicad_symbol_lib (symbol "Old") (symbol "Old"))"#,
        r#"(kicad_symbol_lib (symbol "Old") (symbol "New"))"#,
    ] {
        let view = SymbolLibraryView::parse(source).expect("read view remains permissive");
        assert!(
            view.rename_symbol("Old", "New", usize::MAX).is_err(),
            "{source}"
        );
    }
    assert_eq!(
        rename(
            r#"(kicad_symbol_lib (symbol "Old" (symbol "Old_1_1")))"#,
            "Old",
            "New"
        ),
        r#"(kicad_symbol_lib (symbol "New" (symbol "New_1_1")))"#,
    );
}

#[test]
fn exact_selection_and_caller_output_budget_have_no_fixed_source_cap() {
    let source = r#"(kicad_symbol_lib (symbol "Old"))"#;
    let view = SymbolLibraryView::parse(source).unwrap();
    assert!(view.rename_symbol("old", "New", usize::MAX).is_err());
    for invalid in ["", "Lib:A:B", "Bad\nName", "Bad\0Name"] {
        assert!(view.rename_symbol("Old", invalid, usize::MAX).is_err());
    }
    let unchanged = view.rename_symbol("Old", "Old", source.len()).unwrap();
    assert!(!unchanged.changed);
    assert_eq!(unchanged.source, source);
    assert!(view.rename_symbol("Old", "Old", source.len() - 1).is_err());
    let changed = view.rename_symbol("Old", "Longer", usize::MAX).unwrap();
    assert!(
        view.rename_symbol("Old", "Longer", changed.source.len() - 1)
            .is_err()
    );
    let long = format!("# {}\n{source}", "retained ".repeat(10_000));
    assert!(rename(&long, "Old", "New").starts_with("# retained "));
}

#[test]
fn nickname_only_rename_preserves_unchanged_owned_tokens_including_atom_spelling() {
    let source = r#"(kicad_symbol_lib (symbol "Lib:Old" (symbol Old_1_1)))"#;
    assert_eq!(
        rename(source, "Lib:Old", "Other:Old"),
        r#"(kicad_symbol_lib (symbol "Other:Old" (symbol Old_1_1)))"#
    );
}

#[test]
fn slash_equivalent_owned_identifiers_cannot_collapse_into_duplicate_outputs() {
    let source = r#"(kicad_symbol_lib (symbol "A/B" (symbol "A/B_1_1") (symbol "A{slash}B_1_1")))"#;
    assert!(
        SymbolLibraryView::parse(source)
            .unwrap()
            .rename_symbol("A/B", "New", usize::MAX)
            .is_err()
    );
}

#[test]
fn destination_collision_uses_pinned_library_item_identity_across_qualifiers() {
    for source in [
        r#"(kicad_symbol_lib (symbol "Old") (symbol "Lib:New"))"#,
        r#"(kicad_symbol_lib (symbol "Old") (symbol "Lib:N{slash}ew"))"#,
    ] {
        let name = if source.contains("{slash}") {
            "Other:N/ew"
        } else {
            "Other:New"
        };
        assert!(
            SymbolLibraryView::parse(source)
                .unwrap()
                .rename_symbol("Old", name, usize::MAX)
                .is_err()
        );
    }
}
