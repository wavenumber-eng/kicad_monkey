"""Actual Cruncher source identity and SVG consume off-grid source caches."""

import copy
import hashlib
import xml.etree.ElementTree as ET

from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import (
    PcbSvgCompositionRenderCache,
    board_document_id,
    board_source_document_id,
    render_pcb_svg_composition,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import board_profile_source_text
from kicad_monkey.kicad_pcb import KiCadPcb

_BOARD = '''(kicad_pcb (version 20240108) (generator pcbnew)
      (general (thickness 1.6))
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal)
        (37 "F.SilkS" user) (36 "B.SilkS" user) (44 "Edge.Cuts" user))
      (gr_rect (start 0 0) (end 40 30) (stroke (width .1) (type default))
        (fill none) (layer "Edge.Cuts"))
      (footprint "cache" (layer "B.Cu") (at 20 10 -60)
        (fp_text user "X" (at 0 0 -60) (layer "B.SilkS") (unlocked yes)
          (effects (font (face "NoInstalledFont") (size 1 1)))
          (render_cache "X" -60 (polygon (pts
            (xy 20.366025403784437 8.63397459621556)
            (xy 21.366025403784437 8.63397459621556) (xy 20 10)))))))'''


def test_actual_cruncher_source_write_readback_preserves_cache_and_svg_geometry():
    pcb = KiCadPcb.from_string(_BOARD)
    before = copy.deepcopy(pcb.__dict__)
    actual_outputs = []
    original_writer = pcb.to_string

    def capture_source(*args, **kwargs):
        source = original_writer(*args, **kwargs)
        actual_outputs.append(source)
        return source

    pcb.to_string = capture_source
    document_id = board_document_id(pcb)  # Actual Cruncher call into public Monkey IO.
    pcb.__dict__.pop("to_string")
    emitted = actual_outputs[-1]
    assert document_id == "pcb-sha256:" + hashlib.sha256(emitted.encode()).hexdigest()
    readback = KiCadPcb.from_string(emitted)
    assert (
        readback.footprints[0].fp_texts[0].render_cache
        == pcb.footprints[0].fp_texts[0].render_cache
    )
    geometry = []
    for source in [pcb, readback]:
        result = render_pcb_svg_composition(source, ["B.SilkS"], styles={},
            group_id="cache", config=_PcbSvgConfig())
        geometry.append([(node.tag.split("}")[-1], node.get("d"), node.get("points"))
            for node in ET.fromstring(result.svg_text).iter()
            if node.tag.split("}")[-1] in {"path", "polygon", "polyline"}])
    assert geometry[0] and geometry[0] == geometry[1]
    assert pcb.__dict__ == before


def test_never_mutating_commands_identify_the_board_by_its_read_bytes(tmp_path):
    # CRLF bytes: the identity is the file's bytes, the parsed text read_text's.
    path = tmp_path / "board.kicad_pcb"
    path.write_bytes(_BOARD.replace("\n", "\r\n").encode("utf-8"))
    expected = "pcb-source-sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()

    def refuse_serialization(*_args, **_kwargs):
        raise AssertionError("the source identity must not serialize the board")

    for pcb in [KiCadPcb.from_file(path), KiCadPcb(path)]:
        assert board_profile_source_text(pcb) == path.read_text(encoding="utf-8")
        pcb.to_string = refuse_serialization
        document_id = board_source_document_id(pcb)
        cache = PcbSvgCompositionRenderCache(pcb, document_id=document_id)
        cache.root_svg(pcb, ["B.SilkS", "Edge.Cuts"])  # builds the board IR
        pcb.__dict__.pop("to_string")
        assert document_id == expected
        assert cache._base_doc.document_id == expected
    # A board read from no file keeps its current-state identity.
    unread = KiCadPcb.from_string(_BOARD)
    assert unread.source_sha256 is None
    assert board_source_document_id(unread) == board_document_id(unread)
