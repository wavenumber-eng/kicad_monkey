"""L0 tests for KiCad v11 (20260410/20260930) extruded 3D bodies and virtual layers."""

from __future__ import annotations

import pytest

from kicad_monkey.kicad_pcb import KiCadPcb
from kicad_monkey.fab import KiCadFabView, VirtualLayerOptions, build_virtual_layer


def _sample_v11_extruded_pcb() -> str:
    return """(kicad_pcb
\t(version 20261031)
\t(generator "pcbnew")
\t(general (thickness 1.6))
\t(layers
\t\t(0 "F.Cu" signal)
\t\t(31 "B.Cu" signal)
\t\t(36 "B.SilkS" user)
\t\t(37 "F.SilkS" user)
\t\t(38 "B.CrtYd" user)
\t\t(39 "F.CrtYd" user)
\t\t(40 "B.Fab" user)
\t\t(41 "F.Fab" user)
\t\t(44 "Edge.Cuts" user)
\t)
\t(gr_rect (start 0 0) (end 40 30) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts"))
\t(footprint "Pkg:AutoCrtYd"
\t\t(layer "F.Cu")
\t\t(uuid "00000000-0000-4000-8000-000000000001")
\t\t(at 10 10)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(fp_rect (start -2 -1) (end 2 1) (stroke (width 0.05) (type solid)) (layer "F.CrtYd"))
\t\t(fp_rect (start -1 -0.5) (end 1 0.5) (stroke (width 0.1) (type solid)) (layer "F.Fab"))
\t\t(pad "1" smd rect (at -1.5 0) (size 0.8 0.8) (layers "F.Cu"))
\t\t(model (type extruded)
\t\t\t(overall_height 2.5)
\t\t\t(body_pcb_gap 0.2)
\t\t\t(layer auto)
\t\t\t(material copper)
\t\t\t(color unspecified)
\t\t\t(offset (xyz 1.0 0.0 0.3))
\t\t\t(scale (xyz 1.0 1.0 2.0))
\t\t\t(rotate (xyz 0 0 0))
\t\t)
\t)
\t(footprint "Pkg:BottomExplicit"
\t\t(layer "B.Cu")
\t\t(uuid "00000000-0000-4000-8000-000000000002")
\t\t(at 25 15)
\t\t(property "Reference" "U2" (at 0 0) (layer "B.SilkS"))
\t\t(fp_line (start -3 -2) (end 3 -2) (stroke (width 0.1) (type solid)) (layer "B.Fab"))
\t\t(fp_line (start 3 -2) (end 3 2) (stroke (width 0.1) (type solid)) (layer "B.Fab"))
\t\t(fp_line (start 3 2) (end -3 2) (stroke (width 0.1) (type solid)) (layer "B.Fab"))
\t\t(fp_line (start -3 2) (end -3 -2) (stroke (width 0.1) (type solid)) (layer "B.Fab"))
\t\t(pad "1" smd rect (at 0 0) (size 1 1) (layers "B.Cu"))
\t\t(model (type extruded)
\t\t\t(overall_height 1.8)
\t\t\t(body_pcb_gap 0.0)
\t\t\t(layer "F.Fab")
\t\t\t(material plastic)
\t\t\t(color 0.8 0.2 0.1 0.5)
\t\t\t(offset (xyz 0 0 0))
\t\t\t(scale (xyz 1 1 1))
\t\t\t(rotate (xyz 0 0 0))
\t\t)
\t)
\t(footprint "Pkg:HiddenExtruded"
\t\t(layer "F.Cu")
\t\t(uuid "00000000-0000-4000-8000-000000000003")
\t\t(at 30 10)
\t\t(property "Reference" "U3" (at 0 0) (layer "F.SilkS"))
\t\t(pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu"))
\t\t(model (type extruded)
\t\t\t(hide yes)
\t\t\t(overall_height 3.0)
\t\t\t(layer pad_bbox)
\t\t)
\t)
)"""


def test_extruded_bodies_lower_into_fab_view_and_assembly_outlines() -> None:
    pcb = KiCadPcb.from_string(_sample_v11_extruded_pcb())
    view = KiCadFabView(pcb)
    bodies = view.bodies()

    # U1 and U2 emit extruded FabBody entries; hidden U3 is omitted.
    assert len(bodies) == 2
    by_comp = {b.component: b for b in bodies}
    u1 = by_comp["00000000-0000-4000-8000-000000000001"]
    assert u1.kind == "extruded"
    assert u1.projection == "top"
    assert u1.colour == "#b87333"  # copper default
    assert u1.opacity == pytest.approx(1.0)
    # standoff = 0.2 + 0.3 = 0.5 mm; thickness = (2.5 - 0.2) * 2.0 = 4.6 mm -> max_z = 5.1 mm
    assert u1.min_z == 500_000
    assert u1.max_z == 5_100_000
    # CrtYd (-2..2, -1..1) deflated by 0.005 mm, shifted by fp=(10, 10) + offset=(1, 0) -> x in [9.005, 12.995] mm
    xs = [pt.x for pt in u1.outline.outer.points]
    assert min(xs) == pytest.approx(9_005_000, abs=2_000)
    assert max(xs) == pytest.approx(12_995_000, abs=2_000)

    u2 = by_comp["00000000-0000-4000-8000-000000000002"]
    assert u2.kind == "extruded"
    assert u2.projection == "bottom"
    assert u2.colour == "#cc331a"
    assert u2.opacity == pytest.approx(0.5)
    assert u2.min_z == 0
    assert u2.max_z == 1_800_000
    u2_xs = [pt.x for pt in u2.outline.outer.points]
    assert min(u2_xs) == pytest.approx(22_000_000, abs=2_000)
    assert max(u2_xs) == pytest.approx(28_000_000, abs=2_000)

    # Virtual ASSEMBLY_OUTLINES_TOP and ASSEMBLY_OUTLINES_BOTTOM include extruded outlines.
    top_outlines = build_virtual_layer(view, "ASSEMBLY_OUTLINES_TOP", VirtualLayerOptions())
    bottom_outlines = build_virtual_layer(view, "ASSEMBLY_OUTLINES_BOTTOM", VirtualLayerOptions())
    assert len(top_outlines.to_fab_layer_items().strokes) >= 4
    assert len(bottom_outlines.to_fab_layer_items().strokes) >= 4
