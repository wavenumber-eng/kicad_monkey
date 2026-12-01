"""Custom-pad acquisition never silently turns unsupported records into chords."""

import pytest

from kicad_monkey.kicad_pad import PadCustomPrimitive
from kicad_monkey.kicad_sexpr import parse_sexp


@pytest.mark.parametrize("record,kind", [
    ("(arc (start 1 0) (mid 2 1) (end 1 2))", "arc"),
    ("(unknown 1 2)", "unknown"),
    ("(xy 1)", "xy"),
])
def test_unmapped_point_facts_are_public_and_preserved(record, kind):
    source = parse_sexp(f"(gr_poly (pts (xy 0 0) {record} (xy 0 1)) (width 0) (fill yes))")
    primitive = PadCustomPrimitive.from_sexp(source)
    assert primitive.points == [(0.0, 0.0), (0.0, 1.0)]
    assert primitive.unsupported_point_kinds == (kind,)
    assert primitive.to_sexp() == source
