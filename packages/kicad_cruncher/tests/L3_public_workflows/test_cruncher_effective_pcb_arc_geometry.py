"""Cruncher consumes integer Source facts through its normal public dependency."""

from kicad_monkey import KiCadFootprint, effective_pcb_arc_geometry


def test_cruncher_public_source_dependency_retains_raw_arc_and_effective_center():
    footprint = KiCadFootprint.from_string('''(footprint "Arc" (version 20241229)
      (layer "F.Cu") (fp_arc (start -3.9876543 1.1234567)
        (mid .1234567 3.3333333) (end 2.2222222 .7777777)
        (stroke (width .12) (type default)) (layer "F.SilkS")))''')
    arc = footprint.fp_arcs[0]
    facts = effective_pcb_arc_geometry(
        (arc.start_x, arc.start_y), (arc.mid_x, arc.mid_y), (arc.end_x, arc.end_y)
    )
    assert facts[3] == (-916736, 339479)
    assert facts[6] == -157.7298592476536
    assert arc.start_x == -3.9876543
