"""Public profile acquisition snapshot consumed by the actual Source renderer."""
import copy

from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb, board_profile_source_text


def test_file_acquisition_profile_snapshot_and_actual_public_svg(tmp_path):
    text = '''(kicad_pcb (version 20241229)
      (layers (0 "F.Cu" signal)(31 "B.Cu" signal)(44 "Edge.Cuts" user))
      (gr_rect(start 1.123456789 2)(end 3 4)
        (stroke(width .05)(type solid))(fill none)(layer "Edge.Cuts")))'''
    path = tmp_path / "actual.kicad_pcb"
    path.write_text(text)
    board = KiCadPcb.from_file(path)
    before = copy.deepcopy(board.__dict__)
    assert board_profile_source_text(board) == text
    actual = render_pcb_svg_composition(board, ["Edge.Cuts"], styles={},
        group_id="actual-profile", config=_PcbSvgConfig()).svg_text
    assert "<rect" in actual and (
        'stroke-width="0.05"' in actual or 'stroke-width="50000"' in actual
    )
    assert board_profile_source_text(board) == text
    assert board.__dict__ == before
