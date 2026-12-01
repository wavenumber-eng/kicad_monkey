"""Public Source measurement remains authoritative in actual Cruncher SVG."""

import copy

from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb


def test_orthogonal_axis_measurement_and_center_marks_survive_public_svg():
    board = KiCadPcb.from_string("""(kicad_pcb(version 20241229)
    (layers(0 "F.Cu" signal)(31 "B.Cu" signal)(40 "Dwgs.User" user))
    (dimension(type orthogonal)(layer "Dwgs.User")(orientation 0)(pts(xy 0 0)(xy 3 4))(height 2)
      (format(units 2)(precision 0))(style(thickness .1)(arrow_length .2))
      (gr_text "3 mm"(at 1 2)(layer "Dwgs.User")(effects(font(size 1 1)))))
    (dimension(type center)(layer "Dwgs.User")(pts(xy 7 7)(xy 8 7))(style(thickness .1))))""")
    original = copy.deepcopy(board.__dict__)
    assert board.dimensions[0].resolved_measurement_mm() == 3
    assert board.dimensions[1].resolved_measurement_mm() is None
    readback = KiCadPcb.from_string(board.to_string())
    assert readback.dimensions[0].resolved_measurement_mm() == 3
    artifact = render_pcb_svg_composition(
        readback, ["Dwgs.User"], styles={}, group_id="dimension-source", config=_PcbSvgConfig()
    )
    assert any(tok in artifact.svg_text for tok in ("<path", "<line", "<polyline"))
    assert board.__dict__ == original
