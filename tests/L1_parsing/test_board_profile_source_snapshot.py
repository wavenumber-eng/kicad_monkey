"""Original profile source cannot be replayed after relevant typed/raw edits."""
import copy

import pytest
from kicad_monkey import KiCadPcb, board_profile_source_text

SOURCE = '''(kicad_pcb (version 20241229)
  (layers (0 "F.Cu" signal)(31 "B.Cu" signal)(44 "Edge.Cuts" user))
  (gr_line(start 1.123456789 2)(end 3 4)(stroke(width .05)(type solid))(layer "Edge.Cuts"))
  (gr_line(start 3 4)(end 5 6)(stroke(width .05)(type solid))(layer "Edge.Cuts"))
  (footprint "OUTLINE"(layer "B.Cu")(at 10 20 30)
    (fp_line(start 0 0)(end 1 1)(stroke(width .05)(type solid))(layer "Edge.Cuts"))))'''


def test_direct_and_file_original_text_high_precision_and_deepcopy(tmp_path):
    path = tmp_path / "actual.kicad_pcb"
    path.write_text(SOURCE)
    for board in (KiCadPcb.from_string(SOURCE), KiCadPcb.from_file(path)):
        before = copy.deepcopy(board.__dict__)
        assert board_profile_source_text(board) == SOURCE
        assert board_profile_source_text(copy.deepcopy(board)) == SOURCE
        assert board.__dict__ == before


@pytest.mark.parametrize("mutation", ["point", "remove", "reorder", "duplicate", "raw", "raw-root",
                                      "pose-x", "pose-y", "rotation", "side", "version"])
def test_edited_profile_source_prerequisites_refuse_exact_acquisition_replay(mutation):
    board = KiCadPcb.from_string(SOURCE)
    if mutation == "point":
        board.gr_lines[0].start_x += .000001
    elif mutation == "remove":
        board.gr_lines.pop()
    elif mutation == "reorder":
        board.gr_lines.reverse()
    elif mutation == "duplicate":
        board.gr_lines.append(board.gr_lines[0])
    elif mutation == "raw":
        board.gr_lines[0]._raw_sexp.append(["future", 1])
    elif mutation == "raw-root":
        board._raw_sexp = copy.deepcopy(board._raw_sexp)
    elif mutation == "pose-x":
        board.footprints[0].at_x += 1
    elif mutation == "pose-y":
        board.footprints[0].at_y += 1
    elif mutation == "rotation":
        board.footprints[0].at_angle += 1
    elif mutation == "side":
        board.footprints[0].layer = "F.Cu"
    else:
        board.version += 1
    before = copy.deepcopy(board.__dict__)
    with pytest.raises(ValueError, match="profile Source"):
        board_profile_source_text(board)
    assert board.__dict__ == before


def test_unrelated_changes_do_not_invalidate_profile_only_source_and_constructed_refuses():
    board = KiCadPcb.from_string(SOURCE)
    board.gr_texts.clear()
    board.set_property_value("UNRELATED", "value")
    board.project = object()
    assert board_profile_source_text(board) == SOURCE
    with pytest.raises(ValueError, match="acquisition"):
        board_profile_source_text(KiCadPcb.new())
