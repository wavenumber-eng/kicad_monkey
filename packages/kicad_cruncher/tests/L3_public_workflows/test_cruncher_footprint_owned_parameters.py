"""Cruncher library extraction consumes Monkey source records without flattening ownership."""

import copy

from kicad_monkey import KiCadFootprint, resolve_standalone_footprint_parameters


def test_cruncher_public_dependency_retains_exact_standalone_source_properties(tmp_path):
    from kicad_cruncher.kicad_cruncher_project_lib_relink import build_footprint_relink_map
    from kicad_monkey.kicad_library_extraction import (
        KiCadFootprintExtractionRecord,
        write_pretty_library,
    )
    path = tmp_path / "Owned.kicad_mod"
    path.write_text('''(footprint "Owned" (version 20240108) (layer "F.Cu")
      (property "Reference" "REF**") (property "Own Note" "")
      (property "own_note" "different"))''', encoding="utf-8")
    footprint = KiCadFootprint.from_file(path)
    before = copy.deepcopy(footprint.__dict__)
    record = KiCadFootprintExtractionRecord(
        name="Owned", library_link="Local:Owned", source_path=str(path),
        source_reference="", mode="library", footprint=footprint,
    )
    assert build_footprint_relink_map([record])["Local:Owned"] == "Owned"
    (written,) = write_pretty_library([record], tmp_path / "Output.pretty")
    assert resolve_standalone_footprint_parameters(KiCadFootprint.from_file(written)) == {
        "Own Note": "", "own_note": "different",
    }
    assert footprint.__dict__ == before
