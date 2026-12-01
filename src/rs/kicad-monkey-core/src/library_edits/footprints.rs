use super::{
    Error, LibraryEdit, children, children_mut, finish, head, invalid, named_child, replacement,
    root_and_spans, scalar,
};
use crate::sexpr::{Patch, Sexp, parse};
use crate::sexpr_projection::FormSpan;

/// Direct standalone-footprint edits. Every choice is supplied by the caller.
#[derive(Clone, Debug, Default)]
pub struct FootprintEdits<'a> {
    pub retain_properties: Option<&'a [&'a str]>,
    pub remove_attribute_tokens: &'a [&'a str],
    /// Remove only recognized fp_* graphic/text forms on these exact layers;
    /// pads, models, properties and unknown extension forms are not artwork.
    pub remove_graphic_layers: &'a [&'a str],
    pub text_face: Option<&'a str>,
}

/// Edit only the explicitly requested direct footprint fields.
pub fn edit_footprint(
    source: &str,
    edits: &FootprintEdits<'_>,
    max_output_bytes: usize,
) -> Result<LibraryEdit, Error> {
    if edits.text_face.is_some_and(|face| face.contains('\0')) {
        return Err(invalid("Text font face contains NUL"));
    }
    let (_, spans) = root_and_spans(source, &["footprint", "module"])?;
    if !has_edits(edits) {
        return finish(source, &[], max_output_bytes);
    }
    let mut patches = Vec::new();
    for span in spans.iter().filter(|span| editable_form(span)) {
        let tag = span.head.as_deref().unwrap_or("");
        let mut value = parse(span.text(source)?)?;
        if remove_form(tag, children(&value)?, edits) {
            patches.push(Patch::new(span.range.start, span.range.end, ""));
            continue;
        }
        if tag == "attr" && remove_attributes(&mut value, edits.remove_attribute_tokens)? {
            patches.push(Patch::new(span.range.start, span.range.end, ""));
            continue;
        }
        if matches!(tag, "fp_text" | "property")
            && let Some(face) = edits.text_face
        {
            ensure_face(&mut value, face)?;
        }
        if let Some(patch) = replacement(source, span, &value, max_output_bytes)? {
            patches.push(patch);
        }
    }
    finish(source, &patches, max_output_bytes)
}

fn editable_form(span: &FormSpan) -> bool {
    let tag = span.head.as_deref().unwrap_or("");
    span.depth == 1 && (matches!(tag, "property" | "attr" | "fp_text") || is_graphic(tag))
}

fn remove_form(tag: &str, values: &[Sexp], edits: &FootprintEdits<'_>) -> bool {
    if tag == "property" {
        return edits.retain_properties.is_some_and(|names| {
            values
                .get(1)
                .and_then(scalar)
                .is_some_and(|name| !names.contains(&name))
        });
    }
    is_graphic(tag)
        && named_child(values, "layer")
            .and_then(|layer| children(layer).ok())
            .and_then(|layer| layer.get(1))
            .and_then(scalar)
            .is_some_and(|layer| edits.remove_graphic_layers.contains(&layer))
}

fn has_edits(edits: &FootprintEdits<'_>) -> bool {
    edits.retain_properties.is_some()
        || !edits.remove_attribute_tokens.is_empty()
        || !edits.remove_graphic_layers.is_empty()
        || edits.text_face.is_some()
}

/// Remove any direct footprint form having a direct layer child matching an
/// exact layer or literal prefix supplied by the caller. This deliberately
/// includes properties and extension forms on those selected layers. Every
/// other byte, including unknown forms and embedded payloads, stays unchanged.
/// Empty layer/prefix sets are a no-op; no layer patterns are implicit.
pub fn remove_footprint_layer_forms(
    source: &str,
    exact_layers: &[&str],
    layer_prefixes: &[&str],
    max_output_bytes: usize,
) -> Result<LibraryEdit, Error> {
    let (_, spans) = root_and_spans(source, &["footprint", "module"])?;
    let mut direct = None;
    let mut last_removed = None;
    let mut patches = Vec::new();
    for span in &spans {
        if span.depth == 1 {
            direct = Some(span);
            continue;
        }
        if span.depth != 2 || span.head.as_deref() != Some("layer") {
            continue;
        }
        let value = parse(span.text(source)?)?;
        let selected = children(&value)?
            .get(1)
            .and_then(scalar)
            .is_some_and(|layer| layer_matches(layer, exact_layers, layer_prefixes));
        if let Some(parent) =
            direct.filter(|parent| selected && last_removed != Some(parent.range.start))
        {
            patches.push(Patch::new(parent.range.start, parent.range.end, ""));
            last_removed = Some(parent.range.start);
        }
    }
    finish(source, &patches, max_output_bytes)
}

fn layer_matches(layer: &str, exact: &[&str], prefixes: &[&str]) -> bool {
    exact.contains(&layer) || prefixes.iter().any(|prefix| layer.starts_with(*prefix))
}

fn remove_attributes(value: &mut Sexp, tokens: &[&str]) -> Result<bool, Error> {
    let values = children_mut(value)?;
    let previous = values.len();
    let mut index = 0;
    values.retain(|value| {
        let retain = index == 0 || !scalar(value).is_some_and(|value| tokens.contains(&value));
        index += 1;
        retain
    });
    Ok(previous != values.len() && values.len() == 1)
}

/// Repair only direct `(pad ... (size x y))` fields. If either axis is
/// nonpositive, both axes become the explicitly supplied positive dimensions.
/// Missing size fields and nested padstack sizes are left unchanged.
pub fn normalize_nonpositive_direct_pad_sizes(
    source: &str,
    replacement_mm: [f64; 2],
    max_output_bytes: usize,
) -> Result<LibraryEdit, Error> {
    if replacement_mm
        .iter()
        .any(|axis| !axis.is_finite() || *axis <= 0.0)
    {
        return Err(invalid(
            "Replacement pad dimensions must be positive finite numbers",
        ));
    }
    let (_, spans) = root_and_spans(source, &["footprint", "module"])?;
    let mut patches = Vec::new();
    for span in first_direct_sizes(&spans) {
        let mut size = parse(span.text(source)?)?;
        let values = children_mut(&mut size)?;
        let x = values
            .get(1)
            .and_then(number)
            .ok_or_else(|| invalid("Direct pad size has no finite x axis"))?;
        let y = values
            .get(2)
            .and_then(number)
            .ok_or_else(|| invalid("Direct pad size has no finite y axis"))?;
        if x <= 0.0 || y <= 0.0 {
            values[1] = Sexp::Float(replacement_mm[0]);
            values[2] = Sexp::Float(replacement_mm[1]);
            if let Some(patch) = replacement(source, span, &size, max_output_bytes)? {
                patches.push(patch);
            }
        }
    }
    finish(source, &patches, max_output_bytes)
}

fn first_direct_sizes(spans: &[FormSpan]) -> Vec<&FormSpan> {
    let mut selected = Vec::new();
    let mut saw_size = false;
    for span in spans {
        if span.depth == 1 && span.head.as_deref() == Some("pad") {
            saw_size = false;
        }
        if !saw_size
            && span.depth == 2
            && span.path.get(1).is_some_and(|head| head == "pad")
            && span.head.as_deref() == Some("size")
        {
            selected.push(span);
            saw_size = true;
        }
    }
    selected
}

fn number(value: &Sexp) -> Option<f64> {
    match value {
        Sexp::Integer(value) => Some(*value as f64),
        Sexp::Float(value) if value.is_finite() => Some(*value),
        _ => None,
    }
}

fn is_graphic(tag: &str) -> bool {
    matches!(
        tag,
        "fp_line"
            | "fp_arc"
            | "fp_circle"
            | "fp_rect"
            | "fp_poly"
            | "fp_curve"
            | "fp_text"
            | "fp_text_box"
    )
}

fn ensure_face(value: &mut Sexp, face: &str) -> Result<(), Error> {
    let values = children_mut(value)?;
    let index = match values
        .iter()
        .position(|value| head(value) == Some("effects"))
    {
        Some(index) => index,
        None => {
            values.push(Sexp::List(vec![Sexp::Atom("effects".into())]));
            values.len() - 1
        }
    };
    let effects = children_mut(&mut values[index])?;
    let index = match effects.iter().position(|value| head(value) == Some("font")) {
        Some(index) => index,
        None => {
            effects.push(Sexp::List(vec![Sexp::Atom("font".into())]));
            effects.len() - 1
        }
    };
    let font = &mut effects[index];
    let next = Sexp::List(vec![Sexp::Atom("face".into()), Sexp::Quoted(face.into())]);
    if !crate::sexpr_mutation::replace_element(font, "face", next.clone()) {
        children_mut(font)?.push(next);
    }
    Ok(())
}
