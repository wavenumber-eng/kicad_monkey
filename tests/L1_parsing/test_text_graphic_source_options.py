"""Unknown nested PCB text effects remain outside ordinary Source projection."""

import copy

import pytest
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_graphic_source import graphic_source_options


@pytest.mark.parametrize("declaration,expected", [
    ("(future 1)", "effects.future"),
    ("(font (size 1 1) (future 1))", "effects.font.future"),
    ("(font (size 1 1) future)", "effects.font.future"),
    ("(justify left future)", "effects.justify.future"),
    ('(font (size 1 1) "bold")', "effects.font.bold"),
    ('(justify "left")', "effects.justify.left"),
])
def test_unknown_nested_text_effects_are_acquired_without_source_mutation(declaration, expected):
    board = KiCadPcb.from_string(f'''(kicad_pcb (version 20260101)
      (gr_text "A\\nB" (at 1 2) (layer "F.SilkS") (effects {declaration})))''')
    before = copy.deepcopy(board.__dict__)
    assert graphic_source_options(board.gr_texts[0]).extra_declarations == (expected,)
    assert board.__dict__ == before


def test_actual_known_text_effects_keep_empty_extra_declarations():
    board = KiCadPcb.from_string('''(kicad_pcb (version 20260101)
      (gr_text "A\\nB" (at 1 2) (layer "F.SilkS")
        (effects (font (face "KiCad Font") (size 1 1) (thickness .15)
          bold (italic yes) (line_spacing 1.3)) (justify left top mirror) hide)))''')
    assert not graphic_source_options(board.gr_texts[0]).extra_declarations
