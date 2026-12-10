# KiCad Cruncher (`kcr`)

`kicad-cruncher` (short command **`kcr`**, long alias `kicad-cruncher`) is a cross-platform command-line tool for **KiCad 7–11** manufacturing, PCB visualization, library hygiene, and design-review workflows. It builds on the public `kicad-monkey` library and keeps higher-level CLI workflows outside the core package.

- **Documentation**: [wavenumber-eng.github.io/kicad_monkey](https://wavenumber-eng.github.io/kicad_monkey/)
- **CLI reference**: [wavenumber-eng.github.io/kicad_monkey/cli/commands.html](https://wavenumber-eng.github.io/kicad_monkey/cli/commands.html)
- **Known limitations & KiCad 11**: [wavenumber-eng.github.io/kicad_monkey/guides/known_limitations.html](https://wavenumber-eng.github.io/kicad_monkey/guides/known_limitations.html)

## Install

Install `uv` first if it is not already available:

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://astral.sh/uv/install.ps1 | iex"
```

On macOS or Linux:

```bash
curl -LsSf https://astral.sh/uv/install.sh | sh
```

Install `kcr` as a uv tool (Python 3.11–3.14):

```bash
uv tool install kicad-cruncher
uv tool update-shell
kcr --version
```

For local development from a clone of `wavenumber-eng/kicad_monkey`:

```bash
git clone https://github.com/wavenumber-eng/kicad_monkey.git
cd kicad_monkey
uv sync --all-packages --group dev
uv run --package kicad-cruncher kcr --help
```

Python `kcr` commands run pure Python on every platform (plus `wn-geometer` for 3D STEP/GLB assembly and projection in `step`, `glb`, `pcb-svg`, `toon`, and `vdoc`). A separate pure-Rust native binary (`k3`, implementing the 12 core workflows `bom`, `design`, `fab`, `glb`, `jlc`, `pcb-layer-step`, `pcb-svg`, `pnp`, `step`, `toon`, `vdoc`, and `version`) is built and packaged separately.

## Commands

Run `kcr <command> --help` for full options.

| Command | Purpose |
| --- | --- |
| `fab` | Generate analytic Gerber X2/X1, Excellon NC Drill (`G85` slots & multi-span), IPC-2581 Rev B, PCB SVG, Pick-and-Place, BOM, Micro-STEP, and all 17 virtual fab layers from `KiCadFabView` (`fab.jsonc`). Aliases: `gerbz`, `ipc2581`. |
| `vdoc` | Clean legacy documentation layers and bake virtual fab layers onto `F.Fab`/`B.Fab`/`User.*` across boards (`.kicad_pcb`), footprints (`.kicad_mod`), and `.pretty` libraries (`--preset`, `--fab-only`, `--clean-only`, `--clear-only`). Alias: `virtual-doc`. |
| `bom` | Generate KiCad BOM outputs with shared field-name mapping, variant-aware DNP handling, grouped JSON/CSV/XLSX review tables, and JLC BOM rows. |
| `pnp` | Generate KiCad pick-and-place JSON, CSV, XLSX, and JLC CPL outputs using component-center coordinates relative to the aux axis / drill-place origin. |
| `jlc` | Generate paired JLCPCB BOM and CPL upload files (CSV/XLSX) and optional Gerbers + NC Drill. |
| `pcb-layer-step` | Generate self-contained ISO 10303-21 Micro-STEP alignment models directly from `KiCadFabView` (zero Geometer/OCCT dependency). |
| `step` | Export a populated KiCad PCB (board stack, copper, mask, silkscreen, and placed 3D models with scale support) to an AP242 or AP214 STEP assembly via `wn-geometer` (`board-3d.jsonc`). |
| `glb` | Export a populated KiCad PCB to binary glTF 2.0 (`.glb`) via `wn-geometer` with embedded PNG face textures or 3D geometry surfaces, optional Google Draco mesh compression, and component `extras`. |
| `pcb-svg` | Render configured physical KiCad layers, board domain (`BOARD_SUBSTRATE`, `SOLDERMASK_FILM_*`, `BOARD_OUTLINE`, `BOARD_CUTOUTS`, `DRILLS`, `SLOTS`), Geometer `2026.12.9` C0 3D wireframe HLR, and all 17 virtual fab layers. |
| `toon` | Render shaded top/bottom PCB illustrations with 8 solder-mask themes, Geometer `2026.12.9` C0 3D circular-arc rendering, physical clipping, assembly labels, and variant filtering. |
| `design` | Generate a structured design-review bundle with compiled schematic graph, schematic SVGs, PCB copper SVGs, netlists, manifest, and README. Aliases: `design-review`, `dr`. |
| `pcb` | PCB maintenance & co-design: `clean`, `embed-models` (native KiCad STEP embedding), `inspect`, `props`, `rules`, `focus`, and `place-silk`. |
| `sch` | Schematic co-design: preview and apply batch symbol property and visibility edits (`props`). |
| `variant` | Inspect and edit KiCad board DNP/fitted assembly variant states (`edit`). |
| `health` | Audit project assets, embedded vs external 3D model references (`--require-embedded`), and project-listed local libraries. |
| `kicad` | Inspect local KiCad installs, running processes, live IPC sessions (`live`), and resolved 3D model path variables (`kcr kicad prefs`). |
| `project` | Scaffold a new KiCad project (`create`) or inspect project text variables (`vars`). |
| `project-lib` | Extract project-local symbol and footprint libraries (`--relink-sources`, `--embed-board-models`). Aliases: `project-library`, `project-local-lib`, `local-library`. |
| `lib-extract` | Extract cleaned symbols, footprints, optional models, and separated metadata JSON. Alias: `library-extract`. |
| `megamaid` | Non-destructive project dissection bundle (libraries, embedded assets, models, design-review files, netlists, SVGs, manifest, README). |
| `version` | Print `kicad-cruncher`, `kicad-monkey`, and `wn-geometer` versions. |

*(Experimental local workstation KiCad IPC helpers `daemon` and `plugin` also exist for desktop workflows and are omitted from the core headless CLI reference.)*

## Quick Examples

```bash
# Manufacturing outputs (Gerber X2 + NC Drill + IPC-2581B + Micro-STEP + virtual layers)
kcr fab board.kicad_pcb --ipc2581 --micro-step -o output/fab

# Bake assembly outlines + designators onto F.Fab/B.Fab & symbols onto User.*
kcr vdoc board.kicad_pcb -o baked.kicad_pcb
kcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty

# Inspect KiCad 3D model prefs and embed external STEP models natively
kcr kicad prefs
kcr pcb embed-models board.kicad_pcb --apply --update-project-library --backup

# Configured PCB SVG & shaded Toon renders (add --embedded-only for portable CI)
kcr pcb-svg board.kicad_pcb -o output/pcb-svg
kcr toon board.kicad_pcb --theme green -o output/toon
kcr toon board.kicad_pcb --theme black --assembly -o output/toon
kcr toon board.kicad_pcb --footprint U1 -o output/toon

# BOM, Pick-and-Place, JLCPCB package, and Design Review bundle
kcr bom project.kicad_pro -o output/bom
kcr pnp project.kicad_pro --format xlsx -o output/pnp
kcr jlc project.kicad_pro --variant Proto -o output/jlc
kcr dr project.kicad_pro -o output/design_review

# Fixture-alignment Micro-STEP & full populated 3D STEP / GLB (+ optional HTML viewer)
kcr pcb-layer-step board.kicad_pcb -o output/pcb-layer-step
kcr step board.kicad_pcb -o output/step
kcr glb board.kicad_pcb --compression draco --html -o output/glb
```

## Key Workflow Highlights

- **Shared `.kcr/cache` & Geometer `2026.12.9` C0 arcs**: Both `kcr toon` and `kcr pcb-svg` (in Python `kcr` and Rust `k3`) emit grouped SVG `<path>` elements with true circular arcs by default (`line_mode: "arcs"`, `arc_tolerance_mm: 0.005` under `styles.illustration` and `styles.assembly_hlr`, configurable to `"arcs"`, `"lines"`, or `"curves"`). Warm runs reuse `.kcr/cache/<product>/c0/` beside your project without launching Geometer. See the [PCB SVG & Toon Guide](https://wavenumber-eng.github.io/kicad_monkey/cli/rendering.html).
- **3D STEP resolution**: Embedded `kicad-embed://` STEP/STP models are always preferred; external STEP/STP files (and `.wrl` → `.step`/`.stp` siblings) resolve automatically via KiCad's `kicad_common.json` path variables and environment variables. Pass `--embedded-only` (or set `KCR_EMBEDDED_MODELS_ONLY=1`) for strict portable CI runs, or run `kcr pcb embed-models` to embed models directly in your board or footprint library.
- **Transactional output directories**: Output-producing commands write to `./output/<command>/` when `-o/--output` is omitted (or directly to `-o`), replacing an existing output directory only after rendering succeeds.
- **Variants**: `bom`, `pnp`, `jlc`, `design`, `fab`, `toon`, `pcb-svg`, `step`, and `glb` support `--variant NAME` (and `--all-variants` where applicable) for KiCad 10/11 assembly variants and DNP filtering.

See the full per-command guides for complete config schemas and options:

- [Fabrication, `vdoc` & Micro-STEP](https://wavenumber-eng.github.io/kicad_monkey/cli/fab.html)
- [PCB SVG, Toon & Design Review](https://wavenumber-eng.github.io/kicad_monkey/cli/rendering.html)
- [Native Rust CLI (`k3`) Comparison](https://wavenumber-eng.github.io/kicad_monkey/cli/k3.html)
- [`kcr pcb-svg` Reference](https://wavenumber-eng.github.io/kicad_monkey/cli/commands/pcb-svg.html) · [`kcr toon` Reference](https://wavenumber-eng.github.io/kicad_monkey/cli/commands/toon.html)

## Tests

From the `kicad_monkey` repository root:

```bash
uv run --package kicad-cruncher pytest packages/kicad_cruncher/tests/L0_public_cli -q
```

## Release Policy

Public PyPI releases for `kicad-monkey` and `kicad-cruncher` are published together from `wavenumber-eng/kicad_monkey` on `vYYYY.M.D` tags (for example `v2026.12.9`) via GitHub Actions Trusted Publishing, and the documentation site publishes automatically to GitHub Pages.
