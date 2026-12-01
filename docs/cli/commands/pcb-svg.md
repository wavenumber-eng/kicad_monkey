# `kcr pcb-svg`

Generate configured A0 KiCad PCB SVG design views and optional layer outputs from .kicad_pcb or .kicad_pro files. The command uses <stem>.pcb.svg.config JSON/JSONC configs and supports geometer-backed assembly HLR overlays.

**Runtime:** Python `kcr` + Native Rust `k3`

**Configuration:** `pcb.svg.config` (`kicad_cruncher.pcb_svg.config.a0`; inherits sibling `fab.jsonc` in Python `kcr`)

**Guide:** [Rendering & Design Review: kcr pcb-svg](../rendering.md)

## Usage

```sh
kcr pcb-svg [-h] [-o OUTPUT] [--config CONFIG]
                              [--doc PCBDOC] [--views PCB_VIEWS]
                              [--layers PCB_LAYERS] [--scale PCB_SVG_SCALE]
                              [--size-unit PCB_SVG_SIZE_UNIT] [--clean-output]
                              [--embedded-only] [--cache-dir CACHE_DIR |
                              --no-cache] [--workers WORKERS] [--no-color]
                              [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in the standalone `k3` Rust binary on top of `kicad-monkey-fab` (`FabViewData`). Both Python `kcr pcb-svg` and native Rust `k3 pcb-svg` resolve embedded `kicad-embed://` STEP models first and fall back to external STEP libraries via KiCad preferences/env vars (disable fallback with `--embedded-only` or `KCR_EMBEDDED_MODELS_ONLY=1`).

```sh
k3 pcb-svg [-o OUTPUT] [--config PATH] [--doc BOARD] [--views NAMES] [--layers LAYERS] [--scale SCALE] [--size-unit UNIT] [--clean-output] [--embedded-only] [--workers N] [--cache-dir PATH | --no-cache] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad PCB or project file; optional when one .kicad_pro/.kicad_pcb is in CWD |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/pcb-svg) |
| `--config` `CONFIG` | path to kicad_cruncher.pcb_svg.config.a0 JSON/JSONC config. If omitted, pcb-svg uses <stem>.pcb.svg.config beside each input (the .kicad_pro's stem, or a lone board's own), else the folder's pcb.svg.config, writing <stem>.pcb.svg.config with the board's components when neither exists. |
| `--doc`, `--pcbdoc` `PCBDOC` | with .kicad_pro input, select a specific .kicad_pcb by filename, stem, or path |
| `--views`, `--pcb-views` `PCB_VIEWS` | comma-separated view names plus layers, all, or none |
| `--layers`, `--pcb-layers` `PCB_LAYERS` | comma-separated physical PCB layers when layer outputs are enabled |
| `--scale`, `--pcb-svg-scale` `PCB_SVG_SCALE` | SVG display scale for A0 outputs (default: config or 10.0) |
| `--size-unit`, `--pcb-svg-size-unit` `PCB_SVG_SIZE_UNIT` | SVG width/height unit suffix for A0 outputs |
| `--clean-output` | request clean output behavior in the resolved config |
| `--embedded-only` | resolve only kicad-embed:// STEP models; skip external KiCad library paths |
| `--cache-dir` `CACHE_DIR` | persistent cache directory (default: .kcr/cache beside the project or board) |
| `--no-cache` | disable the persistent cache; reuse within this run remains |
| `--workers` `WORKERS` | Geometer worker processes for model HLR projections, 1 to 64 (default: 4); workers start only for projections missing from the cache |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Render configured top/bottom assembly views
kcr pcb-svg board.kicad_pcb -o output/pcb-svg
```

```sh
# Render selected layers including FabView virtual layers
kcr pcb-svg board.kicad_pcb --layers F.Cu,DIODES_TOP,PAD_LABELS_TOP --views layers -o output/pcb-svg
```

```sh
# Enforce strict embedded-only 3D models (portable CI mode)
kcr pcb-svg board.kicad_pcb --embedded-only -o output/pcb-svg
```

```sh
# Native Rust binary invocation
k3 pcb-svg board.kicad_pcb -o output/pcb-svg
```

## Related

- [Virtual Fab Layers](../../virtual_layers.md)
- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [kcr toon](toon.md)
- [Rust Workspace](../../rust_api.md)
