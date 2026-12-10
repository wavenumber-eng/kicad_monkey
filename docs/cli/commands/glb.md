# `kcr glb`

Export a populated KiCad PCB to a binary glTF 2.0 (.glb) scene via wn-geometer, with embedded PNG face textures or 3D geometry surfaces, optional Google Draco mesh compression, and per-component glTF extras.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr glb` | — | Fabrication & Manufacturing Outputs | Python `kcr` + Native Rust `k3` | `board-3d.jsonc` beside the input (`kicad_cruncher.board_3d.config.a0`, created on demand with `--write-config`) | [Fabrication & Outputs: kcr glb](../fab.md) |

## Usage

```sh
kcr glb [-h] [-o OUTPUT] [--doc DOC] [--variant VARIANT]
    [--config CONFIG] [--write-config PATH]
    [--mask-color MASK_COLOR]
    [--mask-opacity MASK_OPACITY] [--drills {cut,none}]
    [--via-barrels] [--no-via-barrels]
    [--no-outer-copper] [--inner-copper]
    [--no-inner-copper] [--no-component-copper]
    [--no-board-copper] [--no-copper-polygons]
    [--no-silkscreen] [--designators] [--no-designators]
    [--no-footprint-graphics] [--no-board-graphics]
    [--no-component-models]
    [--exclude-component-model PATTERN]
    [--embedded-only] [--no-color]
    [--compression {plain,draco}]
    [--surface-mode {texture,geometry}]
    [--texture-ppm PX_PER_MM |
    --texture-ppi PX_PER_INCH]
    [--texture-max-size PIXELS]
    [--metadata {minimal,component}] [--html]
    [--no-html]
    [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in `k3` on top of `kicad-monkey-fab` and Geometer `2026.12.9` (`glb-assembly`, C++ 2D face-texture rasterizer, and Google Draco). Supports `--html` standalone Three.js viewer generation and texture density controls (`--texture-ppm` / `--texture-ppi` / `--texture-max-size`). `--variant` DNP filtering is currently Python `kcr`-only. See the [Native Rust CLI (`k3`) Guide](../k3.md).

```sh
k3 glb [-o OUTPUT] [--doc BOARD] [--config PATH] [--write-config PATH] [--mask-color #RRGGBB] [--mask-opacity FLOAT] [--drills {cut,none}] [--via-barrels | --no-via-barrels] [--no-outer-copper] [--inner-copper | --no-inner-copper] [--no-component-copper] [--no-board-copper] [--no-copper-polygons] [--no-silkscreen] [--designators | --no-designators] [--no-footprint-graphics] [--no-board-graphics] [--no-component-models] [--exclude-component-model PATTERN] [--embedded-only] [--compression {plain,draco}] [--surface-mode {texture,geometry}] [--texture-ppm FLOAT | --texture-ppi FLOAT] [--texture-max-size N] [--metadata {minimal,component}] [--html | --no-html] [--no-color] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb or .kicad_pro; omit to discover the current project or board. |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | Output directory (default ./output/glb). |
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
| `--compression` `COMPRESSION` | Mesh compression mode (default plain). Choices: `plain`, `draco`. |
| `--surface-mode` `SURFACE_MODE` | Board face representation: baked PNG textures or 3D geometry (default texture). Choices: `texture`, `geometry`. |
| `--texture-ppm` `PX_PER_MM` | Baked face texture density in pixels per mm (1..500, default 40). Mutually exclusive with `--texture-ppi`. |
| `--texture-ppi` `PX_PER_INCH` | Baked face texture density in pixels per inch (25..12700; 1016 ppi = 40 ppm). Mutually exclusive with `--texture-ppm`. |
| `--texture-max-size` `PIXELS` | Maximum width/height in pixels for baked face textures (16..8192, default 4096). |
| `--metadata` `METADATA` | GlTF node extras richness (default component). Choices: `minimal`, `component`. |
| `--html` | Write a minimal standalone HTML viewer (<board>.html) with the GLB embedded inline. |
| `--no-html` | Do not write a standalone HTML viewer (default). |

## How It Works

`kcr glb` (and native Rust [`k3 glb`](../k3.md)) exports a populated KiCad PCB to binary glTF 2.0 (`.glb`) via Geometer `2026.12.9` (`glb-assembly`), ready for browser viewers, web documentation, and lightweight 3D previews.

- **Baked face textures vs. triangulated geometry**:
  - `--surface-mode texture` *(default)* uses Geometer's native C++ 2D rasterizer to bake solder mask, copper, and silkscreen (including knockout text and solid/stroke punch-through) into crisp PNG face textures mapped onto the top and bottom board faces, keeping mesh triangle counts low. Control resolution with `--texture-ppm` (`1..500`, default `40`), mutually exclusive `--texture-ppi` (`25..12700`, where `1016 ppi = 40 ppm`), and `--texture-max-size` (`16..8192`, default `4096`).
  - `--surface-mode geometry` triangulates copper, silkscreen, and optional internal copper directly into 3D meshes.
- **Plain or Draco compression**: `--compression plain` *(default)* writes standard uncompressed glTF 2.0; `--compression draco` applies Google Draco (`KHR_draco_mesh_compression`) via Geometer for substantially smaller files.
- **glTF node metadata (`--metadata`)**: `--metadata component` *(default)* attaches per-instance extras (`occurrence`, `kind`, `designator`, `side`, plus optional `footprint`, `value`, `model_name`) to component nodes and `{ "occurrence", "kind": "board" }` to board nodes; `--metadata minimal` keeps only occurrence identifiers.
- **Optional standalone HTML viewer (`--html`)**: Pass `--html` (or set `"html_viewer": true` in `board-3d.jsonc`) to emit a minimal, self-contained single-file Three.js reference viewer (`<board>.html`) beside `<board>.glb` with the GLB embedded inline, orbit/arcball camera controls with inertia, a filterable scene tree, and a node metadata inspector.

## Input & Configuration (`board-3d.jsonc`)

`kcr glb` reads the same `board-3d.jsonc` (`kicad_cruncher.board_3d.config.a0`) file as [`kcr step`](step.md). Run `kcr glb --write-config board-3d.jsonc` to write a commented starter config.

| `board-3d.jsonc` key | Default in `glb` | Notes |
| --- | --- | --- |
| `outer_copper` | `true` | Top and bottom copper layers (`--no-outer-copper`). |
| `inner_copper` | `false` | Internal copper layers in `geometry` mode (`--inner-copper` / `--no-inner-copper`). |
| `component_copper` / `board_copper` / `copper_polygons` | `true` | Copper ownership filters. |
| `drills` / `via_barrels` | `"cut"` / `false` | Drill/slot cuts and optional plated via barrels. |
| `silkscreen` / `designators` | `true` / `true` | Printed reference designators default to **on** in GLB (unlike STEP where they default to off). |
| `footprint_graphics` / `board_graphics` | `true` / `true` | Non-designator footprint and free board silkscreen graphics. |
| `component_models` / `exclude_component_models` | `true` / `[]` | Include 3D models and optionally exclude designators or globs (`--exclude-component-model`). |
| `embedded_only` | `false` | Resolve only `kicad-embed://` STEP payloads (`--embedded-only`). |
| `compression` | `"plain"` | `"plain"` or `"draco"` (`--compression`). |
| `surface_mode` | `"texture"` | `"texture"` (baked PNG faces) or `"geometry"` (3D copper/silk triangles). |
| `texture_pixels_per_mm` / `texture_ppi` | `40.0` / `null` | Baked face texture density (mutually exclusive: `--texture-ppm` vs `--texture-ppi`). |
| `texture_max_size` | `4096` | Maximum width or height in pixels for baked face textures (`16..8192`). |
| `metadata` | `"component"` | `"component"` or `"minimal"` glTF `extras` richness (`--metadata`). |
| `html_viewer` | `false` | Emit standalone `<board>.html` reference viewer with inline GLB (`--html` / `--no-html`). |

## Python `kcr` vs. Native Rust `k3`

Both `kcr glb` and `k3 glb` share the same `board-3d.jsonc` schema, physical board builder, Geometer `2026.12.9` `glb-assembly` backend, and standalone `--html` viewer template. `--variant` DNP filtering is currently Python `kcr`-only.

## Quick Examples

```sh
# Export a populated KiCad PCB to textured binary glTF 2.0 (.glb)
kcr glb board.kicad_pcb -o output/glb
```

```sh
# Export Draco-compressed GLB alongside a standalone embedded Three.js HTML viewer
kcr glb board.kicad_pcb --compression draco --html -o output/glb
```

```sh
# Raise baked face texture density to 80 px/mm (up to 4096 px)
kcr glb board.kicad_pcb --texture-ppm 80 --texture-max-size 4096 -o output/glb
```

```sh
# Export triangulated copper/silkscreen geometry instead of baked face textures
kcr glb board.kicad_pcb --surface-mode geometry --inner-copper -o output/glb
```

## Related

- [kcr step](step.md)
- [kcr toon](toon.md)
- [kcr pcb-svg](pcb-svg.md)
- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [Native Rust CLI (k3)](../k3.md)
