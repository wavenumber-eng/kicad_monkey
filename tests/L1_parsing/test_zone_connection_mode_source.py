"""Source-owned connect_pads presence, grammar, and effective ordered values."""
import copy

import pytest
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_pcb_zone import Zone


def source(declaration):
    return KiCadPcb.from_string(f'(kicad_pcb (zone (layer "F.Cu") {declaration} (polygon(pts(xy 0 0)(xy 1 0)(xy 1 1)))))')


@pytest.mark.parametrize("mode", [None, "yes", "no", "thru_hole_only"])
def test_actual_source_connection_mode_presence_survives_roundtrip(mode):
    pcb = source(f"(connect_pads {mode or ''} (clearance 0))")
    before = copy.deepcopy(pcb.__dict__)
    assert pcb.zones[0].connect_pads_mode == mode
    assert pcb.zones[0].connect_pads_clearance == 0
    parsed = KiCadPcb.from_string(pcb.to_string())
    assert parsed.zones[0].connect_pads_mode == mode
    assert parsed.zones[0].connect_pads_clearance == 0
    assert pcb.__dict__ == before
    assert Zone().connect_pads_mode is None
    assert Zone().connect_pads_clearance == .5


@pytest.mark.parametrize("declaration", [
    '(connect_pads "no")', '(connect_pads invalid)',
    '(connect_pads (clearance))', '(connect_pads (clearance 0 extra))',
    '(connect_pads (clearance "0"))', '(connect_pads (clearance nan))',
    '(connect_pads (unknown 0))', '(connect_pads invalid no)',
    '(connect_pads (clearance invalid) (clearance 0))',
])
def test_malformed_connection_declarations_never_hide_behind_later_values(declaration):
    with pytest.raises(ValueError, match="connect_pads"):
        source(declaration)


def test_connection_modes_and_clearances_update_in_source_order():
    pcb = source('(connect_pads no (clearance .2) yes (clearance 0)) (connect_pads thru_hole_only)')
    assert pcb.zones[0].connect_pads_mode == 'thru_hole_only'
    assert pcb.zones[0].connect_pads_clearance == 0
