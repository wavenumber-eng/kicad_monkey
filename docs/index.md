# Overview & Architecture

`kicad-monkey` and its companion CLI `kicad-cruncher` (`kcr`) provide a self-contained, zero-GUI toolchain for modern KiCad hardware projects (**KiCad >= 7**, actively verified on KiCad 7–10 and structured for KiCad 11).

> **Supported KiCad Versions:** `kicad-monkey` and `kicad-cruncher` target **KiCad >= 7** (`.kicad_pcb`, `.kicad_sch`, `.kicad_sym`, `.kicad_mod`, `.kicad_pro`, and `.kicad_wks` S-expression schemas from KiCad 7, 8, 9, and 10). Legacy KiCad 5 and KiCad 6 file formats are outside the supported boundary.

## Package Boundaries

| Package | Role | Key Dependencies |
| --- | --- | --- |
| **`kicad-monkey`** (Python) | Core S-expression parser/writer, OOP PCB/Schematic/Symbol/Footprint/Project models, analytic `KiCadFabView`, all 17 virtual fab layers, Gerber/Drill/IPC-2581B/SVG/Micro-STEP writers, `vdoc` baking, Plotter IR | Pure Python + `shapely`, `msgspec`, `freetype-py`, `numpy` |
| **`kicad-cruncher`** (`kcr`, Python CLI) | High-level manufacturing, visualization, BOM/PnP/JLCPCB, Toon, `pcb-svg`, `fab`, `vdoc`, `pcb-layer-step`, `pcb embed-models`, `kicad prefs`, and design-review workflows | `kicad-monkey`, `wn-geometer` |
| **KiCad Monkey Rust Workspace** | Native Rust S-expression AST, parsers, `kicad-monkey-fab` engine, direct SVG renderer, text realization, and standalone native `k3` CLI | Pure Rust (Edition 2024, MSRV 1.95, `#![forbid(unsafe_code)]`) |

## Domain Guides

- **PCB & Fab Domain**
  - [KiCadPcb & Board Model](pcb.md)
  - [Fab & `KiCadFabView`](fab.md)
  - [Virtual Fab Layers (17 Layers)](virtual_layers.md)
- **Schematic Domain**
  - [Schematics & Symbol Libraries](schematic.md)
  - [Plotter IR & `kicad-cli` Oracle SVG](plotter_ir.md)
- **Projects, Fonts & Native**
  - [Projects, Variants & Design](project.md)
  - [KiCad Stroke & Font Engine](fonts.md)
  - [Native Rust API](rust_api.md)
- **CLI (`kcr`)**
  - [CLI Quick Start](cli/index.md)
  - [Fabrication, `vdoc` & Micro-STEP](cli/fab.md)
  - [PCB SVG, Toon & Design Review](cli/rendering.md)
  - [Full Command Reference](cli/commands.md)
