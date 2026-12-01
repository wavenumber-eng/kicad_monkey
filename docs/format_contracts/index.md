# Format Contracts, JSON Schemas & TypeSpec

`kicad-monkey` and `kicad-cruncher` publish versioned, machine-verifiable wire
contracts for analytic fabrication views, Plotter IR display lists, compiled
schematic graphs, design-review manifests, and CLI JSONC configuration files.

The `schema` string in each payload is the **contract version**; the Python and
Rust package versions are release metadata and are intentionally separate from
these schema IDs. Any incompatible payload-shape change requires a new schema
ID unless the existing contract already allows it without changing field
meaning.

## Why TypeSpec?

Wire contracts in `kicad-monkey` are authored in **TypeSpec** (`.tsp`) and
compiled to standard **JSON Schema Draft 2020-12** (`.schema.json`), rather
than hand-writing thousands of lines of raw JSON Schema.

When a toolkit emits structured JSON for downstream tools — viewers, BOM/ERP
pipelines, DRC checkers, diff tools, web apps, or AI design-review agents —
hand-maintaining raw JSON Schema alongside Python serializers, Rust structs,
and documentation inevitably drifts: fields flip between optional and nullable,
integer bounds or tagged-union discriminators diverge, and nested `$defs` /
`anyOf` / `unevaluatedProperties` boilerplate becomes difficult to audit.
Authoring each wire contract once in TypeSpec eliminates that drift.

### Wire Shape vs. Adapter Boundary

`kicad-monkey` cleanly separates **wire shape** from **runtime behavior**:

```text
TypeSpec (.tsp): single source of truth for wire shape
  ├── compiled JSON Schema (.schema.json, Draft 2020-12)
  ├── generated Python transport structs (msgspec, strict decode/encode)
  └── generated Rust contract structs (serde / schemars via typify)
          │
          ▼
Handwritten Python & Rust adapters
  ├── UTF-8 framing & resource ceilings (byte, count, and recursion limits)
  ├── cross-field semantic invariants & schema migration checks
  └── public APIs (KiCadFabView, KiCadPcb, KiCadSchematic, kcr CLI)
```

- **What TypeSpec owns**: exact JSON structure, required vs. optional vs.
  nullable fields, literal `schema` version tokens (`kicad_monkey.fab_view.a0`,
  etc.), discriminated unions, whole-nanometre integer ranges, and closed vs.
  open object policies.
- **What handwritten adapters own**: raw byte/UTF-8 decoding, pre-materialization
  resource limits, duplicate-key rejection, cross-field semantic validation,
  and high-level query methods.
- **What TypeSpec does not model**: raw KiCad S-expression AST nodes, mutable
  `KiCadPcb` / `KiCadSchematic` / `KiCadSymbolLib` editing trees, or live
  rendering state. Those remain native Python and Rust domain models built for
  interactive authoring and fast queries.

### Benefits for Downstream Consumers

1. **Readable source specs**: TypeSpec `.tsp` definitions read like concise
   typed interfaces instead of verbose JSON Schema boilerplate.
2. **Standard JSON Schema for every language**: Every compiled `.schema.json`
   works with standard Draft 2020-12 validators and code generators in Python,
   Rust, TypeScript, Go, Java, or C# — with zero TypeSpec toolchain required at
   runtime.
3. **Immutable published contracts**: Once a schema ID (such as
   `kicad_monkey.fab_view.a0`) is published, its shape stays frozen. Breaking
   semantic changes advance the major revision letter (`a0` → `b0` → `c0`).
4. **Python & Rust parity**: Both Python (`msgspec`) and Rust (`serde` via
   `kicad-monkey-contracts`) validate against the exact same contract shapes.

## Revision Scheme

Every schema ID ends with a `<letter><number>` revision suffix (for example
`a0`, `a1`, `b0`):

- **Leading letter (`a`, `b`, `c`, …)** — major revision. Increments on any
  breaking change (removing/renaming fields, narrowing types, changing units or
  coordinate conventions).
- **Trailing number (`0`, `1`, `2`, …)** — additive minor revision within that
  major family. Existing fields preserve their exact meaning and required shape.

Consumers should match supported schema IDs explicitly rather than guessing
across major revisions.

## Contract Catalog

### Fabrication & `KiCadFabView` Contracts

| Schema ID | Producer / Consumer | Scope |
| --- | --- | --- |
| `kicad_monkey.fab_view.a0` | `KiCadFabView.to_json()` / `JsonFabView.from_json()` | Whole-nanometre (`+Y` up) normalized board view: board metadata, stackup, profile + cutouts, per-layer lands/strokes/areas/clears/routs, holes + routed slots, components, padstacks, nets, and BOM rows. |
| `kicad_monkey.fab_gerber_options.a0` | `Fab.to_gerbers(...)` | Gerber X2/X1 writer options, datum/offset, layer toggles, dual-key extension overrides, virtual layers, and `profile_cutouts`. |
| `kicad_monkey.fab_nc_drill_options.a0` | `Fab.to_nc_drill(...)` | Excellon NC Drill options (precision, datum, offset, `G85` slots, board-edge rout). |
| `kicad_monkey.fab_ipc2581_options.a0` | `Fab.to_ipc2581(...)` | IPC-2581 Rev B `.cvg` options, document layers, and virtual `ASSEMBLY`/`DOCUMENT` layers. |
| `kicad_monkey.fab_svg_options.a0` | `Fab.to_svg(...)`, `Fab.to_layer_svgs(...)` | Composite and per-layer SVG options, layer colours, clipping, mirroring, and metadata annotations. |

### CLI Configuration Contracts (JSONC)

| Schema ID | File | Scope |
| --- | --- | --- |
| `kicad_cruncher.fab_config.a0` | `fab.jsonc` | Turnkey `kcr fab` settings (Gerber, NC Drill, IPC-2581, PnP, BOM, Micro-STEP) plus the shared `"virtual_layers"` policy inherited read-only by `vdoc`, `pcb-svg`, and `toon`. |
| `kicad_cruncher.vdoc_config.a0` | `vdoc.jsonc` | `kcr vdoc` mapping from canonical virtual layers to native KiCad `User.*` layers, collision policy, and local `virtual_layers` overrides. |
| `kicad_cruncher.pcb_svg.config.a0` | `pcb.svg.config` | Configured multi-view PCB SVG & Toon presets (physical copper, drills, silkscreen, 3D HLR, and virtual layers). |
| `kicad_cruncher.pcb_layer_step.config.a0` | `pcb-layer-step.jsonc` | 3D planar/Micro-STEP alignment layer export configuration. |
| `kicad_cruncher.bom.config.a0` | `bom.jsonc` | BOM, PnP, and JLCPCB workbook normalization rules. |

### Plotter IR & Design Review Contracts (Rust + Python)

| Contract Family | Producer | Scope |
| --- | --- | --- |
| **Board Plotter IR (`a0`)** | `kicad-monkey-core` / `kicad-monkey-contracts` | Source-faithful KiCad PCB display list calibrated against `kicad-cli`, consumed directly by `kicad-monkey-svg`. |
| **Schematic & Symbol Plotter IR (`a0`)** | `kicad-monkey-core` / `kicad-monkey-contracts` | Source-faithful schematic sheet, worksheet, and symbol display lists with deterministic text/stroke geometry. |
| **Compiled Schematic Graph (`a0`)** | `kicad-monkey-core` / `kcr design` | Occurrence-scoped hierarchical connectivity graph (sheets, component occurrences, local/global nets, terminals, bus/alias bindings, and SVG artifact links). |
| **Design Review Bundle (`kcr design`)** | `kicad-cruncher-cli` / `kcr design` | Enriched schematic SVGs, PCB copper SVGs, structured design JSON, KiCad netlist JSON + S-expression netlist, and machine-readable review manifest. |

## Manufacturing File Format Conventions

- **Gerber X2/X1**: Conforms to Ucamco Gerber Layer Format Specification 2026.05
  (`%FSLAX46Y46*%` 6-decimal millimetre 1 nm grid, `%TF.FileFunction` /
  `%TF.FilePolarity` / `%TF.SameCoordinates`, positive flashed pads, closed
  positive regions, stroked `Edge.Cuts` outer profile and interior cutouts).
- **Excellon NC Drill**: Unambiguous explicit-decimal metric coordinates
  (`FMAT,2`, `METRIC`, `X{mm:.4f}Y{mm:.4f}`), plated/non-plated split, and
  two-point `G85` routed slots (`X..Y..G85X..Y..`).
- **IPC-2581 Rev B**: Strict schema-valid `.cvg` XML with `<StackupGroup>`
  limited to physical layers and virtual layers emitted as standalone `<Layer>`
  / `<LayerFeature>` records.
- **Micro-STEP**: ISO 10303-21 AP242/AP214 with `MAPPED_ITEM` solid instancing.

## See Also

- [Fab & `KiCadFabView`](../fab.md)
- [Virtual Fab Layers (All 17 Layers)](../virtual_layers.md)
- [Rust Workspace & `kicad-monkey-contracts`](../rust_api.md)
- [Plotter IR & Oracle SVG](../plotter_ir.md)
