"""Generate per-command CLI Markdown reference pages from live kicad-cruncher argparse.

Run from the workspace root or ``cad/kicad_monkey``:

    uv run --package kicad-cruncher python cad/kicad_monkey/public_release/tools/generate_cli_docs.py
    uv run --package kicad-cruncher python cad/kicad_monkey/public_release/tools/generate_cli_docs.py --check
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class CommandMeta:
    category: str
    guide_link: tuple[str, str] | None = None
    config_file: str | None = None
    examples: tuple[str, ...] = ()
    related: tuple[tuple[str, str], ...] = ()
    extra_note: str | None = None
    rust_cli_usage: str | None = None
    rust_cli_notes: str | None = None


CATEGORIES: tuple[tuple[str, str, tuple[str, ...]], ...] = (
    (
        "Fabrication & Manufacturing Outputs",
        "Analytic Gerber X2/X1, Excellon NC drill, IPC-2581B, virtual documentation baking, BOM, PnP, JLCPCB, and 3D alignment STEP.",
        ("fab", "vdoc", "bom", "pnp", "jlc", "pcb-layer-step"),
    ),
    (
        "PCB Visualization & Design Review",
        "Configured PCB SVG views, shaded Toon renders, and agent-first design review bundles (available in both Python `kcr` and native Rust `k3`).",
        ("pcb-svg", "toon", "design"),
    ),
    (
        "Projects, Libraries & Assets",
        "Project scaffolding, health checks, local library relinking, asset extraction, 3D model embedding, and PCB cleanup.",
        ("project", "project-lib", "health", "megamaid", "lib-extract", "pcb"),
    ),
    (
        "KiCad Environment & Utilities",
        "Local KiCad installation inspection, experimental local IPC daemon/plugin workflows, and version reporting.",
        ("kicad", "daemon", "plugin", "version"),
    ),
)

COMMAND_META: dict[str, CommandMeta] = {
    "fab": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs: kcr fab", "../fab.md"),
        config_file="`fab.jsonc` (`kicad_cruncher.fab_config.a0`)",
        rust_cli_usage="k3 fab [--doc PCBDOC] [--config CONFIG] [--init-config] [--force-config] [-o OUTPUT] [--stem STEM] [--variant VARIANT] [--all] [--gerbers | --no-gerbers] [--drill | --no-drill] [--ipc2581] [--svg] [--layer-svgs] [--pnp] [--bom] [--micro-step] [--virtual-layers LIST | --no-virtual-layers] [--bake] [--force-bake] [--dry-run] [--aux-origin] [--no-silk] [--x1] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary (`kicad-cruncher-cli`) on top of `kicad-monkey-fab` (`FabViewData`). Both Python `kcr fab` and native Rust `k3 fab` overwrite existing outputs cleanly (pruning stale Gerbers on re-run) and default Altium-only flags (`pad_masters`, `keepout`, `drill_guide`, `drill_drawing`) to `false`.",
        examples=(
            "# Generate a starter commented fab.jsonc template\nkcr fab --init-config --config fab.jsonc",
            "# Write Gerber X2 + Excellon NC drill + enabled virtual fab layers\nkcr fab board.kicad_pcb -o output/fab",
            "# Emit IPC-2581B, Pick-and-Place, BOM, and Micro-STEP\nkcr fab board.kicad_pcb --ipc2581 --pnp --bom --micro-step -o output/fab",
            "# Alias shorthands\nkcr gerbz board.kicad_pcb -o output/gerbers\nkcr ipc2581 board.kicad_pcb -o output/ipc2581",
        ),
        related=(
            ("FabView & Writers Guide", "../../fab.md"),
            ("Virtual Fab Layers", "../../virtual_layers.md"),
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("kcr vdoc", "vdoc.md"),
            ("Rust Workspace", "../../rust_api.md"),
        ),
    ),
    "vdoc": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs: kcr vdoc", "../fab.md"),
        config_file="`<stem>.vdoc.jsonc` or `vdoc.jsonc` (`kicad_cruncher.vdoc_config.a0`; shares cleanup engine with `kcr pcb clean` and inherits sibling `fab.jsonc`)",
        rust_cli_usage="k3 vdoc [--doc PCBDOC] [--config CONFIG] [--init-config] [--force-config] [--preset {fab,fab-outlines,user-only}] [--layers LAYERS] [--fab-only | --outlines-only] [--map MAP] [--variant VARIANT] [--clean | --no-clean] [--clean-only] [--no-rename-layers] [--no-clear] [--clear-only] [--force] [--no-backup] [--dry-run] [-o OUTPUT] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary (`kicad-cruncher-cli`) on top of `kicad-monkey-fab` (`FabViewData`) with full parity across boards (`.kicad_pcb`), standalone footprints (`.kicad_mod`), and footprint libraries (`.pretty`): built-in presets (`fab`, `fab-outlines`, `user-only`), `--fab-only` / `--outlines-only`, shared documentation-layer cleanup (removes legacy Fab/User graphics and hides visible Reference/Value fields while protecting courtyards, copper, pads, and 3D models), KiCad `User.N` display naming, and collision guards.",
        examples=(
            "# Create a starter vdoc.jsonc (default 'fab' preset + shared clean enabled)\nkcr vdoc --init-config --config vdoc.jsonc",
            "# Preview cleanup and virtual-layer baking without modifying the board\nkcr vdoc board.kicad_pcb --dry-run",
            "# Default 'fab' preset: clean F.Fab/B.Fab/User.* and bake outlines+designators onto F.Fab/B.Fab\nkcr vdoc board.kicad_pcb -o baked.kicad_pcb",
            "# Put outlines on F.Fab/B.Fab and push designators onto User.6/User.7\nkcr vdoc board.kicad_pcb --preset fab-outlines -o baked.kicad_pcb",
            "# Keep all virtual layers on User.1..User.9 (without touching F.Fab/B.Fab)\nkcr vdoc board.kicad_pcb --preset user-only --no-clean -o baked.kicad_pcb",
            "# Bake assembly outlines + diode/passive/pin1 symbols into a .pretty library (or --fab-only for outlines only)\nkcr vdoc MyParts.pretty -o MyParts_vdoc.pretty\nkcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty",
            "# Run only the shared documentation-layer cleanup without baking\nkcr vdoc board.kicad_pcb --clean-only",
            "# Clear previously baked Virtual_* groups\nkcr vdoc board.kicad_pcb --clear-only",
        ),
        related=(
            ("Virtual Fab Layers Guide", "../../virtual_layers.md"),
            ("kcr fab", "fab.md"),
            ("kcr pcb", "pcb.md"),
            ("Rust Workspace", "../../rust_api.md"),
        ),
    ),
    "bom": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs", "../fab.md"),
        config_file="`bom.jsonc` (`kicad_cruncher.bom.config.a0`)",
        rust_cli_usage="k3 bom [-o OUTPUT] [--format {csv,grouped-csv,jlc-csv,json,raw-json,grouped-json,generic-json}] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary for CSV, grouped CSV, JLC CSV, and JSON formats; Python `kcr bom` additionally writes formatted `.xlsx` spreadsheets.",
        examples=(
            "# Export normalized BOM CSV and XLSX from a KiCad project or schematic\nkcr bom project.kicad_pro -o output/bom",
            "# Export BOM for a specific assembly variant\nkcr bom project.kicad_pro --variant Proto -o output/bom",
        ),
        related=(("kcr pnp", "pnp.md"), ("kcr jlc", "jlc.md"), ("kcr fab", "fab.md")),
    ),
    "pnp": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs", "../fab.md"),
        config_file="`bom.jsonc` (`kicad_cruncher.bom.config.a0`)",
        rust_cli_usage="k3 pnp [-o OUTPUT] [--format {csv,json,jlc-cpl}] [--units {mm,mils}] [--position-mode {component-center}] [--exclude-no-bom] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary for CSV, JSON, and JLC CPL centroid exports (`mm`/`mils` and variants).",
        examples=(
            "# Export Pick-and-Place CSV from a board or project\nkcr pnp board.kicad_pcb -o output/pnp",
            "# Export PnP in mils for a named variant\nkcr pnp project.kicad_pro --variant Proto -o output/pnp",
        ),
        related=(("kcr bom", "bom.md"), ("kcr jlc", "jlc.md"), ("kcr fab", "fab.md")),
    ),
    "jlc": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs", "../fab.md"),
        config_file="`bom.jsonc` (`kicad_cruncher.bom.config.a0`)",
        rust_cli_usage="k3 jlc [-o OUTPUT] [--units {mm}] [--position-mode {component-center}] [--exclude-no-bom] [--gerbers] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary for JLCPCB BOM CSV, CPL CSV, and optional Gerbers + NC Drill; Python `kcr jlc` additionally writes `.xlsx` workbooks.",
        examples=(
            "# Export JLCPCB-formatted BOM and CPL (Pick-and-Place) files\nkcr jlc project.kicad_pro -o output/jlc",
        ),
        related=(("kcr bom", "bom.md"), ("kcr pnp", "pnp.md"), ("kcr fab", "fab.md")),
    ),
    "pcb-layer-step": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs: kcr pcb-layer-step", "../fab.md"),
        config_file="`pcb-layer-step.jsonc` (`kicad_cruncher.pcb_layer_step.config.a0`)",
        rust_cli_usage="k3 pcb-layer-step [-o OUTPUT] [--doc PCBDOC] [--layer LAYER] [--thickness-mm MM] [--z-mm MM] [--outline-only] [--no-board-outline] [--no-board-cutouts] [--no-hole-cuts] [--config PATH] [--init-config] [--force-config] [file]",
        rust_cli_notes="Both Python `kcr pcb-layer-step` and the standalone native Rust `k3 pcb-layer-step` binary emit self-contained ISO 10303-21 Micro-STEP directly from `FabView` with zero Geometer or OpenCASCADE dependency.",
        examples=(
            "# Export a top-copper Micro-STEP alignment model (zero external geometry kernel)\nkcr pcb-layer-step board.kicad_pcb --layer F.Cu -o output/step",
            "# Export a bottom-copper alignment model\nkcr pcb-layer-step board.kicad_pcb --layer B.Cu -o output/step",
        ),
        related=(("kcr fab", "fab.md"), ("FabView & Writers", "../../fab.md")),
    ),
    "pcb-svg": CommandMeta(
        category="PCB Visualization & Design Review",
        guide_link=("Rendering & Design Review: kcr pcb-svg", "../rendering.md"),
        config_file="`pcb.svg.config` (`kicad_cruncher.pcb_svg.config.a0`; inherits sibling `fab.jsonc` in Python `kcr`)",
        rust_cli_usage="k3 pcb-svg [-o OUTPUT] [--config PATH] [--doc BOARD] [--views NAMES] [--layers LAYERS] [--scale SCALE] [--size-unit UNIT] [--clean-output] [--embedded-only] [--workers N] [--cache-dir PATH | --no-cache] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary on top of `kicad-monkey-fab` (`FabViewData`). Both Python `kcr pcb-svg` and native Rust `k3 pcb-svg` resolve embedded `kicad-embed://` STEP models first and fall back to external STEP libraries via KiCad preferences/env vars (disable fallback with `--embedded-only` or `KCR_EMBEDDED_MODELS_ONLY=1`).",
        examples=(
            "# Render configured top/bottom assembly views\nkcr pcb-svg board.kicad_pcb -o output/pcb-svg",
            "# Render selected layers including FabView virtual layers\nkcr pcb-svg board.kicad_pcb --layers F.Cu,DIODES_TOP,PAD_LABELS_TOP --views layers -o output/pcb-svg",
            "# Enforce strict embedded-only 3D models (portable CI mode)\nkcr pcb-svg board.kicad_pcb --embedded-only -o output/pcb-svg",
            "# Native Rust binary invocation\nk3 pcb-svg board.kicad_pcb -o output/pcb-svg",
        ),
        related=(
            ("Virtual Fab Layers", "../../virtual_layers.md"),
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("kcr toon", "toon.md"),
            ("Rust Workspace", "../../rust_api.md"),
        ),
    ),
    "toon": CommandMeta(
        category="PCB Visualization & Design Review",
        guide_link=("Rendering & Design Review: kcr toon", "../rendering.md"),
        config_file="`pcb.svg.config` / `toon.config` (Toon shaded preset)",
        rust_cli_usage="k3 toon [-o OUTPUT] [--doc BOARD] [--side {top,bottom,both}] [--assembly] [--footprint REF] [--variant NAME | --all-variants] [--theme THEME | --soldermask-color #RRGGBB] [--embedded-only] [--config PATH] [--write-config PATH] [--workers N] [--cache-dir PATH | --no-cache] [--timings PATH] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary on top of `kicad-monkey-fab` (`FabViewData`) with solder-mask themes (`saved`, `white`, `black`, `blue`, `red`, `purple`, `yellow`, `green`), variant DNP filtering, and persistent caching. Both Python `kcr toon` and Rust `k3 toon` resolve embedded `kicad-embed://` STEP models first and automatically fall back to external STEP models (and `.wrl` -> `.step`/`.stp` siblings) via KiCad preferences/env vars unless `--embedded-only` or `KCR_EMBEDDED_MODELS_ONLY=1` is set.",
        examples=(
            "# Render shaded top and bottom illustrated PCB SVGs\nkcr toon board.kicad_pcb -o output/toon",
            "# Render top view with a green solder-mask theme and assembly designators\nk3 toon board.kicad_pcb --side top --theme green --assembly -o output/toon",
            "# Strict embedded-only mode (for CI portability checks)\nkcr toon board.kicad_pcb --embedded-only -o output/toon",
        ),
        related=(
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("kcr pcb-svg", "pcb-svg.md"),
            ("Virtual Fab Layers", "../../virtual_layers.md"),
            ("Rust Workspace", "../../rust_api.md"),
        ),
    ),
    "design": CommandMeta(
        category="PCB Visualization & Design Review",
        guide_link=("Rendering & Design Review: kcr design", "../rendering.md"),
        rust_cli_usage="k3 design [-o OUTPUT] [--variant NAME] [--doc BOARD] [--include-source-docs] [--no-indexes] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary (aliases `design-review`, `dr`). Produces deterministic schematic SVGs, compiled schematic graph, enriched PCB copper SVGs, netlists, manifest, and README.",
        examples=(
            "# Generate a complete design review bundle from a KiCad project\nkcr design project.kicad_pro -o output/design",
            "# Native Rust binary shorthand\nk3 dr project.kicad_pro -o output/design",
        ),
        related=(
            ("Rendering & Design Review", "../rendering.md"),
            ("Format Contracts & TypeSpec", "../../format_contracts/index.md"),
            ("Rust Workspace", "../../rust_api.md"),
        ),
    ),
    "project": CommandMeta(
        category="Projects, Libraries & Assets",
        guide_link=("Projects, Variants & Design", "../../project.md"),
        examples=(
            "# Scaffold a new KiCad project\nkcr project create my_board -o projects/my_board",
        ),
        related=(("kcr health", "health.md"), ("kcr project-lib", "project-lib.md")),
    ),
    "project-lib": CommandMeta(
        category="Projects, Libraries & Assets",
        guide_link=("Projects, Variants & Design", "../../project.md"),
        examples=(
            "# Extract project-local libraries with embedded STEP models and relink references\nkcr project-lib project.kicad_pro --relink-sources",
            "# Also embed resolved external STEP models directly into the project's .kicad_pcb\nkcr project-lib project.kicad_pro --relink-sources --embed-board-models",
        ),
        related=(
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("kcr pcb", "pcb.md"),
            ("kcr health", "health.md"),
            ("kcr project", "project.md"),
            ("kcr lib-extract", "lib-extract.md"),
        ),
    ),
    "health": CommandMeta(
        category="Projects, Libraries & Assets",
        examples=(
            "# Audit embedded vs external STEP/STP references and missing payloads\nkcr health project.kicad_pro --fail-on-issues",
            "# Fail if any board/footprint model is still external instead of kicad-embed://\nkcr health project.kicad_pro --require-embedded --fail-on-issues",
        ),
        related=(
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("kcr pcb", "pcb.md"),
            ("kcr project-lib", "project-lib.md"),
            ("kcr megamaid", "megamaid.md"),
            ("kcr project", "project.md"),
        ),
    ),
    "megamaid": CommandMeta(
        category="Projects, Libraries & Assets",
        examples=(
            "# Build a non-destructive project dissection bundle (libraries, models, SVGs, netlists)\nkcr megamaid project.kicad_pro -o output/megamaid",
        ),
        related=(
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("kcr health", "health.md"),
            ("kcr project-lib", "project-lib.md"),
        ),
    ),
    "lib-extract": CommandMeta(
        category="Projects, Libraries & Assets",
        examples=(
            "# Extract embedded symbols/footprints from a project into local libraries\nkcr lib-extract project.kicad_pro -o output/libs",
        ),
        related=(
            ("kcr project-lib", "project-lib.md"),
            ("Schematics & Symbol Libraries", "../../schematic.md"),
        ),
    ),
    "pcb": CommandMeta(
        category="Projects, Libraries & Assets",
        guide_link=("KiCadPcb & Board Model", "../../pcb.md"),
        examples=(
            "# Preview PCB cleanup rules without modifying the board\nkcr pcb clean --dry-run board.kicad_pcb",
            "# Preview which external STEP 3D models would be embedded natively (KiCad 10.0.8 format)\nkcr pcb embed-models board.kicad_pcb --dry-run",
            "# Embed all resolved external STEP models at deduplicated board scope (and sync local .pretty footprints)\nkcr pcb embed-models board.kicad_pcb --apply --update-project-library --backup",
            "# Embed only specific reference designators\nkcr pcb embed-models board.kicad_pcb --apply --refs U1 U2",
            "# Re-encode legacy embedded STEP payloads in KiCad 10.0.8 native format and prune orphans\nkcr pcb embed-models board.kicad_pcb --re-embed --prune-unused",
        ),
        related=(("KiCadPcb Guide", "../../pcb.md"), ("kcr kicad", "kicad.md"), ("kcr fab", "fab.md")),
    ),
    "kicad": CommandMeta(
        category="KiCad Environment & Utilities",
        examples=(
            "# List locally discovered KiCad installations and executables\nkcr kicad installs",
            "# Inspect resolved KiCad 3D model path variables from kicad_common.json and environment\nkcr kicad prefs",
        ),
        related=(("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"), ("Installation Guide", "../../install.md"), ("kcr version", "version.md")),
    ),
    "daemon": CommandMeta(
        category="KiCad Environment & Utilities",
        extra_note="Experimental local KiCad IPC daemon workflow; core headless CLI commands do not require running the daemon.",
        examples=("# Check local KiCad IPC daemon health\nkcr daemon --health",),
        related=(("kcr plugin", "plugin.md"),),
    ),
    "plugin": CommandMeta(
        category="KiCad Environment & Utilities",
        extra_note="Experimental local KiCad IPC plugin installer paired with `kcr daemon`.",
        examples=("# Inspect local KiCad IPC plugin installation status\nkcr plugin status",),
        related=(("kcr daemon", "daemon.md"),),
    ),
    "version": CommandMeta(
        category="KiCad Environment & Utilities",
        rust_cli_usage="k3 version   # or k3 --version / -V",
        rust_cli_notes="Available identically in both the Python `kcr` CLI and the standalone native Rust `k3` binary.",
        examples=("# Print kicad-cruncher and kicad-monkey version info\nkcr version",),
        related=(("Rust Workspace", "../../rust_api.md"), ("Installation Guide", "../../install.md")),
    ),
}


def _find_subparsers_action(
    parser: argparse.ArgumentParser,
) -> argparse._SubParsersAction[argparse.ArgumentParser] | None:
    for action in parser._actions:
        if isinstance(action, argparse._SubParsersAction):
            return action
    return None


def _canonical_commands(
    sub_action: argparse._SubParsersAction[argparse.ArgumentParser],
) -> tuple[dict[str, argparse.ArgumentParser], dict[str, tuple[str, ...]]]:
    by_id: dict[int, tuple[str, argparse.ArgumentParser, list[str]]] = {}
    for name, sub in sub_action.choices.items():
        pid = id(sub)
        if pid not in by_id:
            by_id[pid] = (name, sub, [])
        else:
            by_id[pid][2].append(name)
    parsers: dict[str, argparse.ArgumentParser] = {}
    aliases: dict[str, tuple[str, ...]] = {}
    for canon, sub, alias_list in by_id.values():
        parsers[canon] = sub
        aliases[canon] = tuple(alias_list)
    return parsers, aliases


def _clean_help(text: str | None) -> str:
    if not text or text == argparse.SUPPRESS:
        return ""
    return re.sub(r"\s+", " ", text).strip()


def _format_actions_table(
    parser: argparse.ArgumentParser, *, heading_prefix: str = "##"
) -> list[str]:
    pos_rows: list[tuple[str, str]] = []
    opt_rows: list[tuple[str, str]] = []
    for action in parser._actions:
        if isinstance(action, (argparse._HelpAction, argparse._SubParsersAction)):
            continue
        if action.help == argparse.SUPPRESS:
            continue
        help_text = _clean_help(action.help).replace("|", "\\|")
        if action.option_strings:
            flags = ", ".join(f"`{f}`" for f in action.option_strings)
            if action.nargs != 0 and action.metavar != "":
                mv = action.metavar or (action.dest.upper() if action.dest else "VAL")
                if isinstance(mv, tuple):
                    mv = " ".join(mv)
                flags = f"{flags} `{mv}`"
            opt_rows.append((flags, help_text))
        else:
            label = f"`{action.metavar or action.dest}`"
            pos_rows.append((label, help_text))

    lines: list[str] = []
    if pos_rows:
        lines.extend(
            [f"{heading_prefix} Positional Arguments", "", "| Argument | Description |", "| --- | --- |"]
        )
        for arg, desc in pos_rows:
            lines.append(f"| {arg} | {desc} |")
        lines.append("")
    if opt_rows:
        lines.extend([f"{heading_prefix} Options", "", "| Flag | Description |", "| --- | --- |"])
        for flag, desc in opt_rows:
            lines.append(f"| {flag} | {desc} |")
        lines.append("")
    return lines


def _render_command_page(
    name: str,
    parser: argparse.ArgumentParser,
    aliases: tuple[str, ...],
) -> str:
    meta = COMMAND_META.get(name, CommandMeta(category="General"))
    desc = _clean_help(parser.description) or re.sub(
        r"\bkicad-cruncher\b", "kcr", _clean_help(parser.format_usage())
    )
    runtime_badge = (
        "Python `kcr` + Native Rust `k3`"
        if meta.rust_cli_usage
        else "Python `kcr`"
    )
    lines = [
        f"# `kcr {name}`",
        "",
        desc,
        "",
        f"**Runtime:** {runtime_badge}",
        "",
    ]
    if aliases:
        alias_str = ", ".join(f"`kcr {a}`" for a in aliases)
        lines.extend([f"**Aliases:** {alias_str}", ""])
    if meta.config_file:
        lines.extend([f"**Configuration:** {meta.config_file}", ""])
    if meta.guide_link:
        lines.extend([f"**Guide:** [{meta.guide_link[0]}]({meta.guide_link[1]})", ""])
    if meta.extra_note:
        lines.extend([f"> [!NOTE] {meta.extra_note}", ""])

    usage = parser.format_usage().replace("usage: ", "").strip()
    usage = re.sub(r"\bkicad-cruncher\b", "kcr", usage)
    lines.extend(["## Usage", "", "```sh", usage, "```", ""])

    if meta.rust_cli_usage:
        lines.extend(
            [
                "## Native Rust CLI Equivalent (`k3`)",
                "",
                meta.rust_cli_notes or "",
                "",
                "```sh",
                meta.rust_cli_usage,
                "```",
                "",
            ]
        )

    lines.extend(_format_actions_table(parser))

    sub_action = _find_subparsers_action(parser)
    if sub_action is not None:
        sub_parsers, _ = _canonical_commands(sub_action)
        if sub_parsers:
            lines.extend(["## Subcommands", "", "| Subcommand | Description |", "| --- | --- |"])
            for sname, sp in sorted(sub_parsers.items()):
                sdesc = _clean_help(sp.description) or re.sub(
                    r"\bkicad-cruncher\b", "kcr", _clean_help(sp.format_usage())
                )
                lines.append(f"| `kcr {name} {sname}` | {sdesc.replace('|', '\\\\|')} |")
            lines.append("")
            for sname, sp in sorted(sub_parsers.items()):
                sdesc = _clean_help(sp.description)
                susage = sp.format_usage().replace("usage: ", "").strip()
                susage = re.sub(r"\bkicad-cruncher\b", "kcr", susage)
                lines.extend([f"### `kcr {name} {sname}`", ""])
                if sdesc:
                    lines.extend([sdesc, ""])
                lines.extend(["```sh", susage, "```", ""])
                lines.extend(_format_actions_table(sp, heading_prefix="####"))

    if meta.examples:
        lines.extend(["## Examples", ""])
        for ex in meta.examples:
            lines.extend(["```sh", ex, "```", ""])

    if meta.related:
        lines.extend(["## Related", ""])
        for label, href in meta.related:
            lines.append(f"- [{label}]({href})")
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def _render_index_page(
    parsers: dict[str, argparse.ArgumentParser],
    aliases: dict[str, tuple[str, ...]],
) -> str:
    lines = [
        "# `kcr` Full Command Reference",
        "",
        "Complete one-page-per-command reference generated directly from `kicad_cruncher._cli.build_parser()`. "
        "Both `kicad-cruncher` and `kcr` invoke the same Python CLI; commands marked **Python + Rust** also ship in the standalone native Rust `k3` binary.",
        "",
    ]
    emitted: set[str] = set()
    for heading, intro, names in CATEGORIES:
        present = [n for n in names if n in parsers]
        if not present:
            continue
        lines.extend(
            [
                f"## {heading}",
                "",
                intro,
                "",
                "| Command | Aliases | Runtime | Summary |",
                "| --- | --- | --- | --- |",
            ]
        )
        for n in present:
            emitted.add(n)
            al = ", ".join(f"`{a}`" for a in aliases.get(n, ())) or "—"
            meta = COMMAND_META.get(n)
            rt = "Python + Rust" if (meta and meta.rust_cli_usage) else "Python"
            summary = _clean_help(parsers[n].description) or "—"
            if len(summary) > 120:
                summary = summary[:117].rstrip() + "..."
            lines.append(
                f"| [`kcr {n}`](commands/{n}.md) | {al} | {rt} | {summary.replace('|', '\\\\|')} |"
            )
        lines.append("")

    remaining = sorted(n for n in parsers if n not in emitted)
    if remaining:
        lines.extend(
            [
                "## Other Commands",
                "",
                "| Command | Aliases | Runtime | Summary |",
                "| --- | --- | --- | --- |",
            ]
        )
        for n in remaining:
            al = ", ".join(f"`{a}`" for a in aliases.get(n, ())) or "—"
            summary = _clean_help(parsers[n].description) or "—"
            lines.append(f"| [`kcr {n}`](commands/{n}.md) | {al} | Python | {summary.replace('|', '\\\\|')} |")
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def generate(public_release_root: Path, *, check: bool = False) -> int:
    for root in (public_release_root, public_release_root.parent):
        cruncher_py = root / "packages" / "kicad_cruncher" / "src" / "py"
        monkey_py = root / "src" / "py"
        for p in (cruncher_py, monkey_py):
            if p.is_dir() and str(p) not in sys.path:
                sys.path.insert(0, str(p))

    from kicad_cruncher._cli import build_parser

    root_parser = build_parser()
    sub_action = _find_subparsers_action(root_parser)
    if sub_action is None:
        raise RuntimeError("No subparsers found on kicad_cruncher._cli.build_parser()")

    parsers, aliases = _canonical_commands(sub_action)
    cli_dir = public_release_root / "docs" / "cli"
    cmds_dir = cli_dir / "commands"

    expected: dict[Path, str] = {
        cli_dir / "commands.md": _render_index_page(parsers, aliases),
    }
    for name, sp in sorted(parsers.items()):
        expected[cmds_dir / f"{name}.md"] = _render_command_page(
            name, sp, aliases.get(name, ())
        )

    if check:
        drift: list[str] = []
        for path, content in expected.items():
            if not path.is_file() or path.read_text(encoding="utf-8") != content:
                drift.append(str(path.relative_to(public_release_root)))
        if drift:
            print("CLI docs out of date:", ", ".join(drift), file=sys.stderr)
            return 1
        print(f"CLI docs up to date ({len(parsers)} commands).")
        return 0

    cmds_dir.mkdir(parents=True, exist_ok=True)
    for existing in cmds_dir.glob("*.md"):
        if existing not in expected:
            existing.unlink()
    for path, content in expected.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8", newline="\n")
    print(f"Generated CLI docs for {len(parsers)} commands in {cli_dir}")
    return 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Generate kcr CLI reference Markdown docs.")
    ap.add_argument("--check", action="store_true", help="Fail if generated docs differ on disk.")
    args = ap.parse_args(argv)
    pr_root = Path(__file__).resolve().parents[1]
    return generate(pr_root, check=args.check)


if __name__ == "__main__":
    raise SystemExit(main())
