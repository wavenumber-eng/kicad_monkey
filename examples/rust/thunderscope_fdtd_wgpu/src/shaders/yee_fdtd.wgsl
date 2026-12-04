// 3D Graded-Z Maxwell Yee FDTD Compute Shaders (WGSL)
//
// Solves curl(E) = -mu0 * dH/dt and curl(H) = eps0 * eps_r * dE/dt + sigma * E
// on a cropped ThunderScope Rev 5.3 microstrip volume with:
//   - Non-uniform graded dz[k] (fine 18 um cells in the 110.7 um prepreg, stretched in air)
//   - PEC copper voxel mask (F.Cu trace, coplanar GND pours, In1.Cu reference plane + optional split void)
//   - Matched 50 ohm resistive Gaussian-pulse voltage source feed at x = src_i
//   - Matched 50 ohm resistive load termination at x = load_i
//   - Cubic-graded Heaviside-matched absorbing sponge outer boundaries

struct SimUniforms {
    nx: u32,
    ny: u32,
    nz: u32,
    step: u32,
    dx: f32,
    dy: f32,
    dt: f32,
    src_val: f32,
    src_i: u32,
    load_i: u32,
    sig_j0: u32,
    sig_j1: u32,
    gap_k0: u32,
    gap_k1: u32,
    r_port_sigma: f32,
    _pad: f32,
}

@group(0) @binding(0) var<uniform> u: SimUniforms;
@group(0) @binding(1) var<storage, read> dz_arr: array<f32>;
@group(0) @binding(2) var<storage, read> eps_r: array<f32>;
@group(0) @binding(3) var<storage, read> sigma: array<f32>;
@group(0) @binding(4) var<storage, read> pec: array<u32>;

@group(1) @binding(0) var<storage, read_write> ex: array<f32>;
@group(1) @binding(1) var<storage, read_write> ey: array<f32>;
@group(1) @binding(2) var<storage, read_write> ez: array<f32>;
@group(1) @binding(3) var<storage, read_write> hx: array<f32>;
@group(1) @binding(4) var<storage, read_write> hy: array<f32>;
@group(1) @binding(5) var<storage, read_write> hz: array<f32>;

const MU0: f32 = 1.25663706e-6;
const EPS0: f32 = 8.85418781e-12;

fn idx3(i: u32, j: u32, k: u32) -> u32 {
    return (k * u.ny + j) * u.nx + i;
}

@compute @workgroup_size(8, 8, 1)
fn update_h(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let j = gid.y;
    let k = gid.z;
    if (i >= u.nx - 1u || j >= u.ny - 1u || k >= u.nz - 1u) {
        return;
    }

    let id = idx3(i, j, k);
    let dz_h = 0.5 * (dz_arr[k] + dz_arr[k + 1u]);
    let s = sigma[id];
    // Magnetic loss matched to electric sponge (sigma_m / mu0 = sigma / (eps0 * eps_r))
    let loss_h = s / (EPS0 * max(1.0, eps_r[id]));
    let a = (1.0 - 0.5 * u.dt * loss_h) / (1.0 + 0.5 * u.dt * loss_h);
    let b = (u.dt / MU0) / (1.0 + 0.5 * u.dt * loss_h);

    let dez_dy = (ez[idx3(i, j + 1u, k)] - ez[id]) / u.dy;
    let dey_dz = (ey[idx3(i, j, k + 1u)] - ey[id]) / dz_h;
    hx[id] = a * hx[id] - b * (dez_dy - dey_dz);

    let dex_dz = (ex[idx3(i, j, k + 1u)] - ex[id]) / dz_h;
    let dez_dx = (ez[idx3(i + 1u, j, k)] - ez[id]) / u.dx;
    hy[id] = a * hy[id] - b * (dex_dz - dez_dx);

    let dey_dx = (ey[idx3(i + 1u, j, k)] - ey[id]) / u.dx;
    let dex_dy = (ex[idx3(i, j + 1u, k)] - ex[id]) / u.dy;
    hz[id] = a * hz[id] - b * (dey_dx - dex_dy);
}

@compute @workgroup_size(8, 8, 1)
fn update_e(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let j = gid.y;
    let k = gid.z;
    if (i == 0u || j == 0u || k == 0u || i >= u.nx - 1u || j >= u.ny - 1u || k >= u.nz - 1u) {
        return;
    }

    let id = idx3(i, j, k);
    if (pec[id] != 0u) {
        ex[id] = 0.0;
        ey[id] = 0.0;
        ez[id] = 0.0;
        return;
    }

    let dz_e = dz_arr[k];
    let eps = EPS0 * max(1.0, eps_r[id]);
    let sig_bg = sigma[id];

    // Add lumped matched 50 ohm resistive source/load conductivity to Ez only across the vertical port gap
    let in_port_y = (j >= u.sig_j0 && j <= u.sig_j1);
    let in_port_z = (k >= u.gap_k0 && k <= u.gap_k1);
    let is_src = (i == u.src_i) && in_port_y && in_port_z;
    let is_load = (i == u.load_i) && in_port_y && in_port_z;
    var sig_z = sig_bg;
    if (is_src || is_load) {
        sig_z = sig_z + u.r_port_sigma;
    }

    let c1_xy = (1.0 - 0.5 * u.dt * sig_bg / eps) / (1.0 + 0.5 * u.dt * sig_bg / eps);
    let c2_xy = (u.dt / eps) / (1.0 + 0.5 * u.dt * sig_bg / eps);
    let c1_z = (1.0 - 0.5 * u.dt * sig_z / eps) / (1.0 + 0.5 * u.dt * sig_z / eps);
    let c2_z = (u.dt / eps) / (1.0 + 0.5 * u.dt * sig_z / eps);

    let dhz_dy = (hz[id] - hz[idx3(i, j - 1u, k)]) / u.dy;
    let dhy_dz = (hy[id] - hy[idx3(i, j, k - 1u)]) / dz_e;
    ex[id] = c1_xy * ex[id] + c2_xy * (dhz_dy - dhy_dz);

    let dhx_dz = (hx[id] - hx[idx3(i, j, k - 1u)]) / dz_e;
    let dhz_dx = (hz[id] - hz[idx3(i - 1u, j, k)]) / u.dx;
    ey[id] = c1_xy * ey[id] + c2_xy * (dhx_dz - dhz_dx);

    let dhy_dx = (hy[id] - hy[idx3(i - 1u, j, k)]) / u.dx;
    let dhx_dy = (hx[id] - hx[idx3(i, j - 1u, k)]) / u.dy;
    var j_src: f32 = 0.0;
    if (is_src) {
        // Resistive voltage source: J_s = -sigma_port * E_src
        j_src = -u.r_port_sigma * u.src_val;
    }
    ez[id] = c1_z * ez[id] + c2_z * (dhy_dx - dhx_dy - j_src);
}
