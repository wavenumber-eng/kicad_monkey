"""Consume actual native public-authoring outputs, never a copied source emitter."""

import copy
import os
from pathlib import Path

import pytest
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb, pcb_setup_tenting


@pytest.mark.parametrize("name,grid,tenting", [
    ("setup-grid-absent", None, (True, None)),
    ("setup-grid-zero", (0.0, 0.0), (True, None)),
    ("setup-grid-nonzero", (1.25, -2.5), (True, None)),
    ("setup-tenting-absent", (1.0, 2.0), None),
    ("setup-tenting-false", (1.0, 2.0), (False, None)),
    ("setup-tenting-true", (1.0, 2.0), (None, True)),
    ("setup-tenting-mixed", (1.0, 2.0), (True, False)),
    ("setup-tenting-both-false", (1.0, 2.0), (False, False)),
])
def test_actual_source_authoring_declarations_survive_public_reader_and_svg(name, grid, tenting):
    folder = os.environ.get("KM_AUTHORING_OUTPUT_DIR")
    if not folder:
        pytest.skip("requires native setup authoring outputs via KM_AUTHORING_OUTPUT_DIR")
    path = Path(folder) / f"{name}.kicad_pcb"
    original = path.read_bytes()
    source = KiCadPcb.from_file(path)
    before = copy.deepcopy(source.__dict__)
    assert source.grid_origin_mm == grid
    flags = pcb_setup_tenting(source)
    assert ((flags.front, flags.back) if flags is not None else None) == tenting
    artifact = render_pcb_svg_composition(source, ["F.SilkS"], styles={},
        group_id="authored-setup-source", config=_PcbSvgConfig())
    assert "<path" in artifact.svg_text or "<line" in artifact.svg_text
    assert source.__dict__ == before and path.read_bytes() == original
