"""L4_applications pytest configuration and shared corpus fixtures."""

import shutil
from pathlib import Path

import pytest

from kicad_monkey.testing.corpus import (
    get_kicad_common_footprints_dir,
    get_kicad_corpus_root,
    real_world_case,
    real_world_cases,
)
from _suite_paths import KICAD_MODULE_ROOT, KICAD_PACKAGE_ROOT

PROJECT_ROOT = KICAD_PACKAGE_ROOT
STRATUM_DIR = Path(__file__).parent
TESTS_DIR = STRATUM_DIR.parent

# One real project for fixtures that need any real board; the project tests
# themselves sweep every real_world case through REAL_WORLD_PROJECT_DIRS.
PROJECT_DIR = real_world_case("speedy_processing_module_C").input_dir
REAL_WORLD_PROJECT_DIRS = tuple(case.input_dir for case in real_world_cases())
FOOTPRINTS_DIR = get_kicad_common_footprints_dir()


# ============================================================================
# KiCad CLI Discovery
# ============================================================================

# Default KiCad CLI paths (Windows)
KICAD_CLI_PATHS = [
    Path("C:/Program Files/KiCad/9.0/bin/kicad-cli.exe"),
    Path("C:/Program Files/KiCad/8.0/bin/kicad-cli.exe"),
    Path("C:/Program Files/KiCad/7.0/bin/kicad-cli.exe"),
]


def find_kicad_cli() -> Path | None:
    """Find kicad-cli executable."""
    # Check PATH first
    cli = shutil.which("kicad-cli")
    if cli:
        return Path(cli)

    # Check common install locations
    for path in KICAD_CLI_PATHS:
        if path.exists():
            return path

    return None


# ============================================================================
# Fixtures
# ============================================================================

@pytest.fixture
def test_cases_dir() -> Path:
    """Return the KiCad corpus root for application tests."""
    return get_kicad_corpus_root()


@pytest.fixture
def project_dir() -> Path:
    """Return a real project's input directory."""
    return PROJECT_DIR


@pytest.fixture
def speedy_project_dir() -> Path:
    """Return the real_world Speedy processing module's input directory."""
    return PROJECT_DIR


@pytest.fixture
def footprints_dir() -> Path:
    """Return the shared footprints directory."""
    return FOOTPRINTS_DIR


@pytest.fixture
def kicad_cli():
    """Fixture that provides kicad-cli path or skips test."""
    cli = find_kicad_cli()
    if cli is None:
        pytest.skip("kicad-cli not found - skipping validation tests")
    return cli
