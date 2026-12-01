"""Public Python design CLI compatibility and native independence (D0 layout)."""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest
from jsonschema import Draft202012Validator
from kicad_cruncher import kicad_cruncher_cmd_design as design_cmd
from kicad_monkey.testing.synthetics import synthetic_case

_PACKAGE_ROOT = Path(__file__).resolve().parents[2]
_WORKSPACE = Path(__file__).resolve().parents[4]
_PROJECT = synthetic_case("assembly", "hlr") / "input" / "hlr_test.kicad_pro"
_SCHEMA = _PACKAGE_ROOT / "docs" / "contracts" / "design_review_manifest.d0.schema.json"
_NATIVE_EXE = _WORKSPACE / "missing-native-helper.exe"


def _console_script(name: str) -> Path:
    suffix = ".exe" if os.name == "nt" else ""
    candidate = Path(sys.executable).parent / f"{name}{suffix}"
    assert candidate.is_file(), f"installed console script is required: {candidate}"
    return candidate


def _entry_matrix() -> tuple[tuple[str, list[str]], ...]:
    return (
        ("kicad-cruncher-design", [str(_console_script("kicad-cruncher")), "design"]),
        ("kcr-design-review", [str(_console_script("kcr")), "design-review"]),
        ("python-module-dr", [sys.executable, "-m", "kicad_cruncher", "dr"]),
    )


def _hostile_native_env(*, executable: Path = _NATIVE_EXE) -> dict[str, str]:
    env = dict(os.environ)
    env.update(
        {
            "KICAD_CRUNCHER_NATIVE_DESIGN_FACTS": "1",
            "KICAD_CRUNCHER_NATIVE_PHYSICAL": "1",
            "KICAD_MONKEY_NATIVE": str(executable),
            "NO_COLOR": "1",
            "PYTHONUTF8": "1",
        }
    )
    return env


def _run(command: list[str], *, env: dict[str, str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        cwd=_WORKSPACE,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        timeout=180,
        check=False,
    )


def _load_manifest(output: Path) -> dict[str, Any]:
    manifest = json.loads((output / "design_review_manifest.json").read_text("utf-8"))
    schema = json.loads(_SCHEMA.read_text("utf-8"))
    Draft202012Validator(schema).validate(manifest)
    return manifest


def _artifact_files(manifest: dict[str, Any]) -> set[str]:
    return {"design_review_manifest.json", *design_cmd._manifest_artifact_paths(manifest)}


def _assert_python_bundle(output: Path) -> dict[str, Any]:
    manifest = _load_manifest(output)
    actual_files = {
        path.relative_to(output).as_posix() for path in output.rglob("*") if path.is_file()
    }
    assert actual_files == _artifact_files(manifest)
    assert manifest["schema"] == "kicad_cruncher.design_review_manifest.d0"
    assert manifest["status"] == "complete"
    assert manifest["files"]["readme"] == "README.md"
    assert manifest["files"]["review_summary"] == "review_summary.json"
    assert manifest["files"]["compilation"] == "compilation.json"
    assert manifest["files"]["report"] == "design_review_report.json"
    assert "design_facts" not in manifest

    design_entry = manifest["designs"][0]
    assert design_entry["files"]["bom"] == "bom.csv"
    assert design_entry["files"]["notes"] == "notes.json"
    sheets = design_entry["sheets"]
    boards = design_entry["boards"]
    assert len(sheets) == 1 and sheets[0]["status"] == "written"
    assert len(boards) == 1 and boards[0]["status"] == "written"
    layers = boards[0]["layers"]
    assert {item["layer"] for item in layers} == {"F.Cu", "B.Cu"}
    assert all(
        "kicad_monkey.pcb.svg.enrichment.a0" in (output / str(item["file"])).read_text("utf-8")
        for item in layers
    )
    return manifest


def _tree_digest(root: Path) -> dict[str, str]:
    manifest = _load_manifest(root)
    return {
        rel: hashlib.sha256((root / rel).read_bytes()).hexdigest()
        for rel in sorted(_artifact_files(manifest))
    }


def test_all_public_design_aliases_and_entrypoints_publish_the_exact_python_bundle(
    tmp_path: Path,
) -> None:
    assert _PROJECT.is_file()
    outputs: list[dict[str, str]] = []
    for name, prefix in _entry_matrix():
        output = tmp_path / name
        completed = _run([*prefix, str(_PROJECT), "-o", str(output)], env=_hostile_native_env())
        assert completed.returncode == 0, completed.stdout + completed.stderr
        assert completed.stdout == ""
        assert "Design Review" in completed.stderr
        assert "Design review" in completed.stderr
        assert "Traceback" not in completed.stderr
        _assert_python_bundle(output)
        outputs.append(_tree_digest(output))

    assert outputs[0] == outputs[1] == outputs[2]


def test_all_public_entrypoints_return_2_for_usage_errors_without_artifacts(
    tmp_path: Path,
) -> None:
    for name, prefix in _entry_matrix():
        output = tmp_path / name
        completed = _run(
            [*prefix, "--not-a-real-option", "-o", str(output)], env=_hostile_native_env()
        )
        assert completed.returncode == 2
        assert completed.stdout == ""
        assert "usage:" in completed.stderr
        assert "unrecognized arguments" in completed.stderr
        assert "Traceback" not in completed.stderr
        assert not output.exists()


def test_invalid_internal_manifest_fails_before_transactional_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("KICAD_CRUNCHER_NATIVE_DESIGN_FACTS", "1")
    monkeypatch.setenv("KICAD_CRUNCHER_NATIVE_PHYSICAL", "1")
    monkeypatch.setenv("KICAD_MONKEY_NATIVE", str(_NATIVE_EXE))
    original = design_cmd._render_schematic_svgs

    def unsafe_render(*args: object, **kwargs: object) -> tuple[Any, Any, Any]:
        sheets, report_pages, note_enrichment = original(*args, **kwargs)  # type: ignore[arg-type]
        sheets[0]["svg"] = "../escape.svg"
        return sheets, report_pages, note_enrichment

    monkeypatch.setattr(design_cmd, "_render_schematic_svgs", unsafe_render)
    output = tmp_path / "review"
    with pytest.raises(ValueError, match="not safe bundle-relative"):
        design_cmd.write_design_review_bundle(_PROJECT, output)

    assert not output.exists()
    assert list(tmp_path.glob(".kicad-cruncher-design-*")) == []
