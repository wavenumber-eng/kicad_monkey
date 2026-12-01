//! KiCad v11 affine footprint transforms & stroke line endings tests for `kicad-monkey-fab`.

use kicad_monkey_fab::{GerberOptions, KiCadFab, SvgOptions};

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
