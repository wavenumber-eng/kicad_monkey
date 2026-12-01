"""Source-model thickness presence survives typed stackup regeneration."""

from __future__ import annotations

import pytest
from kicad_monkey.kicad_base import find_element
from kicad_monkey.kicad_pcb import KiCadPcb, StackupLayer
from kicad_monkey.kicad_sexpr import parse_sexp


@pytest.mark.parametrize(
    ("declaration", "present", "thickness", "locked"),
    [
        ("", False, 0.0, False),
        ("(thickness 0)", True, 0.0, False),
        ("(thickness 0 locked)", True, 0.0, True),
        ("(thickness 0.035)", True, 0.035, False),
    ],
)
def test_typed_stackup_regeneration_preserves_thickness_presence(
    declaration: str, present: bool, thickness: float, locked: bool
) -> None:
    board = KiCadPcb.from_sexp(
        parse_sexp(
            f'(kicad_pcb (setup (stackup (layer "F.Cu" (type "copper") {declaration}))))'
        )
    )
    assert board.stackup is not None
    layer = board.stackup.layers[0]
    assert layer.has_thickness is present
    assert layer.thickness == thickness
    assert layer.thickness_locked is locked
    # Raw setup writeback alone would hide a defect in the typed source writer.
    regenerated = layer.to_sexp()
    assert (find_element(regenerated, "thickness") is not None) is present
    readback = StackupLayer.from_sexp(regenerated)
    assert readback.has_thickness is present
    assert readback.thickness == thickness
    assert readback.thickness_locked is locked


@pytest.mark.parametrize("value", ["", "locked", "NaN", "inf", "1e999"])
def test_malformed_thickness_does_not_become_zero(value: str) -> None:
    with pytest.raises(ValueError):
        StackupLayer.from_sexp(parse_sexp(f'(layer "F.Mask" (type "soldermask") (thickness {value}))'))


def test_positive_thickness_from_existing_constructor_still_writes() -> None:
    layer = StackupLayer("F.Cu", "copper", 0.035)
    assert find_element(layer.to_sexp(), "thickness") == ["thickness", 0.035]


@pytest.mark.parametrize("thickness", [-0.01, float("nan"), float("inf"), float("-inf")])
@pytest.mark.parametrize("parsed", [False, True])
def test_invalid_mutated_thickness_cannot_be_written(thickness: float, parsed: bool) -> None:
    layer = (
        StackupLayer.from_sexp(parse_sexp('(layer "F.Mask" (type "soldermask") (thickness 0.01))'))
        if parsed
        else StackupLayer("F.Mask", "soldermask")
    )
    layer.thickness = thickness
    with pytest.raises(ValueError, match="finite and nonnegative"):
        layer.to_sexp()
