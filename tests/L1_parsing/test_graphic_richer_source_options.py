"""Actual richer declarations remain source facts rather than DTO-default guesses."""

import copy

import pytest
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_graphic_source import graphic_source_options


@pytest.mark.parametrize("field,attribute", [("(net 0)", "has_net"), ("(at 1 2)", "has_at"),
                                          ("(border no)", "has_border"), ('(text "")', "has_text")])
def test_richer_presence_is_exact_even_for_explicit_empty_or_false(field, attribute):
    pcb = KiCadPcb.from_string(f'''(kicad_pcb (version 20241229)
      (gr_rect (start 1 1) (end 2 2) (stroke (width .1) (type solid))
        (fill none) (layer "F.SilkS") {field}))''')
    before = copy.deepcopy(pcb.__dict__)
    assert getattr(graphic_source_options(pcb.gr_rects[0]), attribute) is True
    assert pcb.__dict__ == before


def test_unknown_direct_and_stroke_leaves_preserve_order_and_multiplicity():
    pcb = KiCadPcb.from_string('''(kicad_pcb (version 20241229)
      (gr_rect (start 1 1) (end 2 2) (future 0)
        (stroke (width .1) (type solid) (future_color 0))
        (future 1) (fill none) (layer "F.SilkS")))''')
    before = copy.deepcopy(pcb.__dict__)
    assert graphic_source_options(pcb.gr_rects[0]).extra_declarations == (
        "future", "stroke.future_color", "future")
    assert pcb.__dict__ == before


@pytest.mark.parametrize("kind", ["segment", "arc"])
@pytest.mark.parametrize("flags,expected", [("locked", True), ("(locked)", True),
                                          ("locked (locked no)", False),
                                          ("(locked no) locked", True)])
def test_route_lock_can_be_authored_after_geometry_and_obeys_order(kind, flags, expected):
    mid = "(mid .5 1)" if kind == "arc" else ""
    pcb = KiCadPcb.from_string(f'''(kicad_pcb (version 20241229)
      ({kind} (start 0 0) {mid} (end 1 0) {flags} (width .1) (layer "F.Cu")))''')
    before = copy.deepcopy(pcb.__dict__)
    item = (pcb.arcs if kind == "arc" else pcb.segments)[0]
    assert graphic_source_options(item).locked is expected
    if kind == "segment":
        assert item.locked is expected
    assert pcb.__dict__ == before


@pytest.mark.parametrize("kind", ["segment", "arc"])
@pytest.mark.parametrize("flags", ['(locked invalid)', '(locked "yes")',
                                  '(locked yes extra)', 'locked locked', 'locked'])
def test_route_acquisition_refuses_malformed_lock_even_after_valid_true(kind, flags):
    mid = "(mid .5 1)" if kind == "arc" else ""
    # A trailing bare flag is invalid; consecutive flags cannot consume a child form.
    with pytest.raises(ValueError, match="locked"):
        KiCadPcb.from_string(f'''(kicad_pcb (version 20241229)
          ({kind} (locked yes) (start 0 0) {mid} (end 1 0)
            (width .1) (layer "F.Cu") {flags}))''')


@pytest.mark.parametrize("uuid", [None, "00000000-0000-4000-8000-000000000001"])
@pytest.mark.parametrize("locked", [False, True])
def test_constructed_segment_lock_emits_valid_boolean_without_uuid_dependency(uuid, locked):
    from kicad_monkey.kicad_pcb_routing import Segment

    segment = Segment(0, 0, 1, 0, .1, "F.Cu", uuid=uuid, locked=locked)
    before = copy.deepcopy(segment.__dict__)
    encoded = segment.to_sexp()
    assert (["locked", "yes"] in encoded) is locked
    reread = Segment.from_sexp(encoded)
    assert reread.locked is locked
    assert reread.uuid == (uuid or "")
    assert any(isinstance(row, list) and row[0] == "uuid" for row in encoded) is (uuid is not None)
    assert (reread.start_x, reread.end_x, reread.width, reread.layer) == (0, 1, .1, "F.Cu")
    assert segment.__dict__ == before


@pytest.mark.parametrize("kind", ["segment", "arc"])
@pytest.mark.parametrize("field", ["(fill none)", "(stroke (width .1))", "(effects)", "(render_cache)", "(hide no)"])
def test_route_does_not_reuse_shape_field_whitelist(kind, field):
    mid = "(mid .5 1)" if kind == "arc" else ""
    pcb = KiCadPcb.from_string(f'''(kicad_pcb (version 20241229)
      ({kind} (start 0 0) {mid} (end 1 0) (width .1) (layer "F.Cu") {field}))''')
    item = (pcb.arcs if kind == "arc" else pcb.segments)[0]
    assert graphic_source_options(item).extra_declarations == (field.split()[0].strip("()"),)
