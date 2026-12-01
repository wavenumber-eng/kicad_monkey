# `kcr vdoc`

Clean legacy documentation-layer artwork (shared with `kcr pcb clean`) and bake canonical FabView virtual layers (CUTOUTS, PIN1_*, DIODES_*, CAPACITORS_*, INDUCTORS_*, RESISTORS_*, ASSEMBLY_OUTLINES_*, ASSEMBLY_DESIGNATORS_*, PAD_LABELS_*) onto KiCad F.Fab/B.Fab/User.* layers as grouped native graphic items.

**Runtime:** Python `kcr` + Native Rust `k3`

**Aliases:** `kcr virtual-doc`

**Configuration:** `<stem>.vdoc.jsonc` or `vdoc.jsonc` (`kicad_cruncher.vdoc_config.a0`; shares cleanup engine with `kcr pcb clean` and inherits sibling `fab.jsonc`)

**Guide:** [Fabrication & Outputs: kcr vdoc](../fab.md)

## Usage

```sh
kcr vdoc [-h] [--doc PCBDOC] [--config CONFIG]
                           [--init-config] [--force-config]
                           [--preset {fab,fab-outlines,fab_outlines,user-only,user_only}]
                           [--layers LAYERS] [--outlines-only] [--map MAP]
                           [--variant VARIANT] [--clean | --no-clean]
                           [--clean-only] [--no-rename-layers] [--no-clear]
                           [--clear-only] [--force] [--no-backup] [--dry-run]
                           [-o OUTPUT] [--filter FILTER] [--embedded-only]
                           [--model-search-dir MODEL_SEARCH_DIR] [--ref REF]
                           [--diode-type {normal,led,schottky,zener,tvs}]
                           [--cathode-pad CATHODE_PAD] [--anode-pad ANODE_PAD]
                           [--positive-pad POSITIVE_PAD]
                           [--negative-pad NEGATIVE_PAD] [--pin1-pad PIN1_PAD]
                           [--json] [--no-color]
                           [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in the standalone `k3` Rust binary (`kicad-cruncher-cli`) on top of `kicad-monkey-fab` (`FabViewData`) with full parity across boards (`.kicad_pcb`), standalone footprints (`.kicad_mod`), and footprint libraries (`.pretty`): built-in presets (`fab`, `fab-outlines`, `user-only`), `--fab-only` / `--outlines-only`, shared documentation-layer cleanup (removes legacy Fab/User graphics and hides visible Reference/Value fields while protecting courtyards, copper, pads, and 3D models), KiCad `User.N` display naming, and collision guards.

```sh
k3 vdoc [--doc PCBDOC] [--config CONFIG] [--init-config] [--force-config] [--preset {fab,fab-outlines,user-only}] [--layers LAYERS] [--fab-only | --outlines-only] [--map MAP] [--variant VARIANT] [--clean | --no-clean] [--clean-only] [--no-rename-layers] [--no-clear] [--clear-only] [--force] [--no-backup] [--dry-run] [-o OUTPUT] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | Input .kicad_pcb, .kicad_pro, .kicad_mod, or .pretty footprint library (auto-detects single board/project/library in cwd) |

## Options

| Flag | Description |
| --- | --- |
| `--doc` `PCBDOC` | Board filename/stem when input is .kicad_pro |
| `--config` `CONFIG` | Path to vdoc.jsonc |
| `--init-config` | Write a commented default vdoc.jsonc template and exit |
| `--force-config` | Overwrite an existing config file when used with --init-config |
| `--preset` `PRESET` | Target layer layout preset: fab (default: F.Fab/B.Fab get outlines+designators), fab-outlines (F.Fab/B.Fab get outlines only, designators on User.6/7), or user-only (all virtual layers on User.1..User.9) |
| `--layers` `LAYERS` | Comma-separated canonical virtual layer keys to bake (default: all configured layers) |
| `--outlines-only`, `--fab-only` | Bake only assembly outlines (F.Fab / B.Fab) without diodes, passives, Pin 1 markers, cutouts, or designators |
| `--map` `MAP` | Explicit virtual-to-KiCad layer mapping KEY=LAYER (repeatable or comma-separated) |
| `--variant` `VARIANT` | Board assembly variant name |
| `--clean` | Run shared PCB doc-layer cleanup before baking (overrides vdoc.jsonc clean.enabled) |
| `--no-clean` | Skip PCB doc-layer cleanup before baking |
| `--clean-only` | Run the shared PCB doc-layer cleanup without baking new virtual layers |
| `--no-rename-layers` | Do not set KiCad User.N layer display names from baked virtual layers |
| `--no-clear` | Keep previously baked Virtual_* groups instead of clearing before baking |
| `--clear-only` | Remove baked Virtual_* groups for the selected layers without baking new items |
| `--force` | Allow baking onto KiCad layers that still hold non-virtual artwork |
| `--no-backup` | Skip creating a <board>.kicad_pcb.bak backup when editing in place |
| `--dry-run` | Preview cleanup and baked virtual layers without modifying the PCB |
| `-o`, `--output` `OUTPUT` | Write the baked .kicad_pcb / .kicad_mod / .pretty to a separate file or directory |
| `--filter` `FILTER` | Glob filter for .kicad_mod filenames/stems when targeting a .pretty library |
| `--embedded-only` | Resolve only embedded kicad-embed:// STEP models; skip external KiCad 3D libraries |
| `--model-search-dir` `MODEL_SEARCH_DIR` | Additional 3D model search directory for footprint library mode (repeatable) |
| `--ref` `REF` | Override transient classification reference (e.g. D1, C1, R1, U1) in footprint mode |
| `--diode-type` `DIODE_TYPE` | Explicit diode subtype override in footprint library mode |
| `--cathode-pad` `CATHODE_PAD` | Explicit cathode pad name override (e.g. 1, K) in footprint library mode |
| `--anode-pad` `ANODE_PAD` | Explicit anode pad name override (e.g. 2, A) in footprint library mode |
| `--positive-pad` `POSITIVE_PAD` | Explicit positive pad name override in footprint library mode |
| `--negative-pad` `NEGATIVE_PAD` | Explicit negative pad name override in footprint library mode |
| `--pin1-pad` `PIN1_PAD` | Explicit Pin 1 pad name override in footprint library mode |
| `--json` | Emit machine-readable JSON report (footprint library mode) |
| `--no-color` | Disable ANSI colors and animated spinners |

## Examples

```sh
# Create a starter vdoc.jsonc (default 'fab' preset + shared clean enabled)
kcr vdoc --init-config --config vdoc.jsonc
```

```sh
# Preview cleanup and virtual-layer baking without modifying the board
kcr vdoc board.kicad_pcb --dry-run
```

```sh
# Default 'fab' preset: clean F.Fab/B.Fab/User.* and bake outlines+designators onto F.Fab/B.Fab
kcr vdoc board.kicad_pcb -o baked.kicad_pcb
```

```sh
# Put outlines on F.Fab/B.Fab and push designators onto User.6/User.7
kcr vdoc board.kicad_pcb --preset fab-outlines -o baked.kicad_pcb
```

```sh
# Keep all virtual layers on User.1..User.9 (without touching F.Fab/B.Fab)
kcr vdoc board.kicad_pcb --preset user-only --no-clean -o baked.kicad_pcb
```

```sh
# Bake assembly outlines + diode/passive/pin1 symbols into a .pretty library (or --fab-only for outlines only)
kcr vdoc MyParts.pretty -o MyParts_vdoc.pretty
kcr vdoc MyParts.pretty --fab-only -o MyParts_fab.pretty
```

```sh
# Run only the shared documentation-layer cleanup without baking
kcr vdoc board.kicad_pcb --clean-only
```

```sh
# Clear previously baked Virtual_* groups
kcr vdoc board.kicad_pcb --clear-only
```

## Related

- [Virtual Fab Layers Guide](../../virtual_layers.md)
- [kcr fab](fab.md)
- [kcr pcb](pcb.md)
- [Rust Workspace](../../rust_api.md)
