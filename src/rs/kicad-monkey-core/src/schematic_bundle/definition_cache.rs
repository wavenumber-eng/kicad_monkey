//! Source-owned parsed definitions; runtime lookups are rebuilt, never replayed.
use super::*;
use crate::source_bundle::SourceFile;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt, io::Write};

mod admission;
#[cfg(test)]
mod tests;

/// Maximum disposable packet size; an oversized valid Source still parses normally.
pub const MAX_SCHEMATIC_DEFINITION_CACHE_BYTES: usize = 64 * 1024 * 1024;
// Version 3 recognizes source-order body_style/convert aliases. Older packets
// may contain the old default style for identical Source, so reparse them.
const VERSION: u32 = 3;

/// Cache misses are disposable; current Source/programming failures remain distinct.
#[derive(Debug)]
pub enum SchematicDefinitionCacheError {
    /// Incompatible, corrupt or over-budget cached input; parse the current Source.
    Miss(String),
    /// A required current Source or owning runtime operation failed.
    Runtime(SourceBundleError),
}
impl fmt::Display for SchematicDefinitionCacheError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Miss(message) => write!(out, "schematic definition cache miss: {message}"),
            Self::Runtime(error) => error.fmt(out),
        }
    }
}
impl std::error::Error for SchematicDefinitionCacheError {}

/// Immutable definition issued only from a named parse or qualified packet replay.
/// It has no canonical PCB binding, native allocation or selected-variant capability.
#[derive(Debug)]
pub struct ParsedSchematicDefinition {
    source_bytes: usize,
    source_sha256: String,
    definition: SchematicDefinition,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet {
    version: u32,
    source_bytes: usize,
    source_sha256: String,
    definition_sha256: String,
    definition: SchematicDefinition,
}
#[derive(Serialize)]
struct PacketRef<'a> {
    version: u32,
    source_bytes: usize,
    source_sha256: &'a str,
    definition_sha256: String,
    definition: &'a SchematicDefinition,
}

impl ParsedSchematicDefinition {
    /// Parse once with the same Source parser and exact named limits used by documents.
    pub fn parse_named(path: &str, source: &str) -> Result<Self, SourceBundleError> {
        check_source(path, source)?;
        let definition = parse_schematic_definition_text(source, path)?;
        Ok(Self {
            source_bytes: source.len(),
            source_sha256: digest(source.as_bytes()),
            definition,
        })
    }
    /// Read the actual issued definition, including its admitted sheet references.
    pub fn definition(&self) -> &SchematicDefinition {
        &self.definition
    }
    /// Encode only parsed carriers and their exact Source/profile receipts.
    /// The host additionally binds producer identity and atomically stores the packet.
    pub fn encode(&self) -> Result<Vec<u8>, SchematicDefinitionCacheError> {
        let mut writer = BoundedBytes::default();
        let packet = PacketRef {
            version: VERSION,
            source_bytes: self.source_bytes,
            source_sha256: &self.source_sha256,
            definition_sha256: definition_digest(&self.definition)?,
            definition: &self.definition,
        };
        serde_json::to_writer(&mut writer, &packet)
            .map_err(|error| encode_error(error, writer.exceeded))?;
        Ok(writer.bytes)
    }
    /// Replay against current named bytes and the exact definition parser profile.
    /// Private indexes/connectivity are omitted from transport and rebuilt locally.
    pub fn replay(
        path: &str,
        source: &str,
        packet: &[u8],
    ) -> Result<Self, SchematicDefinitionCacheError> {
        check_source(path, source).map_err(SchematicDefinitionCacheError::Runtime)?;
        if packet.len() > MAX_SCHEMATIC_DEFINITION_CACHE_BYTES {
            return Err(miss("packet byte bound exceeded"));
        }
        let mut packet: Packet =
            serde_json::from_slice(packet).map_err(|error| miss(error.to_string()))?;
        if packet.version != VERSION
            || packet.source_bytes != source.len()
            || packet.source_sha256 != digest(source.as_bytes())
            || packet.definition.source_path != path
            || packet.definition_sha256 != definition_digest(&packet.definition)?
        {
            return Err(miss(
                "named Source, parser profile or packet digest differs",
            ));
        }
        admission::rebuild(&mut packet.definition, source.len())
            .map_err(|error| miss(error.to_string()))?;
        Ok(Self {
            source_bytes: packet.source_bytes,
            source_sha256: packet.source_sha256,
            definition: packet.definition,
        })
    }
    fn into_current(self, source: &SourceFile) -> Result<SchematicDefinition, SourceBundleError> {
        if self.definition.source_path != source.path()
            || self.source_bytes != source.bytes().len()
            || self.source_sha256 != digest(source.bytes())
        {
            return Err(scope_error(
                source.path(),
                "parsed definition belongs to another named Source or definition profile",
            ));
        }
        Ok(self.definition)
    }
}

impl SchematicBundleIndex {
    /// Reuse one admitted definition per current schematic Source. Reorder to
    /// ordinary root-first/manifest path order and realize fresh hierarchy/settings.
    /// max_occurrences controls the fresh hierarchy, not definition parse admission.
    pub fn build_from_admitted_definitions(
        bundle: &SourceBundle,
        definitions: Vec<ParsedSchematicDefinition>,
    ) -> Result<Self, SourceBundleError> {
        let mut pending = HashMap::new();
        for definition in definitions {
            let path = definition.definition.source_path.clone();
            if pending.insert(path.clone(), definition).is_some() {
                return Err(scope_error(&path, "duplicate parsed schematic receipt"));
            }
        }
        let mut ordered = Vec::new();
        let root = bundle.root_schematic();
        ordered.push(take_definition(&mut pending, root)?);
        for source in bundle.sources() {
            if source.kind() == SourceKind::Schematic && source.path() != root.path() {
                ordered.push(take_definition(&mut pending, source)?);
            }
        }
        if !pending.is_empty() {
            return Err(scope_error(
                root.path(),
                "parsed receipt roster has foreign sources",
            ));
        }
        let by_path = ordered
            .iter()
            .enumerate()
            .map(|(index, row)| (row.source_path.clone(), index))
            .collect();
        Self::assemble_definitions(
            bundle,
            super::Assembly {
                definitions: ordered,
                definition_by_path: by_path,
                repairs: super::IndexRepairs::default(),
            },
            false,
            0,
        )
        .map(|(index, _)| index)
    }
}
fn take_definition(
    pending: &mut HashMap<String, ParsedSchematicDefinition>,
    source: &SourceFile,
) -> Result<SchematicDefinition, SourceBundleError> {
    pending
        .remove(source.path())
        .ok_or_else(|| scope_error(source.path(), "current schematic has no parsed receipt"))?
        .into_current(source)
}
fn check_source(path: &str, _source: &str) -> Result<(), SourceBundleError> {
    document::validate_path(path, usize::MAX)?;
    Ok(())
}
fn scope_error(path: &str, message: &str) -> SourceBundleError {
    SourceBundleError::new(SourceBundleErrorKind::Schematic, Some(path), message)
}
fn miss(message: impl Into<String>) -> SchematicDefinitionCacheError {
    SchematicDefinitionCacheError::Miss(message.into())
}
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

struct DefinitionHash {
    hash: Sha256,
    bytes: usize,
    exceeded: bool,
}
impl Write for DefinitionHash {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(bytes.len())
            .ok_or_else(|| std::io::Error::other("packet bound overflow"))?;
        if self.bytes > MAX_SCHEMATIC_DEFINITION_CACHE_BYTES {
            self.exceeded = true;
            return Err(std::io::Error::other("packet byte bound exceeded"));
        }
        self.hash.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn definition_digest(
    definition: &SchematicDefinition,
) -> Result<String, SchematicDefinitionCacheError> {
    let mut writer = DefinitionHash {
        hash: Sha256::new(),
        bytes: 0,
        exceeded: false,
    };
    serde_json::to_writer(&mut writer, definition)
        .map_err(|error| encode_error(error, writer.exceeded))?;
    Ok(writer
        .hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
#[derive(Default)]
struct BoundedBytes {
    bytes: Vec<u8>,
    exceeded: bool,
}
impl Write for BoundedBytes {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_SCHEMATIC_DEFINITION_CACHE_BYTES.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(std::io::Error::other("packet byte bound exceeded"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn encode_error(error: serde_json::Error, exceeded: bool) -> SchematicDefinitionCacheError {
    if exceeded {
        miss("packet byte bound exceeded")
    } else {
        SchematicDefinitionCacheError::Runtime(scope_error("", &error.to_string()))
    }
}
