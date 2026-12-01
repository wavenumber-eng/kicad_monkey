# `kcr toon`

Generate top/bottom KiCad Toon SVGs with board-aware model clipping using Python Monkey.

**Runtime:** Python `kcr` + Native Rust `k3`

**Configuration:** `pcb.svg.config` / `toon.config` (Toon shaded preset)

**Guide:** [Rendering & Design Review: kcr toon](../rendering.md)

## Usage

```sh
kcr toon [-h] [-o OUTPUT] [--side {top,bottom,both}]
                           [--footprint FOOTPRINT] [--assembly] [--doc PCBDOC]
                           [--variant VARIANT | --all-variants]
                           [--theme {saved,white,black,blue,red,purple,yellow,green} |
                           --soldermask-color SOLDERMASK_COLOR]
                           [--config CONFIG] [--write-config WRITE_CONFIG]
                           [--embedded-only] [--workers WORKERS]
                           [--cache-dir CACHE_DIR | --no-cache]
                           [--timings TIMINGS] [--no-color]
                           [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in the standalone `k3` Rust binary on top of `kicad-monkey-fab` (`FabViewData`) with solder-mask themes (`saved`, `white`, `black`, `blue`, `red`, `purple`, `yellow`, `green`), variant DNP filtering, and persistent caching. Both Python `kcr toon` and Rust `k3 toon` resolve embedded `kicad-embed://` STEP models first and automatically fall back to external STEP models (and `.wrl` -> `.step`/`.stp` siblings) via KiCad preferences/env vars unless `--embedded-only` or `KCR_EMBEDDED_MODELS_ONLY=1` is set.

```sh
k3 toon [-o OUTPUT] [--doc BOARD] [--side {top,bottom,both}] [--assembly] [--footprint REF] [--variant NAME | --all-variants] [--theme THEME | --soldermask-color #RRGGBB] [--embedded-only] [--config PATH] [--write-config PATH] [--workers N] [--cache-dir PATH | --no-cache] [--timings PATH] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad board/project; auto-detect one in current directory |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/toon) |
| `--side` `SIDE` |  |
| `--footprint` `FOOTPRINT` |  |
| `--assembly` |  |
| `--doc`, `--pcbdoc` `PCBDOC` |  |
| `--variant` `VARIANT` |  |
| `--all-variants` |  |
| `--theme` `THEME` |  |
| `--soldermask-color` `SOLDERMASK_COLOR` |  |
| `--config` `CONFIG` |  |
| `--write-config` `WRITE_CONFIG` |  |
| `--embedded-only` | resolve only kicad-embed:// STEP models; skip external KiCad library paths |
| `--workers` `WORKERS` |  |
| `--cache-dir` `CACHE_DIR` | persistent cache directory (default: .kcr/cache beside the project or board) |
| `--no-cache` | disable the persistent cache; reuse within this run remains |
| `--timings` `TIMINGS` |  |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Render shaded top and bottom illustrated PCB SVGs
kcr toon board.kicad_pcb -o output/toon
```

```sh
# Render top view with a green solder-mask theme and assembly designators
k3 toon board.kicad_pcb --side top --theme green --assembly -o output/toon
```

```sh
# Strict embedded-only mode (for CI portability checks)
kcr toon board.kicad_pcb --embedded-only -o output/toon
```

## Related

- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [kcr pcb-svg](pcb-svg.md)
- [Virtual Fab Layers](../../virtual_layers.md)
- [Rust Workspace](../../rust_api.md)
