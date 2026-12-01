use kicad_monkey_core::footprint::{rename_source_footprint_name, source_footprint_name};
use kicad_monkey_core::{FootprintLimits, FootprintView};

#[test]
fn modern_and_legacy_root_rename_preserves_every_unrelated_byte() {
    for head in ["footprint", "module"] {
        let source = format!(
            concat!(
                "# Old\r\n({} \"Old\"\r\n",
                " (property \"Value\" \"Old\") (fp_text value \"Old\")\r\n",
                " (model \"Old\" (offset invalid))\r\n",
                " (embedded_files (file (name \"Old\") (data |bad|)))\r\n",
                " (future \"Old\"))\r\n",
            ),
            head
        );
        let expected = format!(
            concat!(
                "# Old\r\n({} \"新\\\"{{colon}}:Name\"\r\n",
                " (property \"Value\" \"Old\") (fp_text value \"Old\")\r\n",
                " (model \"Old\" (offset invalid))\r\n",
                " (embedded_files (file (name \"Old\") (data |bad|)))\r\n",
                " (future \"Old\"))\r\n",
            ),
            head
        );
        let edit = rename_source_footprint_name(&source, "新\"{colon}:Name", usize::MAX).unwrap();
        assert!(edit.changed);
        assert_eq!(edit.source, expected);
        assert_eq!(
            source_footprint_name(&edit.source).unwrap(),
            "新\"{colon}:Name"
        );
    }
    assert!(FootprintView::parse("(module Old)", FootprintLimits::default()).is_err());
}

#[test]
fn malformed_refusal_repair_noop_and_output_limits_are_local() {
    for source in [
        "(module Old",
        "(module)",
        "(symbol Old)",
        "(module A)(module B)",
    ] {
        assert!(rename_source_footprint_name(source, "New", usize::MAX).is_err());
    }
    let source = "# prefix\n(module Old)\n";
    assert_eq!(
        rename_source_footprint_name(source, "New", usize::MAX)
            .unwrap()
            .source,
        "# prefix\n(module \"New\")\n"
    );
    let noop = rename_source_footprint_name(source, "Old", source.len()).unwrap();
    assert!(!noop.changed);
    assert_eq!(noop.source, source);
    assert!(rename_source_footprint_name(source, "Old", source.len() - 1).is_err());
    assert!(rename_source_footprint_name(source, "Longer", source.len()).is_err());
    for name in ["", "bad\0name"] {
        assert!(rename_source_footprint_name(source, name, usize::MAX).is_err());
    }
}
