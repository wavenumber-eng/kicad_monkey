use kicad_monkey_core::{SchematicDocument, SchematicPoint};

fn parse(source: &str) -> (SchematicDocument, kicad_monkey_core::SchematicDefinition) {
    SchematicDocument::parse_named_with_definition("selected.kicad_sch", source.into()).unwrap()
}

#[test]
fn native_placed_field_sizes_follow_loaded_grid_and_per_axis_safety_limits() {
    // KiCad10.0.5 parseEDA_TEXT: height then width;100nm/IU.
    // SetTextSize(enforce=true) clamps10..2_500_000IU after native loading.
    for (height, width, expected, coordinate_clamped, safety_clamped) in [
        ("0", "0", (10, 10), false, true),
        ("-1", "-2", (10, 10), false, true),
        (".001", ".002", (10, 20), false, false),
        ("1.25", "2.5", (12500, 25000), false, false),
        ("0.00094", "0.00106", (10, 11), false, true),
        ("250", "249", (2500000, 2490000), false, false),
        ("251", "500", (2500000, 2500000), false, true),
        ("1e308", "-1e308", (2500000, 10), true, true),
        ("1.25e+0", "2.5E0", (12500, 25000), false, false),
        ("5e-324", "0e-999", (10, 10), false, true),
    ] {
        let source = format!(
            r#"(kicad_sch(symbol(uuid p)(property "Size" "value"(effects(font(size {height} {width}))))))"#
        );
        let (document, _) = parse(&source);
        let rows = document
            .symbol_sources()
            .unwrap()
            .placed_fields_with_native_text_size(0)
            .unwrap();
        let size = rows[0].text_size.as_ref().unwrap().unwrap();
        assert_eq!(
            (size.height_iu, size.width_iu),
            expected,
            "{height} {width}"
        );
        assert_eq!(
            size.coordinate_clamped, coordinate_clamped,
            "{height} {width}"
        );
        assert_eq!(size.safety_clamped, safety_clamped, "{height} {width}");
        if coordinate_clamped || safety_clamped {
            assert!(size.normalized);
        }
    }
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test checks independent field size facets across symbol properties"
)]
fn native_field_size_is_an_independent_original_property_facet() {
    let source = r#"(kicad_sch(symbol(uuid p)
      (property "Reference" "U1"(at 5 8 90)(effects(font(size 0 0))hide))
      (property "Reference" "duplicate"(at 9 10 0)(effects(font(size 1.25 2.5))))
      (property "NoEffects" "unchanged")
      (property "NoSize" "unchanged"(effects(font(face "Test"))))))"#;
    let (document, _) = parse(source);
    let view = document.symbol_sources().unwrap();
    let raw = view.placed_fields(0).unwrap();
    let rows = view.placed_fields_with_native_text_size(0).unwrap();
    assert_eq!(rows.len(), raw.len());
    for (row, raw) in rows.iter().zip(&raw) {
        assert_eq!(row.source.ordinal, raw.ordinal);
        assert_eq!(row.source.source_range, raw.source_range);
        assert_eq!(row.source.field, raw.field);
        assert!(source[row.source.source_range.clone()].starts_with("(property "));
    }
    let hidden = rows[0].source.field.as_ref().unwrap();
    assert!(!hidden.visible);
    assert_eq!(
        hidden.at,
        Some(SchematicPoint {
            x_iu: 50000,
            y_iu: 80000
        })
    );
    assert_eq!(hidden.angle_degrees, 90.0);
    let font = &hidden.effects.as_ref().unwrap().font;
    assert_eq!((font.size_y, font.size_x), (0.0, 0.0));
    assert_eq!(rows[0].text_size.as_ref().unwrap().unwrap().height_iu, 10);
    assert!(!rows[1].text_size.as_ref().unwrap().unwrap().normalized);
    assert_eq!(rows[2].text_size, Ok(None));
    assert_eq!(rows[3].text_size, Ok(None));
    assert!(
        view.placed_fields_with_native_text_size(99)
            .unwrap()
            .is_empty()
    );
    assert_eq!(document.source(), source);
    assert_eq!(view.placed_fields(0).unwrap()[0].field, raw[0].field);
}

#[test]
fn native_field_size_replays_ordered_assignments_without_constructor_guess() {
    let source = r#"(kicad_sch(symbol(uuid p)
      (property "Size" "last wins"(effects(font(size 0 0)(size 1 2)))
        (effects(font(size 3 4))(font(face "Test")))
        (effects(font(size 5 6)))(effects(font(face "No size"))))
      (property "Absent" "no default guess"(effects(font(face "Test"))))))"#;
    let (document, _) = parse(source);
    let rows = document
        .symbol_sources()
        .unwrap()
        .placed_fields_with_native_text_size(0)
        .unwrap();
    let size = rows[0].text_size.as_ref().unwrap().unwrap();
    assert_eq!((size.height_iu, size.width_iu), (50000, 60000));
    assert_eq!(
        rows[0]
            .source
            .field
            .as_ref()
            .unwrap()
            .effects
            .as_ref()
            .unwrap()
            .font
            .size_y,
        0.0
    );
    assert_eq!(rows[1].text_size, Ok(None));
}

#[test]
fn native_field_size_refuses_non_native_tokens_and_retains_original_siblings() {
    for effects in [
        r#"(effects(font(size "0" 0)))"#,
        "(effects(font(size +1 1)))",
        "(effects(font(size 1e999 1)))",
        "(effects(font(size 1e-999 1)))",
        "(effects(font(size NaN 1)))",
        "(effects(font(size 1)))",
        "(effects(font(size 1 2 3)))",
        "(effects(font(size(value 1)2)))",
        r#"("effects"(font(size 0 0)))"#,
        r#"(effects("font"(size 0 0)))"#,
        r#"(effects(font("size" 0 0)))"#,
        r#"(effects(font(size "0" 0)(size 1 2)))"#,
        "(effects(font(size 1\u{000b}2)))",
        "(effects(font(size 1\u{000c}2)))",
        "(effects(font(size 1\u{00a0}2)))",
        "(effects(font\u{00a0}(size 1 2)))",
        "(effects(\u{00a0}font(size 1 2)))",
    ] {
        let source = format!(
            r#"(kicad_sch(symbol(uuid p)(property "Bad" "value"{effects})
          (property "Good" "value"(effects(font(size 1 2))))))"#
        );
        let (document, _) = parse(&source);
        let rows = document
            .symbol_sources()
            .unwrap()
            .placed_fields_with_native_text_size(0)
            .unwrap();
        assert_eq!(rows.len(), 2, "{effects}");
        assert_eq!(
            rows[0].text_size.as_ref().unwrap_err().kind,
            kicad_monkey_core::SourceBundleErrorKind::Schematic,
            "{effects}"
        );
        let good = rows[1].text_size.as_ref().unwrap().unwrap();
        assert_eq!((good.height_iu, good.width_iu), (10000, 20000), "{effects}");
        assert!(source[rows[0].source.source_range.clone()].contains("\"Bad\""));
        assert_eq!(document.source(), source);
    }
}

#[test]
fn native_field_size_preserves_unicode_quoted_values_and_comment_text() {
    let source = "(kicad_sch(symbol(uuid p)(property \"Unicode \u{00a0}\u{96ea}\" \"value\"\n(effects(font(size 1\n # comment \u{00a0}\u{96ea}\n 2))))))";
    let (document, _) = parse(source);
    let rows = document
        .symbol_sources()
        .unwrap()
        .placed_fields_with_native_text_size(0)
        .unwrap();
    let size = rows[0].text_size.as_ref().unwrap().unwrap();
    assert_eq!((size.height_iu, size.width_iu), (10000, 20000));
    assert_eq!(
        rows[0].source.field.as_ref().unwrap().key,
        "Unicode \u{00a0}\u{96ea}"
    );
    assert_eq!(document.source(), source);
}

#[test]
fn native_field_frames_toggle_axes_and_transform_justification_without_font_metrics() {
    // Native SCH_FIELD GetDrawRotation/IsHorizJustifyFlipped/IsVertJustifyFlipped
    // (10.0.8): a 90/270 parent toggles authored horizontal/vertical text, and
    // the parent's TRANSFORM (the identity at 0) carries the text box. These
    // explicit signed-axis/alignment witnesses do not use the implementation
    // transform; kicad-cli 10.0.8 plots them (synthetic case
    // text_placement/symbol_fields). Tuple per authored 0/90: native readable
    // angle, H flip, V flip.
    let cases = [
        (0, "", [(0, false, false), (90, false, false)]),
        (90, "", [(90, false, false), (0, true, true)]),
        (180, "", [(0, true, true), (90, true, true)]),
        (270, "", [(90, true, true), (0, false, false)]),
        (0, "(mirror x)", [(0, false, true), (90, true, false)]),
        (90, "(mirror x)", [(90, true, false), (0, true, false)]),
        (180, "(mirror x)", [(0, true, false), (90, false, true)]),
        (270, "(mirror x)", [(90, false, true), (0, false, true)]),
        (0, "(mirror y)", [(0, true, false), (90, false, true)]),
        (90, "(mirror y)", [(90, false, true), (0, false, true)]),
        (180, "(mirror y)", [(0, false, true), (90, true, false)]),
        (270, "(mirror y)", [(90, true, false), (0, true, false)]),
    ];
    for (angle, mirror, expected) in cases {
        let (document, definition) = parse(&format!(
            r#"(kicad_sch (symbol (uuid p) (at 10 20 {angle}) {mirror}
          (property "Horizontal" "x" (at 10 18 0) (effects (justify left top)))
          (property "Vertical" "x" (at 10 22 90) (effects (justify left top)))))"#
        ));
        for (row, expected) in document
            .symbol_sources()
            .unwrap()
            .placed_fields(0)
            .unwrap()
            .into_iter()
            .zip(expected)
        {
            let field = row.field.unwrap();
            let frame = field.effective_frame(&definition.symbols[0]).unwrap();
            assert_eq!(
                (
                    frame.angle_degrees,
                    frame.horizontal_flipped,
                    frame.vertical_flipped
                ),
                expected,
                "{angle} {mirror} {}",
                field.key
            );
        }
    }
    let (document, definition) =
        parse("(kicad_sch (symbol (at 0 0 45) (property \"Bad\" \"x\" (at 0 0 0))))");
    assert!(
        document.symbol_sources().unwrap().placed_fields(0).unwrap()[0]
            .field
            .as_ref()
            .unwrap()
            .effective_frame(&definition.symbols[0])
            .is_err()
    );
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test checks partial pin facts under malformed sibling records"
)]
fn partial_pin_facts_keep_uuid_and_number_independent_of_full_record_failure() {
    let source = r#"(kicad_sch (symbol (uuid placed)
      (pin (uuid Native-A))
      (pin 123 (uuid Native-B))
      (pin "" (uuid Native-C))
      (pin "4" (uuid (bad)))
      (pin "5" (uuid Native-D) (uuid Native-E))
      (pin "6" (uuid " Native-F ") (alternate (bad)))
      (pin "7" (uuid Native-G))
      (pin "8")
      (pin "9" (uuid ""))
      (pin "10" extra (uuid Native-H))
      (pin (uuid Native-I) "11")))"#;
    let (document, _) = parse(source);
    let rows = document.symbol_sources().unwrap().placed_pins(0).unwrap();
    assert_eq!(rows.len(), 11);
    assert_eq!(rows[0].uuid.as_ref().unwrap().as_deref(), Some("Native-A"));
    assert_eq!(rows[0].number.as_ref().unwrap(), &None);
    assert!(rows[0].pin.is_err());
    assert_eq!(rows[1].uuid.as_ref().unwrap().as_deref(), Some("Native-B"));
    assert!(rows[1].number.is_err() && rows[1].pin.is_err());
    assert_eq!(rows[2].number.as_ref().unwrap().as_deref(), Some(""));
    assert!(rows[2].pin.is_ok());
    for (index, number) in [(3, "4"), (4, "5")] {
        assert!(rows[index].uuid.is_err() && rows[index].pin.is_err());
        assert_eq!(
            rows[index].number.as_ref().unwrap().as_deref(),
            Some(number)
        );
    }
    assert_eq!(
        rows[5].uuid.as_ref().unwrap().as_deref(),
        Some(" Native-F ")
    );
    assert_eq!(rows[5].number.as_ref().unwrap().as_deref(), Some("6"));
    assert!(rows[5].pin.is_err());
    assert_eq!(rows[6].pin.as_ref().unwrap().uuid, "Native-G");
    assert_eq!(rows[7].uuid.as_ref().unwrap(), &None);
    assert_eq!(rows[8].uuid.as_ref().unwrap().as_deref(), Some(""));
    assert!(rows[9].number.is_err());
    assert!(
        rows[9].pin.is_ok(),
        "complete projection retains its prior permissive shape behavior"
    );
    assert!(rows[10].number.is_err() && rows[10].pin.is_err());
    assert_eq!(rows[10].uuid.as_ref().unwrap().as_deref(), Some("Native-I"));
    let original_rows = [
        r#"(pin (uuid Native-A))"#,
        r#"(pin 123 (uuid Native-B))"#,
        r#"(pin "" (uuid Native-C))"#,
        r#"(pin "4" (uuid (bad)))"#,
        r#"(pin "5" (uuid Native-D) (uuid Native-E))"#,
        r#"(pin "6" (uuid " Native-F ") (alternate (bad)))"#,
        r#"(pin "7" (uuid Native-G))"#,
        r#"(pin "8")"#,
        r#"(pin "9" (uuid ""))"#,
        r#"(pin "10" extra (uuid Native-H))"#,
        r#"(pin (uuid Native-I) "11")"#,
    ];
    for (ordinal, row) in rows.iter().enumerate() {
        assert_eq!(row.ordinal, ordinal);
        assert_eq!(&source[row.source_range.clone()], original_rows[ordinal]);
    }
}

#[test]
fn direct_library_source_lookup_reuses_exact_before_alias_and_first_exact_row() {
    let (document, _) = parse(
        r#"(kicad_sch (lib_symbols
      (symbol "Demo:Base") (symbol "Base" (property "Value" "first"))
      (symbol "Base" (property "Value" "second")) (symbol "Demo:Only")))"#,
    );
    let view = document.symbol_sources().unwrap();
    let selected = view.library_symbol_source_for_key("Base").unwrap();
    assert_eq!(selected.form.ordinal, 1);
    assert!(selected.form.source.contains("first"));
    assert_eq!(
        view.library_symbol_source_for_key("Only").unwrap().name,
        "Demo:Only"
    );
    assert!(view.library_symbol_source_for_key("Missing").is_none());
}

#[test]
fn exact_definition_names_precede_earlier_basename_aliases_and_keep_borrowed_source() {
    let source = r#"(kicad_sch (uuid root)
      (lib_symbols
        (symbol "A:R" (property "Value" "first")
          (symbol "R_1_1" (pin passive line (at 1 2 0) (number "1"))))
        (symbol "B:R" (property "Value" "second")
          (symbol "R_1_1" (pin passive line (at 3 4 0) (number "2"))))
        (symbol "A:N:R" (property "Value" "nested alias"))
        (symbol "N:R" (property "Value" "exact nested name")))
      (symbol (lib_id "B:R") (uuid b))
      (symbol (lib_id "B:R") (lib_name "A:R") (uuid override))
      (symbol (lib_id "N:R") (uuid nested))
      (symbol (lib_id "R") (uuid fallback)))"#;
    let (document, definition) = parse(source);
    let view = document.symbol_sources().unwrap();
    assert_eq!((view.placed_count(), view.library_count()), (4, 4));
    for (ordinal, expected) in [(0, "B:R"), (1, "A:R"), (2, "N:R"), (3, "A:R")] {
        let selected = view
            .selected_library_symbol_source(ordinal)
            .unwrap()
            .unwrap();
        assert_eq!(selected.name, expected);
        assert_eq!(
            definition
                .library_symbol_for_placement(&definition.symbols[ordinal])
                .unwrap()
                .name,
            expected
        );
        assert_eq!(
            &document.source()[selected.form.source_range.clone()],
            selected.form.source
        );
        assert_eq!(
            view.library_symbol_source(selected.form.ordinal)
                .unwrap()
                .name,
            expected
        );
    }
    let selected = definition
        .library_pin_symbol_for_placement(&definition.symbols[0])
        .unwrap();
    assert_eq!(selected.subsymbols[0].pins[0].number, "2");
    assert!(view.placed_symbol_source(4).is_none());
    assert!(view.selected_library_symbol_source(4).unwrap().is_none());
    for name in ["123", "001", "1e3"] {
        let (document, definition) = parse(&format!(
            r#"(kicad_sch (lib_symbols (symbol "{name}")) (symbol (lib_id {name})))"#
        ));
        let view = document.symbol_sources().unwrap();
        assert_eq!(
            view.selected_library_symbol_source(0)
                .unwrap()
                .unwrap()
                .name,
            name
        );
        assert_eq!(
            definition
                .library_symbol_for_placement(&definition.symbols[0])
                .unwrap()
                .name,
            name
        );
    }
}

#[test]
fn modern_body_style_and_legacy_convert_are_native_order_aliases() {
    for (forms, expected) in [
        ("", 1),
        ("(body_style 2)", 2),
        ("(convert 3)", 3),
        ("(convert 2) (body_style 3)", 3),
        ("(body_style 2) (convert 3)", 3),
    ] {
        let (_, definition) = parse(&format!("(kicad_sch (symbol (uuid p) {forms}))"));
        assert_eq!(definition.symbols[0].convert, expected, "{forms}");
        assert_eq!(
            definition
                .effective_symbol_base(0, "selected", None, None)
                .unwrap()
                .unwrap()
                .convert,
            expected
        );
    }
    assert!(
        SchematicDocument::parse("(kicad_sch (symbol (body_style bad) (convert 2)))".into())
            .is_err(),
        "a later alias must not hide an earlier malformed declaration"
    );
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test asserts placed field positions, effects, visibility, and order"
)]
fn placed_fields_retain_native_positions_effects_hide_and_declaration_order() {
    let source = r#"(kicad_sch (symbol (uuid p)
      (property "Reference" "U1" (at 0.12345 -2 90)
        (show_name yes) (effects (font (face "Test") (size 1 2) (thickness 0.2) bold italic
          (color 1 2 3 0.5)) (justify left top) (hide no)))
      (property "Blank" "" (at 3 4) (effects (font (size 1.27 1.27)) hide))
      (property "Mixed Case" "last" (hide yes))))"#;
    let (document, _) = parse(source);
    let view = document.symbol_sources().unwrap();
    let fields = view.placed_fields(0).unwrap();
    assert_eq!(
        fields.iter().map(|field| field.ordinal).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    let first = fields[0].field.as_ref().unwrap();
    assert_eq!(
        (first.key.as_str(), first.value.as_str()),
        ("Reference", "U1")
    );
    assert_eq!(
        first.at,
        Some(SchematicPoint {
            x_iu: 1234,
            y_iu: -20000
        })
    );
    assert_eq!(first.angle_degrees, 90.0);
    assert!(first.visible && first.show_name && !first.private);
    let effects = first.effects.as_ref().unwrap();
    assert_eq!((effects.font.size_x, effects.font.size_y), (2.0, 1.0));
    assert_eq!(effects.font.face.as_deref(), Some("Test"));
    assert!(effects.font.bold && effects.font.italic);
    assert_eq!(effects.font.thickness, Some(0.2));
    assert_eq!(effects.justify, ["left", "top"]);
    assert_eq!(effects.font.color.unwrap().alpha, 0.5);
    assert!(document.source()[effects.source_range.clone().unwrap()].starts_with("(effects"));
    assert!(
        document.source()[fields[0].source_range.clone()].starts_with("(property \"Reference\"")
    );
    let blank = fields[1].field.as_ref().unwrap();
    assert_eq!(blank.value, "");
    assert!(!blank.visible);
    assert!(!fields[2].field.as_ref().unwrap().visible);
}

#[test]
fn malformed_field_display_is_one_record_error_and_private_prefix_stays_source_typed() {
    let (document, definition) = parse(
        r#"(kicad_sch (symbol (uuid p)
      (property "Bad" "value survives" (at bad 2))
      (property private "Internal" "secret" (effects (font (size 1 1)) (hide)))
      (property "Good" "survives" (at 1 2))))"#,
    );
    let fields = document.symbol_sources().unwrap().placed_fields(0).unwrap();
    assert_eq!(fields.len(), 3);
    assert_eq!(
        fields[0].field.as_ref().unwrap_err().source_path.as_deref(),
        Some("selected.kicad_sch")
    );
    let private = fields[1].field.as_ref().unwrap();
    assert_eq!(
        (private.key.as_str(), private.value.as_str()),
        ("Internal", "secret")
    );
    assert!(private.private && !private.visible);
    assert_eq!(fields[2].field.as_ref().unwrap().value, "survives");
    assert_eq!(
        definition
            .effective_symbol_base(0, "selected", None, None)
            .unwrap()
            .unwrap()
            .fields["Internal"],
        "secret"
    );
}

#[test]
fn older_cached_definitions_reparse_for_the_body_style_semantic_change() {
    use kicad_monkey_core::{ParsedSchematicDefinition, SchematicDefinitionCacheError};
    let source = "(kicad_sch (symbol (uuid p) (body_style 2)))";
    let parsed = ParsedSchematicDefinition::parse_named("cached.kicad_sch", source).unwrap();
    let packet = parsed.encode().unwrap();
    let mut packet: serde_json::Value = serde_json::from_slice(&packet).unwrap();
    assert_eq!(packet["version"], 3);
    packet["version"] = 2.into();
    assert!(matches!(
        ParsedSchematicDefinition::replay(
            "cached.kicad_sch",
            source,
            &serde_json::to_vec(&packet).unwrap()
        ),
        Err(SchematicDefinitionCacheError::Miss(_))
    ));
}

#[test]
fn raw_placed_pin_rows_keep_duplicate_numbers_uuids_and_inactive_units() {
    let (document, _) = parse(
        r#"(kicad_sch
      (lib_symbols (symbol "D:Multi"
        (symbol "Multi_1_1" (pin passive line (number "1")))
        (symbol "Multi_2_2" (pin passive line (number "2")))))
      (symbol (lib_id "D:Multi") (uuid p) (unit 2) (body_style 2)
        (pin "1" (uuid duplicate))
        (pin "1" (uuid duplicate) (alternate "SCL"))
        (pin "2" (uuid active))
        (pin "unused" (uuid unmatched))))"#,
    );
    let view = document.symbol_sources().unwrap();
    let pins = view.placed_pins(0).unwrap();
    assert_eq!(
        pins.iter().map(|pin| pin.ordinal).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    let pins = pins
        .iter()
        .map(|row| row.pin.as_ref().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        pins.iter()
            .map(|pin| pin.number.as_str())
            .collect::<Vec<_>>(),
        ["1", "1", "2", "unused"]
    );
    assert_eq!(pins[0].uuid, pins[1].uuid);
    assert_eq!(pins[1].alternate.as_deref(), Some("SCL"));
    assert!(view.placed_pins(99).unwrap().is_empty());
}

#[test]
fn malformed_authored_pin_selectors_are_local_errors_not_optional_absence() {
    let (document, _) = parse(
        r#"(kicad_sch (symbol (uuid p)
      (pin "1" (uuid (bad)))
      (pin "2" (alternate))
      (pin "3" (uuid first) (uuid second))
      (pin "4")
      (pin "5" (uuid "Native-MiXeD-ID") (alternate "SCL"))))"#,
    );
    let pins = document.symbol_sources().unwrap().placed_pins(0).unwrap();
    assert_eq!(pins.len(), 5);
    assert!(pins[..3].iter().all(|row| row.pin.is_err()));
    assert_eq!(
        pins[3].pin.as_ref().unwrap().uuid,
        "",
        "an actually absent native UUID remains supported"
    );
    let good = pins[4].pin.as_ref().unwrap();
    assert_eq!(good.uuid, "Native-MiXeD-ID");
    assert_eq!(good.alternate.as_deref(), Some("SCL"));
    assert_eq!(pins[4].ordinal, 4);
}

#[test]
fn malformed_authored_library_keys_do_not_become_absent_selections() {
    let (document, _) = parse(
        r#"(kicad_sch
      (lib_symbols (symbol "D:R"))
      (symbol (uuid bad) (lib_id (bad)))
      (symbol (uuid ambiguous) (lib_id "D:R") (lib_id "Other:R"))
      (symbol (uuid missing))
      (symbol (uuid good) (lib_id "D:R")))"#,
    );
    let view = document.symbol_sources().unwrap();
    assert!(view.selected_library_symbol_source(0).is_err());
    assert!(view.selected_library_symbol_source(1).is_err());
    assert!(view.selected_library_symbol_source(2).unwrap().is_none());
    assert_eq!(
        view.selected_library_symbol_source(3)
            .unwrap()
            .unwrap()
            .name,
        "D:R"
    );
}

#[test]
fn malformed_position_or_visibility_is_one_field_error_without_scalar_reinterpretation() {
    let (document, _) = parse(
        r#"(kicad_sch (symbol (uuid p)
      (property "Nested" "x" (at (bad) 1 2))
      (property "Extra" "x" (at 1 2 3 4))
      (property "Hide" "x" (hide (bad)))
      (property "Show" "x" (show_name unknown))
      (property "Good" "x" (at 1 2 3) (show_name no))))"#,
    );
    let fields = document.symbol_sources().unwrap().placed_fields(0).unwrap();
    assert!(fields[..4].iter().all(|row| row.field.is_err()));
    let good = fields[4].field.as_ref().unwrap();
    assert_eq!(
        good.at,
        Some(SchematicPoint {
            x_iu: 10000,
            y_iu: 20000
        })
    );
    assert_eq!(good.angle_degrees, 3.0);
    assert!(good.visible && !good.show_name);
}

#[test]
fn standalone_base_queries_select_project_path_without_named_variant_projection() {
    let (_, definition) = parse(
        r#"(kicad_sch (uuid root)
      (symbol (uuid p) (unit 1) (in_bom no) (on_board no) (dnp no)
        (property "Reference" "U?") (property "Value" "base")
        (instances
          (project "other" (path "/root" (reference "WRONG") (unit 9)))
          (project "selected" (path "/root" (reference "U3") (unit 2)
            (variant (name "NotSelected") (dnp yes) (in_bom yes)
              (field (name "Value") (value "variant"))))))))"#,
    );
    let effective = definition
        .effective_symbol_base(0, "selected", None, None)
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            effective.reference.as_str(),
            effective.unit,
            effective.value.as_str()
        ),
        ("U3", 2, "base")
    );
    assert!(!effective.dnp && !effective.in_bom && !effective.on_board);
    assert_eq!(effective.instance_project.as_deref(), Some("selected"));
    assert_eq!(
        definition.symbols[0].instances[1].variants.len(),
        1,
        "authored variants remain available as raw source"
    );
    assert!(
        definition
            .effective_symbol_base(1, "selected", None, None)
            .unwrap()
            .is_none()
    );
}

#[test]
fn standalone_base_queries_reuse_legacy_and_explicit_occurrence_selection() {
    let (_, definition) = parse(
        r#"(kicad_sch (uuid root)
      (symbol (uuid old) (unit 9) (property "Reference" "U?"))
      (symbol (uuid modern) (unit 9)
        (instances (project "selected"
          (path "/root/child" (reference "U8") (unit 3)))))
      (symbol_instances (path "/old" (reference "U7") (unit 2))))"#,
    );
    let old = definition
        .effective_symbol_base(0, "selected", None, None)
        .unwrap()
        .unwrap();
    assert_eq!((old.reference.as_str(), old.unit), ("U7", 2));
    let modern = definition
        .effective_symbol_base(1, "selected", Some("/root/child"), Some("/child/"))
        .unwrap()
        .unwrap();
    assert_eq!((modern.reference.as_str(), modern.unit), ("U8", 3));
}

#[test]
fn ambiguous_instance_is_local_and_missing_libraries_keep_fields_queryable() {
    let (document, definition) = parse(
        r#"(kicad_sch (uuid root)
      (symbol (uuid bad) (lib_id "Missing:Body")
        (property "Value" "visible")
        (instances (project "selected"
          (path "/root" (reference "U1") (unit 1))
          (path "/root" (reference "U2") (unit 2)))))
      (symbol (uuid good) (property "Reference" "R1")))"#,
    );
    assert!(
        definition
            .effective_symbol_base(0, "selected", None, None)
            .unwrap_err()
            .message
            .contains("ambiguous")
    );
    let good = definition
        .effective_symbol_base(1, "selected", None, None)
        .unwrap()
        .unwrap();
    assert_eq!(good.reference, "R1");
    let view = document.symbol_sources().unwrap();
    assert!(view.selected_library_symbol_source(0).unwrap().is_none());
    assert_eq!(
        view.placed_fields(0).unwrap()[0]
            .field
            .as_ref()
            .unwrap()
            .value,
        "visible"
    );
    assert_eq!(view.placed_symbol_source(1).unwrap().ordinal, 1);
}
