//! Cross-format common declarations, without board mapping or invented optional facts.
use super::{ManufacturingAttributeObservation, ManufacturingObservationOrigin};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManufacturingFunctionAgreement {
    /// Exact text only; an unknown declaration gains no recognized physical semantics.
    ExactLiteral,
    /// Same standard class/side, or Profile class with job plating unspecified.
    CompatibleCommonFacts,
    Conflict,
    UnqualifiedContext,
}

/// Compare one final-coherent job observation with one final-coherent layer header.
/// Known KiCad job spellings differ from its standard Gerber layer spellings.
/// Missing job Profile plating does not acquire the header's P/NP declaration.
pub fn compare_job_and_layer_file_function(
    job: &ManufacturingAttributeObservation,
    layer: &ManufacturingAttributeObservation,
) -> ManufacturingFunctionAgreement {
    if !qualified_pair(job, layer) {
        return ManufacturingFunctionAgreement::UnqualifiedContext;
    }
    if job.raw() == layer.raw() {
        return ManufacturingFunctionAgreement::ExactLiteral;
    }
    if job.raw() == "Profile" && matches!(layer.raw(), "Profile,P" | "Profile,NP") {
        return ManufacturingFunctionAgreement::CompatibleCommonFacts;
    }
    surface_agreement(job.raw(), layer.raw())
}

fn qualified_pair(
    job: &ManufacturingAttributeObservation,
    layer: &ManufacturingAttributeObservation,
) -> bool {
    job.name() == "FileFunction"
        && layer.name() == "FileFunction"
        && job.qualified_context
        && layer.qualified_context
        && job.origin() == ManufacturingObservationOrigin::GerberJob
        && matches!(
            layer.origin(),
            ManufacturingObservationOrigin::GerberAttribute
                | ManufacturingObservationOrigin::KiCadStructuredComment
        )
}

fn surface_agreement(job: &str, layer: &str) -> ManufacturingFunctionAgreement {
    let (Some((job_class, job_side)), Some((layer_class, layer_side))) =
        (job.split_once(','), layer.split_once(','))
    else {
        return ManufacturingFunctionAgreement::Conflict;
    };
    if job_side != layer_side || !matches!(job_side, "Top" | "Bot") {
        return ManufacturingFunctionAgreement::Conflict;
    }
    if matches!(
        (job_class, layer_class),
        ("SolderPaste", "Paste") | ("SolderMask", "Soldermask")
    ) {
        ManufacturingFunctionAgreement::CompatibleCommonFacts
    } else {
        ManufacturingFunctionAgreement::Conflict
    }
}
