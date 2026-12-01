use kicad_monkey_core::{FootprintLimits, FootprintView, is_standalone_footprint_custom_property};

#[test]
fn exact_owned_source_values_and_scalar_presence_remain_source_local() {
    let source = r#"(footprint "Owned" (version 20240108) (layer "F.Cu")
      (property "Foo" "first") (property "Foo" "last") (property "Empty" "")
      (property "MixedCase" "UPPER") (property "mixedcase" "lower")
      (property " Description " "user") (property "Description" "standard"))"#;
    let view = FootprintView::parse(source, FootprintLimits::default()).unwrap();
    let original = source.to_owned();
    let values = view.custom_parameters().unwrap();
    assert_eq!(values.len(), 5);
    assert_eq!(values["Foo"], "last");
    assert_eq!(values["Empty"], "");
    assert_eq!(values["MixedCase"], "UPPER");
    assert_eq!(values["mixedcase"], "lower");
    assert_eq!(values[" Description "], "user");
    assert_eq!(source, original);
}

#[test]
fn source_reserved_classification_uses_exact_names_and_actual_version() {
    for name in [
        "Reference",
        "Value",
        "Description",
        "Datasheet",
        "Footprint",
        "ki_fp_filters",
    ] {
        for version in [20200101, 20240108] {
            assert!(!is_standalone_footprint_custom_property(name, version).unwrap());
        }
    }
    for name in [
        "ki_keywords",
        "ki_locked",
        "ki_description",
        "Sheetfile",
        "Sheet file",
        "Sheetname",
        "Sheet name",
    ] {
        assert!(!is_standalone_footprint_custom_property(name, 20200101).unwrap());
        assert!(is_standalone_footprint_custom_property(name, 20230620).unwrap());
    }
    assert!(is_standalone_footprint_custom_property("description", 20240108).unwrap());
    assert!(is_standalone_footprint_custom_property("ki_user", 20240108).unwrap());
    assert!(is_standalone_footprint_custom_property("Foo", 0).is_err());
}

#[test]
fn missing_version_only_bypasses_classification_when_no_properties_exist() {
    let empty = FootprintView::parse(
        "(footprint \"Owned\" (layer \"F.Cu\"))",
        FootprintLimits::default(),
    )
    .unwrap();
    assert!(empty.custom_parameters().unwrap().is_empty());
    let standard = FootprintView::parse("(footprint \"Owned\" (property \"Reference\" \"REF**\") (property \"Description\" \"standard\"))", FootprintLimits::default()).unwrap();
    assert!(standard.custom_parameters().unwrap().is_empty());
    let ambiguous = FootprintView::parse(
        "(footprint \"Owned\" (property \"Foo\" \"value\"))",
        FootprintLimits::default(),
    )
    .unwrap();
    let error = ambiguous.custom_parameters().unwrap_err();
    assert_eq!(error.phase, kicad_monkey_core::sexpr::ErrorPhase::Build);
    assert_eq!(
        error.kind,
        kicad_monkey_core::sexpr::ErrorKind::UnexpectedToken
    );
    assert!(error.position.is_none());
}
