"""Actual filled-polygon island values use owning Source boolean grammar."""
import copy

import pytest
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_pcb_zone import FilledPolygon


def source(declaration):
    return KiCadPcb.from_string(f'(kicad_pcb(zone(layer "F.Cu")(polygon(pts(xy 0 0)(xy 1 0)(xy 1 1)))(filled_polygon(layer "F.Cu"){declaration}(pts(xy 0 0)(xy 1 0)(xy 1 1)))))')


@pytest.mark.parametrize("declaration,expected", [("",False),("(island)",True),("(island yes)",True),("(island no)",False),("(island true)",True),("(island false)",False)])
def test_actual_source_island_value_survives_public_roundtrip(declaration,expected):
    pcb = source(declaration)
    before = copy.deepcopy(pcb.__dict__)
    assert pcb.zones[0].filled_polygons[0].island is expected
    assert KiCadPcb.from_string(pcb.to_string()).zones[0].filled_polygons[0].island is expected
    assert pcb.__dict__ == before
    assert FilledPolygon(layer='F.Cu').island is False


@pytest.mark.parametrize("declaration", ['(island "no")','(island no extra)','(island invalid)','(island 0)','(island (no))','(island)(island no)'])
def test_unqualified_island_form_never_becomes_true(declaration):
    with pytest.raises(ValueError,match='island'):
        source(declaration)
