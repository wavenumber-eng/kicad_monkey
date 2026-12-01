# `kcr megamaid`

Extract cleaned symbols, footprints, metadata, embedded STEP models, all decoded embedded project assets, design JSON, netlists, schematic SVGs, and PCB review SVGs into a non-destructive megamaid project dissection bundle.

**Runtime:** Python `kcr`

## Usage

```sh
kcr megamaid [-h] [-o OUTPUT] [--dedupe {name,fingerprint}]
                               [--no-embed-models]
                               [--no-embed-external-models]
                               [--all-embedded-models] [--include-asset-scan]
                               [--validate-kicad-cli] [--kicad-cli KICAD_CLI]
                               [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad .kicad_pro project; optional when one .kicad_pro is in CWD |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/megamaid) |
| `--dedupe` `DEDUPE` | dedupe policy for internal extraction |
| `--no-embed-models` | do not copy board-level embedded model payloads into extracted footprints |
| `--no-embed-external-models` | do not embed resolvable external STEP/STP model references into extracted footprints |
| `--all-embedded-models` | scan the full project and write every embedded STEP/STP payload to models/ |
| `--include-asset-scan` | include full project asset/model scan in library_extraction.json |
| `--validate-kicad-cli` | validate generated libraries with kicad-cli; project-lib apply mode also runs a before/after schematic ERC library-hygiene gate |
| `--kicad-cli` `KICAD_CLI` | explicit kicad-cli executable for --validate-kicad-cli |

## Examples

```sh
# Build a non-destructive project dissection bundle (libraries, models, SVGs, netlists)
kcr megamaid project.kicad_pro -o output/megamaid
```

## Related

- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [kcr health](health.md)
- [kcr project-lib](project-lib.md)
