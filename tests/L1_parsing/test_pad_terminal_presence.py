"""Existing optional pad terminal strings distinguish absence and empty."""

import copy

import pytest
from kicad_monkey import KiCadPcb


@pytest.mark.parametrize("fields", [None, ("", ""), (" function ", "passive")])
def test_pad_terminal_fields_preserve_exact_optional_source_presence(fields):
    declared = '' if fields is None else f'(pinfunction "{fields[0]}") (pintype "{fields[1]}")'
    board = KiCadPcb.from_string(f'''(kicad_pcb (version 20260101)
      (footprint "actual" (layer "F.Cu")
        (pad "1" smd rect (at 0 0) (size 1 2) (layers "F.Cu") {declared})))''')
    before = copy.deepcopy(board.__dict__)
    pad = board.footprints[0].pads[0]
    assert (pad.pinfunction, pad.pintype) == (fields if fields is not None else (None, None))
    serialized = board.to_string()
    after = KiCadPcb.from_string(serialized).footprints[0].pads[0]
    assert (after.pinfunction, after.pintype) == (pad.pinfunction, pad.pintype)
    assert ('(pinfunction' in serialized) == (fields is not None)
    assert ('(pintype' in serialized) == (fields is not None)
    assert board.__dict__ == before
