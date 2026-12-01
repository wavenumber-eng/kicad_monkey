//! Authored footprint pad groups (net ties and jumpers) round-trip through
//! the writer and the reader: authored -> text -> decode.

use kicad_monkey_core::{AuthoredStandaloneFootprint, ErrorKind, PcbAuthoringLimits};

fn names(groups: &[kicad_monkey_core::PcbPadNameGroup]) -> Vec<Vec<String>> {
    groups.iter().map(|group| group.pad_names.clone()).collect()
}

fn groups(values: &[&[&str]]) -> Vec<Vec<String>> {
    values
        .iter()
        .map(|group| group.iter().map(|name| (*name).to_owned()).collect())
        .collect()
}

#[test]
fn net_tie_and_jumper_pad_groups_round_trip() {
    let mut source = AuthoredStandaloneFootprint::new("PadGroups", "F.Cu");
    source.footprint.net_tie_pad_groups = groups(&[&["1", "2"], &["A 1", "B\"2", "3"]]);
    source.footprint.duplicate_pad_numbers_are_jumpers = true;
    source.footprint.jumper_pad_groups = groups(&[&["4", "5"], &["6"], &["x y", "z\"w"]]);
    let text = source
        .canonical_text(PcbAuthoringLimits::default())
        .expect("pad groups write");
    assert!(text.contains("(net_tie_pad_groups \"1, 2\""), "{text}");
    assert!(
        text.contains("(duplicate_pad_numbers_are_jumpers yes)"),
        "{text}"
    );
    let net_tie = text.find("(net_tie_pad_groups").unwrap();
    let duplicate = text.find("(duplicate_pad_numbers_are_jumpers").unwrap();
    let jumper = text.find("(jumper_pad_groups").unwrap();
    assert!(net_tie < duplicate && duplicate < jumper, "{text}");
    let document = source
        .to_document(PcbAuthoringLimits::default())
        .expect("pad groups document");
    let metadata = document.view().unwrap().metadata().unwrap();
    assert_eq!(
        names(&metadata.net_tie_pad_groups),
        source.footprint.net_tie_pad_groups
    );
    assert_eq!(metadata.duplicate_pad_numbers_are_jumpers, Some(true));
    assert_eq!(
        names(&metadata.jumper_pad_groups),
        source.footprint.jumper_pad_groups
    );

    let plain = AuthoredStandaloneFootprint::new("NoGroups", "F.Cu")
        .canonical_text(PcbAuthoringLimits::default())
        .unwrap();
    for head in [
        "net_tie_pad_groups",
        "duplicate_pad_numbers_are_jumpers",
        "jumper_pad_groups",
    ] {
        assert!(!plain.contains(head), "{head}");
    }
}

#[test]
fn pad_groups_that_would_not_read_back_are_rejected() {
    for (net_tie, jumper) in [
        (groups(&[&[]]), vec![]),
        (vec![], groups(&[&[]])),
        (groups(&[&["1", ""]]), vec![]),
        (vec![], groups(&[&[""]])),
        (groups(&[&["1,2", "3"]]), vec![]),
        (groups(&[&[" 1", "2"]]), vec![]),
        (groups(&[&["1", "2 "]]), vec![]),
    ] {
        let mut source = AuthoredStandaloneFootprint::new("BadGroups", "F.Cu");
        source.footprint.net_tie_pad_groups = net_tie.clone();
        source.footprint.jumper_pad_groups = jumper.clone();
        let error = source
            .canonical_text(PcbAuthoringLimits::default())
            .expect_err("unreadable pad group");
        assert_eq!(
            error.kind,
            ErrorKind::InvalidBuildValue,
            "{net_tie:?} {jumper:?}"
        );
        assert!(error.message.contains("pad group"), "{}", error.message);
    }
}
