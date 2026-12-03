# `kcr pcb`

Board and footprint maintenance and live co-design commands: clean, embed-models, inspect, props, rules, focus, and place-silk.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr pcb` | — | Projects, Libraries & Assets | Python `kcr` | Explicit `--config <FILE>` (`pcb.clean.config`, `kicad_cruncher.pcb.clean.config.a0`) for `pcb clean`; installed KiCad prefs for `pcb embed-models` | [KiCadPcb & Board Model](../../pcb.md) |

> [!WARNING] **Opposite Write Defaults: `clean` vs `embed-models`**
> - **`kcr pcb clean` is DRY-RUN / PLAN BY DEFAULT**: it prints a JSON cleanup plan to stdout and touches nothing on disk until you pass **`--apply`**.
> - **`kcr pcb embed-models` WRITES IN PLACE BY DEFAULT**: it modifies the target `.kicad_pcb` or `.kicad_mod` immediately unless you pass **`--dry-run`** or redirect output with **`-o <path>`**.

Running `kcr pcb` without a subcommand prints help to stderr and exits with code `2`.

## Usage

```sh
kcr pcb [-h] <pcb-action> ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr pcb clean` | Plan (default) or apply (--apply) documentation-layer cleanup on a .kicad_pcb, .kicad_pro, .kicad_mod, or .pretty library. |
| `kcr pcb embed-models` | Resolve external STEP/STP models (and .wrl -> .step/.stp siblings) using KiCad preferences and environment variables, then embed them natively (KiCad 10.0.8 zstd level 15 + MMH3-128) at deduplicated board scope (.kicad_pcb) or footprint scope (.kicad_mod). |
| `kcr pcb focus` | Select and focus specific footprints or nets inside the running KiCad PCB editor via IPC. |
| `kcr pcb inspect` | Inspect board footprints, properties, 3D models, and layers from disk or the open KiCad session (with optional --selection). |
| `kcr pcb place-silk` | Offset or rotate footprint Reference silkscreen text on disk or through live KiCad reload. |
| `kcr pcb props` | Plan (default) or apply (--apply) batch footprint property edits, deletions, and visibility changes. |
| `kcr pcb rules` | Inspect board rules or apply live text variables, zone refills, and DRC checks via KiCad IPC. |

### `kcr pcb clean`

Plan (default) or apply (--apply) documentation-layer cleanup on a .kicad_pcb, .kicad_pro, .kicad_mod, or .pretty library.

```sh
kcr pcb clean [-h] [--config CONFIG]
    [--write-config WRITE_CONFIG] [--live]
    [--ipc-socket SOCKET] [--ipc-timeout MS]
    [--reload] [--reload-kicad-cli PATH]
    [--dry-run | --apply]
    [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb, .kicad_pro, .kicad_mod, or .pretty library directory |

#### Options

| Flag | Description |
| --- | --- |
| `--config` `CONFIG` | PCB clean JSONC config (pcb.clean.config) |
| `--write-config` `WRITE_CONFIG` | Write the default PCB clean config |
| `--live` | Clean the open PCB through IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--reload` | Apply full cleanup (including user-layer name resets) via verified headless reload |
| `--reload-kicad-cli` `PATH` | Explicit kicad-cli executable for scratch reload verification |
| `--dry-run` | Write a cleanup plan only. Mutually exclusive with `--apply`. |
| `--apply` | Apply cleanup changes. Mutually exclusive with `--dry-run`. |

### `kcr pcb embed-models`

Resolve external STEP/STP models (and .wrl -> .step/.stp siblings) using KiCad preferences and environment variables, then embed them natively (KiCad 10.0.8 zstd level 15 + MMH3-128) at deduplicated board scope (.kicad_pcb) or footprint scope (.kicad_mod).

```sh
kcr pcb embed-models [-h] [-o OUTPUT] [--doc PCBDOC]
    [--dry-run | --apply]
    [--refs REFS [REFS ...]]
    [--update-project-library] [--re-embed]
    [--prune-unused] [--backup]
    [--model-search-dir MODEL_SEARCH_DIR]
    [--no-installed-kicad] [--json]
    [--live] [--ipc-socket SOCKET]
    [--ipc-timeout MS] [--reload]
    [--reload-kicad-cli PATH] [--no-color]
    [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb, .kicad_pro, or .kicad_mod input (auto-detected in CWD if omitted) |

#### Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | Write modified file to this path instead of editing in place |
| `--doc`, `--pcbdoc` `PCBDOC` | With .kicad_pro input, select a specific .kicad_pcb by filename or stem |
| `--dry-run` | Resolve models and report what would be embedded without writing any file. Mutually exclusive with `--apply`. |
| `--apply` | Explicitly apply embedded model updates (default when --dry-run is not set). Mutually exclusive with `--dry-run`. |
| `--refs` `REFS` | Limit embedding to specific footprint reference designators (e.g. --refs U4 U5) |
| `--update-project-library` | Also embed updated STEP payloads into matching project-local .kicad_mod footprints |
| `--re-embed` | Re-encode existing embedded STEP models in KiCad 10.0.8 native format, consolidate footprint copies to board scope, and prune unused model entries |
| `--prune-unused` | Remove unreferenced type=model embedded_files entries while keeping fonts/other files |
| `--backup` | Save a .bak backup alongside the input file before in-place replacement |
| `--model-search-dir` `MODEL_SEARCH_DIR` | Additional 3D model search directory (repeatable) |
| `--no-installed-kicad` | Do not probe installed KiCad installations or kicad_common.json preferences |
| `--json` | Emit machine-readable JSON summary to stdout |
| `--live` | Embed resolved 3D STEP models against the open KiCad PCB snapshot |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--reload` | Verify embedded board copy in headless KiCad and reload the open PCB |
| `--reload-kicad-cli` `PATH` | Explicit kicad-cli executable for scratch reload verification |
| `--no-color` | Disable ANSI colors and animated spinners |

### `kcr pcb focus`

Select and focus specific footprints or nets inside the running KiCad PCB editor via IPC.

```sh
kcr pcb focus [-h] [--refs REFS] [--nets NETS] [--clear]
    [--live] [--ipc-socket SOCKET]
    [--ipc-timeout MS] [--json]
    [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | Optional .kicad_pcb / .kicad_pro target to validate against open board |

#### Options

| Flag | Description |
| --- | --- |
| `--refs` `REFS` | Reference designators to highlight (comma-separated or repeatable) |
| `--nets` `NETS` | Net names to highlight (comma-separated or repeatable) |
| `--clear` | Clear the current KiCad editor selection |
| `--live` | Read from (or apply to) the currently open KiCad PCB via IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--json` | Emit machine-readable JSON (kicad_cruncher.pcb.focus.a0) |

### `kcr pcb inspect`

Inspect board footprints, properties, 3D models, and layers from disk or the open KiCad session (with optional --selection).

```sh
kcr pcb inspect [-h] [--refs REFS] [--selection] [--live]
    [--ipc-socket SOCKET] [--ipc-timeout MS]
    [--json]
    [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb or .kicad_pro (optional with --live) |

#### Options

| Flag | Description |
| --- | --- |
| `--refs` `REFS` | Filter to specific reference designators (comma-separated or repeatable) |
| `--selection` | Filter to items currently selected in KiCad (requires --live) |
| `--live` | Read from (or apply to) the currently open KiCad PCB via IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--json` | Emit machine-readable JSON (kicad_cruncher.pcb.inspect.a0) |

### `kcr pcb place-silk`

Offset or rotate footprint Reference silkscreen text on disk or through live KiCad reload.

```sh
kcr pcb place-silk [-h] [--refs REFS] [--offset-mm DX,DY]
    [--angle ANGLE] [--live]
    [--ipc-socket SOCKET] [--ipc-timeout MS]
    [--reload] [--reload-kicad-cli PATH]
    [--dry-run | --apply] [--json]
    [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb or .kicad_pro (optional with --live) |

#### Options

| Flag | Description |
| --- | --- |
| `--refs` `REFS` | Reference designators to adjust |
| `--offset-mm` `DX,DY` | Relative X,Y offset in mm (default: 0,0) |
| `--angle` `ANGLE` | Explicit rotation angle in degrees |
| `--live` | Read from (or apply to) the currently open KiCad PCB via IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--reload` | Verify in headless KiCad, save, back up, and reload the open board (clears PCB undo history) |
| `--reload-kicad-cli` `PATH` | Explicit kicad-cli executable for scratch reload verification |
| `--dry-run` | Plan nudges only. Mutually exclusive with `--apply`. |
| `--apply` | Apply nudges. Mutually exclusive with `--dry-run`. |
| `--json` | Emit machine-readable JSON (kicad_cruncher.pcb.place_silk.a0) |

### `kcr pcb props`

Plan (default) or apply (--apply) batch footprint property edits, deletions, and visibility changes.

```sh
kcr pcb props [-h] [--refs REFS] [--selection]
    [--set KEY=VAL] [--delete KEY] [--show KEY]
    [--hide KEY] [--live] [--ipc-socket SOCKET]
    [--ipc-timeout MS] [--reload]
    [--reload-kicad-cli PATH] [--dry-run |
    --apply] [--json]
    [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb or .kicad_pro (optional with --live) |

#### Options

| Flag | Description |
| --- | --- |
| `--refs` `REFS` | Target specific reference designators (comma-separated or repeatable) |
| `--selection` | Target footprints currently selected in KiCad (requires --live) |
| `--set` `KEY=VAL` | Set footprint property KEY to VAL |
| `--delete` `KEY` | Delete non-mandatory footprint property KEY |
| `--show` `KEY` | Make footprint property KEY visible |
| `--hide` `KEY` | Hide footprint property KEY |
| `--live` | Read from (or apply to) the currently open KiCad PCB via IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--reload` | Verify in headless KiCad, save, back up, and reload the open board (clears PCB undo history) |
| `--reload-kicad-cli` `PATH` | Explicit kicad-cli executable for scratch reload verification |
| `--dry-run` | Plan property mutations only. Mutually exclusive with `--apply`. |
| `--apply` | Apply property mutations. Mutually exclusive with `--dry-run`. |
| `--json` | Emit machine-readable JSON (kicad_cruncher.pcb.props.a0) |

### `kcr pcb rules`

Inspect board rules or apply live text variables, zone refills, and DRC checks via KiCad IPC.

```sh
kcr pcb rules [-h] [--set-var KEY=VAL] [--refill-zones]
    [--run-drc] [--live] [--ipc-socket SOCKET]
    [--ipc-timeout MS] [--json]
    [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb or .kicad_pro (optional with --live) |

#### Options

| Flag | Description |
| --- | --- |
| `--set-var` `KEY=VAL` | Set project text variable via live IPC |
| `--refill-zones` | Trigger zone refill on the open KiCad board |
| `--run-drc` | Trigger DRC on the open KiCad board |
| `--live` | Read from (or apply to) the currently open KiCad PCB via IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--json` | Emit machine-readable JSON (kicad_cruncher.pcb.rules.a0) |

## Configuring `pcb clean`

`kcr pcb clean` runs the shared safe documentation-layer cleanup engine (the exact same engine used by [`kcr vdoc`](vdoc.md)) against a `.kicad_pcb`, `.kicad_pro`, `.kicad_mod`, or `.pretty` footprint library, emitting a structured JSON plan (`kicad_cruncher.pcb.clean.plan.a0`) or mutation report to stdout.

### Config Discovery & `pcb.clean.config`
- **Explicit `--config <path>` only**: `kcr pcb clean` **never** auto-discovers or auto-creates a config file; omitting `--config` uses built-in defaults.
- `--write-config <path>` writes the commented starter `pcb.clean.config` template and exits `0`.

Schema contract: `kicad_cruncher.pcb.clean.config.a0`.

```jsonc
{
  "schema": "kicad_cruncher.pcb.clean.config.a0",
  "targets": {
    "user_layers": true,             // Reset custom KiCad User.N display names on matched layers
    "generated_graphics": true,      // Remove generated cleanup metadata graphics
    "footprint_graphics": true,      // Remove matching footprint-local doc graphics
    "board_graphics": false,         // Disabled by default (enabled in kcr vdoc)
    "reference_fields": true,        // Hide visible Reference fields on matched layers
    "value_fields": true             // Hide visible Value fields on matched layers
  },
  "safety": {
    "protect_pads": true,            // Never remove pads
    "protect_models": true,          // Never remove 3D models
    "protect_mandatory_fields": true,// Never delete Reference/Value fields (hide only)
    "require_explicit_apply": true
  },
  "layers": {
    "include": ["*.User", "User.*", "*.Fab"],
    "exclude": ["F.Cu", "B.Cu", "In*.Cu", "Edge.Cuts"]
  },
  "metadata": {
    "field_name": "ALX_HLR_META",    // Legacy compatibility field name used to tag cleanup metadata
    "schema": "kicad_cruncher.pcb_clean.metadata.a0"
  }
}
```

### `pcb clean` Conflict & Safety Rules
1. **`layers.exclude` ALWAYS beats `layers.include`**: any layer matching an `exclude` glob is unconditionally protected even if it also matches an `include` glob.
2. **Mandatory fields are hidden, never deleted**: `Reference` and `Value` properties on cleaned layers are marked `(hide yes)` rather than removed, preserving schematic/PCB identity.
3. **`--dry-run` vs `--apply`**: mutually exclusive; omitting both behaves as plan/dry-run and never writes files.

### Live PCB Clean (`--live`)

With KiCad's IPC API enabled and `kicad-python` installed in the same environment as `kcr`, `pcb clean` can inspect and clean the currently open board snapshot directly:

```sh
kcr pcb clean board.kicad_pcb --live --dry-run
kcr pcb clean board.kicad_pcb --live --apply
```

Live cleanup uses the same JSONC selection rules as file cleanup. It removes matched board and footprint graphics, hides matched native `Reference` and `Value` fields in a single KiCad undo step, and deletes generated `Virtual_*` groups once all of their member graphics are removed. Any operation not supported by the active KiCad IPC build (such as resetting custom `User.N` layer display names) is reported explicitly in the JSON result rather than silently dropped; the open KiCad editor remains responsible for saving.

---

## How `pcb embed-models` Resolves & Locks Boards

Resolves external STEP/STP 3D models — including `.wrl` references that have a sibling `.step` or `.stp` file beside them — and embeds them directly into a `.kicad_pcb` (deduplicated by SHA-256 at board scope) or standalone `.kicad_mod` (at footprint scope) using **KiCad 10.0.8 native encoding** (one-shot zstd level 15 with frame content size + KiCad legacy-tail MMH3-128 checksum).

### 3D Model Discovery
By default, `kcr pcb embed-models` searches:
1. `${KIPRJMOD}` and paths relative to the board/project.
2. Installed KiCad 3D libraries, `kicad_common.json` environment variables, and `system.extra_3d_search_dirs` (disable with `--no-installed-kicad` for hermetic CI runs).
3. Process environment variables (`KICAD10_3DMODEL_DIR`, `KICAD9_3DMODEL_DIR`, etc.).
4. Any explicit repeatable `--model-search-dir <DIR>` roots.

Inspect your workstation's resolved 3D paths with [`kcr kicad prefs`](kicad.md).

### `pcb embed-models` Safety Guards & Conflict Rules
1. **KiCad `.lck` lock-file guard**:
   - Before any **in-place** write, `kcr pcb embed-models` checks for KiCad lock files (`~<file>.lck`, `.<file>.lck`, `<file>.lck`, `~<stem>.kicad_pro.lck`, `<stem>.kicad_pro.lck`) beside the target board — **and**, when `--update-project-library` is set, pre-validates lock files on every touched local `.kicad_mod` *before* mutating the board on disk so partial writes never occur.
   - Refuses with exit code `1` if any lock file exists. Bypass safely by closing KiCad, using `--dry-run`, or writing to a separate file with `-o <path>`.
2. **`--update-project-library` + `-o` conflict**:
   - Combining `--update-project-library` with `-o <path>` is **rejected** unless `--dry-run` is also passed, preventing a detached output board from mutating live project-local `.pretty` library files.
3. **`--backup` is in-place only**:
   - `--backup` writes `<input>.bak` only when editing in place; when `-o <path>` targets a separate file, the original input is untouched so no `.bak` is created.
4. **Never converts VRML (`.wrl`) meshes**:
   - If a `.wrl` reference has a sibling `.step`/`.stp`, it is upgraded and embedded cleanly. Truly WRL-only references are left untouched and reported as `wrl_only` warnings (never lossily mesh-converted).
5. **`--re-embed`, `--prune-unused`, and `--refs` semantics**:
   - `--re-embed` re-encodes legacy embedded STEP payloads into KiCad 10.0.8 native zstd-15 + MMH3-128 format, consolidates footprint-level embedded STEP copies up to deduplicated board scope, and prunes orphaned `type=model` entries.
   - `--prune-unused` removes unreferenced `type=model` `embedded_files` entries while **always preserving** embedded fonts, worksheets, other non-model assets, WRL entries, and payloads referenced by footprints outside `--refs`.
   - `--refs U4 U5` limits embedding to the listed designators (unselected footprints remain untouched).
   - `--json` emits the structured `kicad_cruncher.pcb_embed_models.a0` summary to stdout.

## Quick Examples

```sh
# Preview PCB cleanup rules without modifying the board (dry-run is default for pcb clean)
kcr pcb clean --dry-run board.kicad_pcb
```

```sh
# Write a starter pcb.clean.config JSONC template
kcr pcb clean --write-config pcb.clean.config
```

```sh
# Preview which external STEP 3D models would be embedded natively (KiCad 10.0.8 format)
kcr pcb embed-models board.kicad_pcb --dry-run
```

```sh
# Embed all resolved external STEP models at deduplicated board scope (and sync local .pretty footprints)
kcr pcb embed-models board.kicad_pcb --apply --update-project-library --backup
```

```sh
# Re-encode legacy embedded STEP payloads in KiCad 10.0.8 native format and prune orphans
kcr pcb embed-models board.kicad_pcb --re-embed --prune-unused
```

## Related

- [KiCadPcb Guide](../../pcb.md)
- [kcr vdoc](vdoc.md)
- [kcr kicad](kicad.md)
- [kcr fab](fab.md)
