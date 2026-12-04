# thunderscope_impedance_solver

Extracts copper geometry and stackup data from `KiCadFabView` to run a **2D
Quasi-TEM impedance solver** and a **1D Telegrapher FDTD TDR simulator** in
Python and NumPy (no external EM solver). Companion Rust crates provide an
interactive WebAssembly 2D/1D solver with a 3D LVDS viewer and a standalone
`wgpu` 3D Yee FDTD compute demo.

Using the included open-source 6-layer **ThunderScope Rev 5.3** board, this
script slices copper traces, differential pairs, coplanar ground pours, and
reference planes against the board stackup (`F.Cu 43.2 µm / Dk 3.23 110.7 µm /
In1.Cu GND / … / In3.Cu / Dk 3.66 110.7 µm / In4.Cu GND`). It solves the
inhomogeneous 2D Laplace equation
$\nabla \cdot (\varepsilon(x,z)\,\nabla \phi) = 0$ on a non-uniform graded
finite-volume mesh, cross-checks the bare 50 Ω microstrip against Hammerstad-Jensen
(`52.51 Ω` vs. `52.35 Ω`, `0.31%` difference), and propagates a 35 ps TDR edge
along a 1D leapfrog Yee Telegrapher line to show a reference-plane split
discontinuity.

## What It Shows

1. Reading physical copper thicknesses, dielectric heights, $\varepsilon_r$, and loss tangents from `KiCadFabView.stackup()`
2. Slicing copper segments and filled zones across 6 layers for four controlled-impedance structures:
   - **`FE_50Z` (`/CH1/BNC_IN`, `F.Cu`):** 50 Ω coplanar microstrip over `In1.Cu` GND (`50.25 Ω` with conformal LPI mask; `52.51 Ω` bare isolated)
   - **`FE_100Z_Diff` (`/ADC Driver 1/OUT_P & OUT_N`, `F.Cu`):** 100 Ω front-end differential pair (`103.30 Ω` with conformal LPI mask)
   - **`LVDS_ADC` (`/ADC/D3A_P & D3A_N`, `F.Cu`, 31.8 mm):** 100 Ω high-speed ADC-to-FPGA differential pair with 36 curved length-matching meander arcs (interactive 3D view on the docs page)
   - **`PCIe` (`/FPGA/MGT_RX0_P & N`, `In3.Cu`):** 85 Ω Gen3 asymmetric embedded stripline between `In2.Cu` and `In4.Cu` (`83.27 Ω`)
3. Solving 2D conservative Finite-Volume Laplace equations (dielectric and vacuum) via vectorized Red-Black SOR and Gauss's law flux integration for $Z_0$, $Z_{\text{diff}}$, $Z_{\text{odd}}$, $Z_{\text{even}}$, $\varepsilon_{\text{eff}}$, and $v_p$
4. Propagating a 35 ps TDR step through a 1D non-uniform Telegrapher FDTD line to quantify an `In1.Cu` reference-plane split void (`50.25 Ω` intact to `61.68 Ω` peak); the companion WASM viewer adds a live bipolar differential bit on the 31.8 mm LVDS pair
5. Exporting Paper and Dark cross-section $|\mathbf{E}|$-field heatmap SVGs and TDR waveform SVGs

## Governing Equations & Numerical Techniques

### 1. 2D Quasi-TEM Conservative Finite-Volume Laplace Solver

Under the Quasi-TEM approximation, transverse electric fields derive from a
scalar potential $\phi(x, z)$ satisfying Gauss's law in a piecewise-inhomogeneous
dielectric stackup (FR408HR prepreg/core, LPI solder mask, air):

$$\nabla \cdot \bigl(\varepsilon(x, z)\,\nabla \phi(x, z)\bigr) = 0$$

Integrating over each non-uniform graded control volume $\Omega_{i,j}$
($\Delta x_i \times \Delta z_j$, snapped to copper, conformal mask, and
dielectric layer boundaries) yields a flux-conservative 5-point stencil. Across
each cell interface, the effective permittivity uses Patankar's **harmonic
mean** so normal electric displacement $D_n = \varepsilon E_n$ stays continuous
across sharp dielectric jumps (such as FR408HR $D_k = 3.23$ to air $D_k = 1.0$).
Treating copper cells as high-permittivity conductors ($\varepsilon_{\text{PEC}} \to \infty$)
keeps the boundary face aligned with the copper edge without a half-cell staircase offset:

$$G_{i+\frac{1}{2}, j} = \frac{2\,\Delta z_j}{\dfrac{\Delta x_i}{\varepsilon_{i,j}} + \dfrac{\Delta x_{i+1}}{\varepsilon_{i+1,j}}}$$

The resulting symmetric positive-definite linear system is relaxed with
vectorized **Red-Black Successive Over-Relaxation (SOR)** using Young's
uniform-grid optimal relaxation heuristic
$\omega_{\text{opt}} \approx 2 / (1 + \sqrt{1 - \rho_J^2})$ (clamped at `1.93`
in Python and `1.92` in Rust WASM).

### 2. Gauss's Law Charge Extraction & Modal Impedances

Solving the cross-section with the board dielectric profile $\varepsilon(x,z)$
gives per-unit-length capacitance $C$, and solving again in homogeneous vacuum
($\varepsilon_r = 1$) gives $C_0$. From $C$ and $C_0$, Gauss's law flux
integration around the driven conductor $\Gamma$ yields Quasi-TEM
per-unit-length inductance $L = 1 / (c_0^2 C_0)$, effective permittivity
$\varepsilon_{\text{eff}}$, phase velocity $v_p$, and characteristic impedance:

$$C = \frac{Q}{V} = \frac{\varepsilon_0}{V} \oint_{\Gamma} \varepsilon_r(x,z)\,\bigl(-\nabla\phi \cdot \hat{\mathbf{n}}\bigr)\,dl$$

$$\varepsilon_{\text{eff}} = \frac{C}{C_0}, \qquad v_p = \frac{c_0}{\sqrt{\varepsilon_{\text{eff}}}}, \qquad Z_0 = \frac{1}{c_0\sqrt{C\,C_0}}$$

For coupled differential pairs (`FE_100Z_Diff`, `LVDS_ADC`, `PCIe`), odd-mode
($\phi_+ = +1\text{ V},\,\phi_- = -1\text{ V}$) and even-mode
($\phi_+ = +1\text{ V},\,\phi_- = +1\text{ V}$) excitations yield:

$$Z_{\text{diff}} = 2\,Z_{\text{odd}}, \qquad Z_{\text{cm}} = \frac{1}{2}\,Z_{\text{even}}$$

### 3. 1D Leapfrog Yee Telegrapher FDTD (Live Wave & TDR)

Along a non-uniform trace of local per-unit-length capacitance $C(s)$ and
inductance $L(s)$ (for example, jumping across an `In1.Cu` split-plane void),
voltage $V(s,t)$ and current $I(s,t)$ satisfy the coupled Telegrapher
equations, integrated on a staggered space-time Yee leapfrog grid below the
Courant-Friedrichs-Lewy (CFL) stability limit $\Delta t \le \Delta s / v_{p,\max}$:

$$\frac{\partial V}{\partial s} = -L(s)\frac{\partial I}{\partial t}, \qquad \frac{\partial I}{\partial s} = -C(s)\frac{\partial V}{\partial t}$$

Time-domain reflectometry (TDR) converts the port voltage reflection coefficient
$\rho(t) = V_{\text{port}}(t) / V_{\text{inc}}(t) - 1$ directly into apparent
impedance:

$$Z_{\text{TDR}}(t) = Z_{\text{src}}\,\frac{1 + \rho(t)}{1 - \rho(t)}$$

### 4. Standalone GPU 3D Yee Maxwell FDTD (`wgpu`)

The companion Rust crate `examples/rust/thunderscope_fdtd_wgpu/` solves the
full 3D time-domain Maxwell curl equations on a graded-$z$ Yee voxel lattice in
WGSL compute shaders ($\sigma_m = 0$ in the lossless interior and
$\sigma_m/\mu_0 = \sigma/(\varepsilon_0\varepsilon_r)$ in the absorbing sponge):

$$\mu_0 \frac{\partial \mathbf{H}}{\partial t} = -\nabla \times \mathbf{E} - \sigma_m \mathbf{H}, \qquad \varepsilon_0\varepsilon_r \frac{\partial \mathbf{E}}{\partial t} = \nabla \times \mathbf{H} - \sigma \mathbf{E} - \mathbf{J}_s$$

## Domain Volume, Graded Mesh & Numerical Stability Criteria

Choosing the computational box, spatial step sizes $(\Delta x, \Delta y, \Delta z)$,
and time step $\Delta t$ on a 6-layer PCB is governed by wide geometry scales.
An outer microstrip trace is $31.8\text{ mm}$ long, yet sits on a
$110.7\ \mu\text{m}$ prepreg with $43.2\ \mu\text{m}$ copper and
$15.2\ \mu\text{m}$ solder mask (nearly a $2{,}000:1$ ratio from trace length
to mask thickness). Each solver tier chooses its domain and step sizes accordingly:

| Solver Tier | Domain Volume / Span | Spatial Grid / Step | Stability / Convergence Bound |
| :--- | :--- | :--- | :--- |
| **2D FVM Laplace** (Python) | $x \in [-1.5, +1.5]\text{ mm}$ ($\approx 14\,W$ for `FE_50Z`); air headroom $\ge 1.2\text{ mm}$ ($\approx 11\,h_1$) | Graded core $\Delta x_{\text{fine}} = 12\ \mu\text{m}$, $\Delta z_{\text{fine}} = 8\ \mu\text{m}$, stretch $r = 1.13$, edge snapping (`1.5 µm` merge) | Red-Black SOR: $\omega_{\text{opt}} \le 1.93$, unrelaxed GS residual $< 2\times 10^{-6}\text{ V}$ (checked every 40 sweeps, max 2,400) |
| **2D FVM Laplace** (Rust WASM) | $x \in [-1.5, +1.5]\text{ mm}$ ($\approx 14\,W$ for `FE_50Z`, $24\,W$ for `LVDS_ADC`); air headroom $\ge 1.05\text{ mm}$ ($\approx 9.5\,h_1$) | Graded core $\Delta x_{\text{fine}} = 15\ \mu\text{m}$ ($\approx W/8\text{–}W/14$), $\Delta z_{\text{fine}} = 10\ \mu\text{m}$ ($\approx t_{\text{Cu}}/4$), stretch $r \le 1.15$, edge snapping (`1.5 µm` merge) | Red-Black SOR: $\omega_{\text{opt}} \le 1.92$, unrelaxed GS residual $< 3\times 10^{-6}\text{ V}$ (checked every 40 sweeps, max 1,800) |
| **1D Telegrapher FDTD** (Live LVDS & TDR) | LVDS live wave: $L = 31.78\text{ mm}$ ($N = 160$); 24.0 mm TDR: $N = 180$ (WASM) / $240$ (Python) | LVDS: $\Delta s = 200\ \mu\text{m}$ ($\approx 50\text{–}95\text{ cells}/\lambda_{\min}$ at $10\text{–}19\text{ GHz}$); TDR: $\Delta s = 100\text{–}134\ \mu\text{m}$ | 1D CFL: LVDS $S_{\text{CFL}} = 0.42$ ($\Delta t \approx 0.42\text{ ps}$); TDR $S_{\text{CFL}} = 0.45$ ($\Delta t \approx 0.24\text{–}0.32\text{ ps}$) |
| **3D Graded-$z$ Yee FDTD** (`wgpu` GPU) | Cropped `FE_50Z` volume ($12.00 \times 3.41 \times 1.57\text{ mm}$, $160 \times 64 \times 28$ cells) | $\Delta x = 75\ \mu\text{m}$, $\Delta y = 53.25\ \mu\text{m}$, $\Delta z = 18.45\ \mu\text{m}$ (6 cells in `dielectric 1`; $\Delta z_{\min} = 17.5\ \mu\text{m}$ in `In1.Cu`), stretched in air | 3D CFL: $\Delta t = 49.8\text{ fs} < \Delta t_{\text{CFL}} = 54.1\text{ fs}$ ($S_{\text{CFL}} = 0.92$) |

### 1. Boundary Clearance & Graded Mesh Stretching (2D Electrostatics)

- **Shielding-wall clearance:** Placing grounded outer boundaries at least
  $9.5\,h_1$ above the trace and $\pm 12\,h_1$ laterally keeps artificial
  enclosure capacitance error below $\sim 0.1\%$ for open microstrip and
  coplanar pairs.
- **Interface snapping & stretch ratio:** Copper edges, conformal solder
  mask boundaries, dielectric interfaces, and split-plane slot edges are snapped
  onto mesh faces (merging adjacent coordinates within a `1.5 µm` sliver
  tolerance) so material interfaces align closely with cell boundaries.
  Outside the fine conductor zone, adjacent cell widths grow geometrically by
  $r = \Delta x_{k+1}/\Delta x_k \le 1.15$; keeping $r \lesssim 1.2$ preserves
  second-order truncation accuracy and avoids poorly conditioned SOR stencils.
- **Streamline integration step:** When tracing electric field lines
  $\mathbf{E} = -\nabla\phi$, the scalar potential $\phi$ is differentiated in
  **physical millimeters** ($\partial\phi/\partial x_{\text{mm}},\,\partial\phi/\partial z_{\text{mm}}$)
  rather than uniform display pixels, using a bilinearly resampled potential
  and an RK2 arc-length step $\Delta s_{\text{RK2}} = 3.5\ \mu\text{m} \ll t_{\text{Cu}}$
  so streamlines stay smooth and perpendicular to equipotential copper surfaces.

### 2. Courant-Friedrichs-Lewy (CFL) Stability & Numerical Dispersion (FDTD)

Explicit leapfrog Yee FDTD is **conditionally stable**: a numerical wave may not
advance more than one grid cell per time step in vacuum ($c_0$). In 1D and on an
anisotropic 3D graded-$z$ Cartesian lattice, the stability limits are:

$$\Delta t_{\text{1D}} \le \frac{\Delta s}{v_{p,\max}}, \qquad \Delta t_{\text{3D}} \le \frac{1}{c_0\sqrt{\dfrac{1}{\Delta x^2} + \dfrac{1}{\Delta y^2} + \dfrac{1}{\Delta z_{\min}^2}}}$$

- **Why thin PCB dielectrics dominate 3D runtime:** Because $1/\Delta z_{\min}^2$
  dominates the denominator whenever $\Delta z_{\min} \ll \Delta x, \Delta y$,
  resolving a $110.7\ \mu\text{m}$ FR408HR layer with 6 vertical cells
  ($\Delta z = 18.45\ \mu\text{m}$, with $\Delta z_{\min} = 17.5\ \mu\text{m}$
  at `In1.Cu`) pins $\Delta t_{\text{3D}}$ to **49.8 fs**. Stepping a 90–200 ps
  transit therefore requires $1{,}800\text{–}4{,}000$ full-volume 3D Yee updates,
  which fits native GPU compute shaders in `thunderscope-fdtd-wgpu`. For
  interactive browser visualization of the 31.8 mm LVDS pair, the viewer instead
  pairs a 160-station 1D Telegrapher FDTD line with on-demand 2D Quasi-TEM cuts.
- **Spatial sampling & numerical dispersion:** To keep numerical phase-velocity
  dispersion below $\sim 1\%$, FDTD grids require at least
  $N_\lambda = \lambda_{\min}/\Delta s \ge 15\text{–}20$ cells per shortest
  wavelength $\lambda_{\min} = v_p / f_{\max}$ (where $f_{\max} \approx 0.35/t_r$
  for a rise time $t_r$). Both the 1D wave solver ($N_\lambda \approx 50\text{–}95$)
  and 3D Yee lattice ($N_\lambda \approx 25\text{–}40$ in FR408HR for the
  4.5 ps Gaussian pulse, $f_{\max} \approx 65\text{ GHz}$) exceed this threshold.
- **Absorbing boundaries:** Truncating a finite 3D volume uses a cubic-graded
  Heaviside-matched absorbing sponge ($\sigma(d) = \sigma_{\max}(d/L)^3$ with
  $\sigma_m/\mu_0 = \sigma/(\varepsilon_0\varepsilon_r)$ over 12 $x$-cells,
  8 $y$-cells, and 6 top air cells) so outgoing radiated waves attenuate before
  reflecting back onto the trace.

## Inside the Rust Solvers & WGSL Compute Shaders

The two Rust crates under `examples/rust/` each declare their own `[workspace]`
table outside the main `kicad-monkey` Cargo workspace so `kicad-monkey-core`
and `kicad-monkey-fab` remain pure CPU libraries with no GPU or WebAssembly
dependencies.

| Crate | Target & Size | Solver Kernels | Runtime Interface |
| :--- | :--- | :--- | :--- |
| `examples/rust/thunderscope_em_wasm/` (`thunderscope-em-wasm`) | `wasm32-unknown-unknown` (~64 KiB / 65,202 B, 0 external crates) | 2D graded-mesh FVM Laplace (`f64` Red-Black SOR) + 1D Yee Telegrapher (`f64` TDR, `f32` live wave) | Flat C-ABI exports + static linear-memory views (`Float64Array` metrics, `Float32Array` grids/waves) |
| `examples/rust/thunderscope_fdtd_wgpu/` (`thunderscope-fdtd-wgpu`) | Native GPU compute via `wgpu` 24 (`Vulkan`/`DX12`/`Metal`) | Full 3D graded-$z$ Maxwell Yee curl kernels (`update_h`, `update_e` in `f32` WGSL) | Two bind groups (1 uniform + 10 storage buffers, `f32`) + 6-slice `Ez` readback |

### 1. Zero-Dependency Rust WebAssembly Solver (`thunderscope-em-wasm`)

`examples/rust/thunderscope_em_wasm/src/lib.rs` compiles directly to
`wasm32-unknown-unknown` with no `wasm-bindgen` glue. JavaScript calls flat
`#[unsafe(no_mangle)] pub extern "C"` functions (`solve_cross_section`,
`set_coplanar_lr`, `wave_configure_line`, `wave_step`, `wave_reset`) and reads
results directly from WASM linear memory via `Float64Array` (`metrics_ptr`) and
`Float32Array` (`emag_ptr`, `phi_ptr`, `wave_v_ptr`, `tdr_*_ptr`) views.

In the 31.8 mm LVDS viewer (`assets/wn-fdtd-3d-viewer.js`), the browser
instantiates **two independent WASM instances** from the same ~64 KiB binary:

1. **`waveWasm`**: Runs the 160-station 1D odd-mode Telegrapher FDTD continuously
   across the 31.78 mm trace (`wave_step(5)` per animation frame, storing state
   in `f32` buffers) using piecewise-uniform intact and optional split-void
   $(Z_{\text{diff}}, v_p)$ parameters with semi-implicit half-cell matched
   terminations at both ends.
2. **`sliceWasm`**: Runs on demand whenever you click or scrub to a station $s$.
   It passes the asymmetric left/right neighboring copper clearances measured
   from `Thunderscope_Rev5.3.kicad_pcb` via `set_coplanar_lr(cpP, cpN)` (modeled
   as grounded coplanar pours), runs 4 graded-mesh 2D Laplace solves for the
   differential pair (odd and even modes, each in dielectric and vacuum, plus
   intact baseline and 1D TDR passes), and bilinearly resamples $\phi(x, z)$ onto
   the `128 × 64` display buffer so physical-mm RK2 streamlines stay smooth
   across stretched cells. Coupling between the two instances is one-way:
   `waveWasm` modulates the animated field amplitude on the cut plane without
   feeding local station-by-station $Z_{\text{diff}}(s)$ variations back into
   the 1D wave engine.

Inside `solve_laplace` (`src/lib.rs`), face conductances `gx` and `gz` are
precomputed in `f64` with Patankar's harmonic mean ($\varepsilon_{\text{PEC}} = 10^{12}$
inside copper cells), and interior dielectric cells relax in red-black parity
sweeps using Young's uniform-grid SOR heuristic $\omega_{\text{opt}}$:

```rust
// Red-Black SOR sweep on the graded 2D finite-volume stencil (condensed from src/lib.rs)
for parity in 0..2 {
    for i in 1..(nx - 1) {
        let (row, row_gz, row_w, row_e) = (i * nz, i * (nz - 1), (i - 1) * nz, (i + 1) * nz);
        let mut j = 1 + ((i + parity) & 1);
        while j < nz - 1 {
            let idx = row + j;
            if grid.cond[idx] == 0 {
                let (ge, gw, gn, gs) = (gx[idx], gx[row_w + j], gz[row_gz + j], gz[row_gz + j - 1]);
                let rhs = (ge * phi[row_e + j] + gw * phi[row_w + j]
                    + gn * phi[idx + 1] + gs * phi[idx - 1])
                    / (ge + gw + gn + gs);
                let delta = rhs - phi[idx];
                phi[idx] += omega * delta;
                max_delta = max_delta.max(delta.abs());
            }
            j += 2;
        }
    }
}
```

The solver checks the unrelaxed Gauss-Seidel residual $\max|\Delta\phi|$ every
40 sweeps and stops below $3\times 10^{-6}\text{ V}$ (or at the 1,800-sweep cap).
Then `flux_for` integrates dimensionless normal flux $Q/\varepsilon_0$ across
every copper-to-dielectric cell face around conductor 1 (`+1 V`) and, for
differential pairs, conductor 2 (`±1 V`), multiplying by $\varepsilon_0$ in
`solve()` and averaging the two conductors (`0.5 * (q_pos - q_neg)` for odd
mode, `0.5 * (q_pos + q_neg)` for even mode) for a balanced modal capacitance
(neglecting odd/even mode conversion under asymmetric neighbor spacing).

### 2. Standalone `wgpu` 3D Graded-$z$ Yee FDTD (`thunderscope-fdtd-wgpu`)

`examples/rust/thunderscope_fdtd_wgpu/` builds a `160 × 64 × 28` (`286,720`-cell)
3D volume (`12.00 × 3.41 × 1.57 mm`) around ThunderScope's `FE_50Z` microstrip
in `src/grid.rs`:

- **Graded vertical mesh (`dz_m[0..28]`):** `k = 0..=4` (five `25.4 µm` cells =
  `127 µm` total, with `In2.Cu` solid ground at `k = 1`, leaving 3 cells /
  `76.2 µm` of `Dk = 3.66` dielectric below `In1.Cu`), `k = 5` (`17.5 µm`
  `In1.Cu` reference plane with optional split-plane void), `k = 6..=11`
  (6 uniform `18.45 µm` cells = `110.7 µm` FR408HR prepreg, `Dk = 3.23`),
  `k = 12..=13` (2 cells = `43.2 µm` `F.Cu` trace and coplanar ground pours,
  with non-copper cells at `eps_r = 1.8` as a mask/air blend), and
  `k = 14..=27` (14 geometrically stretched air cells starting at `25.0 µm`,
  stretch `r = 1.18`).
- **GPU buffer & bind-group layout (`src/gpu.rs`):** `@group(0)` binds
  `SimUniforms` (uniform buffer) plus 4 read-only storage buffers (`dz_arr`,
  `eps_r`, `sigma` as `f32`, `pec` as `u32`), and `@group(1)` binds 6 read-write
  `f32` Yee field storage buffers (`ex`, `ey`, `ez`, `hx`, `hy`, `hz`). Because
  10 storage buffers per compute stage exceed WebGPU's default limit of 8,
  `src/gpu.rs` requests `max_storage_buffers_per_shader_stage: 12`. Each time
  step submits one compute pass dispatching `update_h` followed by `update_e`
  over `(ceil(160/8), ceil(64/8), 28) = (20, 8, 28)` workgroups
  (`@workgroup_size(8, 8, 1)`).

The two `f32` WGSL compute kernels (condensed from `src/shaders/yee_fdtd.wgsl`)
step Faraday's law and Ampère-Maxwell's law on the staggered Yee lattice.
Magnetic loss matches the electric absorbing sponge via the Heaviside condition
$\sigma_m/\mu_0 = \sigma/(\varepsilon_0\varepsilon_r)$:

```wgsl
@compute @workgroup_size(8, 8, 1)
fn update_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x; let j = gid.y; let k = gid.z;
    if (i >= u.nx - 1u || j >= u.ny - 1u || k >= u.nz - 1u) { return; }

    let id = idx3(i, j, k);
    let dz_h = 0.5 * (dz_arr[k] + dz_arr[k + 1u]);
    let loss_h = sigma[id] / (EPS0 * max(1.0, eps_r[id]));
    let a = (1.0 - 0.5 * u.dt * loss_h) / (1.0 + 0.5 * u.dt * loss_h);
    let b = (u.dt / MU0) / (1.0 + 0.5 * u.dt * loss_h);

    hx[id] = a * hx[id] - b * ((ez[idx3(i, j + 1u, k)] - ez[id]) / u.dy
                             - (ey[idx3(i, j, k + 1u)] - ey[id]) / dz_h);
    hy[id] = a * hy[id] - b * ((ex[idx3(i, j, k + 1u)] - ex[id]) / dz_h
                             - (ez[idx3(i + 1u, j, k)] - ez[id]) / u.dx);
    hz[id] = a * hz[id] - b * ((ey[idx3(i + 1u, j, k)] - ey[id]) / u.dx
                             - (ex[idx3(i, j + 1u, k)] - ex[id]) / u.dy);
}
```

In `update_e`, copper voxels (`pec[id] != 0`) are clamped to zero field, and the
lumped 50 Ω matched source and load conductivity (`r_port_sigma`) is applied
only to `ez` across the vertical dielectric gap (`k = 6..=11`) so tangential
`ex` and `ey` components remain unperturbed:

```wgsl
@compute @workgroup_size(8, 8, 1)
fn update_e(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x; let j = gid.y; let k = gid.z;
    if (i == 0u || j == 0u || k == 0u || i >= u.nx - 1u || j >= u.ny - 1u || k >= u.nz - 1u) {
        return;
    }
    let id = idx3(i, j, k);
    if (pec[id] != 0u) { ex[id] = 0.0; ey[id] = 0.0; ez[id] = 0.0; return; }

    let dz_e = dz_arr[k];
    let eps = EPS0 * max(1.0, eps_r[id]);
    let sig_bg = sigma[id];

    // Lumped 50 ohm source/load conductivity applies to vertical Ez only
    let in_port = (j >= u.sig_j0 && j <= u.sig_j1) && (k >= u.gap_k0 && k <= u.gap_k1);
    let is_src = (i == u.src_i) && in_port;
    let is_load = (i == u.load_i) && in_port;
    var sig_z = sig_bg;
    if (is_src || is_load) { sig_z = sig_z + u.r_port_sigma; }

    let c1_xy = (1.0 - 0.5 * u.dt * sig_bg / eps) / (1.0 + 0.5 * u.dt * sig_bg / eps);
    let c2_xy = (u.dt / eps) / (1.0 + 0.5 * u.dt * sig_bg / eps);
    let c1_z  = (1.0 - 0.5 * u.dt * sig_z / eps)  / (1.0 + 0.5 * u.dt * sig_z / eps);
    let c2_z  = (u.dt / eps) / (1.0 + 0.5 * u.dt * sig_z / eps);

    ex[id] = c1_xy * ex[id] + c2_xy * ((hz[id] - hz[idx3(i, j - 1u, k)]) / u.dy
                                     - (hy[id] - hy[idx3(i, j, k - 1u)]) / dz_e);
    ey[id] = c1_xy * ey[id] + c2_xy * ((hx[id] - hx[idx3(i, j, k - 1u)]) / dz_e
                                     - (hz[id] - hz[idx3(i - 1u, j, k)]) / u.dx);
    var j_src: f32 = 0.0;
    if (is_src) { j_src = -u.r_port_sigma * u.src_val; }
    ez[id] = c1_z * ez[id] + c2_z * ((hy[id] - hy[idx3(i - 1u, j, k)]) / u.dx
                                   - (hx[id] - hx[idx3(i, j - 1u, k)]) / u.dy - j_src);
}
```

Every 20 steps (and on the final step), `src/gpu.rs` synchronously copies the 6
contiguous dielectric-gap `Ez` slices (`k = 6..=11`) back to host memory,
promotes `f32` samples to `f64` to integrate near-end (`src_i + 12`) and far-end
(`load_i - 12`) probe voltages across the prepreg height
($V = \sum_{k=6}^{11} E_z[k]\,\Delta z_k$, matching the upward-$E_z$ launch
polarity), and caches the mid-dielectric slice (`k = 8`). After the time loop
finishes, `src/main.rs` writes that final `k = 8` snapshot once to
`<out-dir>/ez_dielectric_slice.ppm` (default `output/ez_dielectric_slice.ppm`).

In a reference intact-plane run of the default 1,800 Yee steps (`89.7 ps` at
$\Delta t = 49.8\text{ fs}$) on an AMD Radeon RX 7600 XT, wall time is `1.29 s`
(`398.6 Mcell-steps/s`, including per-step queue submits and every-20-step
synchronous readbacks; throughput varies with GPU, driver, and backend). The
1 V matched-source Gaussian pulse launches `0.531 V` at the near-end probe
(slightly above `0.500 V` because the coarse 4-cell trace and half-cell Yee PEC
offset yield a discrete line impedance near `~56 Ω` against the 50 Ω port) and
arrives at `0.489 V` at the far-end probe.

- **3D Yee discretization & GPU notes:** Using `dz_h = 0.5 * (dz[k] + dz[k + 1])`
  with `dz_e = dz[k]` is energy-conserving and stable, while local spatial order
  drops from 2nd-order to 1st-order at $\Delta z$ transitions (`k = 4→5`, `5→6`,
  `11→12`, `13→14`, and across the `r = 1.18` air stretch). Material arrays
  (`eps_r`, `sigma`, `pec`) are sampled at collocated voxel indices rather than
  averaged per staggered Yee edge/face, and skipping boundary indices in
  `update_e` places a hard PEC outer box behind the absorbing sponge.

### Building & Running the Rust Crates

From the repository root:

```sh
# 1. Test and rebuild the standalone ~64 KiB WebAssembly solver
cargo test --manifest-path examples/rust/thunderscope_em_wasm/Cargo.toml
cargo build --manifest-path examples/rust/thunderscope_em_wasm/Cargo.toml \
  --target wasm32-unknown-unknown --release

# 2. Run the native wgpu 3D Yee FDTD compute demo (intact vs. 1.2 mm In1.Cu void)
cargo run --release --manifest-path examples/rust/thunderscope_fdtd_wgpu/Cargo.toml -- --steps 1800
cargo run --release --manifest-path examples/rust/thunderscope_fdtd_wgpu/Cargo.toml -- --steps 1800 --split-void-mm 1.2
```

## Academic & Standards References

1. **K. S. Yee**, *"Numerical Solution of Initial Boundary Value Problems Involving Maxwell's Equations in Isotropic Media,"* IEEE Transactions on Antennas and Propagation, vol. 14, no. 3, pp. 302–307, May 1966. — Staggered-grid leapfrog FDTD formulation used in both the 1D Telegrapher FDTD and 3D GPU Maxwell FDTD engines.
2. **E. Hammerstad and Ø. Jensen**, *"Accurate Models for Microstrip Computer-Aided Design,"* IEEE MTT-S International Microwave Symposium Digest, pp. 407–409, May 1980. — Closed-form bare single-ended microstrip $Z_0$ and $\varepsilon_{\text{eff}}$ benchmark used to validate the 2D FVM solver (`52.51 Ω` FVM vs. `52.35 Ω` Hammerstad-Jensen, `0.31%` difference).
3. **A. Taflove and S. C. Hagness**, *Computational Electrodynamics: The Finite-Difference Time-Domain Method*, 3rd ed., Artech House, 2005. — CFL stability bounds, graded-mesh Yee updates, Heaviside-matched lossy absorbing sponges (Ch. 7.2), and matched resistive port launches.
4. **C. R. Paul**, *Analysis of Multiconductor Transmission Lines*, 2nd ed., Wiley-IEEE Press, 2008. — Quasi-TEM inductance extraction from homogeneous vacuum capacitance ($L = 1/(c_0^2 C_0)$), odd/even modal decomposition ($Z_{\text{diff}} = 2 Z_{\text{odd}}$, $Z_{\text{cm}} = Z_{\text{even}}/2$), and non-uniform Telegrapher line modeling.
5. **S. V. Patankar**, *Numerical Heat Transfer and Fluid Flow*, Hemisphere / Taylor & Francis, 1980. — Conservative Finite-Volume discretization and harmonic-mean interface diffusivity/permittivity across abrupt material discontinuities.
6. **M. N. O. Sadiku**, *Numerical Techniques in Electromagnetics with MATLAB*, 3rd ed., CRC Press, 2009. — Finite-difference / finite-volume Laplace formulations for shielded microstrip, stripline, and coupled transmission-line cross-sections.
7. **D. M. Young**, *Iterative Solution of Large Linear Systems*, Academic Press, 1971. — Optimal SOR relaxation parameter $\omega_{\text{opt}}$ and Red-Black SOR convergence theory.
8. **B. C. Wadell**, *Transmission Line Design Handbook*, Artech House, 1991; and **IPC-2141A**, *Design Guide for High-Speed Controlled Impedance Circuit Boards*, IPC, 2004. — Engineering background on coplanar waveguide with ground (CPWG), asymmetric embedded stripline, and solder-mask loading (computed here via 2D FVM rather than closed-form approximations).
9. **E. Bogatin**, *Signal and Power Integrity — Simplified*, 3rd ed., Prentice Hall, 2018. — TDR return-path discontinuity interpretation (split reference-plane inductive spikes) and differential-pair coupling design rules.

## Modeling Assumptions & Scope

> [!WARNING]
> **Reference-only demo:** This solver and its interactive browser companion are
> provided as a **reference starting point** showing how `KiCadFabView` analytic
> geometry and stackup data can feed downstream EM/SI tools. Production
> controlled-impedance sign-off requires accounting for fab-house stackup
> tolerances, trapezoidal copper etch factor, frequency-dependent $D_k(f)$ and
> dielectric loss, conductor surface roughness, and 3D launch/via models.

- **Quasi-TEM lossless electrostatics:** Models rectangular copper cross-sections (no etch-factor trapezoid), frequency-independent static $D_k$ (no Djordjevic-Sarkar dispersion), and zero conductor surface roughness.
- **Solder mask:** KiCad's stackup table records `F.Mask` thickness (`15.2 µm`) without $D_k$; the solver models nominal conformal LPI mask at $D_k = 3.5$ and also prints the bare-copper comparison against Hammerstad-Jensen.
- **1D TDR:** Captures local $Z_0(s)$ and $v_p(s)$ reflections along the trace; full 3D via barrel/radiation effects are out of scope for 1D Telegrapher FDTD.

## Input & Hardware License

```text
examples/assets/projects/thunderscope_rev5_3/Thunderscope_Rev5.3.kicad_pcb
```

Uses the open-source **ThunderScope Rev 5.3** PCB by **EEVengers**
(`https://github.com/EEVengers/ThunderScope`, commit `df2b845927f9`), licensed
under **CERN-OHL-P-2.0** (see `examples/assets/projects/thunderscope_rev5_3/LICENSE`
and `SOURCE.md`).

## Run

From the repository root:

```sh
uv run python examples/thunderscope_impedance_solver/thunderscope_impedance_solver.py
```

## Output

```text
examples/thunderscope_impedance_solver/output/fe_50z_cross_section.svg
examples/thunderscope_impedance_solver/output/fe_50z_cross_section_dark.svg
examples/thunderscope_impedance_solver/output/fe_100z_diff_cross_section.svg
examples/thunderscope_impedance_solver/output/fe_100z_diff_cross_section_dark.svg
examples/thunderscope_impedance_solver/output/pcie_stripline_cross_section.svg
examples/thunderscope_impedance_solver/output/pcie_stripline_cross_section_dark.svg
examples/thunderscope_impedance_solver/output/fe_50z_tdr_profile.svg
examples/thunderscope_impedance_solver/output/fe_50z_tdr_profile_dark.svg
examples/thunderscope_impedance_solver/output/thunderscope_em_report.json
```
