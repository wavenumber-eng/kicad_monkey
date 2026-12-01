use super::{
    Error, LibraryEdit, children, children_mut, finish, head, invalid, replacement, root_and_spans,
    scalar,
};
use crate::sexpr::{Patch, Sexp, parse};
use crate::sexpr_projection::FormSpan;

/// Replace the complete font child on a selected property, leaving its other
/// effects intact. No font dimensions or property names are implicit.
#[derive(Clone, Debug)]
pub struct PropertyFont<'a> {
    pub property_name: &'a str,
    pub face: &'a str,
    pub size_mm: [f64; 2],
    pub bold: bool,
}

/// Explicit complete-library property edits. `None` keeps all property names;
/// `Some(&[])` removes every property. Empty edit lists are no-ops.
#[derive(Clone, Debug, Default)]
pub struct SymbolLibraryEdits<'a> {
    pub retain_properties: Option<&'a [&'a str]>,
    pub clear_property_values: &'a [&'a str],
    pub property_fonts: &'a [PropertyFont<'a>],
}

/// Apply the same explicit policy to every symbol in a complete library,
/// including nested symbol forms. Unselected source bytes are unchanged.
pub fn edit_symbol_library(
    source: &str,
    edits: &SymbolLibraryEdits<'_>,
    max_output_bytes: usize,
) -> Result<LibraryEdit, Error> {
    for font in edits.property_fonts {
        validate_font(font)?;
    }
    let (_, spans) = root_and_spans(source, &["kicad_symbol_lib"])?;
    if !has_edits(edits) {
        return finish(source, &[], max_output_bytes);
    }
    let mut patches = Vec::new();
    for span in spans.iter().filter(|span| is_symbol_property(span)) {
        let mut property = parse(span.text(source)?)?;
        let values = children(&property)?;
        let name = values
            .get(1)
            .and_then(scalar)
            .ok_or_else(|| invalid("Property has no name"))?
            .to_owned();
        if edits
            .retain_properties
            .is_some_and(|names| !names.contains(&name.as_str()))
        {
            patches.push(Patch::new(span.range.start, span.range.end, ""));
            continue;
        }
        if edit_property(&mut property, &name, edits)?
            && let Some(patch) = replacement(source, span, &property, max_output_bytes)?
        {
            patches.push(patch);
        }
    }
    finish(source, &patches, max_output_bytes)
}

fn has_edits(edits: &SymbolLibraryEdits<'_>) -> bool {
    edits.retain_properties.is_some()
        || !edits.clear_property_values.is_empty()
        || !edits.property_fonts.is_empty()
}

fn is_symbol_property(span: &FormSpan) -> bool {
    span.head.as_deref() == Some("property")
        && span.path.len() >= 3
        && span.path[span.path.len() - 2] == "symbol"
}

fn edit_property(
    property: &mut Sexp,
    name: &str,
    edits: &SymbolLibraryEdits<'_>,
) -> Result<bool, Error> {
    let clear = edits.clear_property_values.contains(&name);
    let font = edits
        .property_fonts
        .iter()
        .find(|font| font.property_name == name);
    if clear {
        let value = children_mut(property)?
            .get_mut(2)
            .ok_or_else(|| invalid("Selected property has no value"))?;
        *value = Sexp::Quoted(String::new());
    }
    if let Some(font) = font {
        // Do not invent an effects frame when none exists in the Source.
        for effect in children_mut(property)? {
            if head(effect) == Some("effects") {
                replace_font(effect, font)?;
            }
        }
    }
    Ok(clear || font.is_some())
}

fn validate_font(font: &PropertyFont<'_>) -> Result<(), Error> {
    if font.face.contains('\0')
        || font
            .size_mm
            .iter()
            .any(|size| !size.is_finite() || *size <= 0.0)
    {
        return Err(invalid("Font face and dimensions are not valid"));
    }
    Ok(())
}

fn replace_font(effect: &mut Sexp, font: &PropertyFont<'_>) -> Result<(), Error> {
    let mut values = vec![
        Sexp::Atom("font".into()),
        Sexp::List(vec![
            Sexp::Atom("face".into()),
            Sexp::Quoted(font.face.into()),
        ]),
        Sexp::List(vec![
            Sexp::Atom("size".into()),
            Sexp::Float(font.size_mm[0]),
            Sexp::Float(font.size_mm[1]),
        ]),
    ];
    if font.bold {
        values.push(Sexp::List(vec![
            Sexp::Atom("bold".into()),
            Sexp::Atom("yes".into()),
        ]));
    }
    let next = Sexp::List(values);
    if !crate::sexpr_mutation::replace_element(effect, "font", next.clone()) {
        children_mut(effect)?.push(next);
    }
    Ok(())
}
