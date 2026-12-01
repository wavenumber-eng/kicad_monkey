# `kcr pcb`

usage: kcr pcb [-h] <pcb-action> ...

**Runtime:** Python `kcr`

**Guide:** [KiCadPcb & Board Model](../../pcb.md)

## Usage

```sh
kcr pcb [-h] <pcb-action> ...
```

## Subcommands

| Subcommand | Description |
| --- | --- |
| `kcr pcb clean` | usage: kcr pcb clean [-h] [--config CONFIG] [--write-config WRITE_CONFIG] [--dry-run \\| --apply] [file] |
| `kcr pcb embed-models` | Resolve external STEP/STP models (and .wrl -> .step/.stp siblings) using KiCad preferences and environment variables, then embed them natively (KiCad 10.0.8 zstd level 15 + MMH3-128) at deduplicated board scope (.kicad_pcb) or footprint scope (.kicad_mod). |

### `kcr pcb clean`

```sh
kcr pcb clean [-h] [--config CONFIG]
                                [--write-config WRITE_CONFIG] [--dry-run |
                                --apply]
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
| `--dry-run` | Write a cleanup plan only |
| `--apply` | Apply cleanup mutations |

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
                                       [--no-color]
                                       [file]
```

#### Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | .kicad_pcb, .kicad_pro, or .kicad_mod input (auto-detected in CWD if omitted) |

#### Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | write modified file to this path instead of editing in place |
| `--doc`, `--pcbdoc` `PCBDOC` | with .kicad_pro input, select a specific .kicad_pcb by filename or stem |
| `--dry-run` | resolve models and report what would be embedded without writing any file |
| `--apply` | explicitly apply embedded model updates (default when --dry-run is not set) |
| `--refs` `REFS` | limit embedding to specific footprint reference designators (e.g. --refs U4 U5) |
| `--update-project-library` | also embed updated STEP payloads into matching project-local .kicad_mod footprints |
| `--re-embed` | re-encode existing embedded STEP models in KiCad 10.0.8 native format, consolidate footprint copies to board scope, and prune unused model entries |
| `--prune-unused` | remove unreferenced type=model embedded_files entries while keeping fonts/other files |
| `--backup` | save a .bak backup alongside the input file before in-place replacement |
| `--model-search-dir` `MODEL_SEARCH_DIR` | additional 3D model search directory (repeatable) |
| `--no-installed-kicad` | do not probe installed KiCad installations or kicad_common.json preferences |
| `--json` | emit machine-readable JSON summary to stdout |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Preview PCB cleanup rules without modifying the board
kcr pcb clean --dry-run board.kicad_pcb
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
# Embed only specific reference designators
kcr pcb embed-models board.kicad_pcb --apply --refs U1 U2
```

```sh
# Re-encode legacy embedded STEP payloads in KiCad 10.0.8 native format and prune orphans
kcr pcb embed-models board.kicad_pcb --re-embed --prune-unused
```

## Related

- [KiCadPcb Guide](../../pcb.md)
- [kcr kicad](kicad.md)
- [kcr fab](fab.md)
