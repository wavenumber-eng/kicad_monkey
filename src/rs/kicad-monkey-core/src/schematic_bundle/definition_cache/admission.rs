use super::*;

pub(super) fn rebuild(
    definition: &mut SchematicDefinition,
    source_bytes: usize,
) -> Result<(), SourceBundleError> {
    validate_counts(definition)?;
    validate_sheets(definition)?;
    validate_symbols(definition)?;
    validate_libraries(definition)?;
    validate_carriers(definition)?;
    if definition.title_block.as_ref().is_some_and(|title| {
        title.source_range.start > title.source_range.end || title.source_range.end > source_bytes
    }) {
        return Err(scope_error(
            &definition.source_path,
            "cached title block range is outside current Source",
        ));
    }
    let mut retained_bytes = 0;
    for symbol in &mut definition.symbols {
        symbol.rebuild_instance_indexes(&mut retained_bytes, &definition.source_path)?;
    }
    definition.library_symbol_by_key = index_library_symbols(
        &definition.library_symbols,
        &definition.source_path,
        usize::MAX,
    )?;
    definition.library_pin_owner_by_symbol = resolve_library_pin_owners(
        &definition.library_symbols,
        &definition.library_symbol_by_key,
    );
    definition.legacy_symbol_instance_by_path.clear();
    for (index, instance) in definition.legacy_symbol_instances.iter().enumerate() {
        let path = instance.path.trim_end_matches('/');
        if !path.is_empty() {
            definition
                .legacy_symbol_instance_by_path
                .entry(path.to_owned())
                .or_insert(index);
        }
    }
    definition.connectivity = crate::schematic_source::rebuild_connectivity(
        &definition.wires,
        &definition.buses,
        &definition.bus_entries,
        &definition.junctions,
        &definition.source_path,
    )?;
    Ok(())
}
fn bound(_path: &str, _count: usize, _maximum: usize) -> Result<(), SourceBundleError> {
    Ok(())
}
fn add(
    path: &str,
    total: &mut usize,
    count: usize,
    maximum: usize,
) -> Result<(), SourceBundleError> {
    *total = total
        .checked_add(count)
        .filter(|value| *value <= maximum)
        .ok_or_else(|| {
            schematic_limit(
                path,
                "cached parsed carrier aggregate exceeds its Source profile",
            )
        })?;
    Ok(())
}
fn validate_counts(definition: &SchematicDefinition) -> Result<(), SourceBundleError> {
    let path = &definition.source_path;
    for (count, limit) in [
        (definition.sheets.len(), usize::MAX),
        (definition.root_page_instances.len(), usize::MAX),
        (definition.symbols.len(), usize::MAX),
        (definition.library_symbols.len(), usize::MAX),
        (definition.legacy_symbol_instances.len(), usize::MAX),
        (definition.wires.len(), usize::MAX),
        (definition.buses.len(), usize::MAX),
        (definition.bus_entries.len(), usize::MAX),
        (definition.bus_aliases.len(), usize::MAX),
        (definition.junctions.len(), usize::MAX),
        (definition.no_connects.len(), usize::MAX),
        (definition.labels.len(), usize::MAX),
    ] {
        bound(path, count, limit)?;
    }
    Ok(())
}
fn validate_sheets(definition: &SchematicDefinition) -> Result<(), SourceBundleError> {
    let path = &definition.source_path;
    let mut pages = definition.root_page_instances.len();
    let mut page_bytes = 0;
    for page in &definition.root_page_instances {
        add(path, &mut page_bytes, page.path.len(), usize::MAX)?;
    }
    for sheet in &definition.sheets {
        if sheet.sheet_file.is_empty() {
            return Err(scope_error(path, "hierarchical sheet is missing Sheetfile"));
        }
        bound(path, sheet.properties.len(), usize::MAX)?;
        bound(path, sheet.pins.len(), usize::MAX)?;
        add(path, &mut pages, sheet.page_instances.len(), usize::MAX)?;
        for page in &sheet.page_instances {
            add(path, &mut page_bytes, page.path.len(), usize::MAX)?;
        }
    }
    Ok(())
}
fn validate_symbols(definition: &SchematicDefinition) -> Result<(), SourceBundleError> {
    let path = &definition.source_path;
    for symbol in &definition.symbols {
        if !symbol.angle_degrees.is_finite() {
            return Err(scope_error(path, "cached symbol angle is not finite"));
        }
        bound(path, symbol.properties.len(), usize::MAX)?;
        bound(path, symbol.pins.len(), usize::MAX)?;
        bound(path, symbol.instances.len(), usize::MAX)?;
        let projects = symbol
            .instances
            .iter()
            .map(|instance| instance.project.as_ref())
            .collect::<HashSet<_>>();
        bound(path, projects.len(), usize::MAX)?;
        for instance in &symbol.instances {
            bound(path, instance.variants.len(), usize::MAX)?;
            for variant in &instance.variants {
                bound(path, variant.fields.len(), usize::MAX)?;
            }
        }
    }
    Ok(())
}
fn validate_libraries(definition: &SchematicDefinition) -> Result<(), SourceBundleError> {
    let path = &definition.source_path;
    let (mut subsymbols, mut pins, mut groups, mut members, mut bytes) = (0, 0, 0, 0, 0);
    for symbol in &definition.library_symbols {
        bound(path, symbol.properties.len(), usize::MAX)?;
        add(path, &mut subsymbols, symbol.subsymbols.len(), usize::MAX)?;
        for unit in &symbol.subsymbols {
            add(path, &mut pins, unit.pins.len(), usize::MAX)?;
        }
        add(
            path,
            &mut groups,
            symbol.jumper_pin_groups.len(),
            usize::MAX,
        )?;
        for group in &symbol.jumper_pin_groups {
            add(path, &mut members, group.len(), usize::MAX)?;
            for member in group {
                add(path, &mut bytes, member.len(), usize::MAX)?;
            }
        }
    }
    Ok(())
}
fn validate_carriers(definition: &SchematicDefinition) -> Result<(), SourceBundleError> {
    let path = &definition.source_path;
    let mut objects = 0;
    for count in [
        definition.wires.len(),
        definition.buses.len(),
        definition.bus_entries.len(),
        definition.junctions.len(),
        definition.no_connects.len(),
        definition.labels.len(),
    ] {
        add(path, &mut objects, count, usize::MAX)?;
    }
    let mut points = 0;
    for line in definition.wires.iter().chain(&definition.buses) {
        bound(path, line.points.len(), usize::MAX)?;
        add(path, &mut points, line.points.len(), usize::MAX)?;
    }
    for count in [
        definition.bus_entries.len().saturating_mul(2),
        definition.junctions.len(),
        definition.no_connects.len(),
        definition.labels.len(),
    ] {
        add(path, &mut points, count, usize::MAX)?;
    }
    let mut aliases = 0;
    for alias in &definition.bus_aliases {
        add(path, &mut aliases, alias.members.len(), usize::MAX)?;
    }
    Ok(())
}
