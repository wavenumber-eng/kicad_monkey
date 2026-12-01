"""Actual public Cruncher consumes faithful Source zone facts unchanged."""

import copy

from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb


def test_zone_source_presence_defaults_survive_roundtrip_and_actual_svg():
    source = KiCadPcb.from_string('''(kicad_pcb (version 20241229)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user))
      (zone (layer "F.Cu") (keepout (tracks not_allowed) (tracks allowed)) (placement (sheetname " /S/ ")) (connect_pads no (clearance 0))
        (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 0 1)))
        (filled_polygon (layer "F.Cu") (island no) (pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 0 1))))
      (gr_line (start 0 0) (end 1 1) (stroke (width .12) (type solid)) (layer "F.SilkS")))''')
    before = copy.deepcopy(source.__dict__)
    parsed = KiCadPcb.from_string(source.to_string())
    assert parsed.zones[0].filled_polygons[0].island is False
    assert parsed.zones[0].connect_pads_mode == "no"
    assert parsed.zones[0].connect_pads_clearance == 0
    assert parsed.zones[0].keepout.tracks == "allowed"
    assert not parsed.zones[0].placement.has_enabled
    assert parsed.zones[0].placement.source == " /S/ "
    assert parsed.zones[0].keepout.pads == parsed.zones[0].keepout.footprints == "allowed"
    artifact = render_pcb_svg_composition(parsed, ["F.SilkS"], styles={},
        group_id="zone-source", config=_PcbSvgConfig())
    assert "<path" in artifact.svg_text or "<line" in artifact.svg_text
    assert source.__dict__ == before
