"""Tests for KiCad 11 (20260624) typed geometric (constraint ...) models."""

from __future__ import annotations

from kicad_monkey import (
    Constraint,
    ConstraintMember,
    KiCadFootprint,
    KiCadPcb,
    KiCadPcbProjection,
    build_sexp,
    parse_sexp,
)


SAMPLE_PCB = """\
(kicad_pcb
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
    (future_flag yes)
  )
)
"""


SAMPLE_FOOTPRINT = """\
(footprint "Test:Constrained"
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
)
"""


def test_board_and_embedded_footprint_constraints_roundtrip() -> None:
    pcb = KiCadPcb.from_string(SAMPLE_PCB)
    assert len(pcb.constraints) == 2
    assert len(pcb.unknown_elements) == 0

    c0, c1 = pcb.constraints
    assert c0.constraint_type == "coincident"
    assert c0.uuid == "44444444-4444-4444-4444-444444444444"
    assert c0.value is None
    assert c0.driving is True
    assert c0.members == [
        ConstraintMember(item_uuid="55555555-5555-5555-5555-555555555555", anchor="start"),
        ConstraintMember(
            item_uuid="66666666-6666-6666-6666-666666666666", anchor="vertex", index=2
        ),
    ]

    assert c1.constraint_type == "angular_dimension"
    assert c1.value == 45.0
    assert c1.driving is False
    assert c1.custom_properties == {"note": "ref-only"}

    assert len(pcb.footprints) == 1
    fp = pcb.footprints[0]
    assert len(fp.constraints) == 1
    assert len(fp.unknown_elements) == 0
    fpc = fp.constraints[0]
    assert fpc.constraint_type == "fixed_length"
    assert fpc.value == 5.25
    assert fpc.driving is True
    assert fpc.custom_properties == {"owner": "mech"}
    assert fpc.members == [
        ConstraintMember(item_uuid="33333333-3333-3333-3333-333333333333", anchor="whole")
    ]

    # Round-trip preserves all fields + unknown child tokens, and omits default driving=yes.
    out_text = pcb.to_string()
    assert "(driving no)" in out_text
    assert "(driving yes)" not in out_text
    assert "(future_flag yes)" in out_text

    reloaded = KiCadPcb.from_string(out_text)
    assert reloaded.constraints == pcb.constraints
    assert reloaded.footprints[0].constraints == fp.constraints
    assert len(reloaded.unknown_elements) == 0


def test_pcb_projection_reads_constraints() -> None:
    proj = KiCadPcbProjection(source_text=SAMPLE_PCB)
    constraints = proj.constraints()
    assert len(constraints) == 2
    assert constraints[0].constraint_type == "coincident"
    assert constraints[0].members[1].index == 2
    assert constraints[1].driving is False
    assert constraints[1].value == 45.0
    assert len(proj.unknown_elements()) == 0


def test_standalone_footprint_constraints_roundtrip() -> None:
    fp = KiCadFootprint.from_string(SAMPLE_FOOTPRINT)
    assert len(fp.constraints) == 1
    assert len(fp.unknown_elements) == 0
    c = fp.constraints[0]
    assert c.constraint_type == "symmetric"
    assert c.uuid == "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa"
    assert c.driving is False
    assert c.members == [
        ConstraintMember(item_uuid="bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb", anchor="center"),
        ConstraintMember(
            item_uuid="cccccccc-cccc-cccc-cccc-cccccccccccc", anchor="vertex", index=0
        ),
    ]

    reloaded = KiCadFootprint.from_string(fp.to_string())
    assert reloaded.constraints == fp.constraints
    assert len(reloaded.unknown_elements) == 0


def test_constraint_member_vertex_without_index_roundtrips_cleanly() -> None:
    sexp = parse_sexp(
        '(constraint (type fixed_position) (members (member "id-1" vertex)))'
    )
    c = Constraint.from_sexp(sexp)
    assert c.members == [ConstraintMember(item_uuid="id-1", anchor="vertex", index=None)]
    formatted = build_sexp(c.to_sexp())
    assert '(member "id-1" vertex)' in formatted
