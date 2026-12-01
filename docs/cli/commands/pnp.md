# `kcr pnp`

Generate Pick-and-Place (PnP) from KiCad .kicad_pro or .kicad_pcb files. Includes all component parameters. Config-driven runs can emit JSON, CSV, XLSX, and JLCPCB CPL upload columns in one invocation. Config output_fields can include generated placement fields such as center_x, center_y, rotation, and units, canonical fields such as manufacturer or mpn, and exact raw KiCad parameter names.

**Runtime:** Python `kcr` + Native Rust `k3`

**Configuration:** `bom.jsonc` (`kicad_cruncher.bom.config.a0`)

**Guide:** [Fabrication & Outputs](../fab.md)

## Usage

```sh
kcr pnp [-h] [-o OUTPUT]
                          [--format {csv,json,xlsx,jlc-cpl,jlc-cpl-xlsx}]
                          [--config CONFIG] [--write-config [PATH]]
                          [--variant VARIANT] [--all-variants]
                          [--units {mm,mils}]
                          [--position-mode {component-center}]
                          [--exclude-no-bom] [--no-color]
                          [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in the standalone `k3` Rust binary for CSV, JSON, and JLC CPL centroid exports (`mm`/`mils` and variants).

```sh
k3 pnp [-o OUTPUT] [--format {csv,json,jlc-cpl}] [--units {mm,mils}] [--position-mode {component-center}] [--exclude-no-bom] [--config PATH] [--write-config [PATH]] [--variant NAME | --all-variants] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad .kicad_pro or .kicad_pcb file (optional if one .kicad_pro in CWD) |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/pnp) |
| `--format` `FORMAT` | single output format; overrides multi-output config mode |
| `--config` `CONFIG` | BOM/PnP JSON/JSONC config (default: ./bom.config if present) |
| `--write-config` `PATH` | write a documented JSONC BOM/PnP config template |
| `--variant` `VARIANT` | filter by specific variant name |
| `--all-variants` | generate PnP for all variants (plus base) |
| `--units` `UNITS` | coordinate units (default: config value or mm) |
| `--position-mode` `POSITION_MODE` | placement position mode (default: config value or component-center) |
| `--exclude-no-bom` | exclude placement-eligible parts that are not BOM-eligible |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Export Pick-and-Place CSV from a board or project
kcr pnp board.kicad_pcb -o output/pnp
```

```sh
# Export PnP in mils for a named variant
kcr pnp project.kicad_pro --variant Proto -o output/pnp
```

## Related

- [kcr bom](bom.md)
- [kcr jlc](jlc.md)
- [kcr fab](fab.md)
