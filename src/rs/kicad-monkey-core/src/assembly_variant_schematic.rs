//! Selected per-occurrence flags and authored evidence; literal public readers stay unchanged.

use super::*;
use crate::SchematicOccurrence;
use crate::assembly_variant_reader::{KiCadVariantInstance, child_value, children, instances};

#[derive(Default)]
struct OwnerRecords {
    instances: Vec<KiCadVariantInstance>,
}
#[derive(Default)]
struct DefinitionRecords {
    symbols: BTreeMap<String, Vec<OwnerRecords>>,
    sheets: BTreeMap<String, Vec<OwnerRecords>>,
}

#[derive(Clone, Copy)]
struct Inherited {
    in_bom: bool,
    on_board: bool,
    dnp: bool,
    exclude_from_sim: bool,
    qualified: bool,
}
impl Default for Inherited {
    fn default() -> Self {
        Self {
            in_bom: true,
            on_board: true,
            dnp: false,
            exclude_from_sim: false,
            qualified: true,
        }
    }
}

fn records(source: &str, path: &str) -> Result<DefinitionRecords, SourceBundleError> {
    let mut output = DefinitionRecords::default();
    for form in children(source, None, path)? {
        let target = match form.head.as_deref() {
            Some("symbol") => &mut output.symbols,
            Some("sheet") => &mut output.sheets,
            _ => continue,
        };
        let forms = children(source, Some(&form), path)?;
        let uuid = child_value(source, &forms, "uuid", path)?.unwrap_or_default();
        let mut row = OwnerRecords::default();
        for instance in forms
            .iter()
            .filter(|span| span.head.as_deref() == Some("instances"))
        {
            row.instances.extend(instances(source, instance, path)?);
        }
        target.entry(uuid).or_default().push(row);
    }
    Ok(output)
}

fn select_instance<'a>(
    records: Option<&'a Vec<OwnerRecords>>,
    project: &str,
    occurrence: &SchematicOccurrence,
    key: &str,
    reference: Option<&str>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> (Option<&'a KiCadVariantInstance>, bool) {
    let Some([owner]) = records.map(Vec::as_slice) else {
        issue(
            diagnostics,
            true,
            "variant.owner_scope_ambiguous",
            key,
            reference,
            "One exact Source UUID owner is required for variant evidence",
        );
        return (None, false);
    };
    if owner.instances.is_empty() {
        return (None, true);
    }
    let matches_path = |row: &&KiCadVariantInstance| {
        [
            occurrence.occurrence_address.as_str(),
            occurrence.legacy_address.as_str(),
        ]
        .into_iter()
        .any(|path| row.path.trim_end_matches('/') == path.trim_end_matches('/'))
    };
    let mut matches = owner
        .instances
        .iter()
        .filter(matches_path)
        .filter(|row| row.project == project)
        .collect::<Vec<_>>();
    if matches.is_empty() {
        matches = owner.instances.iter().filter(matches_path).collect();
    }
    match matches.as_slice() {
        [instance] => (Some(*instance), true),
        _ => {
            issue(
                diagnostics,
                true,
                "variant.instance_scope_unresolved",
                key,
                reference,
                "Exact occurrence path requires one current/renamed-project instance; first-instance fallback is not variant authority",
            );
            (None, false)
        }
    }
}

fn authored(
    instance: Option<&KiCadVariantInstance>,
    name: &str,
    selected: bool,
    key: &str,
    reference: Option<&str>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> (Option<KiCadAuthoredVariant>, bool) {
    choose(
        instance
            .into_iter()
            .flat_map(|instance| &instance.variants)
            .filter(|variant| variant.name == name)
            .cloned()
            .collect(),
        selected,
        key,
        reference,
        diagnostics,
    )
}

pub(super) fn resolve(
    index: &SchematicBundleIndex,
    bundle: &SourceBundle,
    name: &str,
    selected: bool,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> Result<(Vec<KiCadVariantSymbol>, Vec<KiCadVariantSheet>), SourceBundleError> {
    let mut cache = BTreeMap::new();
    let mut inherited = BTreeMap::<usize, Inherited>::new();
    let mut symbols = Vec::new();
    let mut sheets = Vec::new();
    for occurrence in index.occurrences() {
        if !cache.contains_key(&occurrence.source_path) {
            let source = index
                .source_text(bundle, &occurrence.source_path)?
                .ok_or_else(|| {
                    reader::error(
                        &occurrence.source_path,
                        "variant definition source is missing",
                    )
                })?;
            cache.insert(
                occurrence.source_path.clone(),
                records(source, &occurrence.source_path)?,
            );
        }
        let ancestry = sheet_scope(
            index,
            occurrence,
            (name, selected),
            &cache,
            &inherited,
            &mut sheets,
            diagnostics,
        )?;
        inherited.insert(occurrence.index, ancestry);
        let definition = index.definition(&occurrence.source_path).ok_or_else(|| {
            reader::error(&occurrence.source_path, "variant definition is missing")
        })?;
        for mut effective in index.effective_symbols(occurrence.index, None)? {
            let placed = &definition.symbols[effective.symbol_index];
            let key = format!(
                "{}@{}@{}",
                occurrence.source_path, occurrence.occurrence_address, effective.uuid
            );
            let (instance, instance_ok) = select_instance(
                cache[&occurrence.source_path].symbols.get(&effective.uuid),
                &index.project_name,
                occurrence,
                &key,
                Some(&effective.reference),
                diagnostics,
            );
            let (variant, variant_ok) = authored(
                instance,
                name,
                selected,
                &key,
                Some(&effective.reference),
                diagnostics,
            );
            let flags = variant.as_ref().map(|variant| &variant.flags);
            let (in_bom, version_ok) = normalized_bom(
                flags.and_then(|flags| flags.in_bom),
                definition.version.as_deref(),
                &key,
                Some(&effective.reference),
                diagnostics,
            );
            effective.in_bom = ancestry.in_bom && in_bom.unwrap_or(placed.in_bom);
            effective.on_board = ancestry.on_board
                && flags
                    .and_then(|flags| flags.on_board)
                    .unwrap_or(placed.on_board);
            effective.dnp = ancestry.dnp || flags.and_then(|flags| flags.dnp).unwrap_or(placed.dnp);
            effective.exclude_from_sim = ancestry.exclude_from_sim
                || flags
                    .and_then(|flags| flags.exclude_from_sim)
                    .unwrap_or(placed.exclude_from_sim);
            effective.in_pos_files = flags
                .and_then(|flags| flags.in_pos_files)
                .unwrap_or(placed.in_pos_files);
            if let Some(variant) = &variant {
                if let Some(lib_id) = &variant.symbol_override {
                    effective.lib_id = lib_id.clone();
                }
                for field in &variant.fields {
                    effective
                        .fields
                        .insert(field.name.clone(), field.value.clone());
                }
                effective.value = effective.fields.get("Value").cloned().unwrap_or_default();
            }
            symbols.push(KiCadVariantSymbol {
                occurrence_index: occurrence.index,
                symbol_index: effective.symbol_index,
                source_key: key,
                effective,
                instance: instance.cloned(),
                authored: variant,
                qualified: ancestry.qualified && instance_ok && variant_ok && version_ok,
            });
        }
    }
    Ok((symbols, sheets))
}

fn sheet_scope(
    index: &SchematicBundleIndex,
    occurrence: &SchematicOccurrence,
    selection: (&str, bool),
    records: &BTreeMap<String, DefinitionRecords>,
    inherited: &BTreeMap<usize, Inherited>,
    output: &mut Vec<KiCadVariantSheet>,
    diagnostics: &mut Vec<KiCadVariantDiagnostic>,
) -> Result<Inherited, SourceBundleError> {
    let (name, selected) = selection;
    let (Some(parent_index), Some(sheet_index)) =
        (occurrence.parent_index, occurrence.parent_sheet_index)
    else {
        return Ok(Inherited {
            qualified: selected,
            ..Default::default()
        });
    };
    let parent = index.occurrence(parent_index).ok_or_else(|| {
        reader::error(
            &occurrence.source_path,
            "variant parent occurrence is missing",
        )
    })?;
    let definition = index.definition(&parent.source_path).ok_or_else(|| {
        reader::error(&parent.source_path, "variant parent definition is missing")
    })?;
    let sheet = &definition.sheets[sheet_index];
    let key = format!(
        "{}@{}@sheet:{}",
        parent.source_path, parent.occurrence_address, sheet.uuid
    );
    // Native sheet clauses carry the parent path, excluding this sheet UUID.
    let (instance, instance_ok) = select_instance(
        records[&parent.source_path].sheets.get(&sheet.uuid),
        &index.project_name,
        parent,
        &key,
        None,
        diagnostics,
    );
    let (variant, variant_ok) = authored(instance, name, selected, &key, None, diagnostics);
    let flags = variant.as_ref().map(|variant| &variant.flags);
    let (in_bom, version_ok) = normalized_bom(
        flags.and_then(|flags| flags.in_bom),
        definition.version.as_deref(),
        &key,
        None,
        diagnostics,
    );
    if flags.is_some_and(|flags| flags.in_pos_files.is_some()) {
        issue(
            diagnostics,
            false,
            "variant.sheet_pnp_not_inherited",
            &key,
            None,
            "Native sheet position-file slots are retained as evidence but do not supply an inherited symbol/PnP exclusion",
        );
    }
    let base = inherited.get(&parent_index).copied().ok_or_else(|| {
        reader::error(&key, "variant ancestry was not resolved in hierarchy order")
    })?;
    let qualified = base.qualified && instance_ok && variant_ok && version_ok;
    let result = Inherited {
        in_bom: base.in_bom && in_bom.unwrap_or(sheet.in_bom),
        on_board: base.on_board
            && flags
                .and_then(|flags| flags.on_board)
                .unwrap_or(sheet.on_board),
        dnp: base.dnp || flags.and_then(|flags| flags.dnp).unwrap_or(sheet.dnp),
        exclude_from_sim: base.exclude_from_sim
            || flags
                .and_then(|flags| flags.exclude_from_sim)
                .unwrap_or(sheet.exclude_from_sim),
        qualified,
    };
    output.push(KiCadVariantSheet {
        occurrence_index: occurrence.index,
        source_key: key,
        instance: instance.cloned(),
        authored: variant,
        qualified,
    });
    Ok(result)
}
