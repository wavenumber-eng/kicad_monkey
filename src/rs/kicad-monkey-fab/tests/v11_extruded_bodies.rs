//! Integration tests for KiCad v11 procedural extruded 3D bodies in `kicad-monkey-fab`.

use kicad_monkey_fab::virtual_layers::build_virtual_layer;
use kicad_monkey_fab::{FabViewData, LayerSide};

const SAMPLE_PCB: &str = r#"(kicad_pcb
  (version 20261031)
  (generator "pcbnew")
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user)
    (37 "F.SilkS" user)
    (38 "B.CrtYd" user)
    (39 "F.CrtYd" user)
    (40 "B.Fab" user)
    (41 "F.Fab" user)
    (44 "Edge.Cuts" user)
  )
  (gr_rect (start 0 0) (end 40 30) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts"))
  (footprint "Pkg:AutoCrtYd"
    (layer "F.Cu")
    (uuid "00000000-0000-4000-8000-000000000001")
    (at 10 10)
    (property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
    (fp_rect (start -2 -1) (end 2 1) (stroke (width 0.05) (type solid)) (layer "F.CrtYd"))
    (pad "1" smd rect (at -1.5 0) (size 0.8 0.8) (layers "F.Cu"))
    (model (type extruded)
      (overall_height 2.5)
      (body_pcb_gap 0.2)
      (layer auto)
      (material copper)
      (color unspecified)
      (offset (xyz 1.0 0.0 0.3))
      (scale (xyz 1.0 1.0 2.0))
      (rotate (xyz 0 0 0))
    )
  )
  (footprint "Pkg:BottomChained"
    (layer "B.Cu")
    (uuid "00000000-0000-4000-8000-000000000002")
    (at 25 15)
    (property "Reference" "U2" (at 0 0) (layer "B.SilkS"))
    (fp_line (start -3 -2) (end 3 -2) (stroke (width 0.1) (type solid)) (layer "B.SilkS"))
    (fp_line (start 3 -2) (end 3 2) (stroke (width 0.1) (type solid)) (layer "B.SilkS"))
    (fp_line (start 3 2) (end -3 2) (stroke (width 0.1) (type solid)) (layer "B.SilkS"))
    (fp_line (start -3 2) (end -3 -2) (stroke (width 0.1) (type solid)) (layer "B.SilkS"))
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "B.Cu"))
    (model (type extruded)
      (overall_height 1.8)
      (body_pcb_gap 0.0)
      (layer "F.SilkS")
      (material plastic)
      (color 0.8 0.2 0.1 0.5)
      (offset (xyz 0 0 0))
      (scale (xyz 1 1 1))
      (rotate (xyz 0 0 0))
    )
  )
)"#;

#[test]
fn v11_extruded_bodies_populate_fab_view() {
    let view = FabViewData::from_pcb_source(SAMPLE_PCB, "v11_extruded").expect("parse");
    assert_eq!(view.extruded_bodies.len(), 2);

    let u1 = view
        .extruded_bodies
        .iter()
        .find(|b| b.component_id == "00000000-0000-4000-8000-000000000001")
        .expect("U1 extruded body");
    assert_eq!(u1.side, LayerSide::Top);
    assert_eq!((u1.standoff_nm, u1.height_nm), (500_000, 5_100_000));
    assert!((u1.color_rgba[0] - 0.72).abs() < 1e-6);
    let b1 = u1.outer.bounds().expect("U1 bounds");
    assert_eq!((b1[0], b1[2]), (9_000_000, 13_000_000));

    let u2 = view
        .extruded_bodies
        .iter()
        .find(|b| b.component_id == "00000000-0000-4000-8000-000000000002")
        .expect("U2 extruded body");
    assert_eq!(u2.side, LayerSide::Bottom);
    assert_eq!((u2.standoff_nm, u2.height_nm), (0, 1_800_000));
    let b2 = u2.outer.bounds().expect("U2 bounds");
    assert_eq!((b2[0], b2[2]), (22_000_000, 28_000_000));
}

#[test]
fn v11_extruded_bodies_feed_assembly_virtual_layers() {
    let view = FabViewData::from_pcb_source(SAMPLE_PCB, "v11_extruded").expect("parse");
    // No F.Fab / B.Fab shapes exist, so ASSEMBLY_OUTLINES_* uses extruded bodies ahead of pad bbox.
    let top_outlines = build_virtual_layer(&view, "ASSEMBLY_OUTLINES_TOP");
    assert_eq!(top_outlines.strokes.len(), 4);
    let bottom_outlines = build_virtual_layer(&view, "ASSEMBLY_OUTLINES_BOTTOM");
    assert_eq!(bottom_outlines.strokes.len(), 4);

    let top_desig = build_virtual_layer(&view, "ASSEMBLY_DESIGNATORS_TOP");
    assert!(!top_desig.strokes.is_empty());
}
