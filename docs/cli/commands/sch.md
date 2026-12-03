# `kcr sch`

Schematic maintenance and co-design commands: batch property and visibility updates.

| Command | Aliases | Category | Runtime | Config | Guide |
| --- | --- | --- | --- | --- | --- |
| `kcr sch` | — | Projects, Libraries & Assets | Python `kcr` | None (CLI flags only) | — |

## Usage

```sh
kcr sch [-h] <sch-action> ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr sch props` | Plan (default) or apply (--apply) batch property edits (MPN, Value, DNP, custom parameters) on .kicad_sch / .kicad_pro sheets. |

### `kcr sch props`

Plan (default) or apply (--apply) batch property edits (MPN, Value, DNP, custom parameters) on .kicad_sch / .kicad_pro sheets.

```sh
kcr sch props [-h] [--refs REFS] [--set KEY=VAL]
    [--delete KEY] [--show KEY] [--hide KEY]
    [--live] [--ipc-socket SOCKET]
    [--ipc-timeout MS] [--dry-run | --apply]
    [--json]
    [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_sch or .kicad_pro path |

#### Options

| Flag | Description |
| --- | --- |
| `--refs` `REFS` | Target reference designators (comma-separated or repeatable) |
| `--set` `KEY=VAL` | Set symbol property KEY=VAL |
| `--delete` `KEY` | Delete non-mandatory symbol property KEY |
| `--show` `KEY` | Show symbol property KEY |
| `--hide` `KEY` | Hide symbol property KEY |
| `--live` | Connect to live KiCad schematic IPC when available |
| `--ipc-socket` `SOCKET` | KiCad IPC socket URI for --live mode (default: $KICAD_API_SOCKET, or KiCad's default local socket) |
| `--ipc-timeout` `MS` | KiCad IPC timeout in milliseconds (default: 30000 or KCR_IPC_TIMEOUT_MS) |
| `--dry-run` | Plan mutations only. Mutually exclusive with `--apply`. |
| `--apply` | Apply mutations. Mutually exclusive with `--dry-run`. |
| `--json` | Emit machine-readable JSON (kicad_cruncher.sch.props.a0) |

## Co-Design Schematic Property Edits (`sch props`)

`kcr sch props` plans (dry-run by default) or applies (`--apply`) batch symbol property edits across one `.kicad_sch` sheet or every sheet in a `.kicad_pro` project:

- **Safe by default**: Omits file writes until `--apply` is passed, protects mandatory fields (`Reference`, `Value`, `Footprint`, `Datasheet`) from `--delete`, and checks KiCad `.lck` lock files before writing in place.
- **Machine-readable output**: Pass `--json` to receive a `kicad_cruncher.sch.props.a0` envelope listing every changed symbol, sheet, property, and old/new value.
- **Live IPC**: Pass `--live` when running against a KiCad build with schematic IPC support.

## Quick Examples

```sh
# Preview batch schematic symbol property updates
kcr sch props project.kicad_pro --refs U1,U2 --set MPN=TPS7A2018PDBVR --dry-run --json
```

```sh
# Apply property updates across schematic sheets (protected by KiCad .lck guard)
kcr sch props sheet.kicad_sch --refs R1 --set Value=10k --apply
```

## Related

- [kcr pcb](pcb.md)
- [kcr variant](variant.md)
- [kcr bom](bom.md)
