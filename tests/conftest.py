from __future__ import annotations

import os

import pytest
from _native_test_profile import (
    SOURCE_FREE_NATIVE_MARKER,
    source_free_native_enabled,
)
from _suite_paths import (
    TESTS_REPO_ROOT,
    ensure_import_paths,
)

ensure_import_paths()
os.environ.setdefault("WN_TEST_SUITES_ROOT", str(TESTS_REPO_ROOT))


def _initialize_corpus_and_fonts() -> None:
    # Ordinary startup resolves WN_TEST_CORPUS (an unset variable is a clear
    # error) and publishes nothing else; tests read the corpus through
    # kicad_monkey.testing.corpus.
    from _suite_paths import TEST_CORPUS_ROOT  # noqa: F401

    # Preserve the same-oracle font setup for every ordinary suite selection.
    if not os.environ.get("KICAD_HARFBUZZ_DLL") or not os.environ.get(
        "KICAD_FONTCONFIG_DLL"
    ):
        from kicad_cli_resolver import resolve_kicad_cli

        oracle_cli = resolve_kicad_cli(required_capability="pcb_svg")
        if oracle_cli is not None:
            harfbuzz_dll = oracle_cli.parent / "harfbuzz.dll"
            if not os.environ.get("KICAD_HARFBUZZ_DLL") and harfbuzz_dll.is_file():
                os.environ["KICAD_HARFBUZZ_DLL"] = str(harfbuzz_dll)
            fontconfig_dll = oracle_cli.parent / "fontconfig-1.dll"
            if not os.environ.get("KICAD_FONTCONFIG_DLL") and fontconfig_dll.is_file():
                os.environ["KICAD_FONTCONFIG_DLL"] = str(fontconfig_dll)


if not source_free_native_enabled():
    _initialize_corpus_and_fonts()


def pytest_configure(config: pytest.Config) -> None:
    config.addinivalue_line(
        "markers",
        f"{SOURCE_FREE_NATIVE_MARKER}: supports startup without corpus or oracle setup",
    )


@pytest.fixture(autouse=True)
def _fresh_kicad_config_home(
    tmp_path_factory: pytest.TempPathFactory, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Each test gets its own fresh empty ``KICAD_CONFIG_HOME``.

    Test helpers run kicad-cli through ``kicad_cli_resolver.run_kicad_cli``,
    which makes one for every call; this also covers the product code a test
    calls in-process that runs kicad-cli itself (library validation, the render
    cache oracle), so no test reads or writes the real KiCad configuration.
    """
    monkeypatch.setenv("KICAD_CONFIG_HOME", str(tmp_path_factory.mktemp("kicad-config-home")))


def pytest_collection_finish(session: pytest.Session) -> None:
    if not source_free_native_enabled():
        return
    if not session.items:
        raise pytest.UsageError("source-free native Rack selection contains no tests")
    unmarked = [
        item.nodeid
        for item in session.items
        if item.get_closest_marker(SOURCE_FREE_NATIVE_MARKER) is None
    ]
    if unmarked:
        raise pytest.UsageError(
            "--source-free-native requires explicit source_free_native markers: "
            + ", ".join(unmarked)
        )
