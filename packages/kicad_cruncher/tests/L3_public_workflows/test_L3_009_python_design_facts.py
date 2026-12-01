"""Python D0 bundle generation stays independent of native providers."""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from kicad_cruncher import kicad_cruncher_cmd_design as design_cmd
from kicad_monkey import KiCadDesign, validate_compiled_schematic_graph

_SCHEMATIC = """(kicad_sch
  (version 20260306)
  (generator "eeschema")
  (generator_version "10.0")
  (uuid root)
  (paper "A4")
  (lib_symbols
    (symbol "Demo:One"
      (symbol "Demo:One_1_1"
        (pin passive line (at 0 0 0) (name "P") (number "1")))))
  (symbol
    (lib_id "Demo:One")
    (lib_name "Demo:One")
    (at 0 0 0)
    (uuid root-symbol)
    (property "Reference" "R1")
    (property "Value" "One"))
)
"""


def _write_project(root: Path) -> Path:
    project = root / "demo.kicad_pro"
    project.write_text("{}\n", encoding="utf-8")
    (root / "demo.kicad_sch").write_text(_SCHEMATIC, encoding="utf-8")
    return project


def test_design_bundle_uses_python_graph_and_netlist_with_native_flags(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    project = _write_project(tmp_path)
    monkeypatch.setenv("KICAD_CRUNCHER_NATIVE_DESIGN_FACTS", "1")
    monkeypatch.setenv("KICAD_CRUNCHER_NATIVE_PHYSICAL", "1")
    monkeypatch.setenv("KICAD_MONKEY_NATIVE", str(tmp_path / "missing-native.exe"))

    expected = KiCadDesign.from_file(project)
    expected_graph = expected.to_json()["compiled_schematic_graph"]
    expected_netlist = expected.to_kicad_netlist_sexpr(tool="kicad_cruncher", date="")

    bundle = design_cmd.write_design_review_bundle(
        project, tmp_path / "review", include_source_docs=True
    )
    graph = json.loads(bundle.compilation_path.read_text("utf-8"))
    validate_compiled_schematic_graph(graph)
    assert graph == expected_graph

    summary = json.loads(bundle.review_summary_path.read_text("utf-8"))
    assert summary["schema"] == "kicad_cruncher.design_review_summary.a0"
    assert "R1" in summary["components"]
    assert bundle.bom_path.is_file()
    assert bundle.notes_path.is_file()
    assert bundle.report_path.is_file()

    src_by_kind = {doc["kind"]: bundle.output_dir / doc["file"] for doc in bundle.source_documents}
    assert src_by_kind["netlist_kicad_sexpr"].read_text("utf-8") == expected_netlist
    assert "design_facts" not in bundle.manifest
