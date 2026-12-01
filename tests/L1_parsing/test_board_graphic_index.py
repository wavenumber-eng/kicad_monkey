"""Owning Source order is independent of grouped Python collections."""

import copy

import pytest
from kicad_monkey import KiCadPcb, board_graphic_index

SOURCE = '''(kicad_pcb (version 20260101)
  (gr_line (start 0 0) (end 1 0) (stroke (width .1) (type solid)) (layer "F.SilkS"))
  (gr_text "FIRST" (at 1 2) (layer "F.SilkS") (effects (font (size 1 1))))
  (net 0 "")
  (gr_circle (center 2 2) (end 3 2) (stroke (width .1) (type solid)) (fill none) (layer "F.SilkS"))
  (gr_text "LAST" (at 3 4) (layer "B.SilkS") (effects (font (size 1 1)))))'''


def test_acquired_graphic_order_counts_only_actual_recognized_graphic_families():
    board = KiCadPcb.from_string(SOURCE)
    before = copy.deepcopy(board.__dict__)
    assert [board_graphic_index(board, row) for row in board.gr_texts] == [1, 3]
    assert board_graphic_index(board, board.gr_lines[0]) == 0
    assert board_graphic_index(board, board.gr_circles[0]) == 2
    assert board.__dict__ == before


@pytest.mark.parametrize("mutation", ["detached", "typed_duplicate", "source_duplicate", "edited", "constructed"])
def test_unqualified_graphic_index_refuses_without_changing_source(mutation):
    board = KiCadPcb.from_string(SOURCE)
    text = board.gr_texts[0]
    if mutation == "detached":
        text = copy.deepcopy(text)
    elif mutation == "typed_duplicate":
        board.gr_texts.append(text)
    elif mutation == "source_duplicate":
        board._raw_sexp.append(text._raw_sexp)
    elif mutation == "edited":
        text.at_x += .1
    else:
        board._raw_sexp = None
    before = copy.deepcopy(board.__dict__)
    with pytest.raises(ValueError, match="board graphic index"):
        board_graphic_index(board, text)
    assert board.__dict__ == before
