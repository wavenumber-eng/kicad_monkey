"""L0 tests for KiCad 11 live tables (stackup_table, drill_chart), drill_symbol_profile, and drill_map."""

from __future__ import annotations

import json

from kicad_monkey.contracts.generated import decode_board_plot_document_a0
from kicad_monkey.kicad_ir_to_svg import render_ir_to_svg
from kicad_monkey.kicad_pcb import KiCadPcb
from kicad_monkey.kicad_pcb_other import (
    DrillChart,
    DrillMap,
    DrillSymbolProfile,
    StackupTable,
)
from kicad_monkey.kicad_pcb_projection import KiCadPcbProjection
from kicad_monkey.kicad_pcb_to_ir import pcb_to_ir
from kicad_monkey.kicad_plotter_ir import KiCadPlotterOpKind
from kicad_monkey.kicad_sexpr import parse_sexp

RACK = {
    "id": "L0_081",
    "name": "v11_live_tables_and_drill_models",
    "level": "L0",
    "category": "foundation",
    "description": "KiCad 11 stackup_table, drill_chart, drill_symbol_profile, and drill_map models and table lowering",
}

V11_LIVE_TABLES_PCB = """(kicad_pcb
\t(version 20261123)
\t(generator "pcbnew")
\t(generator_version "10.99")
\t(general
\t\t(thickness 1.6)
\t\t(legacy_teardrops no)
\t)
\t(paper "A4")
\t(layers
\t\t(0 "F.Cu" signal)
\t\t(31 "B.Cu" signal)
\t\t(49 "F.Fab" user)
\t\t(44 "Edge.Cuts" user)
\t)
\t(setup
\t\t(drill_symbol_profile
\t\t\t(name "FabProfile")
\t\t\t(group_by size plating)
\t\t\t(default_marks shapes_only)
\t\t\t(size 1.8)
\t\t\t(width 0.12)
\t\t\t(freeze_assignments no)
\t\t\t(assignment (key "0.3mm_pth") (mark shape 0) (descr "0.3mm via"))
\t\t\t(assignment (key "0.8mm_npth") (mark letter "B"))
\t\t)
\t\t(pad_to_mask_clearance 0)
\t\t(allow_soldermask_bridges_in_footprints no)
\t)
\t(net 0 "")
\t(stackup_table
\t\t(uuid "11111111-1111-4111-8111-111111111111")
\t\t(locked yes)
\t\t(layer "F.Fab")
\t\t(units mm)
\t\t(precision 3)
\t\t(column (id layer) (name "Layer") (justify left) (width 15))
\t\t(column (id thickness) (name "Thickness") (justify right) (width 12) (hide yes))
\t\t(row_keys
\t\t\t(key 0 "F.Cu")
\t\t\t(key 1 "dielectric 1")
\t\t)
\t\t(column_count 2)
\t\t(border
\t\t\t(external yes)
\t\t\t(header yes)
\t\t\t(stroke (width 0.15) (type solid))
\t\t)
\t\t(separators
\t\t\t(rows yes)
\t\t\t(cols yes)
\t\t\t(stroke (width 0.15) (type solid))
\t\t)
\t\t(column_widths 15 12)
\t\t(row_heights 4 4)
\t\t(cells
\t\t\t(table_cell "Layer"
\t\t\t\t(start 10 10)
\t\t\t\t(end 25 14)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "11111111-1111-4111-8111-111111111101")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t\t(render_cache "Layer" 0 (polygon (pts (xy 10.5 11) (xy 11.5 11) (xy 11.5 12))))
\t\t\t)
\t\t\t(table_cell "Thickness"
\t\t\t\t(start 25 10)
\t\t\t\t(end 37 14)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "11111111-1111-4111-8111-111111111102")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t\t(render_cache "Thickness" 0 (polygon (pts (xy 25.5 11) (xy 26.5 11) (xy 26.5 12))))
\t\t\t)
\t\t\t(table_cell "F.Cu"
\t\t\t\t(start 10 14)
\t\t\t\t(end 25 18)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "11111111-1111-4111-8111-111111111103")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t\t(render_cache "F.Cu" 0 (polygon (pts (xy 10.5 15) (xy 11.5 15) (xy 11.5 16))))
\t\t\t)
\t\t\t(table_cell "0.035mm"
\t\t\t\t(start 25 14)
\t\t\t\t(end 37 18)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "11111111-1111-4111-8111-111111111104")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t\t(render_cache "0.035mm" 0 (polygon (pts (xy 25.5 15) (xy 26.5 15) (xy 26.5 16))))
\t\t\t)
\t\t)
\t\t(custom_property "Rev" "A")
\t)
\t(drill_chart
\t\t(uuid "22222222-2222-4222-8222-222222222222")
\t\t(layer "F.Fab")
\t\t(units mm)
\t\t(precision 2)
\t\t(column (id symbol) (name "Sym") (width 6))
\t\t(column (id diameter) (name "Dia") (width 12))
\t\t(row_keys
\t\t\t(key 1 "0.3mm_pth")
\t\t\t(key 2 "0.8mm_npth")
\t\t)
\t\t(filter
\t\t\t(plated yes)
\t\t\t(npth no)
\t\t\t(vias yes)
\t\t\t(slots yes)
\t\t\t(backdrill no)
\t\t\t(castellated no)
\t\t)
\t\t(totals yes)
\t\t(row_shapes
\t\t\t(column 0)
\t\t\t(shape 1 0)
\t\t\t(shape 2 1)
\t\t)
\t\t(column_count 2)
\t\t(border
\t\t\t(external yes)
\t\t\t(header yes)
\t\t\t(stroke (width 0.15) (type solid))
\t\t)
\t\t(separators
\t\t\t(rows yes)
\t\t\t(cols yes)
\t\t\t(stroke (width 0.15) (type solid))
\t\t)
\t\t(column_widths 6 12)
\t\t(row_heights 4 4 4)
\t\t(cells
\t\t\t(table_cell "Sym"
\t\t\t\t(start 50 10)
\t\t\t\t(end 56 14)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "22222222-2222-4222-8222-222222222201")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t\t(render_cache "Sym" 0 (polygon (pts (xy 50.5 11) (xy 51.5 11) (xy 51.5 12))))
\t\t\t)
\t\t\t(table_cell "Dia"
\t\t\t\t(start 56 10)
\t\t\t\t(end 68 14)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "22222222-2222-4222-8222-222222222202")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t\t(render_cache "Dia" 0 (polygon (pts (xy 56.5 11) (xy 57.5 11) (xy 57.5 12))))
\t\t\t)
\t\t\t(table_cell ""
\t\t\t\t(start 50 14)
\t\t\t\t(end 56 18)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "22222222-2222-4222-8222-222222222203")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t)
\t\t\t(table_cell "0.30mm"
\t\t\t\t(start 56 14)
\t\t\t\t(end 68 18)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "22222222-2222-4222-8222-222222222204")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t\t(render_cache "0.30mm" 0 (polygon (pts (xy 56.5 15) (xy 57.5 15) (xy 57.5 16))))
\t\t\t)
\t\t\t(table_cell ""
\t\t\t\t(start 50 18)
\t\t\t\t(end 56 22)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "22222222-2222-4222-8222-222222222205")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t)
\t\t\t(table_cell "0.80mm"
\t\t\t\t(start 56 18)
\t\t\t\t(end 68 22)
\t\t\t\t(margins 0.5 0.5 0.5 0.5)
\t\t\t\t(layer "F.Fab")
\t\t\t\t(uuid "22222222-2222-4222-8222-222222222206")
\t\t\t\t(effects (font (face "NoInstalledFont") (size 1 1) (thickness 0.15)))
\t\t\t\t(render_cache "0.80mm" 0 (polygon (pts (xy 56.5 19) (xy 57.5 19) (xy 57.5 20))))
\t\t\t)
\t\t)
\t\t(custom_property "Owner" "Fab")
\t)
\t(drill_map
\t\t(uuid "33333333-3333-4333-8333-333333333333")
\t\t(locked yes)
\t\t(layer "F.Fab")
\t\t(offset 80 10)
\t\t(size 1.5)
\t\t(span all)
\t\t(outline_slots yes)
\t\t(guide_cross no)
\t\t(custom_property "View" "All")
\t)
\t(drill_map
\t\t(uuid "44444444-4444-4444-8444-444444444444")
\t\t(layer "F.Fab")
\t\t(offset 120 10)
\t\t(size 2.0)
\t\t(span "F.Cu" "B.Cu" backdrill npth)
\t\t(outline_slots no)
\t\t(guide_cross yes)
\t)
)
"""


def test_v11_live_tables_and_drill_models_round_trip() -> None:
    pcb = KiCadPcb.from_sexp(parse_sexp(V11_LIVE_TABLES_PCB))

    assert pcb.unknown_elements == []

    # setup.drill_symbol_profile
    profile = pcb.drill_symbol_profile
    assert isinstance(profile, DrillSymbolProfile)
    assert profile.name == "FabProfile"
    assert profile.default_marks == "shapes_only"
    assert profile.size == 1.8
    assert profile.width == 0.12
    assert profile.freeze_assignments is False
    assert profile.group_by == ["size", "plating"]
    assert len(profile.assignments) == 2
    assert profile.assignments[0].key == "0.3mm_pth"
    assert profile.assignments[0].mark_mode == "shape"
    assert profile.assignments[0].shape_index == 0
    assert profile.assignments[0].descr == "0.3mm via"
    assert profile.assignments[1].key == "0.8mm_npth"
    assert profile.assignments[1].mark_mode == "letter"
    assert profile.assignments[1].letter == "B"

    # stackup_table
    assert len(pcb.stackup_tables) == 1
    st = pcb.stackup_tables[0]
    assert isinstance(st, StackupTable)
    assert st.uuid == "11111111-1111-4111-8111-111111111111"
    assert st.locked is True
    assert st.layer == "F.Fab"
    assert st.units == "mm"
    assert st.precision == 3
    assert len(st.columns) == 2
    assert st.columns[0].id == "layer"
    assert st.columns[0].name == "Layer"
    assert st.columns[0].justify == "left"
    assert st.columns[0].width == 15.0
    assert st.columns[0].hide is False
    assert st.columns[1].id == "thickness"
    assert st.columns[1].hide is True
    assert st.row_keys == [(0, "F.Cu"), (1, "dielectric 1")]
    assert st.column_count == 2
    assert len(st.cells) == 4
    assert st.custom_properties == {"Rev": "A"}

    # drill_chart
    assert len(pcb.drill_charts) == 1
    dc = pcb.drill_charts[0]
    assert isinstance(dc, DrillChart)
    assert dc.uuid == "22222222-2222-4222-8222-222222222222"
    assert dc.units == "mm"
    assert dc.precision == 2
    assert dc.filter is not None
    assert dc.filter.plated is True
    assert dc.filter.npth is False
    assert dc.filter.vias is True
    assert dc.filter.slots is True
    assert dc.filter.backdrill is False
    assert dc.filter.castellated is False
    assert dc.totals is True
    assert dc.symbol_column == 0
    assert dc.row_shapes == [(1, 0), (2, 1)]
    assert len(dc.cells) == 6
    assert dc.custom_properties == {"Owner": "Fab"}

    # drill_map (object model only)
    assert len(pcb.drill_maps) == 2
    dm_all, dm_span = pcb.drill_maps
    assert isinstance(dm_all, DrillMap)
    assert dm_all.uuid == "33333333-3333-4333-8333-333333333333"
    assert dm_all.locked is True
    assert dm_all.layer == "F.Fab"
    assert (dm_all.offset_x, dm_all.offset_y) == (80.0, 10.0)
    assert dm_all.size == 1.5
    assert dm_all.span_all is True
    assert dm_all.outline_slots is True
    assert dm_all.guide_cross is False
    assert dm_all.custom_properties == {"View": "All"}

    assert dm_span.span_all is False
    assert (dm_span.span_start, dm_span.span_end) == ("F.Cu", "B.Cu")
    assert dm_span.span_backdrill is True
    assert dm_span.span_npth is True
    assert dm_span.outline_slots is False
    assert dm_span.guide_cross is True

    # Projection API parity
    proj = KiCadPcbProjection(source_text=V11_LIVE_TABLES_PCB)
    assert proj.unknown_elements() == []
    assert proj.drill_symbol_profile() is not None
    assert proj.drill_symbol_profile().size == 1.8
    assert len(proj.stackup_tables()) == 1
    assert len(proj.drill_charts()) == 1
    assert len(proj.drill_maps()) == 2

    # Round-trip preservation
    emitted_sexp = pcb.to_sexp()
    rt = KiCadPcb.from_sexp(emitted_sexp)
    assert rt.to_sexp() == emitted_sexp
    assert len(rt.stackup_tables) == 1
    assert len(rt.drill_charts) == 1
    assert len(rt.drill_maps) == 2
    assert rt.drill_symbol_profile is not None
    assert rt.drill_symbol_profile.assignments[0].shape_index == 0
    assert rt.drill_charts[0].row_shapes == [(1, 0), (2, 1)]


def test_v11_stackup_table_and_drill_chart_lower_to_ir_while_drill_map_is_skipped() -> None:
    pcb = KiCadPcb.from_sexp(parse_sexp(V11_LIVE_TABLES_PCB))
    doc = pcb_to_ir(pcb, document_id="v11-live-tables")

    # Contract validation must pass cleanly
    decode_board_plot_document_a0(json.dumps(doc.to_dict()).encode("utf-8"))

    table_records = [r for r in doc.records if r.kind == "table"]
    assert len(table_records) == 2

    # First is stackup_table, second is drill_chart
    st_rec, dc_rec = table_records
    st_texts = [op.payload["text"] for op in st_rec.operations if op.kind == KiCadPlotterOpKind.TEXT]
    assert "Layer" in st_texts
    assert "0.035mm" in st_texts

    dc_texts = [op.payload["text"] for op in dc_rec.operations if op.kind == KiCadPlotterOpKind.TEXT]
    assert "0.30mm" in dc_texts
    assert "0.80mm" in dc_texts

    # Verify drill_chart emits Phase-1 marker thick_segments before any text op
    first_text_idx = next(i for i, op in enumerate(dc_rec.operations) if op.kind == KiCadPlotterOpKind.TEXT)
    assert all(op.kind == KiCadPlotterOpKind.THICK_SEGMENT for op in dc_rec.operations[:first_text_idx])

    # Compare against the same drill_chart with row_shapes cleared:
    # shape 0 (X) = 2 segments, shape 1 (O circle) = 16 segments => +18 segments
    pcb_no_shapes = KiCadPcb.from_sexp(parse_sexp(V11_LIVE_TABLES_PCB))
    pcb_no_shapes.drill_charts[0].row_shapes = []
    doc_no_shapes = pcb_to_ir(pcb_no_shapes, document_id="v11-live-tables-no-shapes")
    dc_rec_no_shapes = [r for r in doc_no_shapes.records if r.kind == "table"][1]
    seg_with = sum(1 for op in dc_rec.operations if op.kind == KiCadPlotterOpKind.THICK_SEGMENT)
    seg_without = sum(1 for op in dc_rec_no_shapes.operations if op.kind == KiCadPlotterOpKind.THICK_SEGMENT)
    assert seg_with - seg_without == 18

    # SVG rendering succeeds with both tables drawn
    svg = render_ir_to_svg(doc)
    assert "<svg" in svg
    assert "0.035 mm" in svg or "<path" in svg or "<line" in svg

    # Explicit scope check: a board with ONLY drill_map emits zero plot records
    drill_map_only = """(kicad_pcb
\t(version 20261123)
\t(generator "pcbnew")
\t(layers (0 "F.Cu" signal) (31 "B.Cu" signal) (49 "F.Fab" user))
\t(drill_map
\t\t(uuid "55555555-5555-4555-8555-555555555555")
\t\t(layer "F.Fab")
\t\t(offset 10 10)
\t\t(size 1.5)
\t\t(span all)
\t\t(outline_slots yes)
\t\t(guide_cross yes)
\t)
)
"""
    dm_pcb = KiCadPcb.from_sexp(parse_sexp(drill_map_only))
    assert len(dm_pcb.drill_maps) == 1
    dm_doc = pcb_to_ir(dm_pcb, document_id="drill-map-only")
    assert dm_doc.records == []
