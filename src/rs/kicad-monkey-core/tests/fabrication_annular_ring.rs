use kicad_monkey_core::{PcbAnnularRingStats, PcbFamily, PcbLimits, PcbSelection, PcbView};

fn stats(body: &str) -> PcbAnnularRingStats {
    let source = format!("(kicad_pcb {body})");
    let view = PcbView::parse_selected(
        &source,
        PcbLimits::default(),
        PcbSelection::only(PcbFamily::Pads).with(PcbFamily::Vias),
    )
    .unwrap();
    let result = view.annular_ring_stats().unwrap();
    assert_eq!(view.source(), source);
    result
}

#[test]
fn annular_ring_observes_round_oval_and_via_dimensions_without_pose_correction() {
    let result = stats(
        r#"(footprint "X" (layer "B.Cu") (at 5 8 37)
      (pad "1" thru_hole circle (size 2 2) (drill .8))
      (pad "2" thru_hole oval (at 0 0 90) (size 3 2) (drill oval 2 1.6 (offset .3 .4))))
      (via (size .7) (drill .5))"#,
    );
    assert_eq!(result.minimum_mm, Some(0.1));
    assert_eq!(result.sample_count, 3);
}

#[test]
fn annular_ring_excludes_npth_smd_negative_helper_and_unusable_dimensions() {
    let result = stats(
        r#"(footprint "X"
      (pad "1" smd rect (size 2 2) (drill .5))
      (pad "2" np_thru_hole circle (size 2 2) (drill .5))
      (pad "3" thru_hole circle (size .1 .1) (drill 1))
      (pad "4" thru_hole circle (size 2 2))
      (pad "5" thru_hole circle (size 0 2) (drill .5))
      (pad "6" thru_hole circle (size 2 2) (drill 0)))
      (via (size 0) (drill .2)) (via (size .5) (drill 0))
      (via (size .1) (drill .2))"#,
    );
    assert_eq!(result, PcbAnnularRingStats::default());
}

#[test]
fn annular_ring_retains_zero_and_distinguishes_no_samples() {
    assert_eq!(stats(""), PcbAnnularRingStats::default());
    let result = stats(
        r#"(footprint "X"
      (pad "1" thru_hole circle (size 1 1) (drill 1)))
      (via (size .4) (drill .4))"#,
    );
    assert_eq!(result.minimum_mm, Some(0.0));
    assert_eq!(result.sample_count, 2);
}

#[test]
fn annular_ring_rounds_decimal_binary_boundaries_and_rejects_negative_before_rounding() {
    for (size, expected) in [
        ("1.000001", 0.0),
        (".600001", 0.150001),
        (".600003", 0.150001),
    ] {
        let drill = if size.starts_with('1') { "1" } else { ".3" };
        let result = stats(&format!("(via (size {size}) (drill {drill}))"));
        assert_eq!(result.minimum_mm, Some(expected));
        assert_eq!(result.sample_count, 1);
    }
    assert_eq!(
        stats("(via (size .999999999999) (drill 1))"),
        PcbAnnularRingStats::default()
    );
}

#[test]
fn annular_ring_requires_both_families_and_preserves_reader_errors_and_limits() {
    for selection in [
        PcbSelection::none(),
        PcbSelection::only(PcbFamily::Pads),
        PcbSelection::only(PcbFamily::Vias),
    ] {
        let view = PcbView::parse_selected("(kicad_pcb)", PcbLimits::default(), selection).unwrap();
        assert!(view.annular_ring_stats().is_err());
    }
    for source in [
        "(kicad_pcb (via (size nope) (drill .2)))",
        r#"(kicad_pcb (footprint "X" (pad "1" thru_hole circle (size 1 1) (drill nope))))"#,
    ] {
        let view = PcbView::parse(source, PcbLimits::default()).unwrap();
        assert!(view.annular_ring_stats().is_err());
    }
}
