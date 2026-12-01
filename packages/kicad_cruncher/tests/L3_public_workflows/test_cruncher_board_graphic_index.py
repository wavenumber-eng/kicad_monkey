"""Cruncher consumes the same owning Source index operation."""

from kicad_monkey import KiCadPcb, board_graphic_index


def test_public_board_graphic_index_retains_source_interleaving():
    board = KiCadPcb.from_string('''(kicad_pcb (version 20260101)
      (gr_circle (center 0 0) (end 1 0) (layer "F.SilkS") (stroke (width .1) (type solid)))
      (gr_text "ACTUAL" (at 1 2) (layer "B.SilkS") (effects (font (size 1 1)))))''')
    assert board_graphic_index(board, board.gr_texts[0]) == 1
    assert board.gr_texts[0].text == "ACTUAL"
