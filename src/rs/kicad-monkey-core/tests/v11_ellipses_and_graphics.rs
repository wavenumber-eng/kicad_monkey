//! Integration tests for KiCad v11 ellipses, elliptical arcs, bold 1.6x stroke
//! multiplier, image rotate/opacity, table_cell knockout, and 20260803 polyline fixup.

use kicad_monkey_core::board_plotter_ir::{BoardPlotLimits, BoardPlotRecord, board_plot_document};
use kicad_monkey_core::pcb::{PcbGraphicKind, PcbLimits, PcbView};
use kicad_monkey_core::plotter_ir::{FootprintPlotLimits, footprint_plot_document};
use kicad_monkey_core::plotter_types::PlotterOperation;
use kicad_monkey_core::schematic_diagnostics::effective_uuid_text;
use kicad_monkey_core::schematic_plotter_ir::{
    SchematicDrawingSettings, SchematicPlotContext, SchematicPlotOperation, SchematicPlotRecord,
    schematic_plot_document_with_sheets,
};
use kicad_monkey_core::symbol_plotter_ir::symbol_plot_document;

const V11_PCB: &str = r#"(kicad_pcb
	(version 20261031)
	(generator "pcbnew")
	(generator_version "11.0")
	(general (thickness 1.6))
	(layers
		(0 "F.Cu" signal)
		(2 "B.Cu" signal)
		(9 "F.SilkS" user "F.Silkscreen")
		(25 "Edge.Cuts" user)
	)
	(net 0 "")
	(gr_rect (start 0 0) (end 40 30) (stroke (width 0.1) (type solid)) (fill no) (layer "Edge.Cuts"))
	(gr_ellipse
		(center 10 10)
		(major_radius 5)
		(minor_radius 2.5)
		(rotation_angle 30)
		(stroke (width 0.2) (type solid))
		(fill yes)
		(layer "F.Cu")
		(uuid "e0000000-0000-0000-0000-000000000001")
	)
	(gr_ellipse_arc
		(center 25 10)
		(major_radius 6)
		(minor_radius 3)
		(rotation_angle 15)
		(start_angle 0)
		(end_angle 180)
		(stroke (width 0.25) (type solid))
		(start_shape arrow (length 1.2) (width 0.8))
		(end_shape circle (length 0.8) (width 0.8))
		(layer "F.SilkS")
		(uuid "e0000000-0000-0000-0000-000000000002")
	)
	(gr_text "BOLD_STROKE"
		(at 10 22 0)
		(layer "F.SilkS")
		(uuid "e0000000-0000-0000-0000-000000000003")
		(effects (font (size 2 2) (thickness 0.2) (bold yes)))
	)
	(gr_text "BOLD_TTF"
		(at 25 22 0)
		(layer "F.SilkS")
		(uuid "e0000000-0000-0000-0000-000000000004")
		(effects (font (face "Arial") (size 2 2) (thickness 0.2) (bold yes)))
	)
	(image
		(at 30 20)
		(scale 1.5)
		(rotate 90)
		(opacity 0.5)
		(layer "F.SilkS")
		(uuid "e0000000-0000-0000-0000-000000000005")
		(data "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
	)
	(table
		(column_count 1)
		(border (external yes) (header no) (stroke (width 0.15) (type solid)))
		(separators (rows no) (cols no) (stroke (width 0.15) (type solid)))
		(column_widths 10)
		(row_heights 4)
		(cells
			(table_cell "K"
				(start 2 24)
				(end 12 28)
				(margins 0.5 0.5 0.5 0.5)
				(span 1 1)
				(layer "F.SilkS")
				(knockout yes)
				(uuid "e0000000-0000-0000-0000-000000000006")
				(effects (font (size 1 1) (thickness 0.15)))
			)
		)
	)
	(footprint "TestLib:EllipseFP"
		(layer "F.Cu")
		(uuid "e0000000-0000-0000-0000-000000000007")
		(at 15 15)
		(scale 2 1)
		(fp_ellipse
			(center 0 0)
			(major_radius 2)
			(minor_radius 1)
			(rotation_angle 0)
			(stroke (width 0.15) (type solid))
			(fill no)
			(layer "F.SilkS")
			(uuid "e0000000-0000-0000-0000-000000000010")
		)
		(fp_ellipse_arc
			(center 0 0)
			(major_radius 3)
			(minor_radius 1.5)
			(rotation_angle 0)
			(start_angle 0)
			(end_angle 180)
			(stroke (width 0.15) (type solid))
			(end_shape arrow (length 0.8) (width 0.6))
			(layer "F.SilkS")
			(uuid "e0000000-0000-0000-0000-000000000011")
		)
	)
)"#;

const V11_SCH: &str = r#"(kicad_sch
	(version 20261130)
	(generator "eeschema")
	(generator_version "11.0")
	(uuid "f0000000-0000-0000-0000-000000000001")
	(paper "A4")
	(ellipse
		(center 50 40)
		(major_radius 10)
		(minor_radius 5)
		(rotation_angle 20)
		(stroke (width 0.254) (type solid))
		(fill (type none))
		(uuid "f0000000-0000-0000-0000-000000000002")
	)
	(ellipse_arc
		(center 80 40)
		(major_radius 10)
		(minor_radius 5)
		(rotation_angle 0)
		(start_angle 0)
		(end_angle 180)
		(stroke (width 0.254) (type solid))
		(end_shape arrow (length 1.5) (width 1.0))
		(fill (type none))
		(uuid "f0000000-0000-0000-0000-000000000002")
	)
	(polyline
		(pts (xy 10 10) (xy 20 10) (xy 20 20) (xy 20 20))
		(stroke (width 0.254) (type solid))
		(fill (type outline))
		(uuid "f0000000-0000-0000-0000-000000000003")
	)
	(text "BOLD_V11"
		(at 40 70 0)
		(effects (font (size 2 2) (thickness 0.2) (bold yes)))
		(uuid "f0000000-0000-0000-0000-000000000004")
	)
)"#;

#[test]
fn v11_pcb_ast_ellipses_image_and_table_knockout() {
    let view = PcbView::parse(V11_PCB, PcbLimits::default()).expect("parse v11 pcb");
    let graphics: Vec<_> = view.graphics().collect::<Result<_, _>>().unwrap();
    assert!(graphics.iter().any(|g| g.kind == PcbGraphicKind::Ellipse));
    let arc = graphics
        .iter()
        .find(|g| g.kind == PcbGraphicKind::EllipseArc)
        .expect("gr_ellipse_arc");
    assert!(arc.start_shape.is_some());
    assert!(arc.end_shape.is_some());

    let images: Vec<_> = view.images().collect::<Result<_, _>>().unwrap();
    assert_eq!(images.len(), 1);
    assert!((images[0].rotate - 90.0).abs() < 1e-6);
    assert!((images[0].opacity - 0.5).abs() < 1e-6);

    let cells: Vec<_> = view.table_cells().collect::<Result<_, _>>().unwrap();
    assert_eq!(cells.len(), 1);
    assert!(cells[0].knockout);
}

#[test]
fn v11_pcb_plotter_ir_ellipses_and_version_gated_bold() {
    let doc = board_plot_document(V11_PCB, BoardPlotLimits::default()).expect("v11 board ir");
    let mut saw_stroke_bold = false;
    let mut saw_ttf_bold = false;
    let mut saw_ellipse_arc_3ops = false;
    for rec in &doc.records {
        match rec {
            BoardPlotRecord::Graphic(g) if g.uuid == "e0000000-0000-0000-0000-000000000002" => {
                assert_eq!(g.operations.len(), 3);
                saw_ellipse_arc_3ops = true;
            }
            BoardPlotRecord::Text(t) if t.uuid == "e0000000-0000-0000-0000-000000000003" => {
                assert_eq!(t.operations[0].pen_width_nm, 320_000);
                saw_stroke_bold = true;
            }
            BoardPlotRecord::Text(t) if t.uuid == "e0000000-0000-0000-0000-000000000004" => {
                assert_eq!(t.operations[0].pen_width_nm, 200_000);
                saw_ttf_bold = true;
            }
            _ => {}
        }
    }
    assert!(saw_stroke_bold && saw_ttf_bold && saw_ellipse_arc_3ops);

    let old_src = V11_PCB.replace("20261031", "20260101");
    let old_doc = board_plot_document(&old_src, BoardPlotLimits::default()).expect("v10 board ir");
    for rec in &old_doc.records {
        if let BoardPlotRecord::Text(t) = rec
            && t.uuid == "e0000000-0000-0000-0000-000000000003"
        {
            assert_eq!(t.operations[0].pen_width_nm, 200_000);
        }
    }
}

#[test]
fn v11_sch_ellipses_polyline_fixup_and_bold() {
    assert!(effective_uuid_text(V11_SCH).is_none());

    let doc = schematic_plot_document_with_sheets(
        V11_SCH,
        &SchematicPlotContext::default(),
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("v11 sch");
    let ell_count = doc
        .records
        .iter()
        .filter(|r| matches!(r, SchematicPlotRecord::Graphic(g) if g.uuid == "f0000000-0000-0000-0000-000000000002"))
        .count();
    assert_eq!(ell_count, 2);

    let saw_fixed_poly = doc.records.iter().any(|r| {
        matches!(
            r,
            SchematicPlotRecord::Graphic(g)
                if g.uuid == "f0000000-0000-0000-0000-000000000003"
                    && matches!(
                        g.operations.first(),
                        Some(SchematicPlotOperation::Plotter(PlotterOperation::PlotPoly(p)))
                            if p.points.first() == p.points.last()
                    )
        )
    });
    let saw_bold = doc.records.iter().any(|r| {
        matches!(
            r,
            SchematicPlotRecord::Annotation(a)
                if a.uuid == "f0000000-0000-0000-0000-000000000004"
                    && matches!(
                        a.operations.first(),
                        Some(SchematicPlotOperation::Text(t)) if t.text.pen_width_nm == 320_000
                    )
        )
    });
    assert!(saw_fixed_poly && saw_bold);
}

#[test]
fn v11_sym_and_fp_ellipses_and_bold() {
    let sym_src = r#"(kicad_symbol_lib (version 20261130) (generator "kicad_symbol_editor")
	(symbol "Test:EllSym"
		(property "Reference" "U" (at 0 5 0) (effects (font (size 1.27 1.27))))
		(property "Value" "EllSym" (at 0 -5 0) (effects (font (size 1.27 1.27))))
		(symbol "EllSym_0_1"
			(ellipse (center 0 2.54) (major_radius 3.81) (minor_radius 1.27) (rotation_angle 30) (stroke (width 0.254) (type default)) (fill (type none)))
			(ellipse_arc (center 0 0) (major_radius 2.54) (minor_radius 1.27) (rotation_angle 0) (start_angle 0) (end_angle 180) (stroke (width 0.254) (type default)) (start_shape arrow (length 1.0) (width 0.8)) (fill (type none)))
		)
	)
)"#;
    let sym_doc = symbol_plot_document(sym_src, "Test:EllSym", None, 0).expect("v11 sym");
    assert_eq!(sym_doc.records[0].operations.len(), 3);
    if let PlotterOperation::PlotPoly(poly) = &sym_doc.records[0].operations[0] {
        let avg_y: f64 = poly.points[..poly.points.len() - 1]
            .iter()
            .map(|p| p[1] as f64)
            .sum::<f64>()
            / (poly.points.len() - 1) as f64;
        assert!((avg_y + 2_540_000.0).abs() < 50_000.0);
    } else {
        panic!("expected PlotPoly for symbol ellipse");
    }

    let fp_src = r#"(footprint "EllMod" (version 20261031) (generator "pcbnew") (layer "F.Cu")
	(fp_ellipse (center 0 0) (major_radius 3) (minor_radius 1.5) (rotation_angle 0) (stroke (width 0.15) (type solid)) (fill no) (layer "F.SilkS"))
	(fp_text user "B" (at 0 0) (layer "F.SilkS") (effects (font (size 2 2) (thickness 0.2) (bold yes))))
)"#;
    let fp_doc = footprint_plot_document(fp_src, FootprintPlotLimits::default()).expect("v11 fp");
    let has_bold_320k = fp_doc
        .operations
        .iter()
        .any(|op| matches!(op, PlotterOperation::Text(t) if t.pen_width_nm == 320_000));
    assert!(has_bold_320k);
}
