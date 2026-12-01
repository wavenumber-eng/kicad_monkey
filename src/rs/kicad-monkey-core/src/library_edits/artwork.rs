use std::collections::HashSet;

use super::{Error, LibraryEdit, children, finish, invalid, root_and_spans, scalar};
use crate::pcb_authoring::{
    AuthoredFootprintProperty, AuthoredFootprintText, AuthoredGraphic, AuthoredStandaloneFootprint,
    PcbAuthoringLimits,
};
use crate::sexpr::{Lexer, Patch, TokenKind, parse};

/// Actual legacy `fp_text` field roles, distinct from graphical properties.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FootprintFieldTextKind {
    Reference,
    Value,
}

impl FootprintFieldTextKind {
    fn token(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::Value => "value",
        }
    }
}

/// Explicit Source field role plus its actual authored text/presentation.
/// Presentation uses the same validation as `AuthoredFootprintText`, including
/// visible text only; no Reference/Value string or formatting is inferred.
#[derive(Clone, Debug)]
pub struct FootprintFieldText {
    pub kind: FootprintFieldTextKind,
    pub text: AuthoredFootprintText,
}

/// Only the supplied typed artwork is appended. Coordinate frame, layers,
/// dimensions, text, styling and actual UUIDs remain caller choices.
#[derive(Clone, Debug, Default)]
pub struct FootprintArtwork<'a> {
    pub graphics: &'a [AuthoredGraphic],
    pub texts: &'a [AuthoredFootprintText],
    pub field_texts: &'a [FootprintFieldText],
    pub properties: &'a [AuthoredFootprintProperty],
}

/// Validate artwork through the existing typed Source authoring operation and
/// append its emitted forms without rewriting existing footprint bytes.
/// This creates no inferred bounds, labels, projection or model geometry.
pub fn append_footprint_artwork(
    source: &str,
    artwork: &FootprintArtwork<'_>,
    limits: PcbAuthoringLimits,
) -> Result<LibraryEdit, Error> {
    let (root, existing) = root_and_spans(source, &["footprint", "module"])?;
    if artwork.graphics.is_empty()
        && artwork.texts.is_empty()
        && artwork.properties.is_empty()
        && artwork.field_texts.is_empty()
    {
        return finish(source, &[], limits.max_output_bytes);
    }
    let emitted = author_artwork(artwork, limits)?;
    let (_, added) = root_and_spans(&emitted, &["footprint"])?;
    let mut seen_ids = existing
        .iter()
        .filter(|span| span.head.as_deref() == Some("uuid"))
        .map(|span| {
            let value = parse(span.text(source)?)?;
            Ok(children(&value)?
                .get(1)
                .and_then(scalar)
                .map(str::to_ascii_lowercase))
        })
        .collect::<Result<Vec<_>, Error>>()?
        .into_iter()
        .flatten()
        .collect::<HashSet<_>>();
    for span in added
        .iter()
        .filter(|span| span.head.as_deref() == Some("uuid"))
    {
        let value = parse(span.text(&emitted)?)?;
        if children(&value)?
            .get(1)
            .and_then(scalar)
            .is_some_and(|id| !seen_ids.insert(id.to_ascii_lowercase()))
        {
            return Err(invalid(
                "Appended artwork UUID already exists in the footprint",
            ));
        }
    }
    let mut insertion = String::new();
    for span in added.iter().filter(|span| {
        span.depth == 1
            && span
                .head
                .as_deref()
                .is_some_and(|head| head == "property" || head.starts_with("fp_"))
    }) {
        insertion.push_str("\n\t");
        insertion.push_str(span.text(&emitted)?);
    }
    if insertion.is_empty() {
        return finish(source, &[], limits.max_output_bytes);
    }
    insertion.push('\n');
    let offset = root.range.end - 1;
    finish(
        source,
        &[Patch::new(offset, offset, insertion)],
        limits.max_output_bytes,
    )
}

fn author_artwork(
    artwork: &FootprintArtwork<'_>,
    limits: PcbAuthoringLimits,
) -> Result<String, Error> {
    let mut envelope = AuthoredStandaloneFootprint::new("artwork", "F.Cu");
    envelope.footprint.graphics = artwork.graphics.to_vec();
    envelope.footprint.texts = artwork.texts.to_vec();
    envelope
        .footprint
        .texts
        .extend(artwork.field_texts.iter().map(|field| field.text.clone()));
    envelope.footprint.properties = artwork.properties.to_vec();
    let emitted = envelope.canonical_text(limits)?;
    if artwork.field_texts.is_empty() {
        return Ok(emitted);
    }
    let (_, spans) = root_and_spans(&emitted, &["footprint"])?;
    let texts = spans
        .iter()
        .filter(|span| span.depth == 1 && span.head.as_deref() == Some("fp_text"))
        .collect::<Vec<_>>();
    if texts.len() != artwork.texts.len() + artwork.field_texts.len() {
        return Err(invalid(
            "Authored footprint text count changed before role emission",
        ));
    }
    let mut patches = Vec::new();
    for (span, field) in texts
        .iter()
        .skip(artwork.texts.len())
        .zip(artwork.field_texts)
    {
        let token = Lexer::new(span.text(&emitted)?)
            .nth(2)
            .transpose()?
            .ok_or_else(|| invalid("Authored footprint text has no role token"))?;
        if token.kind != TokenKind::Atom || token.lexeme != "user" {
            return Err(invalid(
                "Authored footprint text role changed before field emission",
            ));
        }
        let start = span.range.start + token.position.offset;
        patches.push(Patch::new(
            start,
            start + token.lexeme.len(),
            field.kind.token(),
        ));
    }
    Ok(finish(&emitted, &patches, limits.max_output_bytes)?.source)
}
