## How It Works

`kcr design` (aliases `kcr design-review`, `kcr dr`) builds a self-contained, **agent-first D0 design-review bundle** from a KiCad project (`.kicad_pro`) or standalone schematic (`.kicad_sch`). Every artifact is written into a staging directory first and **published atomically** to `-o <dir>` (default `./output/design_review`) only after every path listed in `design_review_manifest.json` is verified to exist inside the bundle.

### Bundle Layout

| Path | Schema / Format | Contents |
| --- | --- | --- |
| `README.md` | Markdown | Agent-first navigation guide and quick component/net/sheet counts |
| `design_review_manifest.json` | `kicad_cruncher.design_review_manifest.d0` | Machine index of every written sheet, board, layer SVG, and optional source doc |
| `design_review_report.json` | `kicad_cruncher.design_review_report.a0` | Per-sheet render outcomes, warnings, and timings |
| `review_summary.json` | JSON | Compact LLM-first summary (components, nets, power rails, ERC hints, directives, notes, sheets, boards) |
| `compilation.json` | JSON | Authoritative compiled schematic connectivity graph |
| `bom.csv` | CSV | Variant-resolved flat BOM |
| `notes.json` | JSON | Consolidated schematic text/notes with SVG bounding boxes |
| `schematics/<Sheet>.svg` + `<Sheet>.layout.json` | SVG + JSON | Clean black-and-white schematic SVGs paired with SVG-space bounding boxes for sub-circuit cropping |
| `pcb/` | CSV + JSON + SVG | `pnp.csv`, `board_summary.json`, `routing_context.json`, `manifest.json` (`kicad_cruncher.pcb_svg_manifest.a0`), and `layers/<LAYER>.svg` copper-layer review plots |
| `source_documents/` *(opt-in)* | JSON + `.net` | Raw design JSON, netlist JSON, and KiCad `.net` export when `--include-source-docs` is passed |

## Input Auto-Detection

When `file` is omitted, `kcr design` searches in strict order:
1. A single `*.kicad_pro` in the current working directory.
2. A single `*.kicad_pro` inside an **immediate non-hidden child directory** (matching `acr dr` repo-root convenience).

Only `.kicad_pro` and `.kicad_sch` inputs are accepted. Passing a `.kicad_pcb` directly fails with exit code `1` (pass the owning `.kicad_pro` and use `--doc <board>` to select a specific PCB).

## Flag Interactions & Diagnostics

1. **`--no-indexes` requires `--include-source-docs`**:
   - `--no-indexes` strips lookup index tables from the raw design JSON inside `source_documents/`. When `--include-source-docs` is **not** set, `--no-indexes` has no visible effect because `source_documents/` is not emitted.
2. **Never-stop per-artifact diagnostics**:
   - Boards with no `Edge.Cuts` outline still emit empty SVGs and record the warning `"board has no outline on Edge.Cuts and nothing to plot"` rather than aborting the schematic review bundle.
   - Schematic and PCB render diagnostics are captured inside `design_review_report.json` and `design_review_manifest.json` so reviewers see the complete picture in one pass.
3. **Python `kcr design` vs native Rust `k3 design`**:
   - Both runtimes implement the identical D0 bundle contract, manifest schema, and CLI flags (`k3 dr` is typically much faster on large multi-sheet designs). See the [Native Rust CLI (`k3`) Parity Guide](../k3.md).
