"""Authored graphic facts needed by both canonical mapping implementations."""
import pytest
from kicad_monkey.kicad_footprint import KiCadFootprint
from kicad_monkey.kicad_graphic_source import (
    graphic_source_options, effective_graphic_fill, unsupported_footprint_graphic_kinds)


@pytest.mark.parametrize("record", ["(xy 1)", "(xy 1 2 extra)", "(xy 1 2 (extra 3))",
    "(arc (start 0 0) (mid 1 1) (end 2 0))", "(unknown 1 2)"])
def test_polygon_preserves_unmapped_ordered_source_points(record):
    fp = KiCadFootprint.from_string(f'''(footprint "facts" (layer "F.Cu")
      (fp_poly (pts (xy 0 0) {record} (xy 2 0)) (layer "F.SilkS")))''')
    poly = fp.fp_polys[0]
    assert poly.pts_segments
    assert poly.to_sexp()[1] == ["pts", *poly.pts_segments]


def test_graphic_options_preserve_authored_optional_fields_and_native_defaults():
    fp = KiCadFootprint.from_string('''(footprint "facts" (layer "F.Cu")
      (fp_rect (start 0 0) (end 1 1) (radius .2) (solder_mask_margin 0)
        (locked yes) (layers "F.SilkS" "B.SilkS"))
      (fp_poly (pts (xy 0 0) (xy 1 0) (xy 0 1)) (layer "F.SilkS")))''')
    options = graphic_source_options(fp.fp_rects[0])
    assert options.radius == .2 and options.solder_mask_margin == 0
    assert options.locked and options.has_layers and options.stroke_width is None
    assert effective_graphic_fill("fp_rect", "F.SilkS", options) == "solid"
    assert effective_graphic_fill("fp_poly", "F.SilkS", graphic_source_options(fp.fp_polys[0])) == "solid"


def test_unmapped_curve_is_not_an_empty_successful_inventory():
    fp = KiCadFootprint.from_string('''(footprint "curve" (layer "F.Cu")
      (fp_curve (pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 2 1)) (layer "F.SilkS")))''')
    assert unsupported_footprint_graphic_kinds(fp) == ("fp_curve",)
