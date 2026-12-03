# `kcr vdoc`

Clean legacy documentation-layer artwork (shared with `kcr pcb clean`) and bake canonical FabView virtual layers (CUTOUTS, PIN1_*, DIODES_*, CAPACITORS_*, INDUCTORS_*, RESISTORS_*, ASSEMBLY_OUTLINES_*, ASSEMBLY_DESIGNATORS_*, PAD_LABELS_*) onto KiCad F.Fab/B.Fab/User.* layers as grouped native graphic items.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr vdoc` | `kcr virtual-doc` | Fabrication & Manufacturing Outputs | Python `kcr` + Native Rust `k3` | `<stem>.vdoc.jsonc` or `vdoc.jsonc` (`kicad_cruncher.vdoc_config.a0`; inherits sibling `fab.jsonc`) | [Fabrication & Outputs: kcr vdoc](../fab.md) |

## Usage

```sh
kcr vdoc [-h] [--doc PCBDOC] [--live] [--ipc-socket SOCKET]
    [--ipc-timeout MS] [--reload]
    [--reload-kicad-cli PATH] [--cache-dir CACHE_DIR |
    --no-cache] [--config CONFIG] [--init-config]
    [--force-config]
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

Implemented natively in `k3` on top of `kicad-monkey-fab` across boards (`.kicad_pcb`), standalone footprints (`.kicad_mod`), and footprint libraries (`.pretty`). Live IPC (`--live`/`--reload`) and `.kcr/cache` options remain Python `kcr`-only. See the [Native Rust CLI (`k3`) Guide](../k3.md).

```sh
k3 vdoc [--doc PCBDOC] [--config CONFIG] [--init-config] [--force-config] [--preset {fab,fab-outlines,user-only}] [--layers LAYERS] [--fab-only | --outlines-only] [--map MAP] [--variant VARIANT] [--clean | --no-clean] [--clean-only] [--no-rename-layers] [--no-clear] [--clear-only] [--force] [--no-backup] [--dry-run] [--filter GLOB] [--embedded-only] [--model-search-dir DIR] [--ref REF] [--diode-type TYPE] [--cathode-pad PAD] [--anode-pad PAD] [--positive-pad PAD] [--negative-pad PAD] [--pin1-pad PAD] [--json] [-o OUTPUT] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | Input .kicad_pcb, .kicad_pro, .kicad_mod, or .pretty footprint library (auto-detects single board/project/library in cwd) |

## Options

| Flag | Description |
| --- | --- |
| `--doc` `PCBDOC` | Board filename/stem when input is .kicad_pro |
| `--live` | Refresh generated Fab layers on the open PCB through KiCad IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--reload` | Save, apply the verified footprint-owned bake, and reload the PCB (clears undo) |
| `--reload-kicad-cli` `PATH` | Explicit kicad-cli executable for scratch reload verification |
| `--cache-dir` `CACHE_DIR` | Persistent cache directory (default: .kcr/cache beside the project or board). Mutually exclusive with `--no-cache`. |
| `--no-cache` | Disable the persistent cache; reuse within this run remains. Mutually exclusive with `--cache-dir`. |
| `--config` `CONFIG` | Path to vdoc.jsonc |
| `--init-config` | Write a commented default vdoc.jsonc template and exit |
| `--force-config` | Overwrite an existing config file when used with --init-config |
| `--preset` `PRESET` | Target layer layout preset: fab (default: F.Fab/B.Fab get outlines+designators), fab-outlines (F.Fab/B.Fab get outlines only, designators on User.6/7), or user-only (all virtual layers on User.1..User.9). Choices: `fab`, `fab-outlines`, `fab_outlines`, `user-only`, `user_only`. |
| `--layers` `LAYERS` | Comma-separated canonical virtual layer keys to bake (default: all configured layers) |
| `--outlines-only`, `--fab-only` | Bake only assembly outlines (F.Fab / B.Fab) without diodes, passives, Pin 1 markers, cutouts, or designators |
| `--map` `MAP` | Explicit virtual-to-KiCad layer mapping KEY=LAYER (repeatable or comma-separated) |
| `--variant` `VARIANT` | Board assembly variant name |
| `--clean` | Run shared PCB doc-layer cleanup before baking (overrides vdoc.jsonc clean.enabled). Mutually exclusive with `--no-clean`. |
| `--no-clean` | Skip PCB doc-layer cleanup before baking. Mutually exclusive with `--clean`. |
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
| `--diode-type` `DIODE_TYPE` | Explicit diode subtype override in footprint library mode. Choices: `normal`, `led`, `schottky`, `zener`, `tvs`. |
| `--cathode-pad` `CATHODE_PAD` | Explicit cathode pad name override (e.g. 1, K) in footprint library mode |
| `--anode-pad` `ANODE_PAD` | Explicit anode pad name override (e.g. 2, A) in footprint library mode |
| `--positive-pad` `POSITIVE_PAD` | Explicit positive pad name override in footprint library mode |
| `--negative-pad` `NEGATIVE_PAD` | Explicit negative pad name override in footprint library mode |
| `--pin1-pad` `PIN1_PAD` | Explicit Pin 1 pad name override in footprint library mode |
| `--json` | Emit machine-readable JSON report (footprint library mode) |
| `--no-color` | Disable ANSI colors and animated spinners |

## How It Works

`kcr vdoc` (alias `kcr virtual-doc`) turns `FabView` virtual fabrication layers into native KiCad graphic primitives (`gr_line`/`gr_arc`/`gr_circle`/`gr_poly` on boards, or `fp_*` inside footprints) grouped under `Virtual_<LAYER_KEY>`. It works seamlessly on:

- **KiCad boards & projects** (`.kicad_pcb`, `.kicad_pro`) — cleans legacy doc artwork on `F.Fab`/`B.Fab`/`User.*`, assigns readable KiCad `User.N` display names, and bakes up to all 17 canonical virtual layers.
- **Standalone footprints & footprint libraries** (`.kicad_mod`, `.pretty`) — cleans footprint doc layers and bakes 3D HLR assembly outlines, Pin 1 markers, diode/capacitor/inductor/resistor polarity symbols, and pad labels directly into library parts.

> [!IMPORTANT] **In-place edit by default**
> When `-o` / `--output` is omitted, `kcr vdoc` edits the input board or footprint(s) **in place** after saving a `<file>.bak` backup (unless `--no-backup` or `backup: false` is set). Always preview unfamiliar targets with `--dry-run` first.

## Live Fab Layers (`--live` & `--reload`)

With KiCad's IPC API enabled, the target PCB open in KiCad, and a compatible `kicad-python` client installed in the same Python environment as `kcr`, you can bake virtual layers directly from the live editor snapshot (including unsaved placement edits):

```sh
kcr vdoc board.kicad_pcb --live --dry-run
kcr vdoc board.kicad_pcb --live -o preview.kicad_pcb
kcr vdoc board.kicad_pcb --live --reload
```

- **Footprint-owned vs. board-scope graphics**: By default, live mode bakes front and back assembly outlines onto `F.Fab` and `B.Fab`. Outlines, assembly designators, diodes, resistors, capacitors, and inductors are attached directly to their placed footprints so they move and rotate with their parts; `CUTOUTS` stays at board scope.
- **Native KiCad front/back `User.N` layer pairs**: In both file bakes and live reloads, whenever a category maps to distinct front and back `User.N` layers (even nonadjacent ones like `User.12` and `User.16`), `kcr vdoc` enables **both** layers even if one side is empty, sets their KiCad layer types to `front` and `back`, and assigns matching display-name suffixes such as `F.Capacitors` and `B.Capacitors`. KiCad natively pairs those layers on `F` flips in both directions. `CUTOUTS` stays Auxiliary (`user`), `F.Fab`/`B.Fab` remain the native Fab pair, `pcb clean` and `vdoc` preserve paired `front`/`back` `User.N` settings across clean/rebake cycles, and rebaking regenerates from each footprint's current side to clear graphics left behind by earlier flips. Pass `--no-rename-layers` or set `rename_user_layers: false` to retain existing display names. Direct IPC cutout bakes (without `--reload`) still require the target layer to be enabled in Board Setup; copper destinations are rejected.
- **Selecting layers and styles**: Use `--layers` and `--map` just like file mode, e.g.:
  ```sh
  kcr vdoc board.kicad_pcb --live --dry-run \
      --layers ASSEMBLY_DESIGNATORS_TOP,CAPACITORS_TOP \
      --map ASSEMBLY_DESIGNATORS_TOP=User.4,CAPACITORS_TOP=User.12
  ```
  Live mode reads the same `vdoc.jsonc` / sibling `fab.jsonc` `virtual_layers` styles, variant settings, and `assembly_outlines.exclude_models` rules as file mode.
- **Why `--reload` exists**: A `CUTOUTS`-only live bake applies directly over IPC in one KiCad undo step. On KiCad nightly builds (exercised on `10.99.0-7077-g1501ef4a4b` with `kicad-python 0.10.0.dev0`), IPC `CreateItems` reports success when adding children to a placed footprint but drops them on commit. `--reload` works around this safely by validating the baked copy in a scratch `kicad-cli` session (`--reload-kicad-cli`), saving and backing up the open PCB, and reloading the verified board via `RevertDocument` (which clears PCB undo history). If the board changes while the bake is running, the snapshot hash check aborts cleanly so you can retry against the updated board.

## Target Auto-Detection & Config Discovery

### Board-Before-Footprint Auto-Detection
When the positional `file` argument is omitted, `kcr vdoc` probes the current working directory in strict priority order:

1. Single `*.kicad_pro` (board mode; `--doc` disambiguates multi-board projects).
2. Single `*.kicad_pcb` (board mode).
3. Current directory itself ends in `.pretty` (footprint library mode).
4. Single `*.pretty` subdirectory in CWD (footprint library mode).
5. Single `*.kicad_mod` file in CWD (single-footprint mode).

Boards and projects **always** win over `.pretty` / `.kicad_mod` directories when both exist in the same folder.

### Config Discovery: Boards vs Footprints

| Mode | Discovery Order | Auto-Creates `vdoc.jsonc`? |
| --- | --- | --- |
| **Board** (`.kicad_pcb` / `.kicad_pro`) | 1. `--config <path>` (errors if missing)<br>2. `<pcb_dir>/<stem>.vdoc.jsonc`<br>3. `<pcb_dir>/vdoc.jsonc`<br>4. Auto-create `<pcb_dir>/<stem>.vdoc.jsonc` | **Yes** — unless `--dry-run` is set |
| **Footprint** (`.kicad_mod` / `.pretty`) | 1. `--config <path>` (errors if missing)<br>2. `<search_root>/vdoc.jsonc`<br>3. `<search_root.parent>/vdoc.jsonc` (when `search_root` is `.pretty`)<br>4. In-memory defaults | **Never** |

`--init-config` writes a commented template (defaulting to `<pcb_dir>/<stem>.vdoc.jsonc` when a board/project is resolved, else `./vdoc.jsonc`) and exits immediately (`--force-config` overwrites an existing file).

### Sibling `fab.jsonc` `virtual_layers` Inheritance (Python `kcr` Only)
In Python `kcr vdoc`, both board and footprint modes merge `"virtual_layers"` settings in a three-step ladder (highest wins) — native Rust [`k3 vdoc`](../k3.md) does **not** inherit sibling `fab.jsonc`:

1. Built-in `VirtualLayerSettings` defaults.
2. Sibling `fab.jsonc` `"virtual_layers"` block (`<pcb_dir>/fab.jsonc`, or `<search_root>/fab.jsonc` -> `<search_root.parent>/fab.jsonc` for `.pretty`).
3. `vdoc.jsonc` `"virtual_layers"` block (deep-merged over `fab.jsonc`).

## Configuration (`vdoc.jsonc`)

Schema contract: `kicad_cruncher.vdoc_config.a0`.

```jsonc
{
  "schema": "kicad_cruncher.vdoc_config.a0",
  "backup": true,                    // Write <input>.bak before in-place saves
  "clear_existing": true,            // Remove prior Virtual_* groups before baking (boards)
  "rename_user_layers": true,        // Assign readable KiCad User.N display names (boards)

  // Layout preset (hyphens or underscores accepted on CLI: fab | fab-outlines | user-only):
  //   "fab"          : F.Fab/B.Fab carry outlines + designators; other layers on User.1..User.5
  //   "fab_outlines" : F.Fab/B.Fab carry outlines only; designators move to User.6 / User.7
  //   "user_only"    : all virtual layers stay on User.1..User.9 (Eco1/Eco2 for PAD_LABELS_*)
  "layer_preset": "fab",

  // Shared cleanup engine (same safe engine as `kcr pcb clean`).
  // May also be a plain boolean: `"clean": false`.
  // Token "target" expands to every KiCad layer referenced in "layers" below.
  "clean": {
    "enabled": true,
    "layers": ["target", "F.Fab", "B.Fab", "User.*"],
    "exclude_layers": [
      "F.Cu", "B.Cu", "In*.Cu", "Edge.Cuts",
      "*.SilkS", "*.Mask", "*.Paste", "*.CrtYd"
    ],
    "footprint_graphics": true,
    "board_graphics": true,
    "generated_graphics": true,
    "hide_reference_fields": true,   // Hides visible Reference fields; never deletes mandatory fields
    "hide_value_fields": true,       // Hides visible Value fields; never deletes mandatory fields
    "reset_user_layer_names": true
  },

  // Explicit virtual-key -> KiCad layer map. Delete this block to inherit from layer_preset.
  "layers": {
    "CUTOUTS": "User.1",
    "PIN1_TOP": "User.2",
    "PIN1_BOTTOM": "User.3",
    "DIODES_TOP": "User.4",
    "DIODES_BOTTOM": "User.5",
    "ASSEMBLY_OUTLINES_TOP": "F.Fab",
    "ASSEMBLY_OUTLINES_BOTTOM": "B.Fab",
    "ASSEMBLY_DESIGNATORS_TOP": "F.Fab",
    "ASSEMBLY_DESIGNATORS_BOTTOM": "B.Fab"
    // Optional layers: CAPACITORS_*, INDUCTORS_*, RESISTORS_*, PAD_LABELS_TOP/BOTTOM
  },

  // Optional overrides merged on top of sibling fab.jsonc virtual_layers
  "virtual_layers": {}
}
```

## Precedence & Conflict Rules

1. **`--outlines-only` / `--fab-only` vs `--layers` (hard error)**:
   - Combining `--outlines-only` (or its alias `--fab-only`) with `--layers` fails with exit code `1`. On boards, `--outlines-only` selects `ASSEMBLY_OUTLINES_TOP,ASSEMBLY_OUTLINES_BOTTOM`; on footprints, it selects `ASSEMBLY_OUTLINES_TOP`.
2. **Layer-map resolution (`--preset` vs `config.layers` vs `--layers` vs `--map`)**:
   - **Base map**: if `--preset` is passed, the 9-layer preset map replaces `config.layers`; otherwise `config.layers` is used (falling back to `config.layer_preset`).
   - **When `--layers` is passed**: only the listed canonical keys are baked, resolving each key's destination via `--map` > base map > full preset map.
   - **Subtle board-mode `--map` rule**: on **boards**, passing `--map` **without** `--preset` or `--layers` **replaces** the entire layer map so only the mapped keys are baked. Passing `--map` **with** `--preset` merges your `--map` entries on top of the preset map. In **footprint mode**, `--map` always merges over the active base map.
3. **`--clean`, `--no-clean`, `--clean-only`, and `--clear-only`**:
   - `--clean` and `--no-clean` are mutually exclusive; when omitted, `config.clean.enabled` decides (`true` by default).
   - `--clean-only` runs only the shared documentation cleanup and saves without baking.
   - `--clear-only` removes `Virtual_*` groups on boards without baking — it is **rejected on footprint/library targets**.
4. **Snapshot-before-clean safety order**:
   - In board mode, `kcr vdoc` builds and snapshots `FabView` from the **untouched** board *before* `--clean` removes legacy `F.Fab` geometry or hides `Reference`/`Value` properties. That guarantees fallback outlines and designator snapshots never disappear during cleanup.
5. **Non-virtual collision guard vs `--force`**:
   - After cleanup (if enabled) and before baking, `kcr vdoc` checks every target layer for remaining non-virtual artwork. If any target layer is still occupied, baking aborts with exit code `1` and lists every colliding layer. Remap the layer, enable `--clean`, or pass `--force` to bake onto occupied layers.
6. **Footprint-mode output containment guard & footprint-only flags**:
   - When `-o <dir>` targets a `.pretty` library, the output directory must not nest inside the source `.pretty` directory to prevent recursive corruption.
   - Footprint-only flags (`--filter`, `--ref`, `--diode-type`, `--cathode-pad`, `--anode-pad`, `--positive-pad`, `--negative-pad`, `--pin1-pad`, `--embedded-only`, `--model-search-dir`, `--json`) apply in `.kicad_mod` / `.pretty` mode and allow deterministic single-part polarity overrides and batch glob filtering.

## Quick Examples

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
# Clear previously baked Virtual_* groups (boards only)
kcr vdoc board.kicad_pcb --clear-only
```

## Related

- [Virtual Fab Layers Guide](../../virtual_layers.md)
- [kcr fab](fab.md)
- [kcr pcb](pcb.md)
- [Native Rust CLI (k3)](../k3.md)
- [Rust Workspace](../../rust/index.md)
