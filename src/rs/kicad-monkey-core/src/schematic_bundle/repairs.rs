//! What the index does instead of stopping, following KiCad's loader.
//!
//! A file that cannot be read or parsed, a sheet whose file is missing and a
//! sheet that repeats an ancestor each get an empty page, as KiCad shows them
//! (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:217-296), with an error
//! diagnostic. Repeated UUIDs are made unique as KiCad's parser does, with an
//! info diagnostic. The repaired text is owned by the index, so every later
//! stage reads the same source.

use super::{SchematicDefinition, parse_schematic_definition_text};
use crate::schematic_diagnostics::{
    KiCadDiagnostic, KiCadDiagnosticCode, RepeatedUuid, effective_uuid_text,
};
use crate::source_bundle::{SourceBundle, SourceBundleError, SourceFile};
use kicad_monkey_contracts::generated::source_bundle_manifest::SourceKind;
use std::collections::HashMap;

/// Outcome of parsing one schematic source file before merging into
/// [`IndexRepairs`].
pub(super) type ParsedSourceOutcome =
    Result<(SchematicDefinition, Option<(String, Vec<RepeatedUuid>)>), SourceBundleError>;

/// Parse every schematic in the bundle, root first and then in bundle order,
/// on up to four threads.
pub(super) fn parse_schematic_sources(
    bundle: &SourceBundle,
) -> Vec<(&SourceFile, ParsedSourceOutcome)> {
    let root_path = bundle.root_schematic_path();
    let sources =
        std::iter::once(bundle.root_schematic())
            .chain(bundle.sources().filter(|source| {
                source.kind() == SourceKind::Schematic && source.path() != root_path
            }))
            .collect::<Vec<_>>();
    let parsed = crate::parallel::map_in_order(&sources, 4, |source| parse_source_file(source));
    sources.into_iter().zip(parsed).collect()
}

/// Pure, thread-safe parse of one schematic source file.
fn parse_source_file(source: &SourceFile) -> ParsedSourceOutcome {
    let path = source.path();
    source.text().and_then(|text| {
        let effective = effective_uuid_text(text);
        let parse_text = effective.as_ref().map_or(text, |(owned, _)| owned.as_str());
        parse_schematic_definition_text(parse_text, path).map(|definition| (definition, effective))
    })
}

/// Text of an empty page: KiCad gives a new screen the default A4 page.
pub(super) const EMPTY_SCHEMATIC: &str = "(kicad_sch (paper \"A4\"))";

#[derive(Clone, Debug, Default)]
pub(super) struct IndexRepairs {
    /// Source text that differs from the bundle bytes, by bundle path.
    pub(super) effective_text: HashMap<String, String>,
    /// Files that could not be read or parsed, with the parse error.
    pub(super) unreadable: std::collections::BTreeMap<String, SourceBundleError>,
    pub(super) diagnostics: Vec<KiCadDiagnostic>,
    /// Sheets KiCad removes from a file because they repeat an ancestor, by
    /// bundle path of the file and sheet index in source order.
    pub(super) removed_sheets: HashMap<String, std::collections::BTreeSet<usize>>,
}

impl IndexRepairs {
    /// Record a parsed source outcome in deterministic order; a failure gives
    /// an empty page and is remembered.
    pub(super) fn record_parsed(
        &mut self,
        path: &str,
        parsed: ParsedSourceOutcome,
    ) -> SchematicDefinition {
        match parsed {
            Ok((definition, effective)) => {
                if let Some((text, repeats)) = effective {
                    for repeat in repeats {
                        self.diagnostics.push(KiCadDiagnostic::new(
                            KiCadDiagnosticCode::UuidRepeated,
                            path,
                            repeat.owner,
                            Some(repeat.original.clone()),
                            format!(
                                "repeated UUID {} is read as {}",
                                repeat.original, repeat.replacement
                            ),
                        ));
                    }
                    self.effective_text.insert(path.to_owned(), text);
                }
                definition
            }
            Err(error) => {
                self.unreadable.insert(path.to_owned(), error);
                self.placeholder(path)
            }
        }
    }

    /// An empty page for `path`, whose text is the empty schematic.
    pub(super) fn placeholder(&mut self, path: &str) -> SchematicDefinition {
        self.effective_text
            .insert(path.to_owned(), EMPTY_SCHEMATIC.to_owned());
        super::empty_definition(path)
    }

    pub(super) fn source_text<'a>(
        &'a self,
        bundle: &'a SourceBundle,
        path: &str,
    ) -> Result<Option<&'a str>, SourceBundleError> {
        if let Some(text) = self.effective_text.get(path) {
            return Ok(Some(text.as_str()));
        }
        bundle.source(path)?.map(SourceFile::text).transpose()
    }
}
