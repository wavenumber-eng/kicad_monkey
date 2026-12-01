//! KiCad v11 (20260616 / 20260710 / 20260818) affine transforms & line endings tests.
//!
//! Calibrated directly against KiCad 10.99.0 CLI SVG output (<= 0.001 mm tolerance).

use kicad_monkey_core::line_ending::LineEndingStyle;
use kicad_monkey_core::pcb::{PcbLimits, PcbView};
use kicad_monkey_core::{
    BoardFootprintOperation, BoardPlotLimits, BoardPlotRecord, PlotterFill, PlotterOperation,
    SchematicDrawingSettings, SchematicPlotContext, SchematicPlotOperation, SchematicPlotRecord,
    board_plot_document, schematic_plot_document_with_graphics, symbol_plot_document,
};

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
  (gr_line
    (start 10 18) (end 25 18)
    (stroke (width 0.2) (type solid))
    (start_shape circle)
    (end_shape arrow_open (length 2.0) (width 1.6) (stroke (width 0.3) (type solid)))
    (layer "F.SilkS")
    (uuid "00000000-0000-0000-0000-000000000003")
  )
  (gr_arc
    (start 10 28) (mid 17.5 23) (end 25 28)
    (stroke (width 0.25) (type solid))
    (end_shape arrow (length 2.0) (width 1.4))
    (layer "F.SilkS")
    (uuid "00000000-0000-0000-0000-000000000004")
  )
  (gr_poly
    (pts (xy 10 38) (xy 16 34) (xy 24 38))
    (stroke (width 0.25) (type solid))
    (fill no)
    (start_shape circle (length 1.4) (width 1.4))
    (end_shape arrow (length 2.0) (width 1.5))
    (layer "F.SilkS")
    (uuid "00000000-0000-0000-0000-000000000005")
  )
  (gr_curve
    (pts (xy 10 48) (xy 14 42) (xy 21 54) (xy 25 48))
    (stroke (width 0.25) (type solid))
    (start_shape none)
    (end_shape arrow (length 2.2) (width 1.5))
    (layer "F.SilkS")
    (uuid "00000000-0000-0000-0000-000000000006")
  )
  (footprint "TestLib:UnitPart"
    (layer "F.Cu")
    (uuid "00000000-0000-0000-0000-000000000009")
    (at 15 55 0)
    (property "Reference" "R1" (at 0 -2 0) (layer "F.SilkS")
      (uuid "00000000-0000-0000-0000-000000000091")
      (effects (font (size 1 1) (thickness 0.15))))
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
    (fp_arc
      (start -3 2) (mid 0 3.5) (end 3 2)
      (stroke (width 0.15) (type solid))
      (layer "F.Fab")
      (uuid "00000000-0000-0000-0000-000000000015")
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

const V11_SCH: &str = r#"(kicad_sch
  (version 20260818)
  (generator "eeschema")
  (generator_version "10.99")
  (uuid "10000000-0000-0000-0000-000000000001")
  (paper "A4")
  (lib_symbols)
  (polyline
    (pts (xy 20 20) (xy 40 20))
    (stroke (width 0.254) (type solid))
    (start_shape square (length 1.5) (width 1.5))
    (end_shape arrow (length 2.5) (width 1.8))
    (uuid "10000000-0000-0000-0000-000000000002")
  )
  (arc
    (start 20 35) (mid 30 30) (end 40 35)
    (stroke (width 0.254) (type solid))
    (fill (type none))
    (end_shape arrow_open (length 2.0) (width 1.6))
    (uuid "10000000-0000-0000-0000-000000000003")
  )
  (bezier
    (pts (xy 20 50) (xy 26 44) (xy 34 56) (xy 40 50))
    (stroke (width 0.254) (type solid))
    (fill (type none))
    (start_shape circle (length 1.5) (width 1.5))
    (end_shape arrow (length 2.2) (width 1.6))
    (uuid "10000000-0000-0000-0000-000000000004")
  )
  (sheet_instances (path "/" (page "1")))
)"#;

const V11_SYM: &str = r#"(kicad_symbol_lib
  (version 20260710)
  (generator "kicad_symbol_editor")
  (generator_version "10.99")
  (symbol "ArrowSym"
    (property "Reference" "U" (at 0 6 0) (effects (font (size 1.27 1.27))))
    (property "Value" "ArrowSym" (at 0 -6 0) (effects (font (size 1.27 1.27))))
    (symbol "ArrowSym_0_1"
      (polyline
        (pts (xy -5 2) (xy 5 2))
        (stroke (width 0.254) (type default)) (fill (type none))
        (start_shape circle (length 1.2) (width 1.2))
        (end_shape arrow (length 2.0) (width 1.5))
      )
      (arc
        (start -5 -2) (mid 0 0) (end 5 -2)
        (stroke (width 0.254) (type default)) (fill (type none))
        (end_shape arrow_open (length 1.8) (width 1.4))
      )
      (bezier
        (pts (xy -5 -4) (xy -2 -1) (xy 2 -7) (xy 5 -4))
        (stroke (width 0.254) (type default)) (fill (type none))
        (end_shape square (length 1.2) (width 1.2))
      )
    )
  )
)"#;

fn assert_near(actual: f64, expected: f64, tol: f64) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected} ± {tol}, got {actual}"
    );
}

#[test]
fn pcb_view_decodes_v11_transform_and_line_endings() {
    let view = PcbView::parse(V11_PCB, PcbLimits::default()).expect("parse v11 pcb");
    let fps: Vec<_> = view.footprints().collect::<Result<_, _>>().expect("fps");
    assert_eq!(fps.len(), 2);
    assert!(fps[0].is_unit_scale());
    assert!(!fps[1].is_unit_scale());
    assert_near(fps[1].effective_scale_x(), 2.0, 1e-9);
    assert_near(fps[1].effective_scale_y(), 1.25, 1e-9);
    assert_near(fps[1].linear_scale(), 1.625, 1e-9);

    let graphics: Vec<_> = view.graphics().collect::<Result<_, _>>().expect("graphics");
    let line1 = graphics
        .iter()
        .find(|g| g.uuid.as_deref() == Some("00000000-0000-0000-0000-000000000002"))
        .expect("line1");
    assert_eq!(
        line1.start_shape.as_ref().map(|s| s.style),
        Some(LineEndingStyle::Square)
    );
    assert_eq!(
        line1.end_shape.as_ref().map(|s| s.style),
        Some(LineEndingStyle::Arrow)
    );
}

#[test]
fn board_plot_document_line_endings_match_kicad_1099_oracle() {
    let doc = board_plot_document(V11_PCB, BoardPlotLimits::default()).expect("board IR");
    let mut saw_line1 = false;
    let mut saw_arc = false;
    let mut saw_poly = false;
    let mut saw_curve = false;
    for rec in &doc.records {
        let BoardPlotRecord::Graphic(g) = rec else {
            continue;
        };
        match g.uuid.as_str() {
            "00000000-0000-0000-0000-000000000002" => {
                saw_line1 = true;
                assert_eq!(g.operations.len(), 3);
                let PlotterOperation::ThickSegment(seg) = &g.operations[0] else {
                    panic!("expected shortened ThickSegment");
                };
                assert_near(seg.start_x as f64 / 1e6, 10.75, 1e-3);
                assert_near(seg.end_x as f64 / 1e6, 22.5, 1e-3);
                let PlotterOperation::PlotPoly(arr) = &g.operations[2] else {
                    panic!("expected arrow PlotPoly");
                };
                assert_eq!(arr.fill, PlotterFill::FilledShape);
                assert_near(arr.points[1][0] as f64 / 1e6, 22.5, 1e-3);
                assert_near(arr.points[1][1] as f64 / 1e6, 10.9, 1e-3);
            }
            "00000000-0000-0000-0000-000000000004" => {
                saw_arc = true;
                assert_eq!(g.operations.len(), 2);
                let PlotterOperation::ArcThreePoint(arc) = &g.operations[0] else {
                    panic!("expected shortened ArcThreePoint");
                };
                assert_near(arc.end_x as f64 / 1e6, 24.0124, 1e-3);
                assert_near(arc.end_y as f64 / 1e6, 26.2666, 1e-3);
            }
            "00000000-0000-0000-0000-000000000005" => {
                saw_poly = true;
                assert_eq!(g.operations.len(), 1);
            }
            "00000000-0000-0000-0000-000000000006" => {
                saw_curve = true;
                assert_eq!(g.operations.len(), 2);
                let PlotterOperation::BezierCurve(bz) = &g.operations[0] else {
                    panic!("expected shortened BezierCurve");
                };
                assert_near(bz.ctrl1_x as f64 / 1e6, 13.5075, 1e-3);
                assert_near(bz.end_x as f64 / 1e6, 23.3971, 1e-3);
                assert_near(bz.end_y as f64 / 1e6, 49.4649, 1e-3);
            }
            _ => {}
        }
    }
    assert!(saw_line1 && saw_arc && saw_poly && saw_curve);
}

#[test]
fn board_plot_document_scaled_footprint_matches_kicad_1099_oracle() {
    let doc = board_plot_document(V11_PCB, BoardPlotLimits::default()).expect("board IR");
    let fps: Vec<_> = doc
        .records
        .iter()
        .filter_map(|r| match r {
            BoardPlotRecord::Footprint(fp) => Some(fp),
            _ => None,
        })
        .collect();
    assert_eq!(fps.len(), 2);
    assert_eq!(fps[0].placement.scale_x, None);
    assert_eq!(fps[0].placement.scale_y, None);
    assert_eq!(fps[1].placement.scale_x, Some(2.0));
    assert_eq!(fps[1].placement.scale_y, Some(1.25));

    let ang = (-fps[1].placement.angle_deg).to_radians();
    let rot = |x_nm: i64, y_nm: i64| -> (f64, f64) {
        let x = x_nm as f64 / 1e6;
        let y = y_nm as f64 / 1e6;
        (
            fps[1].placement.x_nm as f64 / 1e6 + x * ang.cos() - y * ang.sin(),
            fps[1].placement.y_nm as f64 / 1e6 + x * ang.sin() + y * ang.cos(),
        )
    };

    let mut saw_fp_line = false;
    let mut saw_fp_curve = false;
    let mut saw_roundrect_pad = false;
    for op in &fps[1].operations {
        match op {
            BoardFootprintOperation::Geometry {
                operation,
                metadata,
            } => {
                if metadata.data_ref == "fp_line"
                    && let PlotterOperation::ThickSegment(seg) = operation
                {
                    saw_fp_line = true;
                    let (sx, sy) = rot(seg.start_x, seg.start_y);
                    let (ex, ey) = rot(seg.end_x, seg.end_y);
                    assert_near(sx, 41.8218, 1e-3);
                    assert_near(sy, 31.8349, 1e-3);
                    assert_near(ex, 54.6390, 1e-3);
                    assert_near(ey, 24.4349, 1e-3);
                }
                if metadata.data_ref == "fp_curve"
                    && let PlotterOperation::BezierCurve(bz) = operation
                {
                    saw_fp_curve = true;
                    let (ex, ey) = rot(bz.end_x, bz.end_y);
                    assert_near(ex, 56.2745, 1e-3);
                    assert_near(ey, 26.7546, 1e-3);
                }
            }
            BoardFootprintOperation::Pad(PlotterOperation::FlashPadRoundRect(pad)) => {
                saw_roundrect_pad = true;
                assert_eq!(pad.size_x_nm, 2_400_000);
                assert_eq!(pad.size_y_nm, 1_000_000);
            }
            _ => {}
        }
    }
    assert!(saw_fp_line && saw_fp_curve && saw_roundrect_pad);
}

#[test]
fn schematic_and_symbol_plotter_ir_emit_v11_line_endings() {
    let sch_doc = schematic_plot_document_with_graphics(
        V11_SCH,
        &SchematicPlotContext::default(),
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("sch IR");
    let poly_ops: usize = sch_doc
        .records
        .iter()
        .map(|r| match r {
            SchematicPlotRecord::Graphic(g) => g
                .operations
                .iter()
                .filter(|op| {
                    matches!(
                        op,
                        SchematicPlotOperation::Plotter(PlotterOperation::PlotPoly(_))
                    )
                })
                .count(),
            _ => 0,
        })
        .sum();
    // polyline body + square + arrow + arrow_open + bezier circle + bezier arrow = 6
    assert!(poly_ops >= 6, "expected >= 6 PlotPoly ops, got {poly_ops}");

    let sym_doc = symbol_plot_document(V11_SYM, "ArrowSym", Some(1), 0).expect("sym IR");
    let sym_polys: usize = sym_doc
        .records
        .iter()
        .map(|r| {
            r.operations
                .iter()
                .filter(|op| matches!(op, PlotterOperation::PlotPoly(_)))
                .count()
        })
        .sum();
    // polyline + circle + arrow + arrow_open + square = 5
    assert!(
        sym_polys >= 5,
        "expected >= 5 PlotPoly ops in symbol IR, got {sym_polys}"
    );
}
