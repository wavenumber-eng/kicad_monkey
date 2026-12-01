use kicad_monkey_core::{PcbLimits, PcbView};
fn source(declaration: &str) -> String {
    format!(
        "(kicad_pcb (zone (layer \"F.Cu\") {declaration} (polygon (pts (xy 0 0)(xy 1 0)(xy 1 1)))))"
    )
}
#[test]
fn every_keepout_declaration_is_strict_before_ordered_update() {
    for row in [
        "(tracks)",
        "(tracks allowed extra)",
        "(tracks \"allowed\")",
        "(tracks invalid)",
        "(tracks 1)",
        "(tracks (allowed))",
        "(unknown allowed)",
        "tracks",
        "(tracks invalid)(tracks allowed)",
        "(tracks allowed)(tracks invalid)",
        "(\"tracks\" allowed)",
    ] {
        let raw = source(&format!("(keepout {row})"));
        let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
        assert!(view.zones().next().unwrap().is_err(), "{row}");
    }
}
#[test]
fn ordered_keepout_defaults_and_updates_follow_source_stanzas() {
    let raw = source(
        "(keepout (tracks allowed)(tracks not_allowed)(pads not_allowed))(keepout (tracks allowed))",
    );
    let before = raw.clone();
    let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
    let zone = view.zones().next().unwrap().unwrap();
    let keepout = zone.keepout.unwrap();
    assert_eq!(
        (&*keepout.tracks, &*keepout.pads, &*keepout.footprints),
        ("allowed", "allowed", "allowed")
    );
    assert_eq!(
        (&*keepout.vias, &*keepout.copperpour),
        ("not_allowed", "not_allowed")
    );
    assert!(keepout.has_tracks);
    assert!(!keepout.has_pads && !keepout.has_footprints);
    assert_eq!(raw, before);
}

#[test]
fn placement_enabled_is_strict_and_selector_updates_are_ordered() {
    for row in [
        "(enabled)",
        "(enabled no extra)",
        "(enabled \"no\")",
        "(enabled true)",
        "(enabled invalid)(enabled no)",
        "(sheetname \"S\" extra)",
        "(group 1)",
        "(unknown \"G\")",
    ] {
        let raw = source(&format!("(keepout)(placement {row})"));
        let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
        assert!(view.zones().next().unwrap().is_err(), "{row}");
    }
    let raw =
        source("(keepout)(placement(enabled yes)(enabled no)(sheetname \"S\")(group \" G \"))");
    let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
    let p = view.zones().next().unwrap().unwrap().placement.unwrap();
    assert!(p.has_enabled);
    assert!(!p.enabled);
    assert_eq!(p.source, " G ");
    assert_eq!(p.source_type.as_str(), "group");
    let raw = source("(keepout)(placement(group \"\"))");
    let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
    assert!(
        !view
            .zones()
            .next()
            .unwrap()
            .unwrap()
            .placement
            .unwrap()
            .has_enabled
    );
}

#[test]
fn actual_connect_pads_modes_and_clearance_are_strict_and_ordered() {
    for row in [
        "(connect_pads \"no\")",
        "(connect_pads invalid)",
        "(connect_pads(clearance))",
        "(connect_pads(clearance 0 extra))",
        "(connect_pads(clearance \"0\"))",
        "(connect_pads(clearance nan))",
        "(connect_pads(unknown 0))",
        "(connect_pads invalid no)",
        "(connect_pads(clearance invalid)(clearance 0))",
    ] {
        let raw = source(row);
        let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
        assert!(view.zones().next().unwrap().is_err(), "{row}");
    }
    let raw =
        source("(connect_pads no(clearance .2)yes(clearance 0))(connect_pads thru_hole_only)");
    let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
    let zone = view.zones().next().unwrap().unwrap();
    assert_eq!(zone.connect_pads_mode.as_deref(), Some("thru_hole_only"));
    assert_eq!(zone.connect_pads_clearance, 0.);
    let raw = source("(connect_pads(clearance 0))");
    let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
    assert_eq!(
        view.zones().next().unwrap().unwrap().connect_pads_mode,
        None
    );
}

#[test]
fn actual_filled_island_maybe_absent_bool_grammar_is_preserved() {
    for (form, expected) in [
        ("", false),
        ("(island)", true),
        ("(island yes)", true),
        ("(island no)", false),
        ("(island true)", true),
        ("(island false)", false),
    ] {
        let raw = source(&format!(
            "(filled_polygon(layer \"F.Cu\"){form}(pts(xy 0 0)(xy 1 0)(xy 1 1)))"
        ));
        let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
        assert_eq!(
            view.zones().next().unwrap().unwrap().filled_polygons[0].island,
            expected
        );
    }
    for form in [
        "(island \"no\")",
        "(island no extra)",
        "(island invalid)",
        "(island 0)",
        "(island (no))",
        "(island)(island no)",
    ] {
        let raw = source(&format!(
            "(filled_polygon(layer \"F.Cu\"){form}(pts(xy 0 0)(xy 1 0)(xy 1 1)))"
        ));
        let view = PcbView::parse(&raw, PcbLimits::default()).unwrap();
        assert!(view.zones().next().unwrap().is_err(), "{form}");
    }
}
