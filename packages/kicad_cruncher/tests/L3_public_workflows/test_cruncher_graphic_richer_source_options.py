"""Public renderer preserves geometry while source options retain richer leaves."""

import copy

import pytest
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_graphic_source import graphic_source_options


def test_actual_source_unknown_leaf_is_retained_through_public_consumer_read():
    source = KiCadPcb.from_string('''(kicad_pcb (version 20241229)
      (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (5 "F.SilkS" user))
      (gr_rect (start 1 1) (end 2 2) (stroke (width .1) (type solid))
        (fill none) (layer "F.SilkS") (future 0)))''')
    before = copy.deepcopy(source.__dict__)
    assert graphic_source_options(source.gr_rects[0]).extra_declarations == ("future",)
    rendered = render_pcb_svg_composition(source, ["F.SilkS"], styles={},
        group_id="rich-source", config=_PcbSvgConfig()).svg_text
    assert "<path" in rendered and 'stroke-width="0.1"' in rendered
    assert source.__dict__ == before


@pytest.mark.parametrize("uuid", [None, "00000000-0000-4000-8000-000000000001"])
def test_constructed_locked_segment_public_source_write_read_and_render(uuid):
    from kicad_monkey.kicad_pcb_other import NetRef
    from kicad_monkey.kicad_pcb_routing import Segment

    source = KiCadPcb.from_string('''(kicad_pcb (version 20241229)
      (layers (0 "F.Cu" signal) (2 "B.Cu" signal)))''')
    source.segments.append(Segment(
        1, 1, 2, 2, .1, "F.Cu", net=NetRef(ordinal=0), uuid=uuid, locked=True))
    before = copy.deepcopy(source.__dict__)
    written = source.to_string()
    assert "(locked yes)" in written
    reread = KiCadPcb.from_string(written)
    assert reread.segments[0].locked is True
    assert graphic_source_options(reread.segments[0]).locked is True
    config = _PcbSvgConfig()
    original_svg = render_pcb_svg_composition(
        source, ["F.Cu"], styles={}, group_id="route", config=config).svg_text
    reread_svg = render_pcb_svg_composition(
        reread, ["F.Cu"], styles={}, group_id="route", config=config).svg_text
    assert reread_svg == original_svg
    assert 'stroke-width="0.1"' in reread_svg
    assert source.__dict__ == before
