"""Cruncher observes the same Source optional pad terminal fields."""

from kicad_monkey import KiCadPcb


def test_source_pad_empty_terminal_field_is_not_an_absent_value():
    source = '''(kicad_pcb (version 20260101)
      (footprint "actual" (layer "F.Cu")
        (pad "1" smd rect (at 0 0) (size 1 2) (layers "F.Cu") (pinfunction ""))))'''
    board = KiCadPcb.from_string(source)
    pad = board.footprints[0].pads[0]
    assert pad.pinfunction == "" and pad.pintype is None
    after = KiCadPcb.from_string(board.to_string()).footprints[0].pads[0]
    assert after.pinfunction == "" and after.pintype is None
