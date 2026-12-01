"""Authored grid-origin presence, exact grammar and KiCad declaration order."""

import copy

import pytest
from kicad_monkey import KiCadPcb


@pytest.mark.parametrize("setup,expected", [
    (None, None), ("", None), ("(grid_origin 0 0)", (0.0, 0.0)),
    ("(grid_origin .0000001 -2)", (.0000001, -2.0)),
    ("(grid_origin -3.5 4.25)", (-3.5, 4.25)),
    ("(grid_origin 1 2) (grid_origin 0 0)", (0.0, 0.0)),
    ("(grid_origin 0 0) (grid_origin 1 2)", (1.0, 2.0)),
])
def test_source_grid_origin_preserves_absence_zero_and_last_declaration(setup, expected):
    source = KiCadPcb.from_string(f'(kicad_pcb {"" if setup is None else f"(setup {setup})"})')
    before = copy.deepcopy(source.__dict__)
    assert source.grid_origin_mm == expected
    assert source.__dict__ == before


@pytest.mark.parametrize("declaration", [
    "(grid_origin)", "(grid_origin 1)", "(grid_origin 1 2 3)",
    "(grid_origin yes 2)", '(grid_origin "1" 2)', "(grid_origin (x 1) 2)",
    "(grid_origin NaN 2)", "(grid_origin inf 2)", "(grid_origin 1e999 2)",
])
@pytest.mark.parametrize("position", ["alone", "before-valid", "after-valid"])
def test_malformed_grid_declaration_never_becomes_zero_or_gets_hidden(declaration, position):
    declarations = {"alone": declaration, "before-valid": f"{declaration} (grid_origin 0 0)",
                    "after-valid": f"(grid_origin 0 0) {declaration}"}[position]
    source = KiCadPcb.from_string(f"(kicad_pcb (setup {declarations}))")
    before = copy.deepcopy(source.__dict__)
    with pytest.raises(ValueError, match="grid_origin.*numeric"):
        _ = source.grid_origin_mm
    assert source.__dict__ == before


@pytest.mark.parametrize("value", [False, 10**400])
def test_constructed_source_boolean_or_overflowing_coordinates_are_not_number_coercions(value):
    source = KiCadPcb()
    source.setup_sexp = ["setup", ["grid_origin", value, 0]]
    with pytest.raises(ValueError, match="numeric"):
        _ = source.grid_origin_mm
