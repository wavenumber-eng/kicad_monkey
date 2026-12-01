//! Exact standalone user-property classification over bounded source records.

use super::*;

/// Source-format role classification; exact user spelling is never normalized.
pub fn is_standalone_footprint_custom_property(
    name: &str,
    file_version: i64,
) -> Result<bool, Error> {
    if file_version <= 0 {
        return Err(Error::build(
            ErrorKind::UnexpectedToken,
            "custom property classification requires a positive file version",
        ));
    }
    let standard = matches!(
        name,
        "Reference" | "Value" | "Description" | "Datasheet" | "Footprint"
    );
    let legacy_system = matches!(
        name,
        "ki_keywords"
            | "ki_locked"
            | "ki_description"
            | "Sheetfile"
            | "Sheet file"
            | "Sheetname"
            | "Sheet name"
    );
    Ok(!(standard || name == "ki_fp_filters" || (file_version < 20230620 && legacy_system)))
}

pub(crate) fn standalone_parameter_values(
    source: &str,
    root: &FormSpan,
    properties: &[FormSpan],
    limits: PcbLimits,
) -> Result<BTreeMap<String, String>, Error> {
    if properties.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut candidates = Vec::new();
    for span in properties {
        let property = footprints::footprint_property_from_span(
            source,
            &IndexedNestedForm {
                parent_index: 0,
                span: span.clone(),
            },
            limits,
        )?;
        if !matches!(
            property.name.as_str(),
            "Reference" | "Value" | "Description" | "Datasheet" | "Footprint" | "ki_fp_filters"
        ) {
            candidates.push(property);
        }
    }
    if candidates.is_empty() {
        return Ok(BTreeMap::new());
    }
    let fields = direct_children(source, root, limits.max_footprint_children, limits)?;
    let version = optional_child_i64(source, &fields, "version")?
        .filter(|version| *version > 0)
        .ok_or_else(|| {
            Error::build(
                ErrorKind::UnexpectedToken,
                "standalone custom property classification requires a positive source file version",
            )
        })?;
    let mut values = BTreeMap::new();
    for property in candidates {
        let name = property.name.as_str();
        if !is_standalone_footprint_custom_property(name, version)? {
            continue;
        }
        values.insert(property.name, property.value);
    }
    Ok(values)
}
