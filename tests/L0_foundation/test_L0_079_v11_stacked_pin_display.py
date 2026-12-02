"""L0 tests for KiCad v11 stacked pin number_display and stack_icon_on_name rendering (20261123)."""

from __future__ import annotations

import json

from kicad_monkey.contracts import (
    decode_schematic_plot_document_a0,
    validate_schematic_plot_document_a0,
)
from kicad_monkey.kicad_ir_to_svg import render_ir_to_svg
from kicad_monkey.kicad_lib_symbol_to_ir import lib_symbol_to_ir
from kicad_monkey.kicad_pin_maps import (
    format_stacked_pin_display,
    str_num_cmp,
    summarize_stacked_pin_for_display,
    summarize_stacked_pin_notation,
)
from kicad_monkey.kicad_schematic import KiCadSchematic
from kicad_monkey.kicad_schematic_to_ir import schematic_to_ir


def test_v11_stacked_pin_natural_sort_and_summary() -> None:
    assert str_num_cmp("2", "10") < 0
    assert str_num_cmp("A2", "A10") < 0
    assert str_num_cmp("A10", "B1") < 0

    assert summarize_stacked_pin_notation("[10,2-5]") == ("2", 5, True)
    assert summarize_stacked_pin_notation("[B10,A3,A2]") == ("A2", 3, True)
    assert summarize_stacked_pin_notation("[A\\-1,A\\-2]") == ("A-1", 2, True)
    assert summarize_stacked_pin_notation("[bad-range-9-1]")[2] is False

    assert format_stacked_pin_display("[10,2-5]", "all") == "[10,2-5]"
    assert format_stacked_pin_display("[10,2-5]", "first") == "2"
    assert summarize_stacked_pin_for_display("[10,2-5]", "first_and_icon") == ("2", "")
    assert summarize_stacked_pin_for_display("[10,2-5]", "first_and_count") == ("2", "5")
    assert summarize_stacked_pin_for_display("[10,2-5]", "icon_only") == ("", "")
    # Single-pin bracket does not qualify for summary icon
    assert summarize_stacked_pin_for_display("[1]", "first_and_count") is None


def test_v11_stacked_pin_display_modes_in_symbol_and_schematic_ir_and_svg() -> None:
    sch_text = """(kicad_sch
\t(version 20261123)
\t(generator "eeschema")
\t(generator_version "10.99")
\t(uuid "00000000-0000-4000-8000-000000000400")
\t(paper "A4")
\t(lib_symbols
\t\t(symbol "Demo:StackModes"
\t\t\t(pin_names (offset 1.016))
\t\t\t(exclude_from_sim no)
\t\t\t(in_bom yes)
\t\t\t(on_board yes)
\t\t\t(property "Reference" "U" (at 0 0 0) (effects (font (size 1.27 1.27))))
\t\t\t(property "Value" "StackModes" (at 0 0 0) (effects (font (size 1.27 1.27))))
\t\t\t(symbol "StackModes_1_1"
\t\t\t\t(rectangle (start -5.08 10.16) (end 5.08 -10.16) (stroke (width 0.254) (type default)) (fill (type background)))
\t\t\t\t(pin passive line (at -7.62 7.62 0) (length 2.54) (name "ALL" (effects (font (size 1.27 1.27)))) (number "[10,2,3]" (effects (font (size 1.27 1.27)))) (number_display all))
\t\t\t\t(pin passive line (at -7.62 5.08 0) (length 2.54) (name "FIRST" (effects (font (size 1.27 1.27)))) (number "[10,2,3]" (effects (font (size 1.27 1.27)))) (number_display first))
\t\t\t\t(pin passive line (at -7.62 2.54 0) (length 2.54) (name "ICON" (effects (font (size 1.27 1.27)))) (number "[10,2,3]" (effects (font (size 1.27 1.27)))) (number_display first_and_icon))
\t\t\t\t(pin passive line (at -7.62 0 0) (length 2.54) (name "COUNT" (effects (font (size 1.27 1.27)))) (number "[10,2-5]" (effects (font (size 1.27 1.27)))) (number_display first_and_count))
\t\t\t\t(pin passive line (at -7.62 -2.54 0) (length 2.54) (name "ONLY" (effects (font (size 1.27 1.27)))) (number "[10,2,3]" (effects (font (size 1.27 1.27)))) (number_display icon_only) (stack_icon_on_name yes))
\t\t\t)
\t\t)
\t)
\t(symbol (lib_id "Demo:StackModes") (at 60 50 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (uuid "00000000-0000-4000-8000-000000000401")
\t\t(property "Reference" "U1" (at 60 35 0) (effects (font (size 1.27 1.27))))
\t\t(property "Value" "StackModes" (at 60 65 0) (effects (font (size 1.27 1.27))))
\t)
\t(sheet_instances (path "/" (page "1")))
)
"""
    sch = KiCadSchematic.from_text(sch_text)

    # 1. Standalone symbol IR
    lib_sym = sch.lib_symbols[0]
    sym_ir = lib_symbol_to_ir(lib_sym)
    sym_ops = [op for rec in sym_ir.records for op in rec.operations]
    sym_texts = [op.payload["text"] for op in sym_ops if op.kind.value == "Text"]
    assert "[10,2,3]" in sym_texts  # all
    assert sym_texts.count("2") == 3  # first, first_and_icon, first_and_count
    assert "5" in sym_texts  # first_and_count subscript count
    # 3 number icons (first_and_icon, first_and_count, icon_only) + 1 name icon (ONLY) = 12 filled rects
    # (plus 1 body rect = 13 total Rect ops, 12 with width_nm == 0 and fill_color set)
    icon_rects = [
        op
        for op in sym_ops
        if op.kind.value == "Rect" and op.payload.get("fill") == "FILLED_SHAPE"
    ]
    assert len(icon_rects) == 12
    assert sum(1 for r in icon_rects if r.payload.get("fill_color") == "#A90000FF") == 9
    assert sum(1 for r in icon_rects if r.payload.get("fill_color") == "#006464FF") == 3

    # 2. Schematic IR + contract validation + SVG
    sch_ir = schematic_to_ir(sch)
    validate_schematic_plot_document_a0(
        decode_schematic_plot_document_a0(json.dumps(sch_ir.to_dict()).encode("utf-8"))
    )
    sym_rec = [r for r in sch_ir.records if r.kind == "symbol_instance"][0]
    sch_texts = [op.payload["text"] for op in sym_rec.operations if op.kind.value == "Text"]
    assert "[10,2,3]" in sch_texts
    assert sch_texts.count("2") == 3
    assert "5" in sch_texts
    sch_icon_rects = [
        op
        for op in sym_rec.operations
        if op.kind.value == "Rect" and op.payload.get("fill") == "FILLED_SHAPE"
    ]
    assert len(sch_icon_rects) == 12
    # Each horizontal icon bar has width = 1.016 mm (1_016_000 nm) and height = 158_750 nm
    for rect in sch_icon_rects:
        assert rect.payload["x2"] - rect.payload["x1"] == 1_016_000
        assert rect.payload["y2"] - rect.payload["y1"] == 158_750

    svg = render_ir_to_svg(sch_ir)
    assert 'width="1.016"' in svg or 'width="1.0160' in svg
