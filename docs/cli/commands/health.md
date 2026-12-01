# `kcr health`

Scan a KiCad project for local assets, embedded model references, external STEP/STP references, and missing model payloads.

**Runtime:** Python `kcr`

## Usage

```sh
kcr health [-h] [-o OUTPUT] [--fail-on-issues]
                             [--require-embedded] [--show-exempt] [--show-all]
                             [--json] [--no-color]
                             [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad .kicad_pro project; optional when one .kicad_pro is in CWD |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/health) |
| `--fail-on-issues` | return a nonzero exit code when diagnostics or missing models are found |
| `--require-embedded` | treat resolved external 3D models as issues (enforce embedded portability) |
| `--show-exempt` | list expected model-less footprints (test points, fiducials, mounting holes, DNP) |
| `--show-all` | show every table row instead of truncating after 15 rows |
| `--json` | also print the machine-readable JSON report to stdout |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Audit embedded vs external STEP/STP references and missing payloads
kcr health project.kicad_pro --fail-on-issues
```

```sh
# Fail if any board/footprint model is still external instead of kicad-embed://
kcr health project.kicad_pro --require-embedded --fail-on-issues
```

## Related

- [Embedding 3D STEP Models](../../pcb.md#embedding-3d-step-models)
- [kcr pcb](pcb.md)
- [kcr project-lib](project-lib.md)
- [kcr megamaid](megamaid.md)
- [kcr project](project.md)
