use crate::generated::outline_vector::{CoordinateComparisonPolicy, OutlineVectorA0};
use crate::generated::shaping_record::ShapingRecordA0;
use crate::{ValidationError, validation_error};
use cad_text_realization::{
    OutlineCommand, ShapedGlyph, validate_font_sha256, validate_font_variations,
    validate_shaping_input,
};
use std::collections::HashSet;

/// Enforce exact shaping identity and the shared UTF-8 byte-offset index contract.
pub fn validate_shaping_record_contract(record: &ShapingRecordA0) -> Result<(), ValidationError> {
    if record.schema != "kicad_monkey.shaping_record.a0"
        || record.type_ != "kicad_monkey.shaping_record"
        || record.version != "a0"
        || record.comparison.mode != "exact"
    {
        return Err(error(
            "unsupported_contract",
            "$",
            "unsupported shaping record identity or index policy",
        ));
    }
    validate_shaping_input(&record.input).map_err(rebase_input_error)?;
    validate_glyph_clusters(&record.input.text, &record.glyphs)
}

fn rebase_input_error(error: cad_text_realization::ValidationError) -> ValidationError {
    let mut error = ValidationError::from(error);
    error.path = if error.path == "$" {
        "$.input".to_owned()
    } else {
        format!("$.input{}", &error.path[1..])
    };
    error
}

/// Enforce exact outline metadata and coordinate-only comparison semantics.
pub fn validate_outline_vector_contract(record: &OutlineVectorA0) -> Result<(), ValidationError> {
    if record.schema != "kicad_monkey.outline_vector.a0"
        || record.type_ != "kicad_monkey.outline_vector"
        || record.version != "a0"
        || record.coordinate_format != "font_design_units_f64"
    {
        return Err(error(
            "unsupported_contract",
            "$",
            "unsupported outline vector identity or coordinate format",
        ));
    }
    validate_outline_comparison(&record.coordinate_comparison)?;
    validate_font_sha256(&record.font_sha256, "$.font_sha256")?;
    validate_font_variations(&record.variations, "$.variations")?;
    validate_outline_commands(&record.commands)
}

fn validate_outline_comparison(
    comparison: &CoordinateComparisonPolicy,
) -> Result<(), ValidationError> {
    match comparison {
        CoordinateComparisonPolicy::ExactComparisonPolicy(value) if value.mode == "exact" => {}
        CoordinateComparisonPolicy::AbsoluteToleranceComparisonPolicy(value)
            if value.mode == "absolute_tolerance" => {}
        _ => {
            return Err(error(
                "invalid_comparison",
                "$.coordinate_comparison",
                "outline comparison applies only through a registered coordinate mode",
            ));
        }
    }
    Ok(())
}

fn validate_outline_commands(commands: &[OutlineCommand]) -> Result<(), ValidationError> {
    for (index, command) in commands.iter().enumerate() {
        // `move_to` and `line_to` have the same JSON shape, so typify's
        // untagged enum decodes either into the first variant. The literal
        // remains authoritative and is validated here.
        let valid = match command {
            OutlineCommand::MoveTo(value) => matches!(value.kind.as_str(), "move_to" | "line_to"),
            OutlineCommand::LineTo(value) => value.kind == "line_to",
            OutlineCommand::QuadTo(value) => value.kind == "quad_to",
            OutlineCommand::CurveTo(value) => value.kind == "curve_to",
            OutlineCommand::Close(value) => value.kind == "close",
        };
        if !valid {
            return Err(error(
                "invalid_outline_command",
                format!("$.commands[{index}]"),
                "outline command kind does not match its payload",
            ));
        }
    }
    Ok(())
}

fn validate_glyph_clusters(text: &str, glyphs: &[ShapedGlyph]) -> Result<(), ValidationError> {
    let char_starts = text
        .char_indices()
        .map(|(index, _)| index as u32)
        .collect::<HashSet<_>>();
    for (index, glyph) in glyphs.iter().enumerate() {
        if !char_starts.contains(&glyph.cluster) {
            return Err(error(
                "invalid_text_index",
                format!("$.glyphs[{index}].cluster"),
                "glyph cluster must be a UTF-8 code-point boundary",
            ));
        }
    }
    Ok(())
}

fn error(code: &'static str, path: impl Into<String>, message: &'static str) -> ValidationError {
    validation_error(code, path, message)
}
