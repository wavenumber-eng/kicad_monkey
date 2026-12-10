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
