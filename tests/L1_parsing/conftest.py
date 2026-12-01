"""L1_parsing pytest configuration and fixtures."""

from pathlib import Path

import pytest

from kicad_monkey.kicad_pcb import KiCadPcb, from_kicad_pcb
from kicad_monkey.testing.corpus import (
    get_kicad_common_boards_dir,
    get_kicad_common_footprints_dir,
    get_kicad_common_reference_schematics_dir,
    get_kicad_common_reference_symbols_dir,
    get_kicad_common_reference_worksheets_dir,
    real_world_cases,
)
from _suite_paths import KICAD_MODULE_ROOT, KICAD_PACKAGE_ROOT

PROJECT_ROOT = KICAD_PACKAGE_ROOT
STRATUM_DIR = Path(__file__).parent


@pytest.fixture
def test_cases_dir() -> Path:
    """Return the shared KiCad board corpus directory."""
    return get_kicad_common_boards_dir()


@pytest.fixture
def board_test_cases_dir() -> Path:
    """Return the shared board corpus directory."""
    return get_kicad_common_boards_dir()


@pytest.fixture
def footprint_test_cases_dir() -> Path:
    """Return the shared footprint corpus directory."""
    return get_kicad_common_footprints_dir()


def _pcb_cases() -> list[tuple[str, Path]]:
    """Shared-corpus boards plus the board of every real_world case."""
    cases = [
        (path.parent.name, path)
        for path in sorted(get_kicad_common_boards_dir().glob("**/*.kicad_pcb"))
    ]
    cases.extend(
        (f"real_world/{case.key}", case.board)
        for case in real_world_cases()
        if case.board is not None
    )
    return cases


def get_all_pcb_files() -> list[Path]:
    """Discover every board the whole-board parser sweeps run over."""
    return [path for _case_id, path in _pcb_cases()]


def get_pcb_test_ids() -> list[str]:
    """Get human-readable test case IDs for PCB files."""
    return [case_id for case_id, _path in _pcb_cases()]


# =============================================================================
# One parsed board at a time
# =============================================================================
#
# The real_world boards are large, and the whole-board sweeps check many
# read-only properties of each one. ``pytest_collection_modifyitems`` runs a
# module's board-parametrized tests board by board, so this one-entry cache
# parses and round-trips each board once per module and holds only one board.

_BOARD_CACHE: dict[str, object] = {}


def parsed_pcb(pcb_path: Path) -> KiCadPcb:
    """Return the board parsed from ``pcb_path``; treat it as read-only."""
    key = str(pcb_path)
    if _BOARD_CACHE.get("path") != key:
        _BOARD_CACHE.clear()
        _BOARD_CACHE["path"] = key
        _BOARD_CACHE["pcb"] = from_kicad_pcb(pcb_path)
    return _BOARD_CACHE["pcb"]  # type: ignore[return-value]


def roundtrip_pcb(pcb_path: Path) -> tuple[KiCadPcb, str, KiCadPcb]:
    """Return ``(parsed, serialized, reparsed)`` for ``pcb_path``; read-only."""
    pcb1 = parsed_pcb(pcb_path)
    if "roundtrip" not in _BOARD_CACHE:
        output = pcb1.to_string()
        _BOARD_CACHE["roundtrip"] = (output, KiCadPcb.from_string(output))
    output, pcb2 = _BOARD_CACHE["roundtrip"]  # type: ignore[misc]
    return pcb1, output, pcb2


def pytest_collection_modifyitems(config: pytest.Config, items: list[pytest.Item]) -> None:
    """Run each module's ``pcb_path`` tests board by board, keeping module order."""
    def params(item: pytest.Item) -> dict[str, object]:
        return getattr(getattr(item, "callspec", None), "params", {})

    board_order: dict[str, int] | None = None
    start = 0
    while start < len(items):
        module = getattr(items[start], "module", None)
        end = start + 1
        while end < len(items) and getattr(items[end], "module", None) is module:
            end += 1
        block = items[start:end]
        in_stratum = Path(str(items[start].path)).parent == STRATUM_DIR
        if in_stratum and any("pcb_path" in params(item) for item in block):
            if board_order is None:
                board_order = {
                    str(path): index for index, path in enumerate(get_all_pcb_files())
                }
            order = board_order

            def board_rank(item: pytest.Item) -> int:
                path = params(item).get("pcb_path")
                return order.get(str(path), -1) if path is not None else -1

            items[start:end] = sorted(block, key=board_rank)
        start = end


def get_all_footprint_files() -> list[Path]:
    """Discover all .kicad_mod files in the shared KiCad footprint corpus."""
    return sorted(get_kicad_common_footprints_dir().glob("*.kicad_mod"))


def get_footprint_test_ids() -> list[str]:
    """Get human-readable test IDs (footprint filenames without extension)."""
    return [p.stem for p in get_all_footprint_files()]


def get_sample_footprints(max_count: int = 50) -> list[Path]:
    """Get a representative sample of footprints for faster testing."""
    all_fps = get_all_footprint_files()
    if len(all_fps) <= max_count:
        return all_fps

    # Take evenly spaced samples
    step = len(all_fps) // max_count
    return [all_fps[i] for i in range(0, len(all_fps), step)][:max_count]


def get_sample_footprint_ids(max_count: int = 50) -> list[str]:
    """Get IDs for sample footprints."""
    return [p.stem for p in get_sample_footprints(max_count)]


# =============================================================================
# Symbol Library Test Cases (stratum-local)
# =============================================================================

def get_symbol_files() -> list[Path]:
    """Discover all shared reference symbol libraries."""
    return sorted(get_kicad_common_reference_symbols_dir().glob("*.kicad_sym"))


def get_symbol_test_ids() -> list[str]:
    """Get human-readable test IDs (symbol filenames without extension)."""
    return [p.stem for p in get_symbol_files()]


# =============================================================================
# Schematic Test Cases (stratum-local)
# =============================================================================

def get_schematic_files() -> list[Path]:
    """Discover all shared reference schematics."""
    return sorted(get_kicad_common_reference_schematics_dir().glob("*.kicad_sch"))


def get_schematic_test_ids() -> list[str]:
    """Get human-readable test IDs (schematic filenames without extension)."""
    return [p.stem for p in get_schematic_files()]


def get_worksheet_files() -> list[Path]:
    """Discover all shared reference worksheets."""
    return sorted(get_kicad_common_reference_worksheets_dir().glob("*.kicad_wks"))


def get_worksheet_test_ids() -> list[str]:
    """Get human-readable worksheet IDs."""
    return [p.stem for p in get_worksheet_files()]
