"""KiCad v11 (20260616 / 20260710 / 20260818) affine transforms & line endings tests.

Calibrated directly against KiCad 10.99.0 CLI SVG output (0.001 mm tolerance).
"""

from __future__ import annotations

import math

import pytest

from kicad_monkey import (
    FootprintTransform,
    FpCurve,
    KiCadPcb,
    KiCadSchematic,
    KiCadSymbolLib,
    LineEnding,
    LineEndingStyle,
    lib_symbol_to_ir,
    pcb_to_ir,
    schematic_to_ir,
)
from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView


V11_PCB = """(kicad_pcb
\t(version 20260818)
\t(generator "pcbnew")
\t(generator_version "10.99")
\t(general
\t\t(thickness 1.6)
\t\t(legacy_teardrops no)
\t)
\t(paper "A4")
\t(layers
\t\t(0 "F.Cu" signal)
\t\t(2 "B.Cu" signal)
\t\t(5 "F.SilkS" user "F.Silkscreen")
\t\t(7 "B.SilkS" user "B.Silkscreen")
\t\t(1 "F.Mask" user)
\t\t(3 "B.Mask" user)
\t\t(13 "F.Paste" user)
\t\t(25 "Edge.Cuts" user)
\t\t(49 "F.Fab" user)
\t\t(51 "B.Fab" user)
\t)
\t(setup
\t\t(pad_to_mask_clearance 0)
\t\t(allow_soldermask_bridges_in_footprints no)
\t\t(tenting front back)
\t)
\t(net 0 "")
\t(net 1 "SIG1")
\t(gr_rect
\t\t(start 0 0)
\t\t(end 80 60)
\t\t(stroke (width 0.1) (type solid))
\t\t(fill no)
\t\t(layer "Edge.Cuts")
\t\t(uuid "00000000-0000-0000-0000-000000000001")
\t)
\t(gr_line
\t\t(start 10 10)
\t\t(end 25 10)
\t\t(stroke (width 0.25) (type solid))
\t\t(start_shape square (length 1.5) (width 1.5))
\t\t(end_shape arrow (length 2.5) (width 1.8))
\t\t(layer "F.SilkS")
\t\t(uuid "00000000-0000-0000-0000-000000000002")
\t)
\t(gr_line
\t\t(start 10 18)
\t\t(end 25 18)
\t\t(stroke (width 0.2) (type solid))
\t\t(start_shape circle)
\t\t(end_shape arrow_open (length 2.0) (width 1.6) (stroke (width 0.3) (type solid)))
\t\t(layer "F.SilkS")
\t\t(uuid "00000000-0000-0000-0000-000000000003")
\t)
\t(gr_arc
\t\t(start 10 28)
\t\t(mid 17.5 23)
\t\t(end 25 28)
\t\t(stroke (width 0.25) (type solid))
\t\t(end_shape arrow (length 2.0) (width 1.4))
\t\t(layer "F.SilkS")
\t\t(uuid "00000000-0000-0000-0000-000000000004")
\t)
\t(gr_poly
\t\t(pts
\t\t\t(xy 10 38)
\t\t\t(xy 16 34)
\t\t\t(xy 24 38)
\t\t)
\t\t(stroke (width 0.25) (type solid))
\t\t(fill no)
\t\t(start_shape circle (length 1.4) (width 1.4))
\t\t(end_shape arrow (length 2.0) (width 1.5))
\t\t(layer "F.SilkS")
\t\t(uuid "00000000-0000-0000-0000-000000000005")
\t)
\t(gr_curve
\t\t(pts
\t\t\t(xy 10 48)
\t\t\t(xy 14 42)
\t\t\t(xy 21 54)
\t\t\t(xy 25 48)
\t\t)
\t\t(stroke (width 0.25) (type solid))
\t\t(start_shape none)
\t\t(end_shape arrow (length 2.2) (width 1.5))
\t\t(layer "F.SilkS")
\t\t(uuid "00000000-0000-0000-0000-000000000006")
\t)
\t(footprint "TestLib:UnitPart"
\t\t(layer "F.Cu")
\t\t(uuid "00000000-0000-0000-0000-000000000009")
\t\t(at 15 55 0)
\t\t(property "Reference" "R1"
\t\t\t(at 0 -2 0)
\t\t\t(layer "F.SilkS")
\t\t\t(uuid "00000000-0000-0000-0000-000000000091")
\t\t\t(effects (font (size 1 1) (thickness 0.15)))
\t\t)
\t\t(property "Value" "10k"
\t\t\t(at 0 2 0)
\t\t\t(layer "F.Fab")
\t\t\t(uuid "00000000-0000-0000-0000-000000000092")
\t\t\t(effects (font (size 1 1) (thickness 0.15)))
\t\t)
\t)
\t(footprint "TestLib:ScaledPart"
\t\t(layer "F.Cu")
\t\t(uuid "00000000-0000-0000-0000-000000000010")
\t\t(transform
\t\t\t(translate 50 30)
\t\t\t(rotate 30)
\t\t\t(scale 2 1.25)
\t\t)
\t\t(property "Reference" "U1"
\t\t\t(at 0 -5 0)
\t\t\t(layer "F.SilkS")
\t\t\t(uuid "00000000-0000-0000-0000-000000000011")
\t\t\t(effects (font (size 1 1) (thickness 0.15)))
\t\t)
\t\t(property "Value" "SCALED"
\t\t\t(at 0 5 0)
\t\t\t(layer "F.Fab")
\t\t\t(uuid "00000000-0000-0000-0000-000000000012")
\t\t\t(effects (font (size 1 1) (thickness 0.15)))
\t\t)
\t\t(fp_line
\t\t\t(start -4 -2)
\t\t\t(end 4 -2)
\t\t\t(stroke (width 0.15) (type solid))
\t\t\t(end_shape arrow (length 1.2) (width 0.9))
\t\t\t(layer "F.SilkS")
\t\t\t(uuid "00000000-0000-0000-0000-000000000013")
\t\t)
\t\t(fp_circle
\t\t\t(center 0 0)
\t\t\t(end 2 0)
\t\t\t(stroke (width 0.15) (type solid))
\t\t\t(fill no)
\t\t\t(layer "F.Fab")
\t\t\t(uuid "00000000-0000-0000-0000-000000000014")
\t\t)
\t\t(fp_arc
\t\t\t(start -3 2)
\t\t\t(mid 0 3.5)
\t\t\t(end 3 2)
\t\t\t(stroke (width 0.15) (type solid))
\t\t\t(layer "F.Fab")
\t\t\t(uuid "00000000-0000-0000-0000-000000000015")
\t\t)
\t\t(fp_curve
\t\t\t(pts
\t\t\t\t(xy -4 0)
\t\t\t\t(xy -2 -1.5)
\t\t\t\t(xy 2 1.5)
\t\t\t\t(xy 4 0)
\t\t\t)
\t\t\t(stroke (width 0.12) (type solid))
\t\t\t(end_shape arrow (length 1.0) (width 0.8))
\t\t\t(layer "F.SilkS")
\t\t\t(uuid "00000000-0000-0000-0000-000000000016")
\t\t)
\t\t(pad "1" smd roundrect
\t\t\t(at -3 0 30)
\t\t\t(size 1.2 0.8)
\t\t\t(layers "F.Cu" "F.Mask" "F.Paste")
\t\t\t(roundrect_rratio 0.25)
\t\t\t(net 1 "SIG1")
\t\t\t(uuid "00000000-0000-0000-0000-000000000017")
\t\t)
\t\t(pad "2" thru_hole oval
\t\t\t(at 3 0 30)
\t\t\t(size 1.6 1.2)
\t\t\t(drill oval 0.8 0.5)
\t\t\t(layers "*.Cu" "*.Mask")
\t\t\t(net 1 "SIG1")
\t\t\t(uuid "00000000-0000-0000-0000-000000000018")
\t\t)
\t)
)
"""

V11_SCH = """(kicad_sch
\t(version 20260818)
\t(generator "eeschema")
\t(generator_version "10.99")
\t(uuid "10000000-0000-0000-0000-000000000001")
\t(paper "A4")
\t(lib_symbols)
\t(polyline
\t\t(pts
\t\t\t(xy 20 20)
\t\t\t(xy 40 20)
\t\t)
\t\t(stroke (width 0.254) (type solid))
\t\t(start_shape square (length 1.5) (width 1.5))
\t\t(end_shape arrow (length 2.5) (width 1.8))
\t\t(uuid "10000000-0000-0000-0000-000000000002")
\t)
\t(arc
\t\t(start 20 35)
\t\t(mid 30 30)
\t\t(end 40 35)
\t\t(stroke (width 0.254) (type solid))
\t\t(fill (type none))
\t\t(end_shape arrow_open (length 2.0) (width 1.6))
\t\t(uuid "10000000-0000-0000-0000-000000000003")
\t)
\t(bezier
\t\t(pts
\t\t\t(xy 20 50)
\t\t\t(xy 26 44)
\t\t\t(xy 34 56)
\t\t\t(xy 40 50)
\t\t)
\t\t(stroke (width 0.254) (type solid))
\t\t(fill (type none))
\t\t(start_shape circle (length 1.5) (width 1.5))
\t\t(end_shape arrow (length 2.2) (width 1.6))
\t\t(uuid "10000000-0000-0000-0000-000000000004")
\t)
\t(sheet_instances
\t\t(path "/" (page "1"))
\t)
)
"""

V11_SYM = """(kicad_symbol_lib
\t(version 20260710)
\t(generator "kicad_symbol_editor")
\t(generator_version "10.99")
\t(symbol "ArrowSym"
\t\t(exclude_from_sim no)
\t\t(in_bom yes)
\t\t(on_board yes)
\t\t(property "Reference" "U" (at 0 6 0) (effects (font (size 1.27 1.27))))
\t\t(property "Value" "ArrowSym" (at 0 -6 0) (effects (font (size 1.27 1.27))))
\t\t(property "Footprint" "" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(property "Datasheet" "" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
\t\t(symbol "ArrowSym_0_1"
\t\t\t(polyline
\t\t\t\t(pts (xy -5 2) (xy 5 2))
\t\t\t\t(stroke (width 0.254) (type default))
\t\t\t\t(fill (type none))
\t\t\t\t(start_shape circle (length 1.2) (width 1.2))
\t\t\t\t(end_shape arrow (length 2.0) (width 1.5))
\t\t\t)
\t\t\t(arc
\t\t\t\t(start -5 -2)
\t\t\t\t(mid 0 0)
\t\t\t\t(end 5 -2)
\t\t\t\t(stroke (width 0.254) (type default))
\t\t\t\t(fill (type none))
\t\t\t\t(end_shape arrow_open (length 1.8) (width 1.4))
\t\t\t)
\t\t\t(bezier
\t\t\t\t(pts (xy -5 -4) (xy -2 -1) (xy 2 -7) (xy 5 -4))
\t\t\t\t(stroke (width 0.254) (type default))
\t\t\t\t(fill (type none))
\t\t\t\t(end_shape square (length 1.2) (width 1.2))
\t\t\t)
\t\t)
\t\t(symbol "ArrowSym_1_1"
\t\t\t(pin passive line (at -7.62 0 0) (length 2.54)
\t\t\t\t(name "1" (effects (font (size 1.27 1.27))))
\t\t\t\t(number "1" (effects (font (size 1.27 1.27))))
\t\t\t)
\t\t)
\t)
)
"""


def _rot_board(pl: dict, x_nm: int, y_nm: int) -> tuple[float, float]:
    tx = pl["x_nm"] / 1_000_000.0
    ty = pl["y_nm"] / 1_000_000.0
    ang = math.radians(-float(pl["angle_deg"]))
    x = x_nm / 1_000_000.0
    y = y_nm / 1_000_000.0
    return (
        tx + x * math.cos(ang) - y * math.sin(ang),
        ty + x * math.sin(ang) + y * math.cos(ang),
    )


def test_footprint_transform_helpers_and_pad_conjugation() -> None:
    unit = FootprintTransform(x_mm=10.0, y_mm=20.0, rotation_deg=45.0)
    assert unit.is_unit_scale
    assert unit.is_uniform_scale
    assert unit.linear_scale == pytest.approx(1.0)
    assert unit.conjugate_pad_scale(0.0) == pytest.approx((1.0, 1.0))

    scaled = FootprintTransform(
        x_mm=50.0, y_mm=30.0, rotation_deg=30.0, scale_x=2.0, scale_y=1.25
    )
    assert not scaled.is_unit_scale
    assert not scaled.is_uniform_scale
    assert scaled.linear_scale == pytest.approx(1.625)
    assert scaled.conjugate_pad_scale(0.0) == pytest.approx((2.0, 1.25))
    assert scaled.conjugate_pad_scale(90.0) == pytest.approx((1.25, 2.0))


def test_pcb_plotter_ir_board_line_endings_match_kicad_1099_oracle() -> None:
    pcb = KiCadPcb.from_string(V11_PCB)
    ir = pcb_to_ir(pcb)
    by_uuid = {rec.uuid: rec for rec in ir.records}

    # gr_line #1: square(1.5,1.5) start + arrow(2.5,1.8) end
    rec1 = by_uuid["00000000-0000-0000-0000-000000000002"]
    assert len(rec1.operations) == 3
    seg = rec1.operations[0].payload
    assert seg["start_x"] / 1e6 == pytest.approx(10.75, abs=1e-3)
    assert seg["end_x"] / 1e6 == pytest.approx(22.5, abs=1e-3)
    arrow_pts = [(x / 1e6, y / 1e6) for x, y in rec1.operations[2].payload["points"]]
    assert arrow_pts[0] == pytest.approx((25.0, 10.0), abs=1e-3)
    assert arrow_pts[1] == pytest.approx((22.5, 10.9), abs=1e-3)
    assert arrow_pts[2] == pytest.approx((22.5, 9.1), abs=1e-3)

    # gr_line #2: auto-sized circle (5*0.2=1.0) + arrow_open(stroke=0.3, no shorten)
    rec2 = by_uuid["00000000-0000-0000-0000-000000000003"]
    assert len(rec2.operations) == 3
    seg2 = rec2.operations[0].payload
    assert seg2["start_x"] / 1e6 == pytest.approx(10.5, abs=1e-3)
    assert seg2["end_x"] / 1e6 == pytest.approx(25.0, abs=1e-3)
    assert rec2.operations[1].payload["fill"] == "FILLED_SHAPE"
    assert len(rec2.operations[1].payload["points"]) == 33
    assert rec2.operations[2].payload["fill"] == "NO_FILL"
    assert rec2.operations[2].payload["width_nm"] == 300_000

    # gr_arc: shortened end matches KiCad 10.99.0 (24.0124, 26.2666)
    rec_arc = by_uuid["00000000-0000-0000-0000-000000000004"]
    assert len(rec_arc.operations) == 2
    arc_p = rec_arc.operations[0].payload
    assert (arc_p["end_x"] / 1e6, arc_p["end_y"] / 1e6) == pytest.approx((24.0124, 26.2666), abs=1e-3)
    arc_arrow = [(x / 1e6, y / 1e6) for x, y in rec_arc.operations[1].payload["points"]]
    assert arc_arrow[1] == pytest.approx((23.5846, 26.4231), abs=1e-3)
    assert arc_arrow[2] == pytest.approx((24.8769, 25.8846), abs=1e-3)

    # gr_poly: PCB polygon stays closed without arrowheads (matches KiCad 10.99.0)
    rec_poly = by_uuid["00000000-0000-0000-0000-000000000005"]
    assert len(rec_poly.operations) == 1

    # gr_curve: shortened cubic Bezier matches KiCad 10.99.0 to sub-micron
    rec_curve = by_uuid["00000000-0000-0000-0000-000000000006"]
    assert len(rec_curve.operations) == 2
    bp = rec_curve.operations[0].payload
    assert (bp["ctrl1_x"] / 1e6, bp["ctrl1_y"] / 1e6) == pytest.approx((13.5075, 42.7388), abs=1e-3)
    assert (bp["ctrl2_x"] / 1e6, bp["ctrl2_y"] / 1e6) == pytest.approx((19.3216, 51.3177), abs=1e-3)
    assert (bp["end_x"] / 1e6, bp["end_y"] / 1e6) == pytest.approx((23.3971, 49.4649), abs=1e-3)


def test_pcb_plotter_ir_scaled_footprint_matches_kicad_1099_oracle() -> None:
    pcb = KiCadPcb.from_string(V11_PCB)
    ir = pcb_to_ir(pcb)
    by_uuid = {rec.uuid: rec for rec in ir.records}

    # Unit-scale footprint must omit optional scale_x/scale_y
    unit_pl = by_uuid["00000000-0000-0000-0000-000000000009"].extras["placement"]
    assert "scale_x" not in unit_pl and "scale_y" not in unit_pl

    # Scaled footprint exposes scale_x/scale_y and matches KiCad 10.99.0 SVG
    scaled = by_uuid["00000000-0000-0000-0000-000000000010"]
    pl = scaled.extras["placement"]
    assert pl["scale_x"] == pytest.approx(2.0)
    assert pl["scale_y"] == pytest.approx(1.25)

    # Non-uniform circle/arc lower to PlotPoly ellipses
    kinds_by_ref = [(op.payload.get("data_ref"), op.kind.value if hasattr(op.kind, "value") else op.kind) for op in scaled.operations]
    assert ("fp_circle", "PlotPoly") in kinds_by_ref
    assert ("fp_arc", "PlotPoly") in kinds_by_ref

    # Scaled fp_line arrowhead matches KiCad 10.99.0 SVG (54.6390, 24.4349) & tip (55.6782, 23.8349)
    fp_line_ops = [op for op in scaled.operations if op.payload.get("data_ref") == "fp_line"]
    assert len(fp_line_ops) == 2
    seg = fp_line_ops[0].payload
    assert _rot_board(pl, seg["start_x"], seg["start_y"]) == pytest.approx((41.8218, 31.8349), abs=1e-3)
    assert _rot_board(pl, seg["end_x"], seg["end_y"]) == pytest.approx((54.6390, 24.4349), abs=1e-3)
    cap_pts = [_rot_board(pl, x, y) for x, y in fp_line_ops[1].payload["points"]]
    assert cap_pts[0] == pytest.approx((55.6782, 23.8349), abs=1e-3)
    assert cap_pts[1] == pytest.approx((54.8640, 24.8246), abs=1e-3)
    assert cap_pts[2] == pytest.approx((54.4140, 24.0452), abs=1e-3)

    # Scaled fp_curve arrowhead matches KiCad 10.99.0 SVG
    fp_curve_ops = [op for op in scaled.operations if op.payload.get("data_ref") == "fp_curve"]
    assert len(fp_curve_ops) == 2
    c_body = fp_curve_ops[0].payload
    assert _rot_board(pl, c_body["end_x"], c_body["end_y"]) == pytest.approx((56.2745, 26.7546), abs=1e-3)
    c_cap = [_rot_board(pl, x, y) for x, y in fp_curve_ops[1].payload["points"]]
    assert c_cap[0] == pytest.approx((56.9282, 26.0000), abs=1e-3)
    assert c_cap[1] == pytest.approx((56.5758, 27.0177), abs=1e-3)

    # Pad sizes scaled via conjugation (pad 1: 1.2*2=2.4, 0.8*1.25=1.0; unscaled corner radius 0.2mm)
    pads = [op.payload for op in scaled.operations if (op.kind.value if hasattr(op.kind, "value") else op.kind) in ("FlashPadRoundRect", "FlashPadOval")]
    assert pads[0]["size_x_nm"] == 2_400_000
    assert pads[0]["size_y_nm"] == 1_000_000
    assert pads[0]["corner_radius_nm"] == 200_000
    assert pads[1]["size_x_nm"] == 3_200_000
    assert pads[1]["size_y_nm"] == 1_500_000


def test_python_fab_view_handles_scaled_footprint_and_line_endings() -> None:
    from kicad_monkey.fab.view import _listed

    pcb = KiCadPcb.from_string(V11_PCB)
    fab = KiCadFabView(pcb)
    silk = fab.layer("TOPOVERLAY")
    fab_top = fab.layer("MECHANICAL1")
    cu_top = fab.layer("TOP")
    # Filled line endings emit planar regions on F.SilkS: square, arrow, circle, arc arrow, curve arrow, fp_line arrow, fp_curve arrow
    assert len(_listed(silk.areas)) >= 7
    assert len(_listed(silk.strokes)) >= 10
    # Non-uniform fp_circle + fp_arc tessellated into strokes on F.Fab
    assert len(_listed(fab_top.strokes)) >= 40
    # Scaled pads on F.Cu (lands carry conjugated pad sizes)
    lands = _listed(cu_top.lands)
    assert len(lands) == 2
    assert lands[0].shape.width == 2_400_000
    assert lands[0].shape.height == 1_000_000
    assert lands[1].shape.length == 3_200_000
    assert lands[1].shape.width == 1_500_000


def test_v11_sexp_roundtrip_and_schematic_symbol_ir_line_endings() -> None:
    pcb = KiCadPcb.from_string(V11_PCB)
    assert isinstance(pcb.footprints[1].fp_curves[0], FpCurve)
    assert pcb.footprints[1].fp_curves[0].end_shape == LineEnding(
        style=LineEndingStyle.ARROW, length=1.0, width=0.8
    )
    re_pcb = KiCadPcb.from_string(pcb.to_string())
    assert re_pcb.gr_lines[0].start_shape == LineEnding(
        style=LineEndingStyle.SQUARE, length=1.5, width=1.5
    )
    assert re_pcb.gr_lines[1].end_shape is not None
    assert re_pcb.gr_lines[1].end_shape.style == LineEndingStyle.ARROW_OPEN
    assert re_pcb.gr_lines[1].end_shape.stroke is not None
    assert re_pcb.gr_lines[1].end_shape.stroke.width == pytest.approx(0.3)

    sch = KiCadSchematic.from_text(V11_SCH)
    re_sch = KiCadSchematic.from_text(sch.to_text())
    assert re_sch.polylines[0].end_shape is not None
    assert re_sch.polylines[0].end_shape.style == LineEndingStyle.ARROW
    ir_sch = schematic_to_ir(re_sch)
    by_sch_uuid = {r.uuid: r for r in ir_sch.records}
    poly_rec = by_sch_uuid["10000000-0000-0000-0000-000000000002"]
    assert len(poly_rec.operations) == 3  # shortened body + square + arrow
    arc_rec = by_sch_uuid["10000000-0000-0000-0000-000000000003"]
    assert len(arc_rec.operations) == 2  # arc + arrow_open
    bez_rec = by_sch_uuid["10000000-0000-0000-0000-000000000004"]
    assert len(bez_rec.operations) == 3  # shortened bezier + circle + arrow

    lib = KiCadSymbolLib.from_text(V11_SYM)
    re_lib = KiCadSymbolLib.from_text(lib.to_text())
    ir_sym = lib_symbol_to_ir(re_lib.symbols[0])
    poly_ops = [
        op
        for rec in ir_sym.records
        for op in rec.operations
        if (op.kind.value if hasattr(op.kind, "value") else op.kind) == "PlotPoly"
    ]
    # polyline body + circle + arrow + arrow_open + square = at least 5 PlotPoly ops
    assert len(poly_ops) >= 5


def _parse_excellon_hits(text: str) -> tuple[list[float], list[tuple[float, float]], list[tuple[float, float, float, float]]]:
    import re

    tools: list[float] = []
    rounds: list[tuple[float, float]] = []
    slots: list[tuple[float, float, float, float]] = []
    for raw in text.splitlines():
        line = raw.strip()
        if m := re.match(r"^T\d+C([0-9.]+)$", line):
            tools.append(float(m.group(1)))
        elif m := re.match(r"^X(-?[0-9.]+)Y(-?[0-9.]+)G85X(-?[0-9.]+)Y(-?[0-9.]+)$", line):
            slots.append(tuple(float(g) for g in m.groups()))  # type: ignore[arg-type]
        elif m := re.match(r"^X(-?[0-9.]+)Y(-?[0-9.]+)$", line):
            rounds.append((float(m.group(1)), float(m.group(2))))
    return sorted(tools), sorted(rounds), sorted(slots)


def test_v11_line_endings_synthetic_case_gerbers_and_schematic() -> None:
    from kicad_monkey.testing import synthetics

    case_dir = synthetics.synthetic_case("pcb_fab", "v11_line_endings_copper_and_silk")
    pcb = KiCadPcb.from_file(case_dir / "input" / "v11_line_endings_copper_and_silk.kicad_pcb")
    gerbers = pcb.fab(stem="v11_le").to_gerbers()

    # Copper F.Cu & B.Cu, Solder Mask F.Mask, and Silkscreen F.SilkS & B.SilkS must emit filled G36 line-ending regions
    by_ext = {name.rsplit(".", 1)[-1].upper(): fobj.text for name, fobj in gerbers.items()}
    assert by_ext["GTL"].count("G36*") >= 8  # copper arrows/squares/circles + zone flood
    assert by_ext["GBL"].count("G36*") >= 3  # B.Cu gr_arc caps + B.Cu fp_line arrow
    assert by_ext["GTS"].count("G36*") >= 1  # F.Mask arrowhead opening
    assert by_ext["GTO"].count("G36*") >= 5  # F.SilkS line/curve/fp_arc arrows & caps
    assert by_ext["GBO"].count("G36*") >= 3  # B.SilkS gr_line + fp_line caps

    # Verify matching golden kicad-cli 10.99.0 reference_output also has G36 regions on copper & mask
    ref_gtl = (case_dir / "reference_output" / "v11_line_endings_copper_and_silk-F_Cu.gtl").read_text(encoding="utf-8")
    ref_gts = (case_dir / "reference_output" / "v11_line_endings_copper_and_silk-F_Mask.gts").read_text(encoding="utf-8")
    assert "G36*" in ref_gtl and "G36*" in ref_gts

    # Verify the companion v11 schematic in the same synthetic project lowers all 3 line-ending shapes
    sch = KiCadSchematic.from_text(
        (case_dir / "input" / "v11_line_endings_copper_and_silk.kicad_sch").read_text(encoding="utf-8")
    )
    ir_sch = schematic_to_ir(sch)
    by_uuid = {r.uuid: r for r in ir_sch.records}
    assert len(by_uuid["20000000-0000-0000-0000-000000000001"].operations) == 3
    assert len(by_uuid["20000000-0000-0000-0000-000000000002"].operations) == 2
    assert len(by_uuid["20000000-0000-0000-0000-000000000003"].operations) == 3


def test_v11_footprint_affine_synthetic_case_gerbers_and_drills() -> None:
    from kicad_monkey.testing import synthetics

    case_dir = synthetics.synthetic_case("pcb_fab", "v11_footprint_affine_transforms")
    pcb = KiCadPcb.from_file(case_dir / "input" / "v11_footprint_affine_transforms.kicad_pcb")
    fab = pcb.fab(stem="v11_aff")
    gerbers = fab.to_gerbers()
    by_ext = {name.rsplit(".", 1)[-1].upper(): fobj.text for name, fobj in gerbers.items()}

    # Back-flipped U3 roundrect paste pad preserves unscaled corner radius 0.225 - 0.04 = 0.185 mm (185000 nm)
    assert "I0J185000D01*" in by_ext["GBP"]
    ref_gbp = (case_dir / "reference_output" / "v11_footprint_affine_transforms-B_Paste.gbp").read_text(encoding="utf-8")
    assert "RoundRect,0.185000X" in ref_gbp

    # Front non-uniform U2 emits 3 filled silkscreen arrowheads (fp_line, elliptical fp_arc, fp_curve)
    assert by_ext["GTO"].count("G36*") >= 3
    # Non-uniform elliptical fp_arc arrowhead tip matches KiCad 10.99.0 to 1 nm
    ref_gto = (case_dir / "reference_output" / "v11_footprint_affine_transforms-F_Silkscreen.gto").read_text(encoding="utf-8")
    assert "X73160254Y-27330127" in ref_gto
    assert "X73160254Y-27330127" in by_ext["GTO"]

    # Compare every PTH & NPTH drill diameter, round hit, and G85 routed slot against kicad-cli 10.99.0 golden drills
    ref_pth = (case_dir / "reference_output" / "v11_footprint_affine_transforms-PTH.drl").read_text(encoding="utf-8")
    ref_npth = (case_dir / "reference_output" / "v11_footprint_affine_transforms-NPTH.drl").read_text(encoding="utf-8")
    k_tools, k_rounds, k_slots = _parse_excellon_hits(ref_pth + "\n" + ref_npth)

    py_drills_all = "\n".join(fobj.text for fobj in fab.to_nc_drill().values())
    p_tools, p_rounds, p_slots = _parse_excellon_hits(py_drills_all)

    assert len(p_tools) == len(k_tools) == 5
    for pt, kt in zip(p_tools, k_tools, strict=True):
        assert pt == pytest.approx(kt, abs=0.002)
    assert len(p_rounds) == len(k_rounds) == 3
    for pr, kr in zip(p_rounds, k_rounds, strict=True):
        assert pr == pytest.approx(kr, abs=0.002)
    assert len(p_slots) == len(k_slots) == 2
    for ps, ks in zip(p_slots, k_slots, strict=True):
        assert ps == pytest.approx(ks, abs=0.002)
