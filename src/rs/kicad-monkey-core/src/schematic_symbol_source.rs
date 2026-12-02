//! Borrowed, ordered schematic symbol source for import and inspection.
//!
//! These views select authored forms; they do not render, bind pins, pack units,
//! discover libraries, or choose a named assembly variant. A record ordinal is
//! its position among siblings of that record kind, never a fabricated native ID.
use crate::schematic_bundle_indexes::{index_library_symbol_names, library_symbol_index_for_key};
use crate::schematic_source::{direct_scalars, parse_iu};
use crate::sexpr::{Lexer, Sexp, TokenKind, parse};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use crate::text_metadata::parse_text_effects;
use crate::{
    KiCadTextEffects, SchematicDocument, SchematicPoint, SchematicSymbolPin, SourceBundleError,
    SourceBundleErrorKind,
};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

mod native_text_size;
pub use native_text_size::{SchematicFieldNativeTextSize, SchematicFieldWithNativeTextSize};

/// An exact source form, with its absolute byte range in the document.
#[derive(Clone, Debug)]
pub struct SchematicSourceForm<'a> {
    pub ordinal: usize,
    pub source_range: Range<usize>,
    pub source: &'a str,
}

/// An embedded definition's exact authored name and source, before flattening.
#[derive(Clone, Debug)]
pub struct SchematicLibrarySource<'a> {
    pub name: &'a str,
    pub form: SchematicSourceForm<'a>,
}

/// Authored placed field facts. `at` is in native schematic internal units in
/// the source's sheet frame; it is not transformed into an owner's local frame.
/// Visibility reflects source hide flags; font size and private/editor behavior
/// remain explicit facts for the consumer to interpret.
#[derive(Clone, Debug, PartialEq)]
pub struct SchematicPlacedField {
    pub key: String,
    pub value: String,
    pub at: Option<SchematicPoint>,
    pub angle_degrees: f64,
    pub effects: Option<KiCadTextEffects>,
    pub visible: bool,
    pub private: bool,
    pub show_name: bool,
}

/// Native readable field axes after the parent symbol's quarter-turn/mirror.
/// Angles use KiCad's text convention: 0 is horizontal, 90 reads upward in
/// sheet coordinates. Alignment flips describe the transformed box, not glyph
/// reflection; native field glyphs remain unmirrored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchematicFieldFrame {
    pub angle_degrees: i16,
    pub horizontal_flipped: bool,
    pub vertical_flipped: bool,
}

impl SchematicPlacedField {
    /// Geometry-only equivalent of SCH_FIELD::GetDrawRotation and its
    /// transformed alignment vectors (`IsHorizJustifyFlipped`,
    /// `IsVertJustifyFlipped`, KiCad 10.0.8). No font metrics, text
    /// measurement, source-position rewrite or model-frame conversion occurs.
    pub fn effective_frame(
        &self,
        symbol: &crate::SchematicPlacedSymbol,
    ) -> Result<SchematicFieldFrame, SourceBundleError> {
        let angle = symbol.angle_degrees.rem_euclid(360.);
        if !angle.is_finite() || angle.rem_euclid(90.) != 0. {
            return Err(failure("", "field parent requires a native quarter turn"));
        }
        let field_angle = self.angle_degrees.rem_euclid(360.);
        if !field_angle.is_finite() || (field_angle != 0. && field_angle != 90.) {
            return Err(failure(
                "",
                "field requires a native horizontal or vertical angle",
            ));
        }
        let transform = |(x, y): (i8, i8)| -> Result<(i8, i8), SourceBundleError> {
            // The symbol's TRANSFORM on sheet +Y-down vectors: the parser's
            // rotation (`TRANSFORM(0, 1, -1, 0)` at 90; the identity at 0 in
            // KiCad 9 and 10, whose symbols are +Y-down), then its mirror. The
            // field rectangle is already a sheet one, so no library flip.
            let (x, y) = match angle as i16 {
                0 => (x, y),
                90 => (y, -x),
                180 => (-x, -y),
                270 => (-y, x),
                _ => unreachable!(),
            };
            Ok(match symbol.mirror.as_deref() {
                None => (x, y),
                Some("x") => (x, -y),
                Some("y") => (-x, y),
                Some(_) => return Err(failure("", "unsupported native field-parent mirror")),
            })
        };
        // EDA_TEXT::GetTextBox starts with a native +Y-down rectangle;
        // SCH_FIELD then applies RotatePoint(angle), clockwise numerically.
        // These are that rectangle's baseline/up vectors before the parent
        // transform, not the library pin frame used for symbol graphics.
        let (baseline, up) = if field_angle == 0. {
            ((1, 0), (0, -1))
        } else {
            ((0, -1), (-1, 0))
        };
        let vertical = (field_angle == 90.) != (angle == 90. || angle == 270.);
        let (readable_baseline, readable_up) = if vertical {
            ((0, -1), (-1, 0))
        } else {
            ((1, 0), (0, -1))
        };
        let opposite = |actual: (i8, i8), expected: (i8, i8)| {
            actual.0 * expected.0 + actual.1 * expected.1 < 0
        };
        Ok(SchematicFieldFrame {
            angle_degrees: if vertical { 90 } else { 0 },
            horizontal_flipped: opposite(transform(baseline)?, readable_baseline),
            vertical_flipped: opposite(transform(up)?, readable_up),
        })
    }
}

/// One field result. Malformed display data does not discard adjacent fields.
#[derive(Clone, Debug)]
pub struct SchematicFieldRecord {
    pub ordinal: usize,
    pub source_range: Range<usize>,
    pub field: Result<SchematicPlacedField, SourceBundleError>,
}

/// One raw placed pin record, never collapsed by number, UUID, unit or style.
/// Matching these records to library pins is a separate checked operation.
#[derive(Clone, Debug)]
pub struct SchematicPinRecord {
    pub ordinal: usize,
    pub source_range: Range<usize>,
    /// Independently checked authored UUID. A bad number or alternate does not
    /// erase this fact. Absent and authored empty spelling remain distinct.
    pub uuid: Result<Option<String>, SourceBundleError>,
    /// Independently checked authored number selector; no empty fallback is
    /// fabricated for an absent or malformed number.
    pub number: Result<Option<String>, SourceBundleError>,
    pub pin: Result<SchematicSymbolPin, SourceBundleError>,
}

/// A single structural scan over the document. Queries parse only selected
/// records, so asking for many placements does not reparse the whole document.
#[derive(Debug)]
pub struct SchematicSymbolSourceView<'a> {
    source: &'a str,
    path: &'a str,
    placed: Vec<FormSpan>,
    library: Vec<FormSpan>,
    names: Vec<String>,
    library_index: HashMap<String, usize>,
}

impl SchematicDocument {
    pub fn symbol_sources(&self) -> Result<SchematicSymbolSourceView<'_>, SourceBundleError> {
        SchematicSymbolSourceView::new(self.source(), self.source_path())
    }
}

impl<'a> SchematicSymbolSourceView<'a> {
    pub(crate) fn source_path(&self) -> &str {
        self.path
    }
    fn new(source: &'a str, path: &'a str) -> Result<Self, SourceBundleError> {
        let spans = scan_form_spans(
            source,
            &Selector {
                heads: Some(BTreeSet::from(["symbol".into()])),
                min_depth: Some(1),
                max_depth: Some(2),
                ..Selector::default()
            },
        )
        .map_err(|error| failure(path, error))?;
        let mut placed = Vec::new();
        let mut library = Vec::new();
        let mut names = Vec::new();
        for span in spans {
            if span.path == ["kicad_sch", "symbol"] {
                placed.push(span);
            } else if span.path == ["kicad_sch", "lib_symbols", "symbol"] {
                names.push(
                    direct_scalars(source, &span, 1, path)?
                        .into_iter()
                        .next()
                        .unwrap_or_default(),
                );
                library.push(span);
            }
        }
        let library_index = index_library_symbol_names(
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
            path,
        )?;
        Ok(Self {
            source,
            path,
            placed,
            library,
            names,
            library_index,
        })
    }

    pub fn placed_count(&self) -> usize {
        self.placed.len()
    }
    pub fn library_count(&self) -> usize {
        self.library.len()
    }

    pub fn placed_symbol_source(&self, ordinal: usize) -> Option<SchematicSourceForm<'a>> {
        self.placed
            .get(ordinal)
            .map(|span| self.form(ordinal, span))
    }

    pub fn library_symbol_source(&self, ordinal: usize) -> Option<SchematicLibrarySource<'_>> {
        Some(SchematicLibrarySource {
            name: self.names.get(ordinal)?,
            form: self.form(ordinal, self.library.get(ordinal)?),
        })
    }

    /// Existing source lookup, including inheritance: exact authored names
    /// precede basename aliases, with the first exact source row retained.
    pub fn library_symbol_source_for_key(&self, key: &str) -> Option<SchematicLibrarySource<'_>> {
        let index = library_symbol_index_for_key(&self.library_index, key)?;
        self.library_symbol_source(index)
    }

    /// Select the actual embedded source: lib_name override first, then lib_id;
    /// exact full keys precede basename fallback. No external library is opened.
    pub fn selected_library_symbol_source(
        &self,
        placed_ordinal: usize,
    ) -> Result<Option<SchematicLibrarySource<'_>>, SourceBundleError> {
        let Some(placed) = self.placed_symbol_source(placed_ordinal) else {
            return Ok(None);
        };
        let spans = children(placed.source, &["lib_name", "lib_id"], self.path)?;
        for key in ["lib_name", "lib_id"] {
            let mut selected = spans
                .iter()
                .filter(|span| span.head.as_deref() == Some(key));
            if let Some(span) = selected.next() {
                if selected.next().is_some() {
                    return Err(failure(
                        self.path,
                        format!("placed symbol {key} is ambiguous"),
                    ));
                }
                let value = library_key(placed.source, span, key, self.path)?;
                if let Some(source) = self.library_symbol_source_for_key(&value) {
                    return Ok(Some(source));
                }
            }
        }
        Ok(None)
    }

    pub fn placed_fields(
        &self,
        placed_ordinal: usize,
    ) -> Result<Vec<SchematicFieldRecord>, SourceBundleError> {
        let Some(placed) = self.placed_symbol_source(placed_ordinal) else {
            return Ok(Vec::new());
        };
        Ok(children(placed.source, &["property"], self.path)?
            .into_iter()
            .enumerate()
            .map(|(ordinal, span)| {
                let source_range = (placed.source_range.start + span.range.start)
                    ..(placed.source_range.start + span.range.end);
                let field = parse_field(&placed.source[span.range], source_range.start, self.path);
                SchematicFieldRecord {
                    ordinal,
                    source_range,
                    field,
                }
            })
            .collect())
    }

    pub fn placed_pins(
        &self,
        placed_ordinal: usize,
    ) -> Result<Vec<SchematicPinRecord>, SourceBundleError> {
        let Some(placed) = self.placed_symbol_source(placed_ordinal) else {
            return Ok(Vec::new());
        };
        Ok(children(placed.source, &["pin"], self.path)?
            .into_iter()
            .enumerate()
            .map(|(ordinal, span)| {
                let source_range = (placed.source_range.start + span.range.start)
                    ..(placed.source_range.start + span.range.end);
                let form =
                    parse(&placed.source[span.range]).map_err(|error| failure(self.path, error));
                let uuid = form
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|form| pin_scalar(form, "uuid", self.path));
                let number = form
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|form| pin_number(form, self.path));
                let pin = form
                    .as_ref()
                    .map_err(Clone::clone)
                    .and_then(|form| parse_pin(form, self.path));
                SchematicPinRecord {
                    ordinal,
                    source_range,
                    uuid,
                    number,
                    pin,
                }
            })
            .collect())
    }

    fn form(&self, ordinal: usize, span: &FormSpan) -> SchematicSourceForm<'a> {
        SchematicSourceForm {
            ordinal,
            source_range: span.range.clone(),
            source: &self.source[span.range.clone()],
        }
    }
}

fn children(source: &str, heads: &[&str], path: &str) -> Result<Vec<FormSpan>, SourceBundleError> {
    children_with_error(source, heads, path, failure)
}

fn children_with_error(
    source: &str,
    heads: &[&str],
    path: &str,
    error: fn(&str, crate::sexpr::Error) -> SourceBundleError,
) -> Result<Vec<FormSpan>, SourceBundleError> {
    scan_form_spans(
        source,
        &Selector {
            heads: Some(heads.iter().map(|name| (*name).to_owned()).collect()),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )
    .map_err(|cause| error(path, cause))
}

fn parse_field(
    source: &str,
    offset: usize,
    path: &str,
) -> Result<SchematicPlacedField, SourceBundleError> {
    parse_field_with_error(source, offset, path, failure)
}

fn parse_field_with_error(
    source: &str,
    offset: usize,
    path: &str,
    error: fn(&str, crate::sexpr::Error) -> SourceBundleError,
) -> Result<SchematicPlacedField, SourceBundleError> {
    let form = parse(source).map_err(|cause| error(path, cause))?;
    let values = list(&form);
    let private = matches!(values.get(1), Some(Sexp::Atom(value)) if value == "private");
    let start = 1 + usize::from(private);
    let key = values
        .get(start)
        .and_then(text)
        .ok_or_else(|| failure(path, "field key is missing"))?
        .to_owned();
    let value = values
        .get(start + 1)
        .and_then(text)
        .ok_or_else(|| failure(path, "field value is missing"))?
        .to_owned();
    let spans = children_with_error(source, &["at", "effects"], path, error)?;
    let at_span = spans.iter().find(|span| span.head.as_deref() == Some("at"));
    let mut angle_degrees = 0.0;
    let at = at_span
        .map(|span| {
            let position = child(&form, "at").expect("selected source position has a parsed form");
            if spans
                .iter()
                .filter(|span| span.head.as_deref() == Some("at"))
                .count()
                != 1
                || !(3..=4).contains(&list(position).len())
                || list(position)[1..]
                    .iter()
                    .any(|value| matches!(value, Sexp::List(_)))
            {
                return Err(failure(
                    path,
                    "field position must have exactly x, y and an optional angle",
                ));
            }
            let values = direct_scalars(source, span, 3, path)?;
            if values.len() < 2 {
                return Err(failure(path, "field position needs x and y"));
            }
            angle_degrees = values
                .get(2)
                .map(|value| {
                    value
                        .parse::<f64>()
                        .map_err(|_| failure(path, "invalid field angle"))
                })
                .transpose()?
                .unwrap_or(0.0);
            if !angle_degrees.is_finite() {
                return Err(failure(path, "field angle must be finite"));
            }
            Ok(SchematicPoint {
                x_iu: parse_iu(&values[0], path)?,
                y_iu: parse_iu(&values[1], path)?,
            })
        })
        .transpose()?;
    let mut effects = parse_text_effects(&form).map_err(|cause| error(path, cause))?;
    let property_hidden = flag(&form, "hide", path)?;
    let effects_hidden = child(&form, "effects")
        .map(|effects| flag(effects, "hide", path))
        .transpose()?
        .unwrap_or(false);
    let hidden = property_hidden || effects_hidden;
    let private_flag = flag(&form, "private", path)?;
    if let Some(effects) = &mut effects {
        effects.hidden = hidden;
        effects.source_range = spans
            .iter()
            .find(|span| span.head.as_deref() == Some("effects"))
            .map(|span| (offset + span.range.start)..(offset + span.range.end));
    }
    Ok(SchematicPlacedField {
        key,
        value,
        at,
        angle_degrees,
        effects,
        visible: !hidden,
        private: private || private_flag,
        show_name: flag(&form, "show_name", path)?,
    })
}

fn pin_scalar(form: &Sexp, key: &str, path: &str) -> Result<Option<String>, SourceBundleError> {
    let mut authored = list(form)
        .iter()
        .filter(|item| list(item).first().and_then(text) == Some(key));
    let Some(selected) = authored.next() else {
        return Ok(None);
    };
    if authored.next().is_some() {
        return Err(failure(
            path,
            format!("placed pin {key} must have one unambiguous scalar"),
        ));
    }
    Ok(Some(single_string(selected, key, path)?))
}

fn pin_number(form: &Sexp, path: &str) -> Result<Option<String>, SourceBundleError> {
    let mut scalars = list(form)
        .iter()
        .skip(1)
        .filter(|item| !matches!(item, Sexp::List(_)));
    let Some(number) = scalars.next() else {
        return Ok(None);
    };
    if scalars.next().is_some() || !std::ptr::eq(number, &list(form)[1]) {
        return Err(failure(
            path,
            "placed pin number must have one unambiguous leading scalar",
        ));
    }
    text(number)
        .map(|value| Some(value.to_owned()))
        .ok_or_else(|| failure(path, "placed pin number must be a string or atom"))
}

fn parse_pin(form: &Sexp, path: &str) -> Result<SchematicSymbolPin, SourceBundleError> {
    // Preserve the existing complete projection; the independent selector view
    // above additionally distinguishes absence from malformed authored shape.
    let number = list(form)
        .get(1)
        .and_then(text)
        .ok_or_else(|| failure(path, "pin number is missing"))?
        .to_owned();
    let mut custom_properties = std::collections::BTreeMap::new();
    for item in list(form).iter().skip(1) {
        let parts = list(item);
        if parts.first().and_then(text) == Some("custom_property")
            && parts.len() >= 3
            && let (Some(key), Some(val)) = (text(&parts[1]), text(&parts[2]))
        {
            custom_properties.insert(key.to_owned(), val.to_owned());
        }
    }
    Ok(SchematicSymbolPin {
        number,
        uuid: pin_scalar(form, "uuid", path)?.unwrap_or_default(),
        alternate: pin_scalar(form, "alternate", path)?,
        custom_properties,
    })
}

fn list(form: &Sexp) -> &[Sexp] {
    if let Sexp::List(values) = form {
        values
    } else {
        &[]
    }
}
fn text(form: &Sexp) -> Option<&str> {
    match form {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value),
        _ => None,
    }
}
fn child<'a>(form: &'a Sexp, key: &str) -> Option<&'a Sexp> {
    list(form)
        .iter()
        .find(|item| list(item).first().and_then(text) == Some(key))
}
fn single_string(form: &Sexp, key: &str, path: &str) -> Result<String, SourceBundleError> {
    if list(form).len() != 2 {
        return Err(failure(
            path,
            format!("{key} must have exactly one string or atom scalar"),
        ));
    }
    list(form)
        .get(1)
        .and_then(text)
        .map(str::to_owned)
        .ok_or_else(|| failure(path, format!("{key} must be a string or atom scalar")))
}
fn library_key(
    source: &str,
    span: &FormSpan,
    key: &str,
    path: &str,
) -> Result<String, SourceBundleError> {
    let selected = &source[span.range.clone()];
    let tokens = Lexer::new(selected)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| failure(path, error))?;
    if tokens.len() != 4
        || tokens[0].kind != TokenKind::Left
        || tokens[3].kind != TokenKind::Right
        || !(matches!(tokens[2].kind, TokenKind::Atom | TokenKind::QuotedString)
            || key == "lib_id" && matches!(tokens[2].kind, TokenKind::Integer | TokenKind::Float))
    {
        return Err(failure(
            path,
            format!("placed symbol {key} must have exactly one permitted scalar"),
        ));
    }
    // Native lib_id also accepts numeric tokens. Keep the lexical spelling;
    // integer/f64 formatting would corrupt names such as 001 or 1e3.
    direct_scalars(source, span, 1, path)?
        .into_iter()
        .next()
        .ok_or_else(|| failure(path, format!("missing {key}")))
}
fn flag(form: &Sexp, key: &str, path: &str) -> Result<bool, SourceBundleError> {
    let bare = list(form)
        .iter()
        .any(|item| matches!(item, Sexp::Atom(value) if value == key));
    let mut authored = list(form)
        .iter()
        .filter(|item| list(item).first().and_then(text) == Some(key));
    let Some(value) = authored.next() else {
        return Ok(bare);
    };
    if authored.next().is_some() || list(value).len() > 2 {
        return Err(failure(path, format!("ambiguous or malformed {key} flag")));
    }
    if list(value).len() == 1 {
        return Ok(true);
    }
    if let Some(Sexp::Integer(value)) = list(value).get(1) {
        return match value {
            1 => Ok(true),
            0 => Ok(bare),
            _ => Err(failure(path, format!("invalid {key} flag"))),
        };
    }
    match list(value).get(1).and_then(text) {
        Some("yes" | "true" | "1") => Ok(true),
        Some("no" | "false" | "0") => Ok(bare),
        _ => Err(failure(path, format!("invalid {key} flag"))),
    }
}
fn failure(path: &str, message: impl std::fmt::Display) -> SourceBundleError {
    SourceBundleError::new(
        SourceBundleErrorKind::Schematic,
        Some(path),
        message.to_string(),
    )
}
