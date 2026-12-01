use super::build::ComponentCandidate;
use super::merge::merge_component_group;
use super::resource::{StringBudget, check_count, schematic_error};
use crate::{
    KiCadCompilationIssue, KiCadCompilationIssueArea, KiCadCompiledComponent, KiCadDiagnostic,
    KiCadDiagnosticCode, KiCadPhysicalPin, SchematicBundleIndex, SourceBundleError,
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn finish(
    index: &SchematicBundleIndex,
    compiled: &crate::schematic_design::SchematicCompiledDesign,
    groups: Vec<Vec<ComponentCandidate>>,
    budget: &mut StringBudget,
    (issues, diagnostics): (&mut Vec<KiCadCompilationIssue>, &mut Vec<KiCadDiagnostic>),
) -> Result<Vec<KiCadCompiledComponent>, SourceBundleError> {
    let mut result = Vec::new();
    let mut terminals_by_occurrence = HashMap::new();
    for occurrence in &compiled.occurrences {
        terminals_by_occurrence.insert(
            occurrence.occurrence_index,
            occurrence
                .subgraphs
                .iter()
                .flat_map(|row| &row.pin_drivers)
                .collect::<Vec<_>>(),
        );
    }
    for group in groups {
        inspect_group(index, &group, diagnostics)?;
        let sources = group.iter().map(|row| row.source).collect::<Vec<_>>();
        let pins = collect_pins(&sources, &terminals_by_occurrence, budget)?;
        let different_policies = group.iter().any(|row| {
            (
                row.component.dnp,
                row.component.in_bom,
                row.component.on_board,
            ) != (
                group[0].component.dnp,
                group[0].component.in_bom,
                group[0].component.on_board,
            )
        });
        let different_fields = group.iter().any(|row| {
            let first = &group[0].component;
            let next = &row.component;
            (
                &next.value,
                &next.footprint,
                &next.datasheet,
                &next.description,
                &next.fields,
            ) != (
                &first.value,
                &first.footprint,
                &first.datasheet,
                &first.description,
                &first.fields,
            )
        });
        let facts = merge_component_group(group, budget)?;
        if different_policies || different_fields {
            for source in &sources {
                let reason = format!(
                    "Physical component {} source symbol {} participates in differing unit fields/policies; lowest-UUID primary supplies base DNP/BOM/on-board, first nonempty field in effective unit/source order supplies standard fields, and first field in that order supplies authored parameters. Other source values remain available in the retained source index",
                    facts.reference, source.symbol_index,
                );
                budget.reserve(reason.len())?;
                issues.push(KiCadCompilationIssue {
                    area: KiCadCompilationIssueArea::Components,
                    occurrence_index: Some(source.occurrence_index),
                    reason,
                });
            }
        }
        result.push(KiCadCompiledComponent {
            facts,
            sources,
            pins,
        });
    }
    Ok(result)
}

/// Report what KiCad's netlist does with a multi-unit group; never refuse it.
/// Each unit keeps its own cached library symbol for drawing and pins.
fn inspect_group(
    index: &SchematicBundleIndex,
    group: &[ComponentCandidate],
    diagnostics: &mut Vec<KiCadDiagnostic>,
) -> Result<(), SourceBundleError> {
    let mut expected = None;
    let mut differ = false;
    let mut units = HashSet::new();
    for candidate in group {
        let occurrence = index
            .occurrence(candidate.source.occurrence_index)
            .ok_or_else(|| schematic_error("component source occurrence is missing"))?;
        let definition = index
            .definition(&occurrence.source_path)
            .ok_or_else(|| schematic_error("component source definition is missing"))?;
        let placed = definition
            .symbols
            .get(candidate.source.symbol_index)
            .ok_or_else(|| schematic_error("component source symbol is missing"))?;
        let library = definition.library_symbol_for_placement(placed);
        let pin_library = definition.library_pin_symbol_for_placement(placed);
        if let (Some(library), Some(pin_library)) = (library, pin_library) {
            if let Some((previous, previous_pins)) = expected {
                differ |= !compatible_definition(previous, library)
                    || !compatible_definition(previous_pins, pin_library);
            } else {
                expected = Some((library, pin_library));
            }
        }
        if !units.insert(candidate.unit) {
            diagnostics.push(
                KiCadDiagnostic::new(
                    KiCadDiagnosticCode::ComponentUnitRepeated,
                    &occurrence.source_path,
                    "symbol",
                    Some(placed.uuid.clone()),
                    format!(
                        "{} unit {} is also claimed by another symbol",
                        candidate.component.reference, candidate.unit
                    ),
                )
                .on_occurrence(&occurrence.occurrence_address),
            );
        }
    }
    if differ {
        let first = &group[0];
        let occurrence = index
            .occurrence(first.source.occurrence_index)
            .ok_or_else(|| schematic_error("component source occurrence is missing"))?;
        let uuid = index
            .definition(&occurrence.source_path)
            .and_then(|definition| definition.symbols.get(first.source.symbol_index))
            .map(|placed| placed.uuid.clone());
        diagnostics.push(
            KiCadDiagnostic::new(
                KiCadDiagnosticCode::ComponentUnitDefinitionsDiffer,
                &occurrence.source_path,
                "symbol",
                uuid,
                format!(
                    "units of {} use different cached library symbols",
                    first.component.reference
                ),
            )
            .on_occurrence(&occurrence.occurrence_address),
        );
    }
    Ok(())
}

// Sheet-local cache names and library pin-text visibility do not change the
// resolved electrical definition. Keep every unit/style and full pin record,
// including hidden-pin semantics; never equate libraries by pin number alone.
fn compatible_definition(
    left: &crate::SchematicLibrarySymbol,
    right: &crate::SchematicLibrarySymbol,
) -> bool {
    left.power == right.power
        && left.power_kind == right.power_kind
        && left.duplicate_pin_numbers_are_jumpers == right.duplicate_pin_numbers_are_jumpers
        && left.jumper_pin_groups == right.jumper_pin_groups
        && left.subsymbols.len() == right.subsymbols.len()
        && left
            .subsymbols
            .iter()
            .zip(&right.subsymbols)
            .all(|(a, b)| a.unit == b.unit && a.style == b.style && a.pins == b.pins)
}

fn collect_pins(
    sources: &[crate::KiCadSymbolOccurrence],
    terminals: &HashMap<usize, Vec<&crate::SchematicPinDriver>>,
    budget: &mut StringBudget,
) -> Result<Vec<KiCadPhysicalPin>, SourceBundleError> {
    let mut pins = BTreeMap::<String, Option<String>>::new();
    for source in sources {
        for pin in terminals
            .get(&source.occurrence_index)
            .into_iter()
            .flatten()
            .filter(|row| row.symbol_index == source.symbol_index)
        {
            if let Some(name) = pins.get_mut(&pin.pin_number) {
                if name.as_deref() != Some(pin.pin_name.as_str()) {
                    *name = None;
                }
            } else {
                check_count(
                    pins.len().saturating_add(1),
                    usize::MAX,
                    "physical component pin count",
                )?;
                budget.reserve_many([pin.pin_number.len(), pin.pin_name.len()])?;
                pins.insert(pin.pin_number.clone(), Some(pin.pin_name.clone()));
            }
        }
    }
    Ok(pins
        .into_iter()
        .map(|(number, name)| KiCadPhysicalPin { number, name })
        .collect())
}
