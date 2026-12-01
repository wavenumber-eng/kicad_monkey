"""Pinned integer measurement differs from a generic witness-point distance."""

import copy
import math

import pytest
from kicad_monkey import KiCadPcb, resolved_dimension_measurement_mm


def source(kind="orthogonal", orientation=0, points="(xy 0 0)(xy 3 4)"):
    return KiCadPcb.from_string(
        f'(kicad_pcb (dimension (type {kind}) (layer "Dwgs.User") (pts {points}) (orientation {orientation})))'
    ).dimensions[0]


@pytest.mark.parametrize(
    "kind,orientation,expected",
    [
        ("aligned", 0, 5.0),
        ("orthogonal", 0, 3.0),
        ("orthogonal", 1, 4.0),
        ("center", 0, None),
        ("leader", 0, None),
    ],
)
def test_measurement_uses_source_family(kind, orientation, expected):
    row = source(kind, orientation)
    before = copy.deepcopy(row)
    assert resolved_dimension_measurement_mm(row) == expected
    assert row.resolved_measurement_mm() == expected
    assert row == before


def test_measurement_uses_integer_iu_and_axis_zero():
    row = source("aligned", points="(xy 0 0)(xy 0.000001 0.000001)")
    assert row.measured_value_mm() == 0.000001
    assert source(points="(xy 2 1)(xy 2 7)").resolved_measurement_mm() == 0
    assert (
        source(points="(xy -0.0000005 0)(xy 0.0000005 0)").resolved_measurement_mm()
        == 0.000002
    )


@pytest.mark.parametrize("change", ["orientation", "nan", "points", "family"])
def test_unqualified_measurement_refuses(change):
    row = source()
    if change == "orientation":
        row.orientation = 1.5
    if change == "nan":
        row.points[0] = (math.nan, 0)
    if change == "points":
        row.points.pop()
    if change == "family":
        row.dimension_type = "radial"
    with pytest.raises(ValueError):
        row.resolved_measurement_mm()


def test_source_points_clamp_and_signed_ties_without_mutation():
    row = source("center", points="(xy -9999 9999)(xy -0.0000005 0.0000005)")
    original = copy.deepcopy(row)
    assert row.resolved_points_iu() == ((-2147483637, 2147483637), (-1, 1))
    assert row.resolved_measurement_mm() is None
    assert row == original


@pytest.mark.parametrize(
    "kind,points",
    [
        ("aligned", "(xy -2147 0)(xy 2147 0)"),
        ("aligned", "(xy 0 0)(xy 2147 2147)"),
        ("orthogonal", "(xy -2147 0)(xy 2147 0)"),
    ],
)
def test_integer_measurement_overflow_refuses(kind, points):
    with pytest.raises(ValueError):
        source(kind, points=points).resolved_measurement_mm()


@pytest.mark.parametrize("orientation,expected", [(-1, 3), (0, 3), (1, 4), (2, 4)])
def test_raw_orientation_is_preserved_and_effective_plot_axis_clamped(
    orientation, expected
):
    row = source(orientation=orientation)
    assert row.orientation == orientation
    assert row.resolved_measurement_mm() == expected
    assert (
        row._orthogonal_crossbar()
        == source(orientation=max(0, min(1, orientation)))._orthogonal_crossbar()
    )


def test_ordered_orientation_validates_every_declaration():
    row = KiCadPcb.from_string(
        "(kicad_pcb(dimension(type orthogonal)(orientation 0)(orientation 2)(pts(xy 0 0)(xy 3 4))))"
    ).dimensions[0]
    assert row.orientation == 2 and row.resolved_measurement_mm() == 4
    for token in ["1.5", '"1"', "0 extra", "(nested)", ""]:
        with pytest.raises(ValueError):
            KiCadPcb.from_string(
                f"(kicad_pcb(dimension(type orthogonal)(orientation {token})(orientation 1)(pts(xy 0 0)(xy 3 4))))"
            )


@pytest.mark.parametrize(
    "points",
    [
        '(xy "0" 0)(xy 1 2)',
        "(xy 0 0 extra)(xy 1 2)",
        "(xy 0 nan)(xy 1 2)",
        "(xy 0 0)",
        "(other 0 0)(xy 1 2)",
    ],
)
def test_malformed_source_points_refuse_before_measurement(points):
    with pytest.raises(ValueError):
        source(points=points)


@pytest.mark.parametrize("value", [None, "", "0", "LABEL"])
def test_source_override_presence_is_not_truthiness(value):
    declaration = "" if value is None else f'(format(override_value "{value}"))'
    board = KiCadPcb.from_string(
        f"(kicad_pcb(dimension(type aligned)(pts(xy 0 0)(xy 3 4)){declaration}))"
    )
    row = board.dimensions[0]
    assert row.format.override_value == value
    readback = KiCadPcb.from_string(board.to_string()).dimensions[0]
    assert readback.format.override_value == value


@pytest.mark.parametrize(
    "declarations,expected",
    [
        ('(format(override_value "OLD")(override_value ""))', ""),
        ('(format(override_value ""))(format(override_value "NEW"))', "NEW"),
        ("(format(override_value 42)(override_value bare))", "bare"),
    ],
)
def test_ordered_override_preserves_actual_last_scalar(declarations, expected):
    board = KiCadPcb.from_string(
        f"(kicad_pcb(dimension(type aligned)(pts(xy 0 0)(xy 3 4)){declarations}))"
    )
    assert board.dimensions[0].format.override_value == expected
    assert (
        KiCadPcb.from_string(board.to_string()).dimensions[0].format.override_value
        == expected
    )


@pytest.mark.parametrize("bad", ["", '"a" extra', "(nested)"])
def test_malformed_override_is_not_hidden_by_later_valid_row(bad):
    with pytest.raises(ValueError):
        KiCadPcb.from_string(
            f'(kicad_pcb(dimension(type aligned)(pts(xy 0 0)(xy 3 4))(format(override_value {bad})(override_value "NEW"))))'
        )
