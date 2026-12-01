"""Contract and failure-boundary tests for the D0 design-review manifest."""

from __future__ import annotations

import argparse
import copy
import json
import logging
from pathlib import Path
from typing import Any

import pytest
from jsonschema import Draft202012Validator
from kicad_cruncher import kicad_cruncher_cmd_design as design_cmd

_PACKAGE_ROOT = Path(__file__).resolve().parents[2]
_SCHEMA_PATH = _PACKAGE_ROOT / "docs" / "contracts" / "design_review_manifest.d0.schema.json"


def _manifest() -> dict[str, Any]:
    return {
        "schema": "kicad_cruncher.design_review_manifest.d0",
        "status": "complete",
        "input": "C:/fixture/demo.kicad_pro",
        "root_kind": "design",
        "files": {
            "readme": "README.md",
            "review_summary": "review_summary.json",
            "compilation": "compilation.json",
            "report": "design_review_report.json",
        },
        "designs": [
            {
                "definition_id": "demo",
                "prefix": "",
                "files": {
                    "bom": "bom.csv",
                    "notes": "notes.json",
                },
                "sheets": [
                    {
                        "sheet": "demo.kicad_sch",
                        "sheet_name": "demo",
                        "sheet_path": "/",
                        "sheet_number": 1,
                        "sheet_count": 1,
                        "page_ref": "/root",
                        "status": "written",
                        "svg": "schematics/demo.svg",
                        "layout": "schematics/demo.layout.json",
                    }
                ],
                "boards": [
                    {
                        "board": "demo",
                        "source_file": "demo.kicad_pcb",
                        "status": "written",
                        "pnp": "pcb/pnp.csv",
                        "board_summary": "pcb/board_summary.json",
                        "routing_context": "pcb/routing_context.json",
                        "svg_manifest": "pcb/manifest.json",
                        "layers": [
                            {
                                "layer": "F.Cu",
                                "file": "pcb/layers/F.Cu.svg",
                                "included_layers": ["F.Cu", "Edge.Cuts"],
                                "drill_slot_record_count": 0,
                            }
                        ],
                        "views": [],
                    }
                ],
            }
        ],
        "issues": [],
        "design_facts": {
            "backend": "kicad-monkey-native",
            "engine_version": "0.5.0",
            "source_snapshot_sha256": "1" * 64,
            "compilation_sha256": "2" * 64,
        },
    }


def _validator() -> Draft202012Validator:
    schema = json.loads(_SCHEMA_PATH.read_text(encoding="utf-8"))
    Draft202012Validator.check_schema(schema)
    return Draft202012Validator(schema)


def test_design_review_manifest_schema_accepts_native_and_python_wire() -> None:
    validator = _validator()
    native = _manifest()
    validator.validate(native)

    python_only = copy.deepcopy(native)
    del python_only["design_facts"]
    validator.validate(python_only)


@pytest.mark.parametrize(
    "mutate",
    (
        lambda value: value.update({"unexpected": True}),
        lambda value: value["files"].update({"unexpected": "x"}),
        lambda value: value["designs"][0]["sheets"][0].update({"unexpected": True}),
        lambda value: value["design_facts"].update({"compilation_sha256": "A" * 64}),
        lambda value: value["files"].__setitem__("review_summary", "/absolute.json"),
        lambda value: value["files"].__setitem__("review_summary", "C:/absolute.json"),
        lambda value: value["files"].__setitem__("review_summary", "nested\\artifact.json"),
        lambda value: value["files"].__setitem__("review_summary", "."),
        lambda value: value["files"].__setitem__("review_summary", ".."),
        lambda value: value["files"].__setitem__("review_summary", "nested/./artifact.json"),
        lambda value: value["files"].__setitem__("review_summary", "nested/../artifact.json"),
        lambda value: value["files"].__setitem__("review_summary", "nested//artifact.json"),
    ),
)
def test_design_review_manifest_schema_rejects_non_wire_mutations(mutate: Any) -> None:
    manifest = _manifest()
    mutate(manifest)
    assert list(_validator().iter_errors(manifest))


def test_prepublication_manifest_validation_requires_contained_existing_files(
    tmp_path: Path,
) -> None:
    manifest = _manifest()
    for relative in design_cmd._manifest_artifact_paths(manifest):
        artifact = tmp_path.joinpath(*relative.split("/"))
        artifact.parent.mkdir(parents=True, exist_ok=True)
        artifact.write_bytes(b"fixture")

    design_cmd._validate_design_review_manifest_artifacts(manifest, tmp_path)

    manifest["files"]["review_summary"] = "nested/../escape.json"
    with pytest.raises(ValueError, match="not safe bundle-relative"):
        design_cmd._validate_design_review_manifest_artifacts(manifest, tmp_path)

    manifest["files"]["review_summary"] = "missing.json"
    with pytest.raises(ValueError, match="does not exist before publication"):
        design_cmd._validate_design_review_manifest_artifacts(manifest, tmp_path)


def test_cmd_design_failure_leaves_new_destination_absent(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    source = tmp_path / "demo.kicad_sch"
    source.write_text("(kicad_sch)", encoding="utf-8")
    output = tmp_path / "review"

    def fail(*_args: object, **_kwargs: object) -> object:
        raise RuntimeError("native sentinel failure")

    monkeypatch.setattr(design_cmd, "write_design_review_bundle", fail)
    args = argparse.Namespace(file=str(source), output=output, no_indexes=False)
    with caplog.at_level(logging.ERROR):
        assert design_cmd.cmd_design(args) == 1

    assert not output.exists()
    assert "Design review generation failed: native sentinel failure" in caplog.text


def test_cmd_design_handles_output_resolution_failure_without_traceback(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    caplog: pytest.LogCaptureFixture,
) -> None:
    source = tmp_path / "demo.kicad_sch"
    source.write_text("(kicad_sch)", encoding="utf-8")

    def fail(_output: Path | None) -> Path:
        raise OSError("output resolution sentinel failure")

    monkeypatch.setattr(design_cmd, "_resolve_design_output_dir", fail)
    args = argparse.Namespace(file=str(source), output=tmp_path / "review", no_indexes=False)
    with caplog.at_level(logging.ERROR):
        assert design_cmd.cmd_design(args) == 1

    assert "Design review generation failed: output resolution sentinel failure" in caplog.text
