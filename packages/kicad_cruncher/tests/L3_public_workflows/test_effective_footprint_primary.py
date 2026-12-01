"""Actual Cruncher composition consumes source-owned effective primary fields."""

import copy
import xml.etree.ElementTree as ET

import pytest
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import FootprintPrimaryFieldCapabilityError
from kicad_monkey.kicad_pcb import KiCadPcb


def _board(children):
    return KiCadPcb.from_string(f"""(kicad_pcb (version 20240108) (generator pcbnew)
      (general (thickness 1.6))
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user))
      (gr_rect (start 0 0) (end 20 20) (stroke (width .1) (type default))
        (fill none) (layer "Edge.Cuts"))
      (footprint "history" (layer "F.Cu") (at 10 10) {children}))""")


def _shapes(pcb):
    result = render_pcb_svg_composition(
        pcb, ["F.SilkS"], styles={}, group_id="history", config=_PcbSvgConfig()
    )
    return [
        (node.tag.split("}")[-1], node.get("d"), node.get("points"))
        for node in ET.fromstring(result.svg_text).iter()
        if node.tag.split("}")[-1] in {"path", "polygon", "polyline"}
    ]


def test_actual_svg_uses_final_legacy_owner_and_its_cached_alias_without_duplicate_primary():
    previous = """(property "Reference" "STALE" (at 5 5) (layer "F.SilkS")
      (effects (font (face "NoInstalledFont") (size 3 3)))
      (render_cache "STALE" 0 (polygon (pts (xy 15 15) (xy 18 15) (xy 18 18)))))"""
    selected = """(fp_text reference "FINAL" (at 0 0) (layer "F.SilkS")
      (effects (font (face "NoInstalledFont") (size 1 1)))
      (render_cache "FINAL" 0 (polygon (pts (xy 10 10) (xy 11 10) (xy 11 11)))))
      (fp_text user "%R" (at 0 2) (layer "F.SilkS")
      (effects (font (face "NoInstalledFont") (size 1 1)))
      (render_cache "FINAL" 0 (polygon (pts (xy 10 12) (xy 11 12) (xy 11 13)))))"""
    original = _board(previous + selected)
    before = copy.deepcopy(original.footprints[0].__dict__)
    actual = _shapes(original)
    assert actual and actual == _shapes(_board(selected))
    assert original.footprints[0].__dict__ == before
    assert original.footprints[0].properties[0].render_cache.text == "STALE"
    assert original.footprints[0].fp_texts[1].text == "%R"


def test_actual_svg_refuses_unqualified_prior_cache_after_primary_style_change():
    original = _board("""(fp_text reference "OLD" (at 0 0) (layer "F.SilkS")
      (effects (font (face "NoInstalledFont") (size 1 1)))
      (render_cache "OLD" 0 (polygon (pts (xy 10 10) (xy 11 10) (xy 11 11)))))
      (property "Reference" "NEW" (at 0 0) (layer "F.SilkS")
      (effects (font (size 2 2))))""")
    before = copy.deepcopy(original.footprints[0].__dict__)
    with pytest.raises(FootprintPrimaryFieldCapabilityError, match="original input proof"):
        _shapes(original)
    assert original.footprints[0].__dict__ == before


def test_actual_svg_selects_description_history_before_realizing_current_cache():
    stale = """(property "Description" "OLD" (at 5 5) (layer "F.SilkS")
      (effects (font (face "NoInstalledFont") (size 1 1)))
      (render_cache "OLD" 0 (polygon (pts (xy 15 15) (xy 16 15) (xy 16 16)))))"""
    selected = """(property "Description" "NEW" (at 0 0) (layer "F.SilkS")
      (effects (font (face "NoInstalledFont") (size 1 1)))
      (render_cache "NEW" 0 (polygon (pts (xy 10 10) (xy 11 10) (xy 11 11)))))"""
    original = _board(stale + selected)
    before = copy.deepcopy(original.__dict__)
    actual = _shapes(original)
    assert actual and actual == _shapes(_board(selected))
    assert original.__dict__ == before
