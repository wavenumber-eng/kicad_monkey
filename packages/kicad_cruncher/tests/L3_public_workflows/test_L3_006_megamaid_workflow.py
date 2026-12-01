"""L3 public workflow tests for megamaid library extraction."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import pytest
from kicad_cruncher.kicad_cruncher_cmd_health import _health_payload
from kicad_monkey import find_all_elements, find_element, parse_sexp
from kicad_monkey.kicad_library_extraction import resolve_kicad_cli
from kicad_monkey.testing.corpus import real_world_case

_PROJECT_ROOT = Path(__file__).resolve().parents[2]
# The library workflows need one real project; its kicad-cli references supply
# the counts the bundle must agree with.
_REAL_CASE = real_world_case("taillight_C")
_REAL_PROJECT = _REAL_CASE.project


def _kicad_cli_netlist_counts() -> tuple[int, int]:
    assert _REAL_CASE.netlist is not None
    export = parse_sexp(_REAL_CASE.netlist.read_text(encoding="utf-8"))
    if isinstance(export, list) and export and export[0] != "export" and len(export) == 1:
        export = export[0]
    components = find_element(export, "components")
    nets = find_element(export, "nets")
    return len(find_all_elements(components, "comp")), len(find_all_elements(nets, "net"))


def _run_cli(*args: str) -> subprocess.CompletedProcess[str]:
    # The kcr process, and any kicad-cli it starts, reads a fresh empty
    # KICAD_CONFIG_HOME, never the real KiCad configuration.
    with tempfile.TemporaryDirectory(
        prefix="kicad-config-home-", ignore_cleanup_errors=True
    ) as home:
        return subprocess.run(
            [sys.executable, "-m", "kicad_cruncher", *args],
            cwd=_PROJECT_ROOT,
            env={**os.environ, "KICAD_CONFIG_HOME": home},
            capture_output=True,
            text=True,
            check=False,
        )


def _fake_kicad_cli(tmp_path: Path) -> tuple[Path, Path]:
    log_path = tmp_path / "fake-kicad-cli.log"
    if os.name == "nt":
        cli_path = tmp_path / "kicad-cli.cmd"
        cli_path.write_text(
            f'@echo off\r\necho %*>>"{log_path}"\r\nexit /b 0\r\n',
            encoding="utf-8",
        )
        return cli_path, log_path

    cli_path = tmp_path / "kicad-cli"
    cli_path.write_text(
        f"#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{log_path}'\nexit 0\n",
        encoding="utf-8",
    )
    cli_path.chmod(0o755)
    return cli_path, log_path


def test_megamaid_extracts_real_project_bundle(tmp_path: Path) -> None:
    """Verify megamaid writes a usable extraction bundle for the real-world fixture."""
    output_dir = tmp_path / "megamaid"
    result = _run_cli(
        "megamaid",
        str(_REAL_PROJECT),
        "--output",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr
    assert "Megamaid: extracting schematic symbols" in result.stdout
    assert "Megamaid: extracting embedded files, images, and bitmaps" in result.stdout
    assert "Megamaid: embedded assets: inventory found" in result.stdout
    assert "Megamaid: starting design review bundle" in result.stdout
    assert "Megamaid: design review: rendering schematic SVG" in result.stdout
    assert "Megamaid: design review: rendering PCB review SVG" in result.stdout
    assert "Megamaid: wrote design review bundle" in result.stdout

    manifest_path = output_dir / "megamaid_manifest.json"
    metadata_path = output_dir / "library_extraction.json"
    readme_path = output_dir / "README.md"
    symbols_dir = output_dir / "symbols"
    footprints_dir = output_dir / "footprints.pretty"
    models_dir = output_dir / "models"
    embedded_assets_dir = output_dir / "embedded_assets"
    design_review_dir = output_dir / "design_review"

    assert manifest_path.is_file()
    assert metadata_path.is_file()
    assert readme_path.is_file()
    assert symbols_dir.is_dir()
    assert footprints_dir.is_dir()
    assert models_dir.is_dir()
    assert embedded_assets_dir.is_dir()
    assert design_review_dir.is_dir()

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    metadata = json.loads(metadata_path.read_text(encoding="utf-8"))

    assert manifest["schema"] == "kicad_cruncher.megamaid_manifest.a0"
    assert manifest["mode"] == "internal"
    assert manifest["symbols"]["count"] >= 1
    assert manifest["footprints"]["count"] >= 1
    assert manifest["metadata"] == "library_extraction.json"
    assert manifest["embedded_assets"]["directory"] == "embedded_assets"
    assert manifest["embedded_assets"]["record_count"] == len(
        manifest["embedded_assets"]["records"]
    )
    assert manifest["design_review"]["directory"] == "design_review"
    assert manifest["design_review"]["manifest"] == "design_review/design_review_manifest.json"
    assert manifest["design_review"]["review_summary"] == "design_review/review_summary.json"
    assert manifest["design_review"]["compilation"] == "design_review/compilation.json"
    assert manifest["design_review"]["bom"] == "design_review/bom.csv"
    assert manifest["design_review"]["notes"] == "design_review/notes.json"
    assert manifest["design_review"]["report"] == "design_review/design_review_report.json"
    component_count, net_count = _kicad_cli_netlist_counts()
    assert manifest["design_review"]["component_count"] == component_count
    assert manifest["design_review"]["net_count"] == net_count
    assert _REAL_CASE.sch_svg is not None
    assert manifest["design_review"]["schematic_svg_count"] == len(
        list(_REAL_CASE.sch_svg.glob("*.svg"))
    )
    assert manifest["design_review"]["pcb_svg_count"] >= 1
    assert (output_dir / manifest["design_review"]["manifest"]).is_file()
    assert (output_dir / manifest["design_review"]["review_summary"]).is_file()
    assert (output_dir / manifest["design_review"]["compilation"]).is_file()
    assert (output_dir / manifest["design_review"]["bom"]).is_file()
    assert (output_dir / manifest["design_review"]["notes"]).is_file()
    assert (output_dir / manifest["design_review"]["report"]).is_file()
    assert all(
        (output_dir / path).is_file()
        for path in manifest["design_review"]["schematic_svgs"]
    )
    assert all((output_dir / path).is_file() for path in manifest["design_review"]["pcb_svgs"])
    assert metadata["schema"] == "kicad_cruncher.library_extraction_bundle.a0"
    assert metadata["mode"] == "internal"
    assert "assets" not in metadata
    assert len(metadata["symbols"]) == manifest["symbols"]["count"]
    assert len(metadata["footprints"]) == manifest["footprints"]["count"]

    assert len(list(symbols_dir.glob("*.kicad_sym"))) == manifest["symbols"]["count"]
    assert len(list(footprints_dir.glob("*.kicad_mod"))) == manifest["footprints"]["count"]
    model_count = sum(
        1 for path in models_dir.iterdir() if path.suffix.lower() in {".step", ".stp"}
    )
    assert model_count == manifest["models"]["count"]
    readme_text = readme_path.read_text(encoding="utf-8")
    assert "Embedded assets" in readme_text
    assert "Design review" in readme_text
    assert manifest["design_review"]["compilation"] in readme_text
    assert "non-destructive" in readme_text


def test_lib_extract_validate_kicad_cli_runs_stripped_symbols(tmp_path: Path) -> None:
    """Verify lib-extract validates generated stripped symbols through kicad-cli."""
    output_dir = tmp_path / "lib-extract"
    fake_cli, fake_cli_log = _fake_kicad_cli(tmp_path)
    result = _run_cli(
        "lib-extract",
        str(_REAL_PROJECT),
        "--output",
        str(output_dir),
        "--validate-kicad-cli",
        "--kicad-cli",
        str(fake_cli),
    )

    assert result.returncode == 0, result.stderr

    manifest = json.loads((output_dir / "lib_extract_manifest.json").read_text(encoding="utf-8"))
    metadata = json.loads((output_dir / "library_extraction.json").read_text(encoding="utf-8"))
    validation = manifest["validation"]
    assert validation["ok"] is True
    assert len(validation["symbol_results"]) == manifest["symbols"]["count"]
    assert all(item["ok"] for item in validation["symbol_results"])
    assert validation["footprint_result"]["ok"] is True
    assert len(metadata["symbols"]) == manifest["symbols"]["count"]
    assert all(
        symbol["raw_fields"].get("Reference") != "#PWR"
        for symbol in metadata["symbols"]
    )
    assert not any(
        symbol["name"].startswith("power:")
        for symbol in metadata["symbols"]
    )

    cli_calls = fake_cli_log.read_text(encoding="utf-8").splitlines()
    assert any(call.startswith("sym upgrade ") and ".kicad_sym" in call for call in cli_calls)
    assert any(call.startswith("fp upgrade ") and "footprints.pretty" in call for call in cli_calls)


def test_lib_extract_live_kicad_cli_accepts_stripped_symbols(tmp_path: Path) -> None:
    """Optionally verify generated stripped libraries with a real local kicad-cli."""
    kicad_cli = resolve_kicad_cli()
    if kicad_cli is None:
        pytest.skip("kicad-cli not found; install KiCad to run live library validation")

    output_dir = tmp_path / "lib-extract-live"
    result = _run_cli(
        "lib-extract",
        str(_REAL_PROJECT),
        "--output",
        str(output_dir),
        "--validate-kicad-cli",
        "--kicad-cli",
        str(kicad_cli),
    )

    assert result.returncode == 0, result.stderr

    manifest = json.loads((output_dir / "lib_extract_manifest.json").read_text(encoding="utf-8"))
    validation = manifest["validation"]
    assert validation["ok"] is True
    assert len(validation["symbol_results"]) == manifest["symbols"]["count"]
    assert validation["footprint_result"]["ok"] is True


def test_project_lib_extracts_real_project_bundle(tmp_path: Path) -> None:
    """Verify project-lib writes metadata-preserving project-local artifacts."""
    stem = _REAL_PROJECT.stem
    project_copy = tmp_path / stem
    shutil.copytree(_REAL_PROJECT.parent, project_copy)
    project_path = project_copy / _REAL_PROJECT.name
    output_dir = tmp_path / "project-lib"
    result = _run_cli(
        "project-lib",
        str(project_path),
        "--output",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr

    manifest_path = output_dir / "project_lib_manifest.json"
    metadata_path = output_dir / "library_extraction.json"
    symbols_dir = output_dir / stem
    footprints_dir = output_dir / f"{stem}.pretty"
    models_dir = output_dir / "models"

    assert manifest_path.is_file()
    assert metadata_path.is_file()
    assert symbols_dir.is_dir()
    assert footprints_dir.is_dir()
    assert not models_dir.exists()

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    metadata = json.loads(metadata_path.read_text(encoding="utf-8"))

    assert manifest["schema"] == "kicad_cruncher.project_lib_manifest.a0"
    assert manifest["mode"] == "project_local"
    assert manifest["symbols"]["directory"] == stem
    assert manifest["footprints"]["directory"] == f"{stem}.pretty"
    assert manifest["symbols"]["count"] >= 1
    assert manifest["footprints"]["count"] >= 1
    assert manifest["models"]["count"] == 0
    assert metadata["schema"] == "kicad_cruncher.library_extraction_bundle.a0"
    assert metadata["mode"] == "project_local"
    assert "assets" not in metadata
    assert len(metadata["symbols"]) == manifest["symbols"]["count"]
    assert len(metadata["footprints"]) == manifest["footprints"]["count"]
    assert manifest["library_tables"]["changed"] is True
    assert manifest["library_tables"]["symbol"]["action"] == "added"
    assert manifest["library_tables"]["footprint"]["action"] == "added"

    symbol_files = list(symbols_dir.glob("*.kicad_sym"))
    assert len(symbol_files) == manifest["symbols"]["count"]
    assert len(list(footprints_dir.glob("*.kicad_mod"))) == manifest["footprints"]["count"]
    footprint_names = {path.stem for path in footprints_dir.glob("*.kicad_mod")}
    for symbol_file in symbol_files:
        for link in re.findall(r'"Footprint" "([^"]+)"', symbol_file.read_text(encoding="utf-8")):
            if link.startswith(f"{stem}:"):
                assert link.split(":", 1)[1] in footprint_names, (symbol_file.name, link)

    assert stem in (project_copy / "sym-lib-table").read_text(encoding="utf-8")
    assert stem in (project_copy / "fp-lib-table").read_text(encoding="utf-8")


def test_project_lib_table_update_is_idempotent(tmp_path: Path) -> None:
    """Verify repeated project-lib runs do not duplicate local table entries."""
    project_copy = tmp_path / _REAL_PROJECT.stem
    shutil.copytree(_REAL_PROJECT.parent, project_copy)
    project_path = project_copy / _REAL_PROJECT.name
    output_dir = tmp_path / "project-lib"
    command = (
        "project-lib",
        str(project_path),
        "--output",
        str(output_dir),
        "--symbol-library-dir",
        "local-symbols",
        "--footprint-library-dir",
        "local-footprints",
        "--symbol-library-name",
        "local-symbols-nick",
        "--footprint-library-name",
        "local-footprints-nick",
    )

    first = _run_cli(*command)
    assert first.returncode == 0, first.stderr
    second = _run_cli(*command)
    assert second.returncode == 0, second.stderr

    manifest = json.loads((output_dir / "project_lib_manifest.json").read_text(encoding="utf-8"))
    assert manifest["symbols"]["directory"] == "local-symbols"
    assert manifest["footprints"]["directory"] == "local-footprints.pretty"
    assert manifest["library_tables"]["changed"] is False
    assert manifest["library_tables"]["symbol"]["action"] == "already_exists"
    assert manifest["library_tables"]["footprint"]["action"] == "already_exists"
    assert (project_copy / "sym-lib-table").read_text(encoding="utf-8").count(
        '(name "local-symbols-nick")'
    ) == 1
    assert (project_copy / "fp-lib-table").read_text(encoding="utf-8").count(
        '(name "local-footprints-nick")'
    ) == 1


def test_health_scans_real_project_assets(tmp_path: Path) -> None:
    """Verify health writes an asset diagnostic report."""
    output_dir = tmp_path / "health"
    result = _run_cli(
        "health",
        str(_REAL_PROJECT),
        "--output",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr

    report_path = output_dir / "project_health.json"
    readme_path = output_dir / "README.md"

    assert report_path.is_file()
    assert readme_path.is_file()
    assert "Project Health" in result.stderr
    assert "JSON" in result.stderr

    report = json.loads(report_path.read_text(encoding="utf-8"))

    assert report["schema"] == "kicad_cruncher.project_health.a0"
    assert "ok" in report
    assert report["summary"]["schematics"] >= 1
    assert report["summary"]["pcbs"] >= 1
    assert report["summary"]["model_references"] == len(report["assets"]["model_references"])
    readme = readme_path.read_text(encoding="utf-8")
    assert "project_health.json" in readme
    if report["summary"]["issues"]:
        assert "Issue kinds:" in readme


def test_health_payload_counts_footprints_without_models() -> None:
    """Verify placed footprints without model records are reported as health issues."""
    report = _health_payload(
        Path("project.kicad_pro"),
        {
            "schematics": [],
            "pcbs": ["board.kicad_pcb"],
            "symbol_libraries": [],
            "pretty_libraries": [],
            "footprint_files": [],
            "model_references": [],
            "footprints_without_models": [
                {
                    "footprint": "Device:R_0603",
                    "source_path": "board.kicad_pcb",
                    "designators": ["R1", "R2"],
                    "instance_count": 2,
                }
            ],
            "diagnostics": [],
        },
    )

    summary = report["summary"]
    issues = report["issues"]
    assert isinstance(summary, dict)
    assert isinstance(issues, dict)
    footprints_without_models = issues["footprints_without_models"]
    assert isinstance(footprints_without_models, list)
    first_footprint_issue = footprints_without_models[0]
    assert isinstance(first_footprint_issue, dict)

    assert report["ok"] is False
    assert summary["issues"] == 1
    assert summary["footprints_without_models"] == 1
    assert summary["footprint_instances_without_models"] == 2
    assert summary["issue_kinds"] == {"footprint_without_model": 1}
    assert first_footprint_issue["designators"] == ["R1", "R2"]


def test_health_payload_dedups_missing_model_across_libraries() -> None:
    """Verify one missing model file is counted once even with many references.

    Regression for issue #3: project-lib copies the footprint into the generated
    local library and leaves the model reference external, so the same missing
    STEP is scanned from both the base PCB and the library copy. Health must
    report one distinct missing model with both reference sites listed, not two.
    """
    missing_model = "${KICAD9_3DMODEL_DIR}/Diode_SMD.3dshapes/Diodes_UDFN2020-6_Type-F.step"
    report = _health_payload(
        Path("project.kicad_pro"),
        {
            "schematics": [],
            "pcbs": ["board.kicad_pcb"],
            "symbol_libraries": [],
            "pretty_libraries": [],
            "footprint_files": [],
            "model_references": [
                {
                    "source_kind": "footprint",
                    "source_path": "footprints.pretty/Diodes_UDFN2020-6.kicad_mod",
                    "owner": "Diodes_UDFN2020-6",
                    "model_path": missing_model,
                    "reference_kind": "env_var",
                    "resolved_path": "",
                    "exists": False,
                },
                {
                    "source_kind": "footprint",
                    "source_path": "local-library/Diodes_UDFN2020-6.kicad_mod",
                    "owner": "Diodes_UDFN2020-6",
                    "model_path": missing_model,
                    "reference_kind": "env_var",
                    "resolved_path": "",
                    "exists": False,
                },
            ],
            "footprints_without_models": [],
            "diagnostics": [],
        },
    )

    summary = report["summary"]
    issues = report["issues"]
    assert isinstance(summary, dict)
    assert isinstance(issues, dict)

    assert report["ok"] is False
    assert summary["model_references"] == 2
    assert summary["issues"] == 1
    assert summary["issue_kinds"] == {"missing_or_unresolved_model": 1}

    model_issues = issues["model_references"]
    assert isinstance(model_issues, list)
    assert len(model_issues) == 1
    grouped = model_issues[0]
    assert isinstance(grouped, dict)
    assert grouped["model_path"] == missing_model
    assert grouped["reference_count"] == 2
    references = grouped["references"]
    assert isinstance(references, list)
    assert {str(site["source_path"]) for site in references} == {
        "footprints.pretty/Diodes_UDFN2020-6.kicad_mod",
        "local-library/Diodes_UDFN2020-6.kicad_mod",
    }


def test_library_extract_alias_help_starts() -> None:
    """Verify the library extraction alias starts."""
    for alias in ("library-extract",):
        result = _run_cli(alias, "--help")

        assert result.returncode == 0, result.stderr
        assert "lib_cruncher ingestion bundle" in result.stdout


def test_project_lib_alias_help_starts() -> None:
    """Verify the project-local aliases are wired to the same command surface."""
    for alias in ("project-library", "project-local-lib", "local-library"):
        result = _run_cli(alias, "--help")

        assert result.returncode == 0, result.stderr
        assert "metadata-preserving project-local" in result.stdout


def test_project_health_old_name_is_not_registered() -> None:
    """Verify the pre-release health command rename has no compatibility alias."""
    result = _run_cli("project-health", "--help")

    assert result.returncode != 0
    assert "invalid choice" in result.stderr
