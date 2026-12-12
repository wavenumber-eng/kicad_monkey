use super::*;

const SAMPLE_PCB: &str = r#"(kicad_pcb
  (version 20241229)
  (generator "pcbnew")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
  (footprint "Resistor_SMD:R_0603"
(layer "F.Cu")
(uuid "11111111-1111-1111-1111-111111111111")
(at 100 50 90)
(component_classes (class "POWER"))
(property "Reference" "R1" (at 0 -1.5 90) (layer "F.SilkS") (uuid "aaa") (effects (font (size 1 1) (thickness 0.15))) (render_cache "R1" 90 (polygon (pts (xy 100 48) (xy 101 48) (xy 101 49)))))
(property "Value" "10k" (at 0 1.5 90) (layer "F.Fab") (uuid "bbb") (effects (font (size 1 1) (thickness 0.15))))
(fp_line (start -1 -0.5) (end 1 -0.5) (layer "F.SilkS") (stroke (width 0.12) (type solid)) (uuid "ccc"))
(pad "1" smd rect (at -0.75 0 90) (size 0.8 0.9) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (uuid "ddd"))
(pad "2" smd rect (at 0.75 0 90) (size 0.8 0.9) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "GND") (uuid "eee"))
  )
  (footprint "Resistor_SMD:R_0603"
(layer "B.Cu")
(uuid "22222222-2222-2222-2222-222222222222")
(at 120 60 180)
(property "Reference" "R2" (at 0 1.5 0) (layer "B.SilkS") (uuid "fff") (effects (font (size 1 1) (thickness 0.15)) (justify mirror)) (render_cache "R2" 0 (polygon (pts (xy 120 61) (xy 121 61) (xy 121 62)))))
(property "Value" "4.7k" (at 0 -1.5 0) (layer "B.Fab") (uuid "ggg") (effects (font (size 1 1) (thickness 0.15)) (justify mirror)))
(fp_line (start -1 0.5) (end 1 0.5) (layer "B.SilkS") (stroke (width 0.12) (type solid)) (uuid "hhh"))
(pad "1" smd rect (at -0.75 0 180) (size 0.8 0.9) (layers "B.Cu" "B.Paste" "B.Mask") (net 2 "GND") (uuid "iii"))
(pad "2" smd rect (at 0.75 0 180) (size 0.8 0.9) (layers "B.Cu" "B.Paste" "B.Mask") (net 3 "OUT") (uuid "jjj"))
  )
)"#;

#[test]
fn unrotates_unflips_and_strips_render_cache_so_front_and_back_deduplicate() {
    let extracted = extract_pcb_footprints(SAMPLE_PCB, 1024 * 1024).unwrap();
    assert_eq!(extracted.footprints.len(), 1);
    let fp = &extracted.footprints[0];
    assert_eq!(fp.name, "R_0603");
    assert!(fp.kicad_mod.contains("(layer \"F.Cu\")"));
    assert!(!fp.kicad_mod.contains("render_cache"));
    assert!(!fp.kicad_mod.contains("component_classes"));
    assert!(!fp.kicad_mod.contains("(net "));
    assert!(!fp.kicad_mod.contains("(uuid "));
    assert!(!fp.kicad_mod.contains("B.Cu"));
    assert!(!fp.kicad_mod.contains("mirror"));
    let view = FootprintView::parse(&fp.kicad_mod, FootprintLimits::default()).unwrap();
    assert_eq!(view.name().unwrap(), "R_0603");
    assert_eq!(view.pad_count(), 2);
}

#[test]
fn transforms_board_absolute_footprint_zones_to_local_and_avoids_disambiguation_collision() {
    let pcb = r#"(kicad_pcb
  (version 20241229)
  (generator "pcbnew")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
  (footprint "Keepout_FP"
(layer "F.Cu")
(at 100 50 90)
(zone (net 1) (net_name "GND") (layer "F.Cu") (uuid "z1")
  (polygon (pts (xy 100 49) (xy 101 49) (xy 101 50) (xy 100 50)))
  (filled_polygon (layer "F.Cu") (pts (xy 100 49) (xy 101 49) (xy 101 50)))
)
  )
  (footprint "Keepout_FP"
(layer "F.Cu")
(at 20 10 0)
(pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu"))
  )
  (footprint "Keepout_FP__2"
(layer "F.Cu")
(at 30 10 0)
(pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu"))
  )
)"#;
    let extracted = extract_pcb_footprints(pcb, 1024 * 1024).unwrap();
    let names: Vec<_> = extracted
        .footprints
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["Keepout_FP", "Keepout_FP__2", "Keepout_FP__2__2"]
    );
    let z_fp = &extracted.footprints[0].kicad_mod;
    assert!(!z_fp.contains("filled_polygon"));
    assert!(!z_fp.contains("100"));
    assert!(
        z_fp.contains("(xy 1 0)"),
        "zone point (100,49) at (100,50,90) should map to (1,0), got:\n{z_fp}"
    );
}

#[test]
fn mirrors_fp_ellipse_arc_start_and_end_angles_on_back_copper_unflip() {
    let pcb = r#"(kicad_pcb
  (version 20260101)
  (generator "pcbnew")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
  (footprint "EllipseArc_FP"
(layer "B.Cu")
(at 50 50 0)
(fp_ellipse_arc
  (center 1 2)
  (radius 3 1.5)
  (rotation_angle 30)
  (start_angle 10)
  (end_angle 90)
  (stroke (width 0.12) (type solid))
  (layer "B.SilkS")
)
(pad "1" smd rect (at 0 0) (size 1 1) (layers "B.Cu"))
  )
)"#;
    let extracted = extract_pcb_footprints(pcb, 1024 * 1024).unwrap();
    assert_eq!(extracted.footprints.len(), 1);
    let fp = &extracted.footprints[0].kicad_mod;
    assert!(
        fp.contains("(center 1 -2)"),
        "expected mirrored center, got:\n{fp}"
    );
    assert!(
        fp.contains("(rotation_angle 330)"),
        "expected mirrored rotation_angle 330, got:\n{fp}"
    );
    assert!(
        fp.contains("(start_angle 270)"),
        "expected mirrored start_angle 270, got:\n{fp}"
    );
    assert!(
        fp.contains("(end_angle 350)"),
        "expected mirrored end_angle 350, got:\n{fp}"
    );
    assert!(
        fp.contains("(layer \"F.SilkS\")"),
        "expected swapped layer, got:\n{fp}"
    );
}

#[test]
fn enforces_aggregate_max_output_bytes_across_multiple_footprints() {
    let mut placements = String::new();
    for idx in 1..=15 {
        placements.push_str(&format!(
            "  (footprint \"Pkg:FP_{idx}\" (layer \"F.Cu\") (at {idx} 0 0) (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\")))\n"
        ));
    }
    let pcb = format!(
        "(kicad_pcb\n  (version 20241229)\n  (generator \"pcbnew\")\n  (layers (0 \"F.Cu\" signal))\n{placements})"
    );
    let limit = 700;
    let extracted = extract_pcb_footprints(&pcb, limit).unwrap();
    let total_bytes: usize = extracted.footprints.iter().map(|f| f.kicad_mod.len()).sum();
    assert!(
        total_bytes <= limit,
        "total bytes {total_bytes} exceeded {limit}"
    );
    assert!(
        extracted.footprints.len() < 15,
        "expected truncation before all 15 footprints"
    );
    assert!(
        extracted
            .warnings
            .iter()
            .any(|w| w.contains("Stopped extracting PCB footprints")),
        "expected quota warning, got {:?}",
        extracted.warnings
    );
}
