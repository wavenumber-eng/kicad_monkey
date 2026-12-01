"""Shared corpus helpers for kicad_monkey tests.

The KiCad test corpus lives outside the repository. ``WN_TEST_CORPUS`` names
its root and the KiCad content is ``<root>/kicad``, so moving the corpus (for
example to a network share) changes only that variable.

Real-world projects are case folders ``kicad/real_world/<key>/``. Each one
describes itself in ``case_metadata.json``: ``input/`` holds the project and
``reference_output/`` holds kicad-cli's references. :func:`real_world_cases`
collects the folders at run time, so adding a case edits no shared list.

The corpus is shared test input and these helpers only read it. A test that
runs kicad-cli (which writes a ``.kicad_prl`` next to any project it opens) or
writes anything else copies its inputs to a temporary folder first.
"""

from __future__ import annotations

import json
import os
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Iterable, Mapping


CORPUS_ENV = "WN_TEST_CORPUS"
REAL_WORLD_FOLDER = "real_world"
CASE_METADATA_FILE = "case_metadata.json"


def _require_dir(path: Path, *, label: str) -> Path:
    if not path.exists():
        raise FileNotFoundError(f"{label} not found: {path}")
    if not path.is_dir():
        raise NotADirectoryError(f"{label} is not a directory: {path}")
    return path


def get_test_corpus_root() -> Path:
    """Return the test corpus root that ``WN_TEST_CORPUS`` names.

    The root holds the ``kicad/`` tree. There is no default and no fallback:
    an unset variable or a missing folder is an error.
    """
    value = os.environ.get(CORPUS_ENV, "").strip()
    if not value:
        raise RuntimeError(
            f"{CORPUS_ENV} is not set; point it at the test corpus root "
            "(the folder that holds kicad/)"
        )
    return _require_dir(Path(value).expanduser(), label=CORPUS_ENV)


def get_kicad_corpus_root() -> Path:
    """Return ``<WN_TEST_CORPUS>/kicad``."""
    return _require_dir(get_test_corpus_root() / "kicad", label="KiCad corpus root")


# ---------------------------------------------------------------------------
# Real-world cases: kicad/real_world/<key>/case_metadata.json
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class RealWorldCase:
    """One ``kicad/real_world/<key>/`` folder, read from its metadata.

    ``project`` is ``input/<root_project>``. The reference paths are the
    metadata's ``references`` resolved against the case folder, or ``None``
    when the metadata does not name one.
    """

    key: str
    origin: str
    case_dir: Path
    input_dir: Path
    project: Path
    netlist: Path | None
    sch_svg: Path | None
    sch_svg_bare: Path | None
    capture: Path | None
    kicad_cli_version: str | None
    metadata: Mapping[str, Any] = field(compare=False, repr=False)

    @property
    def root_schematic(self) -> Path:
        """The root schematic, ``<project stem>.kicad_sch``."""
        return self.project.with_suffix(".kicad_sch")

    @property
    def board(self) -> Path | None:
        """The board, ``<project stem>.kicad_pcb``, or ``None`` without one."""
        path = self.project.with_suffix(".kicad_pcb")
        return path if path.is_file() else None


def _metadata_text(metadata: Mapping[str, Any], name: str, *, source: Path) -> str:
    value = metadata.get(name)
    if not isinstance(value, str) or not value:
        raise ValueError(f"{source}: {name} must be a non-empty string")
    return value


def _reference_path(
    case_dir: Path,
    references: Mapping[str, Any],
    name: str,
    *,
    source: Path,
) -> Path | None:
    value = references.get(name)
    if value is None:
        return None
    if not isinstance(value, str) or not value:
        raise ValueError(f"{source}: references.{name} must be a non-empty string")
    return case_dir / value


def read_real_world_case(case_dir: Path) -> RealWorldCase:
    """Read one case folder's ``case_metadata.json``."""
    source = case_dir / CASE_METADATA_FILE
    metadata = json.loads(source.read_text(encoding="utf-8-sig"))
    if not isinstance(metadata, dict):
        raise ValueError(f"{source}: case metadata must be a JSON object")
    key = _metadata_text(metadata, "key", source=source)
    if key != case_dir.name:
        raise ValueError(f"{source}: key {key!r} differs from its folder name")
    references = metadata.get("references") or {}
    if not isinstance(references, dict):
        raise ValueError(f"{source}: references must be a JSON object")
    version = references.get("kicad_cli_version")
    input_dir = case_dir / "input"
    return RealWorldCase(
        key=key,
        origin=str(metadata.get("origin") or ""),
        case_dir=case_dir,
        input_dir=input_dir,
        project=input_dir / _metadata_text(metadata, "root_project", source=source),
        netlist=_reference_path(case_dir, references, "netlist", source=source),
        sch_svg=_reference_path(case_dir, references, "sch_svg", source=source),
        sch_svg_bare=_reference_path(
            case_dir, references, "sch_svg_bare", source=source
        ),
        capture=_reference_path(case_dir, references, "capture", source=source),
        kicad_cli_version=None if version is None else str(version),
        metadata=metadata,
    )


def get_kicad_real_world_dir(kicad_root: Path | None = None) -> Path:
    """Return ``kicad/real_world``."""
    root = kicad_root if kicad_root is not None else get_kicad_corpus_root()
    return _require_dir(root / REAL_WORLD_FOLDER, label="KiCad real_world cases")


def real_world_cases(kicad_root: Path | None = None) -> tuple[RealWorldCase, ...]:
    """Collect every ``kicad/real_world/*/case_metadata.json`` case, by key."""
    folder = get_kicad_real_world_dir(kicad_root)
    return tuple(
        read_real_world_case(metadata.parent)
        for metadata in sorted(folder.glob(f"*/{CASE_METADATA_FILE}"))
    )


def real_world_case(key: str, kicad_root: Path | None = None) -> RealWorldCase:
    """Return the ``kicad/real_world/<key>`` case."""
    case_dir = get_kicad_real_world_dir(kicad_root) / key
    if not (case_dir / CASE_METADATA_FILE).is_file():
        raise KeyError(f"KiCad real_world case not found: {case_dir}")
    return read_real_world_case(case_dir)


def get_kicad_corpus_manifest_path() -> Path:
    """Return the canonical KiCad corpus manifest path."""
    return get_kicad_corpus_root() / "manifest.json"


def load_kicad_corpus_manifest(*, required: bool = True) -> dict[str, Any] | None:
    """Load ``WN_TEST_CORPUS/kicad/manifest.json``.

    The manifest is a generated index of the corpus, built by
    ``scripts/build_kicad_corpus_manifest.py``. Tests that need the real-world
    cases themselves use :func:`real_world_cases` instead.
    """
    manifest_path = get_kicad_corpus_manifest_path()
    if not manifest_path.exists():
        if required:
            raise FileNotFoundError(f"KiCad corpus manifest not found: {manifest_path}")
        return None
    data = json.loads(manifest_path.read_text(encoding="utf-8-sig"))
    if not isinstance(data, dict):
        raise ValueError(
            f"KiCad corpus manifest must be a JSON object: {manifest_path}"
        )
    return data


def iter_kicad_corpus_cases(
    *,
    domain: str | None = None,
    origin: str | None = None,
    status: str | Iterable[str] | None = "active",
    required: bool = True,
) -> Iterable[dict[str, Any]]:
    """Yield manifest case entries filtered by domain/origin/status."""
    manifest = load_kicad_corpus_manifest(required=required)
    if manifest is None:
        return

    statuses: set[str] | None
    if status is None:
        statuses = None
    elif isinstance(status, str):
        statuses = {status}
    else:
        statuses = {str(item) for item in status}

    for case in manifest.get("cases") or []:
        if not isinstance(case, dict):
            continue
        if domain is not None and domain not in (case.get("domains") or []):
            continue
        if origin is not None and case.get("origin") != origin:
            continue
        if statuses is not None and str(case.get("status", "")) not in statuses:
            continue
        yield case


def get_kicad_corpus_case(
    case_id: str,
    *,
    required: bool = True,
) -> dict[str, Any] | None:
    """Return one manifest case by id."""
    for case in iter_kicad_corpus_cases(status=None, required=required):
        if case.get("id") == case_id:
            return case
    if required:
        raise KeyError(f"KiCad corpus case not found in manifest: {case_id}")
    return None


def resolve_kicad_manifest_path(case: dict[str, Any], key: str) -> Path | None:
    """Resolve a manifest relative path field against the KiCad corpus root."""
    value = case.get(key)
    if value in (None, ""):
        return None
    return get_kicad_corpus_root() / str(value)


MIN_SUPPORTED_PCB_KICAD_MAJOR = 7


def _infer_kicad_major(feats: dict[str, Any]) -> int | None:
    major = feats.get("kicad_major")
    if isinstance(major, int):
        return major
    ver = feats.get("pcb_version")
    if not isinstance(ver, int):
        return None
    if ver >= 20260000:
        return 10
    if ver >= 20241200:
        return 9
    if ver >= 20240000:
        return 8
    if ver >= 20221000:
        return 7
    if ver >= 20200000:
        return 6
    return 5


def iter_kicad_pcb_cases(
    *,
    origin: str | None = None,
    size_tier: str | None = None,
    feature: str | None = None,
    include_stubs: bool = False,
    min_kicad_major: int | None = MIN_SUPPORTED_PCB_KICAD_MAJOR,
) -> tuple[dict[str, Any], ...]:
    """Return deduplicated routed PCB manifest cases filtered by origin/tier/feature.

    ``origin`` may be ``"real_world"``, ``"synthetic"``, or ``None`` (all).
    ``size_tier`` may be ``"fast"``, ``"standard"``, ``"stress"``, or ``None``.
    ``feature`` matches boolean flags in ``pcb_features`` (for example
    ``"blind_buried_vias"``, ``"microvias"``, ``"custom_pads"``,
    ``"oval_slots"``, ``"teardrops"``).
    ``min_kicad_major`` defaults to ``7`` (KiCad 7+ test boundary); pass ``None``
    or ``0`` to include legacy pre-KiCad-7 files.
    """
    seen_boards: set[str] = set()
    out: list[dict[str, Any]] = []
    for case in iter_kicad_corpus_cases(origin=origin, status="active"):
        board_rel = case.get("board_file")
        if not board_rel or not isinstance(board_rel, str):
            continue
        feats = case.get("pcb_features") or {}
        if not include_stubs and feats.get("is_stub"):
            continue
        if min_kicad_major:
            major = _infer_kicad_major(feats)
            if major is not None and major < min_kicad_major:
                continue
        if size_tier is not None and feats.get("size_tier") != size_tier:
            continue
        if feature is not None:
            flag_key = feature if feature.startswith("has_") else f"has_{feature}"
            if not feats.get(flag_key):
                continue
        norm = board_rel.lower()
        if norm in seen_boards:
            continue
        seen_boards.add(norm)
        out.append(case)
    return tuple(out)


def get_kicad_common_dir() -> Path:
    return _require_dir(get_kicad_corpus_root() / "common", label="KiCad common corpus")


def get_kicad_common_case_dir(case_name: str) -> Path:
    return _require_dir(
        get_kicad_common_dir() / case_name, label=f"KiCad common case '{case_name}'"
    )


def get_kicad_topic_dir(topic: str) -> Path:
    return _require_dir(get_kicad_corpus_root() / topic, label=f"KiCad topic '{topic}'")


def get_kicad_topic_input_dir(topic: str) -> Path:
    return _require_dir(
        get_kicad_topic_dir(topic) / "input", label=f"KiCad topic input '{topic}'"
    )


def get_kicad_common_boards_dir() -> Path:
    return _require_dir(
        get_kicad_common_dir() / "board" / "input", label="KiCad common boards input"
    )


def get_kicad_common_footprints_dir() -> Path:
    return _require_dir(
        get_kicad_common_dir() / "footprints" / "input",
        label="KiCad common footprints input",
    )


def get_kicad_common_reference_symbols_dir() -> Path:
    return _require_dir(
        get_kicad_common_dir() / "reference_symbols" / "input",
        label="KiCad reference symbols input",
    )


def get_kicad_common_reference_schematics_dir() -> Path:
    return _require_dir(
        get_kicad_common_dir() / "reference_schematics" / "input",
        label="KiCad reference schematics input",
    )


def get_kicad_common_reference_worksheets_dir() -> Path:
    return _require_dir(
        get_kicad_common_dir() / "reference_worksheets" / "input",
        label="KiCad reference worksheets input",
    )


def get_kicad_topic_case_file(topic: str, case_name: str, filename: str) -> Path:
    case_dir = _require_dir(
        get_kicad_topic_dir(topic) / "input" / case_name,
        label=f"KiCad topic case '{topic}/{case_name}'",
    )
    return case_dir / filename


def get_kicad_pcb_foundation_dir() -> Path:
    """Return the synthetic-PCB foundation corpus root.

    Layout:

        <corpus>/kicad/pcb_foundation/<case>/
            input/<case files>
            reference_output/<oracle outputs>
            output/<test-run regenerated artifacts>

    Used by parsing, IR, SVG, IPC, viz, and data-model validation.
    """
    return _require_dir(
        get_kicad_corpus_root() / "pcb_foundation",
        label="KiCad PCB foundation corpus",
    )


def get_kicad_pcb_foundation_case_dir(case_name: str) -> Path:
    return _require_dir(
        get_kicad_pcb_foundation_dir() / case_name,
        label=f"KiCad pcb_foundation case '{case_name}'",
    )


def get_kicad_pcb_foundation_case_input_dir(case_name: str) -> Path:
    return _require_dir(
        get_kicad_pcb_foundation_case_dir(case_name) / "input",
        label=f"KiCad pcb_foundation case input '{case_name}'",
    )


def get_kicad_pcb_foundation_case_reference_output_dir(case_name: str) -> Path:
    return _require_dir(
        get_kicad_pcb_foundation_case_dir(case_name) / "reference_output",
        label=f"KiCad pcb_foundation case reference_output '{case_name}'",
    )


def get_kicad_upstream_qa_dir() -> Path:
    """Mirrored KiCad ``qa/data/`` tree (curated 41-file subset).

    Refresh via the package-local upstream QA fixture sync script.
    """
    return _require_dir(
        get_kicad_corpus_root() / "upstream_qa",
        label="KiCad upstream qa mirror",
    )


KICAD_SEXPR_FILE_SUFFIXES: tuple[str, ...] = (
    ".kicad_pcb",
    ".kicad_sch",
    ".kicad_sym",
    ".kicad_mod",
    ".kicad_wks",
)
"""KiCad S-expression file suffixes used by the parser-only pass-through gate.

``.kicad_pro`` is intentionally absent: KiCad project files are JSON, not
S-expression, so they cannot exercise ``parse_sexp``/``build_sexp``.
"""


def iter_kicad_sexpr_files(
    *,
    root: Path | None = None,
    suffixes: Iterable[str] | None = None,
    exclude_dirs: Iterable[str] = ("output", "review", "review_tmp"),
) -> Iterable[Path]:
    """Yield every KiCad S-expression file under ``root`` in stable order.

    Defaults to the canonical corpus root and the full set of S-expression
    file types. ``exclude_dirs`` drops generated/output trees so the
    pass-through gate does not chase stale or derived artefacts.
    """
    base = root if root is not None else get_kicad_corpus_root()
    allowed = tuple(s.lower() for s in (suffixes or KICAD_SEXPR_FILE_SUFFIXES))
    excluded = {name for name in exclude_dirs}

    found: list[Path] = []
    for path in base.rglob("*"):
        if not path.is_file():
            continue
        if path.suffix.lower() not in allowed:
            continue
        parts = set(path.relative_to(base).parts[:-1])
        if parts & excluded:
            continue
        found.append(path)

    found.sort()
    yield from found


def get_kicad_netlist_upstream_qa_dir() -> Path:
    """Mirrored KiCad ``qa/data/eeschema/netlists/`` tree (14 cases).

    Refresh via ``scripts/sync_upstream_qa_netlist_fixtures.py``.
    Each subdirectory is one case with a ``.kicad_sch`` (+ optional sub-
    schematics, ``.kicad_pro``) and a golden ``.net`` produced by
    upstream's own KiCad build.
    """
    return _require_dir(
        get_kicad_corpus_root() / "netlist" / "upstream_qa",
        label="KiCad netlist upstream qa mirror",
    )
