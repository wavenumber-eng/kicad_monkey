"""Actual Cruncher reads an unchanged Source with optional authored grid datum."""

import copy

from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb


def test_grid_origin_public_reader_survives_source_write_parse_and_actual_svg():
    source = KiCadPcb.from_string('''(kicad_pcb (version 20241229)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user))
      (setup (grid_origin 9 8) (grid_origin 0 0))
      (gr_line (start 0 0) (end 1 1) (stroke (width .12) (type solid)) (layer "F.SilkS")))''')
    before = copy.deepcopy(source.__dict__)
    assert source.grid_origin_mm == (0.0, 0.0)
    parsed = KiCadPcb.from_string(source.to_string())
    assert parsed.grid_origin_mm == source.grid_origin_mm
    artifact = render_pcb_svg_composition(parsed, ["F.SilkS"], styles={},
        group_id="grid-source", config=_PcbSvgConfig())
    assert "<path" in artifact.svg_text or "<line" in artifact.svg_text
    assert source.__dict__ == before
