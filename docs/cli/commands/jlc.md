# `kcr jlc`

Generate a JLCPCB BOM XLSX and CPL XLSX from one KiCad .kicad_pro or .kicad_pcb file. The command reuses the BOM/PnP config for aliases, sorting, variants, BOM group_fields, PnP output_fields, and output naming.

**Runtime:** Python `kcr` + Native Rust `k3`

**Configuration:** `bom.jsonc` (`kicad_cruncher.bom.config.a0`)

**Guide:** [Fabrication & Outputs](../fab.md)

## Usage

```sh
kcr jlc [-h] [-o OUTPUT] [--config CONFIG]
                          [--write-config [PATH]] [--variant VARIANT]
                          [--all-variants] [--units {mm,mils}]
                          [--position-mode {component-center}]
                          [--exclude-no-bom] [--no-color]
                          [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in the standalone `k3` Rust binary for JLCPCB BOM CSV, CPL CSV, and optional Gerbers + NC Drill; Python `kcr jlc` additionally writes `.xlsx` workbooks.

```sh
k3 jlc [-o OUTPUT] [--units {mm}] [--position-mode {component-center}] [--exclude-no-bom] [--gerbers] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad .kicad_pro or .kicad_pcb file (optional if one .kicad_pro in CWD) |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output root directory (default: ./output) |
| `--config` `CONFIG` | BOM/PnP JSON/JSONC config (default: ./bom.config if present) |
| `--write-config` `PATH` | write a documented JSONC BOM/PnP config template |
| `--variant` `VARIANT` | filter by specific variant name |
| `--all-variants` | generate outputs for all variants plus base |
| `--units` `UNITS` | coordinate units (JLC CPL requires mm) |
| `--position-mode` `POSITION_MODE` | placement position mode (default: config value or component-center) |
| `--exclude-no-bom` | exclude placement-eligible parts that are not BOM-eligible from CPL generation |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Export JLCPCB-formatted BOM and CPL (Pick-and-Place) files
kcr jlc project.kicad_pro -o output/jlc
```

## Related

- [kcr bom](bom.md)
- [kcr pnp](pnp.md)
- [kcr fab](fab.md)
