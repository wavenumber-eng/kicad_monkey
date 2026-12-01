# Rust Workspace

`kicad-monkey` ships a **standalone Rust workspace** (Edition 2024, MSRV 1.95, `#![forbid(unsafe_code)]`) with no external EDA runtime required. Applications and tools can embed any of the `kicad-monkey-*` crates directly to parse, validate, compile, and render KiCad designs.

## Workspace Crates

| Crate | Purpose | Role |
| --- | --- | --- |
| **`kicad-monkey-core`** | S-expression AST, parser/writer/patcher, PCB/Schematic/Symbol/Footprint/Project/Worksheet models, hierarchical compilation, Plotter IR, authoring | Core library |
| **`kicad-monkey-fab`** | Pure-Rust fabrication & board-rendering geometry engine over `PcbView` (`FabViewData`, Gerber X2/X1, multi-span Excellon NC Drill + `G85` slots, IPC-2581B, analytic SVG, PnP/BOM CSV, Micro-STEP, all 17 virtual layers — also backing `pcb-svg`, `toon`, and `vdoc` for zero drift) | Native fab engine |
| **`kicad-monkey-svg`** | Direct native SVG serialization for KiCad footprints, symbols, PCBs, and schematic pages with validated styling and viewport fitting | Native SVG renderer |
| **`kicad-monkey-contracts`** | Generated Rust schema contract types (`serde` / `schemars`) for Plotter IR, compiled schematic graphs, and text records | Wire contracts |
| **`cad-text-realization`** | Pure-Rust TrueType/OpenType shaping (`harfrust`, `skrifa`, `ttf-parser`) & Newstroke/outline vector text realization | Font & stroke engine |
| **`kicad-monkey-codegen`** | Schema-to-Rust contract generator (`typify`) for `kicad-monkey-contracts` | Build codegen |
| **`kicad-cruncher-cli`** *(`k3`, Appz release build)* | Standalone native Rust `k3` CLI binary (`bom`, `design`, `fab`/`gerbz`/`ipc2581`, `jlc`, `pcb-layer-step`, `pcb-svg`, `pnp`, `toon`, `vdoc`/`virtual-doc`, `version`) | Native CLI |

> [!NOTE]
> The public `wavenumber-eng/kicad_monkey` Cargo workspace builds the six pure-Rust library/codegen crates (`kicad-monkey-core`, `kicad-monkey-fab`, `kicad-monkey-svg`, `kicad-monkey-contracts`, `cad-text-realization`, `kicad-monkey-codegen`) with zero external native sidecar dependencies. The `k3` binary (`kicad-cruncher-cli`, which embeds the Geometer 3D client) is built and distributed through the Wavenumber Appz release pipeline.

## Native Rust CLI Commands (`k3`)

Ten performance-critical workflows are compiled directly into the standalone pure-Rust `k3` binary (completely independent of Python, sharing the exact command surface documented in the per-command CLI pages):

- [`k3 bom`](cli/commands/bom.md) — native BOM generation (CSV, grouped CSV, JLC CSV, raw/grouped/generic JSON, variants)
- [`k3 design`](cli/commands/design.md) (`design-review`, `dr`) — deterministic design-review bundles, compiled schematic graphs, and enriched schematic/PCB SVGs
- [`k3 fab`](cli/commands/fab.md) (`gerbz`, `ipc2581`) — pure-Rust Gerber X2/X1, Excellon NC Drill (`G85` slots & blind/buried/microvia spans), IPC-2581 Rev B, analytic SVGs, PnP/BOM CSVs, Micro-STEP, all 17 virtual fab layers, `fab.jsonc`, and `--bake`
- [`k3 jlc`](cli/commands/jlc.md) — one-shot JLCPCB BOM CSV + CPL CSV (+ optional Gerbers & NC Drill)
- [`k3 pcb-layer-step`](cli/commands/pcb-layer-step.md) — pure-Rust per-layer ISO 10303-21 AP214 STEP alignment models + manifest
- [`k3 pcb-svg`](cli/commands/pcb-svg.md) — configurable `FabViewData`-backed physical PCB, board-domain, all 17 virtual layers, and 3D wireframe HLR SVG views (with automatic external STEP fallback and `--embedded-only`)
- [`k3 pnp`](cli/commands/pnp.md) — Pick-and-Place centroid exports (CSV, JSON, JLC CPL, `mm`/`mils`, variants)
- [`k3 toon`](cli/commands/toon.md) — shaded top/bottom board illustrations built on `FabViewData` with solder-mask themes, virtual layers, variant filtering, automatic external STEP resolution, and `--embedded-only`
- [`k3 vdoc`](cli/commands/vdoc.md) (`virtual-doc`) — clean & bake the 17 virtual fab layers onto `F.Fab`/`B.Fab`/`User.*` across boards (`.kicad_pcb`), footprints (`.kicad_mod`), and `.pretty` libraries with `--preset`, `--fab-only`, collision detection, and `vdoc.jsonc`
- [`k3 version`](cli/commands/version.md) — binary version metadata (`--build-info` provenance)

## Quick Example (Rust)

```rust
use kicad_monkey_core::sexpr::parse;
use kicad_monkey_core::{
    BoardPlotContractLimits, BoardPlotLimits, board_plot_document, project_board_plot_artifact_a0,
};
use kicad_monkey_svg::{
    SvgFitOptions, ValidatedSvgRenderContextA1, ViewportPolicy, render_board_svg,
};

fn render_board(pcb_source: &str) -> Result<String, Box<dyn std::error::Error>> {
    let _tree = parse(pcb_source)?;
    let plot_doc = board_plot_document(pcb_source, BoardPlotLimits::default())?;
    let projected = project_board_plot_artifact_a0(
        &plot_doc,
        BoardPlotContractLimits::default(),
    )?;
    let fit = ViewportPolicy::Fit(SvgFitOptions {
        padding_nm: 1_000_000,
        min_extent_nm: 1_000_000,
        fallback: None,
    });
    let artifact = render_board_svg(&projected, fit, &ValidatedSvgRenderContextA1::defaults())?;
    Ok(artifact.svg)
}
```

## Building, Testing & Rustdoc

```sh
# Format, lint, and test every crate in the standalone workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked

# Generate and open full API rustdoc for all crates
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --open
```

## Native Rust Fabrication Engine: `kicad-monkey-fab`

`kicad-monkey-fab` provides direct pure-Rust fabrication output generation over `kicad-monkey-core::PcbView` (zero `unsafe`, zero KiCad runtime, KiCad >= 7 PCBs):

```rust
use kicad_monkey_fab::{FabAllOptions, KiCadFab};

fn export_fab(pcb_path: &str, out_dir: &str) -> Result<(), Box<dyn std::error::Error>> {
    let fab = KiCadFab::from_pcb_file(pcb_path)?;
    let output = fab.write_all(out_dir, &FabAllOptions {
        gerbers: true,
        drill: true,
        ipc2581: true,
        svg: true,
        pnp: true,
        bom: true,
        micro_step: true,
        virtual_layers: vec!["CUTOUTS".into(), "PIN1_TOP".into()],
        ..FabAllOptions::default()
    })?;
    println!("Wrote {} fabrication file(s)", output.files.len());
    Ok(())
}
```

Calibrated directly against `kicad-cli 10.0.8` + `gerbv` across all 8 unified `pcb_fab` synthetics (**42/42 P1**, **6/6 P2 drills/slots**, **5/5 P3 silkscreen** — 100.0%) and 22 KiCad >= 7 real-world boards up to 12 layers (**100% copper parity**, **39/39 P2 drills/slots**, **189/192 P1** at mean `0.9961 / 0.9996`), running **2.4x–7.5x faster** than the Python `KiCadFabView` pipeline.
