"""Actual pinned PCB owner facts, independently of its outline approximation."""
import copy
import json
from pathlib import Path

import pytest
from kicad_monkey import effective_pcb_shape_arc_geometry, pcb_shape_arc_input_points


def test_all_pinned_owner_vectors_and_input_immutability():
    vectors = json.loads((Path(__file__).parents[1] / "data" /
                          "effective_pcb_shape_arc_vectors.json").read_text())
    keys = ("start", "mid", "end", "center", "radius", "start_degrees", "end_degrees",
            "sweep_degrees", "ends_swapped")
    for row in vectors["cases"]:
        before = copy.deepcopy(row["points_mm"])
        actual = effective_pcb_shape_arc_geometry(*row["points_mm"])
        assert [list(v) if isinstance(v, tuple) else v for v in actual] == [
            row["expected"][key] for key in keys
        ], row["name"]
        assert row["points_mm"] == before


def test_input_point_operation_is_parser_quantization_without_circle_resolution():
    points = [[.0000005, -.0000005], [3000, -3000], [2, 2]]
    before = copy.deepcopy(points)
    assert pcb_shape_arc_input_points(*points) == ((1, -1), (2147483637, -2147483637), (2000000, 2000000))
    undefined = ((0, 0), (1, 1), (2, 2))
    assert pcb_shape_arc_input_points(*undefined) == ((0, 0), (1000000, 1000000), (2000000, 2000000))
    with pytest.raises(ValueError):
        effective_pcb_shape_arc_geometry(*undefined)
    assert points == before


@pytest.mark.parametrize("points", [
    ((True, 0), (0, 1), (1, 0)),
    ((float("nan"), 0), (0, 1), (1, 0)),
    ((0, 0), (1, 1), (2, 2)),
])
def test_undefined_source_integer_operations_refuse(points):
    with pytest.raises((TypeError, ValueError)):
        effective_pcb_shape_arc_geometry(*points)


def test_parser_half_iu_and_owner_minimum_radius_are_not_generic_circle_defaults():
    result = effective_pcb_shape_arc_geometry((.0000005, 0), (0, .0000005), (-.0000005, 0))
    assert {result[0], result[2]} == {(1, 0), (-1, 0)}
    assert result[4] == 1
    zero = effective_pcb_shape_arc_geometry((0, 0), (0, 0), (0, 0))
    assert zero[4] == 1 and zero[7] == 360
