//! Bounded extraction of KiCad's zstd-compressed schematic sidecars.

use crate::sexpr::{Lexer, Token, TokenKind, decode_quoted};
use crate::{EmbeddedFile, EmbeddedFileOwner, FormSpan, Selector, scan_form_spans};
use std::collections::BTreeSet;
use std::fmt;
use std::io::Read;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicEmbeddedFile {
    pub name: String,
    pub file_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicEmbeddedError(String);

impl fmt::Display for SchematicEmbeddedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SchematicEmbeddedError {}

/// List the schematic's embedded files in source order from their declarations
/// alone, as the PCB view lists its own. Each entry states whether its data is
/// absent, empty or encoded; no payload is decoded, so a data-less or broken
/// file does not hide the others. An entry whose declaration cannot be read is
/// its own error. Decode a listed file with [`decode_schematic_embedded_file`].
pub fn schematic_embedded_file_entries(
    source: &str,
) -> Result<Vec<Result<EmbeddedFile, SchematicEmbeddedError>>, SchematicEmbeddedError> {
    Ok(embedded_file_spans(source)?
        .iter()
        .map(|span| {
            crate::embedded_resource::metadata_from_span(source, span, EmbeddedFileOwner::Schematic)
                .map_err(|error| embedded_error(error.to_string()))
        })
        .collect())
}

/// Decode one listed schematic embedded file, checking its source checksum.
/// `None` means the entry authors no `(data ...)` form; KiCad 9.0.0's empty
/// `(data)` form decodes to zero bytes.
pub fn decode_schematic_embedded_file(
    source: &str,
    file: &EmbeddedFile,
) -> Result<Option<Vec<u8>>, SchematicEmbeddedError> {
    if file.owner != EmbeddedFileOwner::Schematic {
        return Err(embedded_error(format!(
            "embedded {:?} is not a schematic's file",
            file.name
        )));
    }
    crate::embedded_resource::decoded_data(source, file)
        .map_err(|error| embedded_error(error.to_string()))
}

/// Read one exact, unambiguous schematic resource, checking its source checksum.
/// Other payloads are never decoded, so an unrelated broken font or image does not
/// prevent the selected worksheet from loading. The returned bytes remain in memory.
pub fn schematic_embedded_file(
    source: &str,
    name: &str,
    file_type: &str,
) -> Result<Option<SchematicEmbeddedFile>, SchematicEmbeddedError> {
    let mut selected = None;
    for file in schematic_embedded_file_entries(source)? {
        let file = file?;
        if file.name != name || file.file_type != file_type {
            continue;
        }
        if selected.replace(file).is_some() {
            return Err(embedded_error(format!(
                "embedded {file_type} {name:?} is ambiguous"
            )));
        }
    }
    selected
        .map(|file| {
            let bytes = decode_schematic_embedded_file(source, &file)?
                .ok_or_else(|| embedded_error(format!("embedded {name:?} has no payload")))?;
            Ok(SchematicEmbeddedFile {
                name: file.name,
                file_type: file.file_type,
                bytes,
            })
        })
        .transpose()
}

/// Decode every embedded file of the schematic. Any entry that cannot be
/// decoded, including one with no or empty data, fails the whole call; list
/// with [`schematic_embedded_file_entries`] to read each file on its own.
pub fn schematic_embedded_files(
    source: &str,
) -> Result<Vec<SchematicEmbeddedFile>, SchematicEmbeddedError> {
    embedded_file_spans(source)?
        .iter()
        .map(|span| decode_file(source, span))
        .collect()
}

fn embedded_file_spans(source: &str) -> Result<Vec<FormSpan>, SchematicEmbeddedError> {
    scan_form_spans(
        source,
        &Selector {
            paths: Some(BTreeSet::from([vec![
                "kicad_sch".to_owned(),
                "embedded_files".to_owned(),
                "file".to_owned(),
            ]])),
            min_depth: Some(2),
            max_depth: Some(2),
            ..Selector::default()
        },
    )
    .map_err(|error| embedded_error(error.to_string()))
}

fn decode_file(
    source: &str,
    span: &FormSpan,
) -> Result<SchematicEmbeddedFile, SchematicEmbeddedError> {
    let form = span
        .text(source)
        .map_err(|error| embedded_error(error.to_string()))?;
    let mut lexer = Lexer::new(form);
    let mut depth = 0_usize;
    let mut expecting_head = false;
    let mut field = "";
    let mut name = String::new();
    let mut file_type = String::new();
    let mut encoded = String::new();
    while let Some(token) = lexer
        .next()
        .transpose()
        .map_err(|error| embedded_error(error.to_string()))?
    {
        match token.kind {
            TokenKind::Left => {
                depth = depth.saturating_add(1);
                expecting_head = true;
            }
            TokenKind::Right => {
                if depth == 2 {
                    field = "";
                }
                depth = depth.saturating_sub(1);
                expecting_head = false;
            }
            _ if expecting_head => {
                if depth == 2 {
                    field = token.lexeme;
                }
                expecting_head = false;
            }
            _ if depth == 2 && field == "name" && name.is_empty() => {
                name = token_text(token);
            }
            _ if depth == 2 && field == "type" && file_type.is_empty() => {
                file_type = token_text(token);
            }
            _ if depth == 2 && field == "data" => encoded.push_str(token.lexeme.trim()),
            _ => {}
        }
    }
    let encoded = encoded.trim_matches('|');
    let compressed = decode_base64(encoded)?;
    let mut decoder = zstd::stream::read::Decoder::new(compressed.as_slice())
        .map_err(|error| embedded_error(format!("embedded zstd payload is invalid: {error}")))?;
    let mut bytes = Vec::new();
    decoder
        .read_to_end(&mut bytes)
        .map_err(|error| embedded_error(format!("could not decompress embedded file: {error}")))?;
    Ok(SchematicEmbeddedFile {
        name,
        file_type,
        bytes,
    })
}

fn token_text(token: Token<'_>) -> String {
    if token.kind == TokenKind::QuotedString {
        decode_quoted(token.lexeme)
    } else {
        token.lexeme.to_owned()
    }
}

fn decode_base64(value: &str) -> Result<Vec<u8>, SchematicEmbeddedError> {
    let bytes = value.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(embedded_error("embedded base64 length is invalid"));
    }
    let padding = bytes.iter().rev().take_while(|byte| **byte == b'=').count();
    let decoded_len = (bytes.len() / 4)
        .checked_mul(3)
        .and_then(|length| length.checked_sub(padding))
        .ok_or_else(|| embedded_error("embedded base64 size overflowed"))?;
    let mut output = Vec::with_capacity(decoded_len);
    for (block_index, encoded) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let mut block = [0_u8; 4];
        for (index, byte) in encoded.iter().copied().enumerate() {
            block[index] = match byte {
                b'A'..=b'Z' => byte - b'A',
                b'a'..=b'z' => byte - b'a' + 26,
                b'0'..=b'9' => byte - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => 64,
                _ => return Err(embedded_error("embedded base64 data is invalid")),
            };
        }
        let last = block_index + 1 == bytes.len() / 4;
        if block[0] == 64
            || block[1] == 64
            || (!last && block[3] == 64)
            || (block[2] == 64 && block[3] != 64)
            || (block[2] == 64 && block[1] & 0x0f != 0)
            || (block[3] == 64 && block[2] != 64 && block[2] & 0x03 != 0)
        {
            return Err(embedded_error("embedded base64 padding is invalid"));
        }
        output.push((block[0] << 2) | (block[1] >> 4));
        if block[2] != 64 {
            output.push((block[1] << 4) | (block[2] >> 2));
        }
        if block[3] != 64 {
            output.push((block[2] << 6) | block[3]);
        }
    }
    Ok(output)
}

fn embedded_error(message: impl Into<String>) -> SchematicEmbeddedError {
    SchematicEmbeddedError(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_base64_rejects_noncanonical_padding() {
        for encoded in ["AA=A", "AB==", "AAB="] {
            assert!(decode_base64(encoded).is_err());
        }
    }
}
