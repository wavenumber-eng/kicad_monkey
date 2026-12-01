"""Auto-generated Python API Reference extractor for kicad-monkey."""

from __future__ import annotations

import enum
import html
import importlib
import inspect
import sys
from dataclasses import dataclass
from pathlib import Path

from ._markdown import TocEntry
from ._syntax import highlight_code

try:
    import annotationlib as _annotationlib
except ImportError:
    _annotationlib = None  # type: ignore[assignment]


@dataclass(frozen=True)
class ApiMember:
    name: str
    kind: str
    signature: str
    summary: str


@dataclass(frozen=True)
class ApiSymbol:
    name: str
    import_path: str
    kind: str
    signature: str
    doc: str
    members: tuple[ApiMember, ...]


@dataclass(frozen=True)
class ApiGroup:
    slug: str
    title: str
    description: str
    symbols: tuple[ApiSymbol, ...]


_GROUP_DEFS: tuple[tuple[str, str, str], ...] = (
    (
        "fab",
        "Fabrication, FabView & Virtual Layers",
        "Analytic KiCadFabView, all 17 virtual fab layers, Gerber X2/X1, NC Drill, IPC-2581B, Micro-STEP, and vdoc baking.",
    ),
    (
        "pcb",
        "PCB & Footprints",
        "KiCadPcb, KiCadFootprint, pads, tracks, vias, zones, layer flash resolution, and board projection.",
    ),
    (
        "schematic",
        "Schematics & Symbols",
        "KiCadSchematic, KiCadSymbolLib, symbol graphics, pins, properties, and hierarchical sheets.",
    ),
    (
        "project",
        "Projects & Design",
        "KiCadProject, KiCadDesign, variants, sidecar metadata, and multi-sheet compilation.",
    ),
    (
        "rendering",
        "Plotter IR & SVG Rendering",
        "KiCad Plotter IR documents, records, operations, and oracle-matched SVG rendering.",
    ),
    (
        "foundation",
        "S-Expression & Foundation",
        "S-expression parser/writer, span iterators, object collections, and utility helpers.",
    ),
)


def _first_line(doc: str | None) -> str:
    if not doc:
        return ""
    for line in inspect.cleandoc(doc).splitlines():
        stripped = line.strip()
        if stripped:
            return stripped
    return ""


def _safe_signature(obj: object) -> str:
    try:
        if _annotationlib is not None:
            return str(
                inspect.signature(
                    obj,  # type: ignore[arg-type]
                    annotation_format=_annotationlib.Format.STRING,
                )
            )
        return str(inspect.signature(obj))  # type: ignore[arg-type]
    except (TypeError, ValueError, NameError, AttributeError):
        return ""


def _symbol_kind(obj: object) -> str:
    if inspect.isclass(obj):
        return "enum" if issubclass(obj, enum.Enum) else "class"
    if inspect.isroutine(obj) or callable(obj):
        return "function"
    return "constant"


def _member_from_attr(name: str, raw: object) -> ApiMember | None:
    if isinstance(raw, property):
        ret = ""
        if raw.fget is not None:
            sig = _safe_signature(raw.fget)
            if "->" in sig:
                ret = " -> " + sig.split("->", 1)[1].strip()
        return ApiMember(name, "property", ret, _first_line(raw.__doc__))
    if isinstance(raw, (staticmethod, classmethod)):
        fn = raw.__func__
        kind = "staticmethod" if isinstance(raw, staticmethod) else "classmethod"
        return ApiMember(name, kind, _safe_signature(fn), _first_line(fn.__doc__))
    if inspect.isfunction(raw):
        return ApiMember(name, "method", _safe_signature(raw), _first_line(raw.__doc__))
    return None


def _extract_class_members(cls: type) -> tuple[ApiMember, ...]:
    if issubclass(cls, enum.Enum):
        return tuple(
            ApiMember(item.name, "member", f"= {item.value!r}", "")
            for item in list(cls)[:120]
        )
    if getattr(cls, "__total__", None) is not None and hasattr(cls, "__annotations__"):
        anns = getattr(cls, "__annotations__", {})
        return tuple(
            ApiMember(name, "option", f": {ann}", "")
            for name, ann in list(anns.items())[:120]
            if isinstance(name, str) and not name.startswith("_")
        )
    members: list[ApiMember] = []
    for name in sorted(cls.__dict__.keys()):
        if name.startswith("_"):
            continue
        member = _member_from_attr(name, cls.__dict__[name])
        if member is not None:
            members.append(member)
    return tuple(members[:200])


def _build_symbol(name: str, obj: object, import_path: str) -> ApiSymbol:
    kind = _symbol_kind(obj)
    if kind in {"class", "enum"}:
        sig = f"class {name}{_safe_signature(obj)}" if kind == "class" else f"enum {name}"
        members = _extract_class_members(obj)  # type: ignore[arg-type]
    elif kind == "function":
        sig = f"def {name}{_safe_signature(obj)}"
        members = ()
    else:
        sig = f"{name} = {repr(obj)[:120]}"
        members = ()
    raw_doc = inspect.getdoc(obj) or ""
    return ApiSymbol(
        name=name,
        import_path=import_path,
        kind=kind,
        signature=sig,
        doc=raw_doc,
        members=members,
    )


def collect_api_groups(repo_root: Path) -> tuple[ApiGroup, ...]:
    """Import ``kicad_monkey`` and ``kicad_monkey.fab`` to collect public API groups."""
    for cand in (repo_root / "src" / "py", repo_root.parent / "src" / "py"):
        if cand.is_dir() and str(cand) not in sys.path:
            sys.path.insert(0, str(cand))

    km = importlib.import_module("kicad_monkey")
    contract = importlib.import_module("kicad_monkey.kicad_api_contract")
    fab_mod = importlib.import_module("kicad_monkey.fab")

    buckets: dict[str, list[ApiSymbol]] = {slug: [] for slug, _, _ in _GROUP_DEFS}
    stratum_to_slug = {
        "foundation": "foundation",
        "utilities": "foundation",
        "schematic": "schematic",
        "pcb": "pcb",
        "project": "project",
        "rendering": "rendering",
    }

    # 1. Promoted root exports from kicad_api_contract
    seen_root: set[str] = set()
    for export in contract.PUBLIC_API_EXPORTS:
        name = export.name
        if name.startswith("_") or name in seen_root:
            continue
        if not hasattr(km, name):
            continue
        seen_root.add(name)
        slug = stratum_to_slug.get(str(export.stratum), "foundation")
        buckets[slug].append(_build_symbol(name, getattr(km, name), f"from kicad_monkey import {name}"))

    # 2. Analytic FabView, virtual layers, writers, and baking from kicad_monkey.fab
    for name in sorted(getattr(fab_mod, "__all__", ())):
        if name.startswith("_") or not hasattr(fab_mod, name):
            continue
        buckets["fab"].append(
            _build_symbol(name, getattr(fab_mod, name), f"from kicad_monkey.fab import {name}")
        )

    groups: list[ApiGroup] = []
    for slug, title, desc in _GROUP_DEFS:
        syms = sorted(buckets[slug], key=lambda s: (s.kind != "class", s.name.lower()))
        if syms:
            groups.append(ApiGroup(slug=slug, title=title, description=desc, symbols=tuple(syms)))
    return tuple(groups)


def render_api_group_page(group: ApiGroup) -> tuple[str, tuple[TocEntry, ...]]:
    """Render one API group page and return ``(body_html, toc_entries)``."""
    parts: list[str] = [
        f"<p class=\"mk-lead\">{html.escape(group.description)}</p>",
        f"<p><strong>{len(group.symbols)}</strong> public symbols.</p>",
    ]
    toc: list[TocEntry] = []

    for sym in group.symbols:
        anchor = f"sym-{sym.name.lower()}"
        toc.append(TocEntry(level=2, title=sym.name, slug=anchor))
        parts.append(f'<section class="mk-api-card" id="{html.escape(anchor, quote=True)}">')
        parts.append(
            f'<div class="mk-api-card-head">'
            f'<h2><code>{html.escape(sym.name)}</code></h2>'
            f'<span class="mk-badge">{html.escape(sym.kind)}</span>'
            f"</div>"
        )
        parts.append(
            f'<pre class="mk-code"><code>{highlight_code(sym.import_path, "python")}\n'
            f'{highlight_code(sym.signature, "python")}</code></pre>'
        )
        if sym.doc:
            doc_html = "<br>".join(html.escape(line) for line in sym.doc.splitlines()[:14])
            parts.append(f'<p class="mk-api-doc">{doc_html}</p>')
        if sym.members:
            parts.append(
                '<details class="mk-api-members"><summary>'
                f"Members ({len(sym.members)})</summary><table>"
                "<thead><tr><th>Member</th><th>Kind</th><th>Signature</th><th>Summary</th></tr></thead><tbody>"
            )
            for m in sym.members:
                parts.append(
                    f"<tr><td><code>{html.escape(m.name)}</code></td>"
                    f"<td>{html.escape(m.kind)}</td>"
                    f"<td><code>{html.escape(m.signature)}</code></td>"
                    f"<td>{html.escape(m.summary)}</td></tr>"
                )
            parts.append("</tbody></table></details>")
        parts.append("</section>")

    return "\n".join(parts), tuple(toc)
