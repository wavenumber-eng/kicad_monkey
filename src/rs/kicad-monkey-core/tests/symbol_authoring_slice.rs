use kicad_monkey_core::{
    AuthoredPinAlternate, AuthoredPinElectricalType, AuthoredPinGraphicStyle,
    AuthoredPinOrientation, AuthoredSymbol, AuthoredSymbolBodyStyles, AuthoredSymbolColor,
    AuthoredSymbolFill, AuthoredSymbolItem, AuthoredSymbolLibrary, AuthoredSymbolLineStyle,
    AuthoredSymbolPin, AuthoredSymbolPoint, AuthoredSymbolPowerKind, AuthoredSymbolProperty,
    AuthoredSymbolShape, AuthoredSymbolShapeGeometry, AuthoredSymbolStroke, AuthoredSymbolText,
    AuthoredSymbolTextBox, AuthoredSymbolTextEffects, AuthoredSymbolTextHorizontal,
    AuthoredSymbolTextVertical, AuthoredSymbolUnit, ErrorKind, SymbolAuthoringLimits,
    SymbolLibraryView, escape_lib_item_name, parse, prettify_kicad_source, unescape_lib_item_name,
};

/// The fixture library after KiCad 10.0 loaded and saved it
/// (`kicad-cli sym upgrade --force`), with KiCad's Windows CRLF line breaks
/// stored as LF.
const KICAD_SAVED: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/data/symbol_authoring_kicad_saved.kicad_sym"
));

fn p(x_mm: f64, y_mm: f64) -> AuthoredSymbolPoint {
    AuthoredSymbolPoint::new((x_mm * 1e6).round() as i64, (y_mm * 1e6).round() as i64)
}

fn stroke(width_nm: i64) -> AuthoredSymbolStroke {
    AuthoredSymbolStroke {
        width_nm,
        style: AuthoredSymbolLineStyle::Default,
        color: None,
    }
}

fn shape(geometry: AuthoredSymbolShapeGeometry, fill: AuthoredSymbolFill) -> AuthoredSymbolItem {
    AuthoredSymbolItem::Shape(AuthoredSymbolShape {
        geometry,
        stroke: stroke(254_000),
        fill,
        private: false,
    })
}

fn hidden(name: &str, value: &str) -> AuthoredSymbolProperty {
    let mut property = AuthoredSymbolProperty::new(name, value);
    property.hidden = true;
    property
}

fn properties() -> Vec<AuthoredSymbolProperty> {
    let mut reference = AuthoredSymbolProperty::new("Reference", "U");
    reference.at = p(-5.08, 6.35);
    reference.effects.horizontal = AuthoredSymbolTextHorizontal::Left;
    let mut value = AuthoredSymbolProperty::new("Value", "DUAL_GATE");
    value.at = p(-5.08, -6.35);
    value.angle_deg = 90.0;
    value.effects.vertical = AuthoredSymbolTextVertical::Bottom;
    let mut mpn = hidden("MPN", "X-123 \"rev\\b\"");
    mpn.show_name = true;
    mpn.do_not_autoplace = true;
    mpn.effects = AuthoredSymbolTextEffects {
        face: Some("Arial".into()),
        bold: true,
        italic: true,
        thickness_nm: Some(304_800),
        color: Some(AuthoredSymbolColor {
            red: 200,
            green: 10,
            blue: 0,
            alpha: 0.5,
        }),
        ..AuthoredSymbolTextEffects::default()
    };
    vec![
        reference,
        value,
        hidden("Footprint", "Package_SO:SOIC-8"),
        hidden("Datasheet", "~"),
        hidden("Description", "Two gates\nsecond line"),
        mpn,
    ]
}

fn body() -> Vec<AuthoredSymbolItem> {
    vec![
        shape(
            AuthoredSymbolShapeGeometry::Rectangle {
                start: p(-5.08, 5.08),
                end: p(5.08, -5.08),
                corner_radius_nm: 0,
            },
            AuthoredSymbolFill::Background,
        ),
        shape(
            AuthoredSymbolShapeGeometry::Rectangle {
                start: p(-2.54, 2.54),
                end: p(2.54, 1.27),
                corner_radius_nm: 254_000,
            },
            AuthoredSymbolFill::Color(AuthoredSymbolColor::opaque(0, 128, 255)),
        ),
    ]
}

/// Shapes in the order KiCad sorts them on save, so its save is byte-identical.
fn gate() -> Vec<AuthoredSymbolItem> {
    let mut items = vec![
        shape(
            AuthoredSymbolShapeGeometry::Polyline {
                points: (0..12)
                    .map(|i| p(-3.81 + f64::from(i) * 0.635, -4.445))
                    .collect(),
            },
            AuthoredSymbolFill::None,
        ),
        shape(
            AuthoredSymbolShapeGeometry::Bezier {
                points: [
                    p(-2.54, -2.54),
                    p(-1.27, -1.27),
                    p(1.27, -3.81),
                    p(2.54, -2.54),
                ],
            },
            AuthoredSymbolFill::None,
        ),
        shape(
            AuthoredSymbolShapeGeometry::Arc {
                start: p(-1.27, 0.0),
                mid: p(0.0, 1.27),
                end: p(1.27, 0.0),
            },
            AuthoredSymbolFill::None,
        ),
        shape(
            AuthoredSymbolShapeGeometry::Circle {
                center: p(0.0, -1.905),
                radius_nm: 635_000,
            },
            AuthoredSymbolFill::Outline,
        ),
        AuthoredSymbolItem::Text(AuthoredSymbolText {
            text: "A~{EN}".into(),
            at: p(0.0, 3.81),
            angle_deg: 90.0,
            private: false,
            effects: AuthoredSymbolTextEffects::default(),
        }),
    ];
    items.extend(gate_pins().into_iter().map(AuthoredSymbolItem::Pin));
    items
}

fn gate_pins() -> Vec<AuthoredSymbolPin> {
    let mut input = AuthoredSymbolPin::new("1", "IN", p(-7.62, 0.0), AuthoredPinOrientation::Right);
    input.electrical_type = AuthoredPinElectricalType::Input;
    input.alternates = vec![
        AuthoredPinAlternate {
            name: "SDA".into(),
            electrical_type: AuthoredPinElectricalType::Bidirectional,
            graphic_style: AuthoredPinGraphicStyle::Line,
        },
        AuthoredPinAlternate {
            name: "CLK".into(),
            electrical_type: AuthoredPinElectricalType::Input,
            graphic_style: AuthoredPinGraphicStyle::Clock,
        },
    ];
    let mut output =
        AuthoredSymbolPin::new("2", "~{OUT}", p(7.62, 0.0), AuthoredPinOrientation::Left);
    output.electrical_type = AuthoredPinElectricalType::OpenCollector;
    output.graphic_style = AuthoredPinGraphicStyle::Inverted;
    let mut power = AuthoredSymbolPin::new("8", "VCC", p(0.0, 7.62), AuthoredPinOrientation::Down);
    power.electrical_type = AuthoredPinElectricalType::PowerIn;
    power.hidden = true;
    power.length_nm = 1_270_000;
    power.name_size_nm = 1_016_000;
    vec![input, output, power]
}

fn text_box() -> AuthoredSymbolItem {
    AuthoredSymbolItem::TextBox(AuthoredSymbolTextBox {
        text: "wrapped note".into(),
        start: p(-3.81, 2.54),
        end: p(3.81, -1.27),
        angle_deg: 0.0,
        margins_nm: [254_000, 254_000, 254_000, 254_000],
        stroke: AuthoredSymbolStroke {
            width_nm: -254_000,
            style: AuthoredSymbolLineStyle::Dash,
            color: Some(AuthoredSymbolColor::opaque(255, 0, 0)),
        },
        fill: AuthoredSymbolFill::None,
        private: false,
        effects: AuthoredSymbolTextEffects {
            horizontal: AuthoredSymbolTextHorizontal::Left,
            vertical: AuthoredSymbolTextVertical::Top,
            ..AuthoredSymbolTextEffects::default()
        },
    })
}

fn gate_symbol() -> AuthoredSymbol {
    let mut symbol = AuthoredSymbol::new("DUAL_GATE");
    symbol.body_styles = AuthoredSymbolBodyStyles::DeMorgan;
    symbol.show_pin_numbers = false;
    symbol.jumper_pin_groups = vec![vec!["5".into(), "6".into()]];
    symbol.properties = properties();
    symbol.units_locked = true;
    symbol.keywords = "gate logic".into();
    symbol.footprint_filters = vec!["SOIC*".into(), "My Filter*".into()];
    symbol.unit_names.insert(1, "Gate A".into());
    let unit = |unit, body_style, items| AuthoredSymbolUnit {
        unit,
        body_style,
        items,
    };
    let second = AuthoredSymbolPin::new("3", "B", p(-7.62, 0.0), AuthoredPinOrientation::Right);
    symbol.units = vec![
        unit(2, 1, vec![AuthoredSymbolItem::Pin(second)]),
        unit(1, 2, vec![text_box()]),
        unit(1, 1, gate()),
        unit(0, 0, body()),
    ];
    symbol
}

fn power_symbol() -> AuthoredSymbol {
    let mut symbol = AuthoredSymbol::new("GND/Local");
    symbol.power = Some(AuthoredSymbolPowerKind::Local);
    symbol.body_styles = AuthoredSymbolBodyStyles::Named(vec!["Plain".into(), "Fancy".into()]);
    symbol.show_pin_names = false;
    symbol.pin_name_offset_nm = 0;
    symbol.exclude_from_sim = true;
    symbol.in_bom = false;
    symbol.on_board = false;
    symbol.in_pos_files = false;
    symbol.duplicate_pin_numbers_are_jumpers = true;
    symbol.embedded_fonts = false;
    symbol.properties = vec![
        AuthoredSymbolProperty::new("Reference", "#PWR"),
        AuthoredSymbolProperty::new("Value", "GND"),
        hidden("Footprint", ""),
        hidden("Datasheet", ""),
        hidden("Description", ""),
    ];
    let mut pin = AuthoredSymbolPin::new("1", "GND", p(0.0, 0.0), AuthoredPinOrientation::Down);
    pin.electrical_type = AuthoredPinElectricalType::PowerIn;
    pin.length_nm = 0;
    symbol.units = vec![AuthoredSymbolUnit {
        unit: 1,
        body_style: 1,
        items: vec![AuthoredSymbolItem::Pin(pin)],
    }];
    symbol
}

fn fixture() -> AuthoredSymbolLibrary {
    AuthoredSymbolLibrary {
        symbols: vec![gate_symbol(), power_symbol()],
        ..AuthoredSymbolLibrary::default()
    }
}

fn publish_for_independent_oracle(name: &str, source: &str) {
    let Some(directory) = std::env::var_os("KM_AUTHORING_OUTPUT_DIR") else {
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    std::fs::create_dir_all(&directory).expect("create independent-oracle output directory");
    std::fs::write(directory.join(name), source).expect("write independent-oracle source");
}

#[test]
fn written_library_is_what_kicad_saves() {
    let text = fixture()
        .canonical_text(SymbolAuthoringLimits::default())
        .expect("valid fixture");
    publish_for_independent_oracle("native-authored.kicad_sym", &text);
    assert_eq!(text, KICAD_SAVED);
}

#[test]
fn written_library_reads_back_and_keeps_its_layout() {
    let text = fixture()
        .canonical_text(SymbolAuthoringLimits::default())
        .unwrap();
    parse(&text).expect("generic reader accepts the library");
    let view = SymbolLibraryView::parse(&text).unwrap();
    let symbols = view.symbols().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(symbols.len(), 2);
    assert_eq!(symbols[0].name, "DUAL_GATE");
    assert_eq!((symbols[0].subsymbol_count, symbols[0].pin_count), (4, 4));
    assert_eq!(symbols[1].name, "GND/Local");
    assert!(symbols[1].power && !symbols[1].in_bom && !symbols[1].on_board);
    assert_eq!(symbols[1].power_kind.as_deref(), Some("local"));
    assert_eq!(prettify_kicad_source(&text).unwrap(), text);
}

#[test]
fn write_into_appends_and_refuses_without_writing() {
    let mut out = String::from("prefix");
    fixture()
        .write_into(&mut out, SymbolAuthoringLimits::default())
        .unwrap();
    assert!(out.starts_with("prefix(kicad_symbol_lib"));

    let mut out = String::from("kept");
    let error = fixture()
        .write_into(
            &mut out,
            SymbolAuthoringLimits {
                max_output_bytes: 512,
                ..SymbolAuthoringLimits::default()
            },
        )
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::ResourceLimit);
    assert_eq!(out, "kept");
}

fn refused(edit: impl FnOnce(&mut AuthoredSymbolLibrary)) -> String {
    let mut library = fixture();
    edit(&mut library);
    let mut out = String::new();
    let error = library
        .write_into(&mut out, SymbolAuthoringLimits::default())
        .unwrap_err();
    assert!(out.is_empty());
    assert_eq!(error.kind, ErrorKind::InvalidBuildValue);
    error.message.into_owned()
}

#[test]
fn invalid_libraries_are_refused_before_writing() {
    let message = refused(|l| l.symbols[1].name = "DUAL_GATE".into());
    assert!(message.contains("same name"), "{message}");
    let message = refused(|l| {
        l.symbols[0]
            .properties
            .push(AuthoredSymbolProperty::new("ki_keywords", "x"))
    });
    assert!(
        message.contains("DUAL_GATE") && message.contains("ki_keywords"),
        "{message}"
    );
    let message = refused(|l| l.symbols[0].units[0].body_style = 3);
    assert!(message.contains("body style"), "{message}");
    let message = refused(|l| {
        l.symbols[0].units[2].items[0] = shape(
            AuthoredSymbolShapeGeometry::Polyline {
                points: vec![p(0.0, 0.0)],
            },
            AuthoredSymbolFill::None,
        )
    });
    assert!(
        message.contains("unit 1 body style 1") && message.contains("polyline"),
        "{message}"
    );
    let message = refused(|l| {
        l.symbols[0].properties[0].effects.color = Some(AuthoredSymbolColor {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 1.5,
        })
    });
    assert!(message.contains("alpha"), "{message}");
    let message = refused(|l| l.symbols[0].footprint_filters.push("a\tb".into()));
    assert!(message.contains("footprint filter"), "{message}");
}

/// Opt-in: every `.kicad_sym` under `KM_KICAD_SYMBOL_DIR` (KiCad-saved files,
/// such as the installed official libraries) keeps its exact bytes.
#[test]
fn kicad_saved_libraries_keep_their_layout() {
    let Some(directory) = std::env::var_os("KM_KICAD_SYMBOL_DIR") else {
        return;
    };
    let mut checked = 0usize;
    for entry in std::fs::read_dir(directory).expect("read library directory") {
        let path = entry.expect("directory entry").path();
        if path.extension().and_then(|value| value.to_str()) != Some("kicad_sym") {
            continue;
        }
        // KiCad saves CRLF on Windows; the layout writes LF everywhere.
        let source = std::fs::read_to_string(&path)
            .expect("read library")
            .replace("\r\n", "\n");
        let laid_out = prettify_kicad_source(&source).expect("lay out library");
        if let Some((line, (ours, theirs))) = laid_out
            .lines()
            .zip(source.lines())
            .enumerate()
            .find(|(_, (ours, theirs))| ours != theirs)
        {
            panic!(
                "{} line {}: {ours:?} != {theirs:?}",
                path.display(),
                line + 1
            );
        }
        assert_eq!(laid_out.len(), source.len(), "{}", path.display());
        checked += 1;
    }
    assert!(checked > 0, "no .kicad_sym files found");
    println!("{checked} libraries keep their layout");
}

#[test]
fn library_item_names_escape_and_unescape_like_kicad() {
    assert_eq!(escape_lib_item_name("R/Small"), "R/Small");
    assert_eq!(
        escape_lib_item_name("A:B<\"x\">\\"),
        "A{colon}B{lt}{dblquote}x{dblquote}{gt}{backslash}"
    );
    assert_eq!(
        unescape_lib_item_name("A{colon}B{lt}{dblquote}x{dblquote}{gt}{backslash}{slash}{other}"),
        "A:B<\"x\">\\/{other}"
    );
}
