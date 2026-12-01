"""The KiCad CLI R2 restore stops cleanly when no manifest build is in R2."""

from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

import pytest

RACK = {
    "id": "L0_067",
    "title": "KiCad CLI Restore Without An R2 Build",
    "purpose": {
        "checks": (
            "scripts/restore_kicad_cli_cache.py exits with status 2, names the "
            "manifest builds and how to stage one by hand, and downloads nothing "
            "when the manifest, or the requested build, has no r2_* fields."
        ),
        "because": (
            "The active oracle build is staged by hand and is not in R2; a restore "
            "attempt must say so instead of failing with a traceback."
        ),
    },
    "concerns": ["tools", "release"],
    "resources": [],
    "implementations": {
        "python": {
            "status": "implemented",
            "code": [
                {
                    "file": "scripts/restore_kicad_cli_cache.py",
                    "module": "restore_kicad_cli_cache",
                    "function": "main",
                }
            ],
        },
    },
    "test_case_type": "contract",
}

SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "restore_kicad_cli_cache.py"

MANIFEST_WITHOUT_R2 = """
cache_layout = "<short-hash>/{bin,share,lib,etc}"

[[versions]]
short_hash = "kicad-cli-10.0.8-recorder-7b8f21f121b4"
kicad_version = "10.0.8"
"""

MANIFEST_WITH_R2 = """
cache_layout = "<short-hash>/{bin,share,lib,etc}"

[[versions]]
short_hash = "kicad-cli-10.0.8-recorder-7b8f21f121b4"
kicad_version = "10.0.8"

[[versions]]
short_hash = "older-build"
kicad_version = "10.0.7"
r2_bucket = "bucket"
r2_prefix = "deps/v1/kicad-monkey/kicad-cli/older-build/"
r2_archive = "kicad-cli-bundle.zip"
r2_sha256 = "4e469a92deeb140e3b172689b868d1fa0b29498e627d3d1489e443f510e9c95a"
"""


def _restore_module(monkeypatch: pytest.MonkeyPatch):
    spec = importlib.util.spec_from_file_location("restore_kicad_cli_cache", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    # Its dataclasses look their module up in sys.modules.
    monkeypatch.setitem(sys.modules, "restore_kicad_cli_cache", module)
    spec.loader.exec_module(module)
    return module


def _no_s3_client(*args, **kwargs):
    raise AssertionError("restore must not contact R2")


def test_restore_without_any_r2_build_exits_2_and_names_manifest_builds(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    restore = _restore_module(monkeypatch)
    monkeypatch.setattr(restore, "_make_s3_client", _no_s3_client)
    manifest = tmp_path / "MANIFEST.toml"
    manifest.write_text(MANIFEST_WITHOUT_R2, encoding="utf-8")

    code = restore.main(
        [
            "--manifest",
            str(manifest),
            "--env-file",
            str(tmp_path / "missing.env"),
            "--cache-root",
            str(tmp_path / "cache"),
        ]
    )

    err = capsys.readouterr().err
    assert code == 2
    assert "manifest has no R2-backed kicad-cli versions" in err
    assert "manifest builds: kicad-cli-10.0.8-recorder-7b8f21f121b4" in err
    assert not (tmp_path / "cache").exists()


def test_restore_of_a_build_without_r2_fields_exits_2(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    restore = _restore_module(monkeypatch)
    monkeypatch.setattr(restore, "_make_s3_client", _no_s3_client)
    manifest = tmp_path / "MANIFEST.toml"
    manifest.write_text(MANIFEST_WITH_R2, encoding="utf-8")

    code = restore.main(
        [
            "--manifest",
            str(manifest),
            "--env-file",
            str(tmp_path / "missing.env"),
            "--short-hash",
            "kicad-cli-10.0.8-recorder-7b8f21f121b4",
            "--cache-root",
            str(tmp_path / "cache"),
        ]
    )

    err = capsys.readouterr().err
    assert code == 2
    assert (
        "manifest has no R2-backed version with "
        "short_hash='kicad-cli-10.0.8-recorder-7b8f21f121b4'"
    ) in err
    assert "manifest builds: kicad-cli-10.0.8-recorder-7b8f21f121b4, older-build" in err
    assert not (tmp_path / "cache").exists()


def test_restore_still_selects_an_r2_build_when_one_is_listed(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    restore = _restore_module(monkeypatch)
    manifest = tmp_path / "MANIFEST.toml"
    manifest.write_text(MANIFEST_WITH_R2, encoding="utf-8")

    entry = restore._select_cache_entry(manifest, None)

    assert entry.short_hash == "older-build"
    assert entry.r2_prefix == "deps/v1/kicad-monkey/kicad-cli/older-build/"
    assert entry.r2_archive == "kicad-cli-bundle.zip"
