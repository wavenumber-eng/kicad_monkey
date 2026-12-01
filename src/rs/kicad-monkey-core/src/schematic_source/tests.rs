use super::{SchematicPinShape, parse_iu};

const COORDINATE_CASES: &[(&str, &str, Option<&str>)] = &[
    ("zero", "0", Some("0")),
    ("positive_half_to_even_zero", "0.00005", Some("0")),
    ("positive_half_to_even_two", "0.00015", Some("2")),
    ("negative_half_to_even_two", "-0.00015", Some("-2")),
    ("fraction_rounds_up", "1.23456", Some("12346")),
    ("exponent_half_to_even", "1.5e-4", Some("2")),
    (
        "positive_upper_bound",
        "922337203685477.5807",
        Some("9223372036854775807"),
    ),
    (
        "positive_rounds_to_upper_bound",
        "922337203685477.58074",
        Some("9223372036854775807"),
    ),
    ("positive_just_over_bound", "922337203685477.58075", None),
    (
        "negative_lower_bound",
        "-922337203685477.5808",
        Some("-9223372036854775808"),
    ),
    (
        "negative_half_rounds_to_lower_bound",
        "-922337203685477.58085",
        Some("-9223372036854775808"),
    ),
    ("negative_just_over_bound", "-922337203685477.5809", None),
    ("large_positive_exponent", "1e1000", None),
    ("large_negative_exponent", "1e-1000", Some("0")),
    ("malformed", "1.2.3", None),
    ("missing_exponent", "1e", None),
    ("non_finite_nan", "nan", None),
    ("non_finite_positive", "inf", None),
    ("non_finite_negative", "-inf", None),
];

#[test]
fn exact_decimal_coordinates_match_shared_ties_even_and_range_vectors() {
    for (name, millimetres, expected_iu) in COORDINATE_CASES {
        let actual = parse_iu(millimetres, "vector");
        match expected_iu {
            Some(expected) => assert_eq!(actual.expect(name).to_string(), *expected, "{name}"),
            None => assert!(actual.is_err(), "{name} unexpectedly decoded"),
        }
    }
}

#[test]
fn sheet_pin_shapes_cover_the_complete_python_label_shape_vocabulary() {
    let cases = [
        ("input", SchematicPinShape::Input),
        ("output", SchematicPinShape::Output),
        ("bidirectional", SchematicPinShape::Bidirectional),
        ("tri_state", SchematicPinShape::TriState),
        ("passive", SchematicPinShape::Passive),
        ("dot", SchematicPinShape::Dot),
        ("round", SchematicPinShape::Round),
        ("diamond", SchematicPinShape::Diamond),
        ("rectangle", SchematicPinShape::Rectangle),
    ];
    for (source, expected) in cases {
        assert_eq!(SchematicPinShape::from_source(Some(source)), expected);
        assert_eq!(expected.as_str(), source);
    }
    assert_eq!(
        SchematicPinShape::from_source(None),
        SchematicPinShape::Input
    );
    assert_eq!(
        SchematicPinShape::from_source(Some("bogus")),
        SchematicPinShape::Input
    );
}
