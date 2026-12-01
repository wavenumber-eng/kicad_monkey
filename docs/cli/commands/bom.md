# `kcr bom`

Generate Bill of Materials (BOM) from KiCad .kicad_sch or .kicad_pro files. CSV/XLSX formats include parameters as columns; JSON preserves nested structure. Config-driven runs can emit raw JSON, grouped tables, and JLCPCB BOM upload columns in one invocation. Config group_fields controls which canonical fields must match before parts collapse into one line item.

**Runtime:** Python `kcr` + Native Rust `k3`

**Configuration:** `bom.jsonc` (`kicad_cruncher.bom.config.a0`)

**Guide:** [Fabrication & Outputs](../fab.md)

## Usage

```sh
kcr bom [-h] [-o OUTPUT]
                          [--format {csv,json,raw-json,generic-json,legacy-json,grouped-json,grouped-csv,grouped-xlsx,jlc-csv,jlc-xlsx,xlsx}]
                          [--config CONFIG] [--write-config [PATH]]
                          [--variant VARIANT] [--all-variants] [--no-color]
                          [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in the standalone `k3` Rust binary for CSV, grouped CSV, JLC CSV, and JSON formats; Python `kcr bom` additionally writes formatted `.xlsx` spreadsheets.

```sh
k3 bom [-o OUTPUT] [--format {csv,grouped-csv,jlc-csv,json,raw-json,grouped-json,generic-json}] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad .kicad_sch, .kicad_pro, or .kicad_pcb file (optional if one .kicad_pro in CWD) |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/bom) |
| `--format` `FORMAT` | single output format; overrides multi-output config mode |
| `--config` `CONFIG` | BOM/PnP JSON/JSONC config (default: ./bom.config; created when omitted in config mode) |
| `--write-config` `PATH` | write a documented JSONC BOM/PnP config template |
| `--variant` `VARIANT` | filter by specific variant name |
| `--all-variants` | generate BOM for all variants (plus base) |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Export normalized BOM CSV and XLSX from a KiCad project or schematic
kcr bom project.kicad_pro -o output/bom
```

```sh
# Export BOM for a specific assembly variant
kcr bom project.kicad_pro --variant Proto -o output/bom
```

## Related

- [kcr pnp](pnp.md)
- [kcr jlc](jlc.md)
- [kcr fab](fab.md)
