# Rust Workspace Overview

Alongside its Python library, `kicad-monkey` ships a **standalone, pure-Rust workspace** built for repeatable performance, zero-copy source indexing, and embeddable tooling — with **no KiCad desktop installation, no Python interpreter, and no OpenCASCADE (OCCT) runtime required**.

---

## Why Pure Rust Alongside Python?

Python (`kicad-monkey` + `kcr`) excels at interactive hardware scripting, spreadsheet generation, and rapid prototyping. When you need low memory overhead, consistent multi-board CI throughput, or a native library you can embed directly into a Rust service, desktop app, or WASM target, the Rust workspace gives you direct native access to the exact same KiCad 7–11 formats:

- **`#![forbid(unsafe_code)]` workspace-wide**: Every crate in the workspace enforces `unsafe_code = "forbid"` (via `[workspace.lints.rust]` or crate-local `[lints.rust]`) — zero `unsafe` blocks across S-expression parsing, font shaping, fabrication geometry, SVG emission, and STEP export.
- **Rust Edition 2024, MSRV 1.95**: Pinned via `rust-toolchain.toml` and tested with `--locked` builds and strict Clippy lints (`cognitive_complexity`, `too_many_arguments`, `too_many_lines`, `allow_attributes_without_reason`).
- **Zero-copy span indexing & typed fresh authoring**: `PcbView` and `FootprintView` index S-expression byte spans over `&str` without allocating an entire mutable AST up front, targeted edits apply byte-range `Patch` replacements that leave untouched KiCad 10/11 syntax byte-for-byte intact, and `pcb_authoring` constructs validated fresh KiCad 9 (`20241229`), KiCad 10 (`20260206`), and KiCad 11 (`20261031`) `.kicad_pcb` and `.kicad_mod` files directly from typed Rust structs.
- **Zero KiCad / OCCT runtime**: Gerber X2/X1, Excellon NC Drill (`G85` routed slots & blind/buried spans), IPC-2581 Rev B, analytic PCB/Schematic/Symbol/Footprint SVGs, all 17 virtual fab layers, and ISO 10303-21 Micro-STEP run completely standalone.

> [!NOTE]
> **Rust Library Crates vs. Native `k3` CLI Binary:** This section (and the auto-generated `rustdoc` Crate API) documents the **six pure-Rust library and codegen crates** built directly from the public `wavenumber-eng/kicad_monkey` Cargo workspace. The standalone native **`k3` CLI executable** (`kicad-cruncher-cli`, which additionally embeds the Geometer `2026.12.9` client for STEP HLR, Toon, and whole-board `step`/`glb`) is documented in the [Native Rust CLI (`k3`) Guide](../cli/k3.md).

---

## Workspace Crate Dependency DAG

Each crate owns a clean, acyclic slice of the stack so downstream Rust tools compile only what they need (for example, a contract consumer or text shaper never pulls in fabrication geometry or SVG serialization):

```text
  cad-text-realization   (Newstroke vector fonts + HarfBuzz/Skrifa OpenType shaping & outlines)
         │
         ├──▶ kicad-monkey-contracts  (TypeSpec-generated strict serde DTOs; ZERO schemars runtime)
         │           │
         ▼           ▼
       kicad-monkey-core   (S-expr lexer/parser/patcher, PCB/Footprint/Sch/Sym/Project views,
         │                  hierarchical compilation, Plotter IR, KiCad 9–11 fresh authoring)
         │
         ├──▶ kicad-monkey-fab   (whole-nm FabViewData, 17 virtual layers, Gerber/Drill/IPC-2581/
         │                        SVG/PnP/BOM/Micro-STEP, board & footprint vdoc baking)
         │
         └──▶ kicad-monkey-svg   (direct typed SVG rendering for boards, footprints, symbols,
                                  and schematic pages — consumes contracts + core)

  kicad-monkey-codegen   (standalone dev/build binary: Draft 2020-12 JSON Schema -> Rust via
                          schemars + typify + syn + prettyplease; no runtime link into apps)
```

---

## Adding Crates to Your Project

All six workspace crates currently set `publish = false` while crates.io publication is prepared separately. Consume them via a Cargo `git` dependency pinned to a tag/commit or a local `path` checkout:

```toml
[dependencies]
# Option 1: Git dependency (pin to a release tag or commit rev)
kicad-monkey-core = { git = "https://github.com/wavenumber-eng/kicad_monkey", tag = "v2026.12.10" }
kicad-monkey-fab  = { git = "https://github.com/wavenumber-eng/kicad_monkey", tag = "v2026.12.10" }
kicad-monkey-svg  = { git = "https://github.com/wavenumber-eng/kicad_monkey", tag = "v2026.12.10" }

# Option 2: Local workspace / vendor checkout
# kicad-monkey-core = { path = "../kicad_monkey/src/rs/kicad-monkey-core" }
# kicad-monkey-fab  = { path = "../kicad_monkey/src/rs/kicad-monkey-fab" }
```

### Building, Testing & Local `rustdoc`

```sh
# Format, lint, and test every crate in the workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo test --workspace --locked

# Generate and open full rustdoc API documentation
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --open
```

---

## Explore the Rust Docs

- [Crate-by-Crate Reference](crates.md) — responsibilities, verified public entry points, exact dependencies, and selection guidance for all 6 crates.
- [Fabrication & Virtual Layers (`kicad-monkey-fab`)](fab.md) — `FabViewData`, `KiCadFab`, all 17 virtual layers, Gerber/Drill/IPC-2581B/Micro-STEP/SVG writers, `vdoc` baking, and key differences from the Python API.
- [Practical Rust Cookbook](cookbook.md) — five copy-pasteable, API-verified recipes covering `PcbView::parse`, lossless byte-range `Patch` editing, fabrication exports, direct typed SVG rendering, and fresh KiCad 10/11 board & footprint authoring.
- [Native Rust CLI (`k3`) Guide](../cli/k3.md) — command-by-command comparison between Python `kcr` and the standalone native Rust `k3` executable.
- [Format Contracts & TypeSpec](../format_contracts/index.md) — how `kicad-monkey-contracts` and `kicad-monkey-codegen` keep Rust, Python, and TypeScript wire types in lockstep.

---

## Standalone Rust EM & Simulation Demos

Two standalone example crates under `examples/rust/` (kept outside the main workspace so `kicad-monkey-core` and `kicad-monkey-fab` carry no GPU or GUI dependencies) demonstrate building downstream physics engines on top of ThunderScope Rev 5.3 geometry and stackups. Both are **reference-only examples**; production sign-off requires modeling manufacturing tolerances, etch factor, dispersion, conductor losses, and 3D launch/via effects:

- **Rust → WebAssembly 2D Quasi-TEM & 1D TDR (`examples/rust/thunderscope_em_wasm/`):** Compiles to a ~64 KB `wasm32-unknown-unknown` binary with no external crate dependencies and powers the [interactive ThunderScope EM solver](../examples/thunderscope_impedance_solver.html) directly in the browser.
- **Rust + `wgpu` WGSL Compute 3D Yee FDTD (`examples/rust/thunderscope_fdtd_wgpu/`):** Runs 3D graded-Z Maxwell Yee curl kernels (`update_h` / `update_e` in WGSL) on the GPU over a cropped `12.00 × 3.41 × 1.57 mm` ThunderScope `FE_50Z` microstrip volume with matched 50 Ω resistive terminations and optional `In1.Cu` split-plane voids.
