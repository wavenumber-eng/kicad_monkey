# `kcr pcb-layer-step`

Generate a STEP model for one selected KiCad PCB layer. The default is a bottom-copper fixture-alignment model with highlighted TP* pads, drill overlays, and a separate board-outline body.

**Runtime:** Python `kcr` + Native Rust `k3`

**Configuration:** `pcb-layer-step.jsonc` (`kicad_cruncher.pcb_layer_step.config.a0`)

**Guide:** [Fabrication & Outputs: kcr pcb-layer-step](../fab.md)

## Usage

```sh
kcr pcb-layer-step [-h] [-o OUTPUT] [--config CONFIG]
                                     [--init-config] [--force-config]
                                     [--doc PCBDOC] [--layer LAYER]
                                     [--thickness-mm THICKNESS_MM]
                                     [--z-mm Z_MM]
                                     [--copper-color COPPER_COLOR]
                                     [--outline-width-mm OUTLINE_WIDTH_MM]
                                     [--outline-color OUTLINE_COLOR]
                                     [--board-cutout-color BOARD_CUTOUT_COLOR]
                                     [--exclude-poured-polygons]
                                     [--outline-only] [--no-board-outline]
                                     [--no-board-cutouts] [--no-hole-cuts]
                                     [--drill-hole-mode {auto,cut,overlay,none}]
                                     [--max-boolean-drill-cuts MAX_BOOLEAN_DRILL_CUTS]
                                     [--drill-hole-color DRILL_HOLE_COLOR]
                                     [--drill-plated-hole-color DRILL_PLATED_HOLE_COLOR]
                                     [--drill-non-plated-hole-color DRILL_NON_PLATED_HOLE_COLOR]
                                     [--drill-overlay-thickness-mm DRILL_OVERLAY_THICKNESS_MM]
                                     [--drill-minimum-diameter-mm DRILL_MINIMUM_DIAMETER_MM]
                                     [--drill-hole-shape {solid,ring}]
                                     [--drill-ring-width-mm DRILL_RING_WIDTH_MM]
                                     [--drill-plated-ring-shape {annulus,pad}]
                                     [--no-fuse] [--arc-segments ARC_SEGMENTS]
                                     [--no-color]
                                     [file]
```

## Native Rust CLI Equivalent (`k3`)

Both Python `kcr pcb-layer-step` and the standalone native Rust `k3 pcb-layer-step` binary emit self-contained ISO 10303-21 Micro-STEP directly from `FabView` with zero Geometer or OpenCASCADE dependency.

```sh
k3 pcb-layer-step [-o OUTPUT] [--doc PCBDOC] [--layer LAYER] [--thickness-mm MM] [--z-mm MM] [--outline-only] [--no-board-outline] [--no-board-cutouts] [--no-hole-cuts] [--config PATH] [--init-config] [--force-config] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad project or PCB file (optional if auto-detected in CWD) |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/pcb-layer-step) |
| `--config` `CONFIG` | path to pcb-layer-step JSON/JSONC config. If omitted, pcb-layer-step looks for pcb-layer-step.jsonc next to each input file; if missing, it creates a template and uses defaults. |
| `--init-config` | write a pcb-layer-step JSONC config template and exit without loading PCB data |
| `--force-config` | with --init-config, overwrite an existing config template |
| `--doc`, `--pcbdoc` `PCBDOC` | with .kicad_pro input, select a specific .kicad_pcb by filename, stem, or relative path |
| `--layer` `LAYER` | PCB layer selector: bottom, top, B.Cu, F.Cu, layer id, or layer name |
| `--thickness-mm` `THICKNESS_MM` | extruded layer thickness in millimeters (default: 0.035) |
| `--z-mm` `Z_MM` | bottom Z position in millimeters (default: 0) |
| `--copper-color` `COPPER_COLOR` | STEP color for selected-layer copper, #RRGGBB or name (default: #B87333) |
| `--outline-width-mm` `OUTLINE_WIDTH_MM` | board-outline body width in millimeters (default: 0.2) |
| `--outline-color` `OUTLINE_COLOR` | STEP color for board outline, #RRGGBB or name (default: #FFFF00) |
| `--board-cutout-color` `BOARD_CUTOUT_COLOR` | STEP color for interior board-cutout outline bodies (default: #FFFF00) |
| `--exclude-poured-polygons` | exclude poured-zone geometry from the selected layer |
| `--outline-only` | emit only the board outline body |
| `--no-board-outline` | do not include the board-outline body |
| `--no-board-cutouts` | do not include separate interior board-cutout outline bodies |
| `--no-hole-cuts` | do not subtract or overlay pad/via drill holes in copper geometry |
| `--drill-hole-mode` `DRILL_HOLE_MODE` | drill-hole handling: auto cuts small boards, cut uses booleans, overlay uses visible disks/rings, none omits them |
| `--max-boolean-drill-cuts` `MAX_BOOLEAN_DRILL_CUTS` | auto mode uses boolean drill cuts up to this count (default: 128) |
| `--drill-hole-color` `DRILL_HOLE_COLOR` | STEP color for drill overlays, #RRGGBB or name (default: #FFFFFF) |
| `--drill-plated-hole-color` `DRILL_PLATED_HOLE_COLOR` | STEP color for plated drill overlays when plating colors are split |
| `--drill-non-plated-hole-color` `DRILL_NON_PLATED_HOLE_COLOR` | STEP color for non-plated drill overlays when plating colors are split |
| `--drill-overlay-thickness-mm` `DRILL_OVERLAY_THICKNESS_MM` | thickness for fast drill-overlay bodies in millimeters (default: 0.001) |
| `--drill-minimum-diameter-mm` `DRILL_MINIMUM_DIAMETER_MM` | only render drills larger than this diameter in millimeters |
| `--drill-hole-shape` `DRILL_HOLE_SHAPE` | overlay drill shape: solid disk/capsule or annular ring |
| `--drill-ring-width-mm` `DRILL_RING_WIDTH_MM` | annular ring width when --drill-hole-shape ring is active |
| `--drill-plated-ring-shape` `DRILL_PLATED_RING_SHAPE` | plated drill ring source: fixed annulus or full pad shape |
| `--no-fuse` | preserve primitive-level copper and board-outline regions instead of requesting 2D copper fusion |
| `--arc-segments` `ARC_SEGMENTS` | fallback sampling resolution for elliptical pads and slots (default: 32) |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Export a top-copper Micro-STEP alignment model (zero external geometry kernel)
kcr pcb-layer-step board.kicad_pcb --layer F.Cu -o output/step
```

```sh
# Export a bottom-copper alignment model
kcr pcb-layer-step board.kicad_pcb --layer B.Cu -o output/step
```

## Related

- [kcr fab](fab.md)
- [FabView & Writers](../../fab.md)
