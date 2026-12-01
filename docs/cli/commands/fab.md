# `kcr fab`

Generate analytic fabrication outputs directly from KiCadFabView: Gerber X2/X1, Excellon NC drill, IPC-2581 Rev B, Pick-and-Place, BOM, pure-Python Micro-STEP, and all 17 virtual fab layers.

**Runtime:** Python `kcr` + Native Rust `k3`

**Aliases:** `kcr gerbz`, `kcr ipc2581`

**Configuration:** `fab.jsonc` (`kicad_cruncher.fab_config.a0`)

**Guide:** [Fabrication & Outputs: kcr fab](../fab.md)

## Usage

```sh
kcr fab [-h] [--doc PCBDOC] [--config CONFIG]
                          [--init-config] [--force-config] [-o OUTPUT]
                          [--stem STEM] [--variant VARIANT] [--gerbers]
                          [--no-gerbers] [--ipc2581] [--pnp] [--bom]
                          [--micro-step] [--virtual-layers VIRTUAL_LAYERS]
                          [--no-virtual-layers] [--bake] [--force-bake]
                          [--examples EXAMPLES] [--dry-run] [--no-color]
                          [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in the standalone `k3` Rust binary (`kicad-cruncher-cli`) on top of `kicad-monkey-fab` (`FabViewData`). Both Python `kcr fab` and native Rust `k3 fab` overwrite existing outputs cleanly (pruning stale Gerbers on re-run) and default Altium-only flags (`pad_masters`, `keepout`, `drill_guide`, `drill_drawing`) to `false`.

```sh
k3 fab [--doc PCBDOC] [--config CONFIG] [--init-config] [--force-config] [-o OUTPUT] [--stem STEM] [--variant VARIANT] [--all] [--gerbers | --no-gerbers] [--drill | --no-drill] [--ipc2581] [--svg] [--layer-svgs] [--pnp] [--bom] [--micro-step] [--virtual-layers LIST | --no-virtual-layers] [--bake] [--force-bake] [--dry-run] [--aux-origin] [--no-silk] [--x1] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | Input .kicad_pcb or .kicad_pro (auto-detects single board/project in cwd) |

## Options

| Flag | Description |
| --- | --- |
| `--doc` `PCBDOC` | Board filename/stem when input is .kicad_pro |
| `--config` `CONFIG` | Path to fab.jsonc |
| `--init-config` | Write a commented default fab.jsonc template and exit |
| `--force-config` | Overwrite an existing config file when used with --init-config |
| `-o`, `--output` `OUTPUT` | Output directory (default: ./output/fab) |
| `--stem` `STEM` | Override output filename stem |
| `--variant` `VARIANT` | Board assembly variant name |
| `--gerbers` | Enable Gerber + NC Drill outputs |
| `--no-gerbers` | Disable Gerber + NC Drill outputs |
| `--ipc2581` | Enable IPC-2581 Rev B (.cvg) output |
| `--pnp` | Enable Pick-and-Place CSV output |
| `--bom` | Enable BOM CSV output |
| `--micro-step` | Enable pure-Python Micro-STEP output |
| `--virtual-layers` `VIRTUAL_LAYERS` | Comma-separated canonical virtual layer keys to emit (e.g. CUTOUTS,PIN1_TOP,DIODES_TOP) |
| `--no-virtual-layers` | Disable all virtual layers and profile cutout callouts |
| `--bake` | Also bake configured virtual layers onto KiCad User.* layers in the board |
| `--force-bake` | Overwrite occupied KiCad User.* layers when --bake is set |
| `--examples` `EXAMPLES` | Max diagnostic examples printed per code (default: 3) |
| `--dry-run` | Compute all outputs and report counts without writing files |
| `--no-color` | Disable ANSI colors and animated spinners |

## Examples

```sh
# Generate a starter commented fab.jsonc template
kcr fab --init-config --config fab.jsonc
```

```sh
# Write Gerber X2 + Excellon NC drill + enabled virtual fab layers
kcr fab board.kicad_pcb -o output/fab
```

```sh
# Emit IPC-2581B, Pick-and-Place, BOM, and Micro-STEP
kcr fab board.kicad_pcb --ipc2581 --pnp --bom --micro-step -o output/fab
```

```sh
# Alias shorthands
kcr gerbz board.kicad_pcb -o output/gerbers
kcr ipc2581 board.kicad_pcb -o output/ipc2581
```

## Related

- [FabView & Writers Guide](../../fab.md)
- [Virtual Fab Layers](../../virtual_layers.md)
- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [kcr vdoc](vdoc.md)
- [Rust Workspace](../../rust_api.md)
