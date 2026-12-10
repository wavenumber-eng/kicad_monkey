# `kicad-monkey`

`kicad-monkey` is a standalone, cross-platform **Python + Rust** toolkit for reading, inspecting, editing, rendering, and manufacturing **KiCad 7–11** designs — without requiring a running KiCad desktop session.

## Install

```sh
# Python library (Python 3.11–3.14) — pin ==YYYY.M.D (e.g. ==2026.12.10) for CI/production
uv add kicad-monkey
# or: pip install kicad-monkey

# Companion CLI (kicad-cruncher / kcr) from PyPI
uv tool install kicad-cruncher
kcr --version

# Bleeding-edge kcr directly from GitHub main (matching kicad-monkey commit)
uv tool install --force \
  --from "git+https://github.com/wavenumber-eng/kicad_monkey.git@main#subdirectory=packages/kicad_cruncher" \
  --with "git+https://github.com/wavenumber-eng/kicad_monkey.git@main" \
  kicad-cruncher
```

See the [Installation Guide](https://wavenumber-eng.github.io/kicad_monkey/guides/install.html) for pinning releases vs commit SHAs, `uvx` one-off trials, and Rust git dependencies.

### Two Clean Geometry Pipelines

| Pipeline | Scope | Primary Outputs |
| --- | --- | --- |
| **Analytic `KiCadFabView` / `FabViewData`** (`kicad_monkey.fab` & Rust `kicad-monkey-fab`) | Normalized whole-nanometre (`+Y` up) board view shared across manufacturing and board rendering | Gerber X2/X1, Excellon NC Drill, IPC-2581B, PnP/BOM, Micro-STEP, whole-board **`kcr step` / `kcr glb`** 3D assemblies, all **17 virtual fab layers**, `kcr vdoc` baking (boards & `.pretty` libraries), and **`kcr pcb-svg` / `kcr toon`** with Geometer 3D STEP rendering and circular arcs |
| **KiCad Plotter IR** (`kicad_monkey.kicad_plotter_ir`) | Strives for faithful KiCad plotting rules | Schematic & symbol SVG, footprint previews, visual comparison against `kicad-cli` |

### Quick Start

```python
from kicad_monkey import KiCadPcb

pcb = KiCadPcb.from_file("board.kicad_pcb")
fab = pcb.fab()

# Generate Gerber X2 + virtual fab layers + NC Drill + IPC-2581B + Micro-STEP
fab.to_gerbers(virtual_layers=("CUTOUTS", "PIN1_TOP", "DIODES_TOP")).write("out/gerbers")
fab.to_nc_drill().write("out/gerbers")
fab.to_ipc2581(virtual_layers=("CUTOUTS", "PIN1_TOP")).write("out/ipc2581")
fab.to_micro_step("out/board_micro.step")
```

```sh
# High-level CLI (kicad-cruncher / kcr)
kcr fab board.kicad_pcb --ipc2581 --micro-step -o out/fab
kcr vdoc board.kicad_pcb --layers CUTOUTS,PIN1_TOP,DIODES_TOP -o baked.kicad_pcb
kcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty
kcr pcb embed-models board.kicad_pcb --dry-run
kcr pcb-svg board.kicad_pcb -o out/pcb-svg
kcr toon board.kicad_pcb -o out/toon
kcr step board.kicad_pcb -o out/step
kcr glb board.kicad_pcb --compression draco --html -o out/glb
```

### Explore the Documentation

Full documentation site: **[wavenumber-eng.github.io/kicad_monkey](https://wavenumber-eng.github.io/kicad_monkey/)**

- [High-Level Architecture & Quick Start](https://wavenumber-eng.github.io/kicad_monkey/guides/index.html)
- [Fab & `KiCadFabView` Guide](https://wavenumber-eng.github.io/kicad_monkey/guides/fab.html)
- [Virtual Fab Layers (All 17 Layers)](https://wavenumber-eng.github.io/kicad_monkey/guides/virtual_layers.html)
- [KiCad IPC Plugin & Control Panel](https://wavenumber-eng.github.io/kicad_monkey/guides/plugin.html)
- [Schematics, Hierarchy & Variants](https://wavenumber-eng.github.io/kicad_monkey/guides/schematic.html)
- [CLI Guide (`kicad-cruncher` / `kcr`)](https://wavenumber-eng.github.io/kicad_monkey/cli/index.html)
- [Rust Workspace](https://wavenumber-eng.github.io/kicad_monkey/rust/index.html)
- [Examples Gallery](https://wavenumber-eng.github.io/kicad_monkey/examples/index.html)
- [Known Limitations & KiCad 11 Compatibility](https://wavenumber-eng.github.io/kicad_monkey/guides/known_limitations.html)
- [Release Notes](https://wavenumber-eng.github.io/kicad_monkey/releases/index.html)
