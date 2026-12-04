//! Graded-Z 3D Yee voxelization of a cropped ThunderScope Rev 5.3 FE_50Z microstrip section.

use bytemuck::{Pod, Zeroable};

pub const C0: f64 = 299_792_458.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SimUniforms {
    pub nx: u32,
    pub ny: u32,
    pub nz: u32,
    pub step: u32,
    pub dx: f32,
    pub dy: f32,
    pub dt: f32,
    pub src_val: f32,
    pub src_i: u32,
    pub load_i: u32,
    pub sig_j0: u32,
    pub sig_j1: u32,
    pub gap_k0: u32,
    pub gap_k1: u32,
    pub r_port_sigma: f32,
    pub _pad: f32,
}

pub struct FdtdVolume {
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub dx_m: f64,
    pub dy_m: f64,
    pub dz_m: Vec<f32>,
    pub dt_s: f64,
    pub eps_r: Vec<f32>,
    pub sigma: Vec<f32>,
    pub pec: Vec<u32>,
    pub src_i: usize,
    pub load_i: usize,
    pub sig_j0: usize,
    pub sig_j1: usize,
    pub gap_k0: usize,
    pub gap_k1: usize,
    pub slice_k: usize,
    pub r_port_sigma: f32,
    pub gap_height_m: f64,
}

impl FdtdVolume {
    /// Build a cropped 12.00 x 3.41 x 1.57 mm 3D volume around ThunderScope's FE_50Z
    /// (`W = 0.213 mm`, `h = 110.7 um`, `Dk = 3.23`, `In1.Cu` GND, optional split void).
    pub fn thunderscope_fe50(split_void_mm: f64) -> Self {
        let nx = 160usize;
        let ny = 64usize;
        let dx_m = 75e-6; // 75 um along trace (12.00 mm total)
        let dy_m = 53.25e-6; // 53.25 um across trace (4 cells = 213 um FE_50Z width)

        // Graded Z spacing (m):
        //   k = 0..4   : lower sponge + In2.Cu solid plane (Dk = 3.66, ~102 um)
        //   k = 5      : In1.Cu GND reference plane (17.5 um)
        //   k = 6..11  : 6 fine cells across dielectric 1 (110.7 um / 6 = 18.45 um, Dk = 3.23)
        //   k = 12..13 : F.Cu signal trace (2 cells = 43.2 um)
        //   k = 14..27 : stretched air + upper absorbing sponge
        let mut dz_m: Vec<f32> = Vec::with_capacity(28);
        dz_m.extend(std::iter::repeat_n(25.4e-6, 5));
        dz_m.push(17.5e-6); // k = 5: In1.Cu
        dz_m.extend(std::iter::repeat_n(18.45e-6, 6)); // k = 6..11: dielectric 1 (sum = 110.7 um)
        dz_m.push(21.6e-6); // k = 12: F.Cu bottom half
        dz_m.push(21.6e-6); // k = 13: F.Cu top half (sum = 43.2 um)
        let mut air_dz = 25.0e-6_f64;
        for _ in 0..14 {
            dz_m.push(air_dz as f32);
            air_dz *= 1.18;
        }
        let nz = dz_m.len();

        let dz_min = dz_m.iter().copied().fold(f32::INFINITY, f32::min) as f64;
        let inv_cfl = (1.0 / (dx_m * dx_m) + 1.0 / (dy_m * dy_m) + 1.0 / (dz_min * dz_min)).sqrt();
        let dt_s = 0.92 / (C0 * inv_cfl);

        let total = nx * ny * nz;
        let mut eps_r = vec![1.0f32; total];
        let mut sigma = vec![0.0f32; total];
        let mut pec = vec![0u32; total];

        let pml_x = 12usize;
        let pml_y = 8usize;
        let pml_z_top = 6usize;

        let src_i = pml_x + 4;
        let load_i = nx - pml_x - 5;
        let cy = ny / 2;
        let sig_j0 = cy - 2; // 4 cells = 213 um exact FE_50Z width
        let sig_j1 = cy + 1;
        let cp_clearance_cells = (0.50e-3 / dy_m).round() as usize; // 0.50 mm coplanar clearance
        let gap_k0 = 6usize;
        let gap_k1 = 11usize;
        let slice_k = 8usize; // Mid-plane of dielectric 1

        let void_half_cells = ((0.5 * split_void_mm * 1e-3) / dx_m).round() as isize;
        let void_center_i = (nx / 2) as isize;

        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let id = (k * ny + j) * nx + i;

                    // Dielectric stackup matching ThunderScope Rev 5.3
                    eps_r[id] = if k <= 4 {
                        3.66 // dielectric 2 (In1 -> In2)
                    } else if k <= 11 {
                        3.23 // dielectric 1 (In1 -> F.Cu)
                    } else if k == 12 || k == 13 {
                        1.8 // thin conformal mask/air blend around F.Cu
                    } else {
                        1.0
                    };

                    // Cubic-graded Heaviside-matched absorbing sponge boundaries
                    let mut s_pml = 0.0f64;
                    if i < pml_x {
                        let d = (pml_x - i) as f64 / pml_x as f64;
                        s_pml = s_pml.max(40.0 * d * d * d);
                    } else if i >= nx - pml_x {
                        let d = (i - (nx - pml_x) + 1) as f64 / pml_x as f64;
                        s_pml = s_pml.max(40.0 * d * d * d);
                    }
                    if j < pml_y {
                        let d = (pml_y - j) as f64 / pml_y as f64;
                        s_pml = s_pml.max(40.0 * d * d * d);
                    } else if j >= ny - pml_y {
                        let d = (j - (ny - pml_y) + 1) as f64 / pml_y as f64;
                        s_pml = s_pml.max(40.0 * d * d * d);
                    }
                    if k >= nz - pml_z_top {
                        let d = (k - (nz - pml_z_top) + 1) as f64 / pml_z_top as f64;
                        s_pml = s_pml.max(40.0 * d * d * d);
                    }
                    sigma[id] = s_pml as f32;

                    // Solid In2.Cu lower ground plane at k = 1
                    if k == 1 {
                        pec[id] = 1;
                    }

                    // In1.Cu reference plane at k = 5 (with optional split-plane void across x)
                    if k == 5 {
                        let in_void = void_half_cells > 0
                            && (i as isize - void_center_i).abs() <= void_half_cells;
                        if !in_void {
                            pec[id] = 1;
                        }
                    }

                    // F.Cu signal trace (src_i..=load_i) and coplanar GND pours
                    if (k == 12 || k == 13)
                        && i >= src_i
                        && i <= load_i
                        && ((j >= sig_j0 && j <= sig_j1)
                            || j + cp_clearance_cells < sig_j0
                            || j > sig_j1 + cp_clearance_cells)
                    {
                        pec[id] = 1;
                    }
                }
            }
        }

        // Lumped 50 ohm port sheet conductivity distributed over the vertical gap cells
        let gap_height_m: f64 = dz_m[gap_k0..=gap_k1].iter().map(|&v| v as f64).sum();
        let port_width_m = ((sig_j1 - sig_j0 + 1) as f64) * dy_m;
        let r_port_ohm = 50.0;
        let r_port_sigma = (gap_height_m / (r_port_ohm * dx_m * port_width_m)) as f32;

        Self {
            nx,
            ny,
            nz,
            dx_m,
            dy_m,
            dz_m,
            dt_s,
            eps_r,
            sigma,
            pec,
            src_i,
            load_i,
            sig_j0,
            sig_j1,
            gap_k0,
            gap_k1,
            slice_k,
            r_port_sigma,
            gap_height_m,
        }
    }

    pub fn uniforms(&self, step: u32, src_val: f32) -> SimUniforms {
        SimUniforms {
            nx: self.nx as u32,
            ny: self.ny as u32,
            nz: self.nz as u32,
            step,
            dx: self.dx_m as f32,
            dy: self.dy_m as f32,
            dt: self.dt_s as f32,
            src_val,
            src_i: self.src_i as u32,
            load_i: self.load_i as u32,
            sig_j0: self.sig_j0 as u32,
            sig_j1: self.sig_j1 as u32,
            gap_k0: self.gap_k0 as u32,
            gap_k1: self.gap_k1 as u32,
            r_port_sigma: self.r_port_sigma,
            _pad: 0.0,
        }
    }

    /// Gaussian pulse electric field excitation (V/m) centered at t0 = 18 ps with sigma = 4.5 ps.
    pub fn source_e_field(&self, step: usize) -> f32 {
        let t = step as f64 * self.dt_s;
        let t0 = 18e-12;
        let spread = 4.5e-12;
        let v_src = (-((t - t0) / spread).powi(2)).exp();
        (v_src / self.gap_height_m) as f32
    }
}

/// Write a crisp false-color PPM image of an `(nx x ny)` Ez slice (zero image-crate dependency).
pub fn write_ez_slice_ppm(
    path: &std::path::Path,
    nx: usize,
    ny: usize,
    ez_slice: &[f32],
    max_abs: f32,
) -> std::io::Result<()> {
    let scale = max_abs.max(1e-3);
    let mut bytes = Vec::with_capacity(32 + nx * ny * 3);
    bytes.extend_from_slice(format!("P6\n{nx} {ny}\n255\n").as_bytes());
    for j in 0..ny {
        for i in 0..nx {
            let v = (ez_slice[j * nx + i] / scale).clamp(-1.0, 1.0);
            let (r, g, b) = if v >= 0.0 {
                let u = v.powf(0.65);
                ((17.0 + 238.0 * u) as u8, (22.0 + 110.0 * u) as u8, (35.0 + 40.0 * (1.0 - u)) as u8)
            } else {
                let u = (-v).powf(0.65);
                ((17.0 + 30.0 * u) as u8, (22.0 + 167.0 * u) as u8, (35.0 + 220.0 * u) as u8)
            };
            bytes.push(r);
            bytes.push(g);
            bytes.push(b);
        }
    }
    std::fs::write(path, bytes)
}
