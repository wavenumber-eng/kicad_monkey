//! Hierarchy realization: sheet occurrences, missing children and cycles.

use super::*;

#[derive(Clone, Debug)]
enum HierarchyWork {
    Enter(Box<HierarchyEnter>),
    Exit(String),
}

#[derive(Clone, Debug)]
struct HierarchyEnter {
    source_path: String,
    parent_index: Option<usize>,
    parent_sheet_index: Option<usize>,
    sheet: Option<SchematicSheet>,
    parent_address: String,
    parent_legacy_address: String,
    parent_human_address: String,
    effective_in_bom: bool,
    effective_on_board: bool,
    effective_dnp: bool,
    effective_exclude_from_sim: bool,
}

/// Walk the hierarchy from the root. A sheet whose file is missing or
/// unreadable, and a sheet that repeats an ancestor, become empty pages with an
/// error diagnostic on the sheet symbol, as KiCad loads them
/// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:217-296).
pub(super) fn realize_occurrences(
    bundle: &SourceBundle,
    assembly: &mut Assembly,
) -> Result<Vec<SchematicOccurrence>, SourceBundleError> {
    let mut occurrences = Vec::new();
    let mut active_sources = HashSet::new();
    let root_path = bundle.root_schematic_path().to_owned();
    if let Some(reason) = assembly
        .repairs
        .unreadable
        .get(&root_path)
        .map(|error| error.message.clone())
    {
        assembly.repairs.diagnostics.push(KiCadDiagnostic::new(
            KiCadDiagnosticCode::SheetFileUnreadable,
            &root_path,
            "schematic",
            None,
            format!("root schematic {root_path:?} could not be read ({reason}); its page is empty"),
        ));
    }
    let mut work = vec![HierarchyWork::Enter(Box::new(HierarchyEnter {
        source_path: root_path,
        parent_index: None,
        parent_sheet_index: None,
        sheet: None,
        parent_address: String::new(),
        parent_legacy_address: String::new(),
        parent_human_address: String::new(),
        effective_in_bom: true,
        effective_on_board: true,
        effective_dnp: false,
        effective_exclude_from_sim: false,
    }))];
    while let Some(item) = work.pop() {
        match item {
            HierarchyWork::Exit(source_path) => {
                active_sources.remove(&source_path);
            }
            HierarchyWork::Enter(enter) => {
                active_sources.insert(enter.source_path.clone());
                let definition_index = *assembly
                    .definition_by_path
                    .get(&enter.source_path)
                    .ok_or_else(|| {
                        SourceBundleError::new(
                            SourceBundleErrorKind::MissingSource,
                            Some(&enter.source_path),
                            "resolved schematic was not indexed",
                        )
                    })?;
                let index = occurrences.len() + 1;
                let occurrence =
                    materialize_occurrence(&enter, &assembly.definitions[definition_index], index)?;
                let sheets = assembly.definitions[definition_index].sheets.clone();
                let parent = ParentOccurrence {
                    source_path: &enter.source_path,
                    address: &occurrence.occurrence_address,
                };
                let mut children = Vec::new();
                for (child_index, child) in sheets.iter().enumerate() {
                    // KiCad removes a recursive sheet from its file's shared
                    // screen when the file first loads, so every later use of
                    // that file lacks it too (sch_io_kicad_sexpr.cpp:217-237).
                    if assembly
                        .repairs
                        .removed_sheets
                        .get(&enter.source_path)
                        .is_some_and(|removed| removed.contains(&child_index))
                    {
                        continue;
                    }
                    let Some(child_path) =
                        resolve_child(bundle, assembly, &active_sources, &parent, child)
                    else {
                        assembly
                            .repairs
                            .removed_sheets
                            .entry(enter.source_path.clone())
                            .or_default()
                            .insert(child_index);
                        continue;
                    };
                    children.push(HierarchyWork::Enter(Box::new(HierarchyEnter {
                        source_path: child_path,
                        parent_index: Some(index),
                        parent_sheet_index: Some(child_index),
                        sheet: Some(child.clone()),
                        parent_address: occurrence.occurrence_address.clone(),
                        parent_legacy_address: occurrence.legacy_address.clone(),
                        parent_human_address: occurrence.human_address.clone(),
                        effective_in_bom: enter.effective_in_bom && child.in_bom,
                        effective_on_board: enter.effective_on_board && child.on_board,
                        effective_dnp: enter.effective_dnp || child.dnp,
                        effective_exclude_from_sim: enter.effective_exclude_from_sim
                            || child.exclude_from_sim,
                    })));
                }
                occurrences.push(occurrence);
                work.push(HierarchyWork::Exit(enter.source_path.clone()));
                work.extend(children.into_iter().rev());
            }
        }
    }
    Ok(occurrences)
}

struct ParentOccurrence<'a> {
    source_path: &'a str,
    address: &'a str,
}

/// Bundle path of a child sheet's page. A missing or unreadable file gives an
/// empty page reported on the sheet. A sheet that repeats an ancestor gets no
/// page and is removed from its parent, as KiCad does (`None`).
fn resolve_child(
    bundle: &SourceBundle,
    assembly: &mut Assembly,
    active_sources: &HashSet<String>,
    parent: &ParentOccurrence<'_>,
    child: &SchematicSheet,
) -> Option<String> {
    let report = |assembly: &mut Assembly, code, message: String| {
        assembly.repairs.diagnostics.push(
            KiCadDiagnostic::new(
                code,
                parent.source_path,
                "sheet",
                Some(child.uuid.clone()),
                message,
            )
            .on_occurrence(parent.address),
        );
    };
    match bundle.resolve_schematic(parent.source_path, &child.sheet_file) {
        Ok(source) => {
            let path = source.path().to_owned();
            if active_sources.contains(&path) {
                report(
                    assembly,
                    KiCadDiagnosticCode::SheetRecursion,
                    format!(
                        "sheet file {:?} already appears as a direct ancestor; KiCad leaves the sheet out",
                        child.sheet_file
                    ),
                );
                return None;
            }
            if let Some(reason) = assembly
                .repairs
                .unreadable
                .get(&path)
                .map(|error| error.message.clone())
            {
                report(
                    assembly,
                    KiCadDiagnosticCode::SheetFileUnreadable,
                    format!(
                        "sheet file {:?} could not be read ({reason}); its page is empty",
                        child.sheet_file
                    ),
                );
            }
            Some(path)
        }
        Err(_) => {
            report(
                assembly,
                KiCadDiagnosticCode::SheetFileMissing,
                format!(
                    "sheet file {:?} is missing; its page is empty",
                    child.sheet_file
                ),
            );
            let key =
                crate::source_bundle::resolve_relative_path(parent.source_path, &child.sheet_file)
                    .unwrap_or_else(|_| format!("{}#missing", child.sheet_file));
            Some(placeholder_page(assembly, key))
        }
    }
}

/// Register (once) an empty page for `path` and return the path.
fn placeholder_page(assembly: &mut Assembly, path: String) -> String {
    if !assembly.definition_by_path.contains_key(&path) {
        let definition = assembly.repairs.placeholder(&path);
        assembly
            .definition_by_path
            .insert(path.clone(), assembly.definitions.len());
        assembly.definitions.push(definition);
    }
    path
}

fn materialize_occurrence(
    enter: &HierarchyEnter,
    definition: &SchematicDefinition,
    index: usize,
) -> Result<SchematicOccurrence, SourceBundleError> {
    let (occurrence_address, legacy_address, human_address) = occurrence_paths(enter, definition)?;
    let (sheet_uuid, sheet_name, sheet_file) = enter.sheet.as_ref().map_or_else(
        || (None, "root".to_owned(), String::new()),
        |value| {
            (
                (!value.uuid.is_empty()).then(|| value.uuid.clone()),
                if value.sheet_name.is_empty() {
                    value.sheet_file.clone()
                } else {
                    value.sheet_name.clone()
                },
                value.sheet_file.clone(),
            )
        },
    );
    Ok(SchematicOccurrence {
        index,
        source_path: enter.source_path.clone(),
        parent_index: enter.parent_index,
        parent_sheet_index: enter.parent_sheet_index,
        sheet_uuid,
        sheet_name,
        sheet_file,
        occurrence_address,
        legacy_address,
        human_address,
        effective_in_bom: enter.effective_in_bom,
        effective_on_board: enter.effective_on_board,
        effective_dnp: enter.effective_dnp,
        effective_exclude_from_sim: enter.effective_exclude_from_sim,
    })
}

fn occurrence_paths(
    enter: &HierarchyEnter,
    definition: &SchematicDefinition,
) -> Result<(String, String, String), SourceBundleError> {
    let uuid_segment = enter
        .sheet
        .as_ref()
        .map(|sheet| nonempty_or(&sheet.uuid, &sheet.sheet_file))
        .or(definition.uuid.as_deref())
        .unwrap_or("root");
    let occurrence = join_occurrence_path(&enter.parent_address, uuid_segment, false);
    let legacy = enter.sheet.as_ref().map_or_else(
        || "/".to_owned(),
        |_| join_occurrence_path(&enter.parent_legacy_address, uuid_segment, true),
    );
    let human = enter.sheet.as_ref().map_or_else(
        || "/".to_owned(),
        |sheet| {
            join_occurrence_path(
                &enter.parent_human_address,
                nonempty_or(&sheet.sheet_name, &sheet.sheet_file),
                true,
            )
        },
    );
    Ok((occurrence, legacy, human))
}
