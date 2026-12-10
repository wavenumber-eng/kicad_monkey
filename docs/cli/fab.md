# CLI: Fabrication, `vdoc`, BOM/PnP & Micro-STEP

These `kcr` and native Rust [`k3`](k3.md) commands process KiCad boards, projects, schematics, and footprint libraries through the shared [`FabView`](../fab.md) pipeline. Use them to produce Gerber/drill/IPC-2581B releases, baked KiCad `vdoc` layers, BOM/PnP/JLCPCB tables, and pure-Python/Rust Micro-STEP alignment models from one consistent geometry model.

## Commands

| Command | Config File | Purpose | Primary Inputs |
| --- | --- | --- | --- |
| [`kcr fab`](commands/fab.md) (`gerbz`, `ipc2581`) | `fab.jsonc` | Analytic Gerber X2/X1, Excellon NC drill, IPC-2581B, virtual fab layers, PnP/BOM CSV, Micro-STEP, and opt-in `--bake` | `.kicad_pcb`, `.kicad_pro` |
| [`kcr vdoc`](commands/vdoc.md) (`virtual-doc`) | `<stem>.vdoc.jsonc` / `vdoc.jsonc` | Safe doc-layer cleanup + baking of the 17 virtual layers into native KiCad graphics | `.kicad_pcb`, `.kicad_pro`, `.kicad_mod`, `.pretty` |
| [`kcr bom`](commands/bom.md) | `./bom.config` (CWD) | Multi-output grouped/raw BOM (`JSON`, `CSV`, formatted `XLSX`) with variants & DNP controls | `.kicad_pro`, `.kicad_sch`, `.kicad_pcb` |
| [`kcr pnp`](commands/pnp.md) | `./bom.config` (CWD) | Pick-and-Place centroid tables (`CSV`, `JSON`, `XLSX`, `jlc-cpl`) in `mm` or `mils` | `.kicad_pro`, `.kicad_pcb` |
| [`kcr jlc`](commands/jlc.md) | `./bom.config` (CWD) | JLCPCB BOM + CPL workbooks (strictly `mm`) with missing-LCSC terminal audit table | `.kicad_pro`, `.kicad_pcb` |
| [`kcr pcb-layer-step`](commands/pcb-layer-step.md) | `pcb-layer-step.jsonc` | Colored, instanced ISO 10303-21 Micro-STEP fixture-alignment models (no Geometer/OCCT) | `.kicad_pcb`, `.kicad_pro` |

## `kcr fab` (`gerbz`, `ipc2581`)

Generates analytic fabrication deliverables from `KiCadFabView` (Python) or `FabViewData` (native Rust `k3`) driven by `fab.jsonc` (`kicad_cruncher.fab_config.a0`):

- **Clean re-runs by default**: removes stale Gerber and NC drill files from earlier runs of the same `<stem>` (consulting `<stem>.fab-report.json` plus standard Gerber/Excellon extensions) and prints a per-layer status table with item counts, diagnostics, and timings.
- **KiCad-native defaults**: emits copper, mask, paste, silkscreen, `.GM1` board profile (with cutout callouts), Excellon NC drill/slot files, and configured virtual layers while keeping Altium-only films (`pad_masters`, `keepout`, `drill_guide`, `drill_drawing`) off by default.
- **Unified `"virtual_layers"` block**: component polarity overrides and visibility rules in `fab.jsonc` are inherited read-only by sibling `kcr vdoc`, `kcr pcb-svg`, and `kcr toon` runs.

```sh
kcr fab --init-config --config fab.jsonc
kcr fab board.kicad_pcb -o output/fab
kcr gerbz board.kicad_pcb --virtual-layers CUTOUTS,PIN1_TOP,DIODES_TOP -o output/gerbers
kcr ipc2581 board.kicad_pcb -o output/ipc2581
```

See [`kcr fab`](commands/fab.md) for the complete annotated `fab.jsonc` schema, alias precedence, `--gerbers`/`--no-gerbers` rules, and `.GM1` extension collision guards.

## `kcr vdoc` (`virtual-doc`)

Cleans legacy documentation-layer artwork using the shared [`kcr pcb clean`](commands/pcb.md#kcr-pcb-clean) engine and bakes any subset of the 17 virtual fab layers into native KiCad graphics grouped under `Virtual_<LAYER_KEY>` with readable `User.N` display names. Cleanup removes legacy `F.Fab`/`B.Fab`/`User.*` graphics and hides visible `Reference`/`Value` fields without ever deleting mandatory fields, pads, 3D models, copper, `Edge.Cuts`, silkscreen, mask, paste, or `*.CrtYd` courtyards.

Three built-in layout presets (`layer_preset` in `vdoc.jsonc` or `--preset` on CLI):

| Preset | Default For | `F.Fab` / `B.Fab` | `User.1`–`User.9` |
| --- | --- | --- | --- |
| **`user-only`** | **Boards** (`.kicad_pcb` / `--live`) | Clean | All 15 virtual layers on named `User.1`–`User.9` with native `front`/`back` flip pairs (`User.6`/`7` outlines, `User.8`/`9` designators) |
| **`fab-outlines`** | Optional | Assembly outlines only | `User.1`–`User.5` cutouts/Pin 1/passives; `User.6`/`User.7` fitted designators |
| **`fab`** | **Footprints** (`.kicad_mod` / `.pretty`) | Assembly outlines + designators | `User.1`–`User.5` cutouts/Pin 1/diodes & passives |

```sh
kcr vdoc --init-config --config vdoc.jsonc
kcr vdoc board.kicad_pcb --dry-run
kcr vdoc board.kicad_pcb -o baked.kicad_pcb
kcr vdoc --live --reload --stamp-params            # Live KiCad IPC: clean, name User.1..9, bake & reload
kcr vdoc board.kicad_pcb --preset fab-outlines -o baked.kicad_pcb
kcr vdoc MyParts.pretty -o MyParts_vdoc.pretty
kcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty
kcr vdoc board.kicad_pcb --clean-only
kcr vdoc board.kicad_pcb --clear-only
```

See [`kcr vdoc`](commands/vdoc.md) for board-vs-footprint auto-detection, config discovery, `--map` precedence, snapshot-before-clean safety ordering, and collision guards.

## `kcr bom`, `kcr pnp`, and `kcr jlc` (`bom.config`)

All three assembly commands share one commented JSONC configuration schema (`kicad_cruncher.bom.config.a0`), discovered at **`./bom.config` in the current working directory** (or via `--config <path>`):

- `kcr bom` auto-creates `./bom.config` in config mode (when `--format` is omitted) and writes `raw-json` + formatted `grouped-xlsx` plus `bom.config.used.json`.
- `kcr pnp` and `kcr jlc` never auto-create `./bom.config`, reject standalone `.kicad_sch` inputs, always exclude DNP parts from placement tables, and strictly require `units == "mm"` for any JLCPCB CPL output.
- `kcr jlc` prints a colorized missing-JLCPCB-Part-# table whenever any fitted grouped BOM line lacks an LCSC/JLCPCB part number.

```sh
kcr bom --write-config bom.config
kcr bom project.kicad_pro -o output
kcr pnp project.kicad_pro --units mm -o output
kcr jlc project.kicad_pro --all-variants -o output
```

See [`kcr bom`](commands/bom.md), [`kcr pnp`](commands/pnp.md), and [`kcr jlc`](commands/jlc.md) for the full `bom.config` template and conflict rules.

## `kcr pcb-layer-step`

Both Python `kcr pcb-layer-step` and native Rust `k3 pcb-layer-step` emit self-contained ISO 10303-21 Micro-STEP alignment models directly from `FabView` with **zero Geometer or OpenCASCADE dependency**:

- **Exact analytic curves & assembly instancing**: circular pads, vias, obrounds, arcs, and holes emit true analytic STEP `CIRCLE`/`CYLINDRICAL_SURFACE` entities instanced across repeated footprints.
- **Multi-output fixture presets (`pcb-layer-step.jsonc`)**: default output targets `B.Cu` with red-highlighted `TP*` test points, plated/non-plated drill rings, and yellow board-outline/cutout bodies.

```sh
kcr pcb-layer-step --init-config --config pcb-layer-step.jsonc
kcr pcb-layer-step board.kicad_pcb --layer F.Cu -o output/step
k3 pcb-layer-step board.kicad_pcb --layer F.Cu -o output/step
```

See [`kcr pcb-layer-step`](commands/pcb-layer-step.md) for the full `pcb-layer-step.jsonc` schema, option merge ladder, and drill-color cascade.

## `kcr step` & `kcr glb` (Whole-Board 3D Assemblies)

While `pcb-layer-step` emits lightweight single-layer Micro-STEP models for fixture alignment with zero external dependencies, [`kcr step`](commands/step.md) and [`kcr glb`](commands/glb.md) (plus native Rust [`k3 step` / `k3 glb`](k3.md)) export full populated 3D PCB assemblies (real stackup FR4 core, solder mask, copper, silkscreen with knockout punch-through, drilled holes, optional via barrels, and placed embedded/external component STEP models) via Geometer `2026.12.9`:

```sh
kcr step --write-config board-3d.jsonc
kcr step board.kicad_pcb -o output/step
kcr glb board.kicad_pcb --compression draco --html -o output/glb
```

See [`kcr step`](commands/step.md) and [`kcr glb`](commands/glb.md) for `board-3d.jsonc` options, texture density (`--texture-ppm` / `--texture-ppi`), `--exclude-component-model`, and standalone HTML viewer options.

## Related Guides

- [KiCad IPC Plugin & Control Panel](../plugin.md)
- [FabView & Writers Guide](../fab.md)
- [Virtual Fab Layers](../virtual_layers.md)
- [Native Rust CLI (`k3`) Parity](k3.md)
- [Full Command Reference](commands.md)
- [Rust Workspace & Crates](../rust/index.md)
