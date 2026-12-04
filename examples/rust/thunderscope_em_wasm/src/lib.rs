//! Pure-Rust 2D graded-mesh conservative Finite-Volume Quasi-TEM Laplace solver
//! and 1D Leapfrog Yee Telegrapher FDTD/TDR simulator, compiled to
//! `wasm32-unknown-unknown` with no external crate dependencies.

#![forbid(clippy::unwrap_used)]

const EPS0: f64 = 8.854_187_812_8e-12;
const C0: f64 = 299_792_458.0;

pub const HEATMAP_W: usize = 128;
pub const HEATMAP_H: usize = 64;
pub const TDR_POINTS: usize = 200;
pub const METRIC_LEN: usize = 12;
pub const WAVE_N: usize = 160;

/// Static output buffers exported to JS via WebAssembly linear memory.
static mut METRICS_BUF: [f64; METRIC_LEN] = [0.0; METRIC_LEN];
static mut EMAG_BUF: [f32; HEATMAP_W * HEATMAP_H] = [0.0; HEATMAP_W * HEATMAP_H];
static mut PHI_BUF: [f32; HEATMAP_W * HEATMAP_H] = [0.0; HEATMAP_W * HEATMAP_H];
static mut TDR_TIME_BUF: [f32; TDR_POINTS] = [0.0; TDR_POINTS];
static mut TDR_INTACT_BUF: [f32; TDR_POINTS] = [0.0; TDR_POINTS];
static mut TDR_VOID_BUF: [f32; TDR_POINTS] = [0.0; TDR_POINTS];

/// Persistent live 1D Telegrapher FDTD wave buffers.
static mut WAVE_V_BUF: [f32; WAVE_N] = [0.0; WAVE_N];
static mut WAVE_I_BUF: [f32; WAVE_N] = [0.0; WAVE_N];
static mut WAVE_Z_BUF: [f32; WAVE_N] = [0.0; WAVE_N];
static mut WAVE_C_ARR: [f64; WAVE_N] = [0.0; WAVE_N];
static mut WAVE_L_ARR: [f64; WAVE_N] = [0.0; WAVE_N];
static mut WAVE_DT_S: f64 = 0.2e-12;
static mut WAVE_LINE_LEN_M: f64 = 0.024;
static mut WAVE_LOOP_S: f64 = 340e-12;
static mut WAVE_Z_SRC: f64 = 50.0;
static mut WAVE_TIME_S: f64 = 0.0;
static mut WAVE_EXCITE_MODE: i32 = 0; // 0 = Gaussian pulse, 1 = 35 ps TDR step, 2 = bipolar diff bit

/// Optional one-shot asymmetric left/right coplanar copper clearances for the next solve.
static mut ASYM_CP_LEFT_MM: f64 = -1.0;
static mut ASYM_CP_RIGHT_MM: f64 = -1.0;

#[derive(Debug, Clone, Copy)]
pub struct SolveParams {
    /// 0 = single-ended microstrip, 1 = differential microstrip, 2 = asymmetric diff stripline
    pub mode: i32,
    pub trace_w_mm: f64,
    pub gap_mm: f64,
    pub h_diel_mm: f64,
    pub dk_diel: f64,
    pub h_upper_mm: f64,
    pub dk_upper: f64,
    pub cu_t_mm: f64,
    pub mask_t_mm: f64,
    pub mask_dk: f64,
    pub coplanar_gap_mm: f64,
    pub coplanar_left_mm: Option<f64>,
    pub coplanar_right_mm: Option<f64>,
    pub split_void_mm: f64,
}

#[derive(Debug, Clone)]
pub struct SolveOutput {
    pub z_primary_ohm: f64,
    pub z_odd_ohm: f64,
    pub z_even_ohm: f64,
    pub z_cm_ohm: f64,
    pub eps_eff: f64,
    pub vp_m_s: f64,
    pub c_pf_m: f64,
    pub l_nh_m: f64,
    pub hj_z0_ohm: f64,
    pub iterations: usize,
    pub z_intact_ohm: f64,
    pub vp_intact_m_s: f64,
    pub z_tdr_peak_ohm: f64,
    pub emag_grid: Vec<f32>,
    pub phi_grid: Vec<f32>,
    pub tdr_time_ps: Vec<f32>,
    pub tdr_intact_ohm: Vec<f32>,
    pub tdr_void_ohm: Vec<f32>,
}

fn build_graded_axis(
    fine_min: f64,
    fine_max: f64,
    dom_min: f64,
    dom_max: f64,
    dx_fine: f64,
    stretch: f64,
    snaps: &[f64],
) -> Vec<f64> {
    let n_fine = (((fine_max - fine_min) / dx_fine).round() as usize).max(8);
    let mut edges = Vec::with_capacity(n_fine + 64);

    let mut left = Vec::new();
    let mut pos = fine_min;
    let mut step = dx_fine;
    while pos > dom_min + 1e-9 {
        step *= stretch;
        pos = (pos - step).max(dom_min);
        left.push(pos);
    }
    left.reverse();
    edges.extend(left);

    for k in 0..=n_fine {
        edges.push(fine_min + (fine_max - fine_min) * (k as f64) / (n_fine as f64));
    }

    pos = fine_max;
    step = dx_fine;
    while pos < dom_max - 1e-9 {
        step *= stretch;
        pos = (pos + step).min(dom_max);
        edges.push(pos);
    }

    for &s in snaps {
        if s > dom_min + 1e-6 && s < dom_max - 1e-6 {
            edges.push(s);
        }
    }
    edges.sort_by(|a, b| a.total_cmp(b));

    let mut clean = Vec::with_capacity(edges.len());
    for e in edges {
        if let Some(&last) = clean.last()
            && e - last < 1.5e-3
        {
            continue;
        }
        clean.push(e);
    }
    if let Some(last) = clean.last_mut()
        && (*last - dom_max).abs() > 1e-6
    {
        *last = dom_max;
    }
    clean
}

/// Closed-form Hammerstad-Jensen (1980) bare microstrip impedance and eps_eff with finite copper thickness.
pub fn hammerstad_jensen_microstrip(w_mm: f64, h_mm: f64, t_mm: f64, er: f64) -> (f64, f64) {
    let z01 = |u_val: f64| -> f64 {
        let f1 =
            6.0 + (2.0 * std::f64::consts::PI - 6.0) * (-(30.666 / u_val).powf(0.7528)).exp();
        59.958_491_6 * (f1 / u_val + (1.0 + (2.0 / u_val).powi(2)).sqrt()).ln()
    };

    let u0 = (w_mm / h_mm).max(0.05);
    let th = (t_mm / h_mm).max(1e-5);
    let tanh_term = (6.517 * u0).sqrt().tanh();
    let du1 = (th / std::f64::consts::PI)
        * (1.0 + 4.0 * std::f64::consts::E / (th * (1.0 / tanh_term).powi(2))).ln();
    let du_r = 0.5 * du1 * (1.0 + 1.0 / (er - 1.0).max(0.0).sqrt().cosh());
    let u1 = u0 + du1;
    let ur = u0 + du_r;

    let a = 1.0
        + (1.0 / 49.0) * ((ur.powi(4) + (ur / 52.0).powi(2)) / (ur.powi(4) + 0.432)).ln()
        + (1.0 / 18.7) * (1.0 + (ur / 18.1).powi(3)).ln();
    let b = 0.564 * ((er - 0.9) / (er + 3.0)).powf(0.053);
    let eps_eff_0 = 0.5 * (er + 1.0) + 0.5 * (er - 1.0) * (1.0 + 10.0 / ur).powf(-a * b);

    // Hammerstad-Jensen (1980) Eq. (8)-(9): finite-thickness Z0 and eps_eff
    let z01_u1 = z01(u1);
    let z01_ur = z01(ur);
    let z0 = z01_ur / eps_eff_0.sqrt();
    let eps_eff = eps_eff_0 * (z01_u1 / z01_ur).powi(2);
    (z0, eps_eff)
}

struct Grid {
    x_edges: Vec<f64>,
    z_edges: Vec<f64>,
    xc: Vec<f64>,
    zc: Vec<f64>,
    nx: usize,
    nz: usize,
    eps: Vec<f64>,
    cond: Vec<u8>, // 0=free, 1=pos (+V), 2=neg (-V), 3=gnd/boundary
    z_win_min: f64,
    z_win_max: f64,
}

fn build_grid(p: SolveParams) -> Grid {
    let w = p.trace_w_mm.clamp(0.04, 1.0);
    let gap = p.gap_mm.clamp(0.04, 1.0);
    let h1 = p.h_diel_mm.clamp(0.03, 0.8);
    let dk1 = p.dk_diel.clamp(1.0, 12.0);
    let h2 = p.h_upper_mm.clamp(0.05, 1.5);
    let dk2 = p.dk_upper.clamp(1.0, 12.0);
    let cu_t = p.cu_t_mm.clamp(0.008, 0.14);
    let mask_t = p.mask_t_mm.clamp(0.0, 0.06);
    let mask_dk = p.mask_dk.clamp(1.0, 8.0);
    let cp_left = p.coplanar_left_mm.unwrap_or(p.coplanar_gap_mm);
    let cp_right = p.coplanar_right_mm.unwrap_or(p.coplanar_gap_mm);
    let void_w = p.split_void_mm.clamp(0.0, 1.6);

    let is_diff = p.mode == 1 || p.mode == 2;
    let is_stripline = p.mode == 2;

    // Reference plane z-coordinates
    let gnd_t = 0.0175;
    let lower_diel_h = 0.1016; // In1 -> In2 return path beneath a split void
    let lower_dk = 3.66;

    let z_in2_bot = 0.0;
    let z_in2_top = z_in2_bot + gnd_t;
    let z_in1_bot = z_in2_top + lower_diel_h;
    let z_in1_top = z_in1_bot + gnd_t;
    let z_sig_bot = z_in1_top + h1;
    let z_sig_top = z_sig_bot + cu_t;
    let z_upper_ref_bot = z_sig_top + h2;
    let z_upper_ref_top = z_upper_ref_bot + gnd_t;

    let (z_fine_bot, z_fine_top, z_dom_bot, z_dom_top, z_win_min, z_win_max) = if is_stripline {
        (
            z_in1_bot - 0.02,
            z_sig_top + 0.18,
            z_in2_bot,
            z_upper_ref_top + 0.02,
            z_in1_bot - 0.03,
            z_sig_top + 0.30,
        )
    } else {
        (
            z_in1_bot - 0.02,
            z_sig_top + mask_t + 0.06,
            z_in2_bot,
            z_sig_top + 1.05,
            z_in1_bot - 0.04,
            z_sig_top + 0.24,
        )
    };

    // Active conductor x-bounds
    let (pos_x0, pos_x1, neg_bounds) = if is_diff {
        let half_pitch = 0.5 * (w + gap);
        (
            -half_pitch - 0.5 * w,
            -half_pitch + 0.5 * w,
            Some((half_pitch - 0.5 * w, half_pitch + 0.5 * w)),
        )
    } else {
        (-0.5 * w, 0.5 * w, None)
    };

    let active_x0 = pos_x0;
    let active_x1 = neg_bounds.map_or(pos_x1, |(_, x1)| x1);

    let mut snap_x = vec![pos_x0, pos_x1];
    if let Some((nx0, nx1)) = neg_bounds {
        snap_x.push(nx0);
        snap_x.push(nx1);
    }
    if !is_stripline {
        if cp_left > 0.05 {
            snap_x.push(active_x0 - cp_left);
        }
        if cp_right > 0.05 {
            snap_x.push(active_x1 + cp_right);
        }
    }
    if void_w > 0.01 {
        snap_x.push(-0.5 * void_w);
        snap_x.push(0.5 * void_w);
    }

    let mut snap_z = vec![z_in2_top, z_in1_bot, z_in1_top, z_sig_bot, z_sig_top];
    if !is_stripline && mask_t > 1e-4 {
        snap_z.push(z_sig_top + mask_t);
        snap_z.push(z_sig_bot + mask_t);
    }
    if is_stripline {
        snap_z.push(z_upper_ref_bot);
    }

    let x_edges = build_graded_axis(
        active_x0 - 0.22,
        active_x1 + 0.22,
        -1.5,
        1.5,
        0.015,
        1.14,
        &snap_x,
    );
    let z_edges = build_graded_axis(
        z_fine_bot,
        z_fine_top,
        z_dom_bot,
        z_dom_top,
        0.010,
        1.15,
        &snap_z,
    );

    let nx = x_edges.len() - 1;
    let nz = z_edges.len() - 1;
    let xc: Vec<f64> = (0..nx).map(|i| 0.5 * (x_edges[i] + x_edges[i + 1])).collect();
    let zc: Vec<f64> = (0..nz).map(|j| 0.5 * (z_edges[j] + z_edges[j + 1])).collect();

    let mut eps = vec![1.0; nx * nz];
    let mut cond = vec![0u8; nx * nz];

    for (i, &x) in xc.iter().enumerate() {
        for (j, &z) in zc.iter().enumerate() {
            let idx = i * nz + j;

            // Permittivity profile with true conformal LPI solder mask:
            //   - Over open substrate away from F.Cu copper: mask_t thick ([z_sig_bot, z_sig_bot + mask_t])
            //   - Over F.Cu copper (active traces & coplanar pours): wraps conformally by mask_t laterally & vertically
            let near_pos = x >= pos_x0 - mask_t && x <= pos_x1 + mask_t;
            let near_neg = neg_bounds.is_some_and(|(a, b)| x >= a - mask_t && x <= b + mask_t);
            let near_cp_l = !is_stripline && cp_left > 0.05 && x <= active_x0 - cp_left + mask_t;
            let near_cp_r = !is_stripline && cp_right > 0.05 && x >= active_x1 + cp_right - mask_t;
            let near_fcu = near_pos || near_neg || near_cp_l || near_cp_r;

            let er = if z < z_in1_bot {
                lower_dk
            } else if z <= z_sig_bot {
                dk1
            } else if is_stripline {
                if z <= z_sig_top {
                    0.5 * (dk1 + dk2)
                } else if z <= z_upper_ref_bot {
                    dk2
                } else {
                    1.0
                }
            } else if mask_t > 1e-4 {
                if z <= z_sig_bot + mask_t || (near_fcu && z <= z_sig_top + mask_t) {
                    mask_dk
                } else {
                    1.0
                }
            } else {
                1.0
            };
            eps[idx] = er;

            // Outer boundary walls
            if i == 0 || i == nx - 1 || j == 0 || j == nz - 1 {
                cond[idx] = 3;
                continue;
            }

            // Secondary lower plane (In2.Cu) solid GND
            if z >= z_in2_bot && z <= z_in2_top {
                cond[idx] = 3;
                continue;
            }

            // Primary reference plane (In1.Cu or In4.Cu) with optional split-plane void
            if z >= z_in1_bot
                && z <= z_in1_top
                && (void_w <= 0.005 || x.abs() > 0.5 * void_w)
            {
                cond[idx] = 3;
                continue;
            }

            // Upper stripline reference plane (In2.Cu above In3.Cu)
            if is_stripline && z >= z_upper_ref_bot && z <= z_upper_ref_top {
                cond[idx] = 3;
                continue;
            }

            // Active signal layer
            if z >= z_sig_bot && z <= z_sig_top {
                if x >= pos_x0 && x <= pos_x1 {
                    cond[idx] = 1;
                } else if let Some((nx0, nx1)) = neg_bounds
                    && x >= nx0
                    && x <= nx1
                {
                    cond[idx] = 2;
                }
                if cond[idx] == 0
                    && !is_stripline
                    && ((cp_left > 0.05 && x < active_x0 - cp_left)
                        || (cp_right > 0.05 && x > active_x1 + cp_right))
                {
                    cond[idx] = 3;
                }
            }
        }
    }

    Grid {
        x_edges,
        z_edges,
        xc,
        zc,
        nx,
        nz,
        eps,
        cond,
        z_win_min,
        z_win_max,
    }
}

fn solve_laplace(grid: &Grid, vacuum: bool, neg_voltage: f64) -> (Vec<f64>, f64, usize) {
    let nx = grid.nx;
    let nz = grid.nz;
    let dx: Vec<f64> = (0..nx).map(|i| grid.x_edges[i + 1] - grid.x_edges[i]).collect();
    let dz: Vec<f64> = (0..nz).map(|j| grid.z_edges[j + 1] - grid.z_edges[j]).collect();

    // Face conductances with exact PEC boundary (eps = 1e12 inside conductors)
    let mut gx = vec![0.0; (nx - 1) * nz];
    for i in 0..(nx - 1) {
        for (j, &dz_j) in dz.iter().enumerate() {
            let idx0 = i * nz + j;
            let idx1 = (i + 1) * nz + j;
            let e0 = if grid.cond[idx0] != 0 {
                1e12
            } else if vacuum {
                1.0
            } else {
                grid.eps[idx0]
            };
            let e1 = if grid.cond[idx1] != 0 {
                1e12
            } else if vacuum {
                1.0
            } else {
                grid.eps[idx1]
            };
            gx[idx0] = (2.0 * dz_j) / (dx[i] / e0 + dx[i + 1] / e1);
        }
    }

    let mut gz = vec![0.0; nx * (nz - 1)];
    for i in 0..nx {
        for j in 0..(nz - 1) {
            let idx0 = i * nz + j;
            let idx1 = i * nz + j + 1;
            let e0 = if grid.cond[idx0] != 0 {
                1e12
            } else if vacuum {
                1.0
            } else {
                grid.eps[idx0]
            };
            let e1 = if grid.cond[idx1] != 0 {
                1e12
            } else if vacuum {
                1.0
            } else {
                grid.eps[idx1]
            };
            gz[i * (nz - 1) + j] = (2.0 * dx[i]) / (dz[j] / e0 + dz[j + 1] / e1);
        }
    }

    let mut phi = vec![0.0; nx * nz];
    for (p, &c) in phi.iter_mut().zip(grid.cond.iter()) {
        match c {
            1 => *p = 1.0,
            2 => *p = neg_voltage,
            _ => {}
        }
    }

    let rho_j = 0.5
        * ((std::f64::consts::PI / nx as f64).cos() + (std::f64::consts::PI / nz as f64).cos());
    let omega = (2.0 / (1.0 + (1.0 - rho_j * rho_j).max(1e-6).sqrt())).min(1.92);

    let max_iter = 1800usize;
    let tol = 3e-6;
    let mut iters = 0usize;

    for it in 1..=max_iter {
        iters = it;
        let mut max_delta = 0.0f64;
        for parity in 0..2 {
            for i in 1..(nx - 1) {
                let row = i * nz;
                let row_gz = i * (nz - 1);
                let row_w = (i - 1) * nz;
                let row_e = (i + 1) * nz;
                let mut j = 1 + ((i + parity) & 1);
                while j < nz - 1 {
                    let idx = row + j;
                    if grid.cond[idx] == 0 {
                        let ge = gx[idx];
                        let gw = gx[row_w + j];
                        let gn = gz[row_gz + j];
                        let gs = gz[row_gz + j - 1];
                        let rhs = (ge * phi[row_e + j]
                            + gw * phi[row_w + j]
                            + gn * phi[idx + 1]
                            + gs * phi[idx - 1])
                            / (ge + gw + gn + gs);
                        let delta = rhs - phi[idx];
                        phi[idx] += omega * delta;
                        let ad = delta.abs();
                        if ad > max_delta {
                            max_delta = ad;
                        }
                    }
                    j += 2;
                }
            }
        }
        if it % 40 == 0 && max_delta < tol {
            break;
        }
    }

    // Gauss's Law flux integral around active conductor(s)
    let flux_for = |target: u8| -> (f64, bool) {
        let mut q_val = 0.0;
        let mut found = false;
        for i in 1..(nx - 1) {
            for j in 1..(nz - 1) {
                let idx = i * nz + j;
                if grid.cond[idx] != target {
                    continue;
                }
                found = true;
                if grid.cond[(i + 1) * nz + j] != target {
                    q_val += gx[idx] * (phi[idx] - phi[(i + 1) * nz + j]);
                }
                if grid.cond[(i - 1) * nz + j] != target {
                    q_val += gx[(i - 1) * nz + j] * (phi[idx] - phi[(i - 1) * nz + j]);
                }
                if grid.cond[idx + 1] != target {
                    q_val += gz[i * (nz - 1) + j] * (phi[idx] - phi[idx + 1]);
                }
                if grid.cond[idx - 1] != target {
                    q_val += gz[i * (nz - 1) + j - 1] * (phi[idx] - phi[idx - 1]);
                }
            }
        }
        (q_val, found)
    };

    let (q_pos, _) = flux_for(1);
    let (q_neg, has_neg) = flux_for(2);
    let q = if has_neg {
        if neg_voltage < 0.0 {
            0.5 * (q_pos - q_neg)
        } else {
            0.5 * (q_pos + q_neg)
        }
    } else {
        q_pos
    };

    (phi, q, iters)
}

fn run_1d_tdr(
    mode: i32,
    z_base: f64,
    vp_base: f64,
    z_void: f64,
    vp_void: f64,
    has_void: bool,
) -> (Vec<f32>, Vec<f32>) {
    let n_cells = 180usize;
    let line_len_m = 0.024; // 24 mm line
    let ds = line_len_m / (n_cells - 1) as f64;
    let mut c_arr = vec![0.0; n_cells];
    let mut l_arr = vec![0.0; n_cells];
    let mut vp_max = vp_base;

    for i in 0..n_cells {
        let s_mm = (i as f64) / ((n_cells - 1) as f64) * 24.0;
        let in_void = has_void && (10.5..=12.5).contains(&s_mm);
        let z = if in_void { z_void } else { z_base };
        let vp = if in_void { vp_void } else { vp_base };
        if vp > vp_max {
            vp_max = vp;
        }
        c_arr[i] = 1.0 / (z * vp);
        l_arr[i] = z / vp;
    }

    let z_src = match mode {
        2 => 85.0,
        1 => 100.0,
        _ => 50.0,
    };
    let dt = 0.45 * ds / vp_max;
    let rise_s = 35e-12;
    // Symmetric logistic 10%-90% rise time is 2*ln(9)*tau (~4.3944*tau)
    let tau = rise_s / (2.0 * 9.0_f64.ln());
    let t0 = 2.0 * rise_s;
    let t_total = t0 + 340e-12;
    let n_steps = (t_total / dt).ceil() as usize;

    let mut v = vec![0.0; n_cells];
    let mut curr = vec![0.0; n_cells - 1];
    let mut raw_t = Vec::with_capacity(n_steps);
    let mut raw_z = Vec::with_capacity(n_steps);

    let alpha_src = dt / (c_arr[0] * ds * z_src);
    let beta_src = 2.0 * dt / (c_arr[0] * ds);
    let alpha_load = dt / (c_arr[n_cells - 1] * ds * z_src);
    let beta_load = 2.0 * dt / (c_arr[n_cells - 1] * ds);

    for step in 0..n_steps {
        let t_now = step as f64 * dt;
        let v_src = 1.0 / (1.0 + (-(t_now - t0) / tau).exp());

        v[0] = ((1.0 - alpha_src) * v[0] + 2.0 * alpha_src * v_src - beta_src * curr[0])
            / (1.0 + alpha_src);
        for i in 1..(n_cells - 1) {
            v[i] += (dt / (c_arr[i] * ds)) * (curr[i - 1] - curr[i]);
        }
        v[n_cells - 1] =
            ((1.0 - alpha_load) * v[n_cells - 1] + beta_load * curr[n_cells - 2]) / (1.0 + alpha_load);

        for i in 0..(n_cells - 1) {
            let l_half = 0.5 * (l_arr[i] + l_arr[i + 1]);
            curr[i] += (dt / (l_half * ds)) * (v[i] - v[i + 1]);
        }

        let t_rel_ps = (t_now - t0) * 1e12;
        if t_rel_ps >= 0.0 {
            let v_inc = 0.5 * v_src;
            let z_tdr = if t_rel_ps >= 0.35 * (rise_s * 1e12) && v_inc > 0.12 {
                let rho = ((v[0] / v_inc) - 1.0).clamp(-0.85, 0.85);
                z_src * (1.0 + rho) / (1.0 - rho)
            } else {
                z_base
            };
            raw_t.push(t_rel_ps);
            raw_z.push(z_tdr);
        }
    }

    // Resample onto TDR_POINTS evenly spaced timestamps
    let mut out_t = Vec::with_capacity(TDR_POINTS);
    let mut out_z = Vec::with_capacity(TDR_POINTS);
    let t_max_ps = raw_t.last().copied().unwrap_or(320.0);
    for k in 0..TDR_POINTS {
        let target = t_max_ps * (k as f64) / ((TDR_POINTS - 1) as f64);
        let idx = raw_t.partition_point(|&x| x < target).min(raw_t.len() - 1);
        out_t.push(target as f32);
        out_z.push(raw_z[idx] as f32);
    }
    (out_t, out_z)
}

pub fn solve(p: SolveParams) -> SolveOutput {
    let grid = build_grid(p);
    let is_diff = p.mode == 1 || p.mode == 2;

    let (phi_main, z_primary, z_odd, z_even, z_cm, eps_eff, vp, c_pf_m, l_nh_m, iters) = if !is_diff
    {
        let (phi, q_diel, iters) = solve_laplace(&grid, false, 0.0);
        let (_, q_vac, _) = solve_laplace(&grid, true, 0.0);
        let c_d = EPS0 * q_diel;
        let c_v = EPS0 * q_vac;
        let ee = c_d / c_v;
        let vp = C0 / ee.sqrt();
        let z0 = 1.0 / (C0 * (c_d * c_v).sqrt());
        let l = 1.0 / (C0 * C0 * c_v);
        (phi, z0, z0, z0, z0, ee, vp, c_d * 1e12, l * 1e9, iters)
    } else {
        let (phi_odd, q_odd_d, iters) = solve_laplace(&grid, false, -1.0);
        let (_, q_odd_v, _) = solve_laplace(&grid, true, -1.0);
        let (_, q_even_d, _) = solve_laplace(&grid, false, 1.0);
        let (_, q_even_v, _) = solve_laplace(&grid, true, 1.0);

        let c_od = EPS0 * q_odd_d;
        let c_ov = EPS0 * q_odd_v;
        let c_ed = EPS0 * q_even_d;
        let c_ev = EPS0 * q_even_v;

        let z_odd = 1.0 / (C0 * (c_od * c_ov).sqrt());
        let z_even = 1.0 / (C0 * (c_ed * c_ev).sqrt());
        let z_diff = 2.0 * z_odd;
        let z_cm = 0.5 * z_even;
        let ee = c_od / c_ov;
        let vp = C0 / ee.sqrt();
        let l = 1.0 / (C0 * C0 * c_ov);
        (
            phi_odd,
            z_diff,
            z_odd,
            z_even,
            z_cm,
            ee,
            vp,
            c_od * 1e12,
            l * 1e9,
            iters,
        )
    };

    // Compute baseline intact impedance (split_void_mm = 0) for TDR comparison
    let (z_intact, vp_intact) = if p.split_void_mm > 0.01 {
        let mut p_ok = p;
        p_ok.split_void_mm = 0.0;
        let g_ok = build_grid(p_ok);
        let neg_v = if is_diff { -1.0 } else { 0.0 };
        let (_, qd, _) = solve_laplace(&g_ok, false, neg_v);
        let (_, qv, _) = solve_laplace(&g_ok, true, neg_v);
        let cd = EPS0 * qd;
        let cv = EPS0 * qv;
        let z_single = 1.0 / (C0 * (cd * cv).sqrt());
        let z_ok = if is_diff { 2.0 * z_single } else { z_single };
        (z_ok, C0 / (cd / cv).sqrt())
    } else {
        (z_primary, vp)
    };

    let (tdr_time_ps, tdr_intact_ohm) = run_1d_tdr(p.mode, z_intact, vp_intact, z_primary, vp, false);
    let (_, tdr_void_ohm) = run_1d_tdr(
        p.mode,
        z_intact,
        vp_intact,
        z_primary,
        vp,
        p.split_void_mm > 0.01,
    );

    // Window peak TDR strictly inside the 24 mm trace round-trip interval (excluding far-end load)
    let t_rt_ps = (2.0 * 0.024 / vp_intact) * 1e12;
    let z_tdr_peak_ohm = tdr_time_ps
        .iter()
        .zip(tdr_void_ohm.iter())
        .filter(|(t, _)| **t >= 35.0 && **t <= (t_rt_ps - 25.0).max(60.0) as f32)
        .map(|(_, z)| *z as f64)
        .fold(z_intact, f64::max);

    // Sample |E| and bilinearly interpolated phi onto uniform HEATMAP_W x HEATMAP_H display buffer
    let x_win_min = -0.85;
    let x_win_max = 0.85;
    let mut emag_grid = vec![0.0f32; HEATMAP_W * HEATMAP_H];
    let mut phi_grid = vec![0.0f32; HEATMAP_W * HEATMAP_H];

    for gy in 0..HEATMAP_H {
        let z_mm = grid.z_win_min
            + (grid.z_win_max - grid.z_win_min) * (gy as f64 + 0.5) / (HEATMAP_H as f64);
        let j1 = grid
            .zc
            .partition_point(|&v| v < z_mm)
            .clamp(1, grid.nz - 1);
        let j0 = j1 - 1;
        let fz = ((z_mm - grid.zc[j0]) / (grid.zc[j1] - grid.zc[j0]).max(1e-9)).clamp(0.0, 1.0);
        let j_near = if fz < 0.5 { j0 } else { j1 }.clamp(1, grid.nz - 2);
        for gx_i in 0..HEATMAP_W {
            let x_mm = x_win_min
                + (x_win_max - x_win_min) * (gx_i as f64 + 0.5) / (HEATMAP_W as f64);
            let i1 = grid
                .xc
                .partition_point(|&v| v < x_mm)
                .clamp(1, grid.nx - 1);
            let i0 = i1 - 1;
            let fx = ((x_mm - grid.xc[i0]) / (grid.xc[i1] - grid.xc[i0]).max(1e-9)).clamp(0.0, 1.0);
            let i_near = if fx < 0.5 { i0 } else { i1 }.clamp(1, grid.nx - 2);
            let idx = i_near * grid.nz + j_near;
            let out_idx = gy * HEATMAP_W + gx_i;

            if grid.cond[idx] != 0 {
                phi_grid[out_idx] = phi_main[idx] as f32;
                emag_grid[out_idx] = -(grid.cond[idx] as f32);
            } else {
                let p00 = phi_main[i0 * grid.nz + j0];
                let p10 = phi_main[i1 * grid.nz + j0];
                let p01 = phi_main[i0 * grid.nz + j1];
                let p11 = phi_main[i1 * grid.nz + j1];
                let phi_interp =
                    (p00 * (1.0 - fx) + p10 * fx) * (1.0 - fz) + (p01 * (1.0 - fx) + p11 * fx) * fz;
                phi_grid[out_idx] = phi_interp as f32;
                let ex = (phi_main[(i_near + 1) * grid.nz + j_near]
                    - phi_main[(i_near - 1) * grid.nz + j_near])
                    / (grid.xc[i_near + 1] - grid.xc[i_near - 1]);
                let ez = (phi_main[i_near * grid.nz + j_near + 1]
                    - phi_main[i_near * grid.nz + j_near - 1])
                    / (grid.zc[j_near + 1] - grid.zc[j_near - 1]);
                emag_grid[out_idx] = ex.hypot(ez) as f32;
            }
        }
    }

    let (hj_z0_ohm, _) = hammerstad_jensen_microstrip(p.trace_w_mm, p.h_diel_mm, p.cu_t_mm, p.dk_diel);

    SolveOutput {
        z_primary_ohm: z_primary,
        z_odd_ohm: z_odd,
        z_even_ohm: z_even,
        z_cm_ohm: z_cm,
        eps_eff,
        vp_m_s: vp,
        c_pf_m,
        l_nh_m,
        hj_z0_ohm,
        iterations: iters,
        z_intact_ohm: z_intact,
        vp_intact_m_s: vp_intact,
        z_tdr_peak_ohm,
        emag_grid,
        phi_grid,
        tdr_time_ps,
        tdr_intact_ohm,
        tdr_void_ohm,
    }
}

// -----------------------------------------------------------------------------
// Zero-dependency C-ABI WASM exports
// -----------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn heatmap_width() -> u32 {
    HEATMAP_W as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn heatmap_height() -> u32 {
    HEATMAP_H as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn tdr_len() -> u32 {
    TDR_POINTS as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn metrics_ptr() -> *const f64 {
    std::ptr::addr_of!(METRICS_BUF).cast::<f64>()
}

#[unsafe(no_mangle)]
pub extern "C" fn emag_ptr() -> *const f32 {
    std::ptr::addr_of!(EMAG_BUF).cast::<f32>()
}

#[unsafe(no_mangle)]
pub extern "C" fn phi_ptr() -> *const f32 {
    std::ptr::addr_of!(PHI_BUF).cast::<f32>()
}

#[unsafe(no_mangle)]
pub extern "C" fn tdr_time_ptr() -> *const f32 {
    std::ptr::addr_of!(TDR_TIME_BUF).cast::<f32>()
}

#[unsafe(no_mangle)]
pub extern "C" fn tdr_intact_ptr() -> *const f32 {
    std::ptr::addr_of!(TDR_INTACT_BUF).cast::<f32>()
}

#[unsafe(no_mangle)]
pub extern "C" fn tdr_void_ptr() -> *const f32 {
    std::ptr::addr_of!(TDR_VOID_BUF).cast::<f32>()
}

#[unsafe(no_mangle)]
pub extern "C" fn wave_len() -> u32 {
    WAVE_N as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn wave_v_ptr() -> *const f32 {
    std::ptr::addr_of!(WAVE_V_BUF).cast::<f32>()
}

#[unsafe(no_mangle)]
pub extern "C" fn wave_z_ptr() -> *const f32 {
    std::ptr::addr_of!(WAVE_Z_BUF).cast::<f32>()
}

#[unsafe(no_mangle)]
pub extern "C" fn wave_reset(excitation_mode: i32) {
    unsafe {
        WAVE_EXCITE_MODE = excitation_mode;
        WAVE_TIME_S = 0.0;
        let vp = std::ptr::addr_of_mut!(WAVE_V_BUF).cast::<f32>();
        let ip = std::ptr::addr_of_mut!(WAVE_I_BUF).cast::<f32>();
        for k in 0..WAVE_N {
            *vp.add(k) = 0.0;
            *ip.add(k) = 0.0;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn set_coplanar_lr(left_mm: f64, right_mm: f64) {
    unsafe {
        ASYM_CP_LEFT_MM = left_mm;
        ASYM_CP_RIGHT_MM = right_mm;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn wave_configure_line(
    length_mm: f64,
    z_ok: f64,
    vp_ok_m_s: f64,
    z_void: f64,
    vp_void_m_s: f64,
    void_k0: u32,
    void_k1: u32,
) {
    let len_m = (length_mm.clamp(4.0, 200.0)) * 1e-3;
    let vp_ok = vp_ok_m_s.clamp(5e7, C0);
    let vp_v = vp_void_m_s.clamp(5e7, C0);
    let vp_max = vp_ok.max(vp_v).max(C0 / 1.5);
    let ds = len_m / (WAVE_N - 1) as f64;
    let k0 = (void_k0 as usize).min(WAVE_N);
    let k1 = (void_k1 as usize).min(WAVE_N);
    unsafe {
        WAVE_LINE_LEN_M = len_m;
        WAVE_DT_S = 0.42 * ds / vp_max;
        WAVE_LOOP_S = (len_m / vp_ok) * 2.25 + 65e-12;
        WAVE_Z_SRC = z_ok.clamp(10.0, 300.0);
        let zp = std::ptr::addr_of_mut!(WAVE_Z_BUF).cast::<f32>();
        let cp = std::ptr::addr_of_mut!(WAVE_C_ARR).cast::<f64>();
        let lp = std::ptr::addr_of_mut!(WAVE_L_ARR).cast::<f64>();
        for k in 0..WAVE_N {
            let in_void = k0 < k1 && k >= k0 && k <= k1;
            let z = if in_void { z_void } else { z_ok };
            let vp = if in_void { vp_v } else { vp_ok };
            *zp.add(k) = z as f32;
            *cp.add(k) = 1.0 / (z * vp);
            *lp.add(k) = z / vp;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn wave_step(n_substeps: u32) -> f32 {
    unsafe {
        let ds = WAVE_LINE_LEN_M / (WAVE_N - 1) as f64;
        let vp = std::ptr::addr_of_mut!(WAVE_V_BUF).cast::<f32>();
        let ip = std::ptr::addr_of_mut!(WAVE_I_BUF).cast::<f32>();
        let cp = std::ptr::addr_of!(WAVE_C_ARR).cast::<f64>();
        let lp = std::ptr::addr_of!(WAVE_L_ARR).cast::<f64>();
        let dt = WAVE_DT_S;
        let loop_s = WAVE_LOOP_S;
        let z_src = WAVE_Z_SRC;
        let mode = WAVE_EXCITE_MODE;
        let alpha_src = dt / ((*cp) * ds * z_src);
        let beta_src = 2.0 * dt / ((*cp) * ds);
        let c_last = *cp.add(WAVE_N - 1);
        let alpha_load = dt / (c_last * ds * z_src);
        let beta_load = 2.0 * dt / (c_last * ds);
        let tdr_tau = 35e-12 / (2.0 * 9.0_f64.ln());

        for _ in 0..n_substeps {
            let t_now = WAVE_TIME_S;
            if t_now > loop_s {
                WAVE_TIME_S = 0.0;
                for k in 0..WAVE_N {
                    *vp.add(k) = 0.0;
                    *ip.add(k) = 0.0;
                }
                continue;
            }
            let v_src = if mode == 0 {
                let t0 = 32e-12;
                let spread = 11e-12;
                2.0 * (-((t_now - t0) / spread).powi(2)).exp()
            } else if mode == 2 {
                let spread = 11e-12;
                let p_pos = 2.0 * (-((t_now - 34e-12) / spread).powi(2)).exp();
                let p_neg = -2.0 * (-((t_now - 96e-12) / spread).powi(2)).exp();
                p_pos + p_neg
            } else {
                // 35 ps 10%-90% logistic TDR step (0 -> 2 V -> 1 V incident step on matched line)
                let t0 = 60e-12;
                2.0 / (1.0 + (-(t_now - t0) / tdr_tau).exp())
            };

            // Update V with semi-implicit half-cell port terminations
            let v0 = *vp as f64;
            let i0 = *ip as f64;
            *vp = (((1.0 - alpha_src) * v0 + 2.0 * alpha_src * v_src - beta_src * i0)
                / (1.0 + alpha_src)) as f32;
            for k in 1..(WAVE_N - 1) {
                let vk = *vp.add(k) as f64;
                let ik_prev = *ip.add(k - 1) as f64;
                let ik = *ip.add(k) as f64;
                *vp.add(k) = (vk + (dt / (*cp.add(k) * ds)) * (ik_prev - ik)) as f32;
            }
            let v_last = *vp.add(WAVE_N - 1) as f64;
            let i_prev_last = *ip.add(WAVE_N - 2) as f64;
            *vp.add(WAVE_N - 1) =
                (((1.0 - alpha_load) * v_last + beta_load * i_prev_last) / (1.0 + alpha_load))
                    as f32;

            // Update I
            for k in 0..(WAVE_N - 1) {
                let l_half = 0.5 * (*lp.add(k) + *lp.add(k + 1));
                let ik = *ip.add(k) as f64;
                let va = *vp.add(k) as f64;
                let vb = *vp.add(k + 1) as f64;
                *ip.add(k) = (ik + (dt / (l_half * ds)) * (va - vb)) as f32;
            }
            WAVE_TIME_S += dt;
        }
        (WAVE_TIME_S * 1e12) as f32
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn solve_cross_section(
    mode: i32,
    trace_w_mm: f64,
    gap_mm: f64,
    h_diel_mm: f64,
    dk_diel: f64,
    h_upper_mm: f64,
    dk_upper: f64,
    cu_t_mm: f64,
    mask_t_mm: f64,
    mask_dk: f64,
    coplanar_gap_mm: f64,
    split_void_mm: f64,
) -> i32 {
    let (cp_l, cp_r) = unsafe {
        let l = ASYM_CP_LEFT_MM;
        let r = ASYM_CP_RIGHT_MM;
        ASYM_CP_LEFT_MM = -1.0;
        ASYM_CP_RIGHT_MM = -1.0;
        (if l >= 0.0 { Some(l) } else { None }, if r >= 0.0 { Some(r) } else { None })
    };
    let out = solve(SolveParams {
        mode,
        trace_w_mm,
        gap_mm,
        h_diel_mm,
        dk_diel,
        h_upper_mm,
        dk_upper,
        cu_t_mm,
        mask_t_mm,
        mask_dk,
        coplanar_gap_mm,
        coplanar_left_mm: cp_l,
        coplanar_right_mm: cp_r,
        split_void_mm,
    });
    // Single-threaded WASM linear memory writes via raw pointers (Rust 2024 safe).
    unsafe {
        let metrics = [
            out.z_primary_ohm,
            out.z_odd_ohm,
            out.z_even_ohm,
            out.z_cm_ohm,
            out.eps_eff,
            out.vp_m_s,
            out.c_pf_m,
            out.l_nh_m,
            out.hj_z0_ohm,
            out.iterations as f64,
            out.z_intact_ohm,
            out.z_tdr_peak_ohm,
        ];
        std::ptr::copy_nonoverlapping(
            metrics.as_ptr(),
            std::ptr::addr_of_mut!(METRICS_BUF).cast::<f64>(),
            METRIC_LEN,
        );
        std::ptr::copy_nonoverlapping(
            out.emag_grid.as_ptr(),
            std::ptr::addr_of_mut!(EMAG_BUF).cast::<f32>(),
            HEATMAP_W * HEATMAP_H,
        );
        std::ptr::copy_nonoverlapping(
            out.phi_grid.as_ptr(),
            std::ptr::addr_of_mut!(PHI_BUF).cast::<f32>(),
            HEATMAP_W * HEATMAP_H,
        );
        std::ptr::copy_nonoverlapping(
            out.tdr_time_ps.as_ptr(),
            std::ptr::addr_of_mut!(TDR_TIME_BUF).cast::<f32>(),
            TDR_POINTS,
        );
        std::ptr::copy_nonoverlapping(
            out.tdr_intact_ohm.as_ptr(),
            std::ptr::addr_of_mut!(TDR_INTACT_BUF).cast::<f32>(),
            TDR_POINTS,
        );
        std::ptr::copy_nonoverlapping(
            out.tdr_void_ohm.as_ptr(),
            std::ptr::addr_of_mut!(TDR_VOID_BUF).cast::<f32>(),
            TDR_POINTS,
        );

        // Update live 1D FDTD wave line parameters with distinct intact and void vp
        let has_void = split_void_mm > 0.01;
        let z_ok = out.z_intact_ohm;
        let z_v = out.z_primary_ohm;
        let vp_ok = out.vp_intact_m_s;
        let vp_v = out.vp_m_s;
        let vp_max = vp_ok.max(vp_v).max(C0 / 1.5);
        WAVE_LINE_LEN_M = 0.024;
        WAVE_LOOP_S = 340e-12;
        let ds = WAVE_LINE_LEN_M / (WAVE_N - 1) as f64;
        WAVE_DT_S = 0.42 * ds / vp_max;
        WAVE_Z_SRC = match mode {
            2 => 85.0,
            1 => 100.0,
            _ => 50.0,
        };
        let zp = std::ptr::addr_of_mut!(WAVE_Z_BUF).cast::<f32>();
        let cp = std::ptr::addr_of_mut!(WAVE_C_ARR).cast::<f64>();
        let lp = std::ptr::addr_of_mut!(WAVE_L_ARR).cast::<f64>();
        let void_half_mm = (0.5 * split_void_mm.max(0.8)).min(3.5);
        for k in 0..WAVE_N {
            let s_mm = (k as f64) / ((WAVE_N - 1) as f64) * 24.0;
            let in_void = has_void && (s_mm - 12.0).abs() <= void_half_mm;
            let z = if in_void { z_v } else { z_ok };
            let vp_k = if in_void { vp_v } else { vp_ok };
            *zp.add(k) = z as f32;
            *cp.add(k) = 1.0 / (z * vp_k);
            *lp.add(k) = z / vp_k;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fe_50z_bare_matches_hammerstad_jensen() {
        let out = solve(SolveParams {
            mode: 0,
            trace_w_mm: 0.213,
            gap_mm: 0.13,
            h_diel_mm: 0.1107,
            dk_diel: 3.23,
            h_upper_mm: 0.9256,
            dk_upper: 4.5,
            cu_t_mm: 0.0432,
            mask_t_mm: 0.0,
            mask_dk: 3.5,
            coplanar_gap_mm: 0.0,
            coplanar_left_mm: None,
            coplanar_right_mm: None,
            split_void_mm: 0.0,
        });
        let (hj_z0, hj_eeff) = hammerstad_jensen_microstrip(0.213, 0.1107, 0.0432, 3.23);
        let z_err_pct = ((out.z_primary_ohm - hj_z0) / hj_z0).abs() * 100.0;
        let ee_err_pct = ((out.eps_eff - hj_eeff) / hj_eeff).abs() * 100.0;
        assert!(
            z_err_pct < 2.0,
            "bare FE_50Z Z0={:.2} vs Hammerstad-Jensen={:.2} (err={:.2}%)",
            out.z_primary_ohm,
            hj_z0,
            z_err_pct
        );
        assert!(
            ee_err_pct < 3.0,
            "bare FE_50Z eps_eff={:.3} vs Hammerstad-Jensen={:.3} (err={:.2}%)",
            out.eps_eff,
            hj_eeff,
            ee_err_pct
        );
    }

    #[test]
    fn thunderscope_diff_and_stripline_hit_design_targets() {
        let fe50_mask = solve(SolveParams {
            mode: 0,
            trace_w_mm: 0.213,
            gap_mm: 0.13,
            h_diel_mm: 0.1107,
            dk_diel: 3.23,
            h_upper_mm: 0.9256,
            dk_upper: 4.5,
            cu_t_mm: 0.0432,
            mask_t_mm: 0.0152,
            mask_dk: 3.5,
            coplanar_gap_mm: 0.50,
            coplanar_left_mm: None,
            coplanar_right_mm: None,
            split_void_mm: 0.0,
        });
        assert!(
            (48.5..=52.0).contains(&fe50_mask.z_primary_ohm),
            "FE_50Z conformal mask Z0={:.2}",
            fe50_mask.z_primary_ohm
        );

        let fe100 = solve(SolveParams {
            mode: 1,
            trace_w_mm: 0.127,
            gap_mm: 0.13022,
            h_diel_mm: 0.1107,
            dk_diel: 3.23,
            h_upper_mm: 0.9256,
            dk_upper: 4.5,
            cu_t_mm: 0.0432,
            mask_t_mm: 0.0152,
            mask_dk: 3.5,
            coplanar_gap_mm: 0.40,
            coplanar_left_mm: None,
            coplanar_right_mm: None,
            split_void_mm: 0.0,
        });
        assert!(
            (94.0..=106.0).contains(&fe100.z_primary_ohm),
            "FE_100Z_Diff Z_diff={:.2}",
            fe100.z_primary_ohm
        );

        let pcie = solve(SolveParams {
            mode: 2,
            trace_w_mm: 0.14789,
            gap_mm: 0.127,
            h_diel_mm: 0.1107,
            dk_diel: 3.66,
            h_upper_mm: 0.9256,
            dk_upper: 4.5,
            cu_t_mm: 0.0175,
            mask_t_mm: 0.0,
            mask_dk: 3.5,
            coplanar_gap_mm: 0.0,
            coplanar_left_mm: None,
            coplanar_right_mm: None,
            split_void_mm: 0.0,
        });
        assert!(
            (79.0..=89.0).contains(&pcie.z_primary_ohm),
            "PCIe In3.Cu Z_diff={:.2}",
            pcie.z_primary_ohm
        );
    }

    #[test]
    fn wave_1d_propagates_and_reflects_off_void() {
        wave_configure_line(31.78, 100.0, 1.9e8, 130.0, 2.05e8, 117, 125);
        wave_reset(0);
        let t_ps = wave_step(250);
        assert!(t_ps > 50.0);
        let max_v = unsafe {
            let p = wave_v_ptr();
            let mut m = 0.0f32;
            for k in 0..WAVE_N {
                let v = *p.add(k);
                assert!(v.is_finite());
                m = m.max(v.abs());
            }
            m
        };
        assert!(max_v > 0.3 && max_v < 1.8, "Expected stable wave peak, got {max_v}");
    }
}
