"""Cruncher's real PCB loader consumes additive Monkey footprint attributes."""

import copy

import pytest
from kicad_cruncher.kicad_cruncher_cmd_pcb_layer_step import _load_kicad_pcb


@pytest.mark.parametrize("attributes", ["(attr smd) (attr dnp)", "(attr dnp) (attr smd)"])
def test_cruncher_pcb_loading_retains_repeated_attr_truth_without_input_mutation(
    tmp_path, attributes
):
    path = tmp_path / "attrs.kicad_pcb"
    text = f"""(kicad_pcb (version 20241229) (generator pcbnew)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
      (footprint "Test" (layer "F.Cu") (at 1 2)
        (property "Reference" "R1") {attributes}
        (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu"))))"""
    path.write_text(text, encoding="utf-8")
    board, resolved = _load_kicad_pcb(path, None)
    assert resolved == path.resolve()
    owner = board.footprints[0]
    before = copy.deepcopy(owner.__dict__)
    assert owner.is_dnp is True
    assert "smd" in owner.attr and len(owner.pads) == 1
    assert owner.__dict__ == before
    assert path.read_text(encoding="utf-8") == text
