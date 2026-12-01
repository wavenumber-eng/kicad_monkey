"""The actual SVG compositor consumes resolved Monkey alias/cache operations."""

import xml.etree.ElementTree as ET

import pytest
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey.kicad_pcb import KiCadPcb


@pytest.mark.parametrize(
    "legacy,modern,value", [("%R", "${REFERENCE}", "U2"), ("%V", "${VALUE}", "V2")]
)
def test_legacy_alias_cache_reaches_compositor_with_modern_equivalent_geometry(
    legacy, modern, value
):
    geometry = []
    for expression in [legacy, modern]:
        pcb = KiCadPcb.from_string(f'''(kicad_pcb (version 20240108) (generator pcbnew)
          (general (thickness 1.6))
          (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user))
          (footprint "alias" (layer "F.Cu") (at 10 10)
            (property "Reference" "U2") (property "Value" "V2")
            (fp_text user "{expression}" (at 0 0) (layer "F.SilkS")
              (effects (font (face "NoInstalledFont") (size 1 1)))
              (render_cache "{value}" 0 (polygon (pts (xy 10 10) (xy 11 10) (xy 11 11)))))))''')
        result = render_pcb_svg_composition(
            pcb, ["F.SilkS"], styles={}, group_id="alias", config=_PcbSvgConfig()
        )
        root = ET.fromstring(result.svg_text)
        shapes = [
            (node.tag.split("}")[-1], node.get("d"), node.get("points"))
            for node in root.iter()
            if node.tag.split("}")[-1] in {"path", "polygon", "polyline"}
        ]
        assert shapes
        assert pcb.footprints[0].fp_texts[0].text == expression
        geometry.append(shapes)
    assert geometry[0] == geometry[1]
