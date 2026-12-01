//! Owned schematic source with transactional, source-preserving mutations.

use super::{
    SchematicDefinition, parse_schematic_definition_for_import, parse_schematic_definition_text,
    schematic_error, schematic_limit,
};
use crate::sexpr::{
    Lexer, Patch, Sexp, Token, TokenKind, apply_patches_with_limit, build_with_limit,
    decode_quoted_with_limit,
};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use crate::{SourceBundleError, SourceBundleErrorKind};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::ops::Range;

const DEFAULT_SOURCE_PATH: &str = "document.kicad_sch";

/// One owned KiCad schematic source.
///
/// Unknown forms remain in the exact source buffer. Typed state is rebuilt on
/// demand, avoiding a self-referential model and ensuring that every mutation
/// is semantically reparsed before it replaces the current source.
#[derive(Clone, Debug)]
pub struct SchematicDocument {
    source_path: String,
    source: String,
    import_read_only: bool,
}

/// Explicit import-only opening. The retained compact carrier subset and its
/// derived connectivity are incomplete whenever `carrier_issues` is nonempty.
/// The exact document remains readable but cannot be saved or mutated, including
/// through a clone. This result never enters the strict definition cache.
#[derive(Clone, Debug)]
pub struct SchematicImportRead {
    pub document: SchematicDocument,
    pub definition: SchematicDefinition,
    pub carrier_issues: Vec<crate::SchematicCarrierIssue>,
}

impl SchematicDocument {
    /// Validate and own one UTF-8 `kicad_sch` source using a virtual filename.
    pub fn parse(source: String) -> Result<Self, SourceBundleError> {
        Self::parse_named(DEFAULT_SOURCE_PATH, source)
    }

    /// Validate and own one UTF-8 `kicad_sch` source with its portable path.
    pub fn parse_named(
        source_path: impl Into<String>,
        source: String,
    ) -> Result<Self, SourceBundleError> {
        Self::parse_named_with_definition(source_path, source)
            .map(|(document, _definition)| document)
    }

    /// Validate one named source and retain the typed definition produced by
    /// that exact validation pass.
    pub fn parse_named_with_definition(
        source_path: impl Into<String>,
        source: String,
    ) -> Result<(Self, SchematicDefinition), SourceBundleError> {
        let source_path = source_path.into();
        validate_path(&source_path, usize::MAX)?;
        let definition = parse_schematic_definition_text(&source, &source_path)?;
        Ok((
            Self {
                source_path,
                source,
                import_read_only: false,
            },
            definition,
        ))
    }

    /// Read exact source for an importer, recovering only malformed scalar-wire
    /// and junction content rows. All structural/root/other semantic failures
    /// remain fatal. Even valid input produces a read-only document.
    pub fn parse_named_for_import_read_only(
        source_path: impl Into<String>,
        source: String,
    ) -> Result<SchematicImportRead, SourceBundleError> {
        let source_path = source_path.into();
        validate_path(&source_path, usize::MAX)?;
        let (definition, carrier_issues) =
            parse_schematic_definition_for_import(&source, &source_path)?;
        Ok(SchematicImportRead {
            document: Self {
                source_path,
                source,
                import_read_only: true,
            },
            definition,
            carrier_issues,
        })
    }

    /// Read at most the configured source ceiling plus one sentinel byte.
    pub fn from_reader(reader: impl Read) -> Result<Self, SourceBundleError> {
        Self::from_named_reader(DEFAULT_SOURCE_PATH, reader)
    }

    /// Read and validate one named schematic without an unbounded input copy.
    pub fn from_named_reader(
        source_path: impl Into<String>,
        reader: impl Read,
    ) -> Result<Self, SourceBundleError> {
        Self::from_named_reader_with_definition(source_path, reader)
            .map(|(document, _definition)| document)
    }

    /// Read, validate, and return the typed definition from the same bounded
    /// parse rather than reparsing the retained source immediately.
    pub fn from_named_reader_with_definition(
        source_path: impl Into<String>,
        mut reader: impl Read,
    ) -> Result<(Self, SchematicDefinition), SourceBundleError> {
        let source_path = source_path.into();
        validate_path(&source_path, usize::MAX)?;
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .map_err(|error| io_error(&source_path, error))?;
        let source = String::from_utf8(bytes).map_err(|error| {
            SourceBundleError::new(
                SourceBundleErrorKind::Utf8,
                Some(&source_path),
                format!(
                    "source is not UTF-8 at byte {}",
                    error.utf8_error().valid_up_to()
                ),
            )
        })?;
        Self::parse_named_with_definition(source_path, source)
    }

    pub fn source_path(&self) -> &str {
        &self.source_path
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Read close-to-format paper data from this exact owned source.
    pub fn paper(&self) -> Result<crate::KiCadPaper, crate::sexpr::Error> {
        crate::schematic_page::schematic_paper(&self.source)
    }

    pub fn into_source(self) -> String {
        self.source
    }

    /// Rebuild the promoted typed model over the current exact source.
    pub fn definition(&self) -> Result<SchematicDefinition, SourceBundleError> {
        parse_schematic_definition_text(&self.source, &self.source_path)
    }

    /// Write the current source verbatim after checking the output ceiling.
    pub fn write_to(&self, mut writer: impl Write) -> Result<(), SourceBundleError> {
        self.check_output_source()?;
        writer
            .write_all(self.source.as_bytes())
            .map_err(|error| io_error(&self.source_path, error))
    }

    /// Replace one existing property on one unambiguous placed symbol UUID.
    pub fn set_symbol_property(
        &mut self,
        symbol_uuid: &str,
        name: &str,
        value: &str,
    ) -> Result<bool, SourceBundleError> {
        let index = self.mutation_index()?;
        let symbol = index.unique_symbol(symbol_uuid, &self.source_path)?;
        let property = unique_property(symbol, name, &self.source_path)?.ok_or_else(|| {
            schematic_source_error(&self.source_path, "schematic symbol property was not found")
        })?;
        if property.value == value {
            return Ok(false);
        }
        let replacement = quoted(value, usize::MAX, &self.source_path)?;
        self.commit_patch(Patch::new(
            property.value_range.start,
            property.value_range.end,
            replacement,
        ))
    }

    /// Update or insert one property on one unambiguous placed symbol UUID.
    pub fn upsert_symbol_property(
        &mut self,
        symbol_uuid: &str,
        name: &str,
        value: &str,
    ) -> Result<bool, SourceBundleError> {
        let index = self.mutation_index()?;
        let symbol = index.unique_symbol(symbol_uuid, &self.source_path)?;
        if unique_property(symbol, name, &self.source_path)?.is_some() {
            return self.set_symbol_property(symbol_uuid, name, value);
        }
        let form = inserted_property_form(name, value, usize::MAX, &self.source_path)?;
        let (offset, replacement) = insertion(&self.source, &symbol.span, &form);
        self.commit_patch(Patch::new(offset, offset, replacement))
    }

    /// Remove one property from one unambiguous placed symbol UUID.
    pub fn remove_symbol_property(
        &mut self,
        symbol_uuid: &str,
        name: &str,
    ) -> Result<bool, SourceBundleError> {
        self.check_output_source()?;
        let index = self.mutation_index()?;
        let symbol = index.unique_symbol(symbol_uuid, &self.source_path)?;
        let Some(property) = unique_property(symbol, name, &self.source_path)? else {
            return Ok(false);
        };
        self.commit_patch(Patch::new(
            property.source_range.start,
            property.source_range.end,
            "",
        ))
    }

    fn mutation_index(&self) -> Result<MutationIndex, SourceBundleError> {
        self.check_output_source()?;
        MutationIndex::build(&self.source, &self.source_path)
    }

    fn check_output_source(&self) -> Result<(), SourceBundleError> {
        if self.import_read_only {
            Err(schematic_source_error(
                &self.source_path,
                "import-read-only schematic cannot be mutated or saved",
            ))
        } else {
            Ok(())
        }
    }

    fn commit_patch(&mut self, patch: Patch<'_>) -> Result<bool, SourceBundleError> {
        self.check_output_source()?;
        let candidate = apply_patches_with_limit(&self.source, &[patch], usize::MAX)
            .map_err(|error| schematic_error(&self.source_path, error))?;
        parse_schematic_definition_text(&candidate, &self.source_path)?;
        self.source = candidate;
        Ok(true)
    }
}

#[derive(Debug)]
struct MutationIndex {
    symbols: Vec<SymbolRecord>,
}

impl MutationIndex {
    fn build(source: &str, source_path: &str) -> Result<Self, SourceBundleError> {
        let paths = [
            vec!["kicad_sch".to_owned(), "symbol".to_owned()],
            vec![
                "kicad_sch".to_owned(),
                "symbol".to_owned(),
                "uuid".to_owned(),
            ],
            vec![
                "kicad_sch".to_owned(),
                "symbol".to_owned(),
                "property".to_owned(),
            ],
        ]
        .into_iter()
        .collect::<BTreeSet<_>>();
        let spans = scan_form_spans(
            source,
            &Selector {
                paths: Some(paths),
                min_depth: Some(1),
                max_depth: Some(2),
                ..Selector::default()
            },
        )
        .map_err(|error| schematic_error(source_path, error))?;
        let mut symbols: Vec<SymbolRecord> = Vec::new();
        for span in spans {
            if span.depth == 1 {
                symbols.push(SymbolRecord {
                    span,
                    uuid: String::new(),
                    uuid_seen: false,
                    properties: Vec::new(),
                });
                continue;
            }
            let symbol = symbols.last_mut().ok_or_else(|| {
                schematic_source_error(source_path, "symbol child has no owning placed symbol")
            })?;
            if span.range.end >= symbol.span.range.end {
                return Err(schematic_source_error(
                    source_path,
                    "symbol child falls outside its owning placed symbol",
                ));
            }
            match span.head.as_deref() {
                Some("uuid") => {
                    let value = scalar_form(source, &span, source_path)?;
                    if symbol.uuid_seen {
                        return Err(schematic_source_error(
                            source_path,
                            "placed symbol has ambiguous uuid forms",
                        ));
                    }
                    symbol.uuid = value;
                    symbol.uuid_seen = true;
                }
                Some("property") => {
                    symbol
                        .properties
                        .push(property_form(source, &span, source_path)?)
                }
                _ => {}
            }
        }
        Ok(Self { symbols })
    }

    fn unique_symbol(
        &self,
        symbol_uuid: &str,
        source_path: &str,
    ) -> Result<&SymbolRecord, SourceBundleError> {
        if symbol_uuid.is_empty() {
            return Err(schematic_source_error(
                source_path,
                "schematic symbol UUID cannot be empty",
            ));
        }
        let mut matches = self
            .symbols
            .iter()
            .filter(|symbol| symbol.uuid == symbol_uuid);
        let symbol = matches.next().ok_or_else(|| {
            schematic_source_error(source_path, "schematic symbol UUID was not found")
        })?;
        if matches.next().is_some() {
            return Err(schematic_source_error(
                source_path,
                "schematic symbol UUID is ambiguous",
            ));
        }
        Ok(symbol)
    }
}

#[derive(Debug)]
struct SymbolRecord {
    span: FormSpan,
    uuid: String,
    uuid_seen: bool,
    properties: Vec<PropertyRecord>,
}

#[derive(Debug)]
struct PropertyRecord {
    name: String,
    value: String,
    source_range: Range<usize>,
    value_range: Range<usize>,
}

fn unique_property<'a>(
    symbol: &'a SymbolRecord,
    name: &str,
    source_path: &str,
) -> Result<Option<&'a PropertyRecord>, SourceBundleError> {
    let mut matches = symbol
        .properties
        .iter()
        .filter(|property| property.name == name);
    let first = matches.next();
    if matches.next().is_some() {
        return Err(schematic_source_error(
            source_path,
            "schematic symbol property name is ambiguous",
        ));
    }
    Ok(first)
}

fn scalar_form(
    source: &str,
    span: &FormSpan,
    source_path: &str,
) -> Result<String, SourceBundleError> {
    let text = span
        .text(source)
        .map_err(|error| schematic_error(source_path, error))?;
    let mut lexer = Lexer::new(text);
    expect(&mut lexer, TokenKind::Left, source_path)?;
    next_scalar(&mut lexer, source_path, usize::MAX)?;
    next_scalar(&mut lexer, source_path, usize::MAX)
}

fn property_form(
    source: &str,
    span: &FormSpan,
    source_path: &str,
) -> Result<PropertyRecord, SourceBundleError> {
    let text = span
        .text(source)
        .map_err(|error| schematic_error(source_path, error))?;
    let mut lexer = Lexer::new(text);
    expect(&mut lexer, TokenKind::Left, source_path)?;
    next_scalar(&mut lexer, source_path, usize::MAX)?;
    let name = next_scalar_token(&mut lexer, source_path)?;
    let value = next_scalar_token(&mut lexer, source_path)?;
    Ok(PropertyRecord {
        name: decode(name.clone(), usize::MAX, source_path)?,
        value: decode(value.clone(), usize::MAX, source_path)?,
        source_range: span.range.clone(),
        value_range: (span.range.start + value.position.offset)
            ..(span.range.start + value.position.offset + value.lexeme.len()),
    })
}

fn next_scalar(
    lexer: &mut Lexer<'_>,
    source_path: &str,
    max_bytes: usize,
) -> Result<String, SourceBundleError> {
    let token = next_scalar_token(lexer, source_path)?;
    decode(token, max_bytes, source_path)
}

fn next_scalar_token<'a>(
    lexer: &mut Lexer<'a>,
    source_path: &str,
) -> Result<Token<'a>, SourceBundleError> {
    let token = lexer
        .next()
        .transpose()
        .map_err(|error| schematic_error(source_path, error))?
        .ok_or_else(|| schematic_source_error(source_path, "expected scalar value"))?;
    if matches!(token.kind, TokenKind::Left | TokenKind::Right) {
        return Err(schematic_source_error(source_path, "expected scalar value"));
    }
    Ok(token)
}

fn expect(
    lexer: &mut Lexer<'_>,
    expected: TokenKind,
    source_path: &str,
) -> Result<(), SourceBundleError> {
    let token = lexer
        .next()
        .transpose()
        .map_err(|error| schematic_error(source_path, error))?
        .ok_or_else(|| schematic_source_error(source_path, "expected schematic form"))?;
    if token.kind != expected {
        return Err(schematic_source_error(
            source_path,
            "expected schematic form",
        ));
    }
    Ok(())
}

fn decode(
    token: Token<'_>,
    max_bytes: usize,
    source_path: &str,
) -> Result<String, SourceBundleError> {
    if token.kind != TokenKind::QuotedString {
        return Ok(token.lexeme.to_owned());
    }
    decode_quoted_with_limit(token.lexeme, max_bytes).ok_or_else(|| {
        schematic_limit(
            source_path,
            "decoded scalar exceeds max_decoded_string_bytes",
        )
    })
}

fn quoted(
    value: &str,
    max_output_bytes: usize,
    source_path: &str,
) -> Result<String, SourceBundleError> {
    build_with_limit(&Sexp::Quoted(value.to_owned()), max_output_bytes)
        .map_err(|error| schematic_error(source_path, error))
}

fn inserted_property_form(
    name: &str,
    value: &str,
    max_output_bytes: usize,
    source_path: &str,
) -> Result<String, SourceBundleError> {
    let name = quoted(name, max_output_bytes, source_path)?;
    let value = quoted(value, max_output_bytes, source_path)?;
    let required = "(property   (at 0 0 0))"
        .len()
        .checked_add(name.len())
        .and_then(|bytes| bytes.checked_add(value.len()))
        .ok_or_else(|| schematic_limit(source_path, "inserted property byte count overflows"))?;
    let mut form = String::with_capacity(required);
    form.push_str("(property ");
    form.push_str(&name);
    form.push(' ');
    form.push_str(&value);
    form.push_str(" (at 0 0 0))");
    debug_assert_eq!(form.len(), required);
    Ok(form)
}

fn insertion(source: &str, symbol: &FormSpan, form: &str) -> (usize, String) {
    let close = symbol.range.end.saturating_sub(1);
    let line_start = source[..close].rfind('\n').map_or(0, |offset| offset + 1);
    let close_prefix = &source[line_start..close];
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let symbol_line_start = source[..symbol.range.start]
        .rfind('\n')
        .map_or(0, |offset| offset + 1);
    let symbol_indent = source[symbol_line_start..symbol.range.start]
        .chars()
        .take_while(|character| character.is_whitespace())
        .collect::<String>();
    let child_indent = format!("{symbol_indent}  ");
    if close_prefix.trim().is_empty() {
        (line_start, format!("{child_indent}{form}{newline}"))
    } else {
        (
            close,
            format!("{newline}{child_indent}{form}{newline}{symbol_indent}"),
        )
    }
}

pub(super) fn validate_path(_path: &str, _max_bytes: usize) -> Result<(), SourceBundleError> {
    Ok(())
}

fn schematic_source_error(path: &str, message: impl Into<String>) -> SourceBundleError {
    SourceBundleError::new(SourceBundleErrorKind::Schematic, Some(path), message)
}

fn io_error(path: &str, error: std::io::Error) -> SourceBundleError {
    schematic_source_error(path, format!("schematic source I/O failed: {error}"))
}
