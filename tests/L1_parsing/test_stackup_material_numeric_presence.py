"""Source material numeric presence is independent of boolean truthiness."""

import copy

import pytest
from kicad_monkey import KiCadPcb


@pytest.mark.parametrize("value", [None, 0, 4.2])
def test_material_zero_and_absence_survive_source_read_and_source_write(value):
    leaves = '' if value is None else f'(epsilon_r {value}) (loss_tangent {value})'
    raw = KiCadPcb.from_string(f'''(kicad_pcb (version 20241229)
      (setup (stackup (layer "dielectric 1" (type "core") {leaves}))))''')
    before = copy.deepcopy(raw.__dict__)
    row = raw.stackup.layers[0]
    assert row.epsilon_r == row.loss_tangent == value
    written = raw.to_string()
    after = KiCadPcb.from_string(written).stackup.layers[0]
    assert after.epsilon_r == after.loss_tangent == value
    assert raw.__dict__ == before
