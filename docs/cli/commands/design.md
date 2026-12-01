# `kcr design`

Generate a clean, agent-first KiCad design review bundle (D0 layout) from .kicad_pro or .kicad_sch files. Emits review_summary.json, bom.csv, notes.json, compilation.json, clean black-and-white schematic SVGs with SVG-space .layout.json bounding-box sidecars, and PCB artifacts (pnp.csv, board_summary.json, routing_context.json, copper-layer SVGs).

**Runtime:** Python `kcr` + Native Rust `k3`

**Aliases:** `kcr design-review`, `kcr dr`

**Guide:** [Rendering & Design Review: kcr design](../rendering.md)

## Usage

```sh
kcr design [-h] [-o OUTPUT] [--variant VARIANT]
                             [--doc PCBDOC] [--include-source-docs]
                             [--no-indexes] [--no-color]
                             [file]
```

## Native Rust CLI Equivalent (`k3`)

Implemented natively in the standalone `k3` Rust binary (aliases `design-review`, `dr`). Produces deterministic schematic SVGs, compiled schematic graph, enriched PCB copper SVGs, netlists, manifest, and README.

```sh
k3 design [-o OUTPUT] [--variant NAME] [--doc BOARD] [--include-source-docs] [--no-indexes] [file]
```

## Positional Arguments

| Argument | Description |
| --- | --- |
| `file` | KiCad project or schematic file; optional when one .kicad_pro is in CWD |

## Options

| Flag | Description |
| --- | --- |
| `-o`, `--output` `OUTPUT` | output directory (default: ./output/design_review) |
| `--variant` `VARIANT` | KiCad build variant name for BOM/PnP/component fitted resolution |
| `--doc`, `--pcbdoc` `PCBDOC` | select a specific .kicad_pcb file to include in pcb/ |
| `--include-source-docs` | also export raw design JSON, netlist JSON, and .net under source_documents/ |
| `--no-indexes` | exclude lookup indexes from raw design JSON when --include-source-docs is set |
| `--no-color` | disable ANSI colors and animated spinners |

## Examples

```sh
# Generate a complete design review bundle from a KiCad project
kcr design project.kicad_pro -o output/design
```

```sh
# Native Rust binary shorthand
k3 dr project.kicad_pro -o output/design
```

## Related

- [Rendering & Design Review](../rendering.md)
- [Format Contracts & TypeSpec](../../format_contracts/index.md)
- [Rust Workspace](../../rust_api.md)
