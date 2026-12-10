"""Build the Blue-Phosphor static HTML documentation site for kicad-monkey & kicad-cruncher.

Run from the workspace root or ``cad/kicad_monkey``:

    uv run --package kicad-cruncher python cad/kicad_monkey/public_release/tools/build_docs.py
    uv run --package kicad-cruncher python cad/kicad_monkey/public_release/tools/build_docs.py --rustdoc-dir cad/kicad_monkey/target/doc
    uv run --package kicad-cruncher python cad/kicad_monkey/public_release/tools/build_docs.py --serve
    uv run --package kicad-cruncher python cad/kicad_monkey/public_release/tools/build_docs.py --check
"""

from __future__ import annotations

import argparse
import functools
import html
import http.server
import json
import posixpath
import re
import shutil
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from pathlib import Path

from _docs_site._api_ref import ApiGroup, collect_api_groups, render_api_group_page
from _docs_site._markdown import CodeLinkResolver, TocEntry, render_markdown
from _docs_site._syntax import render_code_block
from _docs_site._templates import (
    HERO_MONKEY_SVG,
    MONKEY_ASCII_ART,
    SITE_JS,
    NavGroup,
    NavLink,
    NavSection,
    render_page,
)
from generate_docs import ReleaseNoteEntry, load_release_notes

REPO_ROOT = Path(__file__).resolve().parents[1]
DOCS_ROOT = REPO_ROOT / "docs"
ASSETS_ROOT = REPO_ROOT / "assets"
EXAMPLES_ROOT = REPO_ROOT / "examples"
RELEASE_CODENAME = ""
RELEASE_CHANNEL = "prerelease"
VALID_RELEASE_CHANNELS = ("prerelease", "stable")
VALID_CLI_CHANNELS = ("auto", "prerelease", "stable")

_VERSION_RE = re.compile(r'^__version__\s*=\s*"([^"]+)"', re.MULTILINE)
_HREF_RE = re.compile(r'href="([^"]+)"')
_CODE_CALL_RE = re.compile(
    r"^([A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)?)\([^()]*\)$"
)
_SVG_HEX_COLOR_RE = re.compile(r"#([0-9a-fA-F]{6})\b")

# Flagship visual & engineering examples surfaced at the top of the Examples Gallery.
_FEATURED_EXAMPLES: tuple[tuple[str, str], ...] = (
    ("fab_virtual_layers", "34-Part / 24-STEP Virtual Fab Layers + HLR + vdoc"),
    ("pcb_netclass_impedance_svg", "Controlled-Impedance & Diff-Pair Highlighting SVGs"),
    ("fab_release_package", "Variant-Aware Gerber X2/X1 + Drill + IPC-2581 + PnP/BOM"),
    ("thunderscope_impedance_solver", "ThunderScope 2D Quasi-TEM Impedance & FDTD"),
    ("footprint_library_vdoc", "3D HLR & Polarity vdoc Baking into .pretty Libraries"),
    ("pcb_3d_model_embedding", "KiCad 10 Embedded 3D STEP Extraction & Packing"),
    ("design_hierarchy_netlist_and_variants", "Multi-Sheet Bus-Alias Netlist, Compiled Graph & Variants"),
    ("hello_pcb", "Hello World: Programmatic KiCad 10 PCB + SVG"),
)

_RUST_CRATE_CARDS: tuple[tuple[str, str, str], ...] = (
    ("kicad_monkey_core", "kicad-monkey-core", "Zero-unsafe S-expression parser, span-indexed PCB/footprint/schematic/symbol/project views, schematic compiler, and byte-range patching."),
    ("kicad_monkey_fab", "kicad-monkey-fab", "Whole-nanometre FabViewData, all 17 virtual fab layers, Gerber X2/X1, Excellon NC drill, IPC-2581B, Micro-STEP, and board/footprint vdoc baking."),
    ("kicad_monkey_svg", "kicad-monkey-svg", "Direct typed Rust SVG projection & rendering for boards, footprints, symbols, and schematics with zero JSON/Python round-trips."),
    ("kicad_monkey_contracts", "kicad-monkey-contracts", "Generated strict serde wire contracts for all 30 TypeSpec schemas plus cross-field validators (zero schemars runtime dependency)."),
    ("cad_text_realization", "cad-text-realization", "Shared Hershey/Newstroke vector stroke text engine and OpenType/TrueType outline realization."),
    ("kicad_monkey_codegen", "kicad-monkey-codegen", "Draft 2020-12 JSON Schema -> Rust projection generator built on typify, schemars, syn, and rustfmt."),
)

_DARK_DEFAULT_AREAS: frozenset[str] = frozenset({"pcb", "footprint", "fab", "virtual-layers"})


@dataclass(frozen=True)
class ExampleRecord:
    example_id: str
    title: str
    summary: str
    areas: tuple[str, ...]
    tags: tuple[str, ...]
    doc: str
    entrypoint: str
    outputs: tuple[str, ...]
    preview_svgs: tuple[Path, ...]


@dataclass(frozen=True)
class SearchRecord:
    title: str
    section: str
    href: str
    keywords: str


def _read_version(repo_root: Path) -> str:
    for cand in (
        repo_root / "src" / "py" / "kicad_monkey" / "_version.py",
        repo_root.parent / "src" / "py" / "kicad_monkey" / "_version.py",
    ):
        if cand.is_file():
            m = _VERSION_RE.search(cand.read_text(encoding="utf-8"))
            if m is not None:
                return m.group(1)
    return "dev"


def resolve_release_channel(
    channel: str,
    *,
    version: str,
    releases: list[ReleaseNoteEntry],
    default_channel: str = RELEASE_CHANNEL,
) -> str:
    """Resolve CLI/build channel ('auto' | 'prerelease' | 'stable') to 'prerelease' or 'stable'."""
    if channel not in VALID_CLI_CHANNELS:
        raise ValueError(f"Unsupported channel: {channel!r}")
    if default_channel not in VALID_RELEASE_CHANNELS:
        raise ValueError(f"Unsupported default RELEASE_CHANNEL: {default_channel!r}")
    if channel in VALID_RELEASE_CHANNELS:
        return channel
    if default_channel == "prerelease":
        return "prerelease"
    known_versions = {entry.version for entry in releases}
    if version not in known_versions:
        return "prerelease"
    return "stable"


def _collect_example_preview_svgs(
    repo_root: Path, ex_id: str, declared_outputs: tuple[str, ...]
) -> tuple[Path, ...]:
    """Return up to 10 base preview SVGs (excluding *_dark.svg pairs).

    Prefers committed previews under ``assets/images/examples/<id>/``, falling
    back to declared outputs and ``examples/<id>/output/``.
    """
    committed_dir = repo_root / "assets" / "images" / "examples" / ex_id
    if committed_dir.is_dir():
        svgs = tuple(
            p
            for p in sorted(committed_dir.rglob("*.svg"))
            if not p.stem.endswith("_dark")
        )[:10]
        if svgs:
            return svgs

    found: list[Path] = []
    seen: set[Path] = set()
    for raw in declared_outputs:
        if raw.lower().endswith(".svg"):
            cand = (repo_root / "examples" / raw).resolve()
            if cand.is_file() and not cand.stem.endswith("_dark") and cand not in seen:
                seen.add(cand)
                found.append(cand)
    out_dir = repo_root / "examples" / ex_id / "output"
    if out_dir.is_dir():
        for cand in sorted(out_dir.rglob("*.svg")):
            rc = cand.resolve()
            if not rc.stem.endswith("_dark") and rc not in seen:
                seen.add(rc)
                found.append(rc)
    return tuple(found[:10])


def _load_examples(repo_root: Path) -> list[ExampleRecord]:
    manifest = repo_root / "examples" / "manifest.toml"
    if not manifest.is_file():
        return []
    raw = tomllib.loads(manifest.read_text(encoding="utf-8"))
    out: list[ExampleRecord] = []
    for entry in raw.get("examples", []):
        if not isinstance(entry, dict):
            continue
        ex_id = str(entry.get("id", "")).strip()
        if not ex_id:
            continue
        outputs = tuple(str(x) for x in entry.get("outputs", []) if isinstance(x, str))
        svgs = _collect_example_preview_svgs(repo_root, ex_id, outputs)
        out.append(
            ExampleRecord(
                example_id=ex_id,
                title=str(entry.get("title", ex_id)).strip(),
                summary=str(entry.get("summary", "")).strip(),
                areas=tuple(str(x) for x in entry.get("areas", []) if isinstance(x, str)),
                tags=tuple(str(x) for x in entry.get("tags", []) if isinstance(x, str)),
                doc=str(entry.get("doc", "")).strip(),
                entrypoint=str(entry.get("entrypoint", "")).strip(),
                outputs=outputs,
                preview_svgs=svgs,
            )
        )
    return out


def _svg_ink_mode(svg_path: Path) -> str:
    """Classify an SVG as monochrome ('mono') vs full color ('color')."""
    try:
        head = svg_path.read_text(encoding="utf-8", errors="ignore")[:32768]
    except OSError:
        return "color"
    colors: set[str] = set()
    for hex_str in _SVG_HEX_COLOR_RE.findall(head):
        r = int(hex_str[0:2], 16)
        g = int(hex_str[2:4], 16)
        b = int(hex_str[4:6], 16)
        # Allow cool/warm slate grays (e.g. Tailwind #111827, max-min=22) as monochrome.
        if max(r, g, b) - min(r, g, b) > 32:
            return "color"
        colors.add(hex_str.lower())
    return "mono" if colors else "color"


def _build_route_map(
    repo_root: Path,
    examples: list[ExampleRecord],
    releases: list[ReleaseNoteEntry],
) -> dict[str, str]:
    routes: dict[str, str] = {
        "README.md": "index.html",
        "RELEASE_NOTES.md": "releases/index.html",
        "docs/index.md": "guides/index.html",
        "docs/install.md": "guides/install.html",
        "docs/rust_api.md": "rust/index.html",
        "docs/cli/index.md": "cli/index.html",
        "docs/format_contracts/index.md": "contracts/index.html",
        "docs/releases/index.md": "releases/index.html",
        "docs/examples/index.md": "examples/index.html",
    }
    docs_dir = repo_root / "docs"
    for p in sorted(docs_dir.glob("*.md")):
        rel = f"docs/{p.name}"
        if rel not in routes:
            routes[rel] = f"guides/{p.stem}.html"
    cli_dir = docs_dir / "cli"
    if cli_dir.is_dir():
        for p in sorted(cli_dir.glob("*.md")):
            routes[f"docs/cli/{p.name}"] = f"cli/{p.stem}.html"
        cmds_dir = cli_dir / "commands"
        if cmds_dir.is_dir():
            for p in sorted(cmds_dir.glob("*.md")):
                routes[f"docs/cli/commands/{p.name}"] = f"cli/commands/{p.stem}.html"
    rust_dir = docs_dir / "rust"
    if rust_dir.is_dir():
        for p in sorted(rust_dir.glob("*.md")):
            routes[f"docs/rust/{p.name}"] = f"rust/{p.stem}.html"
    fc_dir = docs_dir / "format_contracts"
    if fc_dir.is_dir():
        for p in sorted(fc_dir.glob("*.md")):
            rel = f"docs/format_contracts/{p.name}"
            if rel not in routes:
                routes[rel] = f"contracts/{p.stem}.html"
    for rel_entry in releases:
        routes[f"docs/releases/{rel_entry.filename}"] = f"releases/{Path(rel_entry.filename).stem}.html"
    for ex in examples:
        if ex.doc:
            routes[f"examples/{ex.doc}"] = f"examples/{ex.example_id}.html"
    return routes


def _copy_contract_files(repo_root: Path, out_dir: Path) -> dict[str, str]:
    """Copy raw TypeSpec (.tsp) and JSON Schema (.json) files into ``site/contracts/files/``."""
    dest_root = out_dir / "contracts" / "files"
    copied_targets: dict[str, str] = {}

    def _find_dir(rel: str) -> Path | None:
        for base in (repo_root, repo_root.parent):
            cand = base / rel
            if cand.is_dir():
                return cand
        return None

    # 1. Core TypeSpec sources
    tsp_core = _find_dir("src/tsp/kicad_monkey")
    if tsp_core is not None:
        out_sub = dest_root / "tsp" / "kicad_monkey"
        out_sub.mkdir(parents=True, exist_ok=True)
        for f in sorted(tsp_core.glob("*.tsp")):
            shutil.copy2(f, out_sub / f.name)
            copied_targets[f.name] = f"contracts/files/tsp/kicad_monkey/{f.name}"

    # 2. Cruncher TypeSpec source
    tsp_cruncher = _find_dir("packages/kicad_cruncher/src/tsp/kicad_cruncher")
    if tsp_cruncher is not None:
        out_sub = dest_root / "tsp" / "kicad_cruncher"
        out_sub.mkdir(parents=True, exist_ok=True)
        for f in sorted(tsp_cruncher.glob("*.tsp")):
            shutil.copy2(f, out_sub / f.name)
            copied_targets[f"packages/kicad_cruncher/src/tsp/kicad_cruncher/{f.name}"] = (
                f"contracts/files/tsp/kicad_cruncher/{f.name}"
            )

    # 3. Core compiled JSON Schemas (30 TypeSpec-generated schemas)
    gen_schemas = _find_dir("contracts/generated/schema")
    if gen_schemas is not None:
        out_sub = dest_root / "schema"
        out_sub.mkdir(parents=True, exist_ok=True)
        for f in sorted(gen_schemas.glob("*.json")):
            shutil.copy2(f, out_sub / f.name)
            copied_targets[f.name] = f"contracts/files/schema/{f.name}"

    # 4. Handwritten core schemas
    core_docs_contracts = _find_dir("docs/contracts")
    if core_docs_contracts is not None:
        out_sub = dest_root / "core"
        out_sub.mkdir(parents=True, exist_ok=True)
        for f in sorted(core_docs_contracts.glob("*.schema.json")):
            shutil.copy2(f, out_sub / f.name)
            copied_targets[f.name] = f"contracts/files/core/{f.name}"

    # 5. Cruncher schemas
    cruncher_contracts = _find_dir("packages/kicad_cruncher/docs/contracts")
    if cruncher_contracts is not None:
        out_sub = dest_root / "cruncher"
        out_sub.mkdir(parents=True, exist_ok=True)
        for f in sorted(cruncher_contracts.glob("*.schema.json")):
            shutil.copy2(f, out_sub / f.name)
            copied_targets[f.name] = f"contracts/files/cruncher/{f.name}"

    return copied_targets


def _make_link_rewriter(source_rel: str, dest_rel: str, routes: dict[str, str]):
    source_dir = posixpath.dirname(source_rel)
    dest_dir = posixpath.dirname(dest_rel)

    def _rewrite(href: str) -> str:
        if not href or href.startswith(("http://", "https://", "mailto:", "#")):
            return href
        target, _, frag = href.partition("#")
        joined = posixpath.normpath(posixpath.join(source_dir, target))
        mapped = routes.get(joined)
        if mapped is None and joined.startswith("assets/"):
            mapped = joined
        if mapped is None:
            if target.lower().endswith(".md"):
                return ""
            return href
        rel = posixpath.relpath(mapped, dest_dir or ".")
        return f"{rel}#{frag}" if frag else rel

    return _rewrite


def _build_symbol_targets(
    api_groups: tuple[ApiGroup, ...],
    contract_files: dict[str, str] | None = None,
) -> dict[str, str]:
    targets: dict[str, str] = {}
    for g in api_groups:
        for sym in g.symbols:
            dest = f"api/{g.slug}.html#sym-{sym.name.lower()}"
            targets[sym.name] = dest
            for m in sym.members:
                targets[f"{sym.name}.{m.name}"] = dest
    if contract_files:
        for fname, rel_dest in contract_files.items():
            targets.setdefault(fname, rel_dest)
    return targets


def _make_code_link_resolver(
    dest_rel: str, symbol_targets: dict[str, str]
) -> CodeLinkResolver:
    dest_dir = posixpath.dirname(dest_rel)

    def _resolve(raw_code: str) -> str | None:
        tok = raw_code.strip()
        target = symbol_targets.get(tok)
        if target is None:
            m = _CODE_CALL_RE.match(tok)
            if m is not None:
                target = symbol_targets.get(m.group(1))
        if target is None:
            return None
        page, _, frag = target.partition("#")
        if page == dest_rel:
            return f"#{frag}" if frag else None
        rel = posixpath.relpath(page, dest_dir or ".")
        return f"{rel}#{frag}" if frag else rel

    return _resolve


def _build_sidebar(
    repo_root: Path,
    api_groups: tuple[ApiGroup, ...],
    releases: list[ReleaseNoteEntry],
    *,
    has_rustdoc: bool = False,
) -> tuple[NavSection, ...]:
    docs_dir = repo_root / "docs"

    getting_started = [NavLink("Overview", "guides/index.html")]
    for fname, label in (
        ("install.md", "Installation"),
        ("plugin.md", "KiCad Plugin & Panel"),
        ("fonts.md", "KiCad Stroke & Fonts"),
        ("known_limitations.md", "Known Limitations"),
    ):
        if (docs_dir / fname).is_file():
            getting_started.append(NavLink(label, f"guides/{Path(fname).stem}.html"))

    pcb_links = [
        NavLink(label, f"guides/{Path(fname).stem}.html")
        for fname, label in (
            ("pcb.md", "KiCadPcb & Board Model"),
            ("fab.md", "Fab & KiCadFabView"),
            ("virtual_layers.md", "Virtual Fab Layers (17)"),
        )
        if (docs_dir / fname).is_file()
    ]
    sch_links = [
        NavLink(label, f"guides/{Path(fname).stem}.html")
        for fname, label in (
            ("schematic.md", "Schematics & Hierarchy"),
            ("plotter_ir.md", "Plotter IR"),
        )
        if (docs_dir / fname).is_file()
    ]
    proj_links = [
        NavLink(label, f"guides/{Path(fname).stem}.html")
        for fname, label in (("project.md", "Projects, Variants & Design"),)
        if (docs_dir / fname).is_file()
    ]

    domain_groups = tuple(
        g
        for g in (
            NavGroup("PCB & Fab Domain", tuple(pcb_links)) if pcb_links else None,
            NavGroup("Schematic Domain", tuple(sch_links)) if sch_links else None,
            NavGroup("Projects & Design", tuple(proj_links)) if proj_links else None,
        )
        if g is not None
    )

    cli_links = [
        NavLink(label, f"cli/{Path(fname).stem}.html")
        for fname, label in (
            ("index.md", "CLI Quick Start (kcr)"),
            ("fab.md", "Fabrication, vdoc & STEP"),
            ("rendering.md", "PCB SVG, Toon & Review"),
            ("k3.md", "Native Rust CLI (k3) Parity"),
            ("commands.md", "Full Command Reference"),
        )
        if (docs_dir / "cli" / fname).is_file()
    ]
    cmds_dir = docs_dir / "cli" / "commands"
    cli_cmd_links = (
        tuple(
            NavLink(f"kcr {p.stem}", f"cli/commands/{p.stem}.html")
            for p in sorted(cmds_dir.glob("*.md"))
        )
        if cmds_dir.is_dir()
        else ()
    )
    cli_groups = (
        (NavGroup(f"All Commands ({len(cli_cmd_links)})", cli_cmd_links, default_open=False),)
        if cli_cmd_links
        else ()
    )

    api_links = [NavLink("All Python API Groups", "api/index.html")]
    api_links.extend(NavLink(g.title, f"api/{g.slug}.html") for g in api_groups)

    rust_dir = docs_dir / "rust"
    if rust_dir.is_dir():
        rust_order = (
            ("index.md", "Rust Workspace Overview"),
            ("crates.md", "Crate Reference"),
            ("fab.md", "FabView & Virtual Layers"),
            ("cookbook.md", "Rust Cookbook"),
        )
        rust_links = [
            NavLink(label, f"rust/{Path(fname).stem}.html")
            for fname, label in rust_order
            if (rust_dir / fname).is_file()
        ]
        seen_rust = {fname for fname, _ in rust_order}
        for p in sorted(rust_dir.glob("*.md")):
            if p.name not in seen_rust:
                rust_links.append(NavLink(p.stem.replace("_", " ").title(), f"rust/{p.stem}.html"))
    else:
        rust_links = [NavLink("Rust Workspace", "rust/index.html")]
    if has_rustdoc:
        rust_links.append(NavLink("Crate API (rustdoc)", "rust/api/index.html"))

    fc_order = (
        ("index.md", "Why TypeSpec & Architecture"),
        ("codegen.md", "Multi-Language Codegen"),
        ("schemas.md", "Contract & Schema Catalog"),
        ("fab_and_svg.md", "Fab & Enriched SVG Formats"),
    )
    fc_dir = docs_dir / "format_contracts"
    contract_links: list[NavLink] = []
    if fc_dir.is_dir():
        seen_fc: set[str] = set()
        for fname, label in fc_order:
            if (fc_dir / fname).is_file():
                contract_links.append(NavLink(label, f"contracts/{Path(fname).stem}.html"))
                seen_fc.add(fname)
        for p in sorted(fc_dir.glob("*.md")):
            if p.name not in seen_fc:
                contract_links.append(
                    NavLink(p.stem.replace("_", " ").title(), f"contracts/{p.stem}.html")
                )
    if not contract_links:
        contract_links = [NavLink("Contracts & TypeSpec", "contracts/index.html")]

    release_links = [NavLink("All Releases", "releases/index.html")]
    release_links.extend(
        NavLink(entry.version, f"releases/{Path(entry.filename).stem}.html")
        for entry in releases[:8]
    )

    return (
        NavSection("Getting Started", tuple(getting_started)),
        NavSection("Domains", (), domain_groups),
        NavSection("CLI (kicad-cruncher)", tuple(cli_links), cli_groups),
        NavSection("Examples & Fonts", (
            NavLink("Examples Gallery", "examples/index.html"),
            NavLink("KiCad Stroke Webfont", "fonts/index.html"),
        )),
        NavSection("Python API", tuple(api_links)),
        NavSection("Rust", tuple(rust_links)),
        NavSection("Contracts & TypeSpec", tuple(contract_links)),
        NavSection("Releases", tuple(release_links)),
    )


def _render_home_page(
    version: str,
    examples: list[ExampleRecord],
    api_groups: tuple[ApiGroup, ...],
    releases: list[ReleaseNoteEntry],
) -> str:
    total_symbols = sum(len(g.symbols) for g in api_groups)
    latest_rel_href = (
        f"releases/{Path(releases[0].filename).stem}.html"
        if releases
        else "releases/index.html"
    )
    latest_ver = releases[0].version if releases else version
    hero = (
        '<header class="monkey-mark">'
        f'<pre class="monkey-art" role="img" aria-label="kicad monkey logo">{html.escape(MONKEY_ASCII_ART)}</pre>'
        f"{HERO_MONKEY_SVG}"
        '<div class="monkey-caption">'
        '<h1 class="monkey-title">kicad monkey</h1>'
        '<p class="monkey-tagline">Python &amp; Rust toolkit for reading, writing, compiling, and rendering KiCad files</p>'
        "</div>"
        "</header>"
    )

    quick_install = render_code_block(
        "# Python library (core API + FabView)\n"
        "pip install kicad-monkey\n"
        "uv add kicad-monkey\n\n"
        "# Companion CLI (kcr / kicad-cruncher)\n"
        "uv tool install kicad-cruncher",
        "powershell",
        label="Install (Python 3.11 - 3.14)",
    )
    quick_py = render_code_block(
        "from kicad_monkey import KiCadPcb\n\n"
        'pcb = KiCadPcb.from_file("board.kicad_pcb")\n'
        "fab = pcb.fab()\n"
        'fab.to_gerbers().write("out/gerber")\n'
        'fab.to_nc_drill().write("out/gerber")\n'
        'fab.to_ipc2581().write("out/ipc2581")\n'
        'fab.to_micro_step("out/board_micro.step")\n',
        "python",
        label="Python Quick Start",
    )

    pillars = (
        '<h2 id="documentation-architecture">Documentation Architecture</h2>'
        '<div class="mk-card-grid">'
        '<a class="mk-card" href="guides/index.html">'
        '<span class="mk-badge" data-kind="new">Guides</span>'
        "<h3>Domain Guides</h3>"
        "<p>Architecture guides for PCB, analytic <code>KiCadFabView</code>, 17 virtual fab layers, Schematics, Plotter IR, and Projects.</p>"
        "</a>"
        '<a class="mk-card" href="cli/index.html">'
        '<span class="mk-badge" data-kind="new">CLI · kcr</span>'
        "<h3>KiCad Cruncher CLI</h3>"
        "<p>One page per command with complete JSONC config, precedence, and conflict guides for <code>kcr</code> and native Rust <code>k3</code>.</p>"
        "</a>"
        '<a class="mk-card" href="examples/index.html">'
        f'<span class="mk-badge" data-kind="info">{len(examples)} Samples</span>'
        "<h3>Examples</h3>"
        "<p>Filterable gallery from 40-line Hello World scripts to controlled-impedance highlighting, Micro-STEP, and virtual fab layers.</p>"
        "</a>"
        '<a class="mk-card" href="api/index.html">'
        f'<span class="mk-badge" data-kind="fixed">{total_symbols} Symbols</span>'
        "<h3>Python API Reference</h3>"
        "<p>Auto-generated signatures, docstrings, enums, and class members straight from <code>kicad_monkey</code>.</p>"
        "</a>"
        '<a class="mk-card" href="rust/index.html">'
        '<span class="mk-badge" data-kind="recorded">6 Crates</span>'
        "<h3>Rust Workspace</h3>"
        "<p>Zero-unsafe pure-Rust crates for S-expression parsing, FabView, direct SVG rendering, TypeSpec contracts, and cookbook recipes.</p>"
        "</a>"
        '<a class="mk-card" href="contracts/index.html">'
        '<span class="mk-badge" data-kind="info">TypeSpec</span>'
        "<h3>Contracts &amp; TypeSpec</h3>"
        "<p>Wire-shape vs adapter boundary, 30 TypeSpec schemas compiled to Rust, Python &amp; TypeScript, FabView, and enriched SVG contracts.</p>"
        "</a>"
        "</div>"
    )

    domains = (
        '<h2 id="domains">Domains</h2>'
        '<div class="mk-card-grid">'
        '<a class="mk-card" href="guides/pcb.html"><h3>PCB Domain</h3><p><code>KiCadPcb</code> board model, footprints, pads, tracks, zones, layer stackups, and non-destructive editing.</p></a>'
        '<a class="mk-card" href="guides/fab.html"><h3>Fabrication &amp; FabView</h3><p>One normalized whole-nanometre board view for Gerber X2/X1, Excellon NC drill, IPC-2581B, SVG, Micro-STEP, and PnP/BOM.</p></a>'
        '<a class="mk-card" href="guides/virtual_layers.html"><h3>17 Virtual Fab Layers</h3><p><code>CUTOUTS</code>, <code>PIN1_*</code>, diode/capacitor/inductor/resistor indicators, assembly outlines, designators, pad labels, and <code>vdoc</code> baking.</p></a>'
        '<a class="mk-card" href="guides/plugin.html"><h3>KiCad Plugin &amp; Control Panel</h3><p>One-click KiCad 9+ IPC toolbar button with local Control Panel for PCB Clean, Refresh Virtual Layers, and live terminal logs.</p></a>'
        '<a class="mk-card" href="guides/schematic.html"><h3>Schematic Domain</h3><p>Hierarchical sheets, bus/alias expansion, symbol libraries, netlists, and compiled connectivity graphs.</p></a>'
        '<a class="mk-card" href="guides/plotter_ir.html"><h3>Plotter IR</h3><p>Deterministic schematic, symbol, and footprint plotting calibrated against <code>kicad-cli</code>.</p></a>'
        '<a class="mk-card" href="guides/project.html"><h3>Projects &amp; Variants</h3><p><code>.kicad_pro</code> settings, net classes, text variables, assembly variants, and DNP rules.</p></a>'
        '<a class="mk-card" href="cli/k3.html"><h3>Native Rust CLI (k3)</h3><p>Single-page parity matrix comparing Python <code>kcr</code> and the standalone native Rust <code>k3</code> binary.</p></a>'
        '<a class="mk-card" href="fonts/index.html"><h3>KiCad Stroke Webfont</h3><p>Authentic KiCad Hershey stroke geometry packaged in Light, Regular, and Bold upright and italic webfonts.</p></a>'
        f'<a class="mk-card" href="{latest_rel_href}"><h3>Release Notes ({html.escape(latest_ver)})</h3><p>Per-version changelog archive across {len(releases) or 1} releases with breaking-API migration tables.</p></a>'
        "</div>"
    )

    return "\n".join(
        [hero, '<h2 id="quick-start">Quick Start</h2>', quick_install, quick_py, pillars, domains]
    )


def _render_releases_index_page(releases: list[ReleaseNoteEntry]) -> str:
    rows: list[str] = []
    for entry in releases:
        slug = Path(entry.filename).stem
        badge = (
            '<span class="mk-badge" data-kind="breaking">Breaking</span>'
            if entry.has_breaking
            else '<span class="mk-badge" data-kind="recorded">Release</span>'
        )
        rows.append(
            "<tr>"
            f'<td><a href="{html.escape(slug, quote=True)}.html"><code>{html.escape(entry.version)}</code></a></td>'
            f"<td>{badge}</td>"
            f"<td>{html.escape(entry.summary or entry.title)}</td>"
            "</tr>"
        )
    return (
        "<h1>Release Notes</h1>"
        f'<p class="mk-lead">Per-version release archive across <strong>{len(releases)}</strong> '
        "releases of <code>kicad-monkey</code> and <code>kicad-cruncher</code>. "
        'Releases marked <span class="mk-badge" data-kind="breaking">Breaking</span> include '
        "explicit migration tables and before/after upgrade notes.</p>"
        '<div class="mk-table-wrap"><table>'
        "<thead><tr><th>Version</th><th>Type</th><th>Summary</th></tr></thead>"
        f'<tbody>{"".join(rows)}</tbody>'
        "</table></div>"
    )


def _render_rustdoc_index_page(available_crates: set[str]) -> str:
    cards: list[str] = []
    for rust_mod, crate_name, desc in _RUST_CRATE_CARDS:
        if rust_mod not in available_crates:
            continue
        cards.append(
            f'<a class="mk-card" href="{rust_mod}/index.html">'
            f'<span class="mk-badge" data-kind="recorded">rustdoc</span>'
            f"<h3><code>{html.escape(crate_name)}</code></h3>"
            f"<p>{html.escape(desc)}</p>"
            "</a>"
        )
    return (
        "<h1>Rust Crate API Reference (rustdoc)</h1>"
        '<p class="mk-lead">Auto-generated <code>cargo doc --workspace --no-deps</code> API '
        "documentation for every pure-Rust crate in the <code>kicad-monkey</code> workspace. "
        'Prefer guided walkthroughs first? Start at <a href="../index.html">Rust Workspace Overview</a>.</p>'
        f'<div class="mk-card-grid">{"".join(cards)}</div>'
    )


def _render_examples_gallery(examples: list[ExampleRecord]) -> str:
    by_id = {ex.example_id: ex for ex in examples}
    all_areas = sorted({area for ex in examples for area in ex.areas})
    area_opts = ['<option value="">All areas</option>'] + [
        f'<option value="{html.escape(a, quote=True)}">{html.escape(a)}</option>'
        for a in all_areas
    ]

    parts: list[str] = [
        "<h1>Examples</h1>",
        f'<p class="mk-lead"><strong>{len(examples)}</strong> runnable, self-contained Python examples '
        "progressing from 40-line Hello World scripts to controlled-impedance highlighting, "
        "variant-aware fabrication bundles, Micro-STEP CAD, and 3D HLR virtual layers. "
        "Every example runs headlessly without private corpus files.</p>",
    ]

    featured_cards: list[str] = []
    for ex_id, subtitle in _FEATURED_EXAMPLES:
        ex = by_id.get(ex_id)
        if ex is None:
            continue
        badges = "".join(
            f'<span class="mk-badge" data-kind="info">{html.escape(a)}</span>'
            for a in ex.areas[:3]
        )
        svg_badge = (
            '<span class="mk-badge" data-kind="new">SVG</span>'
            if ex.preview_svgs
            else ""
        )
        featured_cards.append(
            f'<a class="mk-card" href="{html.escape(ex.example_id, quote=True)}.html">'
            f'<div class="mk-card-meta">{badges}{svg_badge}</div>'
            f"<h3>{html.escape(ex.title)}</h3>"
            f"<p>{html.escape(subtitle)}</p>"
            "</a>"
        )
    if featured_cards:
        parts.append('<h2 id="featured-examples">Featured Examples</h2>')
        parts.append(f'<div class="mk-card-grid">{"".join(featured_cards)}</div>')

    parts.append('<h2 id="all-examples">All Examples</h2>')
    parts.append(
        '<div class="mk-filter-bar" data-filter-scope="examples">'
        '<input type="search" id="ex-search" placeholder="Filter examples by keyword, API, or tag..." aria-label="Filter examples">'
        f'<select id="ex-area" aria-label="Filter by area">{"".join(area_opts)}</select>'
        '<label style="display:inline-flex;align-items:center;gap:0.35rem;font-size:0.85rem;">'
        '<input type="checkbox" id="ex-preview-only"> With SVG preview</label>'
        f'<span class="muted" id="ex-count">{len(examples)} / {len(examples)} shown</span>'
        "</div>"
    )
    parts.append('<div class="mk-card-grid">')
    for ex in examples:
        has_preview = "true" if ex.preview_svgs else "false"
        search_blob = " ".join(
            [ex.example_id, ex.title, ex.summary, *ex.areas, *ex.tags]
        ).lower()
        badges = "".join(
            f'<span class="mk-badge" data-kind="info">{html.escape(a)}</span>'
            for a in ex.areas[:3]
        )
        svg_badge = (
            '<span class="mk-badge" data-kind="new">SVG</span>'
            if ex.preview_svgs
            else ""
        )
        parts.append(
            f'<a class="mk-card mk-example-card" '
            f'href="{html.escape(ex.example_id, quote=True)}.html" '
            f'data-areas="{html.escape(",".join(ex.areas), quote=True)}" '
            f'data-has-preview="{has_preview}" '
            f'data-search="{html.escape(search_blob, quote=True)}">'
            f'<div class="mk-card-meta">{badges}{svg_badge}</div>'
            f"<h3>{html.escape(ex.title)}</h3>"
            f"<p>{html.escape(ex.summary)}</p>"
            "</a>"
        )
    parts.append("</div>")
    return "\n".join(parts)


def _render_fonts_page() -> str:
    return (
        "<h1>KiCad Stroke Webfont (Hershey)</h1>"
        "<p class=\"mk-lead\">The documentation site and virtual fabrication stroke engine "
        "both use KiCad's authentic vector stroke geometry (<code>newstroke_font</code> / Hershey), "
        "packaged in Light (300), Regular (400), and Bold (700) upright and italic faces across "
        "WOFF2, WOFF, TTF, and OTF.</p>"
        '<div class="mk-card-grid">'
        '<div class="mk-card"><h3>Light 300</h3><p style="font-family:\'KiCad Stroke\',monospace;font-weight:300;font-size:1.25rem;">U14 · R102 · 0.127mm · Edge.Cuts · F.Cu</p></div>'
        '<div class="mk-card"><h3>Regular 400</h3><p style="font-family:\'KiCad Stroke\',monospace;font-weight:400;font-size:1.25rem;">U14 · R102 · 0.127mm · Edge.Cuts · F.Cu</p></div>'
        '<div class="mk-card"><h3>Bold 700</h3><p style="font-family:\'KiCad Stroke\',monospace;font-weight:700;font-size:1.25rem;">U14 · R102 · 0.127mm · Edge.Cuts · F.Cu</p></div>'
        '<div class="mk-card"><h3>Italic 400</h3><p style="font-family:\'KiCad Stroke\',monospace;font-weight:400;font-style:italic;font-size:1.25rem;">KiCadFabView · CUTOUT · PIN1_TOP</p></div>'
        "</div>"
        "<h2>Scientific &amp; Mathematical Coverage</h2>"
        "<p>Because the bundled <code>U+0020–U+2BFF</code> Newstroke range contains 11,191 drawable glyphs, "
        "Greek, engineering units, superscripts/subscripts, calculus, set relations, and arrows are natively included:</p>"
        '<div class="mk-card"><p style="font-family:\'KiCad Stroke\',monospace;font-size:1.15rem;line-height:1.8;">'
        "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ · αβγδεζηθικλμνξοπρστυφχψω<br>"
        "10kΩ ±1% · 4.7µF · −40°C..+125°C · 10⁻⁶ · x² + y³ = r² · H₀ · V₁₂<br>"
        "∇×E = −∂B/∂t · ∮ B·dl = µ₀I · ∑∏∫√∞ · ≈ ≠ ≡ ≤ ≥ ∈ ⊂ ∀ ∃ ← → ↔ ⇒ ⊥ ∥ ∠"
        "</p></div>"
        '<p><a href="../assets/fonts/demo.html">Open standalone interactive font specimen &rarr;</a></p>'
        "<h2>License &amp; Provenance</h2>"
        "<p>The bundled stroke table and generated <strong>KiCad Stroke</strong> webfont files mirror only "
        "the non-CJK <code>U+0020–U+2BFF</code> range of <strong>Newstroke</strong>, originally authored by "
        "<strong>Vladimir Uryvaev</strong> and dedicated to the public domain under <strong>CC0-1.0</strong> "
        "(sourced from KiCad 10.0; differently licensed CJK sections are deliberately excluded). "
        "<code>kicad-monkey</code> is an independent MIT-licensed project and is not affiliated with or "
        "endorsed by the KiCad project.</p>"
    )


_ID_RE = re.compile(r'\bid="([^"]+)"')


def _verify_internal_links(out_dir: Path) -> list[str]:
    broken: list[str] = []
    ids_by_file: dict[Path, set[str]] = {}
    html_files: list[Path] = []
    for p in sorted(out_dir.rglob("*.html")):
        parts = p.relative_to(out_dir).parts
        if "assets" in parts:
            continue
        # rustdoc validates its own internal links via cargo doc / RUSTDOCFLAGS
        if (
            len(parts) >= 2
            and parts[0] == "rust"
            and parts[1] == "api"
            and parts != ("rust", "api", "index.html")
        ):
            continue
        html_files.append(p)
    for html_path in html_files:
        text = html_path.read_text(encoding="utf-8", errors="replace")
        ids_by_file[html_path.resolve()] = set(_ID_RE.findall(text))
    for html_path in html_files:
        text = html_path.read_text(encoding="utf-8", errors="replace")
        for href in _HREF_RE.findall(text):
            if not href or href.startswith(("http://", "https://", "mailto:", "javascript:")):
                continue
            target_part, sep, frag = href.partition("#")
            resolved = html_path.resolve() if not target_part else (html_path.parent / target_part).resolve()
            if not resolved.exists():
                broken.append(f"{html_path.relative_to(out_dir)} -> {href}")
                continue
            if sep and frag and resolved in ids_by_file and frag not in ids_by_file[resolved]:
                broken.append(f"{html_path.relative_to(out_dir)} -> {href} (missing #{frag})")
    return broken


_STANDALONE_SVG_IMG_RE = re.compile(
    r'<p><img\s+([^>]*?src="[^"]+\.svg"[^>]*?)/?></p>',
    re.IGNORECASE,
)
_IMG_ATTR_RE = re.compile(r'([a-zA-Z0-9_-]+)="([^"]*)"')


def _render_svg_frame(
    src: str,
    alt: str,
    *,
    label: str | None = None,
    dark_src: str | None = None,
    dark_label: str | None = None,
    default_canvas: str = "paper",
    ink_mode: str | None = None,
) -> str:
    """Single shared `.mk-svg-frame` card emitter wired to `<wn-media-viewer>`."""
    paper_label = label or posixpath.basename(src)
    initial_src = src
    initial_label = paper_label
    initial_canvas = default_canvas
    extra_attrs = ""
    show_theme_toggle = False

    if dark_src:
        d_label = dark_label or posixpath.basename(dark_src)
        extra_attrs = (
            f' data-paper-src="{html.escape(src, quote=True)}"'
            f' data-paper-name="{html.escape(paper_label, quote=True)}"'
            f' data-dark-src="{html.escape(dark_src, quote=True)}"'
            f' data-dark-name="{html.escape(d_label, quote=True)}"'
        )
        show_theme_toggle = True
        if default_canvas == "dark":
            initial_src = dark_src
            initial_label = d_label
    else:
        ink = ink_mode or "color"
        extra_attrs = f' data-svg-ink="{ink}"'
        if ink == "mono":
            show_theme_toggle = True
        elif default_canvas == "dark":
            initial_canvas = "paper"

    controls: list[str] = []
    if show_theme_toggle:
        paper_active = ' data-active="true"' if initial_canvas == "paper" else ""
        dark_active = ' data-active="true"' if initial_canvas == "dark" else ""
        controls.append(f'<button type="button" data-svg-canvas="paper"{paper_active}>Paper</button>')
        controls.append(f'<button type="button" data-svg-canvas="dark"{dark_active}>Dark</button>')
    controls.append('<button type="button" data-svg-zoom="true" title="Open interactive pan & zoom viewer">Zoom / Pan</button>')
    controls.append(f'<a href="{html.escape(initial_src, quote=True)}" target="_blank" rel="noopener">Open SVG</a>')

    return (
        f'<div class="mk-svg-frame" data-canvas="{initial_canvas}"{extra_attrs}>'
        '<div class="mk-svg-bar">'
        f"<span>{html.escape(initial_label)}</span>"
        f'<div>{" ".join(controls)}</div>'
        "</div>"
        f'<div class="mk-svg-canvas"><img src="{html.escape(initial_src, quote=True)}" alt="{html.escape(alt, quote=True)}"></div>'
        "</div>"
    )


def _upgrade_svg_frames(
    rendered_html: str,
    *,
    dest_rel: str = "",
    out_dir: Path | None = None,
) -> str:
    """Wrap standalone SVG ``<p><img ...></p>`` blocks in interactive ``.mk-svg-frame`` cards."""

    def _replace(match: re.Match[str]) -> str:
        attrs = dict(_IMG_ATTR_RE.findall(match.group(1)))
        src = attrs.get("src", "")
        alt = attrs.get("alt", "")
        if not src:
            return match.group(0)
        dark_src: str | None = None
        ink_mode: str | None = None
        if out_dir is not None and dest_rel and not src.startswith(("http://", "https://", "data:")):
            page_dir = (out_dir / dest_rel).parent
            svg_file = (page_dir / src).resolve()
            stem, ext = posixpath.splitext(src)
            if not stem.endswith("_dark"):
                candidate = f"{stem}_dark{ext}"
                if (page_dir / candidate).is_file():
                    dark_src = candidate
            if dark_src is None and svg_file.is_file():
                ink_mode = _svg_ink_mode(svg_file)
        return _render_svg_frame(
            src,
            alt,
            dark_src=dark_src,
            default_canvas="paper",
            ink_mode=ink_mode,
        )

    return _STANDALONE_SVG_IMG_RE.sub(_replace, rendered_html)


def _ignore_example_previews(src_dir: str, names: list[str]) -> set[str]:
    p = Path(src_dir)
    if p.name == "images" and p.parent.name == "assets" and "examples" in names:
        return {"examples"}
    return set()


def build_site(
    repo_root: Path,
    out_dir: Path,
    *,
    rustdoc_dir: Path | None = None,
    codename: str = RELEASE_CODENAME,
    channel: str = "auto",
) -> tuple[int, list[str]]:
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    version = _read_version(repo_root)
    examples = _load_examples(repo_root)
    releases = load_release_notes(repo_root / "docs" / "releases")
    resolved_channel = resolve_release_channel(
        channel,
        version=version,
        releases=releases,
    )
    api_groups = collect_api_groups(repo_root)
    routes = _build_route_map(repo_root, examples, releases)
    contract_files = _copy_contract_files(repo_root, out_dir)
    symbol_targets = _build_symbol_targets(api_groups, contract_files)

    has_rustdoc = bool(rustdoc_dir is not None and rustdoc_dir.is_dir())
    sidebar = _build_sidebar(repo_root, api_groups, releases, has_rustdoc=has_rustdoc)

    # Copy static assets (excluding assets/images/examples which are copied per-example into examples/previews/)
    shutil.copytree(
        repo_root / "assets",
        out_dir / "assets",
        dirs_exist_ok=True,
        ignore=_ignore_example_previews,
    )
    (out_dir / "assets" / "docs-site.js").write_text(SITE_JS, encoding="utf-8", newline="\n")

    search_entries: list[SearchRecord] = []
    written_pages = 0

    def write_html(
        rel_path: str,
        *,
        title: str,
        section: str,
        body_html: str,
        toc: tuple[TocEntry, ...] = (),
        keywords: str = "",
        index_h2: bool = False,
    ) -> None:
        nonlocal written_pages
        full = out_dir / rel_path
        full.parent.mkdir(parents=True, exist_ok=True)
        page_html = render_page(
            title=title,
            version=version,
            page_rel_path=rel_path,
            active_section=section,
            sidebar=sidebar,
            body_html=body_html,
            toc=toc,
            codename=codename,
            channel=resolved_channel,
        )
        full.write_text(page_html, encoding="utf-8", newline="\n")
        written_pages += 1
        search_entries.append(
            SearchRecord(title=title, section=section, href=rel_path, keywords=keywords)
        )
        if index_h2:
            for item in toc:
                if item.level == 2:
                    search_entries.append(
                        SearchRecord(
                            title=f"{title}: {item.title}",
                            section=section,
                            href=f"{rel_path}#{item.slug}",
                            keywords=f"{title} {item.title} {keywords}".lower(),
                        )
                    )

    def render_md_page(
        src_rel: str,
        dest_rel: str,
        *,
        section: str,
        fallback_title: str,
        prepend_html: str = "",
        append_html: str = "",
        extra_keywords: str = "",
        index_h2: bool = True,
    ) -> None:
        src_path = repo_root / src_rel
        if not src_path.is_file():
            return
        md_text = src_path.read_text(encoding="utf-8")
        rendered = render_markdown(
            md_text,
            rewrite_link=_make_link_rewriter(src_rel, dest_rel, routes),
            resolve_code_link=_make_code_link_resolver(dest_rel, symbol_targets),
        )
        m_title = re.search(r"^#\s+(.+)$", md_text, flags=re.MULTILINE)
        title = re.sub(r"[`*_]", "", m_title.group(1)).strip() if m_title else fallback_title
        h2_words = " ".join(t.title for t in rendered.toc if t.level == 2)
        kw = f"{src_path.stem.replace('_', ' ')} {h2_words} {extra_keywords}".strip()
        write_html(
            dest_rel,
            title=title,
            section=section,
            body_html=prepend_html
            + _upgrade_svg_frames(rendered.html, dest_rel=dest_rel, out_dir=out_dir)
            + append_html,
            toc=rendered.toc,
            keywords=kw,
            index_h2=index_h2,
        )

    # 1. Home page
    write_html(
        "index.html",
        title="Home",
        section="home",
        body_html=_render_home_page(version, examples, api_groups, releases),
        toc=(
            TocEntry(2, "quick-start", "Quick Start"),
            TocEntry(2, "documentation-architecture", "Documentation Architecture"),
            TocEntry(2, "domains", "Domains"),
        ),
        keywords="kicad monkey cruncher kcr k3 home quick start fab virtual layers rust typespec",
    )

    # 2. Guides, CLI, Rust, Contracts Markdown pages (releases & examples handled below)
    for src_rel, dest_rel in sorted(routes.items()):
        if (
            src_rel in ("README.md", "RELEASE_NOTES.md", "docs/releases/index.md", "docs/examples/index.md")
            or dest_rel.startswith(("examples/", "releases/"))
        ):
            continue
        if dest_rel.startswith("cli/"):
            sec = "cli"
        elif dest_rel.startswith("rust/"):
            sec = "rust"
        elif dest_rel.startswith("contracts/"):
            sec = "contracts"
        else:
            sec = "guides"
        extra_kw = (
            "rust cargo kicad-monkey-core kicad-monkey-fab kicad-monkey-svg kicad-monkey-contracts cad-text-realization kicad-monkey-codegen"
            if sec == "rust"
            else ""
        )
        render_md_page(
            src_rel,
            dest_rel,
            section=sec,
            fallback_title=Path(src_rel).stem.title(),
            extra_keywords=extra_kw,
            index_h2=(sec in ("guides", "cli", "rust", "contracts")),
        )

    # 2b. Optional rustdoc mount at rust/api/
    if has_rustdoc and rustdoc_dir is not None:
        rustdoc_dest = out_dir / "rust" / "api"
        shutil.copytree(rustdoc_dir, rustdoc_dest, dirs_exist_ok=True)
        available_crates = {
            p.name
            for p in rustdoc_dest.iterdir()
            if p.is_dir() and (p / "index.html").is_file()
        }
        write_html(
            "rust/api/index.html",
            title="Rust Crate API (rustdoc)",
            section="rust",
            body_html=_render_rustdoc_index_page(available_crates),
            keywords="rustdoc rust api kicad_monkey_core kicad_monkey_fab kicad_monkey_svg kicad_monkey_contracts cad_text_realization kicad_monkey_codegen",
        )
        for rust_mod, crate_name, desc in _RUST_CRATE_CARDS:
            if rust_mod in available_crates:
                search_entries.append(
                    SearchRecord(
                        title=f"Rust crate: {crate_name}",
                        section="rust",
                        href=f"rust/api/{rust_mod}/index.html",
                        keywords=f"{crate_name} {rust_mod} rustdoc {desc}",
                    )
                )

    # 3. Auto-generated Python API Reference
    api_index_cards = [
        "<h1>Python API Reference</h1>",
        '<p class="mk-lead">Promoted public symbols from <code>kicad_monkey</code> and <code>kicad_monkey.fab</code>.</p>',
        '<div class="mk-card-grid">',
    ]
    for g in api_groups:
        api_index_cards.append(
            f'<a class="mk-card" href="{g.slug}.html">'
            f"<h3>{html.escape(g.title)}</h3>"
            f"<p>{html.escape(g.description)}</p>"
            f'<p class="muted">{len(g.symbols)} symbols &rarr;</p>'
            "</a>"
        )
        body, toc = render_api_group_page(g)
        write_html(
            f"api/{g.slug}.html",
            title=g.title,
            section="api",
            body_html=f"<h1>{html.escape(g.title)}</h1>{body}",
            toc=toc,
            keywords=" ".join(s.name for s in g.symbols[:40]),
        )
    api_index_cards.append("</div>")
    write_html(
        "api/index.html",
        title="Python API Reference",
        section="api",
        body_html="\n".join(api_index_cards),
        keywords="api python reference kicad_monkey fab",
    )

    # 4. Examples Gallery + Rich Detail Pages
    for ex in examples:
        preview_dir = out_dir / "examples" / "previews" / ex.example_id
        detail_parts: list[str] = [
            f'<p class="eyebrow"><a href="index.html">Examples</a> / {html.escape(ex.example_id)}</p>',
            f"<h1>{html.escape(ex.title)}</h1>",
            f'<p class="mk-lead">{html.escape(ex.summary)}</p>',
        ]
        badges = [
            f'<span class="mk-badge" data-kind="info">{html.escape(area)}</span>'
            for area in ex.areas
        ]
        badges.extend(
            f'<span class="mk-badge" data-kind="recorded">{html.escape(tag)}</span>'
            for tag in ex.tags[:6]
        )
        if badges:
            detail_parts.append(
                f'<div class="mk-card-meta" style="margin-bottom:1rem;">{"".join(badges)}</div>'
            )
        detail_toc: list[TocEntry] = []

        model_dir = repo_root / "assets" / "models" / ex.example_id
        preview_glbs = sorted(model_dir.glob("*.glb")) if model_dir.is_dir() else []
        em_wasm = repo_root / "assets" / "wasm" / "thunderscope_em_wasm.wasm"
        has_em_wasm = ex.example_id == "thunderscope_impedance_solver" and em_wasm.is_file()
        default_canvas = (
            "dark"
            if any(a in _DARK_DEFAULT_AREAS for a in ex.areas)
            else "paper"
        )
        if ex.preview_svgs or preview_glbs or has_em_wasm:
            preview_dir.mkdir(parents=True, exist_ok=True)
            detail_toc.append(TocEntry(2, "output-previews", "Output Previews"))
            detail_parts.append('<h2 id="output-previews">Output Previews</h2>')
            if has_em_wasm or preview_glbs:
                detail_parts.append(
                    '<script type="importmap">{"imports":{"three":"https://cdn.jsdelivr.net/npm/three@0.170.0/build/three.module.js","three/addons/":"https://cdn.jsdelivr.net/npm/three@0.170.0/examples/jsm/"}}</script>'
                )
            if has_em_wasm:
                detail_parts.append(
                    '<script type="module" src="../assets/wn-fdtd-3d-viewer.js"></script>'
                )
                detail_parts.append(
                    '<wn-fdtd-3d-viewer wasm="../assets/wasm/thunderscope_em_wasm.wasm" lvds="../assets/wasm/thunderscope_lvds_3d.json"></wn-fdtd-3d-viewer>'
                )
                detail_parts.append(
                    '<script type="module" src="../assets/wn-em-solver.js"></script>'
                )
                detail_parts.append(
                    '<wn-em-solver wasm="../assets/wasm/thunderscope_em_wasm.wasm"></wn-em-solver>'
                )
            if preview_glbs:
                detail_parts.append(
                    '<script type="module" src="../assets/wn-glb-viewer.js"></script>'
                )
                for glb_path in preview_glbs:
                    glb_url = f"../assets/models/{ex.example_id}/{glb_path.name}"
                    detail_parts.append(
                        f'<wn-glb-viewer src="{html.escape(glb_url, quote=True)}" label="{html.escape(glb_path.name, quote=True)}"></wn-glb-viewer>'
                    )
            def _render_example_svg(svg_path: Path) -> str:
                shutil.copy2(svg_path, preview_dir / svg_path.name)
                svg_url = f"previews/{ex.example_id}/{svg_path.name}"
                dark_path = svg_path.with_name(f"{svg_path.stem}_dark.svg")
                dark_url: str | None = None
                dark_label: str | None = None
                ink_mode: str | None = None
                if dark_path.is_file():
                    shutil.copy2(dark_path, preview_dir / dark_path.name)
                    dark_url = f"previews/{ex.example_id}/{dark_path.name}"
                    dark_label = dark_path.name
                else:
                    ink_mode = _svg_ink_mode(svg_path)
                return _render_svg_frame(
                    svg_url,
                    ex.title,
                    label=svg_path.name,
                    dark_src=dark_url,
                    dark_label=dark_label,
                    default_canvas=default_canvas,
                    ink_mode=ink_mode,
                )

            svg_by_stem = {p.stem: p for p in ex.preview_svgs}
            consumed_stems: set[str] = set()
            for svg_path in ex.preview_svgs:
                stem = svg_path.stem
                if stem in consumed_stems:
                    continue
                if stem.endswith("_after") and f"{stem[:-6]}_before" in svg_by_stem:
                    before_p = svg_by_stem[f"{stem[:-6]}_before"]
                    consumed_stems.add(stem)
                    consumed_stems.add(before_p.stem)
                    detail_parts.append(
                        '<div class="mk-compare-pair">'
                        f"{_render_example_svg(before_p)}"
                        f"{_render_example_svg(svg_path)}"
                        "</div>"
                    )
                elif stem.endswith("_before") and f"{stem[:-7]}_after" in svg_by_stem:
                    after_p = svg_by_stem[f"{stem[:-7]}_after"]
                    consumed_stems.add(stem)
                    consumed_stems.add(after_p.stem)
                    detail_parts.append(
                        '<div class="mk-compare-pair">'
                        f"{_render_example_svg(svg_path)}"
                        f"{_render_example_svg(after_p)}"
                        "</div>"
                    )
                else:
                    consumed_stems.add(stem)
                    detail_parts.append(_render_example_svg(svg_path))

        if ex.doc:
            doc_path = repo_root / "examples" / ex.doc
            if doc_path.is_file():
                rendered = render_markdown(
                    doc_path.read_text(encoding="utf-8"),
                    rewrite_link=_make_link_rewriter(
                        f"examples/{ex.doc}", f"examples/{ex.example_id}.html", routes
                    ),
                    resolve_code_link=_make_code_link_resolver(
                        f"examples/{ex.example_id}.html", symbol_targets
                    ),
                    strip_first_h1=True,
                )
                detail_parts.append(
                    _upgrade_svg_frames(
                        rendered.html,
                        dest_rel=f"examples/{ex.example_id}.html",
                        out_dir=out_dir,
                    )
                )
                detail_toc.extend(rendered.toc)

        if ex.entrypoint:
            src_path = repo_root / "examples" / ex.entrypoint
            if src_path.is_file():
                detail_toc.append(TocEntry(2, "source-code", "Source Code"))
                detail_parts.append('<h2 id="source-code">Source Code</h2>')
                detail_parts.append(
                    render_code_block(
                        src_path.read_text(encoding="utf-8"),
                        "python",
                        label=f"examples/{ex.entrypoint}",
                    )
                )

        write_html(
            f"examples/{ex.example_id}.html",
            title=ex.title,
            section="examples",
            body_html="\n".join(detail_parts),
            toc=tuple(detail_toc),
            keywords=f"{ex.example_id} {' '.join(ex.areas)} {' '.join(ex.tags)}",
        )

    write_html(
        "examples/index.html",
        title="Examples",
        section="examples",
        body_html=_render_examples_gallery(examples),
        toc=(
            TocEntry(2, "featured-examples", "Featured Examples"),
            TocEntry(2, "all-examples", "All Examples"),
        ),
        keywords="examples svg virtual layers fab gerber impedance hello world micro-step",
    )

    # 5. Release Notes Index + Per-Release Pages with Pager
    if releases:
        write_html(
            "releases/index.html",
            title="Release Notes",
            section="releases",
            body_html=_render_releases_index_page(releases),
            keywords="releases changelog breaking migration history " + " ".join(r.version for r in releases[:12]),
        )
        for idx, entry in enumerate(releases):
            slug = Path(entry.filename).stem
            dest_rel = f"releases/{slug}.html"
            pager_links: list[str] = []
            if idx > 0:
                newer = releases[idx - 1]
                newer_slug = Path(newer.filename).stem
                pager_links.append(
                    f'<a href="{html.escape(newer_slug, quote=True)}.html">&larr; Newer: {html.escape(newer.version)}</a>'
                )
            pager_links.append('<a href="index.html">All Releases</a>')
            if idx + 1 < len(releases):
                older = releases[idx + 1]
                older_slug = Path(older.filename).stem
                pager_links.append(
                    f'<a href="{html.escape(older_slug, quote=True)}.html">Older: {html.escape(older.version)} &rarr;</a>'
                )
            pager_html = f'<nav class="mk-pager" aria-label="Release navigation">{"".join(pager_links)}</nav>'
            render_md_page(
                f"docs/releases/{entry.filename}",
                dest_rel,
                section="releases",
                fallback_title=f"Release {entry.version}",
                append_html=pager_html,
                extra_keywords=f"release {entry.version} {'breaking' if entry.has_breaking else ''} {entry.summary[:160]}",
                index_h2=False,
            )
    else:
        render_md_page(
            "docs/releases/index.md",
            "releases/index.html",
            section="releases",
            fallback_title="Release Notes",
        )

    # 6. Stroke Fonts Showcase
    write_html(
        "fonts/index.html",
        title="KiCad Stroke Webfont",
        section="fonts",
        body_html=_render_fonts_page(),
        keywords="font stroke hershey webfont woff2",
    )

    # 7. Search Index JS
    idx_payload = [
        {"title": s.title, "section": s.section, "href": s.href, "keywords": s.keywords}
        for s in search_entries
    ]
    (out_dir / "assets" / "search-index.js").write_text(
        f"window.KM_SEARCH_INDEX = {json.dumps(idx_payload)};\n",
        encoding="utf-8",
        newline="\n",
    )

    broken = _verify_internal_links(out_dir)
    return written_pages, broken


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Build kicad-monkey Blue Phosphor static docs site.")
    ap.add_argument("-o", "--output", type=Path, default=REPO_ROOT / "site")
    ap.add_argument(
        "--rustdoc-dir",
        type=Path,
        default=None,
        help="Optional cargo doc output directory (e.g. target/doc) to mount at rust/api/.",
    )
    ap.add_argument(
        "--channel",
        choices=VALID_CLI_CHANNELS,
        default="auto",
        help="Release channel treatment: 'auto' (default), 'prerelease', or 'stable'.",
    )
    ap.add_argument("--check", action="store_true", help="Build into a temp dir and fail on broken links.")
    ap.add_argument("--serve", action="store_true", help="Build and serve locally on port 8765.")
    ap.add_argument("--port", type=int, default=8765)
    args = ap.parse_args(argv)

    if args.check:
        with tempfile.TemporaryDirectory() as tmp:
            count, broken = build_site(
                REPO_ROOT,
                Path(tmp),
                rustdoc_dir=args.rustdoc_dir,
                channel=args.channel,
            )
            if broken:
                print(f"Broken links ({len(broken)}):", file=sys.stderr)
                for b in broken[:25]:
                    print(f"  {b}", file=sys.stderr)
                return 1
            print(f"Docs build check OK: {count} pages, 0 broken links.")
            return 0

    count, broken = build_site(
        REPO_ROOT,
        args.output,
        rustdoc_dir=args.rustdoc_dir,
        channel=args.channel,
    )
    print(f"Built {count} HTML pages into {args.output} ({len(broken)} broken links).")
    if broken:
        for b in broken[:25]:
            print(f"  BROKEN: {b}", file=sys.stderr)
        return 1

    if args.serve:
        handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(args.output))
        with http.server.ThreadingHTTPServer(("127.0.0.1", args.port), handler) as httpd:
            print(f"Serving kicad-monkey docs at http://127.0.0.1:{args.port}/")
            httpd.serve_forever()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
