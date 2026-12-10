# `kcr step`

Export a populated KiCad PCB (board stack, copper, solder mask, silkscreen, and placed 3D component models) to an AP242 or AP214 STEP assembly using wn-geometer.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr step` | — | Fabrication & Manufacturing Outputs | Python `kcr` + Native Rust `k3` | `board-3d.jsonc` beside the input (`kicad_cruncher.board_3d.config.a0`, created on demand with `--write-config`) | [Fabrication & Outputs: kcr step](../fab.md) |

## Usage

```sh
kcr step [-h] [-o OUTPUT] [--doc DOC] [--variant VARIANT]
    [--config CONFIG] [--write-config PATH]
    [--mask-color MASK_COLOR]
    [--mask-opacity MASK_OPACITY] [--drills {cut,none}]
    [--via-barrels] [--no-via-barrels]
    [--no-outer-copper] [--inner-copper]
    [--no-inner-copper] [--no-component-copper]
    [--no-board-copper] [--no-copper-polygons]
    [--no-silkscreen] [--designators]
    [--no-designators] [--no-footprint-graphics]
    [--no-board-graphics] [--no-component-models]
    [--exclude-component-model PATTERN]
    [--embedded-only] [--no-color]
    [--step-schema {ap214,ap242}]
    [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in `k3` on top of `kicad-monkey-fab`, `geometer-micro-step`, and Geometer `2026.12.9` (`step-assembly`). Bare boards write Micro-STEP directly without launching `geometer`. `--variant` DNP filtering is currently Python `kcr`-only. See the [Native Rust CLI (`k3`) Guide](../k3.md).

```sh
k3 step [-o OUTPUT] [--doc BOARD] [--config PATH] [--write-config PATH] [--mask-color #RRGGBB] [--mask-opacity FLOAT] [--drills {cut,none}] [--via-barrels | --no-via-barrels] [--no-outer-copper] [--inner-copper | --no-inner-copper] [--no-component-copper] [--no-board-copper] [--no-copper-polygons] [--no-silkscreen] [--designators | --no-designators] [--no-footprint-graphics] [--no-board-graphics] [--no-component-models] [--exclude-component-model PATTERN] [--embedded-only] [--step-schema {ap214,ap242}] [--no-color] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb or .kicad_pro; omit to discover the current project or board. |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | Output directory (default ./output/step). |
| `--doc`, `--pcbdoc` `DOC` | Select a .kicad_pcb file when opening a .kicad_pro project. |
| `--variant` `VARIANT` | Named KiCad project variant (omits DNP components). |
| `--config` `CONFIG` | Settings file (defaults to board-3d.jsonc beside the input). |
| `--write-config` `PATH` | Write a commented starter board-3d.jsonc file and exit. |
| `--mask-color` `MASK_COLOR` | Solder mask color override in #RRGGBB format. |
| `--mask-opacity` `MASK_OPACITY` | Solder mask opacity override from 0 to 1. |
| `--drills` `DRILLS` | Cut drilled holes and slots through board slabs, or omit cuts (default cut). Choices: `cut`, `none`. |
| `--via-barrels` | Emit hollow cylindrical copper barrels inside plated vias and PTH holes. |
| `--no-via-barrels` | Omit plated via barrels (default). |
| `--no-outer-copper` | Omit top and bottom outer copper layers. |
| `--inner-copper` | Include internal copper layers (omitted by default in STEP and GLB). |
| `--no-inner-copper` | Omit internal copper layers without changing board thickness (default). |
| `--no-component-copper` | Omit footprint-owned copper. |
| `--no-board-copper` | Omit free board-level copper. |
| `--no-copper-polygons` | Omit poured copper zones. |
| `--no-silkscreen` | Omit silkscreen ink from both board faces. |
| `--designators` | Include printed reference designators (default on in GLB, off in STEP). |
| `--no-designators` | Hide printed reference designators (default in STEP). |
| `--no-footprint-graphics` | Hide other footprint-owned silkscreen graphics. |
| `--no-board-graphics` | Hide free board-level silkscreen graphics. |
| `--no-component-models` | Omit component-owned 3D models. |
| `--exclude-component-model` `PATTERN` | Exclude component 3D models matching a designator or glob pattern (repeatable, e.g. J1 or SH*). |
| `--embedded-only` | Resolve only kicad-embed:// STEP models; skip external KiCad library paths. |
| `--no-color` | Disable ANSI colors and animated spinners. |
| `--step-schema` `STEP_SCHEMA` | STEP application protocol (default ap242). Choices: `ap214`, `ap242`. |

## How It Works

`kcr step` (and native Rust [`k3 step`](../k3.md)) exports a complete 3D KiCad PCB assembly to ISO 10303-21 STEP (`AP242` by default, or `AP214` via `--step-schema ap214`).

- **Board stackup & physical layers**: Reads real dielectric and copper layer thicknesses from the board stackup (falling back to a 1.6 mm core when stackup data is absent), extrudes FR4 substrate, top/bottom solder mask, outer copper, silkscreen ink (with knockout text and solid/stroke punch-through honored), and optional inner copper or plated via barrels.
- **Zero-dependency bare boards vs. populated assemblies**: When no component 3D models are emitted (`--no-component-models`, or a board without STEP models), `step` writes the board directly via `geometer.micro_step` / `geometer-micro-step` without launching `geometer`. When component STEP models are included, Geometer `2026.12.9` (`step-assembly`) merges the bare-board Micro-STEP with every resolved `kicad-embed://` or external `.step`/`.stp` model (deduplicated and placed with each footprint's full 3D offset, rotation, and mirror transform) and names each instance by component designator (for example `U1`, `J2`).
- **Compact defaults for MCAD**: For fast, clean mechanical CAD assemblies, `inner_copper`, `designators`, and `via_barrels` all default to **off** in STEP. Pass `--inner-copper`, `--designators`, or `--via-barrels` (or set them in `board-3d.jsonc`) when you need them.

## Input & Configuration (`board-3d.jsonc`)

1. **Input resolution**: Accepts `.kicad_pcb` or `.kicad_pro` (use `--doc` / `--pcbdoc` to select a board inside a project). When omitted, auto-detects a single `.kicad_pro` or `.kicad_pcb` in the current directory.
2. **`board-3d.jsonc` discovery**: Loads `--config <PATH>` if passed, or a sibling `board-3d.jsonc` beside the input board/project if present. Run `kcr step --write-config board-3d.jsonc` to generate a commented starter config (`kicad_cruncher.board_3d.config.a0`) and exit.
3. **CLI flags override config values**: Every command-line flag takes precedence over the corresponding field in `board-3d.jsonc`.

| `board-3d.jsonc` key | Default in `step` | Notes |
| --- | --- | --- |
| `outer_copper` | `true` | Top and bottom copper layers (`--no-outer-copper`). |
| `inner_copper` | `false` | Internal copper layers (`--inner-copper` / `--no-inner-copper`); omitting them preserves exact total board thickness. |
| `component_copper` / `board_copper` / `copper_polygons` | `true` | Ownership filters: footprint-owned copper, free board copper, and poured zones (`--no-component-copper`, `--no-board-copper`, `--no-copper-polygons`). |
| `drills` | `"cut"` | `"cut"` subtracts plated/NPTH holes and slots from board slabs; `"none"` skips cuts (`--drills`). |
| `via_barrels` | `false` | Hollow cylindrical copper barrels in plated vias/PTH holes (`--via-barrels` / `--no-via-barrels`). |
| `silkscreen` | `true` | Master toggle for top/bottom silkscreen ink (`--no-silkscreen`). |
| `designators` | `false` | Printed reference designators (`--designators` / `--no-designators`); off by default in STEP, on by default in GLB. |
| `footprint_graphics` / `board_graphics` | `true` | Non-designator footprint silkscreen graphics and free board silkscreen graphics. |
| `component_models` | `true` | Emit resolved 3D STEP component models (`--no-component-models`). |
| `exclude_component_models` | `[]` | Case-insensitive designator or glob patterns to omit (e.g. `["J1", "SH*"]`; repeatable `--exclude-component-model`). |
| `board_models` | `true` | Shared schema parity key with Altium (`board-3d.jsonc`). |
| `embedded_only` | `false` | Resolve only `kicad-embed://` STEP payloads (`--embedded-only`). |
| `mask_color` / `mask_opacity` | Stackup / `0.85` | Solder mask `#RRGGBB` override and opacity `0..1`. |
| `step_schema` | `"ap242"` | `"ap242"` or `"ap214"` (`--step-schema`). |

## Python `kcr` vs. Native Rust `k3`

Both `kcr step` and `k3 step` share the same `board-3d.jsonc` schema (`kicad_cruncher.board_3d.config.a0`), physical board builder, Micro-STEP writer, and Geometer `2026.12.9` `step-assembly` backend. `--variant` DNP filtering is currently Python `kcr`-only.

## Quick Examples

```sh
# Export a populated KiCad PCB to an AP242 STEP assembly (inner copper, designators, and via barrels off by default)
kcr step board.kicad_pcb -o output/step
```

```sh
# Write a commented starter board-3d.jsonc configuration file
kcr step --write-config board-3d.jsonc
```

```sh
# Include internal copper and printed designators, and exclude mechanical shield models
kcr step board.kicad_pcb --inner-copper --designators --exclude-component-model "SH*" -o output/step
```

```sh
# Strict embedded-only mode (resolve only kicad-embed:// STEP payloads)
kcr step board.kicad_pcb --embedded-only -o output/step
```

## Related

- [kcr glb](glb.md)
- [kcr pcb-layer-step](pcb-layer-step.md)
- [kcr toon](toon.md)
- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [Native Rust CLI (k3)](../k3.md)
