"""Inventory every refusal site on KiCad Monkey's schematic paths.

Advisory research tool for the never-stop audit. It lists, for the Rust and
Python schematic parse, compile, plot and SVG paths:

- error returns and raises that can stop a page or project;
- panics, ``unwrap``/``expect`` and assertions;
- fixed caps (limit constants and defaults) and the checks that enforce them.

Files are found from explicit entry points by following module references, so
the scope follows the code. Each site gets one class:

- ``kicad_backed``: KiCad refuses the same input (override table, with a
  citation into the KiCad source tree);
- ``resource_limit``: a fixed cap, size, count or numeric-range limit;
- ``invariant``: an internal consistency check; ``input_reachable`` marks one
  that real input reaches;
- ``unverified``: a content rule not yet checked against KiCad;
- ``platform``: a bound the platform imposes (a recursive library on the
  thread stack), with the issue that removes it.

The rules are textual and the classification is a map for review, not proof.
Overrides record what was checked by hand.

Usage (from cad/kicad_monkey)::

    python tests/support_scripts/schematic_refusal_audit.py --out DIR [--sweep SUMMARY.json]
"""

from __future__ import annotations

import argparse
import json
import re
from collections import Counter, defaultdict
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

PACKAGE_ROOT = Path(__file__).resolve().parents[2]
CORE_SRC = PACKAGE_ROOT / "src" / "rs" / "kicad-monkey-core" / "src"
SVG_SRC = PACKAGE_ROOT / "src" / "rs" / "kicad-monkey-svg" / "src"
CONTRACTS_SRC = PACKAGE_ROOT / "src" / "rs" / "kicad-monkey-contracts" / "src"
# The text engine lives inside this package at src/rs/cad-text-realization.
TEXT_SRC = PACKAGE_ROOT / "src" / "rs" / "cad-text-realization" / "src"
PY_SRC = PACKAGE_ROOT / "src" / "py" / "kicad_monkey"


def _report_path(path: Path) -> str:
    """Package-relative path; a sibling Appz package (the text engine) keeps a `../` prefix."""
    if path.is_relative_to(PACKAGE_ROOT):
        return path.relative_to(PACKAGE_ROOT).as_posix()
    return "../" + path.relative_to(PACKAGE_ROOT.parent).as_posix()

# Entry points of each path. Reachable modules are added by reference.
RUST_ENTRIES = {
    "parse": ["source_bundle", "schematic_bundle", "schematic_bundle/document"],
    "compile": ["schematic_compilation"],
    "plot": ["schematic_compilation/page_plot", "schematic_page_plot"],
    "projection": ["schematic_plot_projector", "schematic_plot_contract"],
}
# Modules reached only through shared types for other document families.
RUST_EXCLUDED_PREFIXES = (
    "board_",
    "footprint",
    "pcb",
    "manufacturing_output",
    "symbol_authoring",
    "design_json",
    "kicad_layout",
    "sexpr_mutation",
    "document_metadata",
)
PY_ENTRIES = {
    "parse": ["kicad_design", "kicad_schematic"],
    "compile": ["kicad_netlist_design", "kicad_netlist_compiler"],
    "plot": ["kicad_schematic_to_ir"],
    "svg": ["kicad_ir_to_svg", "kicad_sch_svg"],
}  # modules matching no PY_STAGES prefix keep the first entry stage: parse
# Stage of a reached module, by name; the first matching prefix wins. A
# module reached from an entry point but matching none keeps that entry stage.
RUST_STAGES = (
    ("schematic_compilation/page_plot", "plot"),
    ("schematic_page_plot", "plot"),
    ("schematic_plot_projector", "projection"),
    ("schematic_plot_contract", "projection"),
    ("plot_document_contract", "projection"),
    ("plotter_contract", "projection"),
    ("schematic_plotter_ir", "plot"),
    ("plotter_", "plot"),
    ("text_", "plot"),
    ("text::", "plot"),
    ("symbol_text", "plot"),
    ("symbol_plotter_ir", "plot"),
    ("worksheet", "plot"),
    ("schematic_compilation", "compile"),
    ("schematic_design", "compile"),
    ("compiled_schematic_graph", "compile"),
    ("kicad_netlist", "compile"),
    ("schematic_connectivity", "compile"),
    ("schematic_bus", "compile"),
    ("schematic_netlist", "compile"),
    ("schematic_segment_index", "compile"),
    ("schematic_terminals", "compile"),
    ("svg::", "svg"),
)
PY_STAGES = (
    ("kicad_schematic_to_ir", "plot"),
    ("kicad_lib_symbol_to_ir", "plot"),
    ("kicad_plotter", "plot"),
    ("kicad_stroke_font", "plot"),
    ("kicad_schematic_style", "plot"),
    ("kicad_geometry", "plot"),
    ("kicad_ir_to_svg", "svg"),
    ("kicad_sch_svg", "svg"),
    ("kicad_schematic_svg", "svg"),
    ("kicad_variant_overlay", "svg"),
    ("kicad_netlist", "compile"),
    ("kicad_bus_", "compile"),
    ("kicad_compiled_schematic_graph", "compile"),
    ("kicad_schematic_connectivity", "compile"),
    ("kicad_design_json", "compile"),
)
# Shared modules where schematic code uses only some functions: only those
# functions (and what they call in the same file) are scanned.
RUST_SLICED = ("plotter_ir", "symbol_plotter_ir")
PY_EXCLUDED_PREFIXES = (
    "kicad_pcb",
    "kicad_fp_",
    "kicad_pad",
    "kicad_zone",
    "kicad_footprint",
    "kicad_filter",
    "filter_debug",
    "kicad_step",
    "kicad_render_cache",
    "kicad_recorder",
    "kicad_library_extraction",
    "kicad_symbol_splitter",
    "kicad_symbol_extractor",
    "kicad_sch_extractor",
    "kicad_targeted_reader",
    "kicad_dimension",
    "testing",
    "contracts",
)

LIMIT_RE = re.compile(
    r"limit|exceed|ceiling|too many|too large|too long|budget|overflow|"
    r"outside (renderer )?range|unsafe|does not fit|safe integer|cap\b|"
    r"resource|size|depth",
    re.IGNORECASE,
)
INVARIANT_RE = re.compile(
    r"absent|out of range|not indexed|missing from|belongs to|unbalanced|"
    r"does not begin|ends after|closes before|captured|selector|"
    r"different source bundle|mismatch|inconsistent|internal|"
    r"is missing$|was not|already|unexpected state|cannot be used as",
    re.IGNORECASE,
)
LIMIT_HELPERS = (
    "limit_error",
    "resource_limit",
    "resource_error",
    "resource_overflow",
    "overflow_error",
    "check_count",
    "checked_limit",
    "ensure_family_limit",
    "schematic_limit",
    "text_limit",
    "point_limit_error",
    "output_limit",
    "metadata_limit_error",
    "net_class_limit_error",
    "resource_work_limit",
)

# Hand-checked reasons. Each pattern matches a site's message (or file:line).
# kicad_backed entries cite the KiCad source that refuses the same input;
# input_reachable marks invariants that real input reaches.
OVERRIDES: list[dict[str, Any]] = [
    {
        "match": r"stack-safety bound|PROJECT_MAX_JSON_DEPTH",
        "where": "project",
        "class": "platform",
        "kicad": "Platform stack limit, not a KiCad rule: serde_json builds, clones, "
        "serializes and drops Value recursively. Real projects nest about ten "
        "levels; a deeper one is one project_unreadable row naming the file and "
        "the schematic still loads",
        "citation": "https://github.com/wavenumber-eng/appz/issues/621",
    },
    {
        "match": r"unterminated|unbalanced (?:opening |closing )?paren|unexpected end|"
        r"unexpected '\)'|expected list|invalid token|trailing|empty input|expected '\('|"
        r"invalid (?:escape|number|atom)|unexpected (?:token|character)",
        "where": "sexpr",
        "class": "kicad_backed",
        "basis": "KiCad's DSNLEXER throws IO_ERROR on malformed S-expressions; "
        "the root sheet then cannot load (no recovery), a sub-sheet is skipped",
        "citation": "common/dsnlexer.cpp; eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:273-283",
    },
    {
        "match": r"no or empty expression|missing initial opening parenthesis|"
        r"exactly one kicad_sch root|kicad_sch root",
        "class": "kicad_backed",
        "basis": "KiCad requires the file to open with (kicad_sch; a root sheet "
        "that fails to load stops KiCad too, a sub-sheet is skipped",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:3214-3218; "
        "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:273-283",
    },
    {
        "match": r"source path (?:escapes|resolves to) the bundle root|non_relative_path|"
        r"invalid_path_text",
        "class": "unverified",
        "kicad": "KiCad resolves a relative sheet path against the parent "
        "sheet's directory and also accepts absolute sheet paths",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:203-213",
    },
    {
        "match": r"requires governed source identity",
        "class": "unverified",
        "kicad": "Placed-symbol pin UUIDs are optional; KiCad ignores them before "
        "file version 20210126 and gives the pin a fresh KIID",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:4098-4130",
    },
    {
        "match": r"duplicate stable schematic identity address|identity collision",
        "class": "unverified",
        "kicad": "KiCad makes a repeated UUID unique on load by incrementing it",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:118-128",
    },
    {
        "match": r"duplicate unit occupancy|incompatible embedded library definitions|"
        r"unsupported effective unit|physical component reference is empty|"
        r"case-only physical reference collision",
        "class": "unverified",
        "kicad": "KiCad's netlist exporter takes a multi-unit reference once and "
        "collects pins over every unit, each unit using its own cached library "
        "symbol; repeats are ERC findings, never a stop, and page plots do not "
        "depend on the netlist",
        "citation": "eeschema/netlist_exporters/netlist_exporter_base.cpp:231-270,457",
    },
    {
        "match": r"physical pin number is empty",
        "class": "unverified",
        "kicad": "A pin number of ~ in files older than 20250318 is read as an "
        "empty number; empty pin numbers are legal",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:2169-2183",
    },
    {
        "match": r"component embedded library definition is unavailable",
        "class": "unverified",
        "kicad": "KiCad's netlist exporter skips a symbol whose cached library "
        "symbol is missing; the page still plots",
        "citation": "eeschema/netlist_exporters/netlist_exporter_base.cpp:254-257",
    },
    {
        "match": r"referenced schematic is absent",
        "class": "unverified",
        "kicad": "KiCad queues 'file not found' and loads an empty screen for a "
        "missing sub-sheet; only a root sheet failure stops the load",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:264-296",
    },
    {
        "match": r"hierarchy contains a source cycle",
        "class": "unverified",
        "kicad": "KiCad reports a sheet that repeats a direct ancestor and skips "
        "loading it; the rest of the hierarchy loads",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:217-237",
    },
    {
        "match": r"MAX_(?:VAR_)?EXPANSION_DEPTH",
        "class": "kicad_backed",
        "kicad": "KiCad resolves nested text variables at most "
        "m_ResolveTextRecursionDepth = 6 times; this is that depth, not a ceiling",
        "citation": "common/advanced_config.cpp:326; common/common.cpp:338-345",
    },
    {
        "match": r"XY_COLUMN_LIMIT",
        "class": "kicad_backed",
        "kicad": "KiCad's prettifier keeps (xy ...) lists on one line until "
        "column 99; a formatting rule, not a ceiling",
        "citation": "common/io/kicad/kicad_io_utils.cpp:119-120",
    },
    {
        "match": r"SexpSelector\.(?:min|max)_depth",
        "class": "invariant",
        "basis": "caller contract: a selector's depth bounds are validated "
        "when it is built",
    },
    {
        "match": r"exceeds symbol unit_count",
        "class": "invariant",
        "basis": "caller contract: the library-symbol plot API is asked for a "
        "unit the symbol does not have",
    },
    {
        "match": r"file does not open with \(kicad_sch",
        "class": "kicad_backed",
        "kicad": "KiCad reads a schematic file only when it opens with "
        "(kicad_sch; a sheet file that does not is an empty page",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:3214-3218",
    },
    {
        "match": r"Unsupported or malformed schematic image",
        "class": "kicad_backed",
        "kicad": "KiCad refuses the whole file for an image it cannot decode; "
        "KiCad Monkey leaves only the image out",
        "citation": "eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:4223-4224",
    },
    {
        "match": r"owned pin library is absent",
        "class": "invariant",
        "kicad": "A properties-only library symbol has no units or pins; KiCad "
        "draws its visible fields only (none when all are hidden). Guarded by "
        "construction since known-items: a library symbol with no units and no "
        "parent owns its own (empty) pins",
        "citation": "real-world sweep: a properties-only library symbol",
    },
    {
        "match": r"resolved pin-bearing definition is unavailable",
        "class": "unverified",
        "kicad": "A properties-only library symbol has no units or pins; KiCad "
        "draws its visible fields only (none when all are hidden)",
        "citation": "real-world sweep: a properties-only library symbol",
    },
]


# File-scoped families. These checks validate KiCad Monkey's own output or a
# caller's API use; file input does not reach them unless an earlier stage is
# wrong. They are invariants for the audit.
FAMILY_OVERRIDES: list[dict[str, Any]] = [
    {
        "path": r"compiled_schematic_graph/validation\.rs$|kicad_compiled_schematic_graph\.py$",
        "match": r"must|unresolved|wrong|differ|needs|inverse|inconsistent|unique|"
        r"listed|acyclic|invalid|unregistered|multiple|unsupported compiled|ownership|"
        r"row_id|reference|hierarchy_cycle",
        "basis": "validates the compiled graph KiCad Monkey just produced",
    },
    {
        "path": r"kicad-monkey-svg/src/(?:lib|operation|direct)\.rs$",
        "match": r"missing|must|unclosed|orphan|expected StartBlock|unsupported frozen|"
        r"invalid (?:symbol|SVG request)|canonical|represented|not allowed|records|"
        r"block|nonnegative|integer|string|array|object|coordinates|RGBA|alpha|"
        r"viewport|visible geometry|layer visibility",
        "basis": "validates the a0 plot document KiCad Monkey just projected, or the "
        "caller's render request",
    },
    {
        "path": r"kicad-monkey-svg/src/context\.rs$",
        "match": r".",
        "basis": "caller's SVG render options",
    },
    {
        "path": r"schematic_plot_projector\.rs$|schematic_plot_contract\.rs$",
        "match": r"vocabulary|not allowed|cannot carry|block",
        "basis": "projection of KiCad Monkey's own Plotter IR",
    },
    {
        "path": r"source_bundle\.rs$",
        "match": r"slot|descriptor|unique|source_bytes|source kind|wrong source kind|"
        r"not classified as schematic|JSON root",
        "basis": "caller's source-bundle manifest",
    },
    {
        "path": r"schematic_bundle/definition_cache",
        "match": r".",
        "basis": "caller-supplied parse cache admission",
    },
    {
        "path": r"\.py$",
        "match": r"must not be empty|no path supplied|is unset|before embedding|"
        r"read-only view|requires quoting|already exists|must be set|no directory "
        r"supplied|unsupported KiCad design file suffix|has no PCB|no schematic "
        r"supplied|must be provided together|SexpSelector|Bare string|Expected string "
        r"type|attribute filters|set_value|SexpFormSpan has no source_text|"
        r"cannot descend|dotted_key|new_name|install 'zstandard'|"
        r"Unexpected plotter IR schema|payload must be a JSON object|"
        r"must be validated native design facts|does not belong to the current",
        "basis": "API or environment use outside the file read and plot path",
    },
]


@dataclass
class Site:
    lane: str
    stage: str
    path: str
    line: int
    kind: str
    code: str
    message: str
    klass: str = ""
    basis: str = ""
    input_reachable: bool = False
    citation: str = ""
    kicad: str = ""
    sweep_groups: list[str] = field(default_factory=list)
    function: str = ""
    containment: str = ""


# --------------------------------------------------------------------------
# Rust scope and scanning
# --------------------------------------------------------------------------


def _rust_modules(root: Path) -> dict[str, Path]:
    modules = {}
    for path in root.rglob("*.rs"):
        relative = path.relative_to(root).with_suffix("").as_posix()
        relative = relative.removesuffix("/mod")
        modules[relative] = path
    return modules


def _rust_item_index(modules: dict[str, Path]) -> dict[str, set[str]]:
    index: dict[str, set[str]] = defaultdict(set)
    pattern = re.compile(
        r"^\s*pub(?:\([^)]*\))?\s+(?:const\s+fn|async\s+fn|fn|struct|enum|const|static|type|trait)\s+([A-Za-z_][A-Za-z0-9_]*)",
        re.MULTILINE,
    )
    for module, path in modules.items():
        for match in pattern.finditer(path.read_text(encoding="utf-8")):
            index[match.group(1)].add(module)
    return index


def _rust_references(
    module: str, text: str, modules: dict[str, Path], items: dict[str, set[str]]
) -> set[str]:
    found: set[str] = set()
    for match in re.finditer(r"crate::([a-z_][a-z0-9_]*(?:::[a-z_][a-z0-9_]*)*)", text):
        parts = match.group(1).split("::")
        for length in range(len(parts), 0, -1):
            candidate = "/".join(parts[:length])
            if candidate in modules:
                found.add(candidate)
                break
    parent = module.rsplit("/", 1)[0] if "/" in module else ""
    for match in re.finditer(r"super::([a-z_][a-z0-9_]*)", text):
        candidate = f"{parent}/{match.group(1)}" if parent else match.group(1)
        if candidate in modules:
            found.add(candidate)
    if parent and re.search(r"\bsuper::", text):
        found.add(parent)
    for match in re.finditer(
        r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([a-z_][a-z0-9_]*)\s*;", text, re.MULTILINE
    ):
        candidate = f"{module}/{match.group(1)}"
        if candidate in modules:
            found.add(candidate)
    for block in re.finditer(r"use\s+crate::\{([^;]*)\};", text, re.DOTALL):
        for name in re.findall(
            r"\b([A-Z][A-Za-z0-9_]*|[a-z_][a-z0-9_]*)\b", block.group(1)
        ):
            if name in modules:
                found.add(name)
            for owner in items.get(name, ()):
                found.add(owner)
    for name in re.findall(r"crate::([A-Z][A-Za-z0-9_]*|[a-z_][a-z0-9_]*)\b", text):
        for owner in items.get(name, ()):
            found.add(owner)
    return found


def rust_scope() -> dict[str, tuple[str, Path]]:
    """Module -> (first stage that reaches it, file)."""
    modules = _rust_modules(CORE_SRC)
    items = _rust_item_index(modules)
    scope: dict[str, tuple[str, Path]] = {}
    for stage, entries in RUST_ENTRIES.items():
        pending = list(entries)
        while pending:
            module = pending.pop()
            if module in scope or module not in modules:
                continue
            if module.startswith(RUST_EXCLUDED_PREFIXES) or module.endswith("tests"):
                continue
            scope[module] = (_stage(module, RUST_STAGES, stage), modules[module])
            text = modules[module].read_text(encoding="utf-8")
            pending.extend(
                sorted(_rust_references(module, text, modules, items) - set(scope))
            )
    for path in sorted(SVG_SRC.rglob("*.rs")):
        scope[f"svg::{path.stem}"] = ("svg", path)
    for path in sorted(TEXT_SRC.rglob("*.rs")):
        name = path.relative_to(TEXT_SRC).with_suffix("").as_posix()
        if not name.endswith("tests"):
            scope[f"text::{name}"] = ("plot", path)
    return scope


def _stage(module: str, table: tuple[tuple[str, str], ...], fallback: str) -> str:
    for prefix, stage in table:
        if module.startswith(prefix):
            return stage
    return fallback


FN_DECL = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn\s+([a-z_][a-z0-9_]*)"
)


def _item_spans(lines: list[str]) -> list[tuple[str, int, int]]:
    """(fn name or impl head, first line, last line) for each braced item."""
    spans = []
    index = 0
    while index < len(lines):
        match = FN_DECL.match(lines[index])
        impl = re.match(r"^\s*impl\b.*\bfor\s+([A-Za-z_][A-Za-z0-9_]*)", lines[index])
        if match or impl:
            name = match.group(1) if match else f"impl:{impl.group(1)}"
            depth = 0
            started = False
            cursor = index
            while cursor < len(lines):
                code = re.sub(
                    r'"(?:[^"\\]|\\.)*"', '""', lines[cursor].split("//", 1)[0]
                )
                depth += code.count("{") - code.count("}")
                started = started or "{" in code
                if started and depth <= 0:
                    break
                if not started and code.rstrip().endswith(";"):
                    break
                cursor += 1
            spans.append((name, index, cursor))
            if match:
                index = cursor + 1
                continue
        index += 1
    return spans


def sliced_lines(
    module: str, path: Path, scope: dict[str, tuple[str, Path]]
) -> set[int] | None:
    """Line indices of the functions schematic modules use from ``module``."""
    if module not in RUST_SLICED:
        return None
    wanted: set[str] = set()
    pattern = re.compile(
        rf"crate::{module}::(?:\{{([^}}]*)\}}|([A-Za-z_][A-Za-z0-9_]*))", re.DOTALL
    )
    for other, (_, other_path) in scope.items():
        if other == module or other.startswith(("svg::", "text::")):
            continue
        for match in pattern.finditer(other_path.read_text(encoding="utf-8")):
            names = match.group(1) or match.group(2)
            wanted.update(re.findall(r"[A-Za-z_][A-Za-z0-9_]*", names))
    lines = path.read_text(encoding="utf-8").splitlines()
    spans = _item_spans(lines)
    bodies = {name: "\n".join(lines[start : end + 1]) for name, start, end in spans}
    reached: set[str] = set()
    pending = [name for name in wanted if name in bodies or f"impl:{name}" in bodies]
    pending += [f"impl:{name}" for name in wanted if f"impl:{name}" in bodies]
    while pending:
        name = pending.pop()
        if name in reached or name not in bodies:
            continue
        reached.add(name)
        for other in bodies:
            if (
                other not in reached
                and not other.startswith("impl:")
                and re.search(rf"\b{other}\b", bodies[name])
            ):
                pending.append(other)
    keep: set[int] = set()
    for name, start, end in spans:
        if name in reached:
            keep.update(range(start, end + 1))
    return keep


def _strip_rust_tests(lines: list[str]) -> list[bool]:
    """True for lines inside a #[cfg(test)] item."""
    skipped = [False] * len(lines)
    index = 0
    while index < len(lines):
        if re.match(r"\s*#\[cfg\(test\)\]", lines[index]):
            depth = 0
            started = False
            cursor = index
            while cursor < len(lines):
                skipped[cursor] = True
                code = re.sub(
                    r'"(?:[^"\\]|\\.)*"', '""', lines[cursor].split("//", 1)[0]
                )
                depth += code.count("{") - code.count("}")
                if "{" in code:
                    started = True
                if started and depth <= 0:
                    break
                if not started and code.rstrip().endswith(";"):
                    break
                cursor += 1
            index = cursor + 1
            continue
        index += 1
    return skipped


ERR_CONSTRUCT = re.compile(
    r"(?<![A-Za-z_:])Err\((?!\s*[A-Za-z_][A-Za-z0-9_]*\s*\)\s*(?:=>|\||if\b))"
)
RUST_PATTERNS = [
    ("panic", re.compile(r"\b(?:panic|unreachable|unimplemented|todo)!\(")),
    ("assert", re.compile(r"\bassert(?:_eq|_ne)?!\(")),
    ("unwrap", re.compile(r"\.unwrap\(\)")),
    ("expect", re.compile(r"(?<!self)(?<!parser)\.expect\(\s*(?:\"|&?format!)")),
    ("error", re.compile(r"\.ok_or(?:_else)?\(|\bbail!\(|\bensure!\(")),
]
CAP_DEFAULT = re.compile(
    r"^\s*(max_[a-z0-9_]+)\s*:\s*([0-9][0-9_]*(?:\s*\*\s*[0-9_]+)*|[0-9_]+\s*\*.*|usize::MAX|u64::MAX)"
)
CAP_CONST = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?const\s+(MAX_[A-Z0-9_]+)\s*:")
LIMIT_CHECK = re.compile(
    r"(?:>=?|<=?)\s*[A-Za-z_.]*\bmax_[a-z0-9_]+|\bmax_[a-z0-9_]+\s*(?:>=?|<=?)|\bMAX_[A-Z0-9_]+\b\s*\)?\s*\{?$"
)
STRING = re.compile(r'"((?:[^"\\]|\\.)*)"')


def _message(lines: list[str], index: int) -> str:
    """First string literal of the statement that starts at ``index``."""
    for offset in range(7):
        if index + offset >= len(lines):
            break
        line = lines[index + offset]
        for match in STRING.finditer(line):
            if not match.group(1).startswith("$"):
                return match.group(1)
        if offset and (line.rstrip().endswith(";") or line.rstrip().endswith("?")):
            break
    return ""


def _dedupe(sites: list[Site]) -> list[Site]:
    """One site per refusal: drop a repeat of the same message a few lines on."""
    result: list[Site] = []
    for site in sites:
        previous = result[-1] if result else None
        if (
            previous is not None
            and previous.path == site.path
            and site.line - previous.line <= 4
            and site.message
            and site.message == previous.message
            and site.kind in {"error", previous.kind}
        ):
            continue
        result.append(site)
    return result


FUNCTION = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)"
)
# What a failure at the site stops, given where the never-stop catches sit:
# - project: every page of the project (bundle, hierarchy walk);
# - page: one page (page header, projection, SVG);
# - file: one file, which becomes an empty page with an error diagnostic;
# - object: one object, left out with an error diagnostic;
# - netlist: connectivity and netlist facts only; every page still plots
#   (Python compile; Rust compile, where a failure leaves the nets out
#   with connectivity_not_compiled).
RUST_PROJECT_FUNCTIONS = {
    "realize_occurrences",
    "resolve_child",
    "materialize_occurrence",
    "occurrence_paths",
    "assemble_definitions",
    "build_internal",
    "build_from_admitted_definitions",
    "take_definition",
}
RUST_PAGE_FUNCTIONS = {
    "build_document",
    "validate_schematic_source",
    "collect_schematic_inputs",
    "validate_carrier_counts",
    "build_schematic_header",
    "parse_paper",
    "parse_title_block",
    "paper_dimensions",
    "validate_context",
    "validate_drawing_settings",
    "render_schematic_records",
    "append_scoped_records",
    "append_annotation_scope",
    "schematic_plot_document_impl",
    "annotation_variables",
    "selected_spans",
    "render",
}
RUST_OBJECT_MODULES = (
    "schematic_plotter_ir/annotation_render.rs",
    "schematic_plotter_ir/graphic_render.rs",
    "schematic_plotter_ir/symbol_render.rs",
    "schematic_plotter_ir/sheet_render.rs",
    "schematic_plotter_ir/table_render.rs",
    "schematic_plotter_ir/image_decode.rs",
    "schematic_plotter_ir/text_metrics.rs",
    "symbol_plotter_ir.rs",
    "symbol_text.rs",
    "symbol_pin.rs",
    "plotter_text_cache.rs",
    "text_block_layout.rs",
    "text_linebreak.rs",
    "text_metadata.rs",
    "text_render_cache.rs",
    "cad-text-realization/",
)


def containment(site: Site) -> str:
    path = site.path
    if site.lane == "python":
        if site.stage == "compile":
            return "netlist"
        if site.stage == "plot":
            return "object"
        if site.stage == "svg":
            return "page"
        if path.endswith(
            ("kicad_design.py", "kicad_project.py", "kicad_project_libraries.py")
        ):
            return "project"
        return "file"
    if site.stage == "compile":
        return "netlist"
    if site.stage in {"projection", "svg"}:
        return "page"
    if site.stage == "parse":
        if site.function in RUST_PROJECT_FUNCTIONS or path.endswith(
            (
                "source_bundle.rs",
                "project.rs",
                "schematic_project.rs",
                "project/fabrication_rules.rs",
                "project/json_preflight.rs",
                "definition_cache.rs",
                "definition_cache/admission.rs",
            )
        ):
            return "project"
        return "file"
    if any(module in path for module in RUST_OBJECT_MODULES):
        return "object"
    if (
        path.endswith("schematic_plotter_ir.rs")
        and site.function not in RUST_PAGE_FUNCTIONS
    ):
        return "object"
    return "page"


def scan_rust(scope: dict[str, tuple[str, Path]], helpers: set[str]) -> list[Site]:
    sites: list[Site] = []
    helper_call = (
        re.compile(r"\b(" + "|".join(sorted(helpers)) + r")\(") if helpers else None
    )
    limit_call = re.compile(r"\b(" + "|".join(LIMIT_HELPERS) + r")\b")
    for module, (stage, path) in sorted(scope.items()):
        text = path.read_text(encoding="utf-8")
        lines = text.splitlines()
        skipped = _strip_rust_tests(lines)
        keep = sliced_lines(module, path, scope)
        in_default = False
        function = ""
        for index, raw in enumerate(lines):
            declared = FUNCTION.match(raw)
            if declared:
                function = declared.group(1)
            if skipped[index] or (keep is not None and index not in keep):
                continue
            code = raw.split("//", 1)[0]
            if not code.strip():
                continue
            if re.match(r"\s*impl\s+Default\s+for\s+\w*(?:Limits|Budget)\b", code):
                in_default = True
            elif in_default and re.match(r"^}\s*$", raw):
                in_default = False
            kind = None
            # A default of the type's maximum is no ceiling: an ignored bridge
            # field that reads as unbounded.
            unbounded = re.search(r"\b(?:usize|u64|u32|i64)::MAX\b", code)
            if not unbounded and (
                CAP_CONST.match(code) or in_default and CAP_DEFAULT.match(code)
            ):
                kind = "cap"
            else:
                for name, pattern in RUST_PATTERNS:
                    if pattern.search(code):
                        kind = name
                        break
            if kind is None and ERR_CONSTRUCT.search(code) and "map_err" not in code:
                kind = "error"
            if kind is None and helper_call is not None and helper_call.search(code):
                if not re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?fn\s", code):
                    kind = "error"
            if (
                kind is None
                and "map_err(" in code
                and re.search(r"Error|error\(|failure\(", code)
            ):
                kind = "error" if STRING.search(code) else "propagation"
            if (
                kind is None
                and LIMIT_CHECK.search(code)
                and ("if " in code or "return" in code or "ok_or" in code)
            ):
                kind = "limit_check"
            if kind is None:
                continue
            if kind == "error" and limit_call.search(code):
                kind = "limit_check"
            if kind == "error" and re.search(
                r"map_err\(\|[a-z_]+\|\s*[a-z_]+\([^\"]*\)\)", code
            ):
                kind = "propagation"
            message = _message(lines, index)
            sites.append(
                Site(
                    function=function,
                    lane="rust",
                    stage=stage,
                    path=_report_path(path),
                    line=index + 1,
                    kind=kind,
                    code=raw.strip()[:200],
                    message=message[:300],
                )
            )
    return sites


def rust_error_helpers(scope: dict[str, tuple[str, Path]]) -> set[str]:
    """Local functions that only build an error value."""
    helpers: set[str] = set()
    pattern = re.compile(
        r"fn\s+([a-z_][a-z0-9_]*)\s*(?:<[^>]*>)?\([^)]*\)\s*->\s*(?:[A-Za-z_:]*Error|SourceBundleError)\b\s*\{"
    )
    for _, path in scope.values():
        for match in pattern.finditer(path.read_text(encoding="utf-8")):
            helpers.add(match.group(1))
    return helpers


# --------------------------------------------------------------------------
# Python scope and scanning
# --------------------------------------------------------------------------


def python_scope() -> dict[str, tuple[str, Path]]:
    scope: dict[str, tuple[str, Path]] = {}
    for stage, entries in PY_ENTRIES.items():
        pending = list(entries)
        while pending:
            module = pending.pop()
            path = PY_SRC / f"{module}.py"
            if (
                module in scope
                or not path.is_file()
                or module.startswith(PY_EXCLUDED_PREFIXES)
            ):
                continue
            scope[module] = (_stage(module, PY_STAGES, stage), path)
            text = path.read_text(encoding="utf-8")
            for match in re.finditer(r"from\s+\.([a-z_][a-z0-9_]*)\s+import", text):
                pending.append(match.group(1))
            for match in re.finditer(
                r"import_module\(\s*['\"]\.([a-z_][a-z0-9_]*)", text
            ):
                pending.append(match.group(1))
    return scope


PY_PATTERNS = [
    ("raise", re.compile(r"^\s*raise\b")),
    ("assert", re.compile(r"^\s*assert\b")),
    (
        "cap",
        re.compile(
            r"^(?:_?MAX_[A-Z0-9_]*|[A-Z0-9_]*_LIMIT[A-Z0-9_]*)\s*(?::[^=]*)?=\s*\d"
        ),
    ),
    ("exit", re.compile(r"\bsys\.exit\(")),
]


def scan_python(scope: dict[str, tuple[str, Path]]) -> list[Site]:
    sites: list[Site] = []
    for module, (stage, path) in sorted(scope.items()):
        lines = path.read_text(encoding="utf-8").splitlines()
        for index, raw in enumerate(lines):
            code = raw.split("#", 1)[0]
            for kind, pattern in PY_PATTERNS:
                if pattern.search(code):
                    message = _message(lines, index)
                    if not message:
                        single = re.search(r"'((?:[^'\\]|\\.)*)'", raw)
                        message = single.group(1) if single else ""
                    sites.append(
                        Site(
                            lane="python",
                            stage=stage,
                            path=path.relative_to(PACKAGE_ROOT).as_posix(),
                            line=index + 1,
                            kind=kind,
                            code=raw.strip()[:200],
                            message=message[:300],
                        )
                    )
                    break
    return sites


# --------------------------------------------------------------------------
# Classification
# --------------------------------------------------------------------------


def classify(site: Site) -> None:
    text = f"{site.message} {site.code}"
    if site.kind == "propagation" or (
        site.lane == "python" and re.match(r"raise(?:\s+exc\b.*|\s*)$", site.code)
    ):
        site.kind = "propagation"
        site.klass, site.basis = "propagation", "rule:re-raise"
        return
    for override in OVERRIDES:
        if override.get("where") and override["where"] not in site.path:
            continue
        if re.search(override["match"], site.message or site.code, re.IGNORECASE):
            site.klass = override["class"]
            site.basis = "override"
            site.citation = override.get("citation", "")
            site.kicad = override.get("kicad", override.get("basis", ""))
            site.input_reachable = bool(override.get("input_reachable"))
            return
    if site.kind in {"error", "raise"} and not LIMIT_RE.search(site.message):
        for family in FAMILY_OVERRIDES:
            if re.search(family["path"], site.path) and re.search(
                family["match"], site.message or site.code, re.IGNORECASE
            ):
                site.klass, site.basis = "invariant", "family:" + family["basis"]
                return
    if site.kind in {"cap", "limit_check"}:
        site.klass, site.basis = "resource_limit", f"rule:{site.kind}"
    elif site.kind in {"panic", "assert", "unwrap", "expect"}:
        site.klass, site.basis = "invariant", f"rule:{site.kind}"
    elif LIMIT_RE.search(text):
        site.klass, site.basis = "resource_limit", "rule:limit-text"
    elif INVARIANT_RE.search(site.message):
        site.klass, site.basis = "invariant", "rule:invariant-text"
    else:
        site.klass, site.basis = "unverified", "rule:content"


def _matches_group(site_message: str, message: str, core: str) -> bool:
    prefix = site_message.split("{", 1)[0].strip()
    if len(prefix) < 12:
        return False
    if "{" not in site_message:
        return site_message in message
    return prefix in message or core.startswith(prefix)


def attach_sweep(
    sites: list[Site], sweep: dict[str, Any] | None
) -> list[dict[str, Any]]:
    if sweep is None:
        return []
    mapped = []
    for lane, data in sweep.get("lanes", {}).items():
        for group in data.get("groups", []):
            message = group["examples"][0]["message"] if group.get("examples") else ""
            core = (
                re.sub(r"^.*?:\s(?=[a-z])", "", message) if ":" in message else message
            )
            core = re.sub(r"\s+[0-9a-f-]{20,}$", "", core)
            hits = [
                site
                for site in sites
                if site.lane == lane and _matches_group(site.message, message, core)
            ]
            for site in hits:
                site.sweep_groups.append(group["key"])
                if site.klass == "invariant":
                    site.input_reachable = True
            mapped.append(
                {
                    "lane": lane,
                    "group": group["key"],
                    "pages": group["pages"],
                    "roots": len(group["roots"]),
                    "sites": [f"{site.path}:{site.line}" for site in hits],
                    "classes": sorted({site.klass for site in hits}),
                }
            )
    return mapped


def families(sites: list[Site]) -> list[dict[str, Any]]:
    grouped: dict[tuple[str, str, str], list[Site]] = defaultdict(list)
    for site in sites:
        key = re.sub(r"\{[^}]*\}", "{}", site.message) or site.code
        grouped[(site.lane, site.klass, key)].append(site)
    rows = []
    for (lane, klass, key), members in grouped.items():
        rows.append(
            {
                "lane": lane,
                "class": klass,
                "reason": key,
                "count": len(members),
                "stages": sorted({site.stage for site in members}),
                "sites": [f"{site.path}:{site.line}" for site in members[:12]],
            }
        )
    return sorted(
        rows, key=lambda row: (row["lane"], row["class"], -row["count"], row["reason"])
    )


def compact(report: dict[str, Any], sites: list[Site]) -> dict[str, Any]:
    """Reviewable evidence: every non-limit site as a row, limits by file."""
    rows = [
        [
            site.lane,
            site.stage,
            f"{site.path}:{site.line}",
            site.kind,
            site.klass,
            site.basis,
            site.message[:160] or site.code[:160],
            site.citation,
            site.input_reachable,
            site.containment,
        ]
        for site in sites
        if site.klass not in {"resource_limit", "propagation"}
    ]
    limits: dict[str, dict[str, Any]] = defaultdict(lambda: {"caps": [], "checks": []})
    for site in sites:
        if site.klass != "resource_limit":
            continue
        entry = limits[f"{site.lane}:{site.path}"]
        if site.kind == "cap":
            name = re.match(
                r"\s*(?:pub\s+)?(?:const\s+)?([A-Za-z_][A-Za-z0-9_]*)", site.code
            )
            entry["caps"].append(
                f"{site.line} {name.group(1) if name else site.code[:40]}"
            )
        else:
            entry["checks"].append(site.line)
    return {
        "scope": report["scope"],
        "counts": report["counts"],
        "sweep_mapping": report["sweep_mapping"],
        "site_columns": [
            "lane",
            "stage",
            "site",
            "kind",
            "class",
            "basis",
            "message",
            "citation",
            "input_reachable",
            "containment",
        ],
        "sites": rows,
        "resource_limits_by_file": dict(sorted(limits.items())),
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--out", required=True)
    parser.add_argument("--sweep", help="summary.json from schematic_corpus_sweep.py")
    args = parser.parse_args(argv)
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    rust = rust_scope()
    helpers = rust_error_helpers(rust)
    python = python_scope()
    sites = _dedupe(scan_rust(rust, helpers)) + _dedupe(scan_python(python))
    for site in sites:
        classify(site)
        site.containment = containment(site)
    sweep = (
        json.loads(Path(args.sweep).read_text(encoding="utf-8")) if args.sweep else None
    )
    mapping = attach_sweep(sites, sweep)
    counts: dict[str, Any] = {}
    for lane in ("rust", "python"):
        lane_sites = [site for site in sites if site.lane == lane]
        lane_sites = [site for site in lane_sites if site.klass != "propagation"]
        counts[lane] = {
            "propagation_excluded": sum(
                1 for site in sites if site.lane == lane and site.klass == "propagation"
            ),
            "total": len(lane_sites),
            "by_class": dict(Counter(site.klass for site in lane_sites)),
            "by_kind": dict(Counter(site.kind for site in lane_sites)),
            "by_containment_class": {
                where: dict(
                    Counter(
                        site.klass for site in lane_sites if site.containment == where
                    )
                )
                for where in ("project", "page", "file", "object", "netlist")
                if any(site.containment == where for site in lane_sites)
            },
            "by_stage_class": {
                stage: dict(
                    Counter(site.klass for site in lane_sites if site.stage == stage)
                )
                for stage in sorted({site.stage for site in lane_sites})
            },
            "input_reachable_invariants": sum(
                1
                for site in lane_sites
                if site.klass == "invariant" and site.input_reachable
            ),
        }
    report = {
        "scope": {
            "rust": {
                module: [stage, _report_path(path)]
                for module, (stage, path) in sorted(rust.items())
            },
            "python": {
                module: [stage, path.relative_to(PACKAGE_ROOT).as_posix()]
                for module, (stage, path) in sorted(python.items())
            },
            "rust_error_helpers": sorted(helpers),
        },
        "counts": counts,
        "sweep_mapping": mapping,
        "families": families(sites),
        "sites": [asdict(site) for site in sites],
    }
    (out / "refusal-audit.json").write_text(
        json.dumps(report, indent=2) + "\n", encoding="utf-8"
    )
    (out / "refusal-audit.compact.json").write_text(
        json.dumps(compact(report, sites), indent=1) + "\n", encoding="utf-8"
    )
    lines = []
    for lane, data in counts.items():
        lines.append(
            f"[{lane}] {data['total']} sites; by class {data['by_class']}; by kind {data['by_kind']}"
        )
        lines.append(
            f"  input-reachable invariants: {data['input_reachable_invariants']}"
        )
        for where, row in data["by_containment_class"].items():
            lines.append(f"  stops {where}: {row}")
        for stage, row in data["by_stage_class"].items():
            lines.append(f"  {stage}: {row}")
    for row in mapping:
        lines.append(
            f"sweep [{row['lane']}] {row['group']}: {row['pages']} pages -> {row['classes']} {row['sites'][:4]}"
        )
    (out / "refusal-audit.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
