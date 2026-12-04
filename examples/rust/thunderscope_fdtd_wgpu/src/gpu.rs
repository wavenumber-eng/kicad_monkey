//! Headless wgpu WGSL compute pipeline runner for the 3D graded-Z Yee FDTD solver.

use crate::grid::{FdtdVolume, SimUniforms};
use wgpu::util::DeviceExt;

pub struct GpuRunResult {
    pub adapter_name: String,
    pub steps_run: usize,
    pub slice_ez: Vec<f32>,
    pub probe_start_v: Vec<f64>,
    pub probe_end_v: Vec<f64>,
}

pub async fn run_wgpu_fdtd(vol: &FdtdVolume, steps: usize) -> Result<GpuRunResult, String> {
    let instance = wgpu::Instance::default();
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })
        .await
        .ok_or_else(|| "No compatible wgpu GPU adapter found".to_string())?;

    let adapter_name = adapter.get_info().name;
    let (device, queue) = adapter
        .request_device(
            &wgpu::DeviceDescriptor {
                label: Some("thunderscope-fdtd-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits {
                    max_storage_buffers_per_shader_stage: 12,
                    ..wgpu::Limits::default()
                },
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        )
        .await
        .map_err(|e| format!("Failed to create wgpu device: {e}"))?;

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("yee_fdtd.wgsl"),
        source: wgpu::ShaderSource::Wgsl(include_str!("shaders/yee_fdtd.wgsl").into()),
    });

    let total_cells = vol.nx * vol.ny * vol.nz;
    let zeros = vec![0.0f32; total_cells];
    let uniform_init = vol.uniforms(0, 0.0);

    let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("uniforms"),
        contents: bytemuck::bytes_of(&uniform_init),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });

    let ro_buf = |label: &str, bytes: &[u8]| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytes,
            usage: wgpu::BufferUsages::STORAGE,
        })
    };
    let rw_buf = |label: &str, extra: wgpu::BufferUsages| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(&zeros),
            usage: wgpu::BufferUsages::STORAGE | extra,
        })
    };

    let dz_buf = ro_buf("dz", bytemuck::cast_slice(&vol.dz_m));
    let eps_buf = ro_buf("eps_r", bytemuck::cast_slice(&vol.eps_r));
    let sigma_buf = ro_buf("sigma", bytemuck::cast_slice(&vol.sigma));
    let pec_buf = ro_buf("pec", bytemuck::cast_slice(&vol.pec));

    let ex_buf = rw_buf("ex", wgpu::BufferUsages::empty());
    let ey_buf = rw_buf("ey", wgpu::BufferUsages::empty());
    let ez_buf = rw_buf("ez", wgpu::BufferUsages::COPY_SRC);
    let hx_buf = rw_buf("hx", wgpu::BufferUsages::empty());
    let hy_buf = rw_buf("hy", wgpu::BufferUsages::empty());
    let hz_buf = rw_buf("hz", wgpu::BufferUsages::empty());

    let bgl_static = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("bgl_static"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            bgl_storage(1, true),
            bgl_storage(2, true),
            bgl_storage(3, true),
            bgl_storage(4, true),
        ],
    });
    let bgl_fields = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("bgl_fields"),
        entries: &[
            bgl_storage(0, false),
            bgl_storage(1, false),
            bgl_storage(2, false),
            bgl_storage(3, false),
            bgl_storage(4, false),
            bgl_storage(5, false),
        ],
    });

    let bg_static = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bg_static"),
        layout: &bgl_static,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: dz_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: eps_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: sigma_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 4, resource: pec_buf.as_entire_binding() },
        ],
    });
    let bg_fields = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bg_fields"),
        layout: &bgl_fields,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: ex_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: ey_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: ez_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: hx_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 4, resource: hy_buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 5, resource: hz_buf.as_entire_binding() },
        ],
    });

    let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("yee_layout"),
        bind_group_layouts: &[&bgl_static, &bgl_fields],
        push_constant_ranges: &[],
    });

    let pipe_h = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("update_h"),
        layout: Some(&pipe_layout),
        module: &shader,
        entry_point: Some("update_h"),
        compilation_options: Default::default(),
        cache: None,
    });
    let pipe_e = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("update_e"),
        layout: Some(&pipe_layout),
        module: &shader,
        entry_point: Some("update_e"),
        compilation_options: Default::default(),
        cache: None,
    });

    let wg_x = (vol.nx as u32).div_ceil(8);
    let wg_y = (vol.ny as u32).div_ceil(8);
    let wg_z = vol.nz as u32;

    let slice_len = vol.nx * vol.ny;
    let gap_layers = vol.gap_k1 - vol.gap_k0 + 1;
    let gap_bytes = (gap_layers * slice_len * std::mem::size_of::<f32>()) as u64;
    let gap_offset = (vol.gap_k0 * slice_len * std::mem::size_of::<f32>()) as u64;
    let slice_rel_k = vol.slice_k - vol.gap_k0;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ez_gap_readback"),
        size: gap_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut probe_start_v = Vec::new();
    let mut probe_end_v = Vec::new();
    let mut slice_ez = vec![0.0f32; slice_len];
    let probe_j = (vol.sig_j0 + vol.sig_j1) / 2;
    let p_start_i = vol.src_i + 12;
    let p_end_i = vol.load_i - 12;

    for step in 0..steps {
        let u: SimUniforms = vol.uniforms(step as u32, vol.source_e_field(step));
        queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&u));

        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yee_step"),
        });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_bind_group(0, &bg_static, &[]);
            pass.set_bind_group(1, &bg_fields, &[]);
            pass.set_pipeline(&pipe_h);
            pass.dispatch_workgroups(wg_x, wg_y, wg_z);
            pass.set_pipeline(&pipe_e);
            pass.dispatch_workgroups(wg_x, wg_y, wg_z);
        }

        let sample_now = step % 20 == 0 || step == steps - 1;
        if sample_now {
            enc.copy_buffer_to_buffer(&ez_buf, gap_offset, &readback, 0, gap_bytes);
        }
        queue.submit(Some(enc.finish()));

        if sample_now {
            let view_slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            view_slice.map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
            device.poll(wgpu::Maintain::Wait);
            rx.recv()
                .map_err(|e| format!("Readback channel closed: {e}"))?
                .map_err(|e| format!("Readback map error: {e}"))?;
            {
                let mapped = view_slice.get_mapped_range();
                let floats: &[f32] = bytemuck::cast_slice(&mapped);
                let s0 = slice_rel_k * slice_len;
                slice_ez.copy_from_slice(&floats[s0..s0 + slice_len]);
                // Integrate voltage across the full dielectric gap: V = sum_{k=gap_k0..=gap_k1} Ez[k] * dz[k]
                let mut v_start = 0.0f64;
                let mut v_end = 0.0f64;
                for rel_k in 0..gap_layers {
                    let dz = vol.dz_m[vol.gap_k0 + rel_k] as f64;
                    let base = rel_k * slice_len + probe_j * vol.nx;
                    v_start += floats[base + p_start_i] as f64 * dz;
                    v_end += floats[base + p_end_i] as f64 * dz;
                }
                probe_start_v.push(v_start);
                probe_end_v.push(v_end);
            }
            readback.unmap();
        }
    }

    Ok(GpuRunResult {
        adapter_name,
        steps_run: steps,
        slice_ez,
        probe_start_v,
        probe_end_v,
    })
}

fn bgl_storage(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
