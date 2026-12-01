"""Public workflow tests for BOM, PnP, and JLC manufacturing commands."""

from __future__ import annotations

import json
import subprocess
import sys
import zipfile
from pathlib import Path
from typing import cast

import pytest
from kicad_cruncher.bom_pnp_model import (
    load_bom_pnp_config,
    normalize_pnp_entries,
    pnp_table_rows,
    write_bom_pnp_config,
)
from kicad_cruncher.config_json import load_json_config
from kicad_cruncher.kicad_manufacturing_design import (
    KiCadManufacturingDesign,
    KiCadPnpEntry,
)
from kicad_monkey.testing.corpus import real_world_case, real_world_cases

_PROJECT_ROOT = Path(__file__).resolve().parents[2]
# Every real_world project with a board; the command smoke needs one of them.
_REAL_WORLD_PROJECTS = tuple(
    pytest.param(case.project, id=case.key) for case in real_world_cases() if case.board is not None
)
_COMMAND_PROJECT = real_world_case("yoshi_mainboard_A").project


def _run_cli(*args: str, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    """Run the current checkout's CLI through the active Python environment."""
    return subprocess.run(
        [sys.executable, "-m", "kicad_cruncher", *args],
        cwd=cwd or _PROJECT_ROOT,
        capture_output=True,
        text=True,
        check=False,
    )


def _bom_by_ref(rows: list[dict[str, object]]) -> dict[str, dict[str, object]]:
    return {str(row["designator"]): row for row in rows}


def _placement_refs(payload: dict[str, object]) -> set[str]:
    placements = payload["placements"]
    assert isinstance(placements, list)
    return {str(row["designator"]) for row in placements}


def _pnp_by_ref(rows: list[KiCadPnpEntry]) -> dict[str, KiCadPnpEntry]:
    return {row.designator: row for row in rows}


def _dnp_refs(bom: dict[str, dict[str, object]]) -> set[str]:
    return {ref for ref, row in bom.items() if row["dnp"] is not False}


def _bom_excluded_placed_refs(design: KiCadManufacturingDesign, variant: str | None) -> set[str]:
    """Placed parts the BOM leaves out on purpose (KiCad's ``exclude_from_bom``)."""
    placed = {row.designator for row in design.to_pnp(variant)}
    in_bom = {row.designator for row in design.to_pnp(variant, exclude_no_bom=True)}
    return placed - in_bom


def test_default_bom_pnp_config_template_documents_and_loads(tmp_path: Path) -> None:
    """Verify the generated generic config is documented JSONC."""
    config_path = tmp_path / "bom.config"

    write_bom_pnp_config(config_path)

    text = config_path.read_text(encoding="utf-8")
    assert text.startswith("// KiCad Cruncher BOM/PnP/JLC config.")
    assert "Variant mode Options: base, all, named." in text
    assert "BOM source mode; merged currently resolves like schematic" in text
    assert "PnP artifact kinds to emit Options: json, csv, xlsx, jlc-cpl, jlc-cpl-xlsx." in text
    assert "Placement position mode; uses the KiCad footprint placement point" in text
    assert "aux axis / drill-place file origin" in text

    parsed_json = load_json_config(config_path)
    assert parsed_json["schema"] == "kicad_cruncher.bom.config.a0"
    pnp_json = parsed_json["pnp"]
    assert isinstance(pnp_json, dict)
    pnp_config = cast(dict[str, object], pnp_json)
    assert pnp_config["position_mode"] == "component-center"
    loaded = load_bom_pnp_config(config_path)
    assert loaded.bom_outputs == ("raw-json", "grouped-xlsx")
    assert loaded.pnp_outputs == ("json", "csv")
    assert loaded.bom_group_fields == ("mfg", "mpn", "description")
    assert loaded.pnp_position_mode == "component-center"
    assert loaded.output_dir_template == "{Command}"

    legacy_config_path = tmp_path / "old-schema-bom.config"
    parsed_json["schema"] = "kicad_cruncher.bom.config.unsupported"
    legacy_config_path.write_text(json.dumps(parsed_json), encoding="utf-8")
    with pytest.raises(ValueError, match="Unsupported BOM/PnP config schema"):
        load_bom_pnp_config(legacy_config_path)


@pytest.mark.parametrize("project_path", _REAL_WORLD_PROJECTS)
def test_variants_drive_bom_and_pnp_selection(project_path: Path) -> None:
    """For the base design and every variant, PnP places no DNP part.

    Parts marked ``exclude_from_bom`` stay in PnP on purpose; every other
    placed part is a fitted BOM row.
    """
    design = KiCadManufacturingDesign.from_file(project_path)
    variants = design.get_variants()
    assert len(variants) == len(set(variants))

    for variant in (None, *variants):
        bom = _bom_by_ref(design.to_bom(variant) if variant else design.to_bom())
        placed = set(_pnp_by_ref(design.to_pnp(variant) if variant else design.to_pnp()))
        assert not placed & _dnp_refs(bom), (variant, sorted(placed & _dnp_refs(bom)))
        excluded = _bom_excluded_placed_refs(design, variant)
        assert not excluded & set(bom), (variant, sorted(excluded & set(bom)))
        fitted = {ref for ref, row in bom.items() if row["dnp"] is False}
        assert placed - excluded <= fitted, (variant, sorted(placed - excluded - fitted))


@pytest.mark.parametrize("project_path", _REAL_WORLD_PROJECTS)
def test_pnp_configured_table_fields_resolve_virtual_fields(project_path: Path) -> None:
    """Verify configured PnP fields carry each placement's generated values."""
    design = KiCadManufacturingDesign.from_file(project_path)
    placements = normalize_pnp_entries(design.to_pnp(), units="mm")

    rows = pnp_table_rows(
        placements,
        fields=("designator", "units", "center_x", "center_y", "rotation"),
    )

    assert len(rows) == len(placements)
    assert {row["designator"] for row in rows} == {entry.designator for entry in placements}
    assert all(row["units"] == "mm" for row in rows)


def test_bom_pnp_and_jlc_commands_emit_variant_outputs(tmp_path: Path) -> None:
    """Verify the public commands generate reviewable variant manufacturing files."""
    bom_dir = tmp_path / "bom"
    pnp_dir = tmp_path / "pnp"
    jlc_root = tmp_path / "jlc"
    project = _COMMAND_PROJECT
    design = KiCadManufacturingDesign.from_file(project)
    variants = design.get_variants()
    variant_args = ["--variant", variants[0]] if variants else []
    suffix = f"_{variants[0]}" if variants else ""

    bom_result = _run_cli(
        "bom",
        str(project),
        *variant_args,
        "--format",
        "raw-json",
        "-o",
        str(bom_dir),
    )
    assert bom_result.returncode == 0, bom_result.stderr
    bom_path = bom_dir / f"{project.stem}{suffix}_bom.json"
    bom = _bom_by_ref(json.loads(bom_path.read_text(encoding="utf-8")))
    fitted = {ref for ref, row in bom.items() if row["dnp"] is False}

    pnp_result = _run_cli(
        "pnp",
        str(project),
        *variant_args,
        "--format",
        "json",
        "-o",
        str(pnp_dir),
    )
    assert pnp_result.returncode == 0, pnp_result.stderr
    pnp_path = pnp_dir / f"{project.stem}{suffix}_pnp.json"
    pnp_payload = json.loads(pnp_path.read_text(encoding="utf-8"))
    assert pnp_payload["schema"] == "kicad_cruncher.pnp.a0"
    pnp_refs = _placement_refs(pnp_payload)
    assert pnp_refs
    assert not pnp_refs & _dnp_refs(bom), sorted(pnp_refs & _dnp_refs(bom))
    excluded = _bom_excluded_placed_refs(design, variants[0] if variants else None)
    assert pnp_refs - excluded <= fitted, sorted(pnp_refs - excluded - fitted)

    jlc_result = _run_cli(
        "jlc",
        str(project),
        *variant_args,
        "-o",
        str(jlc_root),
    )
    assert jlc_result.returncode == 0, jlc_result.stderr
    bom_workbooks = list(jlc_root.rglob("*_jlc-xlsx.xlsx"))
    cpl_workbooks = list(jlc_root.rglob("*_jlc-cpl-xlsx.xlsx"))
    assert len(bom_workbooks) == 1
    assert len(cpl_workbooks) == 1
    assert zipfile.is_zipfile(bom_workbooks[0])
    assert zipfile.is_zipfile(cpl_workbooks[0])
    assert (bom_workbooks[0].parent / "bom.config.used.json").exists()
