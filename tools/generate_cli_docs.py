"""Generate per-command CLI Markdown reference pages from live kicad-cruncher argparse.

Hand-authored narrative, configuration references, and conflict/precedence guides live in
``docs/cli/command_notes/<cmd>.md`` and are spliced deterministically into each generated
page so prose stays rich while argparse flags stay 100% drift-free.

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

# All core and desktop workstation CLI commands are included in the public reference.
EXCLUDED_COMMANDS: frozenset[str] = frozenset()


@dataclass(frozen=True)
class CommandMeta:
    category: str
    summary: str | None = None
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
        "Analytic Gerber X2/X1, Excellon NC drill, IPC-2581B, virtual documentation baking, BOM, PnP, JLCPCB, alignment Micro-STEP, and full 3D board STEP/GLB.",
        ("fab", "vdoc", "bom", "pnp", "jlc", "pcb-layer-step", "step", "glb"),
    ),
    (
        "PCB Visualization & Design Review",
        "Configured PCB SVG views, shaded Toon renders, and structured design review bundles (available in both Python `kcr` and native Rust `k3`).",
        ("pcb-svg", "toon", "design"),
    ),
    (
        "Projects, Libraries & Assets",
        "Project scaffolding, health checks, local library relinking, asset extraction, 3D model embedding, PCB/schematic co-design, and variants.",
        ("project", "project-lib", "health", "megamaid", "lib-extract", "pcb", "sch", "variant"),
    ),
    (
        "KiCad Environment, Plugin & Utilities",
        "Local KiCad installation inspection, IPC plugin installation, floating Control Panel daemon, preference discovery, and version reporting.",
        ("plugin", "daemon", "kicad", "version"),
    ),
)

COMMAND_META: dict[str, CommandMeta] = {
    "fab": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs: kcr fab", "../fab.md"),
        config_file="`fab.jsonc` (`kicad_cruncher.fab_config.a0`, auto-created beside the board unless `--dry-run`)",
        rust_cli_usage="k3 fab [--doc PCBDOC] [--config CONFIG] [--init-config] [--force-config] [-o OUTPUT] [--stem STEM] [--variant VARIANT] [--all] [--gerbers | --no-gerbers] [--drill | --no-drill] [--ipc2581] [--svg] [--layer-svgs] [--pnp] [--bom] [--micro-step] [--virtual-layers LIST | --no-virtual-layers] [--bake] [--force-bake] [--dry-run] [--aux-origin] [--no-silk] [--x1] [file]",
        rust_cli_notes="Implemented natively in the standalone `k3` Rust binary (`kicad-cruncher-cli`) on top of `kicad-monkey-fab` (`FabViewData`). See the [Native Rust CLI (`k3`) Guide](../k3.md) for flag-level differences (such as `k3`'s separate `--drill`/`--no-drill` toggles).",
        examples=(
            "# Generate a starter commented fab.jsonc template\nkcr fab --init-config --config fab.jsonc",
            "# Write Gerber X2 + Excellon NC drill + enabled virtual fab layers\nkcr fab board.kicad_pcb -o output/fab",
            "# Emit IPC-2581B, Pick-and-Place, BOM, and Micro-STEP\nkcr fab board.kicad_pcb --ipc2581 --pnp --bom --micro-step -o output/fab",
            "# Alias shorthands\nkcr gerbz board.kicad_pcb -o output/gerbers\nkcr ipc2581 board.kicad_pcb -o output/ipc2581",
        ),
        related=(
            ("FabView & Writers Guide", "../../fab.md"),
            ("Virtual Fab Layers", "../../virtual_layers.md"),
            ("Native Rust CLI (k3)", "../k3.md"),
            ("kcr vdoc", "vdoc.md"),
            ("Rust Workspace", "../../rust/index.md"),
        ),
    ),
    "vdoc": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs: kcr vdoc", "../fab.md"),
        config_file="`<stem>.vdoc.jsonc` or `vdoc.jsonc` (`kicad_cruncher.vdoc_config.a0`; inherits sibling `fab.jsonc`)",
        rust_cli_usage="k3 vdoc [--doc PCBDOC] [--config CONFIG] [--init-config] [--force-config] [--preset {user-only,fab-outlines,fab}] [--layers LAYERS] [--fab-only | --outlines-only] [--map MAP] [--variant VARIANT] [--clean | --no-clean] [--clean-only] [--no-rename-layers] [--no-clear] [--clear-only] [--force] [--no-backup] [--dry-run] [--filter GLOB] [--embedded-only] [--model-search-dir DIR] [--ref REF] [--diode-type TYPE] [--cathode-pad PAD] [--anode-pad PAD] [--positive-pad PAD] [--negative-pad PAD] [--pin1-pad PAD] [--json] [-o OUTPUT] [file]",
        rust_cli_notes="Implemented natively in `k3` on top of `kicad-monkey-fab` across boards (`.kicad_pcb`), standalone footprints (`.kicad_mod`), and footprint libraries (`.pretty`). Live IPC (`--live`/`--reload`), `--stamp-params`, and `.kcr/cache` options remain Python `kcr`-only. See the [Native Rust CLI (`k3`) Guide](../k3.md).",
        examples=(
            "# Create a starter vdoc.jsonc (default 'user_only' preset across User.1..User.9 + shared clean enabled)\nkcr vdoc --init-config --config vdoc.jsonc",
            "# Preview cleanup and virtual-layer baking without modifying the board\nkcr vdoc board.kicad_pcb --dry-run",
            "# Default 'user_only' preset: clean F.Fab/B.Fab/User.* and bake all 15 layers onto named User.1..User.9 pairs\nkcr vdoc board.kicad_pcb -o baked.kicad_pcb",
            "# Live KiCad IPC reload: save, clean, bake named User.1..User.9 layers, stamp hidden virtual params, and reload\nkcr vdoc --live --reload --stamp-params",
            "# Put outlines on F.Fab/B.Fab and push designators onto User.6/User.7\nkcr vdoc board.kicad_pcb --preset fab-outlines -o baked.kicad_pcb",
            "# Combine outlines and designators on F.Fab/B.Fab\nkcr vdoc board.kicad_pcb --preset fab -o baked.kicad_pcb",
            "# Bake assembly outlines + diode/passive/pin1 symbols into a .pretty library (or --fab-only for outlines only)\nkcr vdoc MyParts.pretty -o MyParts_vdoc.pretty\nkcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty",
            "# Run only the shared documentation-layer cleanup without baking\nkcr vdoc board.kicad_pcb --clean-only",
            "# Clear previously baked Virtual_* groups (boards only)\nkcr vdoc board.kicad_pcb --clear-only",
        ),
        related=(
            ("Virtual Fab Layers Guide", "../../virtual_layers.md"),
            ("KiCad IPC Plugin & Control Panel", "../../plugin.md"),
            ("kcr fab", "fab.md"),
            ("kcr pcb", "pcb.md"),
            ("Native Rust CLI (k3)", "../k3.md"),
            ("Rust Workspace", "../../rust/index.md"),
        ),
    ),
    "bom": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs", "../fab.md"),
        config_file="`./bom.config` in the current working directory (`kicad_cruncher.bom.config.a0`, auto-created in config mode when `--format` is omitted)",
        rust_cli_usage="k3 bom [-o OUTPUT] [--format {csv,grouped-csv,jlc-csv,json,raw-json,grouped-json,generic-json,legacy-json}] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]",
        rust_cli_notes="Implemented natively in `k3` for CSV, grouped CSV, JLC CSV, and JSON formats; Python `kcr bom` additionally writes formatted `.xlsx` spreadsheets and applies `bom.config` templates and field mappings.",
        examples=(
            "# Config mode (uses or creates ./bom.config; writes raw-json + grouped-xlsx by default)\nkcr bom project.kicad_pro -o output",
            "# Single-format legacy mode (does not auto-create bom.config)\nkcr bom project.kicad_pro --format grouped-csv -o output/bom",
            "# Export BOM for a specific assembly variant\nkcr bom project.kicad_pro --variant Proto -o output",
        ),
        related=(("kcr pnp", "pnp.md"), ("kcr jlc", "jlc.md"), ("kcr fab", "fab.md"), ("Native Rust CLI (k3) Parity", "../k3.md")),
    ),
    "pnp": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs", "../fab.md"),
        config_file="Optional `./bom.config` in the current working directory (`kicad_cruncher.bom.config.a0`, never auto-created)",
        rust_cli_usage="k3 pnp [-o OUTPUT] [--format {csv,json,jlc-cpl}] [--units {mm,mils}] [--position-mode {component-center}] [--exclude-no-bom] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]",
        rust_cli_notes="Implemented natively in `k3` for CSV, JSON, and JLC CPL centroid exports (`mm`/`mils` and variants).",
        examples=(
            "# Export Pick-and-Place CSV from a board or project\nkcr pnp board.kicad_pcb -o output/pnp",
            "# Export PnP in mils for a named variant, excluding No-BOM parts\nkcr pnp project.kicad_pro --units mils --exclude-no-bom --variant Proto -o output/pnp",
        ),
        related=(("kcr bom", "bom.md"), ("kcr jlc", "jlc.md"), ("kcr fab", "fab.md"), ("Native Rust CLI (k3) Parity", "../k3.md")),
    ),
    "jlc": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs", "../fab.md"),
        config_file="Optional `./bom.config` in the current working directory (`kicad_cruncher.bom.config.a0`, never auto-created)",
        rust_cli_usage="k3 jlc [-o OUTPUT] [--units {mm}] [--position-mode {component-center}] [--exclude-no-bom] [--gerbers] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]",
        rust_cli_notes="Implemented natively in `k3` for JLCPCB BOM CSV, CPL CSV, and optional Gerbers + NC Drill; Python `kcr jlc` writes `.xlsx` workbooks (`jlc-xlsx` + `jlc-cpl-xlsx`).",
        examples=(
            "# Export JLCPCB-formatted BOM and CPL workbooks (units must be mm)\nkcr jlc project.kicad_pro -o output",
            "# Export JLCPCB workbooks for every assembly variant\nkcr jlc project.kicad_pro --all-variants -o output",
        ),
        related=(("kcr bom", "bom.md"), ("kcr pnp", "pnp.md"), ("kcr fab", "fab.md"), ("Native Rust CLI (k3) Parity", "../k3.md")),
    ),
    "pcb-layer-step": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs: kcr pcb-layer-step", "../fab.md"),
        config_file="`<input_dir>/pcb-layer-step.jsonc` (`kicad_cruncher.pcb_layer_step.config.a0`, auto-created if missing)",
        rust_cli_usage="k3 pcb-layer-step [-o OUTPUT] [--doc PCBDOC] [--layer LAYER] [--thickness-mm MM] [--z-mm MM] [--outline-only] [--no-board-outline] [--no-board-cutouts] [--no-hole-cuts] [--config PATH] [--init-config] [--force-config] [file]",
        rust_cli_notes="Both Python `kcr pcb-layer-step` and native Rust `k3 pcb-layer-step` emit self-contained ISO 10303-21 Micro-STEP directly from `FabView` with zero Geometer or OpenCASCADE dependency.",
        examples=(
            "# Export a top-copper Micro-STEP alignment model\nkcr pcb-layer-step board.kicad_pcb --layer F.Cu -o output/step",
            "# Export a bottom-copper alignment model with custom thickness\nkcr pcb-layer-step board.kicad_pcb --layer B.Cu --thickness-mm 0.035 -o output/step",
        ),
        related=(("kcr fab", "fab.md"), ("kcr step", "step.md"), ("kcr glb", "glb.md"), ("FabView & Writers", "../../fab.md"), ("Native Rust CLI (k3) Parity", "../k3.md")),
    ),
    "step": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs: kcr step", "../fab.md"),
        config_file="`board-3d.jsonc` beside the input (`kicad_cruncher.board_3d.config.a0`, created on demand with `--write-config`)",
        rust_cli_usage="k3 step [-o OUTPUT] [--doc BOARD] [--config PATH] [--write-config PATH] [--mask-color #RRGGBB] [--mask-opacity FLOAT] [--drills {cut,none}] [--via-barrels | --no-via-barrels] [--no-outer-copper] [--inner-copper | --no-inner-copper] [--no-component-copper] [--no-board-copper] [--no-copper-polygons] [--no-silkscreen] [--designators | --no-designators] [--no-footprint-graphics] [--no-board-graphics] [--no-component-models] [--exclude-component-model PATTERN] [--embedded-only] [--step-schema {ap214,ap242}] [--no-color] [file]",
        rust_cli_notes="Implemented natively in `k3` on top of `kicad-monkey-fab`, `geometer-micro-step`, and Geometer `2026.12.9` (`step-assembly`). Bare boards write Micro-STEP directly without launching `geometer`. `--variant` DNP filtering is currently Python `kcr`-only. See the [Native Rust CLI (`k3`) Guide](../k3.md).",
        examples=(
            "# Export a populated KiCad PCB to an AP242 STEP assembly (inner copper, designators, and via barrels off by default)\nkcr step board.kicad_pcb -o output/step",
            "# Write a commented starter board-3d.jsonc configuration file\nkcr step --write-config board-3d.jsonc",
            "# Include internal copper and printed designators, and exclude mechanical shield models\nkcr step board.kicad_pcb --inner-copper --designators --exclude-component-model \"SH*\" -o output/step",
            "# Strict embedded-only mode (resolve only kicad-embed:// STEP payloads)\nkcr step board.kicad_pcb --embedded-only -o output/step",
        ),
        related=(
            ("kcr glb", "glb.md"),
            ("kcr pcb-layer-step", "pcb-layer-step.md"),
            ("kcr toon", "toon.md"),
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("Native Rust CLI (k3)", "../k3.md"),
        ),
    ),
    "glb": CommandMeta(
        category="Fabrication & Manufacturing Outputs",
        guide_link=("Fabrication & Outputs: kcr glb", "../fab.md"),
        config_file="`board-3d.jsonc` beside the input (`kicad_cruncher.board_3d.config.a0`, created on demand with `--write-config`)",
        rust_cli_usage="k3 glb [-o OUTPUT] [--doc BOARD] [--config PATH] [--write-config PATH] [--mask-color #RRGGBB] [--mask-opacity FLOAT] [--drills {cut,none}] [--via-barrels | --no-via-barrels] [--no-outer-copper] [--inner-copper | --no-inner-copper] [--no-component-copper] [--no-board-copper] [--no-copper-polygons] [--no-silkscreen] [--designators | --no-designators] [--no-footprint-graphics] [--no-board-graphics] [--no-component-models] [--exclude-component-model PATTERN] [--embedded-only] [--compression {plain,draco}] [--surface-mode {texture,geometry}] [--texture-ppm FLOAT | --texture-ppi FLOAT] [--texture-max-size N] [--metadata {minimal,component}] [--html | --no-html] [--no-color] [file]",
        rust_cli_notes="Implemented natively in `k3` on top of `kicad-monkey-fab` and Geometer `2026.12.9` (`glb-assembly`, C++ 2D face-texture rasterizer, and Google Draco). Supports `--html` standalone Three.js viewer generation and texture density controls (`--texture-ppm` / `--texture-ppi` / `--texture-max-size`). `--variant` DNP filtering is currently Python `kcr`-only. See the [Native Rust CLI (`k3`) Guide](../k3.md).",
        examples=(
            "# Export a populated KiCad PCB to textured binary glTF 2.0 (.glb)\nkcr glb board.kicad_pcb -o output/glb",
            "# Export Draco-compressed GLB alongside a standalone embedded Three.js HTML viewer\nkcr glb board.kicad_pcb --compression draco --html -o output/glb",
            "# Raise baked face texture density to 80 px/mm (up to 4096 px)\nkcr glb board.kicad_pcb --texture-ppm 80 --texture-max-size 4096 -o output/glb",
            "# Export triangulated copper/silkscreen geometry instead of baked face textures\nkcr glb board.kicad_pcb --surface-mode geometry --inner-copper -o output/glb",
        ),
        related=(
            ("kcr step", "step.md"),
            ("kcr toon", "toon.md"),
            ("kcr pcb-svg", "pcb-svg.md"),
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("Native Rust CLI (k3)", "../k3.md"),
        ),
    ),
    "pcb-svg": CommandMeta(
        category="PCB Visualization & Design Review",
        guide_link=("Rendering & Design Review: kcr pcb-svg", "../rendering.md"),
        config_file="`<stem>.pcb.svg.config` or `pcb.svg.config` (`kicad_cruncher.pcb_svg.config.a0`, auto-created with generated `components`; inherits sibling `fab.jsonc` in Python `kcr`)",
        rust_cli_usage="k3 pcb-svg [-o OUTPUT] [--config PATH] [--doc BOARD] [--views NAMES] [--layers LAYERS] [--scale SCALE] [--size-unit UNIT] [--clean-output] [--embedded-only] [--workers N] [--cache-dir PATH | --no-cache] [file]",
        rust_cli_notes="Implemented natively in `k3` on top of `kicad-monkey-fab` (`FabViewData`). Both Python `kcr pcb-svg` and Rust `k3 pcb-svg` use Geometer `2026.12.9` C0 chained paths with circular arcs by default (configurable via `styles.assembly_hlr` and `styles.illustration` `line_mode` / `arc_tolerance_mm`), share `.kcr/cache/<product>/c0/`, and resolve embedded `kicad-embed://` STEP models first before external STEP libraries unless `--embedded-only` or `KCR_EMBEDDED_MODELS_ONLY=1` is set.",
        examples=(
            "# Render configured top/bottom assembly views\nkcr pcb-svg board.kicad_pcb -o output/pcb-svg",
            "# Render selected layers including FabView virtual layers (note: --views layers enables layer_outputs)\nkcr pcb-svg board.kicad_pcb --layers F.Cu,DIODES_TOP,PAD_LABELS_TOP --views layers -o output/pcb-svg",
            "# Enforce strict embedded-only 3D models (portable CI mode)\nkcr pcb-svg board.kicad_pcb --embedded-only -o output/pcb-svg",
            "# Native Rust binary invocation\nk3 pcb-svg board.kicad_pcb -o output/pcb-svg",
        ),
        related=(
            ("Virtual Fab Layers", "../../virtual_layers.md"),
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("kcr toon", "toon.md"),
            ("Native Rust CLI (k3)", "../k3.md"),
            ("Rust Workspace", "../../rust/index.md"),
        ),
    ),
    "toon": CommandMeta(
        category="PCB Visualization & Design Review",
        guide_link=("Rendering & Design Review: kcr toon", "../rendering.md"),
        config_file="`<board_dir>/toon.config` (`kicad_cruncher.pcb_svg.config.a0` Toon preset, auto-created if missing; inherits sibling `fab.jsonc`)",
        rust_cli_usage="k3 toon [-o OUTPUT] [--doc BOARD] [--side {top,bottom,both}] [--assembly] [--footprint REF] [--variant NAME | --all-variants] [--theme THEME | --soldermask-color #RRGGBB] [--config PATH] [--write-config PATH] [--embedded-only] [--workers N] [--cache-dir PATH | --no-cache] [--timings PATH] [file]",
        rust_cli_notes="Implemented natively in `k3` on top of `kicad-monkey-fab` with solder-mask themes (`saved`, `white`, `black`, `blue`, `red`, `purple`, `yellow`, `green`), Geometer `2026.12.9` C0 chained paths and circular arcs (`line_mode` / `arc_tolerance_mm`), variant DNP filtering, and shared `.kcr/cache/geometer-illustration/c0/` caching.",
        examples=(
            "# Render shaded top and bottom illustrated PCB SVGs\nkcr toon board.kicad_pcb -o output/toon",
            "# Render top view with a green solder-mask theme and assembly designators\nkcr toon board.kicad_pcb --side top --theme green --assembly -o output/toon",
            "# Render a single footprint with board layers dropped\nkcr toon board.kicad_pcb --footprint U1 -o output/toon",
            "# Strict embedded-only mode (for CI portability checks)\nkcr toon board.kicad_pcb --embedded-only -o output/toon",
        ),
        related=(
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("kcr pcb-svg", "pcb-svg.md"),
            ("Virtual Fab Layers", "../../virtual_layers.md"),
            ("Native Rust CLI (k3)", "../k3.md"),
            ("Rust Workspace", "../../rust/index.md"),
        ),
    ),
    "design": CommandMeta(
        category="PCB Visualization & Design Review",
        guide_link=("Rendering & Design Review: kcr design", "../rendering.md"),
        rust_cli_usage="k3 design [-o OUTPUT] [--variant NAME] [--doc BOARD] [--include-source-docs] [--no-indexes] [file]",
        rust_cli_notes="Implemented natively in `k3` (aliases `design-review`, `dr`). Produces reproducible schematic SVGs, compiled schematic graph, enriched PCB copper SVGs, netlists, manifest (`kicad_cruncher.design_review_manifest.d0`), and README.",
        examples=(
            "# Generate a complete design review bundle from a KiCad project\nkcr design project.kicad_pro -o output/design",
            "# Include KiCad source documents and index files\nkcr design project.kicad_pro --include-source-docs -o output/design",
            "# Native Rust binary shorthand\nk3 dr project.kicad_pro -o output/design",
        ),
        related=(
            ("Rendering & Design Review", "../rendering.md"),
            ("Format Contracts & TypeSpec", "../../format_contracts/index.md"),
            ("Native Rust CLI (k3)", "../k3.md"),
            ("Rust Workspace", "../../rust/index.md"),
        ),
    ),
    "project": CommandMeta(
        category="Projects, Libraries & Assets",
        guide_link=("Projects, Variants & Design", "../../project.md"),
        config_file="Explicit `--config <FILE.jsonc>` only (no auto-discovery; `--emit-config` writes `project-create.jsonc`)",
        examples=(
            "# Emit a commented starter JSONC config and exit\nkcr project create --emit-config project-create.jsonc",
            "# Scaffold a new KiCad project from CLI flags\nkcr project create --name my_board --dir projects/my_board",
            "# Scaffold from a JSONC config (ignores CLI overrides)\nkcr project create --config project-create.jsonc",
        ),
        related=(("Projects, Variants & Design", "../../project.md"), ("kcr health", "health.md"), ("kcr project-lib", "project-lib.md")),
    ),
    "project-lib": CommandMeta(
        category="Projects, Libraries & Assets",
        guide_link=("Projects, Variants & Design", "../../project.md"),
        examples=(
            "# Preview source relinking without modifying project files\nkcr project-lib project.kicad_pro --relink-dry-run",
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
        config_file="Explicit `--config <FILE>` (`pcb.clean.config`, `kicad_cruncher.pcb.clean.config.a0`) for `pcb clean`; installed KiCad prefs for `pcb embed-models`",
        examples=(
            "# Preview PCB cleanup rules without modifying the board (dry-run is default for pcb clean)\nkcr pcb clean --dry-run board.kicad_pcb",
            "# Write a starter pcb.clean.config JSONC template\nkcr pcb clean --write-config pcb.clean.config",
            "# Preview which external STEP 3D models would be embedded natively (KiCad 10.0.8 format)\nkcr pcb embed-models board.kicad_pcb --dry-run",
            "# Embed all resolved external STEP models at deduplicated board scope (and sync local .pretty footprints)\nkcr pcb embed-models board.kicad_pcb --apply --update-project-library --backup",
            "# Re-encode legacy embedded STEP payloads in KiCad 10.0.8 native format and prune orphans\nkcr pcb embed-models board.kicad_pcb --re-embed --prune-unused",
        ),
        related=(("KiCadPcb Guide", "../../pcb.md"), ("kcr vdoc", "vdoc.md"), ("kcr kicad", "kicad.md"), ("kcr fab", "fab.md")),
    ),
    "plugin": CommandMeta(
        category="KiCad Environment, Plugin & Utilities",
        guide_link=("KiCad IPC Plugin & Control Panel", "../../plugin.md"),
        examples=(
            "# Install the KiCad Monkey IPC plugin into all detected KiCad installs and enable the IPC API\nkcr plugin install",
            "# Inspect installed plugin state, IPC API enablement, and configured Python interpreter\nkcr plugin status",
            "# Target a specific KiCad version or preview without writing\nkcr plugin install --kicad-version 10.0 --dry-run",
            "# Remove the installed plugin\nkcr plugin uninstall",
        ),
        related=(
            ("KiCad IPC Plugin & Control Panel", "../../plugin.md"),
            ("kcr daemon", "daemon.md"),
            ("kcr vdoc", "vdoc.md"),
            ("kcr pcb", "pcb.md"),
        ),
    ),
    "daemon": CommandMeta(
        category="KiCad Environment, Plugin & Utilities",
        guide_link=("KiCad IPC Plugin & Control Panel", "../../plugin.md"),
        examples=(
            "# Start the local loopback Control Panel daemon (http://127.0.0.1:8765)\nkcr daemon",
            "# Print the daemon health & version JSON without starting a server\nkcr daemon --health",
            "# Bind on a custom local port\nkcr daemon --host 127.0.0.1 --port 8766",
        ),
        related=(
            ("KiCad IPC Plugin & Control Panel", "../../plugin.md"),
            ("kcr plugin", "plugin.md"),
            ("kcr vdoc", "vdoc.md"),
            ("kcr pcb", "pcb.md"),
        ),
    ),
    "kicad": CommandMeta(
        category="KiCad Environment, Plugin & Utilities",
        examples=(
            "# List locally discovered KiCad installations and executables\nkcr kicad installs",
            "# Inspect resolved KiCad 3D model path variables from kicad_common.json and environment\nkcr kicad prefs",
            "# Preview which running KiCad processes would be stopped (dry-run by default)\nkcr kicad stop",
        ),
        related=(
            ("KiCad IPC Plugin & Control Panel", "../../plugin.md"),
            ("Embedding 3D STEP Models", "../../pcb.md#embedding-3d-step-models"),
            ("Installation Guide", "../../install.md"),
            ("kcr version", "version.md"),
        ),
    ),
    "sch": CommandMeta(
        category="Projects, Libraries & Assets",
        examples=(
            "# Preview batch schematic symbol property updates\nkcr sch props project.kicad_pro --refs U1,U2 --set MPN=TPS7A2018PDBVR --dry-run --json",
            "# Apply property updates across schematic sheets (protected by KiCad .lck guard)\nkcr sch props sheet.kicad_sch --refs R1 --set Value=10k --apply",
        ),
        related=(("kcr pcb", "pcb.md"), ("kcr variant", "variant.md"), ("kcr bom", "bom.md")),
    ),
    "variant": CommandMeta(
        category="Projects, Libraries & Assets",
        examples=(
            "# Preview DNP/fitted assembly variant edits\nkcr variant edit board.kicad_pcb --dnp R5,C12 --dry-run --json",
            "# Apply DNP edits to the open KiCad board via verified reload\nkcr variant edit --live --reload --dnp R5 --apply --json",
        ),
        related=(("kcr pcb", "pcb.md"), ("kcr bom", "bom.md"), ("kcr fab", "fab.md")),
    ),
    "version": CommandMeta(
        category="KiCad Environment, Plugin & Utilities",
        rust_cli_usage="k3 version   # or k3 --version / -V",
        rust_cli_notes="Available identically in both the Python `kcr` CLI and the standalone native Rust `k3` binary.",
        examples=("# Print kicad-cruncher and kicad-monkey version info\nkcr version",),
        related=(("Native Rust CLI (k3) Parity", "../k3.md"), ("Rust Workspace", "../../rust/index.md"), ("Installation Guide", "../../install.md")),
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
    *,
    exclude: frozenset[str] = frozenset(),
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
        if canon in exclude:
            continue
        parsers[canon] = sub
        aliases[canon] = tuple(alias_list)
    return parsers, aliases


def _clean_help(text: str | None) -> str:
    if not text or text == argparse.SUPPRESS:
        return ""
    return re.sub(r"\s+", " ", text).strip()


def _format_usage_block(parser: argparse.ArgumentParser) -> str:
    raw = parser.format_usage().replace("usage: ", "").strip()
    raw = re.sub(r"(?<!-)\bkicad-cruncher\b(?!-)", "kcr", raw)
    lines = [re.sub(r"\s+", " ", ln).strip() for ln in raw.splitlines() if ln.strip()]
    if len(lines) <= 1:
        return lines[0] if lines else ""
    return "\n".join([lines[0], *(f"    {ln}" for ln in lines[1:])])


COMMAND_SUMMARIES: dict[str, str] = {
    "fab": "Emit Gerber X2/X1, Excellon NC drill, IPC-2581B, PnP, BOM, Micro-STEP, and 17 virtual fab layers.",
    "vdoc": "Clean documentation layers and bake virtual layers into boards, footprints, or .pretty libraries.",
    "bom": "Generate normalized raw, grouped, and JLCPCB Bills of Materials (CSV, JSON, XLSX) with variant support.",
    "pnp": "Export variant-aware Pick-and-Place centroid tables (CSV, JSON, JLC CPL) in mm or mils.",
    "jlc": "Generate ready-to-upload JLCPCB BOM and CPL workbooks in millimetres.",
    "pcb-layer-step": "Export self-contained ISO 10303-21 Micro-STEP copper and outline alignment models.",
    "step": "Export a populated KiCad PCB to an AP242 or AP214 3D STEP assembly via Geometer.",
    "glb": "Export a populated KiCad PCB to binary glTF 2.0 (plain or Draco, textured or geometry, optional HTML viewer).",
    "pcb-svg": "Render configured multi-layer assembly, diode, and virtual-layer PCB SVGs.",
    "toon": "Render shaded 3D-illustrated PCB Toon SVGs with soldermask themes and optional assembly labels.",
    "design": "Generate reproducible design-review bundles (schematic/PCB SVGs, compiled graph, netlist, manifest).",
    "project": "Scaffold a new KiCad project (`create`) or inspect project text variables (`vars`).",
    "project-lib": "Extract project-local symbol/footprint libraries and optionally relink schematic/board references.",
    "health": "Run a read-only audit of project assets, missing footprints, and embedded vs. external 3D models.",
    "megamaid": "Build a non-destructive project dissection bundle (libraries, models, embedded assets, design review).",
    "lib-extract": "Extract non-power symbols and footprints from a project into clean reusable libraries.",
    "pcb": "PCB co-design & maintenance: `clean`, `embed-models`, `inspect`, `props`, `rules`, `focus`, and `place-silk`.",
    "sch": "Schematic co-design utilities: plan and apply batch symbol property/visibility edits (`props`).",
    "variant": "Inspect and edit KiCad board DNP/fitted assembly variant states (`edit`) on disk or via live reload.",
    "kicad": "Inspect local KiCad installs, live IPC sessions (`live`), preferences, and running processes.",
    "plugin": "Install, inspect, or remove the KiCad IPC toolbar plugin and configure KiCad IPC API settings.",
    "daemon": "Run the local loopback HTTP/SSE Control Panel daemon for the KiCad IPC plugin.",
    "version": "Print installed `kicad-cruncher` and `kicad-monkey` versions.",
}


def _format_actions_table(
    parser: argparse.ArgumentParser, *, heading_prefix: str = "##"
) -> list[str]:
    # Build lookup of mutually exclusive sibling flags so conflicts are visible directly in the table.
    mutex_peers: dict[int, list[str]] = {}
    for group in getattr(parser, "_mutually_exclusive_groups", ()):
        group_actions = [a for a in group._group_actions if a.help != argparse.SUPPRESS]
        if len(group_actions) < 2:
            continue
        labels = [
            (a.option_strings[-1] if a.option_strings else (a.metavar or a.dest))
            for a in group_actions
        ]
        for idx, act in enumerate(group_actions):
            others = [f"`{lbl}`" for j, lbl in enumerate(labels) if j != idx]
            mutex_peers.setdefault(id(act), []).extend(others)

    pos_rows: list[tuple[str, str]] = []
    opt_rows: list[tuple[str, str]] = []
    for action in parser._actions:
        if isinstance(action, (argparse._HelpAction, argparse._SubParsersAction)):
            continue
        if action.help == argparse.SUPPRESS:
            continue
        help_text = _clean_help(action.help).replace("|", "\\|")
        if help_text and help_text[0].islower() and not help_text.startswith((".", "`", "kcr", "k3")):
            help_text = help_text[0].upper() + help_text[1:]
        annotations: list[str] = []
        if action.choices is not None:
            choices_str = ", ".join(f"`{c}`" for c in action.choices)
            if "choices:" not in help_text.lower():
                annotations.append(f"Choices: {choices_str}.")
        peers = mutex_peers.get(id(action))
        if peers:
            annotations.append(f"Mutually exclusive with {', '.join(peers)}.")
        if annotations:
            if help_text and help_text[-1] not in ".!?":
                help_text = f"{help_text}."
            help_text = f"{help_text} {' '.join(annotations)}".strip()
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


def _load_command_notes(cli_dir: Path, name: str) -> tuple[str, str]:
    note_path = cli_dir / "command_notes" / f"{name}.md"
    if not note_path.is_file():
        return "", ""
    raw = note_path.read_text(encoding="utf-8").strip()
    marker = "<!-- after-options -->"
    if marker in raw:
        top, _, bottom = raw.partition(marker)
        return top.strip(), bottom.strip()
    return "", raw


def _render_command_page(
    name: str,
    parser: argparse.ArgumentParser,
    aliases: tuple[str, ...],
    *,
    top_notes_md: str = "",
    notes_md: str = "",
) -> str:
    meta = COMMAND_META.get(name, CommandMeta(category="General"))
    desc = _clean_help(parser.description) or COMMAND_SUMMARIES.get(name) or re.sub(
        r"(?<!-)\bkicad-cruncher\b(?!-)", "kcr", _clean_help(parser.format_usage())
    )
    runtime_badge = (
        "Python `kcr` + Native Rust `k3`"
        if meta.rust_cli_usage
        else "Python `kcr`"
    )
    alias_str = ", ".join(f"`kcr {a}`" for a in aliases) if aliases else "—"
    cfg_str = meta.config_file or "None (CLI flags only)"
    guide_str = (
        f"[{meta.guide_link[0]}]({meta.guide_link[1]})"
        if meta.guide_link
        else "—"
    )

    lines = [
        f"# `kcr {name}`",
        "",
        desc,
        "",
        "| Command | Aliases | Category | Runtime | Config | Guide |",
        "| --- | --- | --- | --- | --- | --- |",
        f"| `kcr {name}` | {alias_str} | {meta.category} | {runtime_badge} | {cfg_str} | {guide_str} |",
        "",
    ]
    if meta.extra_note:
        lines.extend([f"> [!NOTE] {meta.extra_note}", ""])
    if top_notes_md:
        lines.extend([top_notes_md, ""])

    usage = _format_usage_block(parser)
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
                    r"(?<!-)\bkicad-cruncher\b(?!-)", "kcr", _clean_help(sp.format_usage())
                )
                lines.append(f"| `kcr {name} {sname}` | {sdesc.replace('|', '\\\\|')} |")
            lines.append("")
            for sname, sp in sorted(sub_parsers.items()):
                sdesc = _clean_help(sp.description)
                susage = _format_usage_block(sp)
                lines.extend([f"### `kcr {name} {sname}`", ""])
                if sdesc:
                    lines.extend([sdesc, ""])
                lines.extend(["```sh", susage, "```", ""])
                lines.extend(_format_actions_table(sp, heading_prefix="####"))

    if notes_md:
        lines.extend([notes_md, ""])

    if meta.examples:
        lines.extend(["## Quick Examples", ""])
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
        "One dedicated page per core `kcr` command, built directly from the live "
        "`kcr` CLI parser and paired with configuration, option priority, and "
        "flag rules. Both `kicad-cruncher` and `kcr` invoke the same Python CLI; "
        "commands marked **Python + Rust** also ship in the standalone native Rust "
        "`k3` binary (see the [Native Rust CLI (`k3`) Guide](k3.md)).",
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
                "| Command | Aliases | Runtime | Config | Summary |",
                "| --- | --- | --- | --- | --- |",
            ]
        )
        for n in present:
            emitted.add(n)
            al = ", ".join(f"`{a}`" for a in aliases.get(n, ())) or "—"
            meta = COMMAND_META.get(n)
            rt = "Python + Rust" if (meta and meta.rust_cli_usage) else "Python"
            cfg = (
                meta.config_file.split("(", 1)[0].strip()
                if (meta and meta.config_file)
                else "—"
            )
            summary = COMMAND_SUMMARIES.get(n) or _clean_help(parsers[n].description) or "—"
            lines.append(
                f"| [`kcr {n}`](commands/{n}.md) | {al} | {rt} | {cfg} | {summary.replace('|', '\\\\|')} |"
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
            lines.append(
                f"| [`kcr {n}`](commands/{n}.md) | {al} | Python | {summary.replace('|', '\\\\|')} |"
            )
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

    parsers, aliases = _canonical_commands(sub_action, exclude=EXCLUDED_COMMANDS)
    cli_dir = public_release_root / "docs" / "cli"
    cmds_dir = cli_dir / "commands"

    expected: dict[Path, str] = {
        cli_dir / "commands.md": _render_index_page(parsers, aliases),
    }
    for name, sp in sorted(parsers.items()):
        top_notes_md, notes_md = _load_command_notes(cli_dir, name)
        expected[cmds_dir / f"{name}.md"] = _render_command_page(
            name, sp, aliases.get(name, ()), top_notes_md=top_notes_md, notes_md=notes_md
        )

    if check:
        drift: list[str] = []
        for path, content in expected.items():
            if not path.is_file() or path.read_text(encoding="utf-8") != content:
                drift.append(str(path.relative_to(public_release_root)))
        if cmds_dir.is_dir():
            for existing in sorted(cmds_dir.glob("*.md")):
                if existing not in expected:
                    drift.append(f"stale:{existing.relative_to(public_release_root)}")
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
