# `kcr lib-extract`

Extract cleaned symbols, footprints, metadata, and embedded STEP models from a KiCad project into a non-destructive lib_cruncher ingestion bundle.

**Runtime:** Python `kcr`

**Aliases:** `kcr library-extract`

## Usage

```sh
kcr lib-extract [-h] [-o OUTPUT]
                                  [--dedupe {name,fingerprint}]
                                  [--no-embed-models]
                                  [--no-embed-external-models]
                                  [--all-embedded-models]
                                  [--include-asset-scan]
                                  [--validate-kicad-cli]
                                  [--kicad-cli KICAD_CLI]
                                  [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad .kicad_pro project; optional when one .kicad_pro is in CWD |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/lib-extract) |
| `--dedupe` `DEDUPE` | dedupe policy for internal extraction |
| `--no-embed-models` | do not copy board-level embedded model payloads into extracted footprints |
| `--no-embed-external-models` | do not embed resolvable external STEP/STP model references into extracted footprints |
| `--all-embedded-models` | scan the full project and write every embedded STEP/STP payload to models/ |
| `--include-asset-scan` | include full project asset/model scan in library_extraction.json |
| `--validate-kicad-cli` | validate generated libraries with kicad-cli; project-lib apply mode also runs a before/after schematic ERC library-hygiene gate |
| `--kicad-cli` `KICAD_CLI` | explicit kicad-cli executable for --validate-kicad-cli |

## Examples

```sh
# Extract embedded symbols/footprints from a project into local libraries
kcr lib-extract project.kicad_pro -o output/libs
```

## Related

- [kcr project-lib](project-lib.md)
- [Schematics & Symbol Libraries](../../schematic.md)
