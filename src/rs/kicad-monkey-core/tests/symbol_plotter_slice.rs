use kicad_monkey_core::{
    ErrorKind, PlotterFill, PlotterLineStyle, PlotterOperation, PlotterTextHAlign,
    PlotterTextVAlign, SymbolTextVariables, symbol_plot_document,
    symbol_plot_document_with_text_variables, symbol_plot_selectors,
};

const LIBRARY: &str = r##"(kicad_symbol_lib
  (version 20241209)
  (generator "kicad_symbol_editor")
  (symbol "Other"
    (symbol "Other_1_1"
      (circle (center 0 0) (radius 99) (stroke (width 1) (type solid)) (fill (type none)))))
  (symbol "Demo"
    (in_bom no)
    (on_board yes)
    (power local)
    (symbol "Demo_0_0"
      (rectangle (start -1 2) (end 3 -4)
        (stroke (width 0.2) (type dash) (color 1 2 3 0.5))
        (fill (type background)))
      (circle (center 1 -2) (radius 0.5)
        (stroke (width 0) (type solid)) (fill (type none)))
      (arc (start 0 0) (mid 1 1) (end 2 0)
        (stroke (width -0.1) (type dot)) (fill (type outline)))
      (polyline (pts (xy 0 0) (xy 1 -1) (xy 2 0))
        (stroke (width 0) (type dash_dot)) (fill (type none)))
      (bezier (pts (xy 0 0) (xy 1 2) (xy 3 2) (xy 4 0))
        (stroke (width 0.1) (type dash_dot_dot)) (fill (type none)))
      (text "deferred" (at 0 0 0)))
    (symbol "Demo_2_1"
      (polyline (pts (xy 10 0) (xy 11 0))
        (stroke (width 0.1) (type solid)) (fill (type none))))
    (symbol "Demo_2_2"
      (polyline (pts (xy 20 0) (xy 21 0))
        (stroke (width 0.1) (type solid)) (fill (type none))))))"##;

#[test]
fn selected_symbol_geometry_and_text_match_python_ordering() {
    let document = symbol_plot_document(LIBRARY, "Demo", Some(2), 0).expect("selected symbol");
    assert_eq!(document.name, "Demo");
    assert!(!document.in_bom);
    assert!(document.on_board);
    assert!(document.power);
    assert_eq!(document.records.len(), 2);
    assert_eq!(document.records[0].name, "Demo_0_0");
    assert_eq!(document.records[1].name, "Demo_2_1");
    assert_eq!(document.records[0].operations.len(), 7);

    assert_fill_rectangle(&document.records[0].operations[0]);
    assert_circle(&document.records[0].operations[1]);
    assert_bezier(&document.records[0].operations[4]);
    let PlotterOperation::Text(text) = &document.records[0].operations[5] else {
        panic!("body text precedes deferred outlines")
    };
    assert_eq!(text.text, "deferred");
    assert_outline_rectangle(&document.records[0].operations[6]);
}

fn assert_fill_rectangle(operation: &PlotterOperation) {
    let PlotterOperation::Rect(fill_pass) = operation else {
        panic!("rectangle fill pass first")
    };
    assert_eq!((fill_pass.x1, fill_pass.y1), (-1_000_000, -2_000_000));
    assert_eq!((fill_pass.x2, fill_pass.y2), (3_000_000, 4_000_000));
    assert_eq!(fill_pass.fill, PlotterFill::FilledWithBackgroundBodyColor);
    assert_eq!(fill_pass.width_nm, 0);
    assert_eq!(fill_pass.stroke_color.as_deref(), Some("#FFFFC2FF"));
    assert_eq!(fill_pass.line_style, Some(PlotterLineStyle::Dash));
}

fn assert_circle(operation: &PlotterOperation) {
    let PlotterOperation::Circle(circle) = operation else {
        panic!("circle follows rectangle")
    };
    assert_eq!(
        (circle.cx, circle.cy, circle.diameter_nm),
        (1_000_000, 2_000_000, 1_000_000)
    );
    assert_eq!(circle.width_nm, 152_400);
}

fn assert_bezier(operation: &PlotterOperation) {
    let PlotterOperation::BezierCurve(bezier) = operation else {
        panic!("cubic bezier is retained")
    };
    assert_eq!((bezier.ctrl1_x, bezier.ctrl1_y), (1_000_000, -2_000_000));
    assert_eq!(bezier.line_style, Some(PlotterLineStyle::DashDotDot));
}

fn assert_outline_rectangle(operation: &PlotterOperation) {
    let PlotterOperation::Rect(outline) = operation else {
        panic!("filled rectangle outline is deferred")
    };
    assert_eq!(outline.fill, PlotterFill::NoFill);
    assert_eq!(outline.width_nm, 200_000);
    assert_eq!(outline.stroke_color.as_deref(), Some("#01020380"));
    assert!(outline.fill_color.is_none());
}

#[test]
fn outline_fill_uses_the_explicit_stroke_color() {
    let source = r#"(kicad_symbol_lib (symbol "D" (symbol "D_1_1"
      (circle (center 0 0) (radius 1)
        (stroke (width 0.1) (type solid) (color 7 8 9 1))
        (fill (type outline))))))"#;
    let document = symbol_plot_document(source, "D", None, 0).expect("outline symbol");
    let PlotterOperation::Circle(circle) = &document.records[0].operations[0] else {
        panic!("circle operation")
    };
    assert_eq!(circle.fill_color.as_deref(), Some("#070809FF"));
}

#[test]
fn root_target_and_duplicate_contracts_are_strict() {
    assert_eq!(
        symbol_plot_document("(metadata)(kicad_symbol_lib)", "Demo", None, 0)
            .expect_err("one root")
            .kind,
        ErrorKind::UnexpectedToken
    );
    assert_eq!(
        symbol_plot_document(LIBRARY, "Missing", None, 0)
            .expect_err("missing symbol")
            .kind,
        ErrorKind::UnexpectedToken
    );
    let duplicate = "(kicad_symbol_lib (symbol \"D\") (symbol \"D\"))";
    assert_eq!(
        symbol_plot_document(duplicate, "D", None, 0)
            .expect_err("duplicate symbol")
            .kind,
        ErrorKind::UnexpectedToken
    );
}

#[test]
fn every_pin_graphic_style_matches_the_python_geometry_order() {
    let styles = [
        "line",
        "inverted",
        "clock",
        "inverted_clock",
        "input_low",
        "clock_low",
        "output_low",
        "edge_clock_high",
        "non_logic",
    ];
    let pins = styles
        .iter()
        .enumerate()
        .map(|(index, style)| {
            format!(
                "(pin passive {style} (at 0 {} 0) (length 2.54) (name \"\") (number \"\"))",
                index as f64 * 2.54
            )
        })
        .collect::<String>();
    let source = format!("(kicad_symbol_lib (symbol \"Pins\" (symbol \"Pins_1_1\" {pins})))");
    let document = symbol_plot_document(&source, "Pins", Some(1), 0).expect("pin styles");
    let operations = &document.records[0].operations;
    assert_eq!(operations.len(), 20);
    assert_circle_at(&operations[1], 1_905_000, -2_540_000);
    assert_circle_at(&operations[5], 1_905_000, -7_620_000);
    let actual_polys = operations
        .iter()
        .filter_map(|operation| match operation {
            PlotterOperation::PlotPoly(poly) => Some(poly.points.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(actual_polys, expected_pin_polys());
}

fn assert_circle_at(operation: &PlotterOperation, cx: i64, cy: i64) {
    let PlotterOperation::Circle(circle) = operation else {
        panic!("pin circle")
    };
    assert_eq!(
        (circle.cx, circle.cy, circle.diameter_nm),
        (cx, cy, 1_270_000)
    );
    assert_eq!(circle.stroke_color.as_deref(), Some("#840000FF"));
}

fn expected_pin_polys() -> Vec<Vec<[i64; 2]>> {
    vec![
        vec![[2_540_000, 0], [0, 0]],
        vec![[1_270_000, -2_540_000], [0, -2_540_000]],
        vec![[2_540_000, -5_080_000], [0, -5_080_000]],
        vec![
            [2_540_000, -4_445_000],
            [3_810_000, -5_080_000],
            [2_540_000, -5_715_000],
        ],
        vec![[1_270_000, -7_620_000], [0, -7_620_000]],
        vec![
            [2_540_000, -6_985_000],
            [3_810_000, -7_620_000],
            [2_540_000, -8_255_000],
        ],
        vec![[2_540_000, -10_160_000], [0, -10_160_000]],
        vec![
            [1_270_000, -10_160_000],
            [1_270_000, -11_430_000],
            [2_540_000, -10_160_000],
        ],
        vec![[2_540_000, -12_700_000], [0, -12_700_000]],
        vec![
            [2_540_000, -12_065_000],
            [3_810_000, -12_700_000],
            [2_540_000, -13_335_000],
        ],
        vec![
            [1_270_000, -12_700_000],
            [1_270_000, -13_970_000],
            [2_540_000, -12_700_000],
        ],
        vec![[2_540_000, -15_240_000], [0, -15_240_000]],
        vec![[2_540_000, -16_510_000], [1_270_000, -15_240_000]],
        vec![
            [2_540_000, -17_145_000],
            [1_270_000, -17_780_000],
            [2_540_000, -18_415_000],
        ],
        vec![[1_270_000, -17_780_000], [0, -17_780_000]],
        vec![[2_540_000, -20_320_000], [0, -20_320_000]],
        vec![[3_175_000, -20_955_000], [1_905_000, -19_685_000]],
        vec![[3_175_000, -19_685_000], [1_905_000, -20_955_000]],
    ]
}

#[test]
fn hidden_and_rotated_pins_preserve_fail_closed_ordering() {
    let source = r#"(kicad_symbol_lib (symbol "D" (symbol "D_1_1"
      (rectangle (start -1 1) (end 1 -1) (stroke (width 0.1) (type solid)) (fill (type background)))
      (pin passive line (at 0 0 90) (length 2.54) (name "") (number ""))
      (pin passive line (at 0 0 0) (length 2.54) (hide yes) (name "") (number "")))))"#;
    let document = symbol_plot_document(source, "D", None, 0).expect("rotated pins");
    assert_eq!(document.records[0].operations.len(), 3);
    let PlotterOperation::PlotPoly(pin) = &document.records[0].operations[1] else {
        panic!("pin between fill and outline")
    };
    assert_eq!(pin.points, [[0, -2_540_000], [0, 0]]);
    let PlotterOperation::Rect(outline) = &document.records[0].operations[2] else {
        panic!("outline remains deferred after pins")
    };
    assert_eq!(outline.fill, PlotterFill::NoFill);
}

#[test]
fn inheritance_uses_base_geometry_and_requested_symbol_metadata() {
    let source = r#"(kicad_symbol_lib
      (symbol "Base" (in_bom yes) (on_board yes)
        (symbol "Base_1_1"
          (rectangle (start -1 1) (end 1 -1)
            (stroke (width 0.1) (type solid)) (fill (type background)))))
      (symbol "Middle" (extends "Base"))
      (symbol "Child" (extends "Middle") (in_bom no) (power local)))"#;
    let document = symbol_plot_document(source, "Child", Some(1), 0).expect("inherited plot");
    assert_eq!(document.name, "Child");
    assert_eq!(document.extends.as_deref(), Some("Middle"));
    assert!(!document.in_bom);
    assert!(document.power);
    assert_eq!(document.records.len(), 1);
    assert_eq!(document.records[0].name, "Base_1_1");
    assert_eq!(document.records[0].operations.len(), 2);
}

#[test]
fn missing_and_cyclic_inheritance_match_python_empty_geometry_behavior() {
    let missing = r#"(kicad_symbol_lib (symbol "Child" (extends "Missing")))"#;
    let document =
        symbol_plot_document(missing, "Child", Some(1), 0).expect("missing base is non-fatal");
    assert!(document.records.is_empty());

    let cyclic = r#"(kicad_symbol_lib
      (symbol "A" (extends "B"))
      (symbol "B" (extends "A")))"#;
    let document =
        symbol_plot_document(cyclic, "A", Some(1), 0).expect("cycle is bounded and non-fatal");
    assert!(document.records.is_empty());
}

#[test]
fn styled_body_and_pin_text_match_python_semantics() {
    let source = r##"(kicad_symbol_lib
      (symbol "TextDemo" (pin_names (offset 0.508))
        (symbol "TextDemo_1_1"
          (rectangle (start -3 2) (end 3 -2)
            (stroke (width 0.2) (type solid)) (fill (type background)))
          (text "Body ${PROJECT}\n" (at 1 2 900)
            (effects (font (face "KiCad Font") (size 1.5 2.0) (thickness 0.3)
              (bold yes) (italic yes) (color 1 2 3 0.5)) (justify left top)))
          (text "hidden" (effects (hide yes)))
          (pin input line (at -5 0 0) (length 2.54)
            (name "IN" (effects (font (size 1.27 1.27))))
            (number "1" (effects (font (size 1.0 1.0)))))
          (pin output line (at 0 -4 90) (length 2.54)
            (name "OUT" (effects (font (size 1.27 1.27) (bold yes))))
            (number "2" (effects (font (size 1.27 1.27) (thickness 0.2))))))))"##;
    let variables = SymbolTextVariables::from_entries([("PROJECT", "Expanded")]);
    let document =
        symbol_plot_document_with_text_variables(source, "TextDemo", Some(1), 0, &variables)
            .expect("styled text symbol");
    let operations = &document.records[0].operations;
    assert_eq!(operations.len(), 9);
    assert!(matches!(operations[0], PlotterOperation::Rect(_)));
    assert_text(
        &operations[1],
        "Body Expanded",
        (1_000_000, -2_000_000),
        (2_000_000, 1_500_000, 300_000),
        (PlotterTextHAlign::Left, PlotterTextVAlign::Top),
    );
    assert_text(
        &operations[3],
        "1",
        (-3_730_000, -301_600),
        (1_000_000, 1_000_000, 200_000),
        (PlotterTextHAlign::Center, PlotterTextVAlign::Bottom),
    );
    assert_text(
        &operations[4],
        "IN",
        (-1_952_000, 0),
        (1_270_000, 1_270_000, 152_400),
        (PlotterTextHAlign::Left, PlotterTextVAlign::Center),
    );
    assert_text(
        &operations[6],
        "2",
        (-301_600, 2_730_000),
        (1_270_000, 1_270_000, 200_000),
        (PlotterTextHAlign::Center, PlotterTextVAlign::Bottom),
    );
    assert_text(
        &operations[7],
        "OUT",
        (0, 952_000),
        (1_270_000, 1_270_000, 254_000),
        (PlotterTextHAlign::Left, PlotterTextVAlign::Center),
    );
    let PlotterOperation::Text(body) = &operations[1] else {
        unreachable!()
    };
    assert_eq!(body.color, "#01020380");
    assert_eq!(body.font_face, "KiCad Font");
    assert_eq!(body.orient_deg, 90.0);
    assert!(body.bold && body.italic && !body.multiline);
    assert!(matches!(operations[8], PlotterOperation::Rect(_)));
}

fn assert_text(
    operation: &PlotterOperation,
    expected: &str,
    position: (i64, i64),
    size_and_pen: (i64, i64, i64),
    alignment: (PlotterTextHAlign, PlotterTextVAlign),
) {
    let PlotterOperation::Text(text) = operation else {
        panic!("text operation")
    };
    assert_eq!(text.text, expected);
    assert_eq!((text.x, text.y), position);
    assert_eq!(
        (text.size_x_nm, text.size_y_nm, text.pen_width_nm),
        size_and_pen
    );
    assert_eq!((text.h_align, text.v_align), alignment);
    assert!(text.layer.is_none());
}

#[test]
fn inherited_pin_settings_and_derived_coordinate_limits_are_fail_closed() {
    let inherited = r#"(kicad_symbol_lib
      (symbol "Base" (pin_names (offset 1))
        (symbol "Base_1_1" (pin passive line (at 0 0 0) (length 2.54)
          (name "N") (number "1"))))
      (symbol "Child" (extends "Base") (pin_names hide) (pin_numbers hide)))"#;
    let document = symbol_plot_document(inherited, "Child", None, 0)
        .expect("base settings govern inherited pins");
    assert_eq!(document.records[0].operations.len(), 3);
    let PlotterOperation::Text(name) = &document.records[0].operations[2] else {
        panic!("inherited pin name")
    };
    assert_eq!((name.text.as_str(), name.x, name.y), ("N", 3_540_000, 0));

    let overflow = r#"(kicad_symbol_lib (symbol "D" (pin_names (offset 0.508))
      (symbol "D_1_1" (pin passive line (at 9007199252.200991 0 0) (length 2.54)
        (name "N") (number "")))))"#;
    assert_eq!(
        symbol_plot_document(overflow, "D", None, 0)
            .expect_err("derived name coordinate exceeds safe integer")
            .kind,
        ErrorKind::UnexpectedToken
    );
}

#[test]
fn subnanometre_pin_rounding_and_malformed_effect_defaults_match_python() {
    let source = r#"(kicad_symbol_lib (symbol "D" (symbol "D_1_1"
      (text "body" (effects (font (thickness) (line_spacing) (color 1 2 3)
        (bold) (italic)) (hide)))
      (pin passive line (at 0.0000006 0 0) (length 0.0000006)
        (name "") (number "1")))))"#;
    let document = symbol_plot_document(source, "D", None, 0)
        .expect("Python-compatible defaults and rounding");
    let operations = &document.records[0].operations;
    let PlotterOperation::Text(body) = &operations[0] else {
        panic!("empty-list hide remains false")
    };
    assert!(!body.bold && !body.italic);
    assert_eq!(body.pen_width_nm, 152_400);
    let PlotterOperation::PlotPoly(pin) = &operations[1] else {
        panic!("pin geometry")
    };
    assert_eq!(pin.points, [[2, 0], [1, 0]]);
    let PlotterOperation::Text(number) = &operations[2] else {
        panic!("pin number")
    };
    assert_eq!(number.x, 1);
}

#[test]
fn selector_inventory_keeps_sparse_ids_and_source_inheritance_without_plotting() {
    let source = r#"(kicad_symbol_lib
      (symbol "Base"
        (symbol "Base_0_0" (circle (center 0 0) (radius 1)))
        (symbol "Base_3_1" (rectangle (start broken 0)))
        (symbol "Base_1_3") (symbol "Base_3_1"))
      (symbol "Middle" (extends "Base"))
      (symbol "Child" (extends "Middle"))
      (symbol "Own" (extends "Base") (symbol "Own_8_2")))"#;
    let inherited = symbol_plot_selectors(source, "Child").unwrap();
    assert_eq!(inherited.units, [1, 3]);
    assert_eq!(inherited.styles, [1, 3]);
    // Inventory must not depend on the malformed rectangle's geometry reader.
    assert!(symbol_plot_document(source, "Child", Some(3), 1).is_err());
    let own = symbol_plot_selectors(source, "Own").unwrap();
    assert_eq!(own.units, [8]);
    assert_eq!(own.styles, [2]);
}

#[test]
fn selector_inventory_common_empty_and_missing_inheritance_follow_source_defaults() {
    let source = r#"(kicad_symbol_lib
      (symbol "Common" (symbol "Common_0_0"))
      (symbol "Empty")
      (symbol "Missing" (extends "Absent"))
      (symbol "CycleA" (extends "CycleB"))
      (symbol "CycleB" (extends "CycleA")))"#;
    for name in ["Common", "Empty", "Missing", "CycleA"] {
        let inventory = symbol_plot_selectors(source, name).unwrap();
        assert_eq!(inventory.units, [1], "{name}");
        assert_eq!(inventory.styles, [1], "{name}");
        assert!(symbol_plot_document(source, name, Some(1), 1).is_ok());
    }
    assert!(symbol_plot_selectors(source, "common").is_err());
    assert!(symbol_plot_selectors(source, "").is_err());
    let duplicates = "(kicad_symbol_lib (symbol D) (symbol D))";
    assert!(symbol_plot_selectors(duplicates, "D").is_err());
}

#[test]
fn positive_body_styles_and_zero_alias_include_common_geometry_consistently() {
    let source = r#"(kicad_symbol_lib (symbol "D"
      (symbol "D_0_0" (circle (center 0 0) (radius 1)))
      (symbol "D_3_1" (circle (center 2 0) (radius 1)))
      (symbol "D_3_2" (circle (center 4 0) (radius 1)))))"#;
    let selectors = symbol_plot_selectors(source, "D").unwrap();
    assert_eq!(selectors.units, [3]);
    assert_eq!(selectors.styles, [1, 2]);
    let standard = symbol_plot_document(source, "D", Some(3), 1).unwrap();
    let alias = symbol_plot_document(source, "D", Some(3), 0).unwrap();
    assert_eq!(standard.records, alias.records);
    assert_eq!(standard.records.len(), 2);
    let alternate = symbol_plot_document(source, "D", Some(3), 2).unwrap();
    assert_eq!(alternate.records.len(), 2);
    assert_eq!(standard.records[0], alternate.records[0]);
    assert_ne!(standard.records[1], alternate.records[1]);
}
