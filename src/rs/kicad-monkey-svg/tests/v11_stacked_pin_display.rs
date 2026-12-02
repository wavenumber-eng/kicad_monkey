use kicad_monkey_contracts::generated::schematic_plot_document::{
    PlotterFill, SchematicPlotRecord, SchematicSymbolOperation,
};
use kicad_monkey_contracts::validate_schematic_plot_document;
use kicad_monkey_core::{
    SchematicDrawingSettings, SchematicPlotContext, project_schematic_plot_document_a0,
    schematic_plot_document_with_symbols,
};
use kicad_monkey_svg::{SvgRenderContextA1, SvgViewport, ViewportPolicy, render_schematic_svg};

const STACKED_MODES_SCH: &str = r#"(kicad_sch
  (version 20261123)
  (generator "eeschema")
  (generator_version "10.99")
  (uuid "00000000-0000-4000-8000-000000000400")
  (paper "A4")
  (lib_symbols
    (symbol "Demo:StackModes"
      (pin_names (offset 1.016))
      (exclude_from_sim no)
      (in_bom yes)
      (on_board yes)
      (property "Reference" "U" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (property "Value" "StackModes" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (symbol "StackModes_1_1"
        (rectangle (start -5.08 10.16) (end 5.08 -10.16) (stroke (width 0.254) (type default)) (fill (type background)))
        (pin passive line (at -7.62 7.62 0) (length 2.54) (name "ALL" (effects (font (size 1.27 1.27)))) (number "[10,2,3]" (effects (font (size 1.27 1.27)))) (number_display all))
        (pin passive line (at -7.62 5.08 0) (length 2.54) (name "FIRST" (effects (font (size 1.27 1.27)))) (number "[10,2,3]" (effects (font (size 1.27 1.27)))) (number_display first))
        (pin passive line (at -7.62 2.54 0) (length 2.54) (name "ICON" (effects (font (size 1.27 1.27)))) (number "[10,2,3]" (effects (font (size 1.27 1.27)))) (number_display first_and_icon))
        (pin passive line (at -7.62 0 0) (length 2.54) (name "COUNT" (effects (font (size 1.27 1.27)))) (number "[10,2-5]" (effects (font (size 1.27 1.27)))) (number_display first_and_count))
        (pin passive line (at -7.62 -2.54 0) (length 2.54) (name "ONLY" (effects (font (size 1.27 1.27)))) (number "[10,2,3]" (effects (font (size 1.27 1.27)))) (number_display icon_only) (stack_icon_on_name yes))
      )
    )
  )
  (symbol (lib_id "Demo:StackModes") (at 60 50 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (uuid "00000000-0000-4000-8000-000000000401")
    (property "Reference" "U1" (at 60 35 0) (effects (font (size 1.27 1.27))))
    (property "Value" "StackModes" (at 60 65 0) (effects (font (size 1.27 1.27))))
  )
  (sheet_instances (path "/" (page "1")))
)"#;

#[test]
fn v11_stacked_pin_display_modes_and_stack_icon_on_name_rust_and_svg() {
    let ir = schematic_plot_document_with_symbols(
        STACKED_MODES_SCH,
        &SchematicPlotContext::default(),
        SchematicDrawingSettings::default(),
        None,
    )
    .expect("schematic plot ir");
    let contract_doc = project_schematic_plot_document_a0(&ir).expect("project a0");
    validate_schematic_plot_document(&contract_doc).expect("valid a0");

    let sym_rec = contract_doc
        .records
        .iter()
        .find_map(|rec| match rec {
            SchematicPlotRecord::SymbolInstancePlotRecord(sym) => Some(sym),
            _ => None,
        })
        .expect("symbol record");

    let texts: Vec<&str> = sym_rec
        .operations
        .iter()
        .filter_map(|op| match op {
            SchematicSymbolOperation::TextOperation(t) => Some(t.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        texts.contains(&"[10,2,3]"),
        "missing all mode text: {texts:?}"
    );
    assert_eq!(
        texts.iter().filter(|&&t| t == "2").count(),
        3,
        "expected three '2' labels (first, first_and_icon, first_and_count): {texts:?}"
    );
    assert!(texts.contains(&"5"), "missing count tail '5': {texts:?}");

    let icon_rects: Vec<_> = sym_rec
        .operations
        .iter()
        .filter_map(|op| match op {
            SchematicSymbolOperation::RectOperation(r) if r.fill == PlotterFill::FilledShape => {
                Some(r)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        icon_rects.len(),
        12,
        "expected 9 number + 3 name stack icon bars"
    );
    let num_bars = icon_rects
        .iter()
        .filter(|r| r.fill_color.as_deref() == Some("#A90000FF"))
        .count();
    let name_bars = icon_rects
        .iter()
        .filter(|r| r.fill_color.as_deref() == Some("#006464FF"))
        .count();
    assert_eq!(num_bars, 9);
    assert_eq!(name_bars, 3);
    for rect in &icon_rects {
        assert_eq!(rect.x2.get() - rect.x1.get(), 1_016_000);
        assert_eq!(rect.y2.get() - rect.y1.get(), 158_750);
    }

    let svg_ctx = SvgRenderContextA1::default().validate().expect("svg ctx");
    let rendered = render_schematic_svg(
        &contract_doc,
        ViewportPolicy::Explicit(SvgViewport {
            min_x_nm: 0,
            min_y_nm: 0,
            width_nm: 297_000_000,
            height_nm: 210_000_000,
        }),
        &svg_ctx,
    )
    .expect("render svg");
    assert!(
        rendered.svg.contains("width=\"1.016\""),
        "expected 1.016 mm stack icon bar in SVG"
    );
    assert!(
        rendered.svg.contains("height=\"0.15875\""),
        "expected 0.15875 mm stack icon bar in SVG"
    );
}
