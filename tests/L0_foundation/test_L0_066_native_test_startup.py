"""Exercise the native profile's isolation and ordinary startup preservation."""

from __future__ import annotations

import os
import runpy
from pathlib import Path
from types import SimpleNamespace
from typing import cast

import pytest
from _native_test_profile import (
    SOURCE_FREE_NATIVE_ENV,
    select_source_free_native_profile,
)
from kicad_monkey.testing import corpus

pytestmark = pytest.mark.source_free_native
TESTS_DIR = Path(__file__).resolve().parents[1]


def test_profile_requires_positive_run_selection_and_clears_inherited_state(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv(SOURCE_FREE_NATIVE_ENV, "1")
    assert select_source_free_native_profile(["run", "L0_065"]) == ["run", "L0_065"]
    assert SOURCE_FREE_NATIVE_ENV not in os.environ
    assert select_source_free_native_profile(
        ["run", "L0_065", "--source-free-native"]
    ) == ["run", "L0_065"]
    assert os.environ[SOURCE_FREE_NATIVE_ENV] == "1"
    with pytest.raises(ValueError, match="requires the Rack run command"):
        select_source_free_native_profile(["list", "--source-free-native"])


def test_source_free_paths_do_not_resolve_or_expose_a_corpus(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv(SOURCE_FREE_NATIVE_ENV, "1")

    def refuse_corpus() -> Path:
        pytest.fail("source-free startup attempted corpus resolution")

    monkeypatch.setattr(corpus, "get_test_corpus_root", refuse_corpus)
    namespace = runpy.run_path(str(TESTS_DIR / "_suite_paths.py"))
    assert "TEST_CORPUS_ROOT" not in namespace
    with pytest.raises(RuntimeError, match="cannot request a corpus root"):
        namespace["__getattr__"]("TEST_CORPUS_ROOT")


def test_ordinary_paths_still_resolve_the_selected_corpus(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.delenv(SOURCE_FREE_NATIVE_ENV, raising=False)
    resolutions: list[bool] = []

    def selected_corpus() -> Path:
        resolutions.append(True)
        return tmp_path

    monkeypatch.setattr(corpus, "get_test_corpus_root", selected_corpus)
    namespace = runpy.run_path(str(TESTS_DIR / "_suite_paths.py"))
    assert namespace["TEST_CORPUS_ROOT"] == tmp_path
    assert resolutions == [True]


def test_source_free_conftest_does_not_discover_the_rendering_oracle(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import kicad_cli_resolver

    monkeypatch.setenv(SOURCE_FREE_NATIVE_ENV, "1")

    def refuse_oracle(**_arguments: str) -> None:
        pytest.fail("source-free startup attempted rendering-oracle discovery")

    monkeypatch.setattr(kicad_cli_resolver, "resolve_kicad_cli", refuse_oracle)
    runpy.run_path(str(TESTS_DIR / "conftest.py"))


def test_ordinary_conftest_keeps_corpus_environment_and_oracle_setup(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    import _suite_paths
    import kicad_cli_resolver

    monkeypatch.setenv(SOURCE_FREE_NATIVE_ENV, "1")
    namespace = runpy.run_path(str(TESTS_DIR / "conftest.py"))
    monkeypatch.setitem(_suite_paths.__dict__, "TEST_CORPUS_ROOT", tmp_path)
    monkeypatch.setenv("WN_TEST_CORPUS", str(tmp_path))
    for name in ("KM_CORPUS", "KM_CORPUS_ROOT", "KM_CORPUS_OUTPUT_ROOT", "KM_CORPUS_RESOLVED_FROM"):
        monkeypatch.delenv(name, raising=False)
    monkeypatch.delenv("KICAD_HARFBUZZ_DLL", raising=False)
    monkeypatch.delenv("KICAD_FONTCONFIG_DLL", raising=False)
    calls: list[str] = []

    def selected_oracle(*, required_capability: str) -> None:
        calls.append(required_capability)

    monkeypatch.setattr(kicad_cli_resolver, "resolve_kicad_cli", selected_oracle)
    monkeypatch.delenv(SOURCE_FREE_NATIVE_ENV, raising=False)
    namespace["_initialize_corpus_and_fonts"]()
    assert os.environ["WN_TEST_CORPUS"] == str(tmp_path)
    assert not any(name.startswith("KM_CORPUS") for name in os.environ)
    assert calls == ["pcb_svg"]


def test_profile_admission_checks_all_selected_items_including_native_rows(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv(SOURCE_FREE_NATIVE_ENV, "1")
    namespace = runpy.run_path(str(TESTS_DIR / "conftest.py"))
    admit = namespace["pytest_collection_finish"]
    marked = SimpleNamespace(
        nodeid="test_source.py::Source[rust]",
        get_closest_marker=lambda _name: object(),
    )
    unmarked = SimpleNamespace(
        nodeid="test_render.py::Render[rust]",
        get_closest_marker=lambda _name: None,
    )
    admit(cast(pytest.Session, SimpleNamespace(items=[marked])))
    with pytest.raises(pytest.UsageError, match=r"Render\[rust\]"):
        admit(cast(pytest.Session, SimpleNamespace(items=[marked, unmarked])))
    with pytest.raises(pytest.UsageError, match="contains no tests"):
        admit(cast(pytest.Session, SimpleNamespace(items=[])))
    monkeypatch.delenv(SOURCE_FREE_NATIVE_ENV, raising=False)
    admit(cast(pytest.Session, SimpleNamespace(items=[unmarked])))
