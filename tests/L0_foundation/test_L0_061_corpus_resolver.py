"""Unit tests for the WN_TEST_CORPUS resolver and real_world case collection.

These build a small folder tree in ``tmp_path`` to exercise the resolver
itself. They are not a stand-in corpus for other tests.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from _suite_paths import resolve_test_corpus_output_path
from kicad_monkey.testing import corpus


def _write_case(
    real_world: Path,
    key: str,
    *,
    metadata_key: str | None = None,
    references: dict[str, str] | None = None,
) -> Path:
    case_dir = real_world / key
    (case_dir / "input").mkdir(parents=True)
    (case_dir / "input" / f"{key}.kicad_pro").write_text("{}", encoding="utf-8")
    metadata = {
        "schema": "wn_test_corpus.kicad_real_world_case.a0",
        "key": metadata_key or key,
        "origin": "wavenumber",
        "root_project": f"{key}.kicad_pro",
    }
    if references is not None:
        metadata["references"] = references
    (case_dir / corpus.CASE_METADATA_FILE).write_text(
        json.dumps(metadata), encoding="utf-8"
    )
    return case_dir


def test_corpus_root_comes_from_wn_test_corpus_only(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    (tmp_path / "kicad").mkdir()
    monkeypatch.setenv(corpus.CORPUS_ENV, str(tmp_path))

    assert corpus.get_test_corpus_root() == tmp_path
    assert corpus.get_kicad_corpus_root() == tmp_path / "kicad"


def test_unset_corpus_variable_is_a_clear_error(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv(corpus.CORPUS_ENV, raising=False)
    with pytest.raises(RuntimeError, match="WN_TEST_CORPUS is not set"):
        corpus.get_test_corpus_root()

    monkeypatch.setenv(corpus.CORPUS_ENV, "  ")
    with pytest.raises(RuntimeError, match="WN_TEST_CORPUS is not set"):
        corpus.get_kicad_corpus_root()


def test_missing_corpus_folders_fail_without_fallback(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv(corpus.CORPUS_ENV, str(tmp_path / "missing"))
    with pytest.raises(FileNotFoundError, match="WN_TEST_CORPUS not found"):
        corpus.get_test_corpus_root()

    monkeypatch.setenv(corpus.CORPUS_ENV, str(tmp_path))
    with pytest.raises(FileNotFoundError, match="KiCad corpus root not found"):
        corpus.get_kicad_corpus_root()


def test_real_world_cases_are_collected_from_their_metadata(tmp_path: Path) -> None:
    real_world = tmp_path / "kicad" / "real_world"
    _write_case(
        real_world,
        "board_B",
        references={
            "netlist": "reference_output/board_B.kicad_cli.net",
            "sch_svg": "reference_output/sch_svg",
            "sch_svg_bare": "reference_output/sch_svg_bare",
            "capture": "reference_output/kicad_cli_capture.json",
            "kicad_cli_version": "10.0.5",
        },
    )
    _write_case(real_world, "board_A")
    (real_world / "not_a_case").mkdir()

    cases = corpus.real_world_cases(tmp_path / "kicad")

    assert [case.key for case in cases] == ["board_A", "board_B"]
    first, second = cases
    assert first.case_dir == real_world / "board_A"
    assert first.input_dir == real_world / "board_A" / "input"
    assert first.project == real_world / "board_A" / "input" / "board_A.kicad_pro"
    assert first.root_schematic == first.project.with_suffix(".kicad_sch")
    assert first.board is None
    assert first.netlist is None and first.sch_svg is None
    assert first.kicad_cli_version is None
    assert first.origin == "wavenumber"

    (second.input_dir / "board_B.kicad_pcb").write_text("(kicad_pcb)", encoding="utf-8")
    assert second.board == second.input_dir / "board_B.kicad_pcb"
    assert second.netlist == second.case_dir / "reference_output" / "board_B.kicad_cli.net"
    assert second.sch_svg == second.case_dir / "reference_output" / "sch_svg"
    assert second.sch_svg_bare == second.case_dir / "reference_output" / "sch_svg_bare"
    assert second.capture == second.case_dir / "reference_output" / "kicad_cli_capture.json"
    assert second.kicad_cli_version == "10.0.5"

    assert corpus.real_world_case("board_B", tmp_path / "kicad") == second
    with pytest.raises(KeyError, match="board_C"):
        corpus.real_world_case("board_C", tmp_path / "kicad")


def test_real_world_cases_follow_the_corpus_variable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _write_case(tmp_path / "kicad" / "real_world", "board_A")
    monkeypatch.setenv(corpus.CORPUS_ENV, str(tmp_path))

    assert [case.key for case in corpus.real_world_cases()] == ["board_A"]
    assert corpus.real_world_case("board_A").project.name == "board_A.kicad_pro"


def test_case_metadata_key_must_name_its_folder(tmp_path: Path) -> None:
    _write_case(tmp_path / "kicad" / "real_world", "board_A", metadata_key="board_X")

    with pytest.raises(ValueError, match="differs from its folder name"):
        corpus.real_world_cases(tmp_path / "kicad")


def test_missing_real_world_folder_is_an_error(tmp_path: Path) -> None:
    (tmp_path / "kicad").mkdir()

    with pytest.raises(FileNotFoundError, match="real_world"):
        corpus.real_world_cases(tmp_path / "kicad")


def test_generated_output_mapping_stays_outside_the_corpus(tmp_path: Path) -> None:
    output = resolve_test_corpus_output_path({"output_root": "real_world/example/output"})
    assert output is not None
    for unsafe in ("../escape", "..\\escape", "/escape", "\\escape", "C:escape", "C:\\escape"):
        with pytest.raises(ValueError, match="Unsafe corpus output path"):
            resolve_test_corpus_output_path({"output_root": unsafe})
    try:
        corpus_root = corpus.get_test_corpus_root()
    except RuntimeError:
        corpus_root = tmp_path
    with pytest.raises(ValueError):
        output.resolve().relative_to(corpus_root.resolve())
