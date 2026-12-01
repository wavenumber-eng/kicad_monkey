"""Review coverage for the corpus's real-world and third-party project fixtures."""

from __future__ import annotations

from pathlib import Path

import pytest

from _suite_paths import TEST_CORPUS_ROOT
from kicad_monkey.kicad_project import KiCadProject
from kicad_monkey.testing.corpus import real_world_cases

pytestmark = pytest.mark.release


KICAD_ROOT = TEST_CORPUS_ROOT / "kicad"
PROJECT_CASES_ROOT = KICAD_ROOT / "projects"
GENERATED_DIR_NAMES = {"output", "review", "review_tmp", ".git", ".history"}


def _project_files() -> list[Path]:
    """Every staged project file: real_world cases, then third-party projects."""
    return sorted(
        {case.project for case in real_world_cases()}
        | set(PROJECT_CASES_ROOT.glob("*/input/**/*.kicad_pro"))
    )


def test_real_world_cases_name_their_root_project() -> None:
    """Every collected case names a root project that exists in its input."""
    cases = real_world_cases()
    assert cases
    for case in cases:
        assert case.project.is_file(), case.project
        assert case.project.parent == case.input_dir, case.key
        assert case.root_schematic.is_file(), case.root_schematic


def test_project_fixtures_exclude_generated_and_local_metadata() -> None:
    """Keep copied fixture inputs free of local metadata and generated output trees.

    A case's stored references live beside its input (``output/``,
    ``references/``), so only ``input/`` is checked.
    """
    roots = [
        *PROJECT_CASES_ROOT.glob("*/input"),
        *(case.input_dir for case in real_world_cases()),
    ]
    excluded_dirs = {
        path.relative_to(KICAD_ROOT).as_posix()
        for root in roots
        for path in root.rglob("*")
        if path.is_dir() and path.name in GENERATED_DIR_NAMES
    }

    assert excluded_dirs == set()


@pytest.mark.parametrize(
    "project_file",
    _project_files(),
    ids=lambda path: path.relative_to(KICAD_ROOT).as_posix(),
)
def test_project_files_load(project_file: Path) -> None:
    """Every staged project file should load as JSON project data."""
    project = KiCadProject.from_file(project_file)

    assert project.project_path == project_file
    assert project.raw
