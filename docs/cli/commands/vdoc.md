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
    [--clean-only] [--stamp-params] [--no-sync-sch]
    [--no-rename-layers] [--no-clear] [--clear-only]
    [--force] [--no-backup] [--dry-run] [-o OUTPUT]
    [--filter FILTER] [--embedded-only]
    [--model-search-dir MODEL_SEARCH_DIR] [--ref REF]
    [--diode-type {normal,led,schottky,zener,tvs}]
    [--cathode-pad CATHODE_PAD] [--anode-pad ANODE_PAD]
    [--positive-pad POSITIVE_PAD]
    [--negative-pad NEGATIVE_PAD] [--pin1-pad PIN1_PAD]
    [--json] [--no-color]
    [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in `k3` on top of `kicad-monkey-fab` across boards (`.kicad_pcb`), standalone footprints (`.kicad_mod`), and footprint libraries (`.pretty`). Live IPC (`--live`/`--reload`), `--stamp-params`, and `.kcr/cache` options remain Python `kcr`-only. See the [Native Rust CLI (`k3`) Guide](../k3.md).

```sh
k3 vdoc [--doc PCBDOC] [--config CONFIG] [--init-config] [--force-config] [--preset {user-only,fab-outlines,fab}] [--layers LAYERS] [--fab-only | --outlines-only] [--map MAP] [--variant VARIANT] [--clean | --no-clean] [--clean-only] [--no-rename-layers] [--no-clear] [--clear-only] [--force] [--no-backup] [--dry-run] [--filter GLOB] [--embedded-only] [--model-search-dir DIR] [--ref REF] [--diode-type TYPE] [--cathode-pad PAD] [--anode-pad PAD] [--positive-pad PAD] [--negative-pad PAD] [--pin1-pad PAD] [--json] [-o OUTPUT] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | Input .kicad_pcb, .kicad_pro, .kicad_mod, or .pretty footprint library (auto-detects single board/project/library in cwd) |

## Options

| Flag | Description |
| --- | --- |
| `--doc` `PCBDOC` | Board filename/stem when input is .kicad_pro |
| `--live` | Refresh virtual documentation layers on the open PCB through KiCad IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--reload` | Save, apply the verified footprint-owned bake, and reload the PCB (clears undo) |
| `--reload-kicad-cli` `PATH` | Explicit kicad-cli executable for scratch reload verification |
| `--cache-dir` `CACHE_DIR` | Persistent cache directory (default: .kcr/cache beside the project or board). Mutually exclusive with `--no-cache`. |
| `--no-cache` | Disable the persistent cache; reuse within this run remains. Mutually exclusive with `--cache-dir`. |
| `--config` `CONFIG` | Path to vdoc.jsonc |
| `--init-config` | Write a commented default vdoc.jsonc template and exit |
| `--force-config` | Overwrite an existing config file when used with --init-config |
| `--preset` `PRESET` | Target layer layout preset: user-only (board default: all virtual layers on named User.1..User.9), fab-outlines (F.Fab/B.Fab get outlines only, designators on User.6/7), or fab (standalone footprint default: F.Fab/B.Fab get outlines+designators). Choices: `fab`, `fab-outlines`, `fab_outlines`, `user-only`, `user_only`. |
| `--layers` `LAYERS` | Comma-separated canonical virtual layer keys to bake (default: all configured layers) |
| `--outlines-only`, `--fab-only` | Bake only assembly outlines (User.6/User.7 under default board preset, or F.Fab/B.Fab under fab/fab-outlines/footprint mode) without diodes, passives, Pin 1 markers, cutouts, or designators |
| `--map` `MAP` | Explicit virtual-to-KiCad layer mapping KEY=LAYER (repeatable or comma-separated) |
| `--variant` `VARIANT` | Board assembly variant name |
| `--clean` | Run shared PCB doc-layer cleanup before baking (overrides vdoc.jsonc clean.enabled). Mutually exclusive with `--no-clean`. |
| `--no-clean` | Skip PCB doc-layer cleanup before baking. Mutually exclusive with `--clean`. |
| `--clean-only` | Run the shared PCB doc-layer cleanup without baking new virtual layers |
| `--stamp-params` | Auto-stamp missing detected virtual-layer parameters (ASSEMBLY_OUTLINE, PIN1_PAD, PIN1_STYLE, DIODE_TYPE, RESISTOR_STYLE, etc.) as hidden properties on PCB footprints and sibling schematic symbols |
| `--no-sync-sch` | With --stamp-params, stamp PCB footprints only without updating .kicad_sch symbols |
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
| `--json` | Emit machine-readable JSON report (footprint library mode and --live board mode) |
| `--no-color` | Disable ANSI colors and animated spinners |

## How It Works

`kcr vdoc` (alias `kcr virtual-doc`) bakes `FabView` virtual fabrication layers as native KiCad graphic primitives (`gr_line`/`gr_arc`/`gr_circle`/`gr_poly` on boards, or `fp_*` inside footprints) grouped under `Virtual_<LAYER_KEY>`. Supported targets:

- **KiCad boards & projects** (`.kicad_pcb`, `.kicad_pro`) — cleans legacy doc artwork on `F.Fab`/`B.Fab`/`User.*`, assigns readable KiCad `User.N` display names with native `front`/`back` flip pairs, and bakes up to all 17 canonical virtual layers.
- **Standalone footprints & footprint libraries** (`.kicad_mod`, `.pretty`) — cleans footprint doc layers and bakes 3D HLR assembly outlines, Pin 1 markers, diode/capacitor/inductor/resistor polarity symbols, and pad labels directly into library parts.

> [!IMPORTANT] **In-place edit by default**
> When `-o` / `--output` is omitted, `kcr vdoc` edits the input board or footprint(s) **in place** after saving a `<file>.bak` backup (unless `--no-backup` or `backup: false` is set). Always preview unfamiliar targets with `--dry-run` first.

## Board Execution Modes (File vs. Live IPC vs. Live Reload)

With KiCad's IPC API enabled, a PCB open in KiCad, and `kicad-python` installed (`uv tool install --force "kicad-cruncher[live]"`), you can run `kcr vdoc` directly against the live editor (omit the file path to auto-target the active board):

```sh
kcr vdoc --live --dry-run                 # Preview what live vdoc will bake (no changes)
kcr vdoc --live -o preview.kicad_pcb      # Save a baked preview copy of the live board to disk
kcr vdoc --live --reload --stamp-params   # Full Refresh Virtual Layers (named layers + footprint-owned)
```

| Mode | Named `User.1`–`User.9` & `front`/`back` Flip Pairs? | Graphic Ownership | Disk Writes & Undo |
| --- | --- | --- | --- |
| **File mode** (`kcr vdoc board.kicad_pcb`) | **Yes** | Board (`Virtual_*`) | Writes `.kicad_pcb` (`.bak` backup unless `--no-backup`) + unlocked `.kicad_sch` if `--stamp-params` |
| **Direct `--live`** (`kcr vdoc --live`) | No *(KiCad IPC lacks layer-rename RPC; layers stay `User.1`–`User.9`)* | Board (`Virtual_*`) | Zero `.kicad_pcb` disk writes; pushes 2–3 KiCad IPC undo steps (`Ctrl+Z`). *(Still writes unlocked `.kicad_sch` if `--stamp-params` is passed without `--no-sync-sch`.)* |
| **Live + Reload** (`kcr vdoc --live --reload --stamp-params`) | **Yes** *(used by Control Panel's Refresh Virtual Layers)* | **Footprint-owned** (moves & flips with parts) | Backs up (`pre-save__` & `pre-reload__` in `.kcr-backups/`), saves unsaved PCB edits, verifies with `kicad-cli`, and reloads via `RevertDocument` (**clears PCB undo**). |

- **Unified defaults across file and live mode**: Both file mode and `--live` use the same `vdoc.jsonc` / `fab.jsonc` resolution, accept `--preset`, `--layers`, `--map`, `--clean` / `--no-clean`, and `--stamp-params` / `--no-sync-sch`, and default to `user_only` across all 15 board virtual layers (`User.1` `CUTOUTS`, `User.2`/`User.3` `F.Pin1`/`B.Pin1`, `User.4`/`User.5` `F./B.Diodes / Capacitors / Inductors / Resistors`, `User.6`/`User.7` `F./B.Assembly Outlines`, `User.8`/`User.9` `F./B.Assembly Designators`, leaving `F.Fab`/`B.Fab` clean).
- **Auto-stamping virtual parameters (`--stamp-params`)**: Works in both **file mode** and **`--live`** mode. Detects active virtual-layer parameters (`ASSEMBLY_OUTLINE`, `PIN1_PAD`, `PIN1_STYLE`, `DIODE_TYPE`/`CATHODE_PAD`/`ANODE_PAD`, `CAPACITOR_TYPE`/`POSITIVE_PAD`/`NEGATIVE_PAD`, `INDUCTOR_TYPE`/`INDUCTOR_POLARITY_PAD`, `RESISTOR_STYLE`) and stamps **only missing** keys as hidden properties on PCB footprints and unlocked sibling `.kicad_sch` symbols (never overwrites manual overrides; skips any schematic sheet locked by an open Eeschema `.lck` file). Pass `--no-sync-sch` to stamp the PCB only.
- **Native KiCad `front`/`back` `User.N` layer pairs**: In file bakes and `--live --reload`, whenever a category maps to distinct front and back `User.N` layers (even nonadjacent ones like `User.12` and `User.16`), `kcr vdoc` enables **both** layers even if one side is empty, sets their KiCad layer types to `front` and `back`, and assigns matching display-name suffixes such as `F.Assembly Outlines` and `B.Assembly Outlines`. KiCad natively pairs those layers on `F` flips in both directions. `CUTOUTS` stays Auxiliary (`user`), and `pcb clean` / `vdoc` preserve paired `front`/`back` `User.N` settings across clean/rebake cycles.
- **Live-mode preview & flag constraints**:
  - `kcr vdoc --live -o preview.kicad_pcb` snapshots the open KiCad board (including unsaved edits), bakes it, and writes a standalone preview copy without modifying the open editor; it refuses to overwrite an existing output file.
  - `--live` cannot be combined with `--init-config`, `--clean-only`, `--clear-only`, `--no-clear`, or `--filter`; `--reload` cannot be combined with `--dry-run` or `-o` / `--output`.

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
| **Board** (`.kicad_pcb` / `.kicad_pro`) | 1. `--config <path>` (errors if missing)<br>2. `<pcb_dir>/<stem>.vdoc.jsonc`<br>3. `<pcb_dir>/vdoc.jsonc`<br>4. Auto-create `<pcb_dir>/<stem>.vdoc.jsonc` | **Yes** — unless `--dry-run` or `--live` is set |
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

  // Layout preset (hyphens or underscores accepted on CLI: user-only | fab-outlines | fab):
  //   "user_only"    (default): dedicated User.1..User.9 layers (outlines User.6/7, designators User.8/9; F.Fab/B.Fab stay clean)
  //   "fab_outlines"          : F.Fab/B.Fab carry outlines only; designators move to User.6 / User.7
  //   "fab"                   : F.Fab/B.Fab carry BOTH outlines + designators; other layers on User.1..User.5
  "layer_preset": "user_only",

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
    "CAPACITORS_TOP": "User.4",
    "CAPACITORS_BOTTOM": "User.5",
    "INDUCTORS_TOP": "User.4",
    "INDUCTORS_BOTTOM": "User.5",
    "RESISTORS_TOP": "User.4",
    "RESISTORS_BOTTOM": "User.5",
    "ASSEMBLY_OUTLINES_TOP": "User.6",
    "ASSEMBLY_OUTLINES_BOTTOM": "User.7",
    "ASSEMBLY_DESIGNATORS_TOP": "User.8",
    "ASSEMBLY_DESIGNATORS_BOTTOM": "User.9"
    // Optional layers: PAD_LABELS_TOP ("Eco1.User"), PAD_LABELS_BOTTOM ("Eco2.User")
  },

  // Optional overrides merged on top of sibling fab.jsonc virtual_layers
  "virtual_layers": {}
}
```

## Precedence & Conflict Rules

1. **`--outlines-only` / `--fab-only` vs `--layers` (hard error)**:
   - Combining `--outlines-only` (or its alias `--fab-only`) with `--layers` fails with exit code `1`. On boards, `--outlines-only` selects `ASSEMBLY_OUTLINES_TOP,ASSEMBLY_OUTLINES_BOTTOM`; on footprints, it selects `ASSEMBLY_OUTLINES_TOP`.
2. **Layer-map resolution (`--preset` vs `config.layers` vs `--layers` vs `--map`)**:
   - **Base map**: if `--preset` is passed, the 15-layer preset map replaces `config.layers`; otherwise `config.layers` is used (falling back to `config.layer_preset`). Standalone `.kicad_mod` / `.pretty` library targets still default to `fab` (`F.Fab` outlines) when neither `--preset` nor `vdoc.jsonc` is provided.
   - **When `--layers` is passed**: only the listed canonical keys are baked, resolving each key's destination via `--map` > base map > full preset map.
   - **Subtle board-mode `--map` rule**: on **boards**, passing `--map` **without** `--preset` or `--layers` **replaces** the entire layer map so only the mapped keys are baked. Passing `--map` **with** `--preset` merges your `--map` entries on top of the preset map. In **footprint mode**, `--map` always merges over the active base map.
3. **`--clean`, `--no-clean`, `--clean-only`, and `--clear-only`**:
   - `--clean` and `--no-clean` are mutually exclusive; when omitted, `config.clean.enabled` decides (`true` by default).
   - `--clean-only` runs only the shared documentation cleanup and saves without baking.
   - `--clear-only` removes `Virtual_*` groups on boards without baking — it is **rejected on footprint/library targets**.
4. **Snapshot-before-clean safety order**:
   - In both file mode and `--live`, `kcr vdoc` builds and snapshots `FabView` from the **untouched** board *before* `--clean` removes legacy `F.Fab`/`B.Fab`/`User.*` geometry or hides visible `Reference`/`Value` fields. That guarantees fallback outlines and designator snapshots never disappear during cleanup. In `--live --reload`, cleanup and parameter stamping patch the raw S-expression file in place so untouched footprints and `render_cache` blocks stay byte-identical.
5. **Non-virtual collision guard vs `--force`**:
   - In file board mode and footprint mode, after cleanup (if enabled) and before baking, `kcr vdoc` checks every target layer for remaining non-virtual artwork and aborts with exit code `1` if any target layer is still occupied. Remap the layer, enable `--clean`, or pass `--force` to bake onto occupied layers. *(Live `--live` mode implicitly plans with `force=True` so interactive refreshes do not abort on existing graphics.)*
6. **Footprint-mode output containment guard & footprint-only flags**:
   - When `-o <dir>` targets a `.pretty` library, the output directory must not nest inside the source `.pretty` directory to prevent recursive corruption.
   - Footprint-only flags (`--filter`, `--ref`, `--diode-type`, `--cathode-pad`, `--anode-pad`, `--positive-pad`, `--negative-pad`, `--pin1-pad`, `--embedded-only`, `--model-search-dir`) apply in `.kicad_mod` / `.pretty` mode; `--json` is supported in both footprint library mode and `--live` board mode (`kicad_cruncher.vdoc.live.a0`).

## Quick Examples

```sh
# Create a starter vdoc.jsonc (default 'user_only' preset across User.1..User.9 + shared clean enabled)
kcr vdoc --init-config --config vdoc.jsonc
```

```sh
# Preview cleanup and virtual-layer baking without modifying the board
kcr vdoc board.kicad_pcb --dry-run
```

```sh
# Default 'user_only' preset: clean F.Fab/B.Fab/User.* and bake all 15 layers onto named User.1..User.9 pairs
kcr vdoc board.kicad_pcb -o baked.kicad_pcb
```

```sh
# Live KiCad IPC reload: save, clean, bake named User.1..User.9 layers, stamp hidden virtual params, and reload
kcr vdoc --live --reload --stamp-params
```

```sh
# Put outlines on F.Fab/B.Fab and push designators onto User.6/User.7
kcr vdoc board.kicad_pcb --preset fab-outlines -o baked.kicad_pcb
```

```sh
# Combine outlines and designators on F.Fab/B.Fab
kcr vdoc board.kicad_pcb --preset fab -o baked.kicad_pcb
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
- [KiCad IPC Plugin & Control Panel](../../plugin.md)
- [kcr fab](fab.md)
- [kcr pcb](pcb.md)
- [Native Rust CLI (k3)](../k3.md)
- [Rust Workspace](../../rust/index.md)
