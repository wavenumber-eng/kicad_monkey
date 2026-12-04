# thunderscope-fdtd-wgpu

Standalone Rust + **`wgpu` WGSL Compute** 3D graded-Z Maxwell Yee FDTD wave
propagation demo on a cropped **12.00 × 3.41 × 1.57 mm** (`160 × 64 × 28`
cells, $\Delta t = 49.8\text{ fs}$) section of ThunderScope Rev 5.3's `FE_50Z`
microstrip (`W = 0.213 mm`, `h = 110.7 µm`, `Dk = 3.23`, `F.Cu` over `In1.Cu`
GND + coplanar GND pours).

This crate intentionally carries its own `[workspace]` table so `kicad-monkey-core`
and `kicad-monkey-fab` carry no GPU dependencies.

## Scope & Framing

> **Reference only:** Reference example for 3D full-wave field and return-path
> discontinuity visualization. Production SI sign-off requires mesh convergence
> studies, CPML tuning, port de-embedding, dispersive dielectric and
> conductor-loss models, and fab tolerances.

- **3D Full-Wave Field Visualization:** Uses graded-Z Yee curl kernels (`update_h`
  and `update_e` in `src/shaders/yee_fdtd.wgsl`), matched 50 Ω lumped resistive
  source/load terminations (`Ez` only across the vertical dielectric gap), and
  cubic-graded Heaviside-matched absorbing sponge boundaries to visualize 3D
  electromagnetic wave propagation and return-path disruption over an `In1.Cu`
  split-plane void.
- **2D Laplace vs. 3D FDTD:** Use the 2D graded-mesh Quasi-TEM Laplace solver in
  `examples/thunderscope_impedance_solver/` (Python) or
  `examples/rust/thunderscope_em_wasm/` (Rust/WASM) for controlled-impedance
  extraction ($Z_0$, $Z_{\text{diff}}$, $Z_{\text{odd}}$, $Z_{\text{even}}$;
  bare single-ended microstrip $Z_0$ matches Hammerstad-Jensen within 0.35%).
  Use this 3D Yee FDTD app to inspect full-wave propagation, fringing fields,
  and return-plane discontinuities on the GPU.

## Run

Run 1,800 Yee steps (~89.7 ps, full pulse transit across the 12 mm line) with an
intact `In1.Cu` reference plane:

```sh
cargo run --release --manifest-path examples/rust/thunderscope_fdtd_wgpu/Cargo.toml -- --steps 1800
```

Inject a 1.2 mm split-plane void in `In1.Cu` beneath the trace and compare the
resulting `output/ez_dielectric_slice.ppm` field plot:

```sh
cargo run --release --manifest-path examples/rust/thunderscope_fdtd_wgpu/Cargo.toml -- --steps 1800 --split-void-mm 1.2
```
