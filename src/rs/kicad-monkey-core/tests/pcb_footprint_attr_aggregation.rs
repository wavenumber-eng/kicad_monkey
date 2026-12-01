use kicad_monkey_core::{PcbLimits, PcbView};

fn board_source(attributes: &str) -> String {
    format!(
        "(kicad_pcb (version 20241229) (generator pcbnew) \
         (footprint \"Test\" (layer \"F.Cu\") (at 0 0) {attributes}))"
    )
}

#[test]
fn repeated_attribute_declarations_accumulate_in_source_order() {
    for (body, expected) in [
        ("", vec![]),
        ("(attr)", vec![]),
        ("(attr smd) (attr dnp)", vec!["smd", "dnp"]),
        ("(attr dnp) (attr smd)", vec!["dnp", "smd"]),
        ("(attr smd dnp) (attr)", vec!["smd", "dnp"]),
        ("(attr) (attr smd dnp)", vec!["smd", "dnp"]),
        (
            "(attr exclude_from_bom) (attr exclude_from_pos_files)",
            vec!["exclude_from_bom", "exclude_from_pos_files"],
        ),
        (
            "(attr exclude_from_pos_files) (attr exclude_from_bom)",
            vec!["exclude_from_pos_files", "exclude_from_bom"],
        ),
        ("(attr dnp dnp) (attr dnp)", vec!["dnp", "dnp", "dnp"]),
    ] {
        let source = board_source(body);
        let before = source.clone();
        let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
        let footprint = view.footprints().next().unwrap().unwrap();
        assert_eq!(footprint.attributes, expected, "{body}");
        assert_eq!(source, before);
    }
}

#[test]
fn single_stanza_and_opaque_token_acquisition_remain_unchanged() {
    // This preserves current acquisition, not a new strict grammar claim.
    let source = board_source("(attr smd dnp dnp opaque DNP \" quoted \" 17 (nested dnp))");
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    assert_eq!(
        view.footprints().next().unwrap().unwrap().attributes,
        ["smd", "dnp", "dnp", "opaque", "DNP", " quoted ", "17"]
    );
}

#[test]
fn repeated_attributes_cannot_bypass_existing_footprint_budget() {
    let source = board_source("(attr smd) (attr dnp) (attr exclude_from_bom)");
    let view = PcbView::parse(
        &source,
        PcbLimits {
            max_footprint_attributes: 2,
            ..PcbLimits::default()
        },
    )
    .unwrap();
    let error = view.footprints().next().unwrap().unwrap_err();
    assert_eq!(
        error.position.unwrap().offset,
        source.find("(attr exclude_from_bom)").unwrap()
    );
    let admitted = board_source("(attr smd) (attr dnp)");
    let view = PcbView::parse(
        &admitted,
        PcbLimits {
            max_footprint_attributes: 2,
            ..PcbLimits::default()
        },
    )
    .unwrap();
    assert_eq!(
        view.footprints().next().unwrap().unwrap().attributes,
        ["smd", "dnp"]
    );
}
