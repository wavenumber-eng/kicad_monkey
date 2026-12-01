//! Typed fresh-source authoring for KiCad symbol libraries (`.kicad_sym`).
//!
//! Build an [`AuthoredSymbolLibrary`] and call
//! [`canonical_text`](AuthoredSymbolLibrary::canonical_text) or
//! [`write_into`](AuthoredSymbolLibrary::write_into). The output is what KiCad
//! 10's own writer produces (`SCH_WRITER_V10::SaveSymbolLibrary`): the same
//! tokens in the same order, the same number spelling and the same file layout
//! (`KICAD_FORMAT::Prettify`). Lengths are integer nanometres and points are in
//! the file's frame, +Y up, so callers never format numbers. Lines end in LF on
//! every platform (KiCad itself saves CRLF on Windows). The whole library is
//! checked before anything is written; an invalid library writes nothing.
//!
//! Items keep the order they are given in. KiCad keeps that order within each
//! item kind when it loads a library and sorts them on its next save. Derived
//! symbols (`extends`) and embedded files are not written.

mod emit;
mod validate;

use crate::sexpr::Error;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// The symbol-library format revision KiCad 10.0 writes.
pub const KICAD_SYMBOL_LIBRARY_VERSION_2025_10_24: i64 = 20_251_024;

/// KiCad's default pin name offset (`DEFAULT_PIN_NAME_OFFSET`, 20 mil).
pub const KICAD_DEFAULT_PIN_NAME_OFFSET_NM: i64 = 508_000;

/// KiCad's default text size (`DEFAULT_TEXT_SIZE`, 50 mil).
pub const KICAD_DEFAULT_TEXT_SIZE_NM: i64 = 1_270_000;

/// Independent ceilings for one library write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SymbolAuthoringLimits {
    pub max_symbols: usize,
    /// Units, items, properties, alternates and jumper names together.
    pub max_objects: usize,
    pub max_points: usize,
    pub max_string_bytes: usize,
    pub max_output_bytes: usize,
}

impl Default for SymbolAuthoringLimits {
    fn default() -> Self {
        Self {
            max_symbols: 100_000,
            max_objects: 16_000_000,
            max_points: 16_000_000,
            max_string_bytes: 256 * 1024 * 1024,
            max_output_bytes: 512 * 1024 * 1024,
        }
    }
}

/// A point in the library file's frame: nanometres, +Y up.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AuthoredSymbolPoint {
    pub x_nm: i64,
    pub y_nm: i64,
}

impl AuthoredSymbolPoint {
    pub const fn new(x_nm: i64, y_nm: i64) -> Self {
        Self { x_nm, y_nm }
    }
}

/// `(color r g b a)`; alpha runs from 0 to 1 as KiCad stores it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuthoredSymbolColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: f64,
}

impl AuthoredSymbolColor {
    pub const fn opaque(red: u8, green: u8, blue: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredSymbolTextHorizontal {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredSymbolTextVertical {
    Top,
    #[default]
    Center,
    Bottom,
}

/// `(effects (font ...) (justify ...) (href ...))` of a field, text or text box.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSymbolTextEffects {
    /// A TrueType face; `None` is KiCad's built-in stroke font.
    pub face: Option<String>,
    pub height_nm: i64,
    pub width_nm: i64,
    /// Line pitch as a multiple of KiCad's default; 1 is not written.
    pub line_spacing: f64,
    /// Stroke pen width; `None` lets KiCad choose it from the size.
    pub thickness_nm: Option<i64>,
    pub bold: bool,
    pub italic: bool,
    pub color: Option<AuthoredSymbolColor>,
    pub horizontal: AuthoredSymbolTextHorizontal,
    pub vertical: AuthoredSymbolTextVertical,
    pub mirrored: bool,
    pub hyperlink: Option<String>,
}

impl Default for AuthoredSymbolTextEffects {
    fn default() -> Self {
        Self {
            face: None,
            height_nm: KICAD_DEFAULT_TEXT_SIZE_NM,
            width_nm: KICAD_DEFAULT_TEXT_SIZE_NM,
            line_spacing: 1.0,
            thickness_nm: None,
            bold: false,
            italic: false,
            color: None,
            horizontal: AuthoredSymbolTextHorizontal::Center,
            vertical: AuthoredSymbolTextVertical::Center,
            mirrored: false,
            hyperlink: None,
        }
    }
}

/// One `(property ...)` field.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSymbolProperty {
    pub name: String,
    pub value: String,
    pub at: AuthoredSymbolPoint,
    pub angle_deg: f64,
    pub private: bool,
    pub show_name: bool,
    pub do_not_autoplace: bool,
    pub hidden: bool,
    pub effects: AuthoredSymbolTextEffects,
}

impl AuthoredSymbolProperty {
    /// A visible field at the origin with KiCad's default text.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            at: AuthoredSymbolPoint::default(),
            angle_deg: 0.0,
            private: false,
            show_name: false,
            do_not_autoplace: false,
            hidden: false,
            effects: AuthoredSymbolTextEffects::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredSymbolPowerKind {
    Global,
    Local,
}

/// Body styles a symbol offers (`body_styles`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum AuthoredSymbolBodyStyles {
    /// One body style; nothing is written.
    #[default]
    Single,
    /// KiCad's two De Morgan styles.
    DeMorgan,
    /// Two or more named styles, in order (body style 1 first).
    Named(Vec<String>),
}

impl AuthoredSymbolBodyStyles {
    pub fn count(&self) -> usize {
        match self {
            Self::Single => 1,
            Self::DeMorgan => 2,
            Self::Named(names) => names.len(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredSymbolLineStyle {
    #[default]
    Default,
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
}

/// `(stroke ...)`. Width 0 is KiCad's default width and a negative width draws
/// no outline.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AuthoredSymbolStroke {
    pub width_nm: i64,
    pub style: AuthoredSymbolLineStyle,
    pub color: Option<AuthoredSymbolColor>,
}

/// `(fill ...)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AuthoredSymbolFill {
    #[default]
    None,
    /// Filled with the outline colour.
    Outline,
    /// Filled with the body background colour.
    Background,
    Color(AuthoredSymbolColor),
    Hatch(AuthoredSymbolColor),
    ReverseHatch(AuthoredSymbolColor),
    CrossHatch(AuthoredSymbolColor),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AuthoredSymbolShapeGeometry {
    Arc {
        start: AuthoredSymbolPoint,
        mid: AuthoredSymbolPoint,
        end: AuthoredSymbolPoint,
    },
    Circle {
        center: AuthoredSymbolPoint,
        radius_nm: i64,
    },
    /// Corner radius 0 draws square corners.
    Rectangle {
        start: AuthoredSymbolPoint,
        end: AuthoredSymbolPoint,
        corner_radius_nm: i64,
    },
    /// Start, control 1, control 2, end.
    Bezier {
        points: [AuthoredSymbolPoint; 4],
    },
    Polyline {
        points: Vec<AuthoredSymbolPoint>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSymbolShape {
    pub geometry: AuthoredSymbolShapeGeometry,
    pub stroke: AuthoredSymbolStroke,
    pub fill: AuthoredSymbolFill,
    pub private: bool,
}

/// `(text ...)`. KiCad stores the angle in tenths of a degree.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSymbolText {
    pub text: String,
    pub at: AuthoredSymbolPoint,
    pub angle_deg: f64,
    pub private: bool,
    pub effects: AuthoredSymbolTextEffects,
}

/// `(text_box ...)`: word-wrapped text in a fixed box from `start` to `end`.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSymbolTextBox {
    pub text: String,
    pub start: AuthoredSymbolPoint,
    pub end: AuthoredSymbolPoint,
    pub angle_deg: f64,
    /// Left, top, right, bottom.
    pub margins_nm: [i64; 4],
    pub stroke: AuthoredSymbolStroke,
    pub fill: AuthoredSymbolFill,
    pub private: bool,
    pub effects: AuthoredSymbolTextEffects,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredPinElectricalType {
    Input,
    Output,
    Bidirectional,
    TriState,
    #[default]
    Passive,
    Free,
    Unspecified,
    PowerIn,
    PowerOut,
    OpenCollector,
    OpenEmitter,
    NoConnect,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredPinGraphicStyle {
    #[default]
    Line,
    Inverted,
    Clock,
    InvertedClock,
    InputLow,
    ClockLow,
    OutputLow,
    EdgeClockHigh,
    NonLogic,
}

/// Direction from a pin's connection point to its body end, as KiCad names it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredPinOrientation {
    #[default]
    Right,
    Up,
    Left,
    Down,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredPinAlternate {
    pub name: String,
    pub electrical_type: AuthoredPinElectricalType,
    pub graphic_style: AuthoredPinGraphicStyle,
}

/// `(pin ...)`. `at` is the connection point. Alternates are written in name
/// order, as KiCad keeps them.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSymbolPin {
    pub electrical_type: AuthoredPinElectricalType,
    pub graphic_style: AuthoredPinGraphicStyle,
    pub at: AuthoredSymbolPoint,
    pub orientation: AuthoredPinOrientation,
    pub length_nm: i64,
    pub hidden: bool,
    pub name: String,
    pub name_size_nm: i64,
    pub number: String,
    pub number_size_nm: i64,
    pub alternates: Vec<AuthoredPinAlternate>,
}

impl AuthoredSymbolPin {
    /// A 100 mil passive pin with KiCad's default text size.
    pub fn new(
        number: impl Into<String>,
        name: impl Into<String>,
        at: AuthoredSymbolPoint,
        orientation: AuthoredPinOrientation,
    ) -> Self {
        Self {
            electrical_type: AuthoredPinElectricalType::Passive,
            graphic_style: AuthoredPinGraphicStyle::Line,
            at,
            orientation,
            length_nm: 2_540_000,
            hidden: false,
            name: name.into(),
            name_size_nm: KICAD_DEFAULT_TEXT_SIZE_NM,
            number: number.into(),
            number_size_nm: KICAD_DEFAULT_TEXT_SIZE_NM,
            alternates: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AuthoredSymbolItem {
    Shape(AuthoredSymbolShape),
    Text(AuthoredSymbolText),
    TextBox(AuthoredSymbolTextBox),
    Pin(AuthoredSymbolPin),
}

/// The drawing of one unit in one body style. Unit 0 and body style 0 mean all
/// units and all body styles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthoredSymbolUnit {
    pub unit: u32,
    pub body_style: u32,
    pub items: Vec<AuthoredSymbolItem>,
}

/// One root symbol.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSymbol {
    /// The symbol's name as shown; stored as KiCad stores library item names.
    pub name: String,
    pub power: Option<AuthoredSymbolPowerKind>,
    pub body_styles: AuthoredSymbolBodyStyles,
    pub show_pin_numbers: bool,
    pub show_pin_names: bool,
    pub pin_name_offset_nm: i64,
    pub exclude_from_sim: bool,
    pub in_bom: bool,
    pub on_board: bool,
    pub in_pos_files: bool,
    pub duplicate_pin_numbers_are_jumpers: bool,
    pub jumper_pin_groups: Vec<Vec<String>>,
    /// Fields in order; KiCad writes Reference, Value, Footprint, Datasheet and
    /// Description first.
    pub properties: Vec<AuthoredSymbolProperty>,
    /// Units cannot be swapped for one another (`ki_locked`).
    pub units_locked: bool,
    /// Space-separated search keywords (`ki_keywords`); empty writes nothing.
    pub keywords: String,
    /// Footprint name patterns (`ki_fp_filters`).
    pub footprint_filters: Vec<String>,
    /// Display names by unit number (1 and up).
    pub unit_names: BTreeMap<u32, String>,
    /// Written in KiCad's order (unit, then body style) whatever their order here.
    pub units: Vec<AuthoredSymbolUnit>,
    pub embedded_fonts: bool,
}

impl AuthoredSymbol {
    /// An empty symbol with KiCad's defaults: pin names and numbers shown, in
    /// the BOM, on the board and in position files.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            power: None,
            body_styles: AuthoredSymbolBodyStyles::Single,
            show_pin_numbers: true,
            show_pin_names: true,
            pin_name_offset_nm: KICAD_DEFAULT_PIN_NAME_OFFSET_NM,
            exclude_from_sim: false,
            in_bom: true,
            on_board: true,
            in_pos_files: true,
            duplicate_pin_numbers_are_jumpers: false,
            jumper_pin_groups: Vec::new(),
            properties: Vec::new(),
            units_locked: false,
            keywords: String::new(),
            footprint_filters: Vec::new(),
            unit_names: BTreeMap::new(),
            units: Vec::new(),
            embedded_fonts: false,
        }
    }
}

/// A whole `.kicad_sym` file.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSymbolLibrary {
    pub generator: String,
    pub generator_version: String,
    pub symbols: Vec<AuthoredSymbol>,
}

impl Default for AuthoredSymbolLibrary {
    fn default() -> Self {
        Self {
            generator: "kicad_symbol_editor".to_owned(),
            generator_version: "10.0".to_owned(),
            symbols: Vec::new(),
        }
    }
}

impl AuthoredSymbolLibrary {
    /// Check the library and return its file text.
    pub fn canonical_text(&self, limits: SymbolAuthoringLimits) -> Result<String, Error> {
        let mut out = String::new();
        self.write_into(&mut out, limits)?;
        Ok(out)
    }

    /// Check the library and append its file text to `out`. Nothing is
    /// appended when the library is invalid.
    pub fn write_into(&self, out: &mut String, limits: SymbolAuthoringLimits) -> Result<(), Error> {
        let estimate = validate::library(self, limits)?;
        let start = out.len();
        out.reserve(estimate.min(limits.max_output_bytes));
        let written = emit::library(self, out, limits.max_output_bytes);
        if written.is_err() {
            out.truncate(start);
        }
        written
    }
}

/// A library item name as KiCad stores it (`EscapeString(..., CTX_LIBID)`):
/// `\`, `<`, `>`, `:` and `"` become `{backslash}`, `{lt}`, `{gt}`, `{colon}`
/// and `{dblquote}`; line breaks are dropped.
pub fn escape_lib_item_name(name: &str) -> Cow<'_, str> {
    if !name.contains(['\\', '<', '>', ':', '"', '\n', '\r']) {
        return Cow::Borrowed(name);
    }
    let mut out = String::with_capacity(name.len() + 16);
    for character in name.chars() {
        match character {
            '\\' => out.push_str("{backslash}"),
            '<' => out.push_str("{lt}"),
            '>' => out.push_str("{gt}"),
            ':' => out.push_str("{colon}"),
            '"' => out.push_str("{dblquote}"),
            '\n' | '\r' => {}
            other => out.push(other),
        }
    }
    Cow::Owned(out)
}

/// The shown form of a stored library item name: the inverse of
/// [`escape_lib_item_name`], plus the `{slash}` older KiCad wrote for `/`.
pub fn unescape_lib_item_name(name: &str) -> Cow<'_, str> {
    if !name.contains('{') {
        return Cow::Borrowed(name);
    }
    const TOKENS: [(&str, char); 6] = [
        ("{backslash}", '\\'),
        ("{lt}", '<'),
        ("{gt}", '>'),
        ("{colon}", ':'),
        ("{dblquote}", '"'),
        ("{slash}", '/'),
    ];
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(index) = rest.find('{') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        match TOKENS.iter().find(|(token, _)| rest.starts_with(token)) {
            Some((token, character)) => {
                out.push(*character);
                rest = &rest[token.len()..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The text KiCad shows for a stored text (`UnescapeString`,
/// common/string_utils.cpp, which `EDA_TEXT::cacheShownText` applies to every
/// shown text): each escape token (`{slash}`, `{dblquote}`, ...) becomes its
/// character. A brace group after `$`, `~`, `^` or `_` (a text variable or
/// markup) and an unknown token keep their braces, their content read the
/// same way; an unclosed `{` stays.
pub fn unescape_string(text: &str) -> Cow<'_, str> {
    if !text.contains('{') || text.chars().count() <= 2 {
        return Cow::Borrowed(text);
    }
    let chars = text.chars().collect::<Vec<_>>();
    let mut out = String::with_capacity(text.len());
    let mut prev = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c != '{' {
            out.push(c);
            prev = Some(c);
            i += 1;
            continue;
        }
        let mut depth = 1usize;
        let close = chars.iter().enumerate().skip(i + 1).find_map(|(j, &d)| {
            match d {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(j)
        });
        let Some(close) = close else {
            out.push('{');
            out.push_str(&unescape_string(&chars[i + 1..].iter().collect::<String>()));
            break;
        };
        let token = chars[i + 1..close].iter().collect::<String>();
        let character = match token.as_str() {
            _ if matches!(prev, Some('$' | '~' | '^' | '_')) => None,
            "dblquote" => Some('"'),
            "quote" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "backslash" => Some('\\'),
            "slash" => Some('/'),
            "bar" => Some('|'),
            "comma" => Some(','),
            "colon" => Some(':'),
            "space" => Some(' '),
            "dollar" => Some('$'),
            "tab" => Some('\t'),
            "return" => Some('\n'),
            "brace" => Some('{'),
            _ => None,
        };
        match character {
            Some(character) => out.push(character),
            None => {
                out.push('{');
                out.push_str(&unescape_string(&token));
                out.push('}');
            }
        }
        prev = Some('}');
        i = close + 1;
    }
    Cow::Owned(out)
}
