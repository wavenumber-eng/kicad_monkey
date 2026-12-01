//! Resource selection is caller-owned; encoded bytes and model placement are
//! never rebuilt merely to rename their relationship.

use super::{Error, LibraryEdit, children, finish, invalid, root_and_spans, scalar};
use crate::sexpr::{Lexer, Patch, Sexp, TokenKind, build_with_limit, parse};
use crate::sexpr_projection::FormSpan;

const EMBEDDED_URI: &str = "kicad-embed://";

/// Exact positions in `FootprintView::models()` and `embedded_files()`.
/// The caller selects the pair after inspecting the actual payload; this
/// operation verifies both original Source values exactly against the supplied
/// receipts. The caller owns pairing policy; this is not a file-format proof.
#[derive(Clone, Copy, Debug)]
pub struct KeptEmbeddedModel<'a> {
    pub model_index: usize,
    pub embedded_file_index: usize,
    pub original_model_uri: &'a str,
    pub original_file_name: &'a str,
    pub target_name: &'a str,
}

/// Exact edit scope, including intentionally dropped unsupported models.
/// Nothing is removed by type, format, filename or URI-prefix inference.
/// All indices refer to the original Source before any edits are applied.
#[derive(Clone, Debug, Default)]
pub struct EmbeddedModelEdits<'a> {
    pub renamed_pair: Option<KeptEmbeddedModel<'a>>,
    pub remove_model_indices: &'a [usize],
    pub remove_embedded_file_indices: &'a [usize],
}

/// Rename the explicit model/file pair and remove exactly the listed model
/// references and embedded file forms. Unselected fonts, other resources,
/// external references and unknown forms remain byte-for-byte intact. The
/// renamed payload, checksum and model placement also remain byte-for-byte intact.
/// Empty resource wrappers are retained rather than sweeping unselected forms.
///
/// Inspect metadata with `FootprintView::models()` / `embedded_files()` and
/// decode payloads with `decode_embedded_file()` before deciding the edit plan.
/// The caller owns format preference, unsupported-model policy and closure.
pub fn edit_footprint_embedded_models(
    source: &str,
    edits: &EmbeddedModelEdits<'_>,
    max_output_bytes: usize,
) -> Result<LibraryEdit, Error> {
    let (_, spans) = root_and_spans(source, &["footprint", "module"])?;
    let models = spans
        .iter()
        .filter(|span| span.depth == 1 && span.head.as_deref() == Some("model"))
        .collect::<Vec<_>>();
    let files = spans
        .iter()
        .filter(|span| is_embedded_file(span))
        .collect::<Vec<_>>();
    validate_indices(edits, models.len(), files.len())?;
    let mut patches = Vec::new();
    for (index, span) in models.iter().enumerate() {
        if edits.remove_model_indices.contains(&index) {
            patches.push(Patch::new(span.range.start, span.range.end, ""));
        }
    }
    for (index, span) in files.iter().enumerate() {
        if edits.remove_embedded_file_indices.contains(&index) {
            patches.push(Patch::new(span.range.start, span.range.end, ""));
        }
    }
    if let Some(kept) = edits.renamed_pair {
        verify_unique_target_name(source, &spans, &files, edits)?;
        patches.extend(rename_pair(
            source,
            &spans,
            models[kept.model_index],
            files[kept.embedded_file_index],
            kept,
            max_output_bytes,
        )?);
    }
    finish(source, &patches, max_output_bytes)
}

fn verify_unique_target_name(
    source: &str,
    spans: &[FormSpan],
    files: &[&FormSpan],
    edits: &EmbeddedModelEdits<'_>,
) -> Result<(), Error> {
    let Some(kept) = edits.renamed_pair else {
        return Ok(());
    };
    for (index, file) in files.iter().enumerate() {
        if index == kept.embedded_file_index || edits.remove_embedded_file_indices.contains(&index)
        {
            continue;
        }
        let name = file_name(spans, file)?;
        let value = parse(name.text(source)?)?;
        if children(&value)?.get(1).and_then(scalar) == Some(kept.target_name) {
            return Err(invalid(
                "Renamed embedded resource conflicts with a retained file name",
            ));
        }
    }
    Ok(())
}

fn is_embedded_file(span: &FormSpan) -> bool {
    span.depth == 2
        && span
            .path
            .get(1)
            .is_some_and(|head| head == "embedded_files")
        && span.head.as_deref() == Some("file")
}

fn file_name<'a>(spans: &'a [FormSpan], file: &FormSpan) -> Result<&'a FormSpan, Error> {
    let names = spans
        .iter()
        .filter(|span| {
            span.depth == 3
                && span.head.as_deref() == Some("name")
                && span.range.start > file.range.start
                && span.range.end < file.range.end
        })
        .collect::<Vec<_>>();
    let [name] = names.as_slice() else {
        return Err(invalid(
            "Selected embedded resource name is absent or ambiguous",
        ));
    };
    Ok(name)
}

fn rename_pair<'a>(
    source: &'a str,
    spans: &[FormSpan],
    model: &FormSpan,
    file: &FormSpan,
    kept: KeptEmbeddedModel<'_>,
    maximum: usize,
) -> Result<Vec<Patch<'a>>, Error> {
    let value = parse(model.text(source)?)?;
    let uri = children(&value)?
        .get(1)
        .and_then(scalar)
        .ok_or_else(|| invalid("Selected model has no source path"))?;
    if uri != kept.original_model_uri {
        return Err(invalid(
            "Selected model URI does not match its captured receipt",
        ));
    }
    if !uri.starts_with(EMBEDDED_URI) {
        return Err(invalid("Selected model is not an embedded reference"));
    }
    let name = file_name(spans, file)?;
    let value = parse(name.text(source)?)?;
    let existing = children(&value)?
        .get(1)
        .and_then(scalar)
        .ok_or_else(|| invalid("Selected embedded resource has no name value"))?;
    if existing != kept.original_file_name {
        return Err(invalid(
            "Selected embedded resource name does not match its captured receipt",
        ));
    }
    let mut patches = Vec::new();
    let renamed = format!("{EMBEDDED_URI}{}", kept.target_name);
    if uri != renamed {
        patches.push(scalar_patch(source, model, &renamed, maximum)?);
    }
    if existing != kept.target_name {
        patches.push(scalar_patch(source, name, kept.target_name, maximum)?);
    }
    Ok(patches)
}

fn validate_indices(
    edits: &EmbeddedModelEdits<'_>,
    models: usize,
    files: usize,
) -> Result<(), Error> {
    if edits
        .remove_model_indices
        .iter()
        .any(|index| *index >= models)
        || edits
            .remove_embedded_file_indices
            .iter()
            .any(|index| *index >= files)
    {
        return Err(invalid(
            "Removed model or embedded file index is unavailable",
        ));
    }
    if let Some(kept) = edits.renamed_pair {
        if kept.model_index >= models || kept.embedded_file_index >= files {
            return Err(invalid(
                "Selected embedded model or resource index is unavailable",
            ));
        }
        if edits.remove_model_indices.contains(&kept.model_index)
            || edits
                .remove_embedded_file_indices
                .contains(&kept.embedded_file_index)
        {
            return Err(invalid(
                "A renamed model or resource is also selected for removal",
            ));
        }
        if kept.target_name.is_empty() || kept.target_name.contains('\0') {
            return Err(invalid(
                "Embedded model target name must be nonempty without NUL",
            ));
        }
    }
    Ok(())
}

fn scalar_patch<'a>(
    source: &'a str,
    span: &FormSpan,
    value: &str,
    maximum: usize,
) -> Result<Patch<'a>, Error> {
    let mut tokens = Lexer::new(span.text(source)?);
    let opening = tokens
        .next()
        .transpose()?
        .ok_or_else(|| invalid("Missing opening parenthesis"))?;
    let _head = tokens
        .next()
        .transpose()?
        .ok_or_else(|| invalid("Missing form head"))?;
    let token = tokens
        .next()
        .transpose()?
        .ok_or_else(|| invalid("Missing form value"))?;
    if opening.kind != TokenKind::Left || matches!(token.kind, TokenKind::Left | TokenKind::Right) {
        return Err(invalid("Expected a scalar source field"));
    }
    let offset = span.range.start + token.position.offset;
    Ok(Patch::new(
        offset,
        offset + token.lexeme.len(),
        build_with_limit(&Sexp::Quoted(value.into()), maximum)?,
    ))
}
