//! Read-only declarations from captured manufacturing bytes, never image approval.
#[path = "manufacturing_output_observations_agreement.rs"]
mod agreement;
#[path = "manufacturing_output_observations_gerber.rs"]
mod gerber;
pub use agreement::{ManufacturingFunctionAgreement, compare_job_and_layer_file_function};
#[path = "manufacturing_output_observations_job.rs"]
mod job;
#[path = "manufacturing_output_observations_types.rs"]
mod types;
pub use types::*;

use sha2::{Digest, Sha256};

/// The caller selects a decoder; neither the selection nor a filename supplies meaning.
pub fn observe_manufacturing_output(
    bytes: &[u8],
    format: ManufacturingOutputFormat,
    limits: ManufacturingObservationLimits,
) -> Result<ManufacturingOutputObservations, String> {
    limits.require_valid()?;
    if bytes.len() > limits.source_bytes {
        return Err("Manufacturing observation source exceeds its byte budget".into());
    }
    let mut result = ManufacturingOutputObservations {
        sha256: Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        format,
        files: Vec::new(),
        diagnostics: Vec::new(),
    };
    let source = match std::str::from_utf8(bytes) {
        Ok(source) => source,
        Err(error) => {
            result.diagnose(0..bytes.len(), format!("Source is not UTF-8: {error}"));
            return Ok(result);
        }
    };
    match format {
        ManufacturingOutputFormat::GerberLayer => gerber::observe(source, limits, &mut result),
        ManufacturingOutputFormat::GerberJob => job::observe(source, limits, &mut result),
    }
    // Seal cloneable attributes only after all container/duplicate checks finish.
    for file in &mut result.files {
        for attribute in &mut file.attributes {
            attribute.qualified_context &= file.coherent;
        }
    }
    Ok(result)
}

impl ManufacturingOutputObservations {
    pub(super) fn diagnose(&mut self, range: std::ops::Range<usize>, message: String) {
        self.diagnostics
            .push(ManufacturingObservationDiagnostic { range, message });
    }
}

pub(super) fn attribute(
    name: &str,
    raw: String,
    range: std::ops::Range<usize>,
    origin: ManufacturingObservationOrigin,
    in_header: bool,
) -> ManufacturingAttributeObservation {
    let value = if in_header {
        match name {
            "FilePolarity" => match raw.as_str() {
                "Positive" => Some(ManufacturingAttributeValue::Polarity(
                    ManufacturingPolarity::Positive,
                )),
                "Negative" => Some(ManufacturingAttributeValue::Polarity(
                    ManufacturingPolarity::Negative,
                )),
                _ => None,
            },
            "FileFunction" => function(&raw, origin).map(ManufacturingAttributeValue::Function),
            _ => None,
        }
    } else {
        None
    };
    ManufacturingAttributeObservation {
        name: name.into(),
        raw,
        range,
        origin,
        value,
        qualified_context: in_header,
    }
}

fn function(
    raw: &str,
    origin: ManufacturingObservationOrigin,
) -> Option<ManufacturingFileFunction> {
    let fields: Vec<_> = raw.split(',').collect();
    match fields.as_slice() {
        ["Copper", layer, side] | ["Copper", layer, side, "Plane" | "Signal" | "Mixed"] => {
            let layer = positive(layer.strip_prefix('L')?)?;
            let side = match *side {
                "Top" => ManufacturingCopperSide::Top,
                "Bot" => ManufacturingCopperSide::Bottom,
                "Inr" => ManufacturingCopperSide::Inner,
                _ => return None,
            };
            Some(ManufacturingFileFunction::Copper { layer, side })
        }
        [
            kind @ ("Plated" | "NonPlated" | "XPlated"),
            from,
            to,
            process,
        ] => drill(kind, from, to, process, None, origin),
        [
            kind @ ("Plated" | "NonPlated"),
            from,
            to,
            process,
            operation @ ("Drill" | "Rout" | "Mixed"),
        ] => drill(kind, from, to, process, Some(operation), origin),
        _ => None,
    }
}

fn positive(raw: &str) -> Option<u32> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u32>().ok().filter(|value| *value > 0)
}

fn drill(
    kind: &str,
    from: &str,
    to: &str,
    process: &str,
    operation: Option<&str>,
    origin: ManufacturingObservationOrigin,
) -> Option<ManufacturingFileFunction> {
    let allowed = matches!(
        (kind, process),
        ("Plated", "PTH" | "Blind" | "Buried") | ("NonPlated", "NPTH")
    ) || (kind == "XPlated"
        && process == "XTH"
        && origin == ManufacturingObservationOrigin::GerberJob);
    if !allowed {
        return None;
    }
    let (from, to) = (positive(from)?, positive(to)?);
    if from > to {
        return None;
    }
    Some(ManufacturingFileFunction::Drill {
        from,
        to,
        plating: kind.into(),
        process: process.into(),
        operation: operation.map(str::to_owned),
    })
}

#[cfg(test)]
#[path = "manufacturing_output_observations_tests.rs"]
mod tests;
