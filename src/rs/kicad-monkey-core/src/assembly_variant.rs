//! Captured, exact selected-variant evidence; no saved Design/PCB carrier.

use super::SchematicBundleIndex;
use crate::assembly_variant_reader::{self as reader, KiCadAuthoredVariant, KiCadVariantInstance};
use crate::{
    PcbBoardVariant, PcbFamily, PcbView, ProjectDocument, ProjectVariant, SchematicEffectiveSymbol,
    SourceBundle, SourceBundleError,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[path = "assembly_variant_schematic.rs"]
mod schematic;

pub(crate) fn schematic_variant_evidence(
    index: &SchematicBundleIndex,
    bundle: &SourceBundle,
    name: &str,
) -> Result<(Vec<KiCadVariantSymbol>, Vec<KiCadVariantDiagnostic>), SourceBundleError> {
    let mut diagnostics = Vec::new();
    let (symbols, _) = schematic::resolve(index, bundle, name, true, &mut diagnostics)?;
    Ok((symbols, diagnostics))
}
#[cfg(test)]
#[path = "assembly_variant_tests.rs"]
mod tests;

/// Scoped Source completeness; incomplete evidence never mutates physical PCB data.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadVariantDiagnostic {
    pub blocking: bool,
    pub code: &'static str,
    pub source_key: String,
    pub reference: Option<String>,
    pub message: String,
}

/// One occurrence's effective flags plus exact authored symbol override evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadVariantSymbol {
    pub occurrence_index: usize,
    pub symbol_index: usize,
    pub source_key: String,
    pub effective: SchematicEffectiveSymbol,
    pub instance: Option<KiCadVariantInstance>,
    pub authored: Option<KiCadAuthoredVariant>,
    pub qualified: bool,
}

/// Actual sheet-instance evidence; fields belong to this sheet, not its descendants.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadVariantSheet {
    pub occurrence_index: usize,
    pub source_key: String,
    pub instance: Option<KiCadVariantInstance>,
    pub authored: Option<KiCadAuthoredVariant>,
    pub qualified: bool,
}

/// Native board effective exclusions and DNP, independent of schematic flags.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadVariantFootprint {
    pub footprint_index: usize,
    pub footprint_uuid: Option<String>,
    pub source_key: String,
    pub dnp: bool,
    pub exclude_from_sim: bool,
    pub in_bom: bool,
    pub in_pos_files: bool,
    pub authored: Option<KiCadAuthoredVariant>,
    pub qualified: bool,
}

/// Private captured-source binding, exact project catalog, and immutable selected evidence.
#[derive(Clone, Debug)]
pub struct KiCadAssemblyVariantContext {
    name: String,
    selected: Option<ProjectVariant>,
    project_path: String,
    catalog: Vec<ProjectVariant>,
    board_catalog: Vec<PcbBoardVariant>,
    bundle_digest: [u8; 32],
    board_digest: [u8; 32],
    symbols: Vec<KiCadVariantSymbol>,
    sheets: Vec<KiCadVariantSheet>,
    footprints: Vec<KiCadVariantFootprint>,
    diagnostics: Vec<KiCadVariantDiagnostic>,
}

impl KiCadAssemblyVariantContext {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn selected(&self) -> Option<&ProjectVariant> {
        self.selected.as_ref()
    }
    pub fn project_path(&self) -> &str {
        &self.project_path
    }
    pub fn catalog(&self) -> &[ProjectVariant] {
        &self.catalog
    }
    pub fn board_catalog(&self) -> &[PcbBoardVariant] {
        &self.board_catalog
    }
    pub fn symbols(&self) -> &[KiCadVariantSymbol] {
        &self.symbols
    }
    pub fn sheets(&self) -> &[KiCadVariantSheet] {
        &self.sheets
    }
    pub fn footprints(&self) -> &[KiCadVariantFootprint] {
        &self.footprints
    }
    pub fn diagnostics(&self) -> &[KiCadVariantDiagnostic] {
        &self.diagnostics
    }
    pub fn complete(&self) -> bool {
        self.selected.is_some() && !self.diagnostics.iter().any(|row| row.blocking)
    }
    pub fn matches_sources(&self, bundle: &SourceBundle, board_source: &str) -> bool {
        self.bundle_digest == bundle.bundle_identity_sha256()
            && self.board_digest == <[u8; 32]>::from(Sha256::digest(board_source.as_bytes()))
    }
}

impl SchematicBundleIndex {
    /// Resolve one exact named project variant from the same captured bundle and
    /// acquired board families. Unknown/ambiguous scopes remain explicit diagnostics.
    #[allow(
        clippy::too_many_lines,
        reason = "assembly variant resolver validates project variant rules against board footprints explicitly"
    )]
    pub fn selected_assembly_variant_context(
        &self,
        bundle: &SourceBundle,
        board: &PcbView<'_>,
        name: &str,
    ) -> Result<KiCadAssemblyVariantContext, SourceBundleError> {
        if self.bundle_identity_sha256 != bundle.bundle_identity_sha256() {
            return Err(reader::error(
                bundle.root_schematic_path(),
                "variant index belongs to a different source bundle",
            ));
        }
        if name.is_empty() {
            return Err(reader::error(
                bundle.root_schematic_path(),
                "selected variant context requires a nonempty named selection",
            ));
        }
        if ![
            PcbFamily::Footprints,
            PcbFamily::FootprintProperties,
            PcbFamily::Variants,
        ]
        .iter()
        .all(|family| board.selection().contains(*family))
        {
            return Err(reader::error(
                bundle.root_schematic_path(),
                "variant context requires acquired footprint, property and variant families",
            ));
        }
        let project = bundle.project().ok_or_else(|| {
            reader::error(
                bundle.root_schematic_path(),
                "named variant requires its project source",
            )
        })?;
        let document = ProjectDocument::from_reader(project.bytes())
            .map_err(|fault| reader::error(project.path(), fault.to_string()))?;
        let catalog = document
            .view()
            .variants()
            .map_err(|fault| reader::error(project.path(), fault.to_string()))?;
        let selected = catalog
            .iter()
            .filter(|variant| variant.name == name)
            .collect::<Vec<_>>();
        let mut diagnostics = Vec::new();
        let board_catalog = board
            .variants()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|fault| reader::error("PCB", fault.to_string()))?;
        let board_matches = board_catalog
            .iter()
            .filter(|entry| entry.name == name)
            .count();
        if board_matches > 1 {
            issue(
                &mut diagnostics,
                true,
                "variant.board_catalog_ambiguous",
                "PCB",
                None,
                "Selected board catalog has duplicate named entries",
            );
        }
        if !board_catalog.is_empty() && board_matches == 0 {
            issue(
                &mut diagnostics,
                false,
                "variant.board_catalog_absent",
                "PCB",
                None,
                "Selected project variant is absent from the board catalog; missing footprint clauses inherit native base state",
            );
        }
        let selected = match selected.as_slice() {
            [selected] => Some((*selected).clone()),
            _ => {
                issue(
                    &mut diagnostics,
                    true,
                    "variant.catalog_selection",
                    project.path(),
                    None,
                    "Requested variant requires one exact canonical project-catalog entry",
                );
                None
            }
        };
        let (symbols, sheets) =
            schematic::resolve(self, bundle, name, selected.is_some(), &mut diagnostics)?;
        let footprints = self.footprint_variants(
            board,
            name,
            selected.is_some() && board_matches < 2,
            &mut diagnostics,
        )?;
        Ok(KiCadAssemblyVariantContext {
            name: name.into(),
            selected,
            project_path: project.path().into(),
            catalog,
            board_catalog,
            bundle_digest: self.bundle_identity_sha256,
            board_digest: Sha256::digest(board.source().as_bytes()).into(),
            symbols,
            sheets,
            footprints,
            diagnostics,
        })
    }

    fn footprint_variants(
        &self,
        board: &PcbView<'_>,
        name: &str,
        selected: bool,
        diagnostics: &mut Vec<KiCadVariantDiagnostic>,
    ) -> Result<Vec<KiCadVariantFootprint>, SourceBundleError> {
        let mut output = Vec::new();
        let forms = board
            .top_level_forms()
            .filter(|span| span.head.as_deref() == Some("footprint"))
            .map(|span| (span.range.start, span))
            .collect::<BTreeMap<_, _>>();
        for (index, footprint) in board.footprints().enumerate() {
            let footprint = footprint.map_err(|fault| reader::error("PCB", fault.to_string()))?;
            // The raw footprint span is matched by its exact Source-owned range, never refdes/order inference.
            let span = forms
                .get(&footprint.source_range.start)
                .copied()
                .filter(|span| span.range == footprint.source_range)
                .ok_or_else(|| {
                    reader::error("PCB", "variant footprint has no acquired source span")
                })?;
            let children = reader::children(board.source(), Some(span), "PCB")?;
            let mut authored = Vec::new();
            for form in children
                .iter()
                .filter(|form| form.head.as_deref() == Some("variant"))
            {
                let variant = reader::parse_variant(board.source(), form, "PCB", true)?;
                if variant.name == name {
                    authored.push(variant);
                }
            }
            let key = format!(
                "PCB@footprint:{index}@{}",
                footprint.uuid.as_deref().unwrap_or("")
            );
            let (variant, qualified) = choose(
                authored,
                selected,
                &key,
                footprint.reference.as_deref(),
                diagnostics,
            );
            let has = |attribute| footprint.attributes.iter().any(|value| value == attribute);
            let flags = variant.as_ref().map(|variant| &variant.flags);
            output.push(KiCadVariantFootprint {
                footprint_index: index,
                footprint_uuid: footprint.uuid,
                source_key: key,
                dnp: flags.and_then(|flags| flags.dnp).unwrap_or(has("dnp")),
                exclude_from_sim: flags
                    .and_then(|flags| flags.exclude_from_sim)
                    .unwrap_or(has("exclude_from_sim")),
                in_bom: !flags
                    .and_then(|flags| flags.exclude_from_bom)
                    .unwrap_or(has("exclude_from_bom")),
                in_pos_files: !flags
                    .and_then(|flags| flags.exclude_from_pos_files)
                    .unwrap_or(has("exclude_from_pos_files")),
                authored: variant,
                qualified,
            });
        }
        Ok(output)
    }
}

pub(super) fn issue(
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
    blocking: bool,
    code: &'static str,
    key: &str,
    reference: Option<&str>,
    message: &str,
) {
    diagnostics.push(KiCadVariantDiagnostic {
        blocking,
        code,
        source_key: key.into(),
        reference: reference.map(str::to_owned),
        message: message.into(),
    });
}

pub(super) fn choose(
    variants: Vec<KiCadAuthoredVariant>,
    selected: bool,
    key: &str,
    reference: Option<&str>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> (Option<KiCadAuthoredVariant>, bool) {
    let mut qualified = selected;
    if variants.len() > 1 {
        issue(
            diagnostics,
            true,
            "variant.duplicate_override",
            key,
            reference,
            "Selected scope has duplicate variant clauses",
        );
        qualified = false;
    }
    let variant = variants.into_iter().next();
    if variant
        .as_ref()
        .is_some_and(|variant| !variant.unsupported_tokens.is_empty())
    {
        issue(
            diagnostics,
            true,
            "variant.unsupported_semantics",
            key,
            reference,
            "Selected variant contains unqualified semantic tokens",
        );
        qualified = false;
    }
    (variant.filter(|_| selected), qualified)
}

pub(super) fn normalized_bom(
    literal: Option<bool>,
    version: Option<&str>,
    key: &str,
    reference: Option<&str>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> (Option<bool>, bool) {
    let Some(literal) = literal else {
        return (None, true);
    };
    match version.and_then(|value| value.parse::<u64>().ok()) {
        Some(version) => (
            Some(if version < 20_260_306 {
                !literal
            } else {
                literal
            }),
            true,
        ),
        None => {
            issue(
                diagnostics,
                true,
                "variant.bom_version_unknown",
                key,
                reference,
                "Variant in_bom interpretation requires the schematic's native file version",
            );
            (None, false)
        }
    }
}
