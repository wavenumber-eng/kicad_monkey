//! Tests for KiCad 11 (`20260624`) typed `(constraint ...)` records on boards and footprints.

use kicad_monkey_core::{
    FootprintLimits, FootprintView, PcbConstraintMember, PcbFamily, PcbLimits, PcbSelection,
    PcbView,
};

const SAMPLE_PCB: &str = r#"(kicad_pcb
  (version 20260624)
  (generator "pcbnew")
  (generator_version "11.0")
  (general (thickness 1.6))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
  )
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (footprint "Test:FP1"
    (layer "F.Cu")
    (at 10 20 0)
    (uuid "11111111-1111-1111-1111-111111111111")
    (property "Reference" "U1" (at 0 0 0) (layer "F.SilkS"))
    (property "Value" "VAL" (at 0 0 0) (layer "F.Fab"))
    (constraint
      (type fixed_length)
      (uuid "22222222-2222-2222-2222-222222222222")
      (members
        (member "33333333-3333-3333-3333-333333333333" whole)
      )
      (value 5.25)
      (custom_property "owner" "mech")
    )
  )
  (constraint
    (type coincident)
    (uuid "44444444-4444-4444-4444-444444444444")
    (members
      (member "55555555-5555-5555-5555-555555555555" start)
      (member "66666666-6666-6666-6666-666666666666" vertex 2)
    )
  )
  (constraint
    (type angular_dimension)
    (uuid "77777777-7777-7777-7777-777777777777")
    (members
      (member "88888888-8888-8888-8888-888888888888" whole)
      (member "99999999-9999-9999-9999-999999999999" whole)
    )
    (value 45.0)
    (driving no)
    (custom_property "note" "ref-only")
  )
)"#;

const SAMPLE_FOOTPRINT: &str = r#"(footprint "Test:Constrained"
  (version 20260624)
  (generator "pcbnew")
  (generator_version "11.0")
  (layer "F.Cu")
  (property "Reference" "REF**" (at 0 0 0) (layer "F.SilkS"))
  (property "Value" "Test:Constrained" (at 0 0 0) (layer "F.Fab"))
  (constraint
    (type symmetric)
    (uuid "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa")
    (members
      (member "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb" center)
      (member "cccccccc-cccc-cccc-cccc-cccccccccccc" vertex 0)
    )
    (driving no)
  )
)"#;

#[test]
fn board_constraints_parse() {
    let view = PcbView::parse(SAMPLE_PCB, PcbLimits::default()).expect("parse pcb");
    assert_eq!(view.counts().constraints, 2);

    let board_constraints: Vec<_> = view
        .constraints()
        .collect::<Result<Vec<_>, _>>()
        .expect("decode board constraints");
    assert_eq!(board_constraints.len(), 2);
    assert_eq!(board_constraints[0].constraint_type, "coincident");
    assert_eq!(
        board_constraints[0].uuid.as_deref(),
        Some("44444444-4444-4444-4444-444444444444")
    );
    assert_eq!(board_constraints[0].value, None);
    assert!(board_constraints[0].driving);
    assert_eq!(
        board_constraints[0].members,
        vec![
            PcbConstraintMember {
                item_uuid: "55555555-5555-5555-5555-555555555555".to_owned(),
                anchor: "start".to_owned(),
                index: None,
            },
            PcbConstraintMember {
                item_uuid: "66666666-6666-6666-6666-666666666666".to_owned(),
                anchor: "vertex".to_owned(),
                index: Some(2),
            },
        ]
    );

    assert_eq!(board_constraints[1].constraint_type, "angular_dimension");
    assert_eq!(board_constraints[1].value, Some(45.0));
    assert!(!board_constraints[1].driving);
    assert_eq!(
        board_constraints[1]
            .custom_properties
            .get("note")
            .map(String::as_str),
        Some("ref-only")
    );
}

#[test]
fn footprint_constraints_parse_and_selection_gates() {
    let view = PcbView::parse(SAMPLE_PCB, PcbLimits::default()).expect("parse pcb");
    assert_eq!(view.counts().footprint_constraints, 1);
    let fp_constraints: Vec<_> = view
        .footprint_constraints()
        .collect::<Result<Vec<_>, _>>()
        .expect("decode footprint constraints");
    assert_eq!(fp_constraints.len(), 1);
    assert_eq!(fp_constraints[0].footprint_index, 0);
    assert_eq!(fp_constraints[0].constraint.constraint_type, "fixed_length");
    assert_eq!(fp_constraints[0].constraint.value, Some(5.25));
    assert!(fp_constraints[0].constraint.driving);
    assert_eq!(
        fp_constraints[0]
            .constraint
            .custom_properties
            .get("owner")
            .map(String::as_str),
        Some("mech")
    );

    let only_board = PcbView::parse_selected(
        SAMPLE_PCB,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::Constraints),
    )
    .expect("parse board constraints only");
    assert_eq!(only_board.counts().constraints, 2);
    assert_eq!(only_board.counts().footprint_constraints, 0);
    assert_eq!(only_board.footprint_constraints().count(), 0);

    let only_fp = PcbView::parse_selected(
        SAMPLE_PCB,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::FootprintConstraints),
    )
    .expect("parse footprint constraints only");
    assert_eq!(only_fp.counts().constraints, 0);
    assert_eq!(only_fp.counts().footprint_constraints, 1);
    assert_eq!(only_fp.constraints().count(), 0);
    assert_eq!(only_fp.footprint_constraints().count(), 1);
}

#[test]
fn standalone_footprint_constraints_parse() {
    let view =
        FootprintView::parse(SAMPLE_FOOTPRINT, FootprintLimits::default()).expect("parse fp");
    assert_eq!(view.constraint_count(), 1);
    let constraints: Vec<_> = view
        .constraints()
        .collect::<Result<Vec<_>, _>>()
        .expect("decode standalone footprint constraints");
    assert_eq!(constraints.len(), 1);
    assert_eq!(constraints[0].constraint_type, "symmetric");
    assert!(!constraints[0].driving);
    assert_eq!(constraints[0].members.len(), 2);
    assert_eq!(constraints[0].members[0].anchor, "center");
    assert_eq!(constraints[0].members[1].anchor, "vertex");
    assert_eq!(constraints[0].members[1].index, Some(0));
}
