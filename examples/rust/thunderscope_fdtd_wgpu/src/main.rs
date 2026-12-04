//! Standalone wgpu WGSL Compute 3D Graded-Z Yee FDTD Demo on ThunderScope Rev 5.3 FE_50Z.

mod gpu;
mod grid;

use grid::{FdtdVolume, write_ez_slice_ppm};
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let mut split_void_mm = 0.0f64;
    let mut steps = 1800usize;
    let mut out_dir = PathBuf::from("output");

    let args: Vec<String> = std::env::args().collect();
    let mut idx = 1;
    while idx < args.len() {
        match args[idx].as_str() {
            "--split-void-mm" if idx + 1 < args.len() => {
                split_void_mm = args[idx + 1].parse().unwrap_or(0.0);
                idx += 2;
            }
            "--steps" if idx + 1 < args.len() => {
                steps = args[idx + 1].parse().unwrap_or(1800);
                idx += 2;
            }
            "--out-dir" if idx + 1 < args.len() => {
                out_dir = PathBuf::from(&args[idx + 1]);
                idx += 2;
            }
            _ => idx += 1,
        }
    }

    let vol = FdtdVolume::thunderscope_fe50(split_void_mm);
    let total_ps = vol.dt_s * steps as f64 * 1e12;
    println!(
        "ThunderScope 3D Graded-Z Yee FDTD: {}x{}x{} = {} cells (dt = {:.3} fs, {} steps = {:.1} ps, split_void = {:.2} mm)",
        vol.nx,
        vol.ny,
        vol.nz,
        vol.nx * vol.ny * vol.nz,
        vol.dt_s * 1e15,
        steps,
        total_ps,
        split_void_mm,
    );

    let t0 = Instant::now();
    match pollster::block_on(gpu::run_wgpu_fdtd(&vol, steps)) {
        Ok(res) => {
            let dt = t0.elapsed().as_secs_f64();
            let peak_start = res
                .probe_start_v
                .iter()
                .copied()
                .fold(0.0f64, |a, b| a.max(b.abs()));
            let peak_end = res
                .probe_end_v
                .iter()
                .copied()
                .fold(0.0f64, |a, b| a.max(b.abs()));
            println!(
                "GPU '{}' completed {} Yee steps in {:.2}s ({:.1} Mcell-steps/s) | probe peak: start={:.3} V, far-end={:.3} V",
                res.adapter_name,
                res.steps_run,
                dt,
                (vol.nx * vol.ny * vol.nz * res.steps_run) as f64 / (dt * 1e6),
                peak_start,
                peak_end,
            );

            let _ = std::fs::create_dir_all(&out_dir);
            let max_ez = res
                .slice_ez
                .iter()
                .copied()
                .fold(0.0f32, |a, b| a.max(b.abs()));
            let ppm_path = out_dir.join("ez_dielectric_slice.ppm");
            if let Err(err) = write_ez_slice_ppm(&ppm_path, vol.nx, vol.ny, &res.slice_ez, max_ez) {
                eprintln!("Failed to write {}: {err}", ppm_path.display());
            } else {
                println!("Wrote Ez slice visualization to {}", ppm_path.display());
            }
        }
        Err(err) => {
            eprintln!("wgpu compute execution unavailable: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::grid::FdtdVolume;

    #[test]
    fn thunderscope_volume_meets_cfl_and_geometry_invariants() {
        let intact = FdtdVolume::thunderscope_fe50(0.0);
        let split = FdtdVolume::thunderscope_fe50(1.2);
        assert_eq!(intact.nx, 160);
        assert_eq!(intact.ny, 64);
        assert_eq!(intact.nz, 28);
        assert!(intact.dt_s > 20e-15 && intact.dt_s < 80e-15);

        let intact_pec: u32 = intact.pec.iter().sum();
        let split_pec: u32 = split.pec.iter().sum();
        assert!(
            split_pec < intact_pec,
            "Split void must open In1.Cu reference plane copper ({split_pec} vs {intact_pec})"
        );
    }
}
