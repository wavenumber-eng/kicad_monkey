"""Tests for KiCad v11 ellipses, elliptical arcs, bold 1.6x stroke multiplier,
image rotate/opacity, table_cell knockout, and 20260803 filled-polyline fixup."""

from __future__ import annotations

import json
import pytest

from kicad_monkey import KiCadFootprint, KiCadPcb, KiCadSchematic, KiCadSymbolLib
from kicad_monkey.contracts.generated import (
    decode_board_plot_document_a0,
    decode_schematic_plot_document_a0,
)
from kicad_monkey.fab import KiCadFabView
from kicad_monkey.kicad_diagnostics import effective_uuid_text
from kicad_monkey.kicad_footprint_to_ir import footprint_to_ir
from kicad_monkey.kicad_lib_symbol_to_ir import lib_symbol_to_ir
from kicad_monkey.kicad_line_ending import LineEndingStyle
from kicad_monkey.kicad_pcb_to_ir import pcb_to_ir
from kicad_monkey.kicad_schematic_to_ir import schematic_to_ir


V11_PCB_GRAPHICS = """(kicad_pcb
\t(version 20261031)
\t(generator "pcbnew")
\t(generator_version "11.0")
\t(general (thickness 1.6))
\t(layers
\t\t(0 "F.Cu" signal)
\t\t(2 "B.Cu" signal)
\t\t(9 "F.SilkS" user "F.Silkscreen")
\t\t(25 "Edge.Cuts" user)
\t)
\t(net 0 "")
\t(gr_rect (start 0 0) (end 40 30) (stroke (width 0.1) (type solid)) (fill no) (layer "Edge.Cuts"))
\t(gr_ellipse
\t\t(center 10 10)
\t\t(major_radius 5)
\t\t(minor_radius 2.5)
\t\t(rotation_angle 30)
\t\t(stroke (width 0.2) (type solid))
\t\t(fill yes)
\t\t(layer "F.Cu")
\t\t(uuid "e0000000-0000-0000-0000-000000000001")
\t)
\t(gr_ellipse_arc
\t\t(center 25 10)
\t\t(major_radius 6)
\t\t(minor_radius 3)
\t\t(rotation_angle 15)
\t\t(start_angle 0)
\t\t(end_angle 180)
\t\t(stroke (width 0.25) (type solid))
\t\t(start_shape arrow (length 1.2) (width 0.8))
\t\t(end_shape circle (length 0.8) (width 0.8))
\t\t(layer "F.SilkS")
\t\t(uuid "e0000000-0000-0000-0000-000000000002")
\t)
\t(gr_text "BOLD_STROKE"
\t\t(at 10 22 0)
\t\t(layer "F.SilkS")
\t\t(uuid "e0000000-0000-0000-0000-000000000003")
\t\t(effects (font (size 2 2) (thickness 0.2) (bold yes)))
\t)
\t(gr_text "BOLD_TTF"
\t\t(at 25 22 0)
\t\t(layer "F.SilkS")
\t\t(uuid "e0000000-0000-0000-0000-000000000004")
\t\t(effects (font (face "Arial") (size 2 2) (thickness 0.2) (bold yes)))
\t)
\t(image
\t\t(at 30 20)
\t\t(scale 1.5)
\t\t(rotate 90)
\t\t(opacity 0.5)
\t\t(layer "F.SilkS")
\t\t(uuid "e0000000-0000-0000-0000-000000000005")
\t\t(data "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
\t)
\t(table
\t\t(column_count 1)
\t\t(border (external yes) (header no) (stroke (width 0.15) (type solid)))
\t\t(separators (rows no) (cols no) (stroke (width 0.15) (type solid)))
\t\t(column_widths 10)
\t\t(row_heights 4)
\t\t(cells
\t\t\t(table_cell "K"
\t\t\t\t(start 2 24)
\t\t\t\t(end 12 28)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(span 1 1)
\t\t\t\t(layer "F.SilkS")
\t\t\t\t(knockout yes)
\t\t\t\t(uuid "e0000000-0000-0000-0000-000000000006")
\t\t\t\t(effects (font (size 1 1) (thickness 0.15)))
\t\t\t)
\t\t)
\t)
\t(footprint "TestLib:EllipseFP"
\t\t(layer "F.Cu")
\t\t(uuid "e0000000-0000-0000-0000-000000000007")
\t\t(at 15 15)
\t\t(scale 2 1)
\t\t(property "Reference" "U1" (at 0 -4 0) (layer "F.SilkS") (uuid "e0000000-0000-0000-0000-000000000008") (effects (font (size 1 1) (thickness 0.15))))
\t\t(property "Value" "VAL" (at 0 4 0) (layer "F.Fab") (uuid "e0000000-0000-0000-0000-000000000009") (effects (font (size 1 1) (thickness 0.15))))
\t\t(fp_ellipse
\t\t\t(center 0 0)
\t\t\t(major_radius 2)
\t\t\t(minor_radius 1)
\t\t\t(rotation_angle 0)
\t\t\t(stroke (width 0.15) (type solid))
\t\t\t(fill no)
\t\t\t(layer "F.SilkS")
\t\t\t(uuid "e0000000-0000-0000-0000-000000000010")
\t\t)
\t\t(fp_ellipse_arc
\t\t\t(center 0 0)
\t\t\t(major_radius 3)
\t\t\t(minor_radius 1.5)
\t\t\t(rotation_angle 0)
\t\t\t(start_angle 0)
\t\t\t(end_angle 180)
\t\t\t(stroke (width 0.15) (type solid))
\t\t\t(end_shape arrow (length 0.8) (width 0.6))
\t\t\t(layer "F.SilkS")
\t\t\t(uuid "e0000000-0000-0000-0000-000000000011")
\t\t)
\t)
)
"""

V11_SCH_GRAPHICS = """(kicad_sch
\t(version 20261130)
\t(generator "eeschema")
\t(generator_version "11.0")
\t(uuid "f0000000-0000-0000-0000-000000000001")
\t(paper "A4")
\t(lib_symbols
\t\t(symbol "Test:EllSym"
\t\t\t(property "Reference" "U" (at 0 5 0) (effects (font (size 1.27 1.27))))
\t\t\t(property "Value" "EllSym" (at 0 -5 0) (effects (font (size 1.27 1.27))))
\t\t\t(symbol "EllSym_0_1"
\t\t\t\t(ellipse
\t\t\t\t\t(center 0 2.54)
\t\t\t\t\t(major_radius 3.81)
\t\t\t\t\t(minor_radius 1.27)
\t\t\t\t\t(rotation_angle 30)
\t\t\t\t\t(stroke (width 0.254) (type default))
\t\t\t\t\t(fill (type background))
\t\t\t\t)
\t\t\t\t(ellipse_arc
\t\t\t\t\t(center 0 0)
\t\t\t\t\t(major_radius 2.54)
\t\t\t\t\t(minor_radius 1.27)
\t\t\t\t\t(rotation_angle 0)
\t\t\t\t\t(start_angle 0)
\t\t\t\t\t(end_angle 180)
\t\t\t\t\t(stroke (width 0.254) (type default))
\t\t\t\t\t(start_shape arrow (length 1.0) (width 0.8))
\t\t\t\t\t(fill (type none))
\t\t\t\t)
\t\t\t\t(polyline
\t\t\t\t\t(pts (xy 0 0) (xy 2 0) (xy 2 2) (xy 2 2))
\t\t\t\t\t(stroke (width 0.254) (type default))
\t\t\t\t\t(fill (type outline))
\t\t\t\t)
\t\t\t)
\t\t)
\t)
\t(ellipse
\t\t(center 50 40)
\t\t(major_radius 10)
\t\t(minor_radius 5)
\t\t(rotation_angle 20)
\t\t(stroke (width 0.254) (type solid))
\t\t(fill (type none))
\t\t(uuid "f0000000-0000-0000-0000-000000000002")
\t)
\t(ellipse_arc
\t\t(center 80 40)
\t\t(major_radius 10)
\t\t(minor_radius 5)
\t\t(rotation_angle 0)
\t\t(start_angle 0)
\t\t(end_angle 180)
\t\t(stroke (width 0.254) (type solid))
\t\t(end_shape arrow (length 1.5) (width 1.0))
\t\t(fill (type none))
\t\t(uuid "f0000000-0000-0000-0000-000000000002")
\t)
\t(polyline
\t\t(pts (xy 10 10) (xy 20 10) (xy 20 20) (xy 20 20))
\t\t(stroke (width 0.254) (type solid))
\t\t(fill (type outline))
\t\t(uuid "f0000000-0000-0000-0000-000000000003")
\t)
\t(text "BOLD_V11"
\t\t(at 40 70 0)
\t\t(effects (font (size 2 2) (thickness 0.2) (bold yes)))
\t\t(uuid "f0000000-0000-0000-0000-000000000004")
\t)
\t(image
\t\t(at 100 60)
\t\t(scale 1)
\t\t(rotate 45)
\t\t(opacity 0.75)
\t\t(uuid "f0000000-0000-0000-0000-000000000005")
\t\t(data "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
\t)
)
"""


def test_v11_pcb_ellipses_image_knockout_and_bold_1_6x() -> None:
    pcb = KiCadPcb.from_string(V11_PCB_GRAPHICS)
    assert len(pcb.gr_ellipses) == 1
    assert len(pcb.gr_ellipse_arcs) == 1
    assert pcb.gr_ellipse_arcs[0].start_shape is not None
    assert pcb.gr_ellipse_arcs[0].start_shape.style == LineEndingStyle.ARROW
    assert pcb.images[0].rotate == pytest.approx(90.0)
    assert pcb.images[0].opacity == pytest.approx(0.5)
    assert pcb.tables[0].cells[0].knockout is True
    assert len(pcb.footprints[0].fp_ellipses) == 1
    assert len(pcb.footprints[0].fp_ellipse_arcs) == 1

    # Round-trip preserves all v11 fields
    rt = KiCadPcb.from_string(pcb.to_string())
    assert len(rt.gr_ellipses) == 1
    assert len(rt.gr_ellipse_arcs) == 1
    assert rt.images[0].rotate == pytest.approx(90.0)
    assert rt.images[0].opacity == pytest.approx(0.5)
    assert rt.tables[0].cells[0].knockout is True
    assert len(rt.footprints[0].fp_ellipses) == 1
    assert len(rt.footprints[0].fp_ellipse_arcs) == 1

    # Plotter IR is contract-valid AND applies bold 1.6x to stroke font only
    ir = pcb_to_ir(rt, document_id="v11_test")
    decode_board_plot_document_a0(json.dumps(ir.to_dict()).encode("utf-8"))
    by_uuid = {r.uuid: r for r in ir.records if r.uuid}
    assert len(by_uuid["e0000000-0000-0000-0000-000000000001"].operations) == 1
    assert len(by_uuid["e0000000-0000-0000-0000-000000000002"].operations) == 3  # arc + 2 endings
    stroke_txt = by_uuid["e0000000-0000-0000-0000-000000000003"].operations[0]
    ttf_txt = by_uuid["e0000000-0000-0000-0000-000000000004"].operations[0]
    assert stroke_txt.payload["pen_width_nm"] == 320_000  # 0.2 * 1.6 = 0.32mm
    assert ttf_txt.payload["pen_width_nm"] == 200_000  # TTF not scaled

    # Pre-20260826 PCB does NOT apply 1.6x multiplier
    old_pcb = KiCadPcb.from_string(V11_PCB_GRAPHICS.replace("20261031", "20260101"))
    old_ir = pcb_to_ir(old_pcb)
    old_by_uuid = {r.uuid: r for r in old_ir.records if r.uuid}
    assert old_by_uuid["e0000000-0000-0000-0000-000000000003"].operations[0].payload["pen_width_nm"] == 200_000

    # FabView emits filled copper ellipse region + silkscreen ellipse arc & arrows + bold 1.6x text
    fab = KiCadFabView(rt)
    fcu = fab.layer("TOP")
    assert len(fcu.areas) >= 1
    silk = fab.layer("TOPOVERLAY")
    assert len(silk.areas) >= 3  # 2 gr_ellipse_arc endings + 1 fp_ellipse_arc ending
    assert any(s.shape.width == 320_000 for s in silk.strokes)


def test_v11_sch_and_sym_ellipses_polyline_fixup_image_and_bold_1_6x() -> None:
    # Repeated UUID on ellipse_arc must NOT be incremented (matches KiCad parseEllipseBody)
    _, repeats = effective_uuid_text(V11_SCH_GRAPHICS)
    assert repeats == []

    sch = KiCadSchematic.from_text(V11_SCH_GRAPHICS)
    assert len(sch.ellipses) == 1
    assert len(sch.ellipse_arcs) == 1
    assert sch.ellipse_arcs[0].end_shape is not None
    assert sch.images[0].rotate == pytest.approx(45.0)
    assert sch.images[0].opacity == pytest.approx(0.75)

    rt = KiCadSchematic.from_text(sch.to_text())
    assert len(rt.ellipses) == 1
    assert len(rt.ellipse_arcs) == 1
    assert rt.images[0].rotate == pytest.approx(45.0)
    assert rt.images[0].opacity == pytest.approx(0.75)

    ir = schematic_to_ir(rt)
    by_uuid = {r.uuid: r for r in ir.records if r.uuid}
    # Ellipse + ellipse_arc (arc + end arrow) both emitted
    ell_records = [r for r in ir.records if r.uuid == "f0000000-0000-0000-0000-000000000002"]
    assert len(ell_records) == 2
    assert len(ell_records[0].operations) == 1
    assert len(ell_records[1].operations) == 2
    # Pure ellipse (without v11 line endings) passes A0 SchematicPlotDocument contract
    sch_no_endings = KiCadSchematic.from_text(
        V11_SCH_GRAPHICS.replace('\t\t(end_shape arrow (length 1.5) (width 1.0))\n', "")
    )
    decode_schematic_plot_document_a0(json.dumps(schematic_to_ir(sch_no_endings).to_dict()).encode("utf-8"))
    # 20260803 filled-polyline fixup: last point replaced with first point (10mm, 10mm)
    poly_pts = by_uuid["f0000000-0000-0000-0000-000000000003"].operations[0].payload["points"]
    assert poly_pts[-1] == poly_pts[0]
    # 20260826 bold 1.6x stroke text in schematic
    txt_op = by_uuid["f0000000-0000-0000-0000-000000000004"].operations[0]
    assert txt_op.payload["pen_width_nm"] == 320_000

    # Pre-20260826 schematic keeps 0.2mm
    old_sch = KiCadSchematic.from_text(V11_SCH_GRAPHICS.replace("20261130", "20250114"))
    old_ir = schematic_to_ir(old_sch)
    old_by_uuid = {r.uuid: r for r in old_ir.records if r.uuid}
    assert old_by_uuid["f0000000-0000-0000-0000-000000000004"].operations[0].payload["pen_width_nm"] == 200_000

    # Standalone symbol library ellipse + ellipse_arc (with Y-up center negation)
    sym_text = """(kicad_symbol_lib (version 20261130) (generator "kicad_symbol_editor")
\t(symbol "Test:EllSym"
\t\t(property "Reference" "U" (at 0 5 0) (effects (font (size 1.27 1.27))))
\t\t(property "Value" "EllSym" (at 0 -5 0) (effects (font (size 1.27 1.27))))
\t\t(symbol "EllSym_0_1"
\t\t\t(ellipse (center 0 2.54) (major_radius 3.81) (minor_radius 1.27) (rotation_angle 30) (stroke (width 0.254) (type default)) (fill (type none)))
\t\t\t(ellipse_arc (center 0 0) (major_radius 2.54) (minor_radius 1.27) (rotation_angle 0) (start_angle 0) (end_angle 180) (stroke (width 0.254) (type default)) (start_shape arrow (length 1.0) (width 0.8)) (fill (type none)))
\t\t)
\t)
)"""
    lib = KiCadSymbolLib.from_text(sym_text)
    sym = lib.symbols[0]
    assert len(sym.subsymbols[0].ellipses) == 1
    assert len(sym.subsymbols[0].ellipse_arcs) == 1
    sym_ir = lib_symbol_to_ir(sym, file_version=lib.version)
    sub_ops = sym_ir.records[1].operations
    # Ellipse center Y=+2.54 in symbol Y-up becomes Y=-2.54mm (-2_540_000 nm) in IR Y-down
    el_pts = sub_ops[0].payload["points"]
    avg_y = sum(p[1] for p in el_pts[:-1]) / (len(el_pts) - 1)
    assert avg_y == pytest.approx(-2_540_000.0, abs=50_000.0)
    # Ellipse + ellipse_arc body + start arrow = 3 ops
    assert len(sub_ops) == 3

    # Standalone footprint ellipse + bold 1.6x
    fp_text = """(footprint "EllMod" (version 20261031) (generator "pcbnew") (layer "F.Cu")
\t(fp_ellipse (center 0 0) (major_radius 3) (minor_radius 1.5) (rotation_angle 0) (stroke (width 0.15) (type solid)) (fill no) (layer "F.SilkS"))
\t(fp_text user "B" (at 0 0) (layer "F.SilkS") (effects (font (size 2 2) (thickness 0.2) (bold yes))))
)"""
    fp = KiCadFootprint.from_string(fp_text)
    fp_ir = footprint_to_ir(fp)
    text_ops = [op for op in fp_ir.records[0].operations if op.kind.value == "Text"]
    assert text_ops[0].payload["pen_width_nm"] == 320_000
