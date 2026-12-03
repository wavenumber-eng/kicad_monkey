# `kcr variant`

Manage KiCad board DNP / fitted states and assembly variants (file mode or verified --live --reload).

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr variant` | — | Projects, Libraries & Assets | Python `kcr` | None (CLI flags only) | — |

## Usage

```sh
kcr variant [-h] <variant-action> ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr variant edit` | Toggle footprint DNP/fitted states on a .kicad_pcb/.kicad_pro or an open KiCad board via verified --live --reload. |

### `kcr variant edit`

Toggle footprint DNP/fitted states on a .kicad_pcb/.kicad_pro or an open KiCad board via verified --live --reload.

```sh
kcr variant edit [-h] [--variant VARIANT] [--dnp DNP]
    [--fit FIT] [--live] [--ipc-socket SOCKET]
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
| `--variant` `VARIANT` | Optional named assembly variant label |
| `--dnp` `DNP` | Mark reference designators as DNP (comma-separated or repeatable) |
| `--fit` `FIT` | Mark reference designators as fitted (comma-separated or repeatable) |
| `--live` | Read from (or apply to) the currently open KiCad PCB via IPC |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--reload` | Verify in headless KiCad, save, back up, and reload the open board (clears PCB undo history) |
| `--reload-kicad-cli` `PATH` | Explicit kicad-cli executable for scratch reload verification |
| `--dry-run` | Plan edits only. Mutually exclusive with `--apply`. |
| `--apply` | Apply edits. Mutually exclusive with `--dry-run`. |
| `--json` | Emit machine-readable JSON (kicad_cruncher.variant.edit.a0) |

## Assembly Variant & DNP Edits (`variant edit`)

`kcr variant edit` previews (default) or applies (`--apply`) footprint DNP (`--dnp`) and fitted (`--fit`) state changes on a `.kicad_pcb` / `.kicad_pro` — either headless on disk (with KiCad `.lck` protection) or against an open KiCad editor via `--live --reload`.

- **Conflict guard**: Passing the same reference designator to both `--dnp` and `--fit` fails fast before mutating anything.
- **Live reload safety**: `--live --reload --apply` verifies the modified board in a version-matched headless `kicad-cli` session, saves timestamped backups under `.kcr-backups/`, and reloads KiCad cleanly.

## Quick Examples

```sh
# Preview DNP/fitted assembly variant edits
kcr variant edit board.kicad_pcb --dnp R5,C12 --dry-run --json
```

```sh
# Apply DNP edits to the open KiCad board via verified reload
kcr variant edit --live --reload --dnp R5 --apply --json
```

## Related

- [kcr pcb](pcb.md)
- [kcr bom](bom.md)
- [kcr fab](fab.md)
