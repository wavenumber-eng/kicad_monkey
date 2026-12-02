//! KiCad v11 affine footprint transforms & stroke line endings tests for `kicad-monkey-fab`.

use kicad_monkey_core::testing::synthetics::synthetic_case;
use kicad_monkey_fab::{AreaShape, DrillOptions, GerberOptions, KiCadFab, SvgOptions};

const V11_PCB: &str = r#"(kicad_pcb
  (version 20260818)
  (generator "pcbnew")
  (generator_version "10.99")
  (general (thickness 1.6))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (2 "B.Cu" signal)
    (5 "F.SilkS" user "F.Silkscreen")
    (1 "F.Mask" user)
    (3 "B.Mask" user)
    (13 "F.Paste" user)
    (25 "Edge.Cuts" user)
    (49 "F.Fab" user)
  )
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (net 1 "SIG1")
  (gr_rect
    (start 0 0) (end 80 60)
    (stroke (width 0.1) (type solid))
    (fill no) (layer "Edge.Cuts")
    (uuid "00000000-0000-0000-0000-000000000001")
  )
  (gr_line
    (start 10 10) (end 25 10)
    (stroke (width 0.25) (type solid))
    (start_shape square (length 1.5) (width 1.5))
    (end_shape arrow (length 2.5) (width 1.8))
    (layer "F.SilkS")
    (uuid "00000000-0000-0000-0000-000000000002")
  )
  (gr_arc
    (start 10 28) (mid 17.5 23) (end 25 28)
    (stroke (width 0.25) (type solid))
    (end_shape arrow_open (length 2.0) (width 1.4))
    (layer "F.SilkS")
    (uuid "00000000-0000-0000-0000-000000000004")
  )
  (gr_curve
    (pts (xy 10 48) (xy 14 42) (xy 21 54) (xy 25 48))
    (stroke (width 0.25) (type solid))
    (end_shape circle (length 1.4) (width 1.4))
    (layer "F.SilkS")
    (uuid "00000000-0000-0000-0000-000000000006")
  )
  (footprint "TestLib:ScaledPart"
    (layer "F.Cu")
    (uuid "00000000-0000-0000-0000-000000000010")
    (transform (translate 50 30) (rotate 30) (scale 2 1.25))
    (property "Reference" "U1" (at 0 -5 0) (layer "F.SilkS")
      (uuid "00000000-0000-0000-0000-000000000011")
      (effects (font (size 1 1) (thickness 0.15))))
    (fp_line
      (start -4 -2) (end 4 -2)
      (stroke (width 0.15) (type solid))
      (end_shape arrow (length 1.2) (width 0.9))
      (layer "F.SilkS")
      (uuid "00000000-0000-0000-0000-000000000013")
    )
    (fp_circle
      (center 0 0) (end 2 0)
      (stroke (width 0.15) (type solid)) (fill no)
      (layer "F.Fab")
      (uuid "00000000-0000-0000-0000-000000000014")
    )
    (fp_curve
      (pts (xy -4 0) (xy -2 -1.5) (xy 2 1.5) (xy 4 0))
      (stroke (width 0.12) (type solid))
      (end_shape arrow (length 1.0) (width 0.8))
      (layer "F.SilkS")
      (uuid "00000000-0000-0000-0000-000000000016")
    )
    (pad "1" smd roundrect
      (at -3 0 30) (size 1.2 0.8)
      (layers "F.Cu" "F.Mask" "F.Paste")
      (roundrect_rratio 0.25) (net 1 "SIG1")
      (uuid "00000000-0000-0000-0000-000000000017")
    )
    (pad "2" thru_hole oval
      (at 3 0 30) (size 1.6 1.2) (drill oval 0.8 0.5)
      (layers "*.Cu" "*.Mask") (net 1 "SIG1")
      (uuid "00000000-0000-0000-0000-000000000018")
    )
  )
)"#;

#[test]
fn rust_fab_view_lowers_v11_scaled_footprint_and_line_endings() {
    let fab = KiCadFab::from_pcb_source(V11_PCB, "v11_test").expect("build KiCadFab from v11 pcb");
    let silk = fab
        .view()
        .layers_items
        .get("TOPOVERLAY")
        .expect("TOPOVERLAY");
    let fab_top = fab
        .view()
        .layers_items
        .get("MECHANICAL1")
        .expect("MECHANICAL1");
    let cu_top = fab.view().layers_items.get("TOP").expect("TOP");

    // Filled caps on F.SilkS: square, arrow, circle, fp_line arrow, fp_curve arrow = 5 regions
    assert!(
        silk.areas.len() >= 5,
        "expected >= 5 filled line-ending regions on silk_top, got {}",
        silk.areas.len()
    );
    // Non-uniform fp_circle tessellated into ellipse strokes on F.Fab
    assert!(
        fab_top.strokes.len() >= 32,
        "expected tessellated ellipse strokes on fab_top, got {}",
        fab_top.strokes.len()
    );
    assert!(cu_top.lands.len() >= 2);

    // Gerbers and SVG render cleanly
    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "v11_test".to_owned(),
        ..GerberOptions::default()
    });
    assert!(
        gerbers
            .iter()
            .any(|g| g.name.to_ascii_lowercase().ends_with(".gto"))
    );
    let svg = fab.to_svg(&SvgOptions::default());
    assert!(svg.contains("<svg"));
}

#[test]
fn rust_fab_v11_line_endings_synthetic_case_copper_mask_and_silk() {
    let case_dir = synthetic_case("pcb_fab", "v11_line_endings_copper_and_silk")
        .expect("v11_line_endings_copper_and_silk case");
    let pcb_path = case_dir
        .join("input")
        .join("v11_line_endings_copper_and_silk.kicad_pcb");
    let fab = KiCadFab::from_pcb_file(&pcb_path).expect("parse v11_line_endings_copper_and_silk");
    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "v11_le".to_owned(),
        ..GerberOptions::default()
    });
    let by_ext = |ext: &str| -> String {
        let g = gerbers
            .iter()
            .find(|g| g.name.to_ascii_uppercase().ends_with(ext))
            .unwrap_or_else(|| panic!("missing gerber {ext}"));
        std::str::from_utf8(&g.data).expect("utf-8").to_owned()
    };

    assert!(by_ext(".GTL").matches("G36*").count() >= 8);
    assert!(by_ext(".GBL").matches("G36*").count() >= 3);
    assert!(by_ext(".GTS").matches("G36*").count() >= 1);
    assert!(by_ext(".GTO").matches("G36*").count() >= 5);
    assert!(by_ext(".GBO").matches("G36*").count() >= 3);
}

#[test]
fn rust_fab_v11_footprint_affine_synthetic_case_gerbers_and_drills() {
    let case_dir = synthetic_case("pcb_fab", "v11_footprint_affine_transforms")
        .expect("v11_footprint_affine_transforms case");
    let pcb_path = case_dir
        .join("input")
        .join("v11_footprint_affine_transforms.kicad_pcb");
    let fab = KiCadFab::from_pcb_file(&pcb_path).expect("parse v11_footprint_affine_transforms");
    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "v11_aff".to_owned(),
        ..GerberOptions::default()
    });
    let by_ext = |ext: &str| -> String {
        let g = gerbers
            .iter()
            .find(|g| g.name.to_ascii_uppercase().ends_with(ext))
            .unwrap_or_else(|| panic!("missing gerber {ext}"));
        std::str::from_utf8(&g.data).expect("utf-8").to_owned()
    };

    // Unscaled roundrect corner radius minus paste margin (0.225 - 0.04 = 0.185 mm) on back-flipped U3
    let bot_paste = fab
        .view()
        .layers_items
        .get("BOTTOMPASTE")
        .expect("BOTTOMPASTE");
    assert!(
        bot_paste.lands.iter().any(|l| matches!(
            l.shape,
            AreaShape::RoundedRect {
                width: 2_440_000,
                height: 640_000,
                radius: 185_000,
            }
        )),
        "expected exact 2.44x0.64 mm r=0.185 mm RoundedRect on U3 BOTTOMPASTE, got {:?}",
        bot_paste.lands
    );
    assert!(by_ext(".GBP").contains("G36*"));
    // Elliptical fp_arc arrowhead tip on F.SilkS matches KiCad 10.99.0 to 1 nm
    let gto = by_ext(".GTO");
    assert!(gto.matches("G36*").count() >= 3);
    assert!(
        gto.contains("X73160254Y-27330127"),
        "expected elliptical fp_arc arrowhead tip (73.160254, -27.330127) in Rust .GTO"
    );

    // NC drills: scaled round holes (0.8000, 1.4625, 1.8000) and G85 oval slots (0.4000, 0.6250)
    let drills = fab.to_nc_drill(&DrillOptions {
        stem: "v11_aff".to_owned(),
        ..DrillOptions::default()
    });
    let all_drills: String = drills
        .iter()
        .map(|d| std::str::from_utf8(&d.data).expect("drill utf-8"))
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "C0.8000",
        "C1.4625",
        "C1.8000",
        "C0.4000",
        "C0.6250",
        "X25.1820Y-46.8180",
        "X68.7587Y-27.7063",
        "X95.3870Y-59.3870G85X96.2497Y-60.2497",
        "X57.9442Y-33.9501G85X58.7885Y-33.4626",
    ] {
        assert!(
            all_drills.contains(expected),
            "missing expected drill entry {expected} in Rust NC drill output:\n{all_drills}"
        );
    }
}
