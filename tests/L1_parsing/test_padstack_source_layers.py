"""Public Python sparse-row acquisition and native-equivalent source lookup."""

import pytest

from kicad_monkey.kicad_pad import Pad
from kicad_monkey.kicad_padstack import resolve_pad_copper_layer
from kicad_monkey.kicad_sexpr import parse_sexp


def source_pad(stack):
    return Pad.from_sexp(parse_sexp('''(pad "1" thru_hole rect (size 2 3)
      (drill 0.8 (offset 0.2 -0.3)) (layers "*.Cu")''' + stack + ')'))


def test_sparse_rows_and_explicit_zero_roundtrip_without_copying_root_defaults():
    pad = source_pad('''(padstack (mode custom)
      (layer "In1.Cu" (shape circle) (size 0 0) (clearance 0)
        (thermal_bridge_angle 123) (zone_connect -1))
      (layer "B.Cu"))''')
    row = pad.padstack.layers[0]
    assert (row.size, row.clearance, row.thermal_bridge_angle, row.zone_connect) == ((0, 0), 0, 123, -1)
    assert pad.padstack.layers[1].size is None
    readback = Pad.from_sexp(pad.to_sexp())
    assert readback.padstack == pad.padstack
    explicit = resolve_pad_copper_layer(readback, "In1.Cu")
    assert (explicit.size, explicit.clearance, explicit.thermal_bridge_angle) == ((0, 0), 0, 45)
    assert resolve_pad_copper_layer(readback, "B.Cu").size == (0, 0)
    fallback = resolve_pad_copper_layer(readback, "In2.Cu")
    assert (fallback.size, fallback.offset, fallback.thermal_bridge_angle) == ((2, 3), (0.2, -0.3), 90)


def test_front_inner_back_missing_back_uses_inner_without_mutating_source():
    pad = source_pad('''(padstack (mode front_inner_back)
      (layer "Inner" (shape oval) (size 1 2) (offset 0.1 0.2)))''')
    before = pad.to_sexp()
    assert resolve_pad_copper_layer(pad, "F.Cu").size == (2, 3)
    assert resolve_pad_copper_layer(pad, "In3.Cu").size == (1, 2)
    assert resolve_pad_copper_layer(pad, "B.Cu").offset == (0.1, 0.2)
    assert pad.to_sexp() == before


@pytest.mark.parametrize("stack,layer,reason", [
    ('(padstack (layer "B.Cu"))', "B.Cu", "mode"),
    ('(padstack (mode custom) (layer "F.Cu"))', "B.Cu", "explicit F.Cu"),
    ('(padstack (mode custom) (layer "B.Cu") (layer "B.Cu"))', "B.Cu", "duplicate"),
    ('(padstack (mode custom) (layer "Inner"))', "B.Cu", "selector"),
    ('(padstack (mode front_inner_back) (layer "In1.Cu"))', "B.Cu", "selector"),
    ('(padstack (mode custom))', "Inner", "concrete"),
    ('(padstack (mode custom))', "In63.Cu", "selector"),
])
def test_ambiguous_or_unqualified_lookup_is_refused(stack, layer, reason):
    with pytest.raises(ValueError, match=reason):
        resolve_pad_copper_layer(source_pad(stack), layer)
