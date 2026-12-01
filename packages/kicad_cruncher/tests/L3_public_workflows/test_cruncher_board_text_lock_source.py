"""Actual public Cruncher rendering keeps the acquired literal of locked text."""

import copy

import pytest
from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import _load_kicad_pcb
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_graphic_source import graphic_source_options


@pytest.mark.parametrize("header,value", [('locked "ACTUAL"', "ACTUAL"), ('"locked"', "locked")])
def test_actual_source_lock_does_not_replace_literal_or_svg_geometry(header, value):
    def board(header):
        return KiCadPcb.from_string(f'''(kicad_pcb (version 20241229)
          (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (5 "F.SilkS" user))
          (gr_text {header} (at 2 3 150) (layer "F.SilkS")
            (effects (font (size 1 1) (thickness .15)))))''')
    def svg(board):
        return render_pcb_svg_composition(board, ["F.SilkS"], styles={},
            group_id="lock-text", config=_PcbSvgConfig()).svg_text
    actual = board(header)
    before = copy.deepcopy(actual.__dict__)
    assert actual.gr_texts[0].text == value
    assert graphic_source_options(actual.gr_texts[0]).locked == header.startswith("locked ")
    rendered = svg(actual)
    assert 'data-primitive="board-text"' in rendered and "<path" in rendered
    assert rendered == svg(board(f'"{value}"'))
    assert actual.__dict__ == before


@pytest.mark.parametrize("lock", ["(locked)", "(locked invalid)", "(locked yes extra)"])
def test_actual_svg_command_source_loader_refuses_malformed_text_lock(tmp_path, lock):
    path = tmp_path / "actual.kicad_pcb"
    text = f'''(kicad_pcb (version 20241229)
      (gr_text "ACTUAL" (at 2 3 150) (layer "F.SilkS") {lock}
        (effects (font (size 1 1) (thickness .15)))))'''
    path.write_text(text, encoding="utf-8")
    original = path.read_bytes()
    with pytest.raises(ValueError, match="locked"):
        _load_kicad_pcb(path, _PcbSvgConfig())
    assert path.read_bytes() == original
    assert list(tmp_path.iterdir()) == [path]
