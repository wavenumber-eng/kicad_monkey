"""L0 foundation tests for KiCad knockout text across Python FabView, Rust parity, and board-3d."""

from __future__ import annotations

import os
from pathlib import Path
from typing import Any

from kicad_monkey import KiCadPcb
from kicad_monkey.fab import KiCadFabView
from kicad_monkey.geom.generated import GeomPlanarRegion
from msgspec import UnsetType
from shapely.geometry import Polygon as ShapelyPolygon

RACK = {
    "id": "L0_083",
    "stratum": "L0_foundation",
    "concerns": ["rendering.board", "rendering.text", "fab.gerber", "fab.ipc2581"],
    "lanes": ["fast", "full", "strict"],
    "title": "KiCad knockout text lowering, solid/stroke punch-through, and Rust/Python parity",
}


def _board_header() -> str:
    return """(kicad_pcb (version 20241229) (generator "pcbnew") (generator_version "9.0")
  (general (thickness 1.6))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user "B.Silkscreen")
    (37 "F.SilkS" user "F.Silkscreen")
    (38 "B.Mask" user)
    (39 "F.Mask" user)
    (44 "Edge.Cuts" user)
  )
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (gr_rect (start 0 0) (end 80 40) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
"""


def _region_area_mm2(region: GeomPlanarRegion) -> float:
    ext = [(float(p[0]), float(p[1])) for p in region.outer.points]
    holes = [[(float(p[0]), float(p[1])) for p in h.points] for h in (region.holes or ())]
    return float(ShapelyPolygon(ext, holes).area) / 1e12


def _areas_list(layer_items: Any) -> list[Any]:
    areas = layer_items.areas
    return [] if isinstance(areas, UnsetType) or areas is None else list(areas)


def _strokes_list(layer_items: Any) -> list[Any]:
    strokes = layer_items.strokes
    return [] if isinstance(strokes, UnsetType) or strokes is None else list(strokes)


def test_python_fab_view_solid_rect_zone_and_stroke_punch_through() -> None:
    """Knockout text over solid gr_rect, filled zone, and thick gr_line punches cleanly through."""
    sexp = (
        _board_header()
        + """
  (gr_rect (start 5 5) (end 25 25) (stroke (width 0) (type solid)) (fill solid) (layer "F.SilkS"))
  (gr_text "0" (at 15 15 0) (layer "F.SilkS" knockout)
    (effects (font (size 4 4) (thickness 0.6))))

  (zone (net 0) (net_name "") (layer "F.SilkS") (hatch edge 0.5)
    (polygon (pts (xy 30 5) (xy 50 5) (xy 50 25) (xy 30 25)))
    (filled_polygon (layer "F.SilkS") (pts (xy 30 5) (xy 50 5) (xy 50 25) (xy 30 25))))
  (gr_text "C" (at 40 15 0) (layer "F.SilkS" knockout)
    (effects (font (size 4 4) (thickness 0.6))))

  (gr_line (start 55 15) (end 75 15) (stroke (width 8) (type solid)) (layer "F.SilkS"))
  (gr_text "1" (at 65 15 0) (layer "F.SilkS" knockout)
    (effects (font (size 4 4) (thickness 0.6))))
)
"""
    )
    pcb = KiCadPcb.from_string(sexp)
    view = KiCadFabView(pcb)
    top = view.layer("TOPOVERLAY")
    areas = _areas_list(top)
    strokes = _strokes_list(top)

    assert not strokes, f"overlapping thick stroke should be punched into FabArea, got {len(strokes)}"
    punched_solids = [
        a
        for a in areas
        if isinstance(a.shape, GeomPlanarRegion)
        and len(a.shape.holes) >= 1
        and _region_area_mm2(a.shape) > 100.0
    ]
    assert len(punched_solids) == 3, f"expected 3 punched large solids, got {len(punched_solids)}"

    # Counter island inside "0" remains positive.
    small_islands = [
        a
        for a in areas
        if isinstance(a.shape, GeomPlanarRegion)
        and len(a.shape.holes) == 0
        and 0.2 <= _region_area_mm2(a.shape) <= 10.0
    ]
    assert small_islands, "knockout '0' inner counter island must survive"

    # Writers consume holed regions cleanly without error.
    fab = pcb.fab()
    gbr_out = fab.to_gerbers()
    gto = next(f for f in gbr_out.values() if f.key == "TOPOVERLAY")
    assert "G36*" in gto.text and "G37*" in gto.text
    svg_out = fab.to_layer_svgs()
    top_svg = next(f for f in svg_out.values() if f.key == "TOPOVERLAY")
    assert 'fill-rule="evenodd"' in top_svg.text
    ipc_out = fab.to_ipc2581()
    ipc = next(iter(ipc_out.values())).text
    assert "<Cutout>" in ipc


def test_python_fab_view_footprint_render_cache_and_default_font_knockout() -> None:
    """Footprint render_cache is not double-transformed, and omitted (font ...) uses KiCad default."""
    sexp = (
        _board_header()
        + """
  (gr_text "C" (at 15 15 0) (layer "F.SilkS" knockout)
    (effects))
  (footprint "Test:FP"
    (layer "F.Cu")
    (at 40 20 90)
    (property "Reference" "U1" (at 0 0 0) (layer "F.SilkS" knockout)
      (effects (font (face "Liberation Sans") (size 3 3) (thickness 0.3)))
      (render_cache "U1" 0
        (polygon (pts (xy 38 18) (xy 42 18) (xy 42 22) (xy 38 22)))))
  )
)
"""
    )
    pcb = KiCadPcb.from_string(sexp)
    view = KiCadFabView(pcb)
    top = view.layer("TOPOVERLAY")
    areas = _areas_list(top)

    # Both the default-font board text "C" and the footprint TrueType "U1" must emit holed regions.
    holed = [a for a in areas if isinstance(a.shape, GeomPlanarRegion) and len(a.shape.holes) >= 1]
    assert len(holed) == 2, f"expected 2 holed knockout regions, got {len(holed)}"

    # Verify U1's render_cache points stayed at board (38..42, -22..-18) and were NOT double-transformed.
    u1_id = next(c.id for c in view.components() if c.designator == "U1")
    u1_area = next(a for a in holed if a.component == u1_id)
    assert isinstance(u1_area.shape, GeomPlanarRegion)
    xs = [p[0] / 1e6 for p in u1_area.shape.outer.points]
    ys = [p[1] / 1e6 for p in u1_area.shape.outer.points]
    assert 37.0 <= min(xs) < 38.5 and 41.5 < max(xs) <= 43.0, f"unexpected U1 X range: {min(xs)}..{max(xs)}"
    assert -23.0 <= min(ys) < -21.5 and -18.5 < max(ys) <= -17.0, f"unexpected U1 Y range: {min(ys)}..{max(ys)}"


def test_python_kcr_step_designators_false_hides_designator_knockout() -> None:
    """Pure-Python board-3d silkscreen collector respects designators=False on knockout designators."""
    from kicad_cruncher.kicad_cruncher_board_3d import _collect_silkscreen
    from kicad_cruncher.kicad_cruncher_board_3d_config import Board3DConfig

    sexp = (
        _board_header()
        + """
  (gr_text "C" (at 15 15 0) (layer "F.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3))))
  (footprint "Test:FP"
    (layer "F.Cu")
    (at 40 20)
    (property "Reference" "R1" (at 0 0 0) (layer "F.SilkS" knockout)
      (effects (font (size 1.5 1.5) (thickness 0.25))))
  )
)
"""
    )
    pcb = KiCadPcb.from_string(sexp)
    view = KiCadFabView(pcb)
    cfg = Board3DConfig()
    with_desig = _collect_silkscreen(view, "TOPOVERLAY", cfg, include_designators=True)
    without_desig = _collect_silkscreen(view, "TOPOVERLAY", cfg, include_designators=False)
    assert with_desig.area > without_desig.area > 0.0, (
        f"include_designators=False should drop R1 while keeping board 'C' ({with_desig.area:.3f} vs {without_desig.area:.3f})"
    )


def test_taillight_c_python_fab_view_knockout_parity() -> None:
    """Real-world taillight_C corpus board produces holed knockout regions for 1,2,3,4,C,+."""
    corpus = os.environ.get("WN_TEST_CORPUS")
    if not corpus:
        return
    pcb_path = Path(corpus) / "kicad" / "real_world" / "taillight_C" / "input" / "11-10045__taillight__C.kicad_pcb"
    if not pcb_path.exists():
        return

    pcb = KiCadPcb.from_file(pcb_path)
    view = KiCadFabView(pcb)
    top = view.layer("TOPOVERLAY")
    areas = _areas_list(top)
    holed = [a for a in areas if isinstance(a.shape, GeomPlanarRegion) and len(a.shape.holes) >= 1]
    assert len(holed) >= 10, f"expected >= 10 holed knockout regions on taillight_C F.SilkS, got {len(holed)}"
    assert len(areas) == 46, f"expected 46 F.SilkS regions matching kicad-cli 10.0.8, got {len(areas)}"


def test_python_fab_view_rotated_multiline_backside_and_curved_stroke_punch() -> None:
    """Rotated/multiline/backside stroke knockouts and curved gr_arc stroke punch-through."""
    sexp = (
        _board_header()
        + """
  (gr_text "A\\nB" (at 20 20 45) (layer "F.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3))))
  (gr_text "8" (at 40 20 0) (layer "B.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3)) (justify mirror)))
  (gr_arc (start 55 20) (mid 60 15) (end 65 20) (stroke (width 6) (type solid)) (layer "F.SilkS"))
  (gr_text "1" (at 60 16 0) (layer "F.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3))))
)
"""
    )
    pcb = KiCadPcb.from_string(sexp)
    view = KiCadFabView(pcb)
    top = view.layer("TOPOVERLAY")
    bot = view.layer("BOTTOMOVERLAY")

    # Multiline "A\nB" + punched arc + knockout "1"
    top_areas = _areas_list(top)
    assert not _strokes_list(top), "thick gr_arc overlapping knockout '1' should be punched into FabArea"
    assert any(
        isinstance(a.shape, GeomPlanarRegion) and len(a.shape.holes) >= 1 for a in top_areas
    ), "rotated multiline knockout should emit holed regions"
    # Back-side mirrored "8" produces outer hull + 2 inner counter islands
    assert len(_areas_list(bot)) >= 3, f"expected >= 3 regions for back-side mirrored '8', got {len(_areas_list(bot))}"

