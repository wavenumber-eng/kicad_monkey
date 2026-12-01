//! Parameterized, source-preserving edits for reusable KiCad library items.
//!
//! Applications choose property, font, layer and resource policies. These
//! operations neither discover files nor select a preferred model format.

mod artwork;
mod footprints;
mod models;
mod properties;
mod symbols;

pub use artwork::{
    FootprintArtwork, FootprintFieldText, FootprintFieldTextKind, append_footprint_artwork,
};
pub use footprints::{
    FootprintEdits, edit_footprint, normalize_nonpositive_direct_pad_sizes,
    remove_footprint_layer_forms,
};
pub use models::{EmbeddedModelEdits, KeptEmbeddedModel, edit_footprint_embedded_models};
pub use properties::{PropertyFont, SymbolLibraryEdits, edit_symbol_library};
pub use symbols::{
    SymbolPropertyUpdate, SymbolPropertyValue, materialize_symbol_unit, symbol_property_values,
    upsert_symbol_properties,
};

use crate::sexpr::{
    Error, ErrorKind, Patch, Sexp, apply_patches_with_limit, build_with_limit, parse,
};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};

/// The actual output and the number of changed Source forms, not a fidelity
/// receipt, model count or permission to publish a file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LibraryEdit {
    pub source: String,
    pub changed_forms: usize,
}

fn invalid(message: impl Into<std::borrow::Cow<'static, str>>) -> Error {
    Error::build(ErrorKind::InvalidBuildValue, message)
}

fn scalar(value: &Sexp) -> Option<&str> {
    match value {
        Sexp::Atom(value) | Sexp::Quoted(value) => Some(value),
        _ => None,
    }
}

fn children(value: &Sexp) -> Result<&[Sexp], Error> {
    match value {
        Sexp::List(values) => Ok(values),
        _ => Err(invalid("Expected a Source list")),
    }
}

fn children_mut(value: &mut Sexp) -> Result<&mut Vec<Sexp>, Error> {
    match value {
        Sexp::List(values) => Ok(values),
        _ => Err(invalid("Expected a Source list")),
    }
}

fn head(value: &Sexp) -> Option<&str> {
    match value {
        Sexp::List(values) => values.first().and_then(scalar),
        _ => None,
    }
}

fn named_child<'a>(values: &'a [Sexp], name: &str) -> Option<&'a Sexp> {
    values.iter().find(|value| head(value) == Some(name))
}

fn root_and_spans(source: &str, permitted: &[&str]) -> Result<(FormSpan, Vec<FormSpan>), Error> {
    let spans = scan_form_spans(source, &Selector::default())?;
    let mut roots = spans.iter().filter(|span| span.depth == 0);
    let root = roots
        .next()
        .ok_or_else(|| invalid("Expected one library item root"))?;
    if roots.next().is_some()
        || !root
            .head
            .as_deref()
            .is_some_and(|head| permitted.contains(&head))
    {
        return Err(invalid("Unexpected library item root"));
    }
    Ok((root.clone(), spans))
}

fn replacement<'a>(
    source: &'a str,
    span: &FormSpan,
    value: &Sexp,
    maximum: usize,
) -> Result<Option<Patch<'a>>, Error> {
    if parse(span.text(source)?)? == *value {
        return Ok(None);
    }
    Ok(Some(Patch::new(
        span.range.start,
        span.range.end,
        build_with_limit(value, maximum)?,
    )))
}

fn finish(source: &str, patches: &[Patch<'_>], maximum: usize) -> Result<LibraryEdit, Error> {
    if patches.is_empty() && source.len() > maximum {
        return Err(Error::build(
            ErrorKind::ResourceLimit,
            "Library output exceeds max_output_bytes",
        ));
    }
    let mut ordered = patches.to_vec();
    ordered.sort_by_key(|patch| patch.start_offset);
    Ok(LibraryEdit {
        source: apply_patches_with_limit(source, &ordered, maximum)?,
        changed_forms: patches.len(),
    })
}
