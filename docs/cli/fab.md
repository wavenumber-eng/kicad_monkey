# Fabrication, `vdoc` & Micro-STEP CLI

## `kcr fab` (`gerbz`, `ipc2581`)

Generates analytic fabrication outputs from `KiCadFabView` (Python) or `FabViewData` (native Rust `k3`) using `fab.jsonc`:

- **Clean re-runs by default**: overwrites existing outputs and prunes stale Gerber files from previous runs while printing a per-layer summary table with item counts, diagnostics, and timings.
- **KiCad-native defaults**: `fab.jsonc` emits KiCad copper, mask, paste, silkscreen, `.GM1` board profile, Excellon NC drill/slot files, and configured virtual layers cleanly (Altium-only `pad_masters`, `keepout`, `drill_guide`, and `drill_drawing` default to `false` and are skipped when absent).

```sh
kcr fab --init-config --config fab.jsonc
kcr fab board.kicad_pcb -o output/fab
kcr gerbz board.kicad_pcb --virtual-layers CUTOUTS,PIN1_TOP,DIODES_TOP -o output/gerbers
kcr ipc2581 board.kicad_pcb -o output/ipc2581
```

## `kcr vdoc` (`virtual-doc`)

Cleans legacy documentation-layer artwork (sharing the safe cleanup engine with `kcr pcb clean` — removing legacy `F.Fab`/`B.Fab`/`User.*` graphics and hiding visible `Reference`/`Value` fields without ever deleting mandatory fields, pads, 3D models, copper, `Edge.Cuts`, silkscreen, mask, paste, or `*.CrtYd` courtyards) and bakes any subset of the 17 virtual fab layers into native KiCad graphics grouped under `Virtual_<LAYER_KEY>` with readable KiCad `User.N` display names.

Three built-in layout presets (`layer_preset` in `vdoc.jsonc` or `--preset` on CLI):

- **`fab` (default)**: `F.Fab` / `B.Fab` carry **both** assembly outlines and fitted designators; `CUTOUTS`, `PIN1_*`, `DIODES_*` map to `User.1`..`User.5`.
- **`fab-outlines`**: `F.Fab` / `B.Fab` carry assembly outlines only; fitted designators move to `User.6` / `User.7`.
- **`user-only`**: all virtual layers stay on `User.1`..`User.9` (`Eco1.User` / `Eco2.User` for `PAD_LABELS_*`).

```sh
kcr vdoc --init-config --config vdoc.jsonc
kcr vdoc board.kicad_pcb --dry-run
kcr vdoc board.kicad_pcb -o baked.kicad_pcb
kcr vdoc board.kicad_pcb --preset fab-outlines -o baked.kicad_pcb
kcr vdoc board.kicad_pcb --preset user-only --no-clean -o baked.kicad_pcb
kcr vdoc MyParts.pretty -o MyParts_vdoc.pretty
kcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty
kcr vdoc board.kicad_pcb --clean-only
kcr vdoc board.kicad_pcb --clear-only
```

## `kcr pcb-layer-step`

Both Python `kcr pcb-layer-step` and the standalone native Rust `k3 pcb-layer-step` binary emit self-contained ISO 10303-21 Micro-STEP directly from `FabView` with zero Geometer or OpenCASCADE dependency:

```sh
# Python kcr (pure-Python instanced Micro-STEP)
kcr pcb-layer-step board.kicad_pcb --layer F.Cu -o output/step

# Native Rust binary (pure-Rust AP214 Micro-STEP)
k3 pcb-layer-step board.kicad_pcb --layer F.Cu -o output/step
```

See the [Full Command Reference](commands.md) for every flag.
