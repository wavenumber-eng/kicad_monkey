"""Source setup tenting declaration presence, separate from effective defaults."""

import copy

import pytest
from kicad_monkey import KiCadPcb, pcb_setup_tenting


@pytest.mark.parametrize("setup,expected", [
    ("", None), ("(setup)", None), ("(setup (tenting))", None),
    ("(setup (tenting front back))", (True, True)),
    ("(setup (tenting front))", (True, None)),
    ("(setup (tenting (front no)))", (False, None)),
    ("(setup (tenting (back yes)))", (None, True)),
    ("(setup (tenting (front yes) (back no)))", (True, False)),
    ("(setup (tenting (front no) (back no)))", (False, False)),
    ("(setup (tenting (front none) (back none)))", None),
])
def test_setup_tenting_reads_actual_optional_source_flags_without_mutation(setup, expected):
    pcb = KiCadPcb.from_string(f'(kicad_pcb (version 20240108) {setup})')
    before = copy.deepcopy(pcb.__dict__)
    flags = pcb_setup_tenting(pcb)
    assert (None if flags is None else (flags.front, flags.back)) == expected
    if flags is not None:
        flags.front = not bool(flags.front)
        again = pcb_setup_tenting(pcb)
        assert (again.front, again.back) == expected
    assert pcb.__dict__ == before


def test_setup_tenting_does_not_accept_unqualified_duck_source():
    with pytest.raises(TypeError, match="KiCadPcb"):
        pcb_setup_tenting(object())


@pytest.mark.parametrize("declaration", [
    '(tenting (front invalid))', '(tenting (front yes extra))',
    '(tenting (front))', '(tenting (front "yes"))', '(tenting "front")',
    '(tenting (right yes))', '(tenting (front true))',
    '(tenting (front yes (extra)))',
    '(tenting front front)', '(tenting front (front no))',
    '(tenting (front no) (front yes))',
    '(tenting front) (tenting back)',
    '(tenting front) (tenting (front invalid))',
])
def test_setup_tenting_refuses_malformed_duplicate_or_mixed_declared_policy(declaration):
    pcb = KiCadPcb.from_string(f'(kicad_pcb (version 20240108) (setup {declaration}))')
    before = copy.deepcopy(pcb.__dict__)
    with pytest.raises(ValueError, match="setup tenting"):
        pcb_setup_tenting(pcb)
    assert pcb.__dict__ == before
