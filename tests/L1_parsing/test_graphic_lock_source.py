"""Pinned parsePCB_SHAPE lock grammar, order and original-source preservation."""

import copy

import pytest
from kicad_monkey import KiCadFootprint
from kicad_monkey.kicad_graphic_source import graphic_source_options


def _graphic(header="", declarations=""):
    return KiCadFootprint.from_string(f'''(footprint "Lock" (layer "F.Cu")
      (fp_circle {header} (center 0 0) (end 1 0) {declarations}
        (stroke (width .12) (type solid)) (fill none) (layer "F.SilkS")))''').fp_circles[0]


@pytest.mark.parametrize("header,declarations,expected", [
    ("", "", False), ("locked", "", True), ("", "(locked)", True),
    ("", "(locked yes)", True), ("", "(locked true)", True),
    ("", "(locked no)", False), ("", "(locked false)", False),
    ("locked", "(locked no)", False),
    ("", "(locked true) (locked false)", False),
    ("", "(locked false) (locked yes)", True),
])
def test_actual_source_lock_declarations_follow_authored_order(header, declarations, expected):
    graphic = _graphic(header, declarations)
    before = copy.deepcopy(graphic.__dict__)
    assert graphic_source_options(graphic).locked is expected
    assert graphic.__dict__ == before


@pytest.mark.parametrize("declarations", [
    "(locked invalid)", "(locked yes extra)", "(locked 1)", "(locked 0)",
    '(locked "yes")', "(locked (yes))", "(locked yes (extra))",
    "(locked invalid) (locked no)", "(locked yes) (locked invalid)",
    "locked",
])
@pytest.mark.parametrize("header", ["", "locked"])
def test_malformed_lock_is_fatal_even_when_a_prior_or_later_flag_is_valid(header, declarations):
    graphic = _graphic(header, declarations)
    before = copy.deepcopy(graphic.__dict__)
    with pytest.raises(ValueError, match="graphic.*locked"):
        graphic_source_options(graphic)
    assert graphic.__dict__ == before
