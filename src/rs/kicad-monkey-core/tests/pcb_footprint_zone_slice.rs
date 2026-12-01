use kicad_monkey_core::{
    FootprintLimits, FootprintView, PcbFamily, PcbLimits, PcbSelection, PcbView,
};

const ZONE: &str = r#"(zone (net 0) (net_name "") (layer "B.Cu") (uuid "bbbbbbbb-0000-4000-8000-000000000001")
      (name "fp_keep") (hatch edge 0.5)
      (keepout (tracks not_allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints allowed))
      (placement (enabled no) (sheetname ""))
      (polygon (pts (xy 21 9) (xy 21 7) (xy 22 7) (xy 22 9))))"#;

fn board() -> String {
    format!(
        r#"(kicad_pcb
  (footprint "Demo:One" (layer "F.Cu") (at 10 10 0)
    (pad "1" smd rect (at 0 0) (size 0.8 1.2) (layers "F.Cu")))
  (footprint "Demo:Two" (layer "B.Cu") (at 20 10 90)
    (pad "1" smd rect (at 0 0) (size 0.8 1.2) (layers "B.Cu"))
    {ZONE})
  (zone (net 0) (net_name "") (layer "F.Cu") (hatch edge 0.5)
    (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
    (placement (enabled yes) (sheetname "/A/"))
    (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 0 1)))))"#
    )
}

#[test]
fn footprint_zones_are_read_with_their_owner() {
    let source = board();
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    let counts = view.counts();
    assert_eq!((counts.zones, counts.footprint_zones), (1, 1));
    let zones = view
        .footprint_zones()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(zones.len(), 1);
    assert_eq!(zones[0].footprint_index, 1);
    let zone = &zones[0].zone;
    assert_eq!(zone.name.as_deref(), Some("fp_keep"));
    assert_eq!(zone.layers, ["B.Cu"]);
    assert_eq!(zone.keepout.as_ref().unwrap().tracks, "not_allowed");
    // Stored in board coordinates.
    assert_eq!(zone.polygons[0].points[0].x, 21.0);
    // The board's own zones are unchanged.
    let board_zones = view.zones().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(board_zones.len(), 1);
    assert_eq!(board_zones[0].placement.as_ref().unwrap().source, "/A/");

    // Not selected: not read, not counted.
    let zones_only = PcbView::parse_selected(
        &source,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::Zones),
    )
    .unwrap();
    assert_eq!(zones_only.counts().footprint_zones, 0);
    assert_eq!(zones_only.footprint_zones().count(), 0);
    let footprint_zones = PcbView::parse_selected(
        &source,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::FootprintZones),
    )
    .unwrap();
    assert_eq!(footprint_zones.footprint_zones().count(), 1);
    assert_eq!(footprint_zones.counts().zones, 0);
}

#[test]
fn standalone_footprint_zones_are_read() {
    let source = format!(
        r#"(footprint "Demo:Two" (version 20241229) (layer "F.Cu")
    (pad "1" smd rect (at 0 0) (size 0.8 1.2) (layers "F.Cu"))
    {})"#,
        ZONE.replace("B.Cu", "F.Cu")
    );
    let view = FootprintView::parse(&source, FootprintLimits::default()).unwrap();
    let zones = view.zones().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(zones.len(), 1);
    assert_eq!(zones[0].layers, ["F.Cu"]);
    assert!(zones[0].keepout.is_some());
}
