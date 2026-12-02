use kicad_monkey_contracts::generated::schematic_plot_document::{
    PlotterOperation, SchematicPlotRecord,
};
use kicad_monkey_contracts::validate_schematic_plot_document;
use kicad_monkey_core::{
    SchematicDrawingSettings, SchematicPlotContext, project_schematic_plot_document_a0,
    schematic_plot_document_with_graphics,
};
use kicad_monkey_svg::{SvgFitOptions, SvgRenderContextA1, ViewportPolicy, render_schematic_svg};

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn png_with_phys_b64(width: u32, height: u32, ppm_x: u32, ppm_y: u32) -> String {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut push_chunk = |kind: &[u8; 4], payload: &[u8]| {
        bytes.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(payload);
        // Header parser checks chunk structure; CRC is ignored by header scanners.
        bytes.extend_from_slice(&0u32.to_be_bytes());
    };
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    push_chunk(b"IHDR", &ihdr);
    let mut phys = Vec::with_capacity(9);
    phys.extend_from_slice(&ppm_x.to_be_bytes());
    phys.extend_from_slice(&ppm_y.to_be_bytes());
    phys.push(1);
    push_chunk(b"pHYs", &phys);
    push_chunk(b"IEND", &[]);
    base64_encode(&bytes)
}

fn schematic_with_image(
    version: u32,
    png_b64: &str,
    rotate: Option<f64>,
    opacity: Option<f64>,
) -> String {
    let mut extra = String::new();
    if let Some(angle) = rotate {
        extra.push_str(&format!("\n    (rotate {angle})"));
    }
    if let Some(alpha) = opacity {
        extra.push_str(&format!("\n    (opacity {alpha})"));
    }
    format!(
        r#"(kicad_sch
  (version {version})
  (generator "eeschema")
  (generator_version "10.99")
  (uuid "00000000-0000-4000-8000-000000000100")
  (paper "A4")
  (lib_symbols)
  (image
    (at 50 40)
    (scale 1){extra}
    (uuid "00000000-0000-4000-8000-000000000101")
    (data "{png_b64}")
  )
  (sheet_instances (path "/" (page "1")))
)"#
    )
}

#[test]
fn v11_png_phys_three_era_scale_migration_and_horizontal_ppi() {
    // 200x100 PNG with ppm_x=3780 (exact 96 PPI, legacy truncated 37*2.54=94 PPI)
    // and ppm_y=7560 to verify horizontal-only PPI for both axes.
    let png_b64 = png_with_phys_b64(200, 100, 3780, 7560);
    let ctx = SchematicPlotContext::default();

    for (version, expected_scale, expected_w, expected_h) in [
        (
            20230121u32,
            96.0_f64 / 300.0,
            (200.0_f64 * 25_400_000.0 / 300.0).round() as i64,
            (100.0_f64 * 25_400_000.0 / 300.0).round() as i64,
        ),
        (
            20250114u32,
            96.0_f64 / 94.0,
            (200.0_f64 * 25_400_000.0 / 94.0).round() as i64,
            (100.0_f64 * 25_400_000.0 / 94.0).round() as i64,
        ),
        (
            20260623u32,
            1.0_f64,
            (200.0_f64 * 25_400_000.0 / 96.0).round() as i64,
            (100.0_f64 * 25_400_000.0 / 96.0).round() as i64,
        ),
    ] {
        let src = schematic_with_image(version, &png_b64, None, None);
        let ir = schematic_plot_document_with_graphics(
            &src,
            &ctx,
            SchematicDrawingSettings::default(),
            None,
        )
        .expect("plot ir");
        let contract_doc = project_schematic_plot_document_a0(&ir).expect("project a0");
        validate_schematic_plot_document(&contract_doc).expect("valid a0");
        let image_rec = contract_doc
            .records
            .iter()
            .find_map(|rec| match rec {
                SchematicPlotRecord::ImagePlotRecord(img) => Some(img),
                _ => None,
            })
            .expect("image record");
        assert!((image_rec.scale - expected_scale).abs() < 1e-9);
        assert_eq!(image_rec.width_nm.get(), expected_w);
        assert_eq!(image_rec.height_nm.get(), expected_h);
    }
}

#[test]
fn v11_image_rotate_and_opacity_svg_output_and_rotated_bounds() {
    let png_b64 = png_with_phys_b64(200, 100, 3780, 3780);
    // Tiny 1x1 mm page centered inside the ~53x26 mm image so fit-to-content
    // bounds reflect the rotated image corners directly while remaining a
    // fully valid SchematicPlotDocumentA0.
    let src = format!(
        r#"(kicad_sch
  (version 20261025)
  (generator "eeschema")
  (generator_version "10.99")
  (uuid "00000000-0000-4000-8000-000000000100")
  (paper "User" 1 1)
  (lib_symbols)
  (image
    (at 0.5 0.5)
    (scale 1)
    (rotate 90)
    (opacity 0.45)
    (uuid "00000000-0000-4000-8000-000000000101")
    (data "{png_b64}")
  )
  (sheet_instances (path "/" (page "1")))
)"#
    );
    let plot_ctx = SchematicPlotContext {
        worksheet_source: Some(
            b"(kicad_wks (version 20220228) (generator pl_editor) (setup))".to_vec(),
        ),
        ..SchematicPlotContext::default()
    };
    let ir = schematic_plot_document_with_graphics(
        &src,
        &plot_ctx,
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("ir");
    let contract_doc = project_schematic_plot_document_a0(&ir).expect("project a0");
    validate_schematic_plot_document(&contract_doc).expect("valid a0");

    // Verify projected operation carries rotate_deg and opacity.
    let img_rec = contract_doc
        .records
        .iter()
        .find_map(|rec| match rec {
            SchematicPlotRecord::ImagePlotRecord(img) => Some(img),
            _ => None,
        })
        .expect("image record");
    let PlotterOperation::PlotImageOperation(op) = &img_rec.operations[0] else {
        panic!("expected PlotImageOperation");
    };
    assert_eq!(op.rotate_deg, Some(90.0));
    assert_eq!(op.opacity, Some(0.45));

    let svg_ctx = SvgRenderContextA1::default().validate().expect("svg ctx");
    let rendered = render_schematic_svg(
        &contract_doc,
        ViewportPolicy::Fit(SvgFitOptions {
            padding_nm: 0,
            min_extent_nm: 1,
            fallback: None,
        }),
        &svg_ctx,
    )
    .expect("render svg");

    assert!(
        rendered.svg.contains("transform=\"rotate(-90 0.5 0.5)\""),
        "expected rotate transform in SVG: {}",
        rendered.svg
    );
    assert!(
        rendered.svg.contains("opacity=\"0.45\""),
        "expected opacity attribute in SVG: {}",
        rendered.svg
    );
    // Unrotated image is ~52.917 mm wide x ~26.458 mm tall.
    // Rotated 90 deg, fitted viewport should be ~26.458 mm wide x ~52.917 mm tall!
    let bound_w = rendered.viewport.width_nm;
    let bound_h = rendered.viewport.height_nm;
    assert!(
        bound_h > bound_w * 19 / 10,
        "90-deg rotated 200x100 image should have tall bounds, got w={bound_w} h={bound_h}"
    );
}
