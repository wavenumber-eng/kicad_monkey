//! Explicit placed-field size loading; all other field facts stay authored.
use super::*;
use crate::schematic_native_load::{SchematicNativeLoadedNumber, loaded_number};
use crate::sexpr::{Error, ErrorKind, Token};

/// Final explicit size after KiCad10.0.5 parseInternalUnits/SetTextSize.
/// Schematic IU are100nm; the safety interval is10..=2_500_000IU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchematicFieldNativeTextSize {
    pub width_iu: i64,
    pub height_iu: i64,
    pub normalized: bool,
    pub coordinate_clamped: bool,
    pub safety_clamped: bool,
}

/// Original property selector/raw projection and independent explicit-size fact.
/// `None` grants no constructor/default-size or other text-style authority.
#[derive(Clone, Debug)]
pub struct SchematicFieldWithNativeTextSize {
    pub source: SchematicFieldRecord,
    pub text_size: Result<Option<SchematicFieldNativeTextSize>, SourceBundleError>,
}

impl SchematicSymbolSourceView<'_> {
    /// Read every original property once. Repeated effects/font/size assignments
    /// replay in source order; absent explicit size remainsNone. Raw getters,
    /// source bytes, identities, positions and visibility are unchanged.
    /// Content failures are row-local; resource/contract failures are outerErr.
    pub fn placed_fields_with_native_text_size(
        &self,
        placed_ordinal: usize,
    ) -> Result<Vec<SchematicFieldWithNativeTextSize>, SourceBundleError> {
        let Some(placed) = self.placed_symbol_source(placed_ordinal) else {
            return Ok(Vec::new());
        };
        let spans = children_with_error(placed.source, &["property"], self.path, source_error)?;
        let mut rows = Vec::new();
        rows.try_reserve(spans.len()).map_err(|_| {
            SourceBundleError::new(
                SourceBundleErrorKind::ResourceLimit,
                Some(self.path),
                "native field-size row allocation failed",
            )
        })?;
        for (ordinal, span) in spans.into_iter().enumerate() {
            let source_range = (placed.source_range.start + span.range.start)
                ..(placed.source_range.start + span.range.end);
            let source = &placed.source[span.range];
            let field = content_facet(parse_field_with_error(
                source,
                source_range.start,
                self.path,
                source_error,
            ))?;
            let text_size = content_facet(explicit_size(source, self.path))?;
            rows.push(SchematicFieldWithNativeTextSize {
                source: SchematicFieldRecord {
                    ordinal,
                    source_range,
                    field,
                },
                text_size,
            });
        }
        Ok(rows)
    }
}

fn content_facet<T>(
    value: Result<T, SourceBundleError>,
) -> Result<Result<T, SourceBundleError>, SourceBundleError> {
    match value {
        Err(error) if error.kind != SourceBundleErrorKind::Schematic => Err(error),
        other => Ok(other),
    }
}

fn source_error(path: &str, error: Error) -> SourceBundleError {
    SourceBundleError::new(
        match error.kind {
            ErrorKind::ResourceLimit => SourceBundleErrorKind::ResourceLimit,
            ErrorKind::InvalidSelector | ErrorKind::InvalidSpan => SourceBundleErrorKind::Contract,
            _ => SourceBundleErrorKind::Schematic,
        },
        Some(path),
        error.to_string(),
    )
}

fn bare_head(source: &str, expected: &str, path: &str) -> Result<(), SourceBundleError> {
    let mut lexer = Lexer::new(source);
    let mut next = || {
        lexer
            .next()
            .transpose()
            .map_err(|error| source_error(path, error))?
            .ok_or_else(|| failure(path, "incomplete native field-size form"))
    };
    if next()?.kind != TokenKind::Left {
        return Err(failure(
            path,
            "native field-size form requires opening list",
        ));
    }
    let head = next()?;
    if head.kind != TokenKind::Atom || head.lexeme != expected {
        return Err(failure(
            path,
            "native field-size roles require bare keywords",
        ));
    }
    Ok(())
}

fn explicit_size(
    source: &str,
    path: &str,
) -> Result<Option<SchematicFieldNativeTextSize>, SourceBundleError> {
    native_token_gaps(source, path)?;
    bare_head(source, "property", path)?;
    let mut final_size = None;
    // Native parseSchField/parseEDA_TEXT traverse all three levels in source
    // order. Even an earlier malformed assignment cannot hide behind a later one.
    for effects in children_with_error(source, &["effects"], path, source_error)? {
        let effects = &source[effects.range];
        bare_head(effects, "effects", path)?;
        for font in children_with_error(effects, &["font"], path, source_error)? {
            let font = &effects[font.range];
            bare_head(font, "font", path)?;
            for size in children_with_error(font, &["size"], path, source_error)? {
                let size = &font[size.range];
                bare_head(size, "size", path)?;
                let values = crate::schematic_connection_source::scalars(size, 2, path)?;
                let height = native_number(&values[0], path)?;
                let width = native_number(&values[1], path)?;
                let width_iu = width.iu.clamp(10, 2_500_000);
                let height_iu = height.iu.clamp(10, 2_500_000);
                let coordinate_clamped = width.clamped || height.clamped;
                let safety_clamped = width_iu != width.iu || height_iu != height.iu;
                final_size = Some(SchematicFieldNativeTextSize {
                    width_iu,
                    height_iu,
                    normalized: width.normalized
                        || height.normalized
                        || coordinate_clamped
                        || safety_clamped,
                    coordinate_clamped,
                    safety_clamped,
                });
            }
        }
    }
    Ok(final_size)
}

fn native_token_gaps(source: &str, path: &str) -> Result<(), SourceBundleError> {
    let mut end = 0;
    let mut line_has_content = false;
    for token in Lexer::new(source) {
        let token = token.map_err(|error| source_error(path, error))?;
        let mut gap = source[end..token.position.offset].bytes();
        while let Some(byte) = gap.next() {
            match byte {
                b' ' | b'\t' | b'\0' => {}
                b'\n' | b'\r' => line_has_content = false,
                b'#' if !line_has_content => {
                    // A source line comment is already one skipped lexer gap.
                    // Unicode inside it, as inside quoted tokens, is not a
                    // separator and must not be rejected by this size profile.
                    for byte in gap.by_ref() {
                        if matches!(byte, b'\n' | b'\r') {
                            break;
                        }
                    }
                    line_has_content = false;
                }
                _ => {
                    return Err(failure(
                        path,
                        "native field syntax requires DSN ASCII separators",
                    ));
                }
            }
        }
        end = token.position.offset + token.lexeme.len();
        line_has_content = true;
    }
    Ok(())
}

fn native_number(
    token: &Token<'_>,
    path: &str,
) -> Result<SchematicNativeLoadedNumber, SourceBundleError> {
    // NeedNUMBER excludes quoted strings; fast_float::general has no
    // allow_leading_plus. The exponent's own '+' remains permitted.
    if !matches!(token.kind, TokenKind::Integer | TokenKind::Float) || token.lexeme.starts_with('+')
    {
        return Err(failure(
            path,
            "native field size requires a NUMBER token without leading plus",
        ));
    }
    let value = token
        .lexeme
        .parse::<f64>()
        .map_err(|error| failure(path, error))?;
    // Rust accepts overflowing/underflowing f64 spellings as inf/zero, whereas
    // native fast_float reports conversion failure. Check the original decimal
    // significand rather than replacing a rejected nonzero value with zero.
    let significand = token.lexeme.split(['e', 'E']).next().unwrap_or("");
    if !value.is_finite()
        || value == 0.0 && significand.bytes().any(|byte| matches!(byte, b'1'..=b'9'))
    {
        return Err(failure(
            path,
            "native field size exceeds finite binary64 conversion range",
        ));
    }
    loaded_number(value, path)
}
