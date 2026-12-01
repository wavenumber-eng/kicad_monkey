"""Cruncher consumes public PCB-owner facts without changing its actual Source."""
import copy

from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb, effective_pcb_shape_arc_geometry, pcb_shape_arc_input_points


def test_actual_source_arc_public_owner_facts_and_svg_are_preserved():
    board = KiCadPcb.from_string('''(kicad_pcb (version 20241229)
      (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (5 "F.SilkS" user))
      (gr_arc (start 1 0) (mid 0 1) (end -1 0)
        (stroke (width .12) (type solid)) (layer "F.SilkS")))''')
    before = copy.deepcopy(board.__dict__)
    arc = board.gr_arcs[0]
    assert pcb_shape_arc_input_points((arc.start_x, arc.start_y),
        (arc.mid_x, arc.mid_y), (arc.end_x, arc.end_y)) == (
        (1000000, 0), (0, 1000000), (-1000000, 0))
    facts = effective_pcb_shape_arc_geometry(
        (arc.start_x, arc.start_y), (arc.mid_x, arc.mid_y), (arc.end_x, arc.end_y))
    assert facts[3] == (0, 0) and facts[4] == 1_000_000 and facts[7] == 180
    svg = render_pcb_svg_composition(board, ["F.SilkS"], styles={},
        group_id="pcb-owner-arc", config=_PcbSvgConfig()).svg_text
    assert "<path" in svg
    assert board.__dict__ == before
