"""Pinned integer Source geometry, independent C++ vectors, and raw immutability."""

import copy
import json
from pathlib import Path

import pytest
from kicad_monkey import KiCadFootprint, effective_pcb_arc_geometry

_VECTORS = json.loads((Path(__file__).parents[1] / "data/effective_pcb_arc_vectors.json").read_text())["cases"]


@pytest.mark.parametrize("case", _VECTORS, ids=lambda case: case["name"])
def test_effective_source_arc_matches_pinned_original_cpp_facts_exactly(case):
    points = copy.deepcopy(case["mm"])
    before = copy.deepcopy(points)
    if "error" in case:
        with pytest.raises(ValueError, match="centre is undefined"):
            effective_pcb_arc_geometry(*points)
    else:
        actual = effective_pcb_arc_geometry(*points)
        expected = case["expected"]
        assert actual[:4] == tuple(tuple(point) for point in expected[:4])
        assert actual[4:] == tuple(expected[4:])
    assert points == before


def test_actual_source_arc_keeps_authored_fractional_coordinates_unchanged():
    source = KiCadFootprint.from_string('''(footprint "Arc" (version 20241229) (layer "F.Cu")
      (fp_arc (start -3.9876543 1.1234567) (mid .1234567 3.3333333)
        (end 2.2222222 .7777777) (stroke (width .12) (type default))
        (layer "F.SilkS")))''')
    before = copy.deepcopy(source.__dict__)
    arc = source.fp_arcs[0]
    facts = effective_pcb_arc_geometry((arc.start_x, arc.start_y), (arc.mid_x, arc.mid_y), (arc.end_x, arc.end_y))
    assert facts[0] == (-3987654, 1123457)
    assert facts[3] == (-916736, 339479)
    assert source.__dict__ == before
    assert arc.start_x == -3.9876543


@pytest.mark.parametrize("value", [float("inf"), float("-inf"), float("nan")])
def test_nonfinite_authored_coordinates_refuse_instead_of_clamping(value):
    with pytest.raises(ValueError, match="must be finite"):
        effective_pcb_arc_geometry((value, 0), (0, 1), (-1, 0))


@pytest.mark.parametrize("point", [(True, 0), ("1", 0), (1,), (1, 2, 3)])
def test_non_numeric_or_wrong_shape_points_are_not_coerced(point):
    with pytest.raises(TypeError):
        effective_pcb_arc_geometry(point, (0, 1), (-1, 0))


@pytest.mark.parametrize("points", [
    [(2000, 2000), (-2000, 2000), (2000, -2000)],  # Product overflows.
    [(-2147.483637, 2147.483637), (0, -2147.483637), (2147.483637, 2147.483637)],  # Difference overflows.
])
def test_source_orientation_undefined_integer_overflow_is_refused(points):
    before = copy.deepcopy(points)
    with pytest.raises(ValueError, match="orientation exceeds the defined source integer range"):
        effective_pcb_arc_geometry(*points)
    assert points == before


def test_large_defined_source_orientation_keeps_exact_major_sweep():
    assert effective_pcb_arc_geometry((-1000, 1000), (0, -1000), (1000, 1000))[3:] == (
        (0, 250000000), 1250000000.0, 143.13010235415598, 253.73979529168804
    )
