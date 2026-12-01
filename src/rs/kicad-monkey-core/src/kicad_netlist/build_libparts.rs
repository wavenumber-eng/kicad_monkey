//! The netlist `libparts` section: one entry per library part, with its pins.

use super::*;

pub(super) fn build_libparts(
    index: &SchematicBundleIndex,
    budget: &mut StringBudget,
) -> Result<Vec<KiCadLibPart>, SourceBundleError> {
    let mut seen = HashSet::new();
    let mut seen_definitions = HashSet::new();
    let mut result = Vec::new();
    let mut pin_count = 0usize;
    // Match the compiled-design walk: only reachable schematic occurrences
    // contribute library parts, and their first-seen order follows the
    // hierarchy rather than the caller's SourceBundle insertion order.
    for occurrence in index.occurrences() {
        if !seen_definitions.insert(occurrence.source_path.as_str()) {
            continue;
        }
        let definition = index
            .definition(&occurrence.source_path)
            .ok_or_else(|| schematic_error("KiCad netlist occurrence definition is missing"))?;
        for symbol in &definition.library_symbols {
            if symbol.name.is_empty() {
                continue;
            }
            let (library, part) = split_lib_id(&symbol.name);
            if !seen.insert((library, part)) {
                continue;
            }
            ensure_capacity(result.len(), usize::MAX, "KiCad netlist libpart count")?;
            let pins = collect_libpart_pins(symbol, budget, &mut pin_count)?;
            result.push(materialize_libpart(symbol, library, part, pins, budget)?);
        }
    }
    Ok(result)
}

fn collect_libpart_pins(
    symbol: &SchematicLibrarySymbol,
    budget: &mut StringBudget,
    total: &mut usize,
) -> Result<Vec<KiCadLibPartPin>, SourceBundleError> {
    let mut pins = Vec::new();
    let mut seen = HashSet::new();
    for pin in symbol
        .subsymbols
        .iter()
        .flat_map(|subsymbol| &subsymbol.pins)
    {
        if pin.number.is_empty() || !seen.insert(pin.number.as_str()) {
            continue;
        }
        *total = total
            .checked_add(1)
            .ok_or_else(|| limit_error("KiCad netlist libpart pin count overflows"))?;
        check_count(*total, usize::MAX, "KiCad netlist libpart pin count")?;
        budget.reserve_many([pin.number.len(), pin.name.len(), pin.electrical_type.len()])?;
        pins.push(KiCadLibPartPin {
            number: pin.number.clone(),
            name: pin.name.clone(),
            pin_type: pin.electrical_type.clone(),
        });
    }
    pins.sort_by(|left, right| natural_pin_cmp(&left.number, &right.number));
    Ok(pins)
}

fn materialize_libpart(
    symbol: &SchematicLibrarySymbol,
    library: &str,
    part: &str,
    pins: Vec<KiCadLibPartPin>,
    budget: &mut StringBudget,
) -> Result<KiCadLibPart, SourceBundleError> {
    let description = library_property(symbol, "Description")
        .unwrap_or_default()
        .to_owned();
    let docs = library_property(symbol, "Datasheet")
        .unwrap_or_default()
        .to_owned();
    let fields = symbol
        .properties
        .iter()
        .filter(|property| is_standard_field(&property.key) && !property.value.is_empty())
        .map(|property| (property.key.clone(), property.value.clone()))
        .collect::<BTreeMap<_, _>>();
    budget.reserve_many([library.len(), part.len(), description.len(), docs.len()])?;
    for (name, value) in &fields {
        budget.reserve_many([name.len(), value.len()])?;
    }
    Ok(KiCadLibPart {
        lib: library.to_owned(),
        part: part.to_owned(),
        description,
        docs,
        footprints_filter: Vec::new(),
        fields,
        pins,
    })
}
