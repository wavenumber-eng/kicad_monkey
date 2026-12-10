# Overview & Architecture

`kicad-monkey` and its companion CLI `kicad-cruncher` (`kcr` / native Rust `k3`) provide a self-contained, zero-GUI toolchain for modern KiCad hardware projects (**KiCad 7–11**, checked against KiCad 10.0.8 and KiCad 11 / `10.99.0`).

> **Supported KiCad Versions:** `kicad-monkey` and `kicad-cruncher` target **KiCad 7 and newer** (`.kicad_pcb`, `.kicad_sch`, `.kicad_sym`, `.kicad_mod`, `.kicad_pro`, and `.kicad_wks` files from KiCad 7, 8, 9, 10, and 11). Older KiCad 5 and KiCad 6 file formats are not supported. See [Known Limitations & KiCad 11 Compatibility](known_limitations.md).

## Packages Overview

| Package | Role | Key Dependencies |
| --- | --- | --- |
| **`kicad-monkey`** (Python) | Core S-expression parser/writer, OOP PCB/Schematic/Symbol/Footprint/Project models, analytic `KiCadFabView`, all 17 virtual fab layers, Gerber/Drill/IPC-2581B/SVG/Micro-STEP writers, `vdoc` baking, Plotter IR, TypeSpec `msgspec` contracts | Pure Python + `shapely`, `msgspec`, `freetype-py`, `numpy` |
| **`kicad-cruncher`** (`kcr`, Python CLI) | Full 23-command CLI for manufacturing, visualization, whole-board 3D (`step`, `glb`), formatted `.xlsx` BOM/PnP/JLCPCB, Toon, `pcb-svg`, `fab`, `vdoc`, `pcb-layer-step`, `pcb`, `sch`, `variant`, `project-lib`, `health`, `megamaid`, `kicad`, `plugin`, `daemon`, and design-review bundles | `kicad-monkey`, `wn-geometer` |
| **KiCad Monkey Rust Workspace** | Six `#![forbid(unsafe_code)]` pure-Rust crates (`kicad-monkey-core`, `kicad-monkey-fab`, `kicad-monkey-svg`, `kicad-monkey-contracts`, `cad-text-realization`, `kicad-monkey-codegen`) plus the standalone native Rust `k3` CLI (`kicad-cruncher-cli`) | Pure Rust (Edition 2024, MSRV 1.95, zero KiCad/OCCT runtime) |

## Where to Start

- **Automating KiCad in Python?** Start with [Installation Guide](install.md), then see [KiCadPcb & Board Model](pcb.md), [Fab & `KiCadFabView`](fab.md), or the runnable [Examples Gallery](examples/index.md).
- **Running headless CI manufacturing or visual reviews?** See [CLI Quick Start (`kcr`)](cli/index.md) or the standalone [Native Rust CLI (`k3`) Guide](cli/k3.md).
- **Embedding pure Rust crates or validating wire schemas?** Explore [Rust Workspace Overview](rust/index.md), [Practical Rust Cookbook](rust/cookbook.md), and [Why TypeSpec & Contract Architecture](format_contracts/index.md).

## Documentation Map

- **Getting Started**
  - [Installation Guide](install.md) — Python (`uv`/`pip`), `kcr` CLI, Geometer 3D engine, and Rust toolchain setup
  - [KiCad IPC Plugin & Control Panel](plugin.md) — toolbar button for KiCad 9+ (verified on 10.0.8 & 11 / `10.99`), floating Control Panel with auto theme sync, streaming ANSI terminal, live PCB Clean, and Refresh Virtual Layers
  - [KiCad Stroke & Font Engine](fonts.md) — built-in KiCad Newstroke vector font, TrueType outlines, and webfont preview
  - [Known Limitations & KiCad 11 Compatibility](known_limitations.md) — supported KiCad 7–11 versions, remaining KiCad 11 gaps, and 3D STEP vs. WRL rules
- **PCB & Fab Domain**
  - [KiCadPcb & Board Model](pcb.md) — lossless PCB and footprint editing, KiCad 11 transforms & constraints, and native KiCad 10.0.8 3D STEP embedding
  - [Fab & `KiCadFabView`](fab.md) — unified whole-nanometre board view for Gerber X2/X1, Excellon drill, IPC-2581B, SVG, PnP, BOM, and Micro-STEP
  - [Virtual Fab Layers (All 17 Layers)](virtual_layers.md) — cutouts, Pin 1/polarity, diodes, passives, 3D HLR outlines, fitted designators, pad labels, and `vdoc` baking
- **Schematic & Project Domain**
  - [Schematics & Symbol Libraries](schematic.md) — multi-sheet `.kicad_sch` schematics, `.kicad_sym` libraries, inheritance, and lossless edits
  - [Plotter IR](plotter_ir.md) — exact nanometre Plotter IR display lists, themes, and SVG output matched to `kicad-cli`
  - [Projects, Variants & Design](project.md) — `.kicad_pro` text variables, net classes, assembly variants, hierarchical netlists, and `KiCadDesign`
- **CLI (`kcr` & Native Rust `k3`)**
  - [CLI Quick Start (`kcr`)](cli/index.md) — entry points, JSONC config discovery table, write policy, and ready-to-run workflows
  - [Fabrication, `vdoc` & Micro-STEP](cli/fab.md) — `kcr fab`, `kcr vdoc`, `kcr bom`/`pnp`/`jlc`, and `kcr pcb-layer-step`
  - [PCB SVG, Toon & Design Review](cli/rendering.md) — config-driven `kcr pcb-svg`, shaded `kcr toon` themes, and structured `kcr dr` review bundles
  - [Native Rust CLI (`k3`) Guide](cli/k3.md) — command-by-command comparison of Python `kcr` and native Rust `k3`
  - [Full Command Reference](cli/commands.md) — all 23 `kcr` commands with live options, annotated JSONC configs, and conflict rules
- **Rust Workspace**
  - [Rust Workspace Overview](rust/index.md) — `#![forbid(unsafe_code)]` workspace architecture, dependency DAG, and Cargo build commands
  - [Crate-by-Crate Reference](rust/crates.md) — responsibilities, public entry points, and dependencies for all 6 workspace crates
  - [Fabrication & Virtual Layers (`kicad-monkey-fab`)](rust/fab.md) — `FabViewData`, `KiCadFab`, all 17 virtual layers, `vdoc` baking, and differences from Python
  - [Practical Rust Cookbook](rust/cookbook.md) — copy-pasteable recipes for `PcbView::parse`, lossless `Patch` edits, fab exports, and direct SVG rendering
- **Format Contracts & TypeSpec**
  - [Why TypeSpec & Contract Architecture](format_contracts/index.md) — how wire schemas stay separate from language code, the 4 schema tiers, and `<letter><digit>` versioning
  - [Multi-Language Codegen Pipeline](format_contracts/codegen.md) — TypeSpec → Draft 2020-12 JSON Schema → Python (`msgspec`), TypeScript, and Rust (`typify`)
  - [Complete Contract & Schema Catalog](format_contracts/schemas.md) — all 30 TypeSpec core schemas, 12 FabView/`geom.a0` schemas, and Cruncher CLI schemas
  - [Fabrication & Enriched SVG Wire Formats](format_contracts/fab_and_svg.md) — Gerber X2, Excellon, IPC-2581B, Micro-STEP, and enriched SVG `data-*` contracts
- **Examples & Releases**
  - [Examples Gallery](examples/index.md) — Runnable Python examples with Paper and Dark SVG previews
  - [Release Notes Archive](releases/index.md) — versioned changelogs, breaking changes, and migration guides
