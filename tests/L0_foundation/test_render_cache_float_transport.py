"""Off-grid cache coordinates retain finite f64 identity through source IO."""

import copy
import math
import struct
import sys

import pytest
from kicad_monkey.kicad_footprint import KiCadFootprint
from kicad_monkey.kicad_primitives import RenderCache, RenderCacheContour
from kicad_monkey.kicad_sexpr import SexpWriter, format_float, parse_sexp


def bits(value):
    return struct.pack("!d", float(value))


@pytest.mark.parametrize("point", [
    (20.366025403784437, 8.63397459621556),
    (math.nextafter(1.0, 0.0), math.nextafter(-1.0, 0.0)),
    (0.0000006000000001, -0.0000006000000001),
    (-0.0, 5e-324),
    (sys.float_info.max, -sys.float_info.max),
], ids=["nonright-world-transform", "adjacent-f64", "below-grid", "signed-zero-subnormal", "finite-extremes"])
def test_cache_contour_is_numeric_immutable_and_bit_exact_after_source_write(point):
    contour = RenderCacheContour(points=[point])
    before = copy.deepcopy(contour.points)
    sexp = contour.to_sexp()
    assert sexp == ["pts", ["xy", *point]]
    assert all(isinstance(value, float) for value in sexp[1][1:])
    parsed = RenderCacheContour.from_pts_sexp(parse_sexp(SexpWriter().write(sexp)))
    assert [bits(value) for value in parsed.points[0]] == [bits(value) for value in point]
    assert contour.points == before


@pytest.mark.parametrize("family", ["fp_text", "property"])
def test_actual_footprint_source_preserves_all_offgrid_cache_contours_and_holes(family):
    header = 'fp_text user "X"' if family == "fp_text" else 'property "Manufacturer" "X"'
    source = f'''(footprint "cache" (layer "B.Cu") (at 20 10 -60)
      ({header} (at 0 0 -60) (layer "B.SilkS") (unlocked yes)
        (effects (font (face "NoInstalledFont") (size 1 1)))
        (render_cache "X" -60 (polygon
          (pts (xy 20.366025403784437 8.63397459621556)
               (xy 21.366025403784437 8.63397459621556) (xy 20 10))
          (pts (xy 20.000000000000004 9) (xy 20.2 9) (xy 20.1 9.2))))))'''
    original = KiCadFootprint.from_string(source)
    before = copy.deepcopy(original.__dict__)
    owner = original.fp_texts[0] if family == "fp_text" else original.properties[0]
    emitted = original.to_string()
    readback = KiCadFootprint.from_string(emitted)
    actual = readback.fp_texts[0] if family == "fp_text" else readback.properties[0]
    expected = owner.render_cache
    assert expected is not None and actual.render_cache is not None
    assert actual.render_cache == expected
    assert original.__dict__ == before
    assert len(actual.render_cache.polygons[0].contours) == 2
    assert "20.366025403784437" in emitted and "8.63397459621556" in emitted


@pytest.mark.parametrize("value", [math.nan, math.inf, -math.inf])
def test_constructed_nonfinite_cache_coordinate_refuses_source_emission(value):
    with pytest.raises(ValueError, match="coordinates must be finite"):
        RenderCacheContour(points=[(value, 1.0)]).to_sexp()


def test_ordinary_grid_float_formatting_and_integer_cache_spelling_are_unchanged():
    point = 20.366025403784437
    assert format_float(point) == "20.366025"
    assert SexpWriter().write(["at", point, 8.63397459621556]) == "(at 20.366025 8.633975)\n"
    assert SexpWriter().write(RenderCacheContour(points=[(1.0, -2.0)]).to_sexp()) == "(pts (xy 1 -2))\n"
    assert RenderCache.from_sexp([["render_cache", "X", 0]]).polygons == []
