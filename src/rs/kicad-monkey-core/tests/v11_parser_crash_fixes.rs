//! KiCad v11 P0 parser crash-fix tests:
//! - `(kicad_footprint_lib ...)` single & multi-footprint library files (20261031)
//! - `(model (type extruded) ...)` procedural extruded 3D bodies (20260410 / 20260930)
//! - `(pad ... non_component ...)` non-component pads (20261031)
//! - `(zone ... (placement ... (link "<uuid>" ...)))` linked placement rule areas (20261018)

use kicad_monkey_core::{
    FootprintLimits, FootprintView, PcbExtrudedLayer, PcbLimits, PcbView, PcbZonePlacementSource,
};

const V11_FP_LIB: &str = r#"(kicad_footprint_lib
  (version 20261031)
  (generator "kicad_footprint_editor")
  (generator_version "11.0")
  (footprint "Res_0603_V11"
    (layer "F.Cu")
    (pad "1" smd roundrect (at -0.8 0) (size 0.8 0.9) (layers "F.Cu" "F.Mask" "F.Paste") (roundrect_rratio 0.25))
    (pad "2" non_component rect (at 0.8 0) (size 0.6 0.6) (layers "F.Cu"))
    (model "${KICAD10_3DMODEL_DIR}/R_0603.step"
      (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
    (model
      (type extruded)
      (uuid "aa000000-0000-0000-0000-000000000001")
      (hide no)
      (overall_height 1.25)
      (body_pcb_gap 0.1)
      (layer "F.Fab")
      (material plastic)
      (color 0.2 0.3 0.4 0.9)
      (offset (xyz 0.1 -0.2 0.05))
      (scale (xyz 1 1 1))
      (rotate (xyz 0 0 15))
    )
  )
  (footprint "Cap_0402_V11"
    (layer "F.Cu")
    (pad "1" smd rect (at -0.5 0) (size 0.5 0.5) (layers "F.Cu"))
    (model
      (type extruded)
      (overall_height 0.6)
      (body_pcb_gap 0)
      (layer auto)
      (material matte)
      (color unspecified)
      (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0))
    )
  )
)"#;

const V11_PCB: &str = r#"(kicad_pcb
  (version 20261031)
  (generator "pcbnew")
  (generator_version "11.0")
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (2 "B.Cu" signal)
    (25 "Edge.Cuts" user)
    (49 "F.Fab" user)
  )
  (net 0 "")
  (net 1 "NET1")
  (footprint "TestLib:ExtrudedPart"
    (layer "F.Cu")
    (at 20 15 0)
    (uuid "bb000000-0000-0000-0000-000000000001")
    (pad "1" non_component rect (at -2 0) (size 1.0 0.8) (layers "F.Cu") (net 1 "NET1"))
    (model "part.step" (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))
    (model
      (type extruded)
      (uuid "bb000000-0000-0000-0000-000000000002")
      (hide no)
      (overall_height 2.5)
      (body_pcb_gap 0.15)
      (layer pad_bbox)
      (material metal)
      (color unspecified)
      (offset (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0))
    )
  )
  (zone
    (net 0)
    (net_name "")
    (layer "F.Cu")
    (uuid "bb000000-0000-0000-0000-000000000010")
    (hatch edge 0.5)
    (connect_pads (clearance 0))
    (min_thickness 0.25)
    (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
    (placement
      (enabled yes)
      (sheetname "Ch1")
      (link "cc000000-0000-0000-0000-000000000099"
        (placement yes)
        (routing yes)
        (connected_routing no)
        (other_items yes)
        (group_items no)
        (locked_items no)
        (anchor "bb000000-0000-0000-0000-000000000001")
      )
    )
    (polygon (pts (xy 5 5) (xy 35 5) (xy 35 25) (xy 5 25)))
  )
)"#;

#[test]
fn footprint_view_parses_kicad_footprint_lib_wrapper() {
    let views =
        FootprintView::parse_library(V11_FP_LIB, FootprintLimits::default()).expect("parse lib");
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].name().expect("fp0 name"), "Res_0603_V11");
    assert_eq!(views[1].name().expect("fp1 name"), "Cap_0402_V11");
    let single = FootprintView::parse(V11_FP_LIB, FootprintLimits::default()).expect("single");
    assert_eq!(single.name().expect("single name"), "Res_0603_V11");
}

#[test]
fn footprint_view_separates_file_and_extruded_models() {
    let views =
        FootprintView::parse_library(V11_FP_LIB, FootprintLimits::default()).expect("parse lib");
    let file_models: Vec<_> = views[0].models().collect::<Result<_, _>>().expect("models");
    let ext0: Vec<_> = views[0]
        .extruded_models()
        .collect::<Result<_, _>>()
        .expect("extruded0");
    let ext1: Vec<_> = views[1]
        .extruded_models()
        .collect::<Result<_, _>>()
        .expect("extruded1");

    assert_eq!(file_models.len(), 1);
    assert_eq!(file_models[0].path, "${KICAD10_3DMODEL_DIR}/R_0603.step");
    assert_eq!(ext0.len(), 1);
    assert_eq!(ext0[0].overall_height_mm, Some(1.25));
    assert_eq!(ext0[0].layer, PcbExtrudedLayer::Named("F.Fab".to_owned()));
    assert_eq!(ext0[0].color, Some([0.2, 0.3, 0.4, 0.9]));
    assert_eq!(ext1[0].layer, PcbExtrudedLayer::Auto);
    assert_eq!(ext1[0].color, None);
}

#[test]
fn pcb_view_parses_extruded_model_and_non_component_pad() {
    let view = PcbView::parse(V11_PCB, PcbLimits::default()).expect("parse v11 pcb");
    let pads: Vec<_> = view.pads().collect::<Result<_, _>>().expect("pads");
    let models: Vec<_> = view.models().collect::<Result<_, _>>().expect("models");
    let extruded: Vec<_> = view
        .extruded_models()
        .collect::<Result<_, _>>()
        .expect("extruded");

    assert_eq!(pads[0].kind, "non_component");
    assert_eq!(models[0].path, "part.step");
    assert_eq!(extruded.len(), 1);
    assert_eq!(extruded[0].overall_height_mm, Some(2.5));
    assert_eq!(extruded[0].body_pcb_gap_mm, Some(0.15));
    assert_eq!(extruded[0].layer, PcbExtrudedLayer::PadBbox);
    assert_eq!(extruded[0].material.as_deref(), Some("metal"));
}

#[test]
fn pcb_view_parses_linked_placement_rule_area() {
    let view = PcbView::parse(V11_PCB, PcbLimits::default()).expect("parse v11 pcb");
    let zones: Vec<_> = view.zones().collect::<Result<_, _>>().expect("zones");
    let placement = zones[0].placement.as_ref().expect("placement");
    let link = placement.link.as_ref().expect("link");

    assert!(placement.enabled);
    assert_eq!(placement.source_type, PcbZonePlacementSource::SheetName);
    assert_eq!(placement.source, "Ch1");
    assert_eq!(link.uuid, "cc000000-0000-0000-0000-000000000099");
    assert_eq!(link.placement, Some(true));
    assert_eq!(link.connected_routing, Some(false));
    assert_eq!(
        link.anchor.as_deref(),
        Some("bb000000-0000-0000-0000-000000000001")
    );
}
