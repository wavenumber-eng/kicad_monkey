# thunderscope-em-wasm

Pure-Rust 2D graded-mesh conservative Finite-Volume Quasi-TEM Laplace solver
and 1D Leapfrog Yee Telegrapher FDTD/TDR engine compiled to
`wasm32-unknown-unknown` with no external crate dependencies (no `wasm-bindgen`
or WebGPU required).

This crate powers the interactive ThunderScope Rev 5.3 impedance and
split-plane TDR widgets embedded in the `kicad-monkey` documentation site.

> **Reference only:** Reference demonstration of browser-side EM tooling over
> `kicad-monkey` geometry and stackup data. Production sign-off requires
> modeling manufacturing tolerances, etch factor, frequency-dependent $D_k(f)$
> and dielectric loss, conductor roughness, and 3D via/connector discontinuities.

## Build & Test

Run native unit tests (validates bare `FE_50Z` against Hammerstad-Jensen plus
ThunderScope `FE_100Z_Diff` and `PCIe` `In3.Cu` stripline targets):

```sh
cargo test --manifest-path examples/rust/thunderscope_em_wasm/Cargo.toml
```

Compile the standalone `.wasm` module:

```sh
cargo build \
  --manifest-path examples/rust/thunderscope_em_wasm/Cargo.toml \
  --target wasm32-unknown-unknown \
  --release
```

The compiled ~64 KB binary lands at
`examples/rust/thunderscope_em_wasm/target/wasm32-unknown-unknown/release/thunderscope_em_wasm.wasm`
and is copied to `assets/wasm/thunderscope_em_wasm.wasm` for the docs site.
