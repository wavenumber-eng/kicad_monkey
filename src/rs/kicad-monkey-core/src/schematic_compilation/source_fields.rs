use super::*;
use crate::{SchematicLabelDriver, SchematicLabelScope, SchematicPinDriver};

pub(super) fn symbol(
    index: &SchematicBundleIndex,
    source: KiCadSymbolOccurrence,
) -> Result<(&SchematicOccurrence, &SchematicPlacedSymbol), SourceBundleError> {
    let occurrence = index
        .occurrence(source.occurrence_index)
        .ok_or_else(|| failure("source occurrence is out of range"))?;
    let symbol = index
        .definition(&occurrence.source_path)
        .and_then(|row| row.symbols.get(source.symbol_index))
        .ok_or_else(|| failure("source symbol is out of range"))?;
    Ok((occurrence, symbol))
}

pub(super) fn naming_field<'a>(
    index: &'a SchematicBundleIndex,
    field: &KiCadNamingField,
) -> Result<KiCadNamingFieldView<'a>, SourceBundleError> {
    let path = match field {
        KiCadNamingField::LabelText { source_path, .. }
        | KiCadNamingField::SheetPinName { source_path, .. }
        | KiCadNamingField::SymbolProperty { source_path, .. } => source_path,
    };
    let definition = index
        .definition(path)
        .ok_or_else(|| failure("naming-field document is absent from retained sources"))?;
    let (object_uuid, owner_uuid, field_name, raw_value) = match field {
        KiCadNamingField::LabelText { label_index, .. } => {
            let row = definition
                .labels
                .get(*label_index)
                .ok_or_else(|| failure("source label index is out of range"))?;
            (row.uuid.as_str(), None, "Text", row.text.as_str())
        }
        KiCadNamingField::SheetPinName {
            sheet_index,
            pin_index,
            ..
        } => {
            let sheet = definition
                .sheets
                .get(*sheet_index)
                .ok_or_else(|| failure("source sheet index is out of range"))?;
            let pin = sheet
                .pins
                .get(*pin_index)
                .ok_or_else(|| failure("source sheet pin index is out of range"))?;
            (
                pin.uuid.as_str(),
                Some(sheet.uuid.as_str()),
                "Name",
                pin.name.as_str(),
            )
        }
        KiCadNamingField::SymbolProperty {
            symbol_index,
            property_index,
            ..
        } => {
            let symbol = definition
                .symbols
                .get(*symbol_index)
                .ok_or_else(|| failure("source property owner is out of range"))?;
            let property = symbol
                .properties
                .get(*property_index)
                .ok_or_else(|| failure("source property index is out of range"))?;
            (
                symbol.uuid.as_str(),
                None,
                property.key.as_str(),
                property.value.as_str(),
            )
        }
    };
    Ok(KiCadNamingFieldView {
        document_path: &definition.source_path,
        object_uuid,
        owner_uuid,
        field_name,
        raw_value,
    })
}

pub(crate) fn label_field(
    index: &SchematicBundleIndex,
    occurrence_index: usize,
    driver: &SchematicLabelDriver,
) -> Result<KiCadNamingField, SourceBundleError> {
    let occurrence = index
        .occurrence(occurrence_index)
        .ok_or_else(|| failure("label occurrence is absent"))?;
    let definition = index
        .definition(&occurrence.source_path)
        .ok_or_else(|| failure("label definition is absent"))?;
    let mut order = 0;
    for scope in [
        SchematicLabelScope::Local,
        SchematicLabelScope::Global,
        SchematicLabelScope::Hierarchical,
    ] {
        for (label_index, label) in definition
            .labels
            .iter()
            .enumerate()
            .filter(|(_, row)| row.scope == scope)
        {
            if order == driver.source_order {
                if label.uuid != driver.source_uuid || label.text != driver.text {
                    return Err(failure("label driver contradicts its exact native source"));
                }
                return Ok(KiCadNamingField::LabelText {
                    source_path: definition.source_path.clone(),
                    label_index,
                });
            }
            order += 1;
        }
    }
    for (sheet_index, sheet) in definition.sheets.iter().enumerate() {
        for (pin_index, pin) in sheet.pins.iter().enumerate() {
            if order == driver.source_order {
                if pin.uuid != driver.source_uuid || pin.name != driver.text {
                    return Err(failure(
                        "sheet pin driver contradicts its exact native source",
                    ));
                }
                return Ok(KiCadNamingField::SheetPinName {
                    source_path: definition.source_path.clone(),
                    sheet_index,
                    pin_index,
                });
            }
            order += 1;
        }
    }
    Err(failure("label driver source ordinal is out of range"))
}

pub(crate) fn power_field(
    index: &SchematicBundleIndex,
    occurrence_index: usize,
    driver: &SchematicPinDriver,
) -> Result<Option<KiCadNamingField>, SourceBundleError> {
    if driver.is_implicit_hidden_power {
        // The compiler takes this name from the library pin, not Symbol.Value.
        return Ok(None);
    }
    let (occurrence, symbol) = symbol(
        index,
        KiCadSymbolOccurrence {
            occurrence_index,
            symbol_index: driver.symbol_index,
        },
    )?;
    // Effective base fields use the last authored property of an exact key.
    Ok(symbol
        .properties
        .iter()
        .rposition(|property| property.key == "Value")
        .map(|property_index| KiCadNamingField::SymbolProperty {
            source_path: occurrence.source_path.clone(),
            symbol_index: driver.symbol_index,
            property_index,
        }))
}
