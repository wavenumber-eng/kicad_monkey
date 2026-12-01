"""
Subtest: Full-Corpus Zero-Drop Round-Trip Gate (Release Lane)
Stratum: L1_parsing
Purpose: Sweep every .kicad_pcb, .kicad_mod, .kicad_sch, .kicad_sym, and .kicad_wks
in WN_TEST_CORPUS/kicad and assert zero unexpected dropped S-expression tokens.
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
from kicad_monkey.kicad_sexpr import parse_sexp

pytestmark = pytest.mark.release


# Documented canonical KiCad 6 -> KiCad 8/9/10 schema upgrades where the old
# syntax is replaced by an equivalent canonical node (no semantic data loss).
_LEGACY_PCB_UPGRADED_EDGES = frozenset({
    ("group", "id"),        # KiCad 7 [20200811, 20231215) (group (id ...)) upgraded to (uuid ...)
})
_LEGACY_MOD_UPGRADED_EDGES = frozenset({
    ("fp_line", "width"),   # upgraded to (stroke (width ...) (type solid))
    ("fp_arc", "width"),    # upgraded to (stroke (width ...) (type solid))
    ("fp_poly", "width"),   # upgraded to (stroke (width ...) (type solid))
})
_LEGACY_SCH_UPGRADED_EDGES = frozenset({
    ("arc", "radius"),      # pre-7.0 SymArc (radius ...) upgraded to (mid ...)
    ("radius", "at"),
    ("radius", "length"),
    ("radius", "angles"),
})


def _corpus_root() -> Path:
    env = os.environ.get("WN_TEST_CORPUS")
    if not env:
        pytest.skip("WN_TEST_CORPUS is not set")
    root = Path(env) / "kicad"
    if not root.is_dir():
        pytest.skip(f"KiCad corpus directory not found: {root}")
    return root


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


def test_corpus_pcb_zero_drops() -> None:
    root = _corpus_root()
    files = sorted(root.rglob("*.kicad_pcb"))
    assert files, "Expected .kicad_pcb files in corpus"
    failures: list[str] = []
    for path in files:
        orig_sexp = parse_sexp(path.read_text(encoding="utf-8"))
        rt_sexp = KiCadPcb.from_file(path).to_sexp()
        dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
        unexpected = {k: v for k, v in dropped.items() if k not in _LEGACY_PCB_UPGRADED_EDGES}
        if unexpected:
            failures.append(f"{path.relative_to(root)}: {unexpected}")
    assert not failures, "PCB drops:\n" + "\n".join(failures[:15])


def test_corpus_mod_zero_drops() -> None:
    root = _corpus_root()
    files = sorted(root.rglob("*.kicad_mod"))
    assert files, "Expected .kicad_mod files in corpus"
    failures: list[str] = []
    for path in files:
        text = path.read_text(encoding="utf-8")
        orig_sexp = parse_sexp(text)
        # Skip KiCad 5 legacy (module ...) footprints outside the (footprint ...) parser
        if orig_sexp and orig_sexp[0] == "module":
            continue
        rt_sexp = KiCadFootprint.from_sexp(orig_sexp).to_sexp()
        dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
        unexpected = {k: v for k, v in dropped.items() if k not in _LEGACY_MOD_UPGRADED_EDGES}
        if unexpected:
            failures.append(f"{path.relative_to(root)}: {unexpected}")
    assert not failures, "MOD drops:\n" + "\n".join(failures[:15])


def test_corpus_sch_zero_drops() -> None:
    root = _corpus_root()
    files = sorted(root.rglob("*.kicad_sch"))
    assert files, "Expected .kicad_sch files in corpus"
    failures: list[str] = []
    for path in files:
        text = path.read_text(encoding="utf-8")
        orig_sexp = parse_sexp(text)
        rt_sexp = KiCadSchematic.from_text(text).to_sexp()
        dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
        unexpected = {k: v for k, v in dropped.items() if k not in _LEGACY_SCH_UPGRADED_EDGES}
        if unexpected:
            failures.append(f"{path.relative_to(root)}: {unexpected}")
    assert not failures, "SCH drops:\n" + "\n".join(failures[:15])


def test_corpus_sym_zero_drops() -> None:
    root = _corpus_root()
    files = sorted(root.rglob("*.kicad_sym"))
    assert files, "Expected .kicad_sym files in corpus"
    failures: list[str] = []
    for path in files:
        orig_sexp = parse_sexp(path.read_text(encoding="utf-8"))
        rt_sexp = KiCadSymbolLib.from_file(path).to_sexp()
        dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
        if dropped:
            failures.append(f"{path.relative_to(root)}: {dict(dropped)}")
    assert not failures, "SYM drops:\n" + "\n".join(failures[:15])


def test_corpus_wks_zero_drops() -> None:
    root = _corpus_root()
    files = sorted(root.rglob("*.kicad_wks"))
    assert files, "Expected .kicad_wks files in corpus"
    failures: list[str] = []
    for path in files:
        orig_sexp = parse_sexp(path.read_text(encoding="utf-8"))
        rt_sexp = KiCadWorksheet.from_file(path).to_sexp()
        dropped = _collect_edges(orig_sexp) - _collect_edges(rt_sexp)
        if dropped:
            failures.append(f"{path.relative_to(root)}: {dict(dropped)}")
    assert not failures, "WKS drops:\n" + "\n".join(failures[:15])
