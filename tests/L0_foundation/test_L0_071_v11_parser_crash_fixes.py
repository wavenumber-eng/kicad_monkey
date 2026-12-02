"""KiCad v11 (20260410 / 20260930 / 20261018 / 20261031) P0 parser crash-fix tests.

Covers:
1. (kicad_footprint_lib ...) single- and multi-footprint library wrapper (20261031)
2. (model (type extruded) ...) procedural extruded 3D body (20260410 / 20260930)
3. (pad ... non_component ...) non-component pads (20261031) + FabView role
4. (zone ... (placement ... (link "<uuid>" ...))) linked placement rule areas (20261018)
"""

from __future__ import annotations

import pytest

from kicad_monkey import KiCadFootprint, KiCadPcb
from kicad_monkey.kicad_base import PadType
from kicad_monkey.kicad_model import ExtrudedModel
from kicad_monkey.kicad_pcb_zone import PlacementSourceType, ZonePlacementLink


V11_FP_LIB = """(kicad_footprint_lib
\t(version 20261031)
\t(generator "kicad_footprint_editor")
\t(generator_version "11.0")
\t(footprint "Res_0603_V11"
\t\t(layer "F.Cu")
\t\t(descr "v11 footprint with extruded body and non_component pad")
\t\t(property "Reference" "REF**" (at 0 -1.5 0) (layer "F.SilkS")
\t\t\t(effects (font (size 1 1) (thickness 0.15))))
\t\t(property "Value" "Res_0603_V11" (at 0 1.5 0) (layer "F.Fab")
\t\t\t(effects (font (size 1 1) (thickness 0.15))))
\t\t(pad "1" smd roundrect (at -0.8 0) (size 0.8 0.9) (layers "F.Cu" "F.Mask" "F.Paste") (roundrect_rratio 0.25))
\t\t(pad "2" non_component rect (at 0.8 0) (size 0.6 0.6) (layers "F.Cu"))
\t\t(model "${KICAD10_3DMODEL_DIR}/R_0603.step"
\t\t\t(offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t\t(model
\t\t\t(type extruded)
\t\t\t(uuid "aa000000-0000-0000-0000-000000000001")
\t\t\t(hide no)
\t\t\t(overall_height 1.25)
\t\t\t(body_pcb_gap 0.1)
\t\t\t(layer "F.Fab")
\t\t\t(material plastic)
\t\t\t(color 0.2 0.3 0.4 0.9)
\t\t\t(offset (xyz 0.1 -0.2 0.05))
\t\t\t(scale (xyz 1 1 1))
\t\t\t(rotate (xyz 0 0 15))
\t\t)
\t)
\t(footprint "Cap_0402_V11"
\t\t(layer "F.Cu")
\t\t(pad "1" smd rect (at -0.5 0) (size 0.5 0.5) (layers "F.Cu" "F.Mask" "F.Paste"))
\t\t(model
\t\t\t(type extruded)
\t\t\t(overall_height 0.6)
\t\t\t(body_pcb_gap 0)
\t\t\t(layer auto)
\t\t\t(material matte)
\t\t\t(color unspecified)
\t\t\t(offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0))
\t\t)
\t)
)
"""

V11_CRASH_PCB = """(kicad_pcb
\t(version 20261031)
\t(generator "pcbnew")
\t(generator_version "11.0")
\t(general (thickness 1.6))
\t(paper "A4")
\t(layers
\t\t(0 "F.Cu" signal)
\t\t(2 "B.Cu" signal)
\t\t(5 "F.SilkS" user "F.Silkscreen")
\t\t(1 "F.Mask" user)
\t\t(13 "F.Paste" user)
\t\t(25 "Edge.Cuts" user)
\t\t(49 "F.Fab" user)
\t)
\t(net 0 "")
\t(net 1 "NET1")
\t(gr_rect (start 0 0) (end 40 30) (stroke (width 0.1) (type solid)) (fill no) (layer "Edge.Cuts"))
\t(footprint "TestLib:ExtrudedPart"
\t\t(layer "F.Cu")
\t\t(at 20 15 0)
\t\t(uuid "bb000000-0000-0000-0000-000000000001")
\t\t(property "Reference" "U1" (at 0 -3 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
\t\t(property "Value" "EXT" (at 0 3 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
\t\t(pad "1" non_component rect (at -2 0) (size 1.0 0.8) (layers "F.Cu") (net 1 "NET1"))
\t\t(pad "2" smd rect (at 2 0) (size 1.0 0.8) (layers "F.Cu" "F.Mask" "F.Paste") (net 1 "NET1"))
\t\t(model "part.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t\t(model
\t\t\t(type extruded)
\t\t\t(uuid "bb000000-0000-0000-0000-000000000002")
\t\t\t(hide no)
\t\t\t(overall_height 2.5)
\t\t\t(body_pcb_gap 0.15)
\t\t\t(layer pad_bbox)
\t\t\t(material metal)
\t\t\t(color unspecified)
\t\t\t(offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0))
\t\t)
\t)
\t(zone
\t\t(net 0)
\t\t(net_name "")
\t\t(layer "F.Cu")
\t\t(uuid "bb000000-0000-0000-0000-000000000010")
\t\t(hatch edge 0.5)
\t\t(connect_pads (clearance 0))
\t\t(min_thickness 0.25)
\t\t(keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
\t\t(placement
\t\t\t(enabled yes)
\t\t\t(sheetname "Ch1")
\t\t\t(link "cc000000-0000-0000-0000-000000000099"
\t\t\t\t(placement yes)
\t\t\t\t(routing yes)
\t\t\t\t(connected_routing no)
\t\t\t\t(other_items yes)
\t\t\t\t(group_items no)
\t\t\t\t(locked_items no)
\t\t\t\t(anchor "bb000000-0000-0000-0000-000000000001")
\t\t\t)
\t\t)
\t\t(polygon (pts (xy 5 5) (xy 35 5) (xy 35 25) (xy 5 25)))
\t)
)
"""


def test_v11_kicad_footprint_lib_wrapper_and_extruded_model_roundtrip() -> None:
    fps = KiCadFootprint.from_library_string(V11_FP_LIB)
    assert [fp.name for fp in fps] == ["Res_0603_V11", "Cap_0402_V11"]
    fp0 = fps[0]
    assert fp0.version == 20261031
    assert fp0.generator == "kicad_footprint_editor"
    assert fp0.pads[1].pad_type == PadType.NON_COMPONENT
    assert len(fp0.models) == 1
    assert fp0.models[0].path == "${KICAD10_3DMODEL_DIR}/R_0603.step"
    assert len(fp0.extruded_models) == 1
    ext = fp0.extruded_models[0]
    assert isinstance(ext, ExtrudedModel)
    assert ext.uuid == "aa000000-0000-0000-0000-000000000001"
    assert ext.hidden is False
    assert ext.overall_height == pytest.approx(1.25)
    assert ext.body_pcb_gap == pytest.approx(0.1)
    assert ext.layer == "F.Fab"
    assert ext.material == "plastic"
    assert ext.color == pytest.approx((0.2, 0.3, 0.4, 0.9))
    assert ext.offset == pytest.approx((0.1, -0.2, 0.05))
    assert ext.rotate == pytest.approx((0.0, 0.0, 15.0))

    # Single-footprint entry point unwraps kicad_footprint_lib cleanly and preserves wrapper on round-trip
    single = KiCadFootprint.from_string(V11_FP_LIB)
    assert single.name == "Res_0603_V11"
    re_text = single.to_string()
    assert "(kicad_footprint_lib" in re_text
    assert "(type extruded)" in re_text
    re_fp = KiCadFootprint.from_string(re_text)
    assert re_fp.extruded_models[0].overall_height == pytest.approx(1.25)
    assert re_fp.extruded_models[0].color == pytest.approx((0.2, 0.3, 0.4, 0.9))

    # Second footprint in library has auto layer & unspecified color
    ext1 = fps[1].extruded_models[0]
    assert ext1.layer == "auto"
    assert ext1.color is None


def test_v11_pcb_extruded_model_non_component_pad_and_linked_placement() -> None:
    pcb = KiCadPcb.from_string(V11_CRASH_PCB)
    fp = pcb.footprints[0]
    assert fp.pads[0].pad_type == PadType.NON_COMPONENT
    assert len(fp.models) == 1
    assert fp.models[0].path == "part.step"
    assert len(fp.extruded_models) == 1
    ext = fp.extruded_models[0]
    assert ext.overall_height == pytest.approx(2.5)
    assert ext.body_pcb_gap == pytest.approx(0.15)
    assert ext.layer == "pad_bbox"
    assert ext.material == "metal"
    assert ext.color is None

    z = pcb.zones[0]
    assert z.placement is not None
    assert z.placement.enabled is True
    assert z.placement.source_type == PlacementSourceType.SHEETNAME
    assert z.placement.source == "Ch1"
    assert isinstance(z.placement.link, ZonePlacementLink)
    assert z.placement.link.uuid == "cc000000-0000-0000-0000-000000000099"
    assert z.placement.link.placement is True
    assert z.placement.link.routing is True
    assert z.placement.link.connected_routing is False
    assert z.placement.link.anchor == "bb000000-0000-0000-0000-000000000001"

    # Full PCB round-trip preserves all 3 v11 constructs
    re_pcb = KiCadPcb.from_string(pcb.to_string())
    assert re_pcb.footprints[0].pads[0].pad_type == PadType.NON_COMPONENT
    assert re_pcb.footprints[0].extruded_models[0].overall_height == pytest.approx(2.5)
    assert re_pcb.zones[0].placement is not None
    assert re_pcb.zones[0].placement.link is not None
    assert re_pcb.zones[0].placement.link.uuid == "cc000000-0000-0000-0000-000000000099"

    # FabView emits non_component pad as undrilled SMD copper land (zero drills)
    fab = pcb.fab(stem="v11_crash")
    top_lands = list(fab.view().layer("TOP").lands)
    assert len(top_lands) == 2
    assert all(land.role == "smd_pad" for land in top_lands)
    assert len(fab.to_nc_drill()) == 0
