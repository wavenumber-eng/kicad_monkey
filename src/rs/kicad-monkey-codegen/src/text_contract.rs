//! Record schemas whose parts are the text engine's own contract
//! (`cad_text_realization::contract`): typify refers to those types instead of
//! emitting copies.
use typify::TypeSpaceSettings;

/// `(schema definition, cad_text_realization type)` per record schema.
const SHAPING_RECORD_TEXT_TYPES: &[(&str, &str)] = &[
    ("DefaultIgnorablePolicy", "DefaultIgnorablePolicy"),
    ("FontVariationCoordinate", "FontVariationCoordinate"),
    ("OpenTypeTag", "OpenTypeTag"),
    ("Sha256Hex", "Sha256Hex"),
    ("ShapedGlyph", "ShapedGlyph"),
    ("ShapingBufferProperties", "ShapingBufferProperties"),
    ("ShapingClusterLevel", "ShapingClusterLevel"),
    ("ShapingFeature", "ShapingFeature"),
    ("ShapingInput", "ShapingInput"),
    ("TextDirection", "TextDirection"),
    ("TextSafeInteger", "SafeInteger"),
];
const OUTLINE_VECTOR_TEXT_TYPES: &[(&str, &str)] = &[
    ("FontVariationCoordinate", "FontVariationCoordinate"),
    ("OpenTypeTag", "OpenTypeTag"),
    ("OutlineClose", "OutlineClose"),
    ("OutlineCommand", "OutlineCommand"),
    ("OutlineCurveTo", "OutlineCurveTo"),
    ("OutlineLineTo", "OutlineLineTo"),
    ("OutlineMoveTo", "OutlineMoveTo"),
    ("OutlineQuadTo", "OutlineQuadTo"),
    ("Sha256Hex", "Sha256Hex"),
];

/// Map `schema_name`'s text-engine parts onto `cad_text_realization`; false
/// when the schema has none.
pub fn replace_text_contract_types(schema_name: &str, settings: &mut TypeSpaceSettings) -> bool {
    let types = match schema_name {
        "ShapingRecord.json" => SHAPING_RECORD_TEXT_TYPES,
        "OutlineVector.json" => OUTLINE_VECTOR_TEXT_TYPES,
        _ => return false,
    };
    for (schema_type, rust_type) in types {
        settings.with_replacement(
            schema_type,
            format!("::cad_text_realization::{rust_type}"),
            [].into_iter(),
        );
    }
    true
}
