"""
Subtest: Lossless Round-Trip Real-World Regressions (Fast Lane)
Stratum: L1_parsing
Purpose: Verify zero dropped S-expression tokens on targeted real KiCad 10 corpus fixtures
covering Issue #95 (StickHub), diameterless drill offsets (JumperlessV5r7), unlocked
footprint text, schematic body_style / hierarchical_label properties, symbols, and worksheets.
"""

from __future__ import annotations

from collections import Counter
import os
from pathlib import Path
from typing import Any

import pytest

from kicad_monkey import (
    KiCadFootprint,
    KiCadPcb,
    KiCadSchematic,
    KiCadSymbolLib,
    KiCadWorksheet,
)
from kicad_monkey.kicad_sexpr import SexpWriter, parse_sexp


def _corpus_root() -> Path | None:
    env = os.environ.get("WN_TEST_CORPUS")
    if not env:
        return None
    root = Path(env) / "kicad"
    return root if root.is_dir() else None


def _collect_edges(sexp: list) -> Counter[tuple[str, str]]:
    counter: Counter[tuple[str, str]] = Counter()
    stack: list[list[Any]] = [sexp]
    while stack:
        node = stack.pop()
        if not isinstance(node, list) or not node:
            continue
        tag = str(node[0])
        for child in node[1:]:
            if isinstance(child, list) and child:
                counter[(tag, str(child[0]))] += 1
                stack.append(child)
    return counter


def _require_fixture(rel_path: str) -> Path:
    root = _corpus_root()
    if root is None:
        pytest.skip("WN_TEST_CORPUS is not set")
    target = root / rel_path
    if not target.is_file():
        pytest.skip(f"Corpus fixture not found: {rel_path}")
    return target


@pytest.mark.parametrize(
    "rel_path",
    [
        "common/stickhub/input/StickHub.kicad_pcb",
    ],
)
def test_pcb_corpus_fixture_zero_dropped_tokens(rel_path: str) -> None:
    path = _require_fixture(rel_path)
    orig_sexp = parse_sexp(path.read_text(encoding="utf-8"))
    pcb = KiCadPcb.from_file(path)
    rt_sexp = parse_sexp(pcb.to_string())
    dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
    assert dropped == Counter(), f"{rel_path} dropped tokens: {dropped}"


@pytest.mark.parametrize(
    "rel_path",
    [
        "common/stickhub/input/StickHub.kicad_sch",
        "projects/nrf9151_feather/input/headers.kicad_sch",
    ],
)
def test_schematic_corpus_fixture_zero_dropped_tokens(rel_path: str) -> None:
    path = _require_fixture(rel_path)
    text = path.read_text(encoding="utf-8")
    orig_sexp = parse_sexp(text)
    sch = KiCadSchematic.from_text(text)
    rt_sexp = parse_sexp(sch.to_text())
    dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
    assert dropped == Counter(), f"{rel_path} dropped tokens: {dropped}"


def test_symbol_lib_corpus_fixture_zero_dropped_tokens() -> None:
    path = _require_fixture("common/complex_hierarchy/input/complex_hierarchy.kicad_sym")
    orig_sexp = parse_sexp(path.read_text(encoding="utf-8"))
    lib = KiCadSymbolLib.from_file(path)
    rt_sexp = parse_sexp(lib.to_text())
    dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
    assert dropped == Counter(), f"{path.name} dropped tokens: {dropped}"


def test_unlocked_footprint_corpus_fixture_zero_dropped_tokens() -> None:
    root = _corpus_root()
    if root is None:
        pytest.skip("WN_TEST_CORPUS is not set")
    matches = list(root.rglob("219-9GULLWING.kicad_mod"))
    if not matches:
        pytest.skip("219-9GULLWING.kicad_mod not in corpus")
    path = matches[0]
    orig_sexp = parse_sexp(path.read_text(encoding="utf-8"))
    fp = KiCadFootprint.from_file(path)
    rt_sexp = parse_sexp(SexpWriter().write(fp.to_sexp()))
    dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
    assert dropped == Counter(), f"{path.name} dropped tokens: {dropped}"


def test_worksheet_corpus_fixture_zero_dropped_tokens() -> None:
    root = _corpus_root()
    if root is None:
        pytest.skip("WN_TEST_CORPUS is not set")
    matches = sorted(root.rglob("*.kicad_wks"))
    if not matches:
        pytest.skip("No .kicad_wks fixtures in corpus")
    path = matches[0]
    orig_sexp = parse_sexp(path.read_text(encoding="utf-8"))
    wks = KiCadWorksheet.from_file(path)
    rt_sexp = parse_sexp(wks.to_text())
    dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
    assert dropped == Counter(), f"{path.name} dropped tokens: {dropped}"
