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
