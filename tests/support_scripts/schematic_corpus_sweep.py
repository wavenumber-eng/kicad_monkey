"""Sweep real KiCad schematics through KiCad Monkey's Rust and Python paths.

Advisory research tool, not a test gate. Real-world projects are a sweep: this
script records, per page, whether each implementation drew it, drew it with
omissions or stopped, and groups the stops by reason and layer. Failure groups
then become small synthetic cases under the normal test conventions.

Stages per root:
- Rust: discovery/parse, source bundle, ``KiCadSchematicCompilation::build``,
  ``page_plot`` per occurrence, a0 projection, ``render_schematic_svg``
  (``src/rs/kicad-monkey-svg/examples/schematic_corpus_sweep.rs``).
- Python: ``KiCadDesign`` load (parse), ``to_netlist`` (compile),
  ``to_schematic_instance_ir`` per instance (plot), ``render_ir_to_svg``.

"Drawn with omissions" means the page plotted but has fewer plot records of a
kind than the page source has top-level forms of that kind.

Each root runs in its own process so an abort or hang cannot hide other roots.
Output is ignored: ``tests/temp/schematic_sweep/<label>/``.

Usage (from the package root, in its development environment)::

    cargo build --release -p kicad-monkey-svg --example schematic_corpus_sweep
    python tests/support_scripts/schematic_corpus_sweep.py run --corpus DIR --label run1
    python tests/support_scripts/schematic_corpus_sweep.py compare run1 run2
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import logging
import os
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import warnings
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

PACKAGE_ROOT = Path(__file__).resolve().parents[2]
# Any directory tree of KiCad projects and schematics.
DEFAULT_CORPUS = os.environ.get("KM_SWEEP_CORPUS")
DEFAULT_OUT = PACKAGE_ROOT / "tests" / "temp" / "schematic_sweep"
DEFAULT_RUST_BIN = (
    PACKAGE_ROOT / "target" / "release" / "examples" / "schematic_corpus_sweep.exe"
)
EXCLUDED_PARTS = {"output", "reference_output", "review", "review_tmp", ".history"}
SHEETFILE = re.compile(r'\(property\s+"Sheet ?file"\s+"((?:[^"\\]|\\.)*)"')
FORM_RECORDS = {
    "symbol": "symbol_instance",
    "wire": "wire",
    "bus": "bus",
    "bus_entry": "bus_entry",
    "junction": "junction",
    "no_connect": "no_connect",
    "label": "label",
    "global_label": "global_label",
    "hierarchical_label": "hierarchical_label",
    "netclass_flag": "netclass_flag",
    "directive_label": "netclass_flag",
    "text": "text",
    "text_box": "text_box",
    "polyline": "graphic_polyline",
    "arc": "graphic_arc",
    "circle": "graphic_circle",
    "rectangle": "graphic_rectangle",
    "bezier": "graphic_bezier",
    "rule_area": "rule_area",
    "image": "image",
    "table": "table",
    "sheet": "sheet",
}
# Layers this sweep can observe. Downstream consumers of the Plotter IR are
# not exercised here.
STAGE_LAYERS = {
    "discovery": "sweep input (sheet reference)",
    "parse": "kicad_monkey parse",
    "bundle": "kicad_monkey source bundle",
    "compile": "kicad_monkey schematic compilation",
    "hierarchy": "kicad_monkey hierarchy",
    "plot": "kicad_monkey page plot",
    "projection": "kicad_monkey a0 projection",
    "svg": "kicad_monkey svg",
    "process": "sweep process",
}


def portable(path: Path | str) -> str:
    return str(path).replace("\\", "/")


def top_level_forms(text: str) -> dict[str, int]:
    """Count top-level child forms of ``(kicad_sch ...)`` by head atom."""
    counts: Counter[str] = Counter()
    depth = 0
    index = 0
    length = len(text)
    while index < length:
        char = text[index]
        if char == '"':
            index += 1
            while index < length and text[index] != '"':
                index += 2 if text[index] == "\\" else 1
        elif char == "(":
            depth += 1
            if depth == 2:
                match = re.match(r"\s*([^\s()\"]+)", text[index + 1 : index + 80])
                if match:
                    counts[match.group(1)] += 1
        elif char == ")":
            depth -= 1
        index += 1
    return dict(counts)


def missing_records(
    forms: dict[str, int], records: dict[str, int]
) -> dict[str, list[int]]:
    expected: Counter[str] = Counter()
    for form, record in FORM_RECORDS.items():
        expected[record] += forms.get(form, 0)
    return {
        record: [count, records.get(record, 0)]
        for record, count in sorted(expected.items())
        if records.get(record, 0) < count
    }


# --------------------------------------------------------------------------
# Discovery
# --------------------------------------------------------------------------


def _included(path: Path, corpus: Path) -> bool:
    parts = path.relative_to(corpus).parts
    return not any(part in EXCLUDED_PARTS for part in parts[:-1])


def _sheet_children(path: Path) -> list[Path]:
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return []
    children = []
    for match in SHEETFILE.finditer(text):
        name = match.group(1).replace('\\"', '"').replace("\\\\", "\\")
        children.append(Path(os.path.normpath(path.parent / name.replace("\\", "/"))))
    return children


def _closure(root: Path) -> set[Path]:
    seen: set[Path] = set()
    pending = [root]
    while pending:
        path = pending.pop()
        if path in seen or not path.is_file():
            continue
        seen.add(path)
        pending.extend(_sheet_children(path))
    return seen


def _content_key(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(_closure(root)):
        relative = os.path.relpath(path, root.parent).replace("\\", "/")
        digest.update(relative.encode("utf-8") + b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()[:16]


def discover_roots(corpus: Path) -> dict[str, Any]:
    """Project roots first, then every schematic not reached from a root."""
    schematics = sorted(
        Path(os.path.normpath(path))
        for path in corpus.rglob("*.kicad_sch")
        if _included(path, corpus)
    )
    excluded = sorted(
        portable(path.relative_to(corpus))
        for path in corpus.rglob("*.kicad_sch")
        if not _included(path, corpus)
    )
    roots: list[dict[str, Any]] = []
    covered: set[Path] = set()
    for project in sorted(corpus.rglob("*.kicad_pro")):
        if not _included(project, corpus):
            continue
        schematic = Path(os.path.normpath(project.with_suffix(".kicad_sch")))
        if not schematic.is_file():
            continue
        roots.append(
            {
                "id": portable(schematic.relative_to(corpus)),
                "root_schematic": portable(schematic),
                "project": portable(Path(os.path.normpath(project))),
                "kind": "project",
            }
        )
        covered |= _closure(schematic)
    remaining = [path for path in schematics if path not in covered]
    referenced: set[Path] = set()
    for path in remaining:
        referenced.update(_sheet_children(path))
    for path in remaining:
        if path in covered or path in referenced:
            continue
        roots.append(
            {
                "id": portable(path.relative_to(corpus)),
                "root_schematic": portable(path),
                "project": None,
                "kind": "standalone",
            }
        )
        covered |= _closure(path)
    for path in remaining:  # sheet cycles with no outside parent
        if path not in covered:
            roots.append(
                {
                    "id": portable(path.relative_to(corpus)),
                    "root_schematic": portable(path),
                    "project": None,
                    "kind": "standalone",
                }
            )
            covered |= _closure(path)
    for root in roots:
        root["content_key"] = _content_key(Path(root["root_schematic"]))
        if root["project"]:
            project = Path(root["project"]).read_bytes()
            root["content_key"] += hashlib.sha256(project).hexdigest()[:8]
    return {
        "corpus": portable(corpus),
        "schematic_files": len(schematics),
        "unique_schematic_contents": len(
            {hashlib.sha256(path.read_bytes()).hexdigest() for path in schematics}
        ),
        "excluded_output_copies": len(excluded),
        "roots": roots,
        "uncovered": [portable(p) for p in schematics if p not in covered],
    }


# --------------------------------------------------------------------------
# Python lane (runs in a child process per root)
# --------------------------------------------------------------------------


def _python_frame(error: BaseException) -> str | None:
    frames = traceback.extract_tb(error.__traceback__)
    for frame in reversed(frames):
        name = portable(frame.filename)
        if "/kicad_monkey/" in name:
            short = name.split("/kicad_monkey/", 1)[1]
            return f"{short}:{frame.lineno} {frame.name}"
    return None


def _python_outcome(error: BaseException) -> dict[str, Any]:
    return {
        "ok": False,
        "kind": type(error).__name__,
        "message": str(error)[:2000],
        "source_path": _python_frame(error),
        "panic": False,
    }


class _Collector(logging.Handler):
    def __init__(self) -> None:
        super().__init__(level=logging.WARNING)
        self.messages: list[str] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.messages.append(f"{record.name}: {record.getMessage()}"[:500])


def python_root(root: dict[str, Any]) -> dict[str, Any]:
    from kicad_monkey import KiCadDesign, KiCadSchematic, render_ir_to_svg

    started = time.perf_counter()
    report: dict[str, Any] = {
        "id": root["id"],
        "root_schematic": root["root_schematic"],
        "project": root["project"],
        "files": [],
        "discovery_issues": [],
        "expected_pages": None,
        "bundle": {"ok": True, "panic": False},
        "compile": {"ok": True, "panic": False},
        "compile_issues": [],
        "pages": [],
    }
    collector = _Collector()
    logging.getLogger().addHandler(collector)
    warnings.simplefilter("always")
    try:
        if root["project"]:
            design = KiCadDesign.from_project_file(root["project"])
        else:
            design = KiCadDesign(
                schematics=[KiCadSchematic.load_page(root["root_schematic"])]
            )
        report["parse"] = {"ok": True, "panic": False}
        instances = design.schematic_instances()
    except Exception as error:  # noqa: BLE001 - the sweep records every stop
        report["parse"] = _python_outcome(error)
        report["compile"] = {"ok": False, "kind": "not_run", "panic": False}
        report["elapsed_ms"] = (time.perf_counter() - started) * 1000
        return report
    report["expected_pages"] = len(instances)
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        try:
            design.to_netlist()
        except Exception as error:  # noqa: BLE001
            report["compile"] = _python_outcome(error)
        report["compile_issues"] = sorted(
            {f"{w.category.__name__}: {w.message}"[:500] for w in caught}
        )
    report["diagnostics"] = [
        _diagnostic_row(row)
        for row in [*design.schematic_diagnostics(), *design.netlist_diagnostics()]
    ]
    root_dir = Path(root["root_schematic"]).parent
    for instance in instances:
        report["pages"].append(
            _python_page(design, instance, root_dir, collector, render_ir_to_svg)
        )
    logging.getLogger().removeHandler(collector)
    report["elapsed_ms"] = (time.perf_counter() - started) * 1000
    return report


def _diagnostic_row(row) -> dict[str, Any]:
    data = row.to_dict()
    data.pop("occurrence", None)
    return data


def _python_page(
    design, instance, root_dir: Path, collector: _Collector, render
) -> dict[str, Any]:
    started = time.perf_counter()
    source = instance.source_path
    try:
        source_path = portable(Path(source).relative_to(root_dir)) if source else ""
    except ValueError:
        source_path = portable(source)
    page: dict[str, Any] = {
        "occurrence_index": instance.instance_index,
        "occurrence_address": instance.sheet_instance_path or instance.sheet_path_uuids,
        "human_address": instance.sheet_path,
        "source_path": source_path,
        "status": "stopped",
        "issues": [],
        "diagnostics": [],
        "svg_warnings": [],
        "records": {},
        "empty": {},
        "missing": {},
        "svg_bytes": 0,
    }
    collector.messages.clear()
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        try:
            diagnostics: list = []
            document = design.to_schematic_instance_ir(
                instance, diagnostics=diagnostics
            )
            page["diagnostics"] = [_diagnostic_row(row) for row in diagnostics]
        except Exception as error:  # noqa: BLE001
            page.update(stage="plot", error=_python_outcome(error))
            document = None
        if document is not None:
            page["records"] = dict(Counter(record.kind for record in document.records))
            page["empty"] = dict(
                Counter(
                    record.kind for record in document.records if not record.operations
                )
            )
            if source and not getattr(instance.schematic, "placeholder", False):
                try:
                    forms = top_level_forms(Path(source).read_text(encoding="utf-8"))
                    page["missing"] = missing_records(forms, page["records"])
                except OSError:
                    pass
            try:
                svg = render(document)
                page["svg_bytes"] = len(svg)
                left_out = any(
                    row["severity"] == "error" for row in page["diagnostics"]
                )
                page["status"] = (
                    "drawn_with_omissions" if page["missing"] or left_out else "drawn"
                )
            except Exception as error:  # noqa: BLE001
                page.update(stage="svg", error=_python_outcome(error))
        page["issues"] = sorted(
            {f"{w.category.__name__}: {w.message}"[:500] for w in caught}
            | set(collector.messages)
        )
    page["elapsed_ms"] = (time.perf_counter() - started) * 1000
    return page


# --------------------------------------------------------------------------
# Orchestration
# --------------------------------------------------------------------------


def _stopped_root(root: dict[str, Any], stage: str, message: str) -> dict[str, Any]:
    return {
        "id": root["id"],
        "root_schematic": root["root_schematic"],
        "project": root["project"],
        "files": [],
        "discovery_issues": [],
        "expected_pages": None,
        "bundle": {"ok": True, "panic": False},
        "compile": {"ok": False, "kind": stage, "message": message, "panic": True},
        "compile_issues": [],
        "pages": [],
        "process_failure": {"stage": "process", "message": message},
    }


def _run_child(
    command: list[str], output: Path, root: dict[str, Any], timeout: float
) -> dict[str, Any]:
    started = time.perf_counter()
    try:
        completed = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return _stopped_root(root, "timeout", f"root exceeded {timeout:.0f} s")
    if completed.returncode != 0 or not output.is_file():
        tail = (completed.stderr or completed.stdout or "")[-1500:]
        return _stopped_root(
            root, "process", f"exit {completed.returncode}: {tail.strip()}"
        )
    report = json.loads(output.read_text(encoding="utf-8"))
    if "roots" in report:
        report = report["roots"][0]
    report["process_ms"] = (time.perf_counter() - started) * 1000
    return report


def _slot(root: dict[str, Any]) -> str:
    return hashlib.sha256(root["id"].encode("utf-8")).hexdigest()[:16]


def run_rust(
    root: dict[str, Any], binary: Path, scratch: Path, timeout: float
) -> dict[str, Any]:
    request = scratch / f"rust_{_slot(root)}.request.json"
    output = scratch / f"rust_{_slot(root)}.report.json"
    request.write_text(json.dumps({"roots": [root]}), encoding="utf-8")
    return _run_child([str(binary), str(request), str(output)], output, root, timeout)


def run_python(root: dict[str, Any], scratch: Path, timeout: float) -> dict[str, Any]:
    request = scratch / f"py_{_slot(root)}.request.json"
    output = scratch / f"py_{_slot(root)}.report.json"
    request.write_text(json.dumps(root), encoding="utf-8")
    command = [
        sys.executable,
        str(Path(__file__).resolve()),
        "python-root",
        str(request),
        str(output),
    ]
    return _run_child(command, output, root, timeout)


def run(args: argparse.Namespace) -> int:
    corpus = Path(args.corpus).resolve()
    out = Path(args.out) / args.label
    out.mkdir(parents=True, exist_ok=True)
    plan = discover_roots(corpus)
    if args.only:
        plan["roots"] = [root for root in plan["roots"] if args.only in root["id"]]
    if args.distinct_only:
        seen_keys: set[str] = set()
        distinct = []
        for root in plan["roots"]:
            if root["content_key"] not in seen_keys:
                seen_keys.add(root["content_key"])
                distinct.append(root)
        plan["roots"] = distinct
    (out / "roots.json").write_text(json.dumps(plan, indent=2), encoding="utf-8")
    lanes = [lane for lane in ("rust", "python") if lane in args.lanes]
    timings: dict[str, float] = {}
    with tempfile.TemporaryDirectory(prefix="km_sweep_") as scratch_text:
        scratch = Path(scratch_text)
        for lane in lanes:
            started = time.perf_counter()
            with ThreadPoolExecutor(max_workers=args.jobs) as pool:
                if lane == "rust":
                    futures = [
                        pool.submit(
                            run_rust,
                            root,
                            Path(args.rust_bin),
                            scratch,
                            args.rust_timeout,
                        )
                        for root in plan["roots"]
                    ]
                else:
                    futures = [
                        pool.submit(run_python, root, scratch, args.python_timeout)
                        for root in plan["roots"]
                    ]
                reports = [future.result() for future in futures]
            timings[lane] = time.perf_counter() - started
            lane_report = {
                "implementation": lane,
                "wall_seconds": timings[lane],
                "jobs": args.jobs,
                "roots": reports,
            }
            (out / f"{lane}_report.json").write_text(
                json.dumps(lane_report, indent=2), encoding="utf-8"
            )
            print(f"{lane}: {len(reports)} roots in {timings[lane]:.1f} s", flush=True)
    summary = summarize(out, lanes, plan)
    (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    (out / "summary.txt").write_text(render_summary(summary), encoding="utf-8")
    print(render_summary(summary))
    return 0


# --------------------------------------------------------------------------
# Load pass: parse-only, every KiCad file, archive members read in memory
# --------------------------------------------------------------------------

LOAD_SUFFIXES = {".kicad_sch": "schematic", ".kicad_pro": "project"}
LEGACY_HEADER = re.compile(rb"^EESchema Schematic File Version\s+(\d+)")
SEXPR_VERSION = re.compile(rb"\(version\s+(\d+)\)")
NESTED_ARCHIVE_LIMIT = 512 * 1024 * 1024  # nested archives are opened in memory
DISK_FLOOR = 100 * 1024**3


def load_kind(name: str, head: bytes | None = None) -> str | None:
    """The load kind for one file name; legacy `.sch` needs its first bytes."""
    lowered = name.replace("\\", "/").rsplit("/", 1)[-1].lower()
    if lowered == "sym-lib-table":
        return "sym_lib_table"
    for suffix, kind in LOAD_SUFFIXES.items():
        if lowered.endswith(suffix):
            return kind
    if lowered.endswith(".sch") and head is not None and LEGACY_HEADER.match(head):
        return "legacy_schematic"
    return None


def file_version(kind: str, data: bytes) -> int | None:
    if kind == "legacy_schematic":
        match = LEGACY_HEADER.match(data)
    elif kind == "project":
        try:
            meta = json.loads(data.decode("utf-8", errors="replace")).get("meta", {})
        except (ValueError, AttributeError):
            return None
        version = meta.get("version") if isinstance(meta, dict) else None
        return version if isinstance(version, int) else None
    else:
        match = SEXPR_VERSION.search(data[:8192])
    return int(match.group(1)) if match else None


# The corpus support policy (scripts/build_kicad_corpus_manifest.py).
STRICT_KICAD_9_10_MIN_SCHEMATIC_VERSION = 20240716
KICAD_7_8_COMPAT_MIN_SCHEMATIC_VERSION = 20230121


def kicad_lane(kind: str, version: int | None) -> str:
    """Support lane: strict KiCad 9/10, compatibility KiCad 7/8, or older."""
    if kind == "legacy_schematic":
        return "legacy_5"
    if kind != "schematic":
        return "n/a"
    if version is None:
        return "unknown"
    if version >= STRICT_KICAD_9_10_MIN_SCHEMATIC_VERSION:
        return "strict_9_10"
    if version >= KICAD_7_8_COMPAT_MIN_SCHEMATIC_VERSION:
        return "compat_7_8"
    return "pre_7"


def _archive_members(archive, prefix: str, depth: int = 0):
    """(location, kind, bytes) for KiCad members, recursing into nested zips."""
    import zipfile

    for info in archive.infolist():
        if info.is_dir():
            continue
        name = info.filename
        location = f"{prefix}!{name}"
        lowered = name.lower()
        if (
            lowered.endswith(".zip")
            and depth < 2
            and info.file_size <= NESTED_ARCHIVE_LIMIT
        ):
            try:
                with zipfile.ZipFile(io.BytesIO(archive.read(info))) as nested:
                    yield from _archive_members(nested, location, depth + 1)
            except (zipfile.BadZipFile, OSError, RuntimeError, ValueError) as error:
                yield location, "archive_error", str(error).encode()
            continue
        kind = "legacy_schematic" if lowered.endswith(".sch") else load_kind(name)
        if kind is None:
            continue
        try:
            data = archive.read(info)
        except (zipfile.BadZipFile, OSError, RuntimeError, ValueError) as error:
            yield location, "archive_error", str(error).encode()
            continue
        if kind == "legacy_schematic" and not LEGACY_HEADER.match(data):
            continue
        yield location, kind, data


def iter_load_items(corpus: Path, exclude_outputs: bool):
    """Every KiCad file under the corpus, plus zip members read in memory."""
    import zipfile

    for path in sorted(corpus.rglob("*")):
        if not path.is_file():
            continue
        if exclude_outputs and not _included(path, corpus):
            continue
        location = portable(path.relative_to(corpus))
        if path.suffix.lower() == ".zip":
            try:
                with zipfile.ZipFile(path) as archive:
                    yield from _archive_members(archive, location)
            except (zipfile.BadZipFile, OSError, RuntimeError, ValueError) as error:
                yield location, "archive_error", str(error).encode()
            continue
        head = None
        if path.suffix.lower() == ".sch":
            with path.open("rb") as handle:
                head = handle.read(64)
        kind = load_kind(path.name, head)
        if kind is not None:
            yield location, kind, path.read_bytes()


class _LoadChild:
    """One long-lived lane process fed stdin frames, restarted after a timeout."""

    def __init__(self, command: list[str]):
        self.command = command
        self.process: subprocess.Popen | None = None
        self.lines: queue.Queue = queue.Queue()

    def _start(self) -> None:
        self.process = subprocess.Popen(
            self.command,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            cwd=PACKAGE_ROOT,
        )
        lines = self.lines = queue.Queue()
        stdout = self.process.stdout

        def pump() -> None:
            for line in stdout:
                lines.put(line)
            lines.put(None)

        threading.Thread(target=pump, daemon=True).start()

    def stop(self) -> None:
        if self.process is not None:
            if self.process.poll() is None:
                self.process.kill()
            self.process.wait()
            self.process = None

    def load(self, key: str, kind: str, data: bytes, timeout: float) -> dict[str, Any]:
        if self.process is None or self.process.poll() is not None:
            self.stop()
            self._start()
        assert self.process is not None and self.process.stdin is not None
        header = json.dumps({"key": key, "kind": kind, "bytes": len(data)})
        try:
            self.process.stdin.write(header.encode() + b"\n" + data)
            self.process.stdin.flush()
        except OSError as error:
            self.stop()
            return {
                "ok": False,
                "kind": "process",
                "message": str(error),
                "panic": False,
            }
        try:
            line = self.lines.get(timeout=timeout)
        except queue.Empty:
            self.stop()
            return {
                "ok": False,
                "kind": "timeout",
                "message": f"exceeded {timeout:.0f} s",
                "panic": False,
            }
        if line is None:
            code = self.process.wait()
            self.stop()
            return {
                "ok": False,
                "kind": "process",
                "message": f"exit {code}",
                "panic": False,
            }
        result = json.loads(line)
        result.pop("key", None)
        return result


def python_load_main() -> int:
    """Parse-only Python lane over stdin frames (see the Rust `--load` mode)."""
    from kicad_monkey import KiCadSchematic
    from kicad_monkey.kicad_project import KiCadProject
    from kicad_monkey.kicad_project_libraries import (
        KiCadLibraryTable,
        KiCadLibraryTableKind,
    )

    sys.setrecursionlimit(max(sys.getrecursionlimit(), 10000))
    warnings.simplefilter("ignore")
    logging.disable(logging.CRITICAL)
    stdin = sys.stdin.buffer
    table_dir = Path(tempfile.mkdtemp(prefix="km_load_"))
    table_path = table_dir / "sym-lib-table"
    try:
        while header := stdin.readline():
            frame = json.loads(header)
            data = stdin.read(frame["bytes"])
            started = time.perf_counter()
            outcome: dict[str, Any] = {"ok": True, "panic": False}
            try:
                text = data.decode("utf-8")
                if frame["kind"] == "schematic":
                    KiCadSchematic.from_text(text)
                elif frame["kind"] == "project":
                    KiCadProject.from_text(text)
                elif frame["kind"] == "sym_lib_table":
                    table_path.write_bytes(data)
                    KiCadLibraryTable.from_file(
                        table_path, KiCadLibraryTableKind.SYMBOL
                    )
                else:
                    raise ValueError(f"unknown load kind {frame['kind']}")
            except Exception as error:  # noqa: BLE001 - the load pass records every stop
                outcome = _python_outcome(error)
            outcome["key"] = frame["key"]
            outcome["elapsed_ms"] = (time.perf_counter() - started) * 1000
            sys.stdout.write(json.dumps(outcome) + "\n")
            sys.stdout.flush()
    finally:
        table_path.unlink(missing_ok=True)
        table_dir.rmdir()
    return 0


def _short(outcome: dict[str, Any]) -> dict[str, Any]:
    keep = {
        key: outcome.get(key)
        for key in ("ok", "kind", "message", "panic", "frame", "elapsed_ms")
    }
    if keep["message"]:
        keep["message"] = str(keep["message"])[:300]
    return {
        key: value
        for key, value in keep.items()
        if value not in (None, False) or key == "ok"
    }


def load(args: argparse.Namespace) -> int:
    """Pass 1: parse-only load of every KiCad file, deduplicated by content."""
    corpus = Path(args.corpus).resolve()
    out = Path(args.out) / args.label
    out.mkdir(parents=True, exist_ok=True)
    lanes = [lane for lane in ("rust", "python") if lane in args.lanes]
    commands = {
        "rust": [str(Path(args.rust_bin)), "--load"],
        "python": [sys.executable, "-I", str(Path(__file__).resolve()), "python-load"],
    }
    timeouts = {"rust": args.rust_timeout, "python": args.python_timeout}
    items: dict[str, dict[str, Any]] = {}
    work: queue.Queue = queue.Queue(maxsize=max(4, args.jobs * 4))
    lock = threading.Lock()
    disk_stop = threading.Event()

    def worker() -> None:
        children = {lane: _LoadChild(commands[lane]) for lane in lanes}
        try:
            while (task := work.get()) is not None:
                digest, kind, data = task
                results = {
                    lane: _short(
                        children[lane].load(digest, kind, data, timeouts[lane])
                    )
                    for lane in lanes
                }
                with lock:
                    items[digest].update(results)
        finally:
            for child in children.values():
                child.stop()

    started = time.perf_counter()
    threads = [threading.Thread(target=worker, daemon=True) for _ in range(args.jobs)]
    for thread in threads:
        thread.start()
    seen_files = 0
    nested_non_archives = 0
    for location, kind, data in iter_load_items(corpus, args.exclude_outputs):
        seen_files += 1
        if seen_files % 500 == 0:
            free = shutil.disk_usage(out).free
            print(
                f"load: {seen_files} files, {len(items)} distinct, {free / 1024**3:.0f} GiB free",
                flush=True,
            )
            if free < DISK_FLOOR:
                disk_stop.set()
                print("load: stopping, free space is under 100 GiB", flush=True)
                break
        if kind == "archive_error":
            if location.lower().endswith(".zip") and "!" in location:
                nested_non_archives += 1  # e.g. Altium history entries named *.zip
                continue
            digest = "archive:" + hashlib.sha256(location.encode()).hexdigest()[:16]
            items[digest] = {
                "kind": kind,
                "locations": [location],
                "message": data.decode(errors="replace")[:300],
            }
            continue
        digest = hashlib.sha256(data).hexdigest()
        with lock:
            if digest in items:
                items[digest]["locations"].append(location)
                continue
            version = file_version(kind, data)
            items[digest] = {
                "kind": kind,
                "size": len(data),
                "version": version,
                "lane": kicad_lane(kind, version),
                "locations": [location],
            }
        # Only strict and compatibility schematics are loaded; older ones are
        # counted by lane (corpus support policy).
        if items[digest]["lane"] in ("strict_9_10", "compat_7_8", "n/a"):
            work.put((digest, kind, data))
    for _ in threads:
        work.put(None)
    for thread in threads:
        thread.join()
    elapsed = time.perf_counter() - started
    with (out / "load.jsonl").open("w", encoding="utf-8") as handle:
        for digest, item in sorted(items.items()):
            handle.write(json.dumps({"sha256": digest, **item}) + "\n")
    summary = load_summary(items, lanes)
    summary.update(
        corpus=portable(corpus),
        files_seen=seen_files,
        elapsed_seconds=elapsed,
        stopped_for_disk=disk_stop.is_set(),
        nested_non_archive_members=nested_non_archives,
    )
    (out / "load_summary.json").write_text(
        json.dumps(summary, indent=2), encoding="utf-8"
    )
    print(json.dumps(summary, indent=2))
    return 0


def _failure_key(outcome: dict[str, Any] | None) -> str:
    if not outcome:
        return "not_run"
    if outcome.get("ok"):
        return "ok"
    message = normalize_reason(str(outcome.get("message") or ""))[:160]
    return f"{outcome.get('kind')}: {message}"


def load_summary(items: dict[str, dict[str, Any]], lanes: list[str]) -> dict[str, Any]:
    by_kind: dict[str, Counter] = defaultdict(Counter)
    failures: dict[str, dict[str, dict[str, Any]]] = {lane: {} for lane in lanes}
    for digest, item in items.items():
        kind = item["kind"]
        group = f"{kind} {item.get('lane', 'n/a')}"
        by_kind[group]["distinct"] += 1
        by_kind[group]["locations"] += len(item["locations"])
        for lane in lanes:
            key = _failure_key(item.get(lane))
            if key == "ok":
                by_kind[group][f"{lane}_ok"] += 1
            elif key != "not_run":
                by_kind[group][f"{lane}_fail"] += 1
                row = failures[lane].setdefault(
                    f"{group} | {key}",
                    {"count": 0, "example": item["locations"][0], "sha256": digest},
                )
                row["count"] += 1
    return {
        "by_kind_and_lane": {
            key: dict(value) for key, value in sorted(by_kind.items())
        },
        "failures": {
            lane: dict(sorted(rows.items(), key=lambda entry: -entry[1]["count"]))
            for lane, rows in failures.items()
        },
    }


def stage(args: argparse.Namespace) -> int:
    """Materialize each archive's KiCad files outside the repo for pass 2.

    Only strict and compatibility schematics (corpus support policy), projects
    and library tables are written, one directory
    per archive, and an archive whose KiCad file set repeats an earlier one is
    skipped. Delete the stage directory after the run.
    """
    corpus = Path(args.corpus).resolve()
    target = Path(args.stage).resolve()
    if PACKAGE_ROOT.resolve() in target.parents or corpus in target.parents:
        raise SystemExit("the stage directory must be outside the repo and the corpus")
    target.mkdir(parents=True, exist_ok=False)
    archives: dict[str, list[tuple[str, bytes]]] = defaultdict(list)
    for location, kind, data in iter_load_items(corpus, args.exclude_outputs):
        if kind in ("archive_error", "legacy_schematic"):
            continue
        if kind == "schematic" and kicad_lane(kind, file_version(kind, data)) not in (
            "strict_9_10",
            "compat_7_8",
        ):
            continue  # older schematics are counted by the load pass only
        container, _, member = location.rpartition("!")
        archives[container or "."].append((member or location, data))
    seen_sets: set[str] = set()
    written = 0
    for index, (container, members) in enumerate(sorted(archives.items())):
        digest = hashlib.sha256()
        for member, data in sorted(members):
            digest.update(member.encode() + b"\0" + hashlib.sha256(data).digest())
        if digest.hexdigest() in seen_sets:
            continue
        seen_sets.add(digest.hexdigest())
        if not any(member.lower().endswith(".kicad_sch") for member, _ in members):
            continue
        folder = (
            target / f"{index:05d}_{re.sub(r'[^A-Za-z0-9_.-]+', '_', container)[-80:]}"
        )
        for member, data in members:
            relative = Path(
                *[
                    part
                    for part in Path(member.replace("\\", "/")).parts
                    if part not in ("..", "/", "\\") and ":" not in part
                ]
            )
            destination = folder / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(data)
            written += len(data)
        if shutil.disk_usage(target).free < DISK_FLOOR:
            print("stage: stopping, free space is under 100 GiB", flush=True)
            break
    (target / "stage_sources.json").write_text(
        json.dumps(sorted(archives), indent=0), encoding="utf-8"
    )
    print(
        f"stage: {len(seen_sets)} distinct archive sets, {written / 1024**2:.0f} MiB written to {target}"
    )
    return 0


# --------------------------------------------------------------------------
# Summary and grouping
# --------------------------------------------------------------------------


def normalize_reason(text: str) -> str:
    text = re.sub(r"[0-9a-fA-F]{8}-[0-9a-fA-F-]{27,}", "<uuid>", text)
    text = re.sub(r'"[^"]*"', '"…"', text)
    text = re.sub(r"'[^']*'", "'…'", text)
    text = re.sub(r"\b\d+(\.\d+)?\b", "N", text)
    text = re.sub(r"[A-Za-z]:[/\\][^\s,;)]*", "<path>", text)
    return text.strip()[:300]


def _stop_rows(root: dict[str, Any]) -> list[dict[str, Any]]:
    """One row per stop: a root-level stop covers every expected page."""
    rows = []
    for file in root.get("files", []):
        parse = file.get("parse", {})
        if not parse.get("ok", True):
            rows.append(
                {"stage": "parse", "outcome": parse, "pages": [], "where": file["path"]}
            )
    for stage in ("parse", "bundle", "compile"):
        outcome = root.get(stage)
        if outcome and not outcome.get("ok", True) and outcome.get("kind") != "not_run":
            stage_name = "process" if root.get("process_failure") else stage
            count = root.get("expected_pages") or 1
            rows.append(
                {
                    "stage": stage_name,
                    "outcome": outcome,
                    "pages": [f"page {index}" for index in range(1, count + 1)],
                    "where": root["id"],
                    "root_stop": True,
                }
            )
    for page in root.get("pages", []):
        if page["status"] == "stopped":
            rows.append(
                {
                    "stage": page.get("stage", "plot"),
                    "outcome": page.get("error", {}),
                    "pages": [page["occurrence_address"]],
                    "where": f"{root['id']}#{page['occurrence_index']} {page['source_path']}",
                }
            )
    return rows


def _root_stopped(root: dict[str, Any], lane: str) -> bool:
    stage = "compile" if lane == "rust" else "parse"
    return not root.get(stage, {}).get("ok", False) or bool(root.get("process_failure"))


def lane_summary(
    lane_report: dict[str, Any], lane: str, keys: dict[str, str]
) -> dict[str, Any]:
    roots = lane_report["roots"]
    status: Counter[str] = Counter()
    unique_status: dict[tuple[str, str], str] = {}
    project_stops = 0
    groups: dict[str, dict[str, Any]] = {}
    signals: dict[str, dict[str, dict[str, Any]]] = {
        "missing": defaultdict(lambda: {"pages": 0, "objects": 0, "examples": []}),
        "empty": defaultdict(lambda: {"pages": 0, "objects": 0, "examples": []}),
    }
    issue_counts: Counter[str] = Counter()
    page_diagnostics: Counter[str] = Counter()
    root_diagnostics: Counter[str] = Counter()
    omissions: dict[tuple[str, str, str], dict[str, Any]] = {}
    for root in roots:
        content = keys.get(root["id"], root["id"])
        for row in root.get("diagnostics", []):
            root_diagnostics[f"{row['severity']}: {row['code']}"] += 1
            _count_omission(omissions, "compilation", root["id"], None, row)
        if _root_stopped(root, lane):
            project_stops += 1
            count = max(root.get("expected_pages") or 0, 1)
            status["stopped"] += count
            for index in range(1, count + 1):
                unique_status[(content, f"page {index}")] = "stopped"
        for page in root.get("pages", []):
            status[page["status"]] += 1
            unique_status[(content, page["occurrence_address"])] = page["status"]
            where = f"{root['id']}#{page['occurrence_index']} {page['source_path']}"
            for kind, (want, got) in page.get("missing", {}).items():
                entry = signals["missing"][kind]
                entry["pages"] += 1
                entry["objects"] += want - got
                if len(entry["examples"]) < 5:
                    entry["examples"].append(f"{where} ({got}/{want})")
            for kind, count in page.get("empty", {}).items():
                entry = signals["empty"][kind]
                entry["pages"] += 1
                entry["objects"] += count
                if len(entry["examples"]) < 5:
                    entry["examples"].append(f"{where} ({count})")
            for issue in page.get("issues", []):
                issue_counts[normalize_reason(issue)] += 1
            for row in page.get("diagnostics", []):
                page_diagnostics[f"{row['severity']}: {row['code']}"] += 1
                _count_omission(omissions, "page", root["id"], page, row)
        for issue in root.get("compile_issues", []):
            issue_counts["compile: " + normalize_reason(issue)] += 1
        for row in _stop_rows(root):
            if lane == "python" and row["stage"] == "compile":
                # Python pages plot independently of the netlist compiler.
                row = dict(row, pages=[], root_stop=False)
            outcome = row["outcome"] or {}
            message = outcome.get("message") or outcome.get("kind") or "unknown"
            key = f"{row['stage']} | {outcome.get('kind', '')} | {normalize_reason(message)}"
            group = groups.setdefault(
                key,
                {
                    "key": key,
                    "stage": row["stage"],
                    "layer": STAGE_LAYERS.get(row["stage"], row["stage"]),
                    "kind": outcome.get("kind"),
                    "panic": outcome.get("panic", False),
                    "pages": 0,
                    "unique_pages": set(),
                    "roots": set(),
                    "unique_roots": set(),
                    "root_stops": 0,
                    "source": outcome.get("source_path"),
                    "examples": [],
                },
            )
            group["pages"] += len(row["pages"])
            group["unique_pages"].update((content, page) for page in row["pages"])
            group["roots"].add(root["id"])
            group["unique_roots"].add(content)
            group["root_stops"] += 1 if row.get("root_stop") else 0
            if len(group["examples"]) < 8:
                group["examples"].append(
                    {
                        "where": row["where"],
                        "message": message[:400],
                        "source": outcome.get("source_path"),
                    }
                )
    group_rows = sorted(groups.values(), key=lambda row: (-row["pages"], row["key"]))
    for row in group_rows:
        row["roots"] = sorted(row["roots"])
        row["unique_pages"] = len(row["unique_pages"])
        row["unique_roots"] = len(row["unique_roots"])
    return {
        "implementation": lane,
        "wall_seconds": lane_report.get("wall_seconds"),
        "roots": len(roots),
        "unique_roots": len({keys.get(root["id"], root["id"]) for root in roots}),
        "projects": sum(1 for root in roots if root.get("project")),
        "root_stops": project_stops,
        "pages": sum(status.values()),
        "status": dict(status),
        "unique_pages": len(unique_status),
        "unique_status": dict(Counter(unique_status.values())),
        "groups": group_rows,
        "missing_records": dict(sorted(signals["missing"].items())),
        "empty_records": dict(sorted(signals["empty"].items())),
        "issues": dict(issue_counts.most_common()),
        "page_diagnostics": dict(sorted(page_diagnostics.items())),
        "root_diagnostics": dict(sorted(root_diagnostics.items())),
        "omissions": _omission_rows(omissions),
    }


SEVERITY_ORDER = {"error": 0, "warning": 1, "info": 2}


def _count_omission(
    omissions: dict[tuple[str, str, str], dict[str, Any]],
    scope: str,
    root_id: str,
    page: dict[str, Any] | None,
    row: dict[str, Any],
) -> None:
    """Accumulate one diagnostic into its (scope, severity, code) group.

    Pages are counted by root and occurrence; objects by the source file,
    object kind and UUID (or message for objects without one), so a file
    reused on several pages counts its objects once per page.
    """
    key = (scope, row["severity"], row["code"])
    group = omissions.setdefault(
        key,
        {"pages": set(), "roots": set(), "objects": set(), "representative": None},
    )
    where = (root_id, page["occurrence_address"]) if page else (root_id, "")
    group["roots"].add(root_id)
    if page:
        group["pages"].add(where)
    group["objects"].add(
        (
            *where,
            row.get("source_path"),
            row.get("object_kind"),
            row.get("object_uuid") or row.get("message"),
        )
    )
    if group["representative"] is None:
        group["representative"] = {
            "page": f"{root_id}#{page['occurrence_index']} {page['source_path']}"
            if page
            else root_id,
            "object": f"{row.get('object_kind')} {row.get('object_uuid') or ''}".strip(),
            "source_path": row.get("source_path"),
            "message": row.get("message"),
        }


def _omission_rows(
    omissions: dict[tuple[str, str, str], dict[str, Any]],
) -> list[dict[str, Any]]:
    """One row per diagnostic code, the shape of the Altium sweep's groups."""
    from kicad_monkey.kicad_diagnostics import DIAGNOSTIC_CODES

    rows = []
    page_codes = {code for scope, _, code in omissions if scope == "page"}
    for (scope, severity, code), group in omissions.items():
        if scope == "compilation" and code in page_codes:
            # The page carries the same object; count it once, there.
            continue
        rows.append(
            {
                "kind": code,
                "severity": severity,
                "scope": scope,
                "page_count": len(group["pages"]),
                "root_count": len(group["roots"]),
                "item_count": len(group["objects"]),
                "representative": group["representative"],
                "kicad": DIAGNOSTIC_CODES.get(code, (None, ""))[1],
            }
        )
    rows.sort(
        key=lambda row: (
            SEVERITY_ORDER.get(row["severity"], 3),
            row["scope"],
            -row["item_count"],
            row["kind"],
        )
    )
    return rows


def _render_omissions(lines: list[str], rows: list[dict[str, Any]]) -> None:
    titles = {
        "error": "objects left out (error)",
        "warning": "objects drawn by an approximated rule (warning)",
        "info": "objects skipped the way KiCad skips them (info)",
    }
    for severity, title in titles.items():
        selected = [row for row in rows if row["severity"] == severity]
        lines.append(f"  {title}: {sum(row['item_count'] for row in selected)} objects")
        for row in selected:
            rep = row["representative"] or {}
            where = (
                f"{row['page_count']} pages in {row['root_count']} roots"
                if row["scope"] == "page"
                else f"{row['root_count']} roots (compilation, not drawn)"
            )
            lines.append(
                f"    {row['kind']}: {row['item_count']} objects on {where}; e.g. "
                f"{rep.get('page')} {rep.get('object')}"
            )
            if row["kicad"]:
                lines.append(f"      KiCad: {row['kicad']}")


def parity(rust: dict[str, Any], python: dict[str, Any]) -> dict[str, Any]:
    """Pages both lanes drew, compared by status and plot record counts."""
    python_pages = {
        (root["id"], page["occurrence_address"]): page
        for root in python["roots"]
        for page in root.get("pages", [])
    }
    status_differences = []
    records: dict[str, dict[str, Any]] = defaultdict(
        lambda: {"pages": 0, "rust": 0, "python": 0, "examples": []}
    )
    compared = 0
    diagnostic_differences = []
    python_roots = {root["id"]: root for root in python["roots"]}
    for root in rust["roots"]:
        other_root = python_roots.get(root["id"], {})
        left_root = _diagnostic_keys(root.get("diagnostics", []))
        right_root = _diagnostic_keys(other_root.get("diagnostics", []))
        if left_root != right_root:
            diagnostic_differences.append(
                f"{root['id']}: rust-only {sorted(left_root - right_root)[:3]}, "
                f"python-only {sorted(right_root - left_root)[:3]}"
            )
        for page in root.get("pages", []):
            other = python_pages.get((root["id"], page["occurrence_address"]))
            if other is None:
                continue
            compared += 1
            left = _diagnostic_keys(page.get("diagnostics", []))
            right = _diagnostic_keys(other.get("diagnostics", []))
            if left != right:
                diagnostic_differences.append(
                    f"{root['id']}#{page['occurrence_index']}: rust-only {sorted(left - right)[:3]}, "
                    f"python-only {sorted(right - left)[:3]}"
                )
            if page["status"] != other["status"]:
                status_differences.append(
                    f"{root['id']}#{page['occurrence_index']}: rust {page['status']}, python {other['status']}"
                )
            if page["status"] == "stopped" or other["status"] == "stopped":
                continue
            for kind in sorted(set(page["records"]) | set(other["records"])):
                left = page["records"].get(kind, 0)
                right = other["records"].get(kind, 0)
                if left != right:
                    entry = records[kind]
                    entry["pages"] += 1
                    entry["rust"] += left
                    entry["python"] += right
                    if len(entry["examples"]) < 5:
                        entry["examples"].append(
                            f"{root['id']}#{page['occurrence_index']} {page['source_path']}: rust {left}, python {right}"
                        )
    return {
        "pages_compared": compared,
        "status_differences": status_differences,
        "diagnostic_differences": diagnostic_differences,
        "record_count_differences": dict(sorted(records.items())),
    }


def _diagnostic_keys(rows: list[dict[str, Any]]) -> set[tuple[str, str, str]]:
    """Diagnostics compared across lanes by code, object kind and UUID."""
    return {
        (row["code"], row["object_kind"], row.get("object_uuid") or "") for row in rows
    }


def summarize(out: Path, lanes: list[str], plan: dict[str, Any]) -> dict[str, Any]:
    keys = {root["id"]: root["content_key"] for root in plan["roots"]}
    summary: dict[str, Any] = {
        "corpus": plan["corpus"],
        "schematic_files": plan["schematic_files"],
        "unique_schematic_contents": plan.get("unique_schematic_contents"),
        "excluded_output_copies": plan["excluded_output_copies"],
        "roots": len(plan["roots"]),
        "unique_roots": len(set(keys.values())),
        "project_roots": sum(1 for root in plan["roots"] if root["kind"] == "project"),
        "uncovered": plan["uncovered"],
        "lanes": {},
    }
    reports = {}
    for lane in lanes:
        reports[lane] = json.loads(
            (out / f"{lane}_report.json").read_text(encoding="utf-8")
        )
        summary["lanes"][lane] = lane_summary(reports[lane], lane, keys)
    if {"rust", "python"} <= set(reports):
        summary["parity"] = parity(reports["rust"], reports["python"])
    return summary


def _render_signal(lines: list[str], title: str, rows: dict[str, Any]) -> None:
    if not rows:
        return
    lines.append(f"  {title} (record kind: pages, objects):")
    for kind, entry in rows.items():
        lines.append(
            f"    {kind}: {entry['pages']} pages, {entry['objects']} objects; e.g. {entry['examples'][0]}"
        )


def render_summary(summary: dict[str, Any]) -> str:
    lines = [
        f"corpus {summary['corpus']}: {summary['schematic_files']} schematic files "
        f"({summary['unique_schematic_contents']} distinct contents; "
        f"{summary['excluded_output_copies']} output copies excluded), "
        f"{summary['roots']} roots ({summary['unique_roots']} distinct, "
        f"{summary['project_roots']} with a project)",
    ]
    if summary["uncovered"]:
        lines.append(f"uncovered files: {len(summary['uncovered'])}")
    for lane, data in summary["lanes"].items():
        lines.append("")
        lines.append(
            f"[{lane}] {data['roots']} roots ({data['unique_roots']} distinct), "
            f"{data['root_stops']} root stops; {data['pages']} pages {data['status']}; "
            f"distinct pages {data['unique_pages']} {data['unique_status']}  "
            f"({data['wall_seconds']:.1f} s)"
        )
        for group in data["groups"]:
            lines.append(
                f"  {group['pages']:4d} pages ({group['unique_pages']:3d} distinct) "
                f"{len(group['roots']):3d} roots ({group['unique_roots']:3d} distinct)  "
                f"[{group['layer']}] {group['key']}"
            )
            for example in group["examples"][:2]:
                lines.append(
                    f"        e.g. {example['where']}: {example['message'][:200]}"
                )
                if example.get("source"):
                    lines.append(f"             at {example['source']}")
        if data.get("root_diagnostics"):
            lines.append(f"  compile diagnostics: {data['root_diagnostics']}")
        if data.get("page_diagnostics"):
            lines.append(f"  page diagnostics: {data['page_diagnostics']}")
        if data.get("omissions") is not None:
            _render_omissions(lines, data["omissions"])
        _render_signal(lines, "missing records", data["missing_records"])
        _render_signal(lines, "empty records", data["empty_records"])
    if "parity" in summary:
        data = summary["parity"]
        lines.append("")
        lines.append(
            f"[parity] {data['pages_compared']} pages compared; "
            f"{len(data['status_differences'])} status differences; "
            f"{len(data['diagnostic_differences'])} diagnostic differences"
        )
        for row in data["status_differences"][:5] + data["diagnostic_differences"][:8]:
            lines.append(f"  {row}")
        for kind, entry in data["record_count_differences"].items():
            lines.append(
                f"  {kind}: {entry['pages']} pages, rust {entry['rust']} vs python {entry['python']}; "
                f"e.g. {entry['examples'][0]}"
            )
    return "\n".join(lines) + "\n"


def _page_key(root_id: str, page: dict[str, Any]) -> str:
    return f"{root_id}#{page['occurrence_index']}"


def _fingerprint(lane_report: dict[str, Any]) -> dict[str, Any]:
    result = {}
    for root in lane_report["roots"]:
        result[root["id"]] = {
            "compile": (
                root.get("compile", {}).get("ok"),
                root.get("compile", {}).get("message"),
            ),
            "parse": (
                root.get("parse", {}).get("ok"),
                root.get("parse", {}).get("message"),
            ),
            "pages": {
                _page_key(root["id"], page): (
                    page["status"],
                    page.get("stage"),
                    (page.get("error") or {}).get("message"),
                    json.dumps(page.get("records"), sort_keys=True),
                    page.get("svg_bytes"),
                )
                for page in root.get("pages", [])
            },
        }
    return result


def compare(args: argparse.Namespace) -> int:
    base = Path(args.out)
    differences = 0
    for lane in ("rust", "python"):
        left_path = base / args.left / f"{lane}_report.json"
        right_path = base / args.right / f"{lane}_report.json"
        if not (left_path.is_file() and right_path.is_file()):
            continue
        left = _fingerprint(json.loads(left_path.read_text(encoding="utf-8")))
        right = _fingerprint(json.loads(right_path.read_text(encoding="utf-8")))
        lane_differences = 0
        for root_id in sorted(set(left) | set(right)):
            if left.get(root_id) != right.get(root_id):
                lane_differences += 1
                print(f"[{lane}] differs: {root_id}")
        left_time = json.loads(left_path.read_text(encoding="utf-8")).get(
            "wall_seconds"
        )
        right_time = json.loads(right_path.read_text(encoding="utf-8")).get(
            "wall_seconds"
        )
        print(
            f"[{lane}] {len(left)} roots, {lane_differences} differ; wall {left_time:.1f} s vs {right_time:.1f} s"
        )
        differences += lane_differences
    return 1 if differences else 0


def python_root_main(request: Path, output: Path) -> int:
    root = json.loads(request.read_text(encoding="utf-8"))
    sys.setrecursionlimit(max(sys.getrecursionlimit(), 10000))
    report = python_root(root)
    output.write_text(json.dumps(report), encoding="utf-8")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    run_parser = sub.add_parser("run", help="sweep the corpus")
    run_parser.add_argument(
        "--corpus", default=DEFAULT_CORPUS, required=DEFAULT_CORPUS is None
    )
    run_parser.add_argument("--out", default=str(DEFAULT_OUT))
    run_parser.add_argument("--label", default="latest")
    run_parser.add_argument("--rust-bin", default=str(DEFAULT_RUST_BIN))
    run_parser.add_argument("--lanes", default="rust,python")
    run_parser.add_argument(
        "--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2)
    )
    run_parser.add_argument("--rust-timeout", type=float, default=600.0)
    run_parser.add_argument("--python-timeout", type=float, default=1800.0)
    run_parser.add_argument("--only", default=None, help="substring filter on root ids")
    run_parser.add_argument(
        "--distinct-only",
        action="store_true",
        help="run one root per distinct content key",
    )
    load_parser = sub.add_parser("load", help="parse-only load of every KiCad file")
    load_parser.add_argument("--corpus", required=True)
    load_parser.add_argument("--out", default=str(DEFAULT_OUT))
    load_parser.add_argument("--label", default="load")
    load_parser.add_argument("--rust-bin", default=str(DEFAULT_RUST_BIN))
    load_parser.add_argument("--lanes", default="rust,python")
    load_parser.add_argument(
        "--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2)
    )
    load_parser.add_argument("--rust-timeout", type=float, default=120.0)
    load_parser.add_argument("--python-timeout", type=float, default=300.0)
    load_parser.add_argument("--exclude-outputs", action="store_true")
    stage_parser = sub.add_parser(
        "stage", help="write each archive's KiCad files to a directory outside the repo"
    )
    stage_parser.add_argument("--corpus", required=True)
    stage_parser.add_argument("--stage", required=True)
    stage_parser.add_argument("--exclude-outputs", action="store_true")
    sub.add_parser("python-load", help=argparse.SUPPRESS)
    compare_parser = sub.add_parser("compare", help="compare two labelled runs")
    compare_parser.add_argument("left")
    compare_parser.add_argument("right")
    compare_parser.add_argument("--out", default=str(DEFAULT_OUT))
    summary_parser = sub.add_parser("summary", help="re-summarize a labelled run")
    summary_parser.add_argument("label")
    summary_parser.add_argument("--out", default=str(DEFAULT_OUT))
    child = sub.add_parser("python-root", help=argparse.SUPPRESS)
    child.add_argument("request")
    child.add_argument("output")
    args = parser.parse_args(argv)
    if args.command == "run":
        return run(args)
    if args.command == "compare":
        return compare(args)
    if args.command == "load":
        return load(args)
    if args.command == "stage":
        return stage(args)
    if args.command == "python-load":
        return python_load_main()
    if args.command == "summary":
        out = Path(args.out) / args.label
        plan = json.loads((out / "roots.json").read_text(encoding="utf-8"))
        lanes = [
            lane
            for lane in ("rust", "python")
            if (out / f"{lane}_report.json").is_file()
        ]
        summary = summarize(out, lanes, plan)
        (out / "summary.json").write_text(
            json.dumps(summary, indent=2), encoding="utf-8"
        )
        (out / "summary.txt").write_text(render_summary(summary), encoding="utf-8")
        print(render_summary(summary))
        return 0
    return python_root_main(Path(args.request), Path(args.output))


if __name__ == "__main__":
    raise SystemExit(main())
