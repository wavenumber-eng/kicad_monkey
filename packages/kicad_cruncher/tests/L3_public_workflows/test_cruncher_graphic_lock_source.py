"""Actual Cruncher geometry consumes an unchanged locked Source footprint."""

import copy

from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_graphic_source import graphic_source_options


def test_source_lock_acquisition_preserves_original_rows_and_actual_cruncher_svg():
    def board(header):
        return KiCadPcb.from_string(f'''(kicad_pcb (version 20241229)
          (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user))
          (footprint "Locked" (layer "F.Cu") (at 10 10)
            (fp_circle {header} (center 0 0) (end 1 0)
              (stroke (width .12) (type solid)) (fill none) (layer "F.SilkS"))))''')
    def svg(source):
        return render_pcb_svg_composition(source, ["F.SilkS"], styles={},
            group_id="locks", config=_PcbSvgConfig()).svg_text
    locked = board("locked")
    before = copy.deepcopy(locked.__dict__)
    assert graphic_source_options(locked.footprints[0].fp_circles[0]).locked
    actual = svg(locked)
    assert "<path" in actual or "<circle" in actual
    assert actual == svg(board(""))
    assert locked.__dict__ == before
