//! Comprehensive regression tests for KiCad knockout text across FabView,
//! Gerber (`G36..G37` cut-ins), IPC-2581 (`<Cutout>`), and SVG (`evenodd`).

use std::path::PathBuf;

use kicad_monkey_fab::{
    AreaShape, CoordNm, FabArea, FabLayerItems, GerberOptions, KiCadFab, Placement2D, Ring2D,
    SvgOptions,
};

fn signed_area_2x(pts: &[CoordNm]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        sum += (a.x as f64) * (b.y as f64) - (b.x as f64) * (a.y as f64);
    }
    sum
}

/// Parse every `G36* ... G37*` region contour in a Gerber file into whole-nm point loops.
fn parse_gerber_regions(gerber: &str) -> Vec<Vec<CoordNm>> {
    let mut regions = Vec::new();
    let mut in_region = false;
    let mut cur: Vec<CoordNm> = Vec::new();
    let mut cx: i64 = 0;
    let mut cy: i64 = 0;
    for raw_line in gerber.lines() {
        let line = raw_line.trim();
        if line == "G36*" {
            in_region = true;
            cur.clear();
            continue;
        }
        if line == "G37*" {
            if cur.len() > 1 && cur.first() == cur.last() {
                cur.pop();
            }
            if cur.len() >= 3 {
                regions.push(std::mem::take(&mut cur));
            }
            in_region = false;
            continue;
        }
        if !in_region || !(line.ends_with("D01*") || line.ends_with("D02*")) {
            continue;
        }
        let body = &line[..line.len() - 4];
        let body = body
            .strip_prefix("G01*")
            .or_else(|| body.strip_prefix("G02*"))
            .or_else(|| body.strip_prefix("G03*"))
            .unwrap_or(body);
        if let Some(x_pos) = body.find('X') {
            let rest = &body[x_pos + 1..];
            let end = rest.find(['Y', 'I', 'J']).unwrap_or(rest.len());
            if let Ok(v) = rest[..end].parse::<i64>() {
                cx = v;
            }
        }
        if let Some(y_pos) = body.find('Y') {
            let rest = &body[y_pos + 1..];
            let end = rest.find(['I', 'J']).unwrap_or(rest.len());
            if let Ok(v) = rest[..end].parse::<i64>() {
                cy = v;
            }
        }
        cur.push(CoordNm::new(cx, cy));
    }
    regions
}

fn total_region_area_mm2(items: &FabLayerItems) -> f64 {
    let mut area_nm2 = 0.0_f64;
    for area in &items.areas {
        if let AreaShape::Region { outer, holes } = &area.shape {
            area_nm2 += signed_area_2x(&outer.points).abs() * 0.5;
            for h in holes {
                area_nm2 -= signed_area_2x(&h.points).abs() * 0.5;
            }
        }
    }
    area_nm2 / 1e12
}

fn board_header() -> &'static str {
    r#"(kicad_pcb
  (version 20241229)
  (generator "pcbnew")
  (generator_version "9.0")
  (general (thickness 1.6))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user "B.Silkscreen")
    (37 "F.SilkS" user "F.Silkscreen")
    (38 "B.Mask" user)
    (39 "F.Mask" user)
    (44 "Edge.Cuts" user)
  )
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (gr_rect (start 0 0) (end 80 40) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
"#
}

#[test]
fn stroke_font_knockout_angles_and_back_side_produce_holed_regions_and_islands() {
    let mut pcb = String::from(board_header());
    pcb.push_str(
        r#"
  (gr_text "4" (at 10 10 0) (layer "F.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3))))
  (gr_text "8" (at 22 10 45) (layer "F.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3))))
  (gr_text "C" (at 34 10 90) (layer "F.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3))))
  (gr_text "A" (at 46 10 180) (layer "F.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3))))
  (gr_text "B" (at 58 10 270) (layer "F.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3))))
  (gr_text "8" (at 15 28 0) (layer "B.SilkS" knockout)
    (effects (font (size 2 2) (thickness 0.3)) (justify mirror)))
)
"#,
    );

    let fab = KiCadFab::from_pcb_source(&pcb, "knockout_stroke").expect("parse pcb");
    let top = fab
        .view()
        .layers_items
        .get("TOPOVERLAY")
        .expect("TOPOVERLAY");
    // Knockout text must emit positive regions (not raw strokes).
    assert!(
        top.strokes.is_empty(),
        "knockout text must not emit raw strokes, got {}",
        top.strokes.len()
    );
    // "4", "8", "A", "B" have closed counters -> inner positive islands in addition to 5 outer hulls.
    assert!(
        top.areas.len() >= 9,
        "expected >= 9 regions (5 hulls + >=4 interior islands), got {}",
        top.areas.len()
    );
    let holed_count = top
        .areas
        .iter()
        .filter(|a| matches!(&a.shape, AreaShape::Region { holes, .. } if !holes.is_empty()))
        .count();
    assert_eq!(
        holed_count, 5,
        "all 5 knockout hulls should have carved glyph holes"
    );

    let bot = fab
        .view()
        .layers_items
        .get("BOTTOMOVERLAY")
        .expect("BOTTOMOVERLAY");
    assert!(
        bot.areas.len() >= 3,
        "back-side mirrored '8' should produce outer hull + 2 counter islands, got {}",
        bot.areas.len()
    );

    // Verify Gerber cut-in regions match FabView net positive area closely.
    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "knockout_stroke".to_owned(),
        ..GerberOptions::default()
    });
    let gto = gerbers
        .iter()
        .find(|g| g.key.as_deref() == Some("TOPOVERLAY"))
        .expect("TOPOVERLAY gerber");
    let gto_text = std::str::from_utf8(&gto.data).expect("utf-8 gerber");
    let gbr_regions = parse_gerber_regions(gto_text);
    assert_eq!(
        gbr_regions.len(),
        top.areas.len(),
        "every knockout region and counter island must emit a G36..G37 region"
    );
    let gbr_area_mm2: f64 = gbr_regions
        .iter()
        .map(|r| signed_area_2x(r).abs() * 0.5 / 1e12)
        .sum();
    let view_area_mm2 = total_region_area_mm2(top);
    assert!(
        (gbr_area_mm2 - view_area_mm2).abs() < 0.01,
        "Gerber cut-in area {gbr_area_mm2:.4} mm^2 != FabView area {view_area_mm2:.4} mm^2"
    );

    // Verify IPC-2581 emits <Cutout> elements for the holed knockout regions.
    let ipc = fab.to_ipc2581();
    let cutout_count = ipc.matches("<Cutout>").count();
    assert!(
        cutout_count >= 6,
        "expected >= 6 IPC-2581 <Cutout> elements (5 top + 1 bottom), got {cutout_count}"
    );

    // Verify SVG uses fill-rule="evenodd" for holed regions.
    let svgs = fab.to_layer_svgs(&SvgOptions::default());
    let top_svg = svgs
        .iter()
        .find(|s| s.key.as_deref() == Some("TOPOVERLAY"))
        .expect("TOPOVERLAY svg");
    let top_svg_text = std::str::from_utf8(&top_svg.data).expect("utf-8 svg");
    assert!(
        top_svg_text.contains("fill-rule=\"evenodd\""),
        "TOPOVERLAY SVG missing fill-rule=\"evenodd\" for holed knockout regions"
    );
}

#[test]
fn solid_rect_zone_and_thick_stroke_punch_through_with_knockout_text() {
    // Models the real-world KiCad workaround where a designer draws a larger
    // solid filled gr_rect, an un-carved filled zone, or a thick silkscreen
    // stroke and places knockout text on top of it.
    let mut pcb = String::from(board_header());
    pcb.push_str(
        r#"
  (gr_rect (start 5 5) (end 25 25) (stroke (width 0) (type solid)) (fill solid) (layer "F.SilkS"))
  (gr_text "0" (at 15 15 0) (layer "F.SilkS" knockout)
    (effects (font (size 4 4) (thickness 0.6))))

  (zone (net 0) (net_name "") (layer "F.SilkS") (hatch edge 0.5)
    (polygon (pts (xy 30 5) (xy 50 5) (xy 50 25) (xy 30 25)))
    (filled_polygon (layer "F.SilkS") (pts (xy 30 5) (xy 50 5) (xy 50 25) (xy 30 25))))
  (gr_text "C" (at 40 15 0) (layer "F.SilkS" knockout)
    (effects (font (size 4 4) (thickness 0.6))))

  (gr_line (start 55 15) (end 75 15) (stroke (width 8) (type solid)) (layer "F.SilkS"))
  (gr_text "1" (at 65 15 0) (layer "F.SilkS" knockout)
    (effects (font (size 4 4) (thickness 0.6))))
)
"#,
    );

    let fab = KiCadFab::from_pcb_source(&pcb, "solid_punch_through").expect("parse pcb");
    let top = fab
        .view()
        .layers_items
        .get("TOPOVERLAY")
        .expect("TOPOVERLAY");

    // Thick gr_line overlapping knockout "1" must be converted to a punched FabArea, not left as an uncut stroke.
    assert!(
        top.strokes.is_empty(),
        "overlapping thick silkscreen stroke must be punched through, got {} raw strokes",
        top.strokes.len()
    );

    // Every underlying solid (20x20 rect = 400 mm^2, 20x20 zone = 400 mm^2, thick 20x8 line) must
    // have a hole punched through it by the knockout glyph!
    let punched_solids = top
        .areas
        .iter()
        .filter(|a| {
            matches!(&a.shape, AreaShape::Region { outer, holes }
                if !holes.is_empty() && signed_area_2x(&outer.points).abs() * 0.5 / 1e12 > 100.0)
        })
        .count();
    assert_eq!(
        punched_solids, 3,
        "expected all 3 large solid fills (gr_rect, zone, thick gr_line) to have punched glyph holes, got {punched_solids}"
    );

    // The counter inside "0" must survive as a positive island!
    let has_small_counter_island = top.areas.iter().any(|a| {
        matches!(&a.shape, AreaShape::Region { outer, holes }
            if holes.is_empty()
                && (0.2..10.0).contains(&(signed_area_2x(&outer.points).abs() * 0.5 / 1e12)))
    });
    assert!(
        has_small_counter_island,
        "knockout '0' interior counter island must remain positive"
    );

    // Gerber export must contain cut-ins matching FabView total area.
    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "solid_punch_through".to_owned(),
        ..GerberOptions::default()
    });
    let gto = gerbers
        .iter()
        .find(|g| g.key.as_deref() == Some("TOPOVERLAY"))
        .expect("TOPOVERLAY gerber");
    let gbr_regions = parse_gerber_regions(std::str::from_utf8(&gto.data).expect("utf-8"));
    let gbr_area: f64 = gbr_regions
        .iter()
        .map(|r| signed_area_2x(r).abs() * 0.5 / 1e12)
        .sum();
    let view_area = total_region_area_mm2(top);
    assert!(
        (gbr_area - view_area).abs() < 0.02,
        "Gerber punched area {gbr_area:.4} mm^2 != FabView area {view_area:.4} mm^2"
    );
}

#[test]
fn truetype_render_cache_slit_connected_and_footprint_property_dedup() {
    // Synthetic square glyph with a slit-connected square counter hole in render_cache,
    // plus a footprint that has BOTH graphical property "Reference" and legacy fp_text reference.
    let mut pcb = String::from(board_header());
    pcb.push_str(
        r#"
  (gr_text "0" (at 20 20 0) (layer "F.SilkS" knockout)
    (effects (font (face "Liberation Sans") (size 4 4) (thickness 0.4)))
    (render_cache "0" 0
      (polygon
        (pts
          (xy 18 18) (xy 22 18) (xy 22 22) (xy 18 22) (xy 18 20)
          (xy 19 20) (xy 19 21) (xy 21 21) (xy 21 19) (xy 19 19) (xy 19 20) (xy 18 20)))))
  (footprint "Test:FP"
    (layer "F.Cu")
    (at 50 20)
    (property "Reference" "U1" (at 0 0 0) (layer "F.SilkS" knockout)
      (effects (font (size 1.5 1.5) (thickness 0.25))))
    (fp_text reference "U1" (at 0 0 0) (layer "F.SilkS" knockout)
      (effects (font (size 1.5 1.5) (thickness 0.25))))
  )
)
"#,
    );

    let fab = KiCadFab::from_pcb_source(&pcb, "tt_and_dedup").expect("parse pcb");
    let top = fab
        .view()
        .layers_items
        .get("TOPOVERLAY")
        .expect("TOPOVERLAY");

    // Slit-connected "0" (4x4 outer ring with 2x2 inner square) produces:
    //  1) hull \ glyph -> 1 holed region (hull with 4x4 hole)
    //  2) inner 2x2 counter square -> 1 positive island (4.0 mm^2)
    let has_2x2_island = top.areas.iter().any(|a| {
        matches!(&a.shape, AreaShape::Region { outer, holes }
            if holes.is_empty()
                && (signed_area_2x(&outer.points).abs() * 0.5 / 1e12 - 4.0).abs() < 0.05)
    });
    assert!(
        has_2x2_island,
        "slit-connected TrueType '0' counter must resolve into a 4.0 mm^2 positive island"
    );

    // Footprint U1 must emit knockout ONCE (property "Reference" wins, legacy fp_text reference skipped).
    let u1_id = fab
        .view()
        .components
        .iter()
        .find(|c| c.designator == "U1")
        .map(|c| c.id.as_str())
        .expect("component U1");
    let u1_areas: Vec<&FabArea> = top
        .areas
        .iter()
        .filter(|a| a.component.as_deref() == Some(u1_id))
        .collect();
    assert_eq!(
        u1_areas.len(),
        1,
        "primary-field dedup must prevent double emission of U1 knockout (got {})",
        u1_areas.len()
    );
}

#[test]
fn gerber_join_region_holes_handles_same_y_multi_holes() {
    // Two side-by-side rectangular holes sharing exact same Y coordinates inside a 20x10 mm outer rect.
    // Expected net area = 200 - (4*4 + 4*4) = 168 mm^2.
    let mut pcb = String::from(board_header());
    pcb.push_str(
        r#"
  (gr_rect (start 10 10) (end 30 20) (stroke (width 0) (type solid)) (fill solid) (layer "F.SilkS"))
  (gr_text "I" (at 15 15 0) (layer "F.SilkS" knockout)
    (effects (font (face "Liberation Sans") (size 4 4) (thickness 0.3)))
    (render_cache "I" 0
      (polygon (pts (xy 13 13) (xy 17 13) (xy 17 17) (xy 13 17)))))
  (gr_text "I" (at 25 15 0) (layer "F.SilkS" knockout)
    (effects (font (face "Liberation Sans") (size 4 4) (thickness 0.3)))
    (render_cache "I" 0
      (polygon (pts (xy 23 13) (xy 27 13) (xy 27 17) (xy 23 17)))))
)
"#,
    );

    let fab = KiCadFab::from_pcb_source(&pcb, "same_y_holes").expect("parse pcb");
    let top = fab
        .view()
        .layers_items
        .get("TOPOVERLAY")
        .expect("TOPOVERLAY");
    let two_hole_region = top
        .areas
        .iter()
        .find(|a| matches!(&a.shape, AreaShape::Region { holes, .. } if holes.len() == 2))
        .expect("outer 20x10 rect should have exactly 2 holes sharing the same Y coordinates");
    let expected_area_mm2 = match &two_hole_region.shape {
        AreaShape::Region { outer, holes } => {
            let mut a = signed_area_2x(&outer.points).abs() * 0.5;
            for h in holes {
                a -= signed_area_2x(&h.points).abs() * 0.5;
            }
            a / 1e12
        }
        _ => unreachable!(),
    };
    assert!(
        (expected_area_mm2 - 168.0).abs() < 0.05,
        "expected 168.0 mm^2 for 20x10 minus two 4x4 holes, got {expected_area_mm2:.4}"
    );

    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "same_y_holes".to_owned(),
        ..GerberOptions::default()
    });
    let gto = gerbers
        .iter()
        .find(|g| g.key.as_deref() == Some("TOPOVERLAY"))
        .expect("TOPOVERLAY gerber");
    let gbr_regions = parse_gerber_regions(std::str::from_utf8(&gto.data).expect("utf-8"));
    let largest_gbr_area = gbr_regions
        .iter()
        .map(|r| signed_area_2x(r).abs() * 0.5 / 1e12)
        .fold(0.0_f64, f64::max);
    assert!(
        (largest_gbr_area - 168.0).abs() < 0.05,
        "Gerber cut-in with two same-Y holes produced {largest_gbr_area:.4} mm^2, expected 168.0"
    );

    // Silence unused imports if Ring2D / Placement2D aren't referenced directly.
    let _ = (Ring2D::from_points_oriented, Placement2D::identity);
}

#[test]
fn taillight_c_corpus_oracle_matches_kicad_cli_knockout_regions() {
    let Ok(corpus) = std::env::var("WN_TEST_CORPUS") else {
        return;
    };
    let pcb_path = PathBuf::from(corpus)
        .join("kicad")
        .join("real_world")
        .join("taillight_C")
        .join("input")
        .join("11-10045__taillight__C.kicad_pcb");
    if !pcb_path.exists() {
        return;
    }

    let fab = KiCadFab::from_pcb_file(&pcb_path).expect("load taillight_C");
    let top = fab
        .view()
        .layers_items
        .get("TOPOVERLAY")
        .expect("TOPOVERLAY");
    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "taillight_C".to_owned(),
        ..GerberOptions::default()
    });
    let gto = gerbers
        .iter()
        .find(|g| g.key.as_deref() == Some("TOPOVERLAY"))
        .expect("TOPOVERLAY gerber");
    let gbr_regions = parse_gerber_regions(std::str::from_utf8(&gto.data).expect("utf-8"));
    // kicad-cli 10.0.8 emits 46 G36..G37 regions on taillight_C F.SilkS:
    // the pre-carved silkscreen zones plus 1, 2, 3, 4 (+ counter island), C, and LED +.
    assert_eq!(
        gbr_regions.len(),
        46,
        "taillight_C F.SilkS Gerber region count must match kicad-cli 10.0.8 (46)"
    );
    let holed_knockouts = top
        .areas
        .iter()
        .filter(|a| matches!(&a.shape, AreaShape::Region { holes, .. } if !holes.is_empty()))
        .count();
    assert!(
        holed_knockouts >= 6,
        "taillight_C F.SilkS must have >= 6 holed knockout regions (1,2,3,4,C,+), got {holed_knockouts}"
    );
    let ipc = fab.to_ipc2581();
    assert!(
        ipc.matches("<Cutout>").count() >= 10,
        "taillight_C IPC-2581 must emit >= 10 <Cutout> elements (1,2,3,4,C + 5 LED +)"
    );
}

fn segments_properly_cross(a: CoordNm, b: CoordNm, c: CoordNm, d: CoordNm) -> bool {
    let orient = |p: CoordNm, q: CoordNm, r: CoordNm| -> i128 {
        i128::from(q.x - p.x) * i128::from(r.y - p.y)
            - i128::from(q.y - p.y) * i128::from(r.x - p.x)
    };
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);
    ((o1 > 0 && o2 < 0) || (o1 < 0 && o2 > 0)) && ((o3 > 0 && o4 < 0) || (o3 < 0 && o4 > 0))
}

#[test]
fn gerber_cut_in_shared_apex_vertex_and_same_winding_multicontour_cache() {
    // Reproduces two review regressions:
    // 1) Hole 1 lies below y=10 with top-right apex (30,10); Hole 2 is to its left with
    //    rightmost vertex (20,10). The cut-in from Hole 2 must splice on the upward/west side
    //    of Hole 1 without crossing Hole 1's bridge or edges.
    // 2) Multi-contour render_cache where outer and hole have the SAME winding must still
    //    preserve the inner counter island.
    let mut pcb = String::from(board_header());
    pcb.push_str(
        r#"
  (gr_rect (start 0 0) (end 40 20) (stroke (width 0) (type solid)) (fill solid) (layer "F.SilkS"))
  (gr_text "A" (at 28 12 0) (layer "F.SilkS" knockout)
    (effects (font (face "Liberation Sans") (size 3 3) (thickness 0.3)))
    (render_cache "A" 0
      (polygon (pts (xy 26 14) (xy 30 10) (xy 29 14)))))
  (gr_text "B" (at 18 10 0) (layer "F.SilkS" knockout)
    (effects (font (face "Liberation Sans") (size 3 3) (thickness 0.3)))
    (render_cache "B" 0
      (polygon (pts (xy 16 12) (xy 16 8) (xy 20 10)))))
  (gr_text "O" (at 60 20 0) (layer "F.SilkS" knockout)
    (effects (font (face "Liberation Sans") (size 4 4) (thickness 0.3)))
    (render_cache "O" 0
      (polygon
        (pts (xy 58 18) (xy 62 18) (xy 62 22) (xy 58 22))
        (pts (xy 59 19) (xy 61 19) (xy 61 21) (xy 59 21)))))
)
"#,
    );

    let fab = KiCadFab::from_pcb_source(&pcb, "review_regressions").expect("parse pcb");
    let top = fab
        .view()
        .layers_items
        .get("TOPOVERLAY")
        .expect("TOPOVERLAY");

    // Same-winding multi-contour "O" (4x4 outer, 2x2 inner) must keep its 4.0 mm^2 inner counter island.
    let has_o_island = top.areas.iter().any(|a| {
        matches!(&a.shape, AreaShape::Region { outer, holes }
            if holes.is_empty()
                && (signed_area_2x(&outer.points).abs() * 0.5 / 1e12 - 4.0).abs() < 0.05)
    });
    assert!(
        has_o_island,
        "same-winding multi-contour render_cache 'O' must preserve its 4.0 mm^2 inner island"
    );

    // Gerber contour for the 40x20 rect with shared-apex triangle holes must have zero proper crossings
    // and exact net area (800 - 6 - 8 = 786 mm^2).
    let gerbers = fab.to_gerbers(&GerberOptions {
        stem: "review_regressions".to_owned(),
        ..GerberOptions::default()
    });
    let gto = gerbers
        .iter()
        .find(|g| g.key.as_deref() == Some("TOPOVERLAY"))
        .expect("TOPOVERLAY gerber");
    let gbr_regions = parse_gerber_regions(std::str::from_utf8(&gto.data).expect("utf-8"));
    let rect_contour = gbr_regions
        .iter()
        .max_by(|a, b| signed_area_2x(a).abs().total_cmp(&signed_area_2x(b).abs()))
        .expect("40x20 punched rect contour");
    let area_mm2 = signed_area_2x(rect_contour).abs() * 0.5 / 1e12;
    assert!(
        (area_mm2 - 786.0).abs() < 0.05,
        "expected 786.0 mm^2 for 40x20 minus two triangle holes, got {area_mm2:.4}"
    );
    let m = rect_contour.len();
    for i in 0..m {
        for j in (i + 2)..m {
            if i == 0 && j == m - 1 {
                continue;
            }
            assert!(
                !segments_properly_cross(
                    rect_contour[i],
                    rect_contour[(i + 1) % m],
                    rect_contour[j],
                    rect_contour[(j + 1) % m],
                ),
                "Gerber cut-in contour has self-crossing edges {i} and {j}"
            );
        }
    }
    // Check shared apex (30, -10) mm in +Y-up nm: no interleaved vertex cycle around (30_000_000, -10_000_000).
    let apex = CoordNm::new(30_000_000, -10_000_000);
    let visits: Vec<usize> = rect_contour
        .iter()
        .enumerate()
        .filter_map(|(idx, &p)| (p == apex).then_some(idx))
        .collect();
    assert!(
        !visits.is_empty(),
        "expected shared apex (30, -10) mm in punched Gerber contour"
    );
    for &idx in &visits {
        let prev = rect_contour[(idx + m - 1) % m];
        let next = rect_contour[(idx + 1) % m];
        // The bad self-crossing splice pairs (-X bridge from Hole 2, prev=(20,-10)) with Hole 1's right edge (29,-14).
        assert!(
            !(prev.x == 20_000_000 && next.x == 29_000_000),
            "Hole 2 cut-in spliced on the wrong (self-crossing) side of shared apex (30,-10)!"
        );
    }
}

#[test]
fn stale_render_cache_falls_back_and_micro_step_preserves_knockout_holes() {
    let mut pcb = String::from(board_header());
    pcb.push_str(
        r#"
  (gr_text "8" (at 20 20 0) (layer "F.Cu" knockout)
    (effects (font (face "Liberation Sans") (size 3 3) (thickness 0.3)))
    (render_cache "STALE_TEXT" 0
      (polygon (pts (xy 18 18) (xy 22 18) (xy 22 22) (xy 18 22)))))
)
"#,
    );

    let fab = KiCadFab::from_pcb_source(&pcb, "stale_and_step").expect("parse pcb");
    let top_cu = fab.view().layers_items.get("TOP").expect("TOP");
    // Stale render_cache must fall back to stroke font '8', producing hull + 2 inner counter islands.
    assert!(
        top_cu.areas.len() >= 3,
        "stale render_cache '8' must fall back to stroke font (hull + 2 islands), got {}",
        top_cu.areas.len()
    );
    // Micro-STEP layer export must emit FACE_BOUND inner loops for the holed knockout hull.
    let step = kicad_monkey_fab::write_layer_step(
        fab.view(),
        &kicad_monkey_fab::LayerStepOptions {
            layer: "F.Cu".to_owned(),
            thickness_mm: 0.035,
            ..kicad_monkey_fab::LayerStepOptions::default()
        },
    );
    assert!(
        step.step_text.contains("FACE_BOUND("),
        "write_layer_step must preserve AreaShape::Region holes as FACE_BOUND inner loops"
    );
}
