# `kcr project-lib`

Extract symbols, footprints, metadata, and embedded STEP models from a KiCad project into metadata-preserving project-local library artifacts.

**Runtime:** Python `kcr`

**Aliases:** `kcr project-library`, `kcr project-local-lib`, `kcr local-library`

**Guide:** [Projects, Variants & Design](../../project.md)

## Usage

```sh
kcr project-lib [-h] [-o OUTPUT]
                                  [--symbol-library-dir SYMBOL_LIBRARY_DIR]
                                  [--footprint-library-dir FOOTPRINT_LIBRARY_DIR]
                                  [--symbol-library-name SYMBOL_LIBRARY_NAME]
                                  [--footprint-library-name FOOTPRINT_LIBRARY_NAME]
                                  [--include-models] [--embed-board-models]
                                  [--no-update-library-tables]
                                  [--relink-dry-run | --relink-sources]
                                  [--repair-cache-links] [--no-embed-models]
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
| `-o`, `--output` `OUTPUT` | output directory (default: ./local-library) |
| `--symbol-library-dir` `SYMBOL_LIBRARY_DIR` | symbol library folder under the output directory (default: .kicad_pro stem) |
| `--footprint-library-dir` `FOOTPRINT_LIBRARY_DIR` | footprint .pretty folder under the output directory (default: <.kicad_pro stem>.pretty) |
| `--symbol-library-name` `SYMBOL_LIBRARY_NAME` | symbol library nickname to add to sym-lib-table (default: symbol folder name) |
| `--footprint-library-name` `FOOTPRINT_LIBRARY_NAME` | footprint library nickname to add to fp-lib-table (default: .pretty folder stem) |
| `--include-models` | write decoded embedded STEP/STP model files into models/ |
| `--embed-board-models` | after extraction, embed resolved external STEP models natively into the project .kicad_pcb at deduplicated board scope (dry-run when --relink-dry-run is set) |
| `--no-update-library-tables` | extract artifacts without editing project sym-lib-table/fp-lib-table |
| `--relink-dry-run` | write a source_relink.json plan without editing schematic or PCB files |
| `--relink-sources` | rewrite source schematic and PCB references to the generated local libraries |
| `--repair-cache-links` | with relink dry-run/apply, repair placed schematic lib_name aliases when exactly one embedded cache symbol matches by member name |
| `--no-embed-models` | do not copy board-level embedded model payloads into extracted footprints |
| `--no-embed-external-models` | do not embed resolvable external STEP/STP model references into extracted footprints |
| `--all-embedded-models` | scan the full project and write every embedded STEP/STP payload to models/ |
| `--include-asset-scan` | include full project asset/model scan in library_extraction.json |
| `--validate-kicad-cli` | validate generated libraries with kicad-cli; project-lib apply mode also runs a before/after schematic ERC library-hygiene gate |
| `--kicad-cli` `KICAD_CLI` | explicit kicad-cli executable for --validate-kicad-cli |

## Examples

```sh
# Extract project-local libraries with embedded STEP models and relink references
kcr project-lib project.kicad_pro --relink-sources
```

```sh
# Also embed resolved external STEP models directly into the project's .kicad_pcb
kcr project-lib project.kicad_pro --relink-sources --embed-board-models
```

## Related

- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [kcr pcb](pcb.md)
- [kcr health](health.md)
- [kcr project](project.md)
- [kcr lib-extract](lib-extract.md)
