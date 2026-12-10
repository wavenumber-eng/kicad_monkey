"""Tests for Slice C: external 3D STEP resolution, KiCad prefs, and kcr pcb embed-models."""

from __future__ import annotations

import base64
import json
import subprocess
import sys
from pathlib import Path

import pytest
import zstandard
from kicad_monkey import KiCadFootprint, KiCadPcb, decode_embedded_file
from kicad_monkey.kicad_environment import KiCadEnvironment
from kicad_monkey.kicad_model import EmbeddedFile
from kicad_monkey.kicad_model_resolver import PcbStepModelResolver

from kicad_cruncher._cli import main as cli_main
from kicad_cruncher.kicad_cruncher_pcb_embed_models import (
    EmbedModelsOptions,
    embed_models_in_file,
)

_STEP_A = (
    b"ISO-10303-21;\n"
    b"HEADER;\n"
    b"FILE_DESCRIPTION(('cube-a'),'2;1');\n"
    b"FILE_NAME('cube_a.step','2026-11-30',(''),(''),'','','');\n"
    b"FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n"
    b"ENDSEC;\n"
    b"DATA;\n"
    b"#10=CARTESIAN_POINT('',(0.,0.,0.));\n"
    b"ENDSEC;\n"
    b"END-ISO-10303-21;\n"
)

_STEP_B = (
    b"ISO-10303-21;\n"
    b"HEADER;\n"
    b"FILE_DESCRIPTION(('cube-b'),'2;1');\n"
    b"FILE_NAME('cube_b.step','2026-11-30',(''),(''),'','','');\n"
    b"FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\n"
    b"ENDSEC;\n"
    b"DATA;\n"
    b"#10=CARTESIAN_POINT('',(1.,2.,3.));\n"
    b"ENDSEC;\n"
    b"END-ISO-10303-21;\n"
)

_WRL_DUMMY = b"#VRML V2.0 utf8\nShape { geometry Box { size 1 1 1 } }\n"


def _write_test_board(path: Path, footprints_sexp: str, extra_board_sexp: str = "") -> Path:
    text = f"""(kicad_pcb
\t(version 20241229)
\t(generator "pcbnew")
\t(generator_version "9.0")
\t(general
\t\t(thickness 1.6)
\t)
\t(paper "A4")
\t(layers
\t\t(0 "F.Cu" signal)
\t\t(31 "B.Cu" signal)
\t\t(44 "Edge.Cuts" user)
\t)
\t(gr_rect
\t\t(start 0 0)
\t\t(end 30 20)
\t\t(stroke (width 0.1) (type solid))
\t\t(fill none)
\t\t(layer "Edge.Cuts")
\t)
{footprints_sexp}
{extra_board_sexp}
\t(embedded_fonts no)
)
"""
    path.write_text(text, encoding="utf-8")
    return path


def test_kicad_native_embedded_file_has_content_size_and_mmh3() -> None:
    """EmbeddedFile.from_kicad_bytes must emit KiCad 10.0.8 native zstd + MMH3-128."""
    ef = EmbeddedFile.from_kicad_bytes("part.step", "model", _STEP_A)
    assert ef.name == "part.step"
    assert ef.file_type == "model"
    assert ef.data_presence == "encoded"
    assert len(ef.checksum) == 32
    assert ef.checksum == ef.checksum.upper()

    compressed = base64.b64decode(ef.data, validate=True)
    params = zstandard.get_frame_parameters(compressed)
    assert params.content_size == len(_STEP_A)
    assert decode_embedded_file(ef) == _STEP_A

    empty = EmbeddedFile.from_kicad_bytes("empty.bin", "other", b"")
    assert empty.data_presence == "empty"
    assert empty.data == ""
    assert empty.checksum == ""
    assert decode_embedded_file(empty) == b""


def test_kicad_environment_respects_kicad_config_home(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """KICAD_CONFIG_HOME overrides config discovery on all platforms."""
    cfg_root = tmp_path / "kicad_cfg"
    ver_dir = cfg_root / "10.0"
    ver_dir.mkdir(parents=True)
    extra_dir = tmp_path / "company_3d"
    extra_dir.mkdir()
    common_json = ver_dir / "kicad_common.json"
    common_json.write_text(
        json.dumps(
            {
                "environment": {
                    "vars": {
                        "COMPANY_3D": str(extra_dir),
                    }
                },
                "system": {
                    "extra_3d_search_dirs": [str(extra_dir)],
                },
            }
        ),
        encoding="utf-8",
    )
    monkeypatch.setenv("KICAD_CONFIG_HOME", str(cfg_root))
    env = KiCadEnvironment()
    assert env._base_config_path() == cfg_root
    var_map = env.path_variable_map()
    assert var_map.get("COMPANY_3D") == str(extra_dir)
    assert extra_dir in env.extra_3d_model_search_dirs()


def test_kcr_kicad_prefs_json_exposes_3d_model_paths(
    capsys: pytest.CaptureFixture[str],
) -> None:
    """kcr kicad prefs --json must expose 3D model vars and search dirs."""
    with pytest.raises(SystemExit) as excinfo:
        cli_main(["--no-color", "kicad", "prefs", "--json"])
    assert excinfo.value.code == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["schema"] == "kicad_cruncher.kicad.prefs.a0"
    assert isinstance(payload["preferences"], list)
    if payload["preferences"]:
        first = payload["preferences"][0]
        assert "model_dir_vars" in first
        assert "env_vars" in first
        assert "extra_3d_search_dirs" in first
        assert isinstance(first["model_dir_vars"], dict)
        assert isinstance(first["extra_3d_search_dirs"], list)


def test_unified_step_resolver_external_wrl_sibling_wrl_only_and_embedded_only(
    tmp_path: Path,
) -> None:
    """PcbStepModelResolver resolves embedded, external, .wrl->.step, warns on WRL-only, and honors embedded_only."""
    models_dir = tmp_path / "models"
    models_dir.mkdir()
    (models_dir / "direct.step").write_bytes(_STEP_A)
    (models_dir / "has_sibling.wrl").write_bytes(_WRL_DUMMY)
    (models_dir / "has_sibling.step").write_bytes(_STEP_B)
    (models_dir / "wrl_only.wrl").write_bytes(_WRL_DUMMY)

    embedded_entry = EmbeddedFile.from_kicad_bytes("already.step", "model", _STEP_A)
    embedded_block = (
        f'\t(embedded_files\n'
        f'\t\t(file\n'
        f'\t\t\t(name "{embedded_entry.name}")\n'
        f'\t\t\t(type model)\n'
        f'\t\t\t(data |{embedded_entry.data}|)\n'
        f'\t\t\t(checksum "{embedded_entry.checksum}")\n'
        f'\t\t)\n'
        f'\t)'
    )
    footprints = """
\t(footprint "Lib:R1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
\t\t(model "kicad-embed://already.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:R2" (layer "F.Cu") (at 10 5)
\t\t(property "Reference" "R2" (at 0 0) (layer "F.SilkS"))
\t\t(model "${CUSTOM_3D}/direct.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:R3" (layer "F.Cu") (at 15 5)
\t\t(property "Reference" "R3" (at 0 0) (layer "F.SilkS"))
\t\t(model "${CUSTOM_3D}/has_sibling.wrl" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:R4" (layer "F.Cu") (at 20 5)
\t\t(property "Reference" "R4" (at 0 0) (layer "F.SilkS"))
\t\t(model "${CUSTOM_3D}/wrl_only.wrl" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:R5" (layer "F.Cu") (at 25 5)
\t\t(property "Reference" "R5" (at 0 0) (layer "F.SilkS"))
\t\t(model "${CUSTOM_3D}/missing.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
"""
    board_path = _write_test_board(tmp_path / "board.kicad_pcb", footprints, embedded_block)
    pcb = KiCadPcb.from_file(board_path)

    resolver = PcbStepModelResolver(
        pcb,
        project_root=tmp_path,
        embedded_only=False,
        env={"CUSTOM_3D": str(models_dir)},
        include_installed_kicad=False,
    )
    warnings: list[str] = []
    by_ref = {}
    for fp in pcb.footprints:
        ref = fp.get_property_value("Reference", "?")
        by_ref[ref] = resolver.resolve_model(fp, fp.models[0], reference=ref, warnings=warnings)

    assert by_ref["R1"] is not None and by_ref["R1"].source == "embedded"
    assert by_ref["R2"] is not None and by_ref["R2"].source == "external" and by_ref["R2"].data == _STEP_A
    assert by_ref["R3"] is not None and by_ref["R3"].source == "wrl_sibling" and by_ref["R3"].data == _STEP_B
    assert by_ref["R4"] is None  # WRL-only never converted!
    assert by_ref["R5"] is None

    assert resolver.summary.embedded == 1
    assert resolver.summary.external == 1
    assert resolver.summary.wrl_sibling == 1
    assert [ref for ref, _ in resolver.summary.wrl_only] == ["R4"]
    assert [ref for ref, _, _ in resolver.summary.unresolved] == ["R5"]

    msgs = resolver.summary.summary_messages()
    assert any(lvl == "info" and "1 embedded" in d and "1 external" in d and "1 via .wrl->.step" in d for lvl, _, d in msgs)
    assert any(lvl == "warn" and "R4" in d for lvl, _, d in msgs)
    assert any(lvl == "warn" and "R5" in d for lvl, _, d in msgs)

    # Now verify --embedded-only skips external models while keeping R1 embedded
    strict = PcbStepModelResolver(
        pcb,
        project_root=tmp_path,
        embedded_only=True,
        env={"CUSTOM_3D": str(models_dir)},
        include_installed_kicad=False,
    )
    assert strict.resolve_model(pcb.footprints[0], pcb.footprints[0].models[0], reference="R1") is not None
    assert strict.resolve_model(pcb.footprints[1], pcb.footprints[1].models[0], reference="R2") is None
    assert strict.resolve_model(pcb.footprints[2], pcb.footprints[2].models[0], reference="R3") is None


def test_pcb_embed_models_dedupe_collision_wrl_upgrade_and_roundtrip(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    """kcr pcb embed-models deduplicates by SHA-256, disambiguates basename collisions,
    upgrades .wrl->.step siblings, skips WRL-only, preserves non-model embedded files and poses."""
    dir_a = tmp_path / "lib_a"
    dir_b = tmp_path / "lib_b"
    dir_a.mkdir()
    dir_b.mkdir()
    (dir_a / "body.step").write_bytes(_STEP_A)
    (dir_b / "body.step").write_bytes(_STEP_B)  # Same basename, different bytes!
    (dir_a / "diode.wrl").write_bytes(_WRL_DUMMY)
    (dir_a / "diode.step").write_bytes(_STEP_B)  # Same bytes as dir_b/body.step!
    (dir_a / "legacy_only.wrl").write_bytes(_WRL_DUMMY)

    worksheet_entry = EmbeddedFile.from_kicad_bytes("sheet.kicad_wks", "worksheet", b"(kicad_wks)")
    extra = (
        f'\t(embedded_files\n'
        f'\t\t(file\n'
        f'\t\t\t(name "{worksheet_entry.name}")\n'
        f'\t\t\t(type worksheet)\n'
        f'\t\t\t(data |{worksheet_entry.data}|)\n'
        f'\t\t\t(checksum "{worksheet_entry.checksum}")\n'
        f'\t\t)\n'
        f'\t)'
    )
    footprints = """
\t(footprint "Lib:R1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
\t\t(model "${LIB_A}/body.step" (offset (xyz 1 2 3)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 90)))
\t)
\t(footprint "Lib:R2" (layer "F.Cu") (at 10 5)
\t\t(property "Reference" "R2" (at 0 0) (layer "F.SilkS"))
\t\t(model "${LIB_A}/body.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:U1" (layer "F.Cu") (at 15 5)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(model "${LIB_B}/body.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:D1" (layer "F.Cu") (at 20 5)
\t\t(property "Reference" "D1" (at 0 0) (layer "F.SilkS"))
\t\t(model "${LIB_A}/diode.wrl" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:J1" (layer "F.Cu") (at 25 5)
\t\t(property "Reference" "J1" (at 0 0) (layer "F.SilkS"))
\t\t(model "${LIB_A}/legacy_only.wrl" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
"""
    board_path = _write_test_board(tmp_path / "demo.kicad_pcb", footprints, extra)
    original_text = board_path.read_text(encoding="utf-8")
    monkeypatch.setenv("LIB_A", str(dir_a))
    monkeypatch.setenv("LIB_B", str(dir_b))

    # 1. Dry-run must NOT modify board on disk
    dry = embed_models_in_file(
        board_path,
        options=EmbedModelsOptions(dry_run=True, include_installed_kicad=False),
    )
    assert dry.dry_run and not dry.wrote_file and dry.changed
    assert dry.models_embedded == 3  # R1, R2, U1
    assert dry.models_wrl_upgraded == 1  # D1
    assert dry.unique_payloads == 2  # _STEP_A and _STEP_B deduplicated!
    assert len(dry.issues) == 1 and dry.issues[0].kind == "wrl_only" and dry.issues[0].reference == "J1"
    assert board_path.read_text(encoding="utf-8") == original_text

    # 2. Real CLI invocation with --backup and --json
    with pytest.raises(SystemExit) as excinfo:
        cli_main(
            [
                "--no-color",
                "pcb",
                "embed-models",
                str(board_path),
                "--backup",
                "--no-installed-kicad",
                "--json",
            ]
        )
    assert excinfo.value.code == 0
    report = json.loads(capsys.readouterr().out)
    assert report["schema"] == "kicad_cruncher.pcb_embed_models.a0"
    assert report["wrote_file"] is True
    assert report["counts"]["embedded_new"] == 3
    assert report["counts"]["wrl_upgraded_to_step"] == 1
    assert report["counts"]["unique_payloads"] == 2
    assert report["counts"]["wrl_only_skipped"] == 1
    assert (tmp_path / "demo.kicad_pcb.bak").is_file()

    # 3. Reload written board and verify structure, poses, checksums, and non-model preservation
    reloaded = KiCadPcb.from_file(board_path)
    wks = [e for e in reloaded.embedded_files if e.file_type == "worksheet"]
    models = [e for e in reloaded.embedded_files if e.file_type == "model"]
    assert len(wks) == 1 and wks[0].name == "sheet.kicad_wks"
    assert len(models) == 2  # Deduplicated!
    for entry in models:
        assert len(entry.checksum) == 32  # KiCad 10.0.8 MMH3-128!
        raw = decode_embedded_file(entry)
        assert raw in (_STEP_A, _STEP_B)

    fp_by_ref = {fp.get_property_value("Reference", ""): fp for fp in reloaded.footprints}
    assert fp_by_ref["R1"].models[0].path == "kicad-embed://body.step"
    assert fp_by_ref["R2"].models[0].path == "kicad-embed://body.step"
    assert fp_by_ref["R1"].models[0].offset == (1.0, 2.0, 3.0)
    assert fp_by_ref["R1"].models[0].rotate == (0.0, 0.0, 90.0)
    # U1 and D1 share _STEP_B bytes, disambiguated from body.step!
    assert fp_by_ref["U1"].models[0].path.startswith("kicad-embed://body__")
    assert fp_by_ref["D1"].models[0].path == fp_by_ref["U1"].models[0].path
    # J1 WRL-only left untouched!
    assert fp_by_ref["J1"].models[0].path == "${LIB_A}/legacy_only.wrl"

    # 4. Second run should be idempotent (no changes)
    again = embed_models_in_file(
        board_path,
        options=EmbedModelsOptions(include_installed_kicad=False),
    )
    assert not again.changed and not again.wrote_file
    assert again.models_already_embedded == 4


def test_pcb_embed_models_re_embed_consolidates_and_prunes(tmp_path: Path) -> None:
    """--re-embed upgrades SHA-256 footprint-scope models to deduplicated board-scope MMH3-128 and prunes orphans."""
    sha_entry = EmbeddedFile.from_bytes("old.step", "model", _STEP_A)
    assert len(sha_entry.checksum) == 64  # Legacy SHA-256
    orphan = EmbeddedFile.from_bytes("orphan.step", "model", _STEP_B)

    footprints = f"""
\t(footprint "Lib:R1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
\t\t(model "kicad-embed://old.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t\t(embedded_files
\t\t\t(file (name "old.step") (type model) (data |{sha_entry.data}|) (checksum "{sha_entry.checksum}"))
\t\t)
\t)
\t(footprint "Lib:R2" (layer "F.Cu") (at 10 5)
\t\t(property "Reference" "R2" (at 0 0) (layer "F.SilkS"))
\t\t(model "kicad-embed://old.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t\t(embedded_files
\t\t\t(file (name "old.step") (type model) (data |{sha_entry.data}|) (checksum "{sha_entry.checksum}"))
\t\t)
\t)
"""
    extra = (
        f'\t(embedded_files\n'
        f'\t\t(file (name "orphan.step") (type model) (data |{orphan.data}|) (checksum "{orphan.checksum}"))\n'
        f'\t)'
    )
    board_path = _write_test_board(tmp_path / "reembed.kicad_pcb", footprints, extra)

    out_path = tmp_path / "reembedded.kicad_pcb"
    res = embed_models_in_file(
        board_path,
        options=EmbedModelsOptions(
            output_path=out_path,
            re_embed=True,
            include_installed_kicad=False,
        ),
    )
    assert res.wrote_file
    assert res.models_re_encoded == 2
    assert res.unique_payloads == 1
    assert res.pruned_entries >= 3  # 1 orphan board entry + 2 footprint-scope copies

    reloaded = KiCadPcb.from_file(out_path)
    assert len(reloaded.embedded_files) == 1
    assert reloaded.embedded_files[0].name == "old.step"
    assert len(reloaded.embedded_files[0].checksum) == 32  # Upgraded to MMH3-128!
    assert decode_embedded_file(reloaded.embedded_files[0]) == _STEP_A
    assert all(len(fp.embedded_files) == 0 for fp in reloaded.footprints)


def test_pcb_embed_models_standalone_footprint(tmp_path: Path) -> None:
    """kcr pcb embed-models also embeds models into standalone .kicad_mod footprints."""
    (tmp_path / "chip.step").write_bytes(_STEP_A)
    mod_path = tmp_path / "Chip.kicad_mod"
    mod_path.write_text(
        """(footprint "Chip"
\t(version 20241229)
\t(generator "pcbnew")
\t(layer "F.Cu")
\t(property "Reference" "REF**" (at 0 0) (layer "F.SilkS"))
\t(model "chip.step"
\t\t(offset (xyz 0 0 0))
\t\t(scale (xyz 1 1 1))
\t\t(rotate (xyz 0 0 0))
\t)
)
""",
        encoding="utf-8",
    )
    res = embed_models_in_file(
        mod_path,
        options=EmbedModelsOptions(include_installed_kicad=False),
    )
    assert res.scope == "footprint"
    assert res.wrote_file and res.models_embedded == 1 and res.unique_payloads == 1

    reloaded = KiCadFootprint.from_file(mod_path)
    assert reloaded.models[0].path == "kicad-embed://chip.step"
    assert len(reloaded.embedded_files) == 1
    assert len(reloaded.embedded_files[0].checksum) == 32
    assert decode_embedded_file(reloaded.embedded_files[0]) == _STEP_A


def test_pcb_embed_models_re_embed_preserves_embedded_wrl_and_ignores_env_flag(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """--re-embed must NOT strip referenced kicad-embed://*.wrl payloads, and
    embed-models must still embed external STEP models even if KCR_EMBEDDED_MODELS_ONLY=1."""
    monkeypatch.setenv("KCR_EMBEDDED_MODELS_ONLY", "1")
    (tmp_path / "ext.step").write_bytes(_STEP_A)
    wrl_entry = EmbeddedFile.from_kicad_bytes("legacy.wrl", "model", _WRL_DUMMY)

    footprints = """
\t(footprint "Lib:R1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
\t\t(model "kicad-embed://legacy.wrl" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:R2" (layer "F.Cu") (at 10 5)
\t\t(property "Reference" "R2" (at 0 0) (layer "F.SilkS"))
\t\t(model "ext.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
"""
    extra = (
        f'\t(embedded_files\n'
        f'\t\t(file (name "legacy.wrl") (type model) (data |{wrl_entry.data}|) (checksum "{wrl_entry.checksum}"))\n'
        f'\t)'
    )
    board_path = _write_test_board(tmp_path / "preserve_wrl.kicad_pcb", footprints, extra)
    res = embed_models_in_file(
        board_path,
        options=EmbedModelsOptions(re_embed=True, include_installed_kicad=False),
    )
    assert res.wrote_file
    assert res.models_embedded == 1
    assert any(i.kind == "wrl_only" and i.reference == "R1" for i in res.issues)

    reloaded = KiCadPcb.from_file(board_path)
    names = {e.name for e in reloaded.embedded_files}
    assert "legacy.wrl" in names
    assert "ext.step" in names


def test_project_lib_embed_board_models_flag(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """kcr project-lib --embed-board-models must embed external STEP models cleanly."""
    (tmp_path / "res.step").write_bytes(_STEP_A)
    pro_path = tmp_path / "mini.kicad_pro"
    pro_path.write_text('{"meta": {"filename": "mini.kicad_pro", "version": 1}}\n', encoding="utf-8")
    footprints = """
\t(footprint "Lib:R1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
\t\t(model "res.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
"""
    board_path = _write_test_board(tmp_path / "mini.kicad_pcb", footprints)
    out_dir = tmp_path / "out-lib"
    monkeypatch.chdir(tmp_path)

    with pytest.raises(SystemExit) as excinfo:
        cli_main(
            [
                "--no-color",
                "project-lib",
                str(pro_path),
                "-o",
                str(out_dir),
                "--no-update-library-tables",
                "--embed-board-models",
            ]
        )
    assert excinfo.value.code == 0

    reloaded = KiCadPcb.from_file(board_path)
    assert reloaded.footprints[0].models[0].path == "kicad-embed://res.step"
    assert any(e.name == "res.step" for e in reloaded.embedded_files)


def test_pcb_embed_models_refs_filter_and_apply(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """--refs limits embedding to selected footprints and preserves unselected ones."""
    (tmp_path / "a.step").write_bytes(_STEP_A)
    (tmp_path / "b.step").write_bytes(_STEP_B)
    existing = EmbeddedFile.from_kicad_bytes("keep.step", "model", _STEP_B)

    footprints = """
\t(footprint "LocalLib:U1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(model "a.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "LocalLib:U2" (layer "F.Cu") (at 10 5)
\t\t(property "Reference" "U2" (at 0 0) (layer "F.SilkS"))
\t\t(model "b.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "LocalLib:U3" (layer "F.Cu") (at 15 5)
\t\t(property "Reference" "U3" (at 0 0) (layer "F.SilkS"))
\t\t(model "kicad-embed://keep.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
"""
    extra = (
        f'\t(embedded_files\n'
        f'\t\t(file (name "keep.step") (type model) (data |{existing.data}|) (checksum "{existing.checksum}"))\n'
        f'\t)'
    )
    board_path = _write_test_board(tmp_path / "refs.kicad_pcb", footprints, extra)

    with pytest.raises(SystemExit) as excinfo:
        cli_main(
            [
                "--no-color",
                "pcb",
                "embed-models",
                str(board_path),
                "--apply",
                "--refs",
                "U1",
                "--prune-unused",
                "--no-installed-kicad",
                "--json",
            ]
        )
    assert excinfo.value.code == 0
    report = json.loads(capsys.readouterr().out)
    assert report["counts"]["embedded_new"] == 1
    assert report["wrote_file"] is True

    reloaded = KiCadPcb.from_file(board_path)
    fp_by_ref = {fp.get_property_value("Reference", ""): fp for fp in reloaded.footprints}
    assert fp_by_ref["U1"].models[0].path == "kicad-embed://a.step"
    assert fp_by_ref["U2"].models[0].path == "b.step"  # untouched!
    assert fp_by_ref["U3"].models[0].path == "kicad-embed://keep.step"
    names = {e.name for e in reloaded.embedded_files}
    assert {"a.step", "keep.step"}.issubset(names)

    # --apply and --dry-run must be mutually exclusive
    with pytest.raises(SystemExit) as conflict:
        cli_main(["pcb", "embed-models", str(board_path), "--apply", "--dry-run"])
    assert conflict.value.code != 0


def test_pcb_embed_models_update_project_library(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """--update-project-library mirrors embedded STEP payloads into matching project-local .kicad_mod files."""
    (tmp_path / "ic.step").write_bytes(_STEP_A)
    pretty_dir = tmp_path / "libs" / "MyParts.pretty"
    pretty_dir.mkdir(parents=True)
    mod_path = pretty_dir / "IC_Pkg.kicad_mod"
    mod_path.write_text(
        """(footprint "IC_Pkg"
\t(version 20241229)
\t(generator "pcbnew")
\t(layer "F.Cu")
\t(property "Reference" "REF**" (at 0 0) (layer "F.SilkS"))
\t(model "ic.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
)
""",
        encoding="utf-8",
    )
    (tmp_path / "fp-lib-table").write_text(
        '(fp_lib_table\n'
        '  (version 7)\n'
        '  (lib (name "MyParts")(type "KiCad")(uri "${KIPRJMOD}/libs/MyParts.pretty")(options "")(descr ""))\n'
        ')\n',
        encoding="utf-8",
    )
    footprints = """
\t(footprint "MyParts:IC_Pkg" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(model "ic.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
"""
    board_path = _write_test_board(tmp_path / "proj.kicad_pcb", footprints)

    with pytest.raises(SystemExit) as excinfo:
        cli_main(
            [
                "--no-color",
                "pcb",
                "embed-models",
                str(board_path),
                "--apply",
                "--update-project-library",
                "--no-installed-kicad",
                "--json",
            ]
        )
    assert excinfo.value.code == 0
    report = json.loads(capsys.readouterr().out)
    assert len(report["updated_library_footprints"]) == 1
    assert Path(report["updated_library_footprints"][0]).resolve() == mod_path.resolve()

    reloaded_mod = KiCadFootprint.from_file(mod_path)
    assert reloaded_mod.models[0].path == "kicad-embed://ic.step"
    assert len(reloaded_mod.embedded_files) == 1
    assert len(reloaded_mod.embedded_files[0].checksum) == 32
    assert decode_embedded_file(reloaded_mod.embedded_files[0]) == _STEP_A


def test_pcb_embed_models_blocks_on_kicad_lock_file(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Presence of KiCad .lck lock file blocks in-place writes, while --dry-run and -o succeed."""
    (tmp_path / "part.step").write_bytes(_STEP_A)
    footprints = """
\t(footprint "Lib:U1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(model "part.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
"""
    board_path = _write_test_board(tmp_path / "locked.kicad_pcb", footprints)
    original_text = board_path.read_text(encoding="utf-8")
    lock_file = tmp_path / "~locked.kicad_pcb.lck"
    lock_file.write_text("pid=1234\n", encoding="utf-8")

    # 1. In-place --apply must fail with exit 1 and leave board untouched
    with pytest.raises(SystemExit) as excinfo:
        cli_main(
            [
                "--no-color",
                "pcb",
                "embed-models",
                str(board_path),
                "--apply",
                "--no-installed-kicad",
                "--json",
            ]
        )
    assert excinfo.value.code == 1
    err_payload = json.loads(capsys.readouterr().out)
    assert "lock file" in err_payload["error"].lower()
    assert board_path.read_text(encoding="utf-8") == original_text

    # 2. --dry-run must still succeed
    dry = embed_models_in_file(
        board_path,
        options=EmbedModelsOptions(dry_run=True, include_installed_kicad=False),
    )
    assert dry.dry_run and dry.models_embedded == 1

    # 3. Writing to a separate -o output file must still succeed
    out_path = tmp_path / "locked_out.kicad_pcb"
    out_res = embed_models_in_file(
        board_path,
        options=EmbedModelsOptions(output_path=out_path, include_installed_kicad=False),
    )
    assert out_res.wrote_file and out_path.is_file()
    assert board_path.read_text(encoding="utf-8") == original_text


def test_pcb_embed_models_fp_lib_table_sexp_cross_lib_guard_and_reembed_refs(
    tmp_path: Path,
) -> None:
    """Audit regressions: S-exp fp-lib-table parsing, no cross-lib mutation,
    -o rejected with --update-project-library, --re-embed + --refs deduplication,
    and WeakKeyDictionary GC freedom for resolve_board_step_resolver."""
    import gc
    import weakref

    from kicad_monkey.kicad_model_resolver import resolve_board_step_resolver

    (tmp_path / "ic.step").write_bytes(_STEP_A)
    nested_pretty = tmp_path / "a" / "b" / "PhysicalName.pretty"
    nested_pretty.mkdir(parents=True)
    mod_path = nested_pretty / "SharedPkg.kicad_mod"
    mod_text = """(footprint "SharedPkg"
\t(version 20241229)
\t(generator "pcbnew")
\t(layer "F.Cu")
\t(property "Reference" "REF**" (at 0 0) (layer "F.SilkS"))
\t(model "ic.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
)
"""
    mod_path.write_text(mod_text, encoding="utf-8")
    (tmp_path / "fp-lib-table").write_text(
        '(fp_lib_table\n'
        '  (version 7)\n'
        '  (lib (name "AliasLib")(type "KiCad")(uri "${KIPRJMOD}/a/b/PhysicalName.pretty")(options "")(descr ""))\n'
        ')\n',
        encoding="utf-8",
    )

    # 1. Cross-library GlobalLib:SharedPkg must NOT mutate AliasLib/SharedPkg.kicad_mod
    global_board = _write_test_board(
        tmp_path / "global.kicad_pcb",
        """
\t(footprint "GlobalLib:SharedPkg" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(model "ic.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
""",
    )
    res_global = embed_models_in_file(
        global_board,
        options=EmbedModelsOptions(update_project_library=True, include_installed_kicad=False),
    )
    assert res_global.updated_library_footprints == []
    assert mod_path.read_text(encoding="utf-8") == mod_text

    # 2. AliasLib:SharedPkg resolves through S-exp fp-lib-table (depth 2, different folder name!)
    alias_board = _write_test_board(
        tmp_path / "alias.kicad_pcb",
        """
\t(footprint "AliasLib:SharedPkg" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(model "ic.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
""",
    )
    # Combining -o with --update-project-library must raise before mutating anything
    with pytest.raises(RuntimeError, match="cannot be combined with -o/--output"):
        embed_models_in_file(
            alias_board,
            options=EmbedModelsOptions(
                output_path=tmp_path / "out.kicad_pcb",
                update_project_library=True,
                include_installed_kicad=False,
            ),
        )
    assert not (tmp_path / "out.kicad_pcb").exists()

    res_alias = embed_models_in_file(
        alias_board,
        options=EmbedModelsOptions(update_project_library=True, include_installed_kicad=False),
    )
    assert len(res_alias.updated_library_footprints) == 1
    assert KiCadFootprint.from_file(mod_path).models[0].path == "kicad-embed://ic.step"

    # 3. --re-embed + --refs sharing the same board-level payload must NOT duplicate entries
    shared = EmbeddedFile.from_kicad_bytes("pkg.step", "model", _STEP_A)
    shared_board = _write_test_board(
        tmp_path / "shared.kicad_pcb",
        """
\t(footprint "Lib:U1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(model "kicad-embed://pkg.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
\t(footprint "Lib:U2" (layer "F.Cu") (at 10 5)
\t\t(property "Reference" "U2" (at 0 0) (layer "F.SilkS"))
\t\t(model "kicad-embed://pkg.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
""",
        f'\t(embedded_files (file (name "pkg.step") (type model) (data |{shared.data}|) (checksum "{shared.checksum}")))',
    )
    res_shared = embed_models_in_file(
        shared_board,
        options=EmbedModelsOptions(re_embed=True, refs=("U1",), include_installed_kicad=False),
    )
    assert res_shared.unique_payloads == 1
    reloaded_shared = KiCadPcb.from_file(shared_board)
    assert [e.name for e in reloaded_shared.embedded_files] == ["pkg.step"]

    # 4. WeakKeyDictionary resolver cache must NOT pin KiCadPcb from GC
    tmp_pcb = KiCadPcb.from_file(shared_board)
    ref_pcb = weakref.ref(tmp_pcb)
    _ = resolve_board_step_resolver(tmp_pcb)
    del tmp_pcb
    gc.collect()
    assert ref_pcb() is None


def test_pcb_embed_models_preserves_kicad10_generated_uuid_order(tmp_path: Path) -> None:
    """Embedding STEP models on a KiCad 10 board must keep (uuid ...) first inside (generated ...)."""
    from kicad_cruncher.kicad_cruncher_pcb_clean import (
        build_pcb_clean_config,
        pcb_clean_operations_on_board,
    )

    (tmp_path / "pkg.step").write_bytes(_STEP_A)
    footprints = """
\t(footprint "Lib:U1" (layer "F.Cu") (at 5 5)
\t\t(property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
\t\t(model "pkg.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
\t)
"""
    gen_uuid = "bd13d2a7-97ce-4f51-a310-9587b947c704"
    mem_a = "02b5efcc-fe99-4825-b7f9-6907a1f4302b"
    mem_b = "0f23d4b7-2ac0-4ba1-9ae4-1d3a957b9a05"
    extra = f"""\t(generated
\t\t(uuid "{gen_uuid}")
\t\t(type tuning_pattern)
\t\t(name "Tuning Pattern")
\t\t(layer "F.Cu")
\t\t(origin (xy 10 20))
\t\t(members "{mem_a}" "{mem_b}")
\t)"""
    board_path = _write_test_board(tmp_path / "gen_uuid.kicad_pcb", footprints, extra)

    res = embed_models_in_file(
        board_path,
        options=EmbedModelsOptions(include_installed_kicad=False),
    )
    assert res.wrote_file
    assert res.models_embedded == 1

    written = board_path.read_text(encoding="utf-8")
    assert f'(generated\n\t\t(uuid "{gen_uuid}")' in written
    assert f'(members "{mem_a}" "{mem_b}")' in written

    reloaded = KiCadPcb.from_file(board_path)
    assert len(reloaded.generated_items) == 1
    gen = reloaded.generated_items[0]
    assert gen.uuid == gen_uuid
    assert gen.members == [mem_a, mem_b]
    assert [p.name for p in gen.properties] == ["origin"]

    # Cross-package check: pcb clean planner must see the real generated item UUID.
    cfg = build_pcb_clean_config(
        include_layers=["F.Cu"],
        exclude_layers=[],
        generated_graphics=True,
    )
    ops = pcb_clean_operations_on_board(reloaded, cfg)
    gen_ops = [op for op in ops if op.get("target") == "board.generated_item"]
    assert len(gen_ops) == 1
    assert gen_ops[0]["item_uuid"] == gen_uuid
