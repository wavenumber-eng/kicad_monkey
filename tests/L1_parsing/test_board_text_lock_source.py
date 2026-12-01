"""Pinned parsePCB_TEXT leading lock/value and strict child lock acquisition."""

import copy

import pytest
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_graphic_source import graphic_source_options


def source(header='"ACTUAL"', fields=""):
    return f'''(kicad_pcb (version 20241229)
      (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (5 "F.SilkS" user))
      (gr_text {header} (at 2 3 150) (layer "F.SilkS") {fields}
        (effects (font (size 1 1) (thickness .15)))))'''


@pytest.mark.parametrize("header,fields,value,locked", [
    ('"ACTUAL"', "", "ACTUAL", False),
    ('locked "ACTUAL"', "", "ACTUAL", True),
    ('"locked"', "", "locked", False),
    ('locked "locked"', "", "locked", True),
    ('"ACTUAL"', "(locked yes)", "ACTUAL", True),
    ('"ACTUAL"', "(locked no)", "ACTUAL", False),
    ('locked "ACTUAL"', "(locked no)", "ACTUAL", False),
    ('"ACTUAL"', "(locked true) (locked false)", "ACTUAL", False),
    ('"ACTUAL"', "(locked false) (locked true)", "ACTUAL", True),
])
def test_actual_value_and_lock_follow_source_order_without_mutation(header, fields, value, locked):
    board = KiCadPcb.from_string(source(header, fields))
    before = copy.deepcopy(board.__dict__)
    owner = board.gr_texts[0]
    assert owner.text == value
    assert graphic_source_options(owner).locked is locked
    assert board.__dict__ == before


@pytest.mark.parametrize("header,fields", [
    ('"ACTUAL"', "(locked invalid)"),
    ('"ACTUAL"', "(locked yes extra)"),
    ('"ACTUAL"', "(locked)"),
    ('"ACTUAL"', '(locked "yes")'),
    ('"ACTUAL"', "(locked 1)"),
    ('"ACTUAL"', "(locked (yes))"),
    ('"ACTUAL"', "(locked invalid) (locked no)"),
    ('"ACTUAL" locked', ""),
    ('locked locked "ACTUAL"', ""),
    ('locked', ""),
])
def test_malformed_or_reordered_lock_fails_at_actual_source_acquisition(header, fields):
    with pytest.raises(ValueError, match="locked|scalar text"):
        KiCadPcb.from_string(source(header, fields))
