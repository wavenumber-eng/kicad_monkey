# CLI: PCB SVG, Toon & Design Review

These `kcr` and native Rust [`k3`](k3.md) commands generate config-driven PCB SVG views, shaded 3D Toon illustrations, and structured D0 design-review bundles. Every visual output comes from the same `KiCadFabView` / `FabViewData` geometry, so your drawings stay in sync with your Gerbers and `kcr vdoc` layers.

## Commands

| Command | Config File | Purpose | Primary Inputs |
| --- | --- | --- | --- |
| [`kcr pcb-svg`](commands/pcb-svg.md) | `<stem>.pcb.svg.config` / `pcb.svg.config` | Configurable multi-view PCB SVG renderer with physical layers, Geometer `2026.12.9` C0 3D HLR outlines, and all 17 virtual layers | `.kicad_pcb`, `.kicad_pro` |
| [`kcr toon`](commands/toon.md) | `toon.config` | Shaded top/bottom illustrated PCB SVG presets with 8 solder-mask themes, Geometer `2026.12.9` C0 arcs, `--assembly`, `--footprint`, and variants | `.kicad_pcb`, `.kicad_pro` |
| [`kcr design`](commands/design.md) (`design-review`, `dr`) | None | Structured D0 design-review bundle (schematic SVGs + `.layout.json`, compiled graph, BOM, PnP, PCB copper SVGs, manifest) | `.kicad_pro`, `.kicad_sch` |

*(For interactive 3D board exports and standalone browser previews, see [`kcr step`](commands/step.md) and [`kcr glb`](commands/glb.md).)*

## `kcr pcb-svg`

Composes physical KiCad layers, board domain (`BOARD_SUBSTRATE`, `SOLDERMASK_FILM_*`, `BOARD_OUTLINE`, `BOARD_CUTOUTS`, `DRILLS`, `SLOTS`), Geometer `2026.12.9` C0 3D HLR outlines (chained paths with circular arcs by default, configurable via `styles.assembly_hlr.{line_mode, arc_tolerance_mm}`), translucent 3D illustrations (`styles.illustration.{line_mode, arc_tolerance_mm}`), and all 17 `FabView` virtual layers (`VIRTUAL_CUTOUTS`, `PIN1_*`, `DIODES_*`, `CAPACITORS_*`, `INDUCTORS_*`, `RESISTORS_*`, `ASSEMBLY_OUTLINES_*`, `ASSEMBLY_DESIGNATORS_*`, `PAD_LABELS_*`) in exact draw order:

```sh
# Render configured top/bottom assembly & diode views (auto-creates <stem>.pcb.svg.config on first run)
kcr pcb-svg board.kicad_pcb -o output/pcb-svg

# Render standalone per-layer SVGs (--views layers enables layer_outputs)
kcr pcb-svg board.kicad_pcb --layers F.Cu,DIODES_TOP,CAPACITORS_TOP,PAD_LABELS_TOP --views layers -o output/pcb-svg

# Enforce strict embedded-only 3D STEP models (portable CI mode)
kcr pcb-svg board.kicad_pcb --embedded-only -o output/pcb-svg
```

See [`kcr pcb-svg`](commands/pcb-svg.md) for the complete `pcb.svg.config` schema, component selector and style priority rules, projection rules, and the `--views` vs `--layers` trap.

## `kcr toon`

Ready-to-use shaded top/bottom illustrated PCB SVG renderer built on the same `pcb-svg` engine with 8 built-in solder-mask themes (`saved`, `green`, `black`, `white`, `blue`, `red`, `purple`, `yellow`), Geometer `2026.12.9` C0 chained paths and circular arcs (`styles.illustration.{line_mode, arc_tolerance_mm}`), variant DNP filtering, single-footprint isolation (`--footprint <REF>`), and optional fitted assembly designators (`--assembly`).

Rendered from the bundled `virtual_fab_layers.kicad_pcb` example board (34 parts, 24 embedded STEP models, 7 cutouts):

![kcr toon --side top --theme green](../../assets/images/cli/toon_sample_top_green.svg)

![kcr toon --side top --theme black --assembly](../../assets/images/cli/toon_sample_top_black_assembly.svg)

```sh
kcr toon board.kicad_pcb -o output/toon
kcr toon board.kicad_pcb --side top --theme green -o output/toon
kcr toon board.kicad_pcb --side top --theme black --assembly -o output/toon
kcr toon board.kicad_pcb --footprint U1 -o output/toon
kcr toon board.kicad_pcb --embedded-only -o output/toon
```

See [`kcr toon`](commands/toon.md) for theme palettes, config auto-creation, `--theme` vs `--soldermask-color` rules, and path-containment guards.

> [!NOTE] **3D Models & Shared `.kcr/cache` in `pcb-svg` and `toon`**
> Both `pcb-svg` and `toon` (Python `kcr` and Rust `k3`) prefer embedded `kicad-embed://` STEP models, fall back to external STEP libraries automatically, and share `.kcr/cache/<product>/c0/` beside your project (`geometer-hlr/c0`, `geometer-illustration/c0`). Pass `--embedded-only` (or `KCR_EMBEDDED_MODELS_ONLY=1`) for portable CI runs, or embed external STEP models natively with [`kcr pcb embed-models`](commands/pcb.md#kcr-pcb-embed-models) — see [Embedding 3D STEP Models](../pcb.md#embedding-3d-step-models).

## `kcr design` (`design-review`, `dr`)

Generates a **structured D0 design-review bundle** (`./output/design_review` by default, published atomically after all files succeed) containing:

- `README.md`, `design_review_manifest.json` (`kicad_cruncher.design_review_manifest.d0`), `design_review_report.json`
- `review_summary.json`, `compilation.json`, `bom.csv`, and `notes.json`
- `schematics/<Sheet>.svg` paired with `<Sheet>.layout.json` SVG-space bounding-box sidecars
- `pcb/` (`pnp.csv`, `board_summary.json`, `routing_context.json`, `manifest.json`, and `layers/<LAYER>.svg` copper review plots)
- Optional `source_documents/` raw design & netlist dumps via `--include-source-docs`

```sh
kcr dr project.kicad_pro -o output/review
kcr dr project.kicad_pro --variant Proto --include-source-docs -o output/review
k3 dr project.kicad_pro -o output/review
```

See [`kcr design`](commands/design.md) for auto-detection rules, flag interactions, and non-fatal warning behavior.

## Related Guides

- [Virtual Fab Layers](../virtual_layers.md)
- [Embedding 3D STEP Models](../pcb.md#embedding-3d-step-models)
- [Native Rust CLI (`k3`) Guide](k3.md)
- [Format Contracts & TypeSpec](../format_contracts/index.md)
- [Full Command Reference](commands.md)
- [Rust Workspace & Crates](../rust/index.md)
