use crate::{
    SchematicDefinition, SchematicEffectiveSymbol, SchematicLibraryPin, SchematicOccurrence,
    SchematicPlacedSymbol, SchematicPoint, SourceBundleError, SourceBundleErrorKind,
};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchematicSymbolTerminal {
    pub symbol_index: usize,
    pub symbol_uuid: String,
    pub reference: String,
    pub pin_number: String,
    /// This library pin's own saved placed-pin UUID; empty when none is saved.
    pub source_pin_uuid: String,
    pub pin_name: String,
    pub electrical_type: String,
    pub graphic_style: String,
    pub hidden: bool,
    pub has_drawing: bool,
    pub library_at: SchematicPoint,
    pub at: SchematicPoint,
}

pub(crate) fn resolve_symbol_terminals(
    definition: &SchematicDefinition,
    occurrence: &SchematicOccurrence,
    effective_symbols: &[SchematicEffectiveSymbol],
) -> Result<Vec<SchematicSymbolTerminal>, SourceBundleError> {
    let mut terminals = Vec::new();
    let mut retained_string_bytes = 0_usize;
    for effective in effective_symbols {
        let Some(placed) = definition.symbols.get(effective.symbol_index) else {
            continue;
        };
        let Some(library) = definition.library_pin_symbol_for_placement(placed) else {
            continue;
        };
        let pin_uuids = placed_pin_uuids(library, placed);
        for (subsymbol_index, subsymbol) in library.subsymbols.iter().enumerate() {
            if !active_subsymbol(
                subsymbol.unit,
                subsymbol.style,
                effective.unit,
                placed.convert,
            ) {
                continue;
            }
            for (pin_index, pin) in subsymbol.pins.iter().enumerate() {
                let source_pin_uuid = pin_uuids
                    .get(&(subsymbol_index, pin_index))
                    .copied()
                    .unwrap_or_default();
                let terminal_bytes = terminal_string_bytes(placed, effective, pin)
                    .and_then(|bytes| bytes.checked_add(source_pin_uuid.len()))
                    .ok_or_else(|| {
                        limit_error(occurrence, "symbol terminal retained bytes overflow")
                    })?;
                retained_string_bytes = retained_string_bytes
                    .checked_add(terminal_bytes)
                    .ok_or_else(|| {
                        limit_error(occurrence, "symbol terminal retained bytes overflow")
                    })?;
                terminals.push(SchematicSymbolTerminal {
                    symbol_index: effective.symbol_index,
                    symbol_uuid: placed.uuid.clone(),
                    reference: effective.reference.clone(),
                    pin_number: pin.number.clone(),
                    source_pin_uuid: source_pin_uuid.to_owned(),
                    pin_name: pin.name.clone(),
                    electrical_type: pin.electrical_type.clone(),
                    graphic_style: pin.graphic_style.clone(),
                    hidden: pin.hidden,
                    has_drawing: placed_pin_has_drawing(library, placed, pin),
                    library_at: pin.at,
                    at: transform_pin(placed, pin, occurrence)?,
                });
            }
        }
    }
    Ok(terminals)
}

fn terminal_string_bytes(
    placed: &SchematicPlacedSymbol,
    effective: &SchematicEffectiveSymbol,
    pin: &SchematicLibraryPin,
) -> Option<usize> {
    [
        placed.uuid.len(),
        effective.reference.len(),
        pin.number.len(),
        pin.name.len(),
        pin.electrical_type.len(),
        pin.graphic_style.len(),
    ]
    .into_iter()
    .try_fold(0_usize, usize::checked_add)
}

fn placed_pin_has_drawing(
    library: &crate::SchematicLibrarySymbol,
    placed: &SchematicPlacedSymbol,
    pin: &SchematicLibraryPin,
) -> bool {
    if pin.hidden {
        return false;
    }
    // A selected alternate can replace both the pin name and graphic style.
    // The compact connectivity model does not retain alternate definitions, so
    // preserve the selector conservatively whenever an alternate is selected.
    if placed
        .pins
        .iter()
        .any(|placed_pin| placed_pin.number == pin.number && placed_pin.alternate.is_some())
    {
        return true;
    }
    let draws_geometry = pin.graphic_style != "line" || !pin.length_is_zero;
    let draws_name = !library.pin_names_hide
        && !matches!(pin.name.as_str(), "" | "~")
        && pin.name_has_visible_size;
    let draws_number =
        !library.pin_numbers_hide && !pin.number.is_empty() && pin.number_has_visible_size;
    draws_geometry || draws_name || draws_number
}

fn active_subsymbol(unit: i64, style: i64, placed_unit: i64, convert: i64) -> bool {
    (unit == 0 || unit == placed_unit) && (convert == 0 || style == 0 || style == convert)
}

/// Each library pin's own saved placed-pin UUID, by (subsymbol, pin) position.
///
/// KiCad gives every library pin its own placed pin. `SCH_SYMBOL::updatePins`
/// (eeschema/sch_symbol.cpp:1201-1286) hands the saved `(pin "N" (uuid ..))`
/// entries of one number, in saved order, to the library pins of that number,
/// over every unit of the placed body style. Pins that share a number keep
/// separate UUIDs; a pin left without a saved entry gets none.
fn placed_pin_uuids<'a>(
    library: &crate::SchematicLibrarySymbol,
    placed: &'a SchematicPlacedSymbol,
) -> HashMap<(usize, usize), &'a str> {
    let mut saved = HashMap::<&str, VecDeque<&str>>::new();
    for pin in &placed.pins {
        saved
            .entry(pin.number.as_str())
            .or_default()
            .push_back(pin.uuid.as_str());
    }
    let mut found = HashMap::new();
    for (subsymbol_index, subsymbol) in library.subsymbols.iter().enumerate() {
        if placed.convert != 0 && subsymbol.style != 0 && subsymbol.style != placed.convert {
            continue;
        }
        for (pin_index, pin) in subsymbol.pins.iter().enumerate() {
            if let Some(uuid) = saved
                .get_mut(pin.number.as_str())
                .and_then(VecDeque::pop_front)
            {
                found.insert((subsymbol_index, pin_index), uuid);
            }
        }
    }
    found
}

fn transform_pin(
    symbol: &SchematicPlacedSymbol,
    pin: &SchematicLibraryPin,
    occurrence: &SchematicOccurrence,
) -> Result<SchematicPoint, SourceBundleError> {
    transform_pin_point(
        symbol.at,
        symbol.angle_degrees,
        symbol.mirror.as_deref(),
        pin.at,
        &occurrence.source_path,
    )
}

pub(crate) fn transform_pin_point(
    at: SchematicPoint,
    angle_degrees: f64,
    mirror: Option<&str>,
    pin: SchematicPoint,
    path: &str,
) -> Result<SchematicPoint, SourceBundleError> {
    let x = pin.x_iu;
    let y = pin
        .y_iu
        .checked_neg()
        .ok_or_else(|| error(path, "library pin Y transform overflows"))?;
    let angle = angle_degrees.rem_euclid(360.0);
    let (mut x, mut y) = if angle == 0.0 {
        (x, y)
    } else if angle == 90.0 {
        (y, checked_neg(x, path)?)
    } else if angle == 180.0 {
        (checked_neg(x, path)?, checked_neg(y, path)?)
    } else if angle == 270.0 {
        (checked_neg(y, path)?, x)
    } else {
        arbitrary_rotation(x, y, angle, path)?
    };
    match mirror {
        Some("x") => y = checked_neg(y, path)?,
        Some("y") => x = checked_neg(x, path)?,
        _ => {}
    }
    Ok(SchematicPoint {
        x_iu: at
            .x_iu
            .checked_add(x)
            .ok_or_else(|| error(path, "library pin X translation overflows"))?,
        y_iu: at
            .y_iu
            .checked_add(y)
            .ok_or_else(|| error(path, "library pin Y translation overflows"))?,
    })
}

fn arbitrary_rotation(
    x: i64,
    y: i64,
    angle: f64,
    path: &str,
) -> Result<(i64, i64), SourceBundleError> {
    let radians = angle.to_radians();
    let cosine = radians.cos();
    let sine = radians.sin();
    let rotated_x = (x as f64).mul_add(cosine, y as f64 * sine);
    let rotated_y = (-(x as f64)).mul_add(sine, y as f64 * cosine);
    Ok((
        rounded_i64_at_path(rotated_x, path)?,
        rounded_i64_at_path(rotated_y, path)?,
    ))
}

#[cfg(test)]
fn rounded_i64(value: f64, occurrence: &SchematicOccurrence) -> Result<i64, SourceBundleError> {
    rounded_i64_at_path(value, &occurrence.source_path)
}

fn rounded_i64_at_path(value: f64, path: &str) -> Result<i64, SourceBundleError> {
    let rounded = value.round_ties_even();
    if !rounded.is_finite() || rounded < i64::MIN as f64 || rounded >= -(i64::MIN as f64) {
        return Err(error(path, "library pin rotation exceeds i64"));
    }
    Ok(rounded as i64)
}

fn checked_neg(value: i64, path: &str) -> Result<i64, SourceBundleError> {
    value
        .checked_neg()
        .ok_or_else(|| error(path, "library pin transform overflows"))
}

fn error(path: &str, message: &str) -> SourceBundleError {
    SourceBundleError::new(SourceBundleErrorKind::Schematic, Some(path), message)
}

fn limit_error(occurrence: &SchematicOccurrence, message: &str) -> SourceBundleError {
    SourceBundleError::new(
        SourceBundleErrorKind::ResourceLimit,
        Some(&occurrence.source_path),
        message,
    )
}

#[cfg(test)]
mod tests {
    use super::{active_subsymbol, rounded_i64};
    use crate::SchematicOccurrence;

    #[test]
    fn active_subsymbol_treats_body_style_zero_as_unfiltered() {
        assert!(active_subsymbol(1, 0, 1, 0));
        assert!(active_subsymbol(1, 1, 1, 0));
        assert!(active_subsymbol(1, 2, 1, 0));
        assert!(!active_subsymbol(2, 1, 1, 0));
        assert!(active_subsymbol(1, 0, 1, 1));
        assert!(active_subsymbol(1, 1, 1, 1));
        assert!(!active_subsymbol(1, 2, 1, 1));
    }

    #[test]
    fn half_grid_rounding_is_ties_to_even() {
        let occurrence = occurrence();
        assert_eq!(rounded_i64(2.5, &occurrence), Ok(2));
        assert_eq!(rounded_i64(3.5, &occurrence), Ok(4));
        assert_eq!(rounded_i64(-2.5, &occurrence), Ok(-2));
        assert_eq!(rounded_i64(-3.5, &occurrence), Ok(-4));
    }

    #[test]
    fn arbitrary_rotation_rejects_non_finite_and_out_of_range_values() {
        let occurrence = occurrence();
        assert!(rounded_i64(f64::INFINITY, &occurrence).is_err());
        assert!(rounded_i64(i64::MAX as f64, &occurrence).is_err());
    }

    fn occurrence() -> SchematicOccurrence {
        SchematicOccurrence {
            index: 1,
            source_path: "test.kicad_sch".to_owned(),
            parent_index: None,
            parent_sheet_index: None,
            sheet_uuid: None,
            sheet_name: String::new(),
            sheet_file: "test.kicad_sch".to_owned(),
            occurrence_address: "/".to_owned(),
            legacy_address: "/".to_owned(),
            human_address: "/".to_owned(),
            effective_in_bom: true,
            effective_on_board: true,
            effective_dnp: false,
            effective_exclude_from_sim: false,
        }
    }
}
