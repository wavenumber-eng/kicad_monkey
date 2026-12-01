//! Token emission in the order of KiCad 10's `libSaveSymbol` and its helpers
//! (`sch_writer_v10.cpp`, `legacy_format.h`).

use super::*;
use crate::kicad_layout::KiCadLayout;
use crate::sexpr::ErrorKind;

pub(super) fn library(
    library: &AuthoredSymbolLibrary,
    out: &mut String,
    max_output_bytes: usize,
) -> Result<(), Error> {
    let mut w = KiCadLayout::new(out);
    w.open("kicad_symbol_lib");
    w.open("version");
    w.integer(KICAD_SYMBOL_LIBRARY_VERSION_2025_10_24);
    w.close();
    w.open("generator");
    w.quoted(&library.generator);
    w.close();
    w.open("generator_version");
    w.quoted(&library.generator_version);
    w.close();
    for value in &library.symbols {
        symbol(&mut w, value);
        if w.written() > max_output_bytes {
            return Err(output_limit());
        }
    }
    w.close();
    w.finish();
    Ok(())
}

fn output_limit() -> Error {
    Error::build(
        ErrorKind::ResourceLimit,
        "authored symbol library exceeds max_output_bytes",
    )
}

fn symbol(w: &mut KiCadLayout<'_>, value: &AuthoredSymbol) {
    let name = escape_lib_item_name(&value.name);
    w.open("symbol");
    w.quoted(&name);
    header(w, value);
    flags(w, value);
    for property in &value.properties {
        field(w, &property.name, &property.value, property);
    }
    library_fields(w, value);
    let mut units = value.units.iter().collect::<Vec<_>>();
    units.sort_by_key(|unit| (unit.unit, unit.body_style));
    for unit in units {
        unit_drawing(w, value, &name, unit);
    }
    w.yes_no("embedded_fonts", value.embedded_fonts);
    w.close();
}

fn header(w: &mut KiCadLayout<'_>, value: &AuthoredSymbol) {
    if let Some(power) = value.power {
        w.open("power");
        w.atom(match power {
            AuthoredSymbolPowerKind::Global => "global",
            AuthoredSymbolPowerKind::Local => "local",
        });
        w.close();
    }
    body_styles(w, &value.body_styles);
    pin_settings(w, value);
}

fn body_styles(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolBodyStyles) {
    match value {
        AuthoredSymbolBodyStyles::Single => {}
        AuthoredSymbolBodyStyles::DeMorgan => {
            w.open("body_styles");
            w.atom("demorgan");
            w.close();
        }
        AuthoredSymbolBodyStyles::Named(names) => {
            w.open("body_styles");
            names.iter().for_each(|name| w.quoted(name));
            w.close();
        }
    }
}

fn pin_settings(w: &mut KiCadLayout<'_>, value: &AuthoredSymbol) {
    if !value.show_pin_numbers {
        w.open("pin_numbers");
        w.yes_no("hide", true);
        w.close();
    }
    let offset = value.pin_name_offset_nm != KICAD_DEFAULT_PIN_NAME_OFFSET_NM;
    if offset || !value.show_pin_names {
        w.open("pin_names");
        if offset {
            w.open("offset");
            w.millimetres(value.pin_name_offset_nm);
            w.close();
        }
        if !value.show_pin_names {
            w.yes_no("hide", true);
        }
        w.close();
    }
}

fn flags(w: &mut KiCadLayout<'_>, value: &AuthoredSymbol) {
    w.yes_no("exclude_from_sim", value.exclude_from_sim);
    w.yes_no("in_bom", value.in_bom);
    w.yes_no("on_board", value.on_board);
    w.yes_no("in_pos_files", value.in_pos_files);
    w.yes_no(
        "duplicate_pin_numbers_are_jumpers",
        value.duplicate_pin_numbers_are_jumpers,
    );
    if value.jumper_pin_groups.is_empty() {
        return;
    }
    w.open("jumper_pin_groups");
    for group in &value.jumper_pin_groups {
        w.open("");
        group.iter().for_each(|name| w.quoted(name));
        w.close();
    }
    w.close();
}

/// `ki_locked`, `ki_keywords` and `ki_fp_filters`, written as KiCad's fresh
/// `SCH_FIELD`s: at the origin, default text, the last two hidden.
fn library_fields(w: &mut KiCadLayout<'_>, value: &AuthoredSymbol) {
    let mut base = AuthoredSymbolProperty::new(String::new(), String::new());
    if value.units_locked {
        field(w, "ki_locked", "", &base);
    }
    base.hidden = true;
    if !value.keywords.is_empty() {
        field(w, "ki_keywords", &value.keywords, &base);
    }
    if !value.footprint_filters.is_empty() {
        let filters = value
            .footprint_filters
            .iter()
            .map(|filter| filter.replace(' ', "{space}"))
            .collect::<Vec<_>>()
            .join(" ");
        field(w, "ki_fp_filters", &filters, &base);
    }
}

fn field(w: &mut KiCadLayout<'_>, name: &str, value: &str, property: &AuthoredSymbolProperty) {
    w.open("property");
    if property.private {
        w.atom("private");
    }
    w.quoted(name);
    w.quoted(value);
    w.open("at");
    point(w, property.at);
    w.general(property.angle_deg, 6);
    w.close();
    w.yes_no("show_name", property.show_name);
    w.yes_no("do_not_autoplace", property.do_not_autoplace);
    if property.hidden {
        w.yes_no("hide", true);
    }
    effects(w, &property.effects);
    w.close();
}

fn unit_drawing(
    w: &mut KiCadLayout<'_>,
    symbol: &AuthoredSymbol,
    name: &str,
    unit: &AuthoredSymbolUnit,
) {
    w.open("symbol");
    w.quoted(&format!("{name}_{}_{}", unit.unit, unit.body_style));
    if let Some(display) = symbol.unit_names.get(&unit.unit) {
        w.open("unit_name");
        w.quoted(display);
        w.close();
    }
    for item in &unit.items {
        match item {
            AuthoredSymbolItem::Shape(value) => shape(w, value),
            AuthoredSymbolItem::Text(value) => text(w, value),
            AuthoredSymbolItem::TextBox(value) => text_box(w, value),
            AuthoredSymbolItem::Pin(value) => pin(w, value),
        }
    }
    w.close();
}

fn point(w: &mut KiCadLayout<'_>, value: AuthoredSymbolPoint) {
    w.millimetres(value.x_nm);
    w.millimetres(value.y_nm);
}

fn point_form(w: &mut KiCadLayout<'_>, head: &str, value: AuthoredSymbolPoint) {
    w.open(head);
    point(w, value);
    w.close();
}

fn length_form(w: &mut KiCadLayout<'_>, head: &str, nm: i64) {
    w.open(head);
    w.millimetres(nm);
    w.close();
}

fn points(w: &mut KiCadLayout<'_>, values: &[AuthoredSymbolPoint]) {
    w.open("pts");
    values.iter().for_each(|value| point_form(w, "xy", *value));
    w.close();
}

fn shape(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolShape) {
    use AuthoredSymbolShapeGeometry as G;
    w.open(match &value.geometry {
        G::Arc { .. } => "arc",
        G::Circle { .. } => "circle",
        G::Rectangle { .. } => "rectangle",
        G::Bezier { .. } => "bezier",
        G::Polyline { .. } => "polyline",
    });
    if value.private {
        w.atom("private");
    }
    geometry(w, &value.geometry);
    stroke(w, &value.stroke);
    fill(w, &value.fill);
    w.close();
}

fn geometry(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolShapeGeometry) {
    use AuthoredSymbolShapeGeometry as G;
    match value {
        G::Arc { start, mid, end } => {
            point_form(w, "start", *start);
            point_form(w, "mid", *mid);
            point_form(w, "end", *end);
        }
        G::Circle { center, radius_nm } => {
            point_form(w, "center", *center);
            length_form(w, "radius", *radius_nm);
        }
        G::Rectangle {
            start,
            end,
            corner_radius_nm,
        } => {
            point_form(w, "start", *start);
            point_form(w, "end", *end);
            if *corner_radius_nm > 0 {
                length_form(w, "radius", *corner_radius_nm);
            }
        }
        G::Bezier { points: values } => points(w, values),
        G::Polyline { points: values } => points(w, values),
    }
}

/// Tokens in declaration order of the matching enums.
const LINE_STYLES: [&str; 6] = [
    "default",
    "solid",
    "dash",
    "dot",
    "dash_dot",
    "dash_dot_dot",
];
const ELECTRICAL_TYPES: [&str; 12] = [
    "input",
    "output",
    "bidirectional",
    "tri_state",
    "passive",
    "free",
    "unspecified",
    "power_in",
    "power_out",
    "open_collector",
    "open_emitter",
    "no_connect",
];
const GRAPHIC_STYLES: [&str; 9] = [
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

fn stroke(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolStroke) {
    w.open("stroke");
    length_form(w, "width", value.width_nm);
    w.open("type");
    w.atom(LINE_STYLES[value.style as usize]);
    w.close();
    if let Some(value) = value.color {
        color(w, value);
    }
    w.close();
}

fn fill(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolFill) {
    use AuthoredSymbolFill as F;
    let (token, value) = match value {
        F::None => ("none", None),
        F::Outline => ("outline", None),
        F::Background => ("background", None),
        F::Color(value) => ("color", Some(value)),
        F::Hatch(value) => ("hatch", Some(value)),
        F::ReverseHatch(value) => ("reverse_hatch", Some(value)),
        F::CrossHatch(value) => ("cross_hatch", Some(value)),
    };
    w.open("fill");
    w.open("type");
    w.atom(token);
    w.close();
    if let Some(value) = value {
        color(w, *value);
    }
    w.close();
}

fn color(w: &mut KiCadLayout<'_>, value: AuthoredSymbolColor) {
    w.open("color");
    w.integer(i64::from(value.red));
    w.integer(i64::from(value.green));
    w.integer(i64::from(value.blue));
    w.general(value.alpha, 10);
    w.close();
}

fn effects(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolTextEffects) {
    w.open("effects");
    font(w, value);
    justify(w, value);
    if let Some(link) = &value.hyperlink {
        w.open("href");
        w.quoted(link);
        w.close();
    }
    w.close();
}

fn font(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolTextEffects) {
    w.open("font");
    if let Some(face) = &value.face {
        w.open("face");
        w.quoted(face);
        w.close();
    }
    w.open("size");
    w.millimetres(value.height_nm);
    w.millimetres(value.width_nm);
    w.close();
    if value.line_spacing != 1.0 {
        w.open("line_spacing");
        w.general(value.line_spacing, 10);
        w.close();
    }
    if let Some(thickness) = value.thickness_nm {
        length_form(w, "thickness", thickness);
    }
    if value.bold {
        w.yes_no("bold", true);
    }
    if value.italic {
        w.yes_no("italic", true);
    }
    if let Some(value) = value.color {
        color(w, value);
    }
    w.close();
}

fn justify(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolTextEffects) {
    let horizontal = match value.horizontal {
        AuthoredSymbolTextHorizontal::Left => Some("left"),
        AuthoredSymbolTextHorizontal::Center => None,
        AuthoredSymbolTextHorizontal::Right => Some("right"),
    };
    let vertical = match value.vertical {
        AuthoredSymbolTextVertical::Top => Some("top"),
        AuthoredSymbolTextVertical::Center => None,
        AuthoredSymbolTextVertical::Bottom => Some("bottom"),
    };
    if horizontal.is_none() && vertical.is_none() && !value.mirrored {
        return;
    }
    w.open("justify");
    horizontal
        .into_iter()
        .chain(vertical)
        .chain(value.mirrored.then_some("mirror"))
        .for_each(|token| w.atom(token));
    w.close();
}

fn text(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolText) {
    w.open("text");
    if value.private {
        w.atom("private");
    }
    w.quoted(&value.text);
    w.open("at");
    point(w, value.at);
    w.integer(tenths_of_degree(value.angle_deg));
    w.close();
    effects(w, &value.effects);
    w.close();
}

/// `EDA_ANGLE::AsTenthsOfADegree`: rounded half away from zero.
fn tenths_of_degree(degrees: f64) -> i64 {
    (degrees * 10.0).round() as i64
}

fn text_box(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolTextBox) {
    w.open("text_box");
    if value.private {
        w.atom("private");
    }
    w.quoted(&value.text);
    w.open("at");
    point(w, value.start);
    w.general(value.angle_deg, 10);
    w.close();
    w.open("size");
    w.millimetres(value.end.x_nm - value.start.x_nm);
    w.millimetres(value.end.y_nm - value.start.y_nm);
    w.close();
    w.open("margins");
    value.margins_nm.iter().for_each(|nm| w.millimetres(*nm));
    w.close();
    stroke(w, &value.stroke);
    fill(w, &value.fill);
    effects(w, &value.effects);
    w.close();
}

fn pin(w: &mut KiCadLayout<'_>, value: &AuthoredSymbolPin) {
    w.open("pin");
    w.atom(electrical_type(value.electrical_type));
    w.atom(graphic_style(value.graphic_style));
    w.open("at");
    point(w, value.at);
    w.atom(match value.orientation {
        AuthoredPinOrientation::Right => "0",
        AuthoredPinOrientation::Up => "90",
        AuthoredPinOrientation::Left => "180",
        AuthoredPinOrientation::Down => "270",
    });
    w.close();
    length_form(w, "length", value.length_nm);
    if value.hidden {
        w.yes_no("hide", true);
    }
    pin_text(w, "name", &value.name, value.name_size_nm);
    pin_text(w, "number", &value.number, value.number_size_nm);
    let mut alternates = value.alternates.iter().collect::<Vec<_>>();
    alternates.sort_by(|a, b| a.name.cmp(&b.name));
    for alternate in alternates {
        w.open("alternate");
        w.quoted(&alternate.name);
        w.atom(electrical_type(alternate.electrical_type));
        w.atom(graphic_style(alternate.graphic_style));
        w.close();
    }
    w.close();
}

fn pin_text(w: &mut KiCadLayout<'_>, head: &str, text: &str, size_nm: i64) {
    w.open(head);
    w.quoted(text);
    w.open("effects");
    w.open("font");
    w.open("size");
    w.millimetres(size_nm);
    w.millimetres(size_nm);
    w.close();
    w.close();
    w.close();
    w.close();
}

fn electrical_type(value: AuthoredPinElectricalType) -> &'static str {
    ELECTRICAL_TYPES[value as usize]
}

fn graphic_style(value: AuthoredPinGraphicStyle) -> &'static str {
    GRAPHIC_STYLES[value as usize]
}
