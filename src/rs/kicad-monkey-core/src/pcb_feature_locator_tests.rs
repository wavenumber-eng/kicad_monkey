use super::*;
use crate::{PcbLimits, PcbSelection};

const BOARD: &str = r#"(kicad_pcb (version 20260306)
  (footprint "Demo:Part" (layer "B.Cu") (at 10 20 90) (uuid fp1)
    (property "Reference" "J1") (property "Value" "Part")
    (pad "1" smd rect (at 1 0) (size 2 1) (layers "B.Cu") (uuid pad1))
    (fp_line (start 0 0) (end 2 0) (layer "Edge.Cuts") (uuid edge1))
    (fp_arc (start 1 0) (mid 0 1) (end -1 0) (layer "Edge.Cuts") (uuid arc1))
    (fp_line (start 0 0) (end 0 1) (layer "F.SilkS") (uuid silk1)))
  (footprint "Demo:Other" (layer "F.Cu") (uuid fp2) (property "Reference" "J2")
    (fp_line (start 0 0) (end 0 2) (layer "Edge.Cuts") (uuid other))))"#;

fn footprint(reference: &str) -> PcbFootprintFeatureSelector {
    PcbFootprintFeatureSelector::Footprint {
        reference: reference.into(),
    }
}
fn graphic(reference: &str, geometry_id: &str) -> PcbFootprintFeatureSelector {
    PcbFootprintFeatureSelector::ProfileGraphic {
        reference: reference.into(),
        geometry_id: geometry_id.into(),
    }
}
fn select(source: &str, selectors: &[PcbFootprintFeatureSelector]) -> PcbLocatedFeatures {
    PcbView::parse(source, PcbLimits::default())
        .unwrap()
        .locate_footprint_features(selectors)
        .unwrap()
}

#[test]
fn exact_references_retain_native_pad_owner_and_local_curve_records() {
    let before = BOARD.to_owned();
    let result = select(
        BOARD,
        &[
            footprint("J1"),
            graphic("J1", "edge1"),
            graphic("J1", "arc1"),
        ],
    );
    assert!(result.complete(), "{:?}", result.diagnostics());
    let owner = &result.footprints()[&0];
    assert_eq!(owner.effective_reference, "J1");
    assert_eq!(owner.footprint.uuid.as_deref(), Some("fp1"));
    assert_eq!(owner.transform.layer, "B.Cu");
    assert_eq!(owner.transform.angle, 90.0);
    let pads = owner.pads.as_ref().unwrap();
    assert_eq!(pads.len(), 1);
    assert_eq!(pads[0].at_x, 1.0);
    assert_eq!(pads[0].uuid.as_deref(), Some("pad1"));
    assert_eq!(
        result.matches()[2].graphic.as_ref().unwrap().kind,
        crate::PcbGraphicKind::Arc
    );
    assert!(result.matches_source(BOARD));
    assert!(!result.matches_source(&BOARD.replace("10 20", "11 20")));
    assert_eq!(BOARD, before);
}

#[test]
fn missing_wrong_owner_wrong_layer_and_blank_selectors_are_independent_scopes() {
    let result = select(
        BOARD,
        &[
            graphic("J1", "edge1"),
            graphic("J1", "other"),
            graphic("J1", "silk1"),
            graphic("j1", "edge1"),
            graphic("J1", ""),
            footprint(" "),
        ],
    );
    assert_eq!(result.matches().len(), 1);
    assert_eq!(result.diagnostics().len(), 5);
    assert!(result.footprints()[&0].pads.is_none());
    assert_eq!(
        result.diagnostics()[0].kind,
        PcbFeatureDiagnosticKind::GeometryMissing
    );
    assert_eq!(
        result.diagnostics()[1].kind,
        PcbFeatureDiagnosticKind::GeometryMissing
    );
    assert_eq!(
        result.diagnostics()[2].kind,
        PcbFeatureDiagnosticKind::FootprintMissing
    );
    assert_eq!(
        result.diagnostics()[3].kind,
        PcbFeatureDiagnosticKind::InvalidSelector
    );
    assert!(!result.complete());
}

#[test]
fn duplicate_footprint_or_member_identity_never_chooses_by_array_order() {
    let source = BOARD.replace("\"J2\"", "\"J1\"");
    let result = select(&source, &[footprint("J1")]);
    assert!(result.matches().is_empty());
    assert_eq!(
        result.diagnostics()[0].kind,
        PcbFeatureDiagnosticKind::FootprintAmbiguous
    );
    let source = BOARD.replace("(uuid arc1)", "(uuid edge1)");
    let result = select(&source, &[graphic("J1", "edge1"), graphic("J2", "other")]);
    assert_eq!(result.matches().len(), 1);
    assert_eq!(result.matches()[0].footprint_index, 1);
    assert_eq!(
        result.diagnostics()[0].kind,
        PcbFeatureDiagnosticKind::GeometryAmbiguous
    );
}

#[test]
fn missing_source_geometry_token_cannot_be_replaced_by_an_ordinal_guess() {
    let source = BOARD.replace("(uuid edge1)", "");
    let result = select(&source, &[graphic("J1", "edge1"), footprint("J1")]);
    assert_eq!(result.matches().len(), 1);
    assert!(result.matches()[0].graphic.is_none());
    assert_eq!(
        result.diagnostics()[0].kind,
        PcbFeatureDiagnosticKind::GeometryMissing
    );
}

#[test]
fn acquired_families_and_selector_count_are_required_before_reading() {
    let view = PcbView::parse_selected(
        BOARD,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::Footprints),
    )
    .unwrap();
    assert!(view.locate_footprint_features(&[footprint("J1")]).is_err());
    let view = PcbView::parse(BOARD, PcbLimits::default()).unwrap();
    assert!(
        view.locate_footprint_features(&vec![footprint("J1"); 4097])
            .is_err()
    );
}

#[test]
fn selected_family_locator_requires_legacy_text_history_and_resolves_exact_effective_reference() {
    let source = BOARD.replace(
        "(property \"Reference\" \"J1\")",
        "(property \"Reference\" \"J1\") (fp_text reference \"J9\" (at 0 0) (layer \"F.SilkS\"))",
    );
    let base = PcbSelection::only(PcbFamily::Footprints)
        .with(PcbFamily::FootprintProperties)
        .with(PcbFamily::FootprintTransforms)
        .with(PcbFamily::Pads);
    let missing = PcbView::parse_selected(&source, PcbLimits::default(), base).unwrap();
    assert!(
        missing
            .locate_footprint_features(&[footprint("J9")])
            .is_err()
    );
    let selected = PcbView::parse_selected(
        &source,
        PcbLimits::default(),
        base.with(PcbFamily::FootprintTexts),
    )
    .unwrap();
    let result = selected
        .locate_footprint_features(&[footprint("J9")])
        .unwrap();
    assert!(result.complete(), "{:?}", result.diagnostics());
    assert_eq!(result.footprints()[&0].effective_reference, "J9");
    assert_eq!(result.footprints()[&0].pads.as_ref().unwrap().len(), 1);
}

#[test]
fn repeated_selectors_share_geometry_and_keep_one_physical_pad_inventory() {
    let result = select(
        BOARD,
        &[
            footprint("J1"),
            footprint("J1"),
            graphic("J1", "edge1"),
            graphic("J1", "edge1"),
        ],
    );
    assert!(result.complete());
    assert_eq!(result.matches().len(), 4);
    assert_eq!(result.footprints().len(), 1);
    assert_eq!(result.footprints()[&0].pads.as_ref().unwrap().len(), 1);
    assert!(Arc::ptr_eq(
        result.matches()[2].graphic.as_ref().unwrap(),
        result.matches()[3].graphic.as_ref().unwrap()
    ));
}
