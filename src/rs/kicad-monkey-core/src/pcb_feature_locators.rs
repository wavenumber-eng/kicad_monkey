//! Exact invocation-only footprint/member selectors over one native PCB snapshot.

use crate::pcb::{PcbFamily, PcbFootprint, PcbFootprintTransform, PcbGraphic, PcbPad, PcbView};
use crate::sexpr::{Error, ErrorKind, ErrorPhase};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[path = "pcb_feature_locator_read.rs"]
mod read;

/// Literal Source selectors; these strings never identify canonical model objects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PcbFootprintFeatureSelector {
    Footprint {
        reference: String,
    },
    ProfileGraphic {
        reference: String,
        geometry_id: String,
    },
}

impl PcbFootprintFeatureSelector {
    pub fn reference(&self) -> &str {
        match self {
            Self::Footprint { reference } | Self::ProfileGraphic { reference, .. } => reference,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PcbFeatureDiagnosticKind {
    InvalidSelector,
    FootprintMissing,
    FootprintAmbiguous,
    GeometryMissing,
    GeometryAmbiguous,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbFeatureDiagnostic {
    pub selector_index: usize,
    pub kind: PcbFeatureDiagnosticKind,
    pub message: String,
}

/// The original local records and their actual native placement; never a fabricated pad outline.
#[derive(Clone, Debug)]
pub struct PcbLocatedFootprint {
    pub footprint_index: usize,
    pub effective_reference: String,
    pub footprint: PcbFootprint,
    pub transform: PcbFootprintTransform,
    /// None is an unrequested inventory; Some([]) is a qualified zero physical pads.
    pub pads: Option<Vec<PcbPad>>,
}

/// One admitted selector. `footprint_index` is the actual Source index, not result order.
#[derive(Clone, Debug)]
pub struct PcbLocatedFeature {
    pub selector_index: usize,
    pub footprint_index: usize,
    pub graphic: Option<Arc<PcbGraphic>>,
}

/// Only the native operation constructs this immutable, byte-bound selection.
#[derive(Debug)]
pub struct PcbLocatedFeatures {
    snapshot_sha256: String,
    selectors: Vec<PcbFootprintFeatureSelector>,
    footprints: BTreeMap<usize, PcbLocatedFootprint>,
    matches: Vec<PcbLocatedFeature>,
    diagnostics: Vec<PcbFeatureDiagnostic>,
}

impl PcbLocatedFeatures {
    pub fn source_snapshot_sha256(&self) -> &str {
        &self.snapshot_sha256
    }
    pub fn matches_source(&self, source: &str) -> bool {
        self.snapshot_sha256 == digest(source)
    }
    pub fn selectors(&self) -> &[PcbFootprintFeatureSelector] {
        &self.selectors
    }
    pub fn footprints(&self) -> &BTreeMap<usize, PcbLocatedFootprint> {
        &self.footprints
    }
    pub fn matches(&self) -> &[PcbLocatedFeature] {
        &self.matches
    }
    pub fn diagnostics(&self) -> &[PcbFeatureDiagnostic] {
        &self.diagnostics
    }
    pub fn complete(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

impl PcbView<'_> {
    /// Resolve exact effective Reference and exact opaque graphic UUID/tstamp tokens.
    /// Missing or ambiguous optional selectors diagnose their own scope; native read errors propagate.
    pub fn locate_footprint_features(
        &self,
        selectors: &[PcbFootprintFeatureSelector],
    ) -> Result<PcbLocatedFeatures, Error> {
        if selectors.len() > 4096 {
            return Err(error("footprint feature selector count exceeds 4096"));
        }
        if selectors.iter().any(|selector| selector.reference().len() > 4096
            || matches!(selector, PcbFootprintFeatureSelector::ProfileGraphic { geometry_id, .. } if geometry_id.len() > 4096)) {
            return Err(error("footprint feature selector text exceeds its 4096-byte bound"));
        }
        require_families(self, selectors)?;
        let references = selectors
            .iter()
            .map(|selector| selector.reference())
            .collect::<BTreeSet<_>>();
        let owners = read::owners(self, &references)?;
        let graphics = read::graphics(self, selectors)?;
        let mut result = PcbLocatedFeatures {
            snapshot_sha256: digest(self.source()),
            selectors: selectors.to_vec(),
            footprints: BTreeMap::new(),
            matches: Vec::new(),
            diagnostics: Vec::new(),
        };
        for (index, selector) in selectors.iter().enumerate() {
            resolve(index, selector, &owners, &graphics, &mut result);
        }
        read::populate(self, selectors, &mut result.footprints)?;
        Ok(result)
    }
}

fn require_families(
    view: &PcbView<'_>,
    selectors: &[PcbFootprintFeatureSelector],
) -> Result<(), Error> {
    let mut families = vec![
        PcbFamily::Footprints,
        PcbFamily::FootprintProperties,
        PcbFamily::FootprintTexts,
        PcbFamily::FootprintTransforms,
    ];
    if selectors
        .iter()
        .any(|row| matches!(row, PcbFootprintFeatureSelector::Footprint { .. }))
    {
        families.push(PcbFamily::Pads);
    }
    if selectors
        .iter()
        .any(|row| matches!(row, PcbFootprintFeatureSelector::ProfileGraphic { .. }))
    {
        families.push(PcbFamily::FootprintGraphics);
    }
    if families
        .iter()
        .any(|family| !view.selection().contains(*family))
    {
        return Err(error(
            "footprint feature operation requires acquired footprint/property/text/transform and requested pad/footprint-graphic families",
        ));
    }
    Ok(())
}

fn resolve(
    index: usize,
    selector: &PcbFootprintFeatureSelector,
    owners: &BTreeMap<String, Vec<PcbLocatedFootprint>>,
    graphics: &BTreeMap<usize, Vec<Arc<PcbGraphic>>>,
    result: &mut PcbLocatedFeatures,
) {
    let invalid = |value: &str| value.trim().is_empty() || value.len() > 4096;
    if invalid(selector.reference())
        || matches!(selector, PcbFootprintFeatureSelector::ProfileGraphic { geometry_id, .. } if invalid(geometry_id))
    {
        diagnose(
            result,
            index,
            PcbFeatureDiagnosticKind::InvalidSelector,
            "Source selector strings must be nonblank and at most 4096 bytes",
        );
        return;
    }
    let owners = owners
        .get(selector.reference())
        .map_or(&[][..], Vec::as_slice);
    let owner = match owners {
        [owner] => owner,
        [] => {
            diagnose(
                result,
                index,
                PcbFeatureDiagnosticKind::FootprintMissing,
                "Exact effective Source footprint reference was not found",
            );
            return;
        }
        _ => {
            diagnose(
                result,
                index,
                PcbFeatureDiagnosticKind::FootprintAmbiguous,
                "Multiple Source footprints have this exact effective reference",
            );
            return;
        }
    };
    let graphic = match selected_graphic(index, selector, owner.footprint_index, graphics, result) {
        Ok(graphic) => graphic,
        Err(()) => return,
    };
    result
        .footprints
        .entry(owner.footprint_index)
        .or_insert_with(|| owner.clone());
    result.matches.push(PcbLocatedFeature {
        selector_index: index,
        footprint_index: owner.footprint_index,
        graphic,
    });
}

fn selected_graphic(
    index: usize,
    selector: &PcbFootprintFeatureSelector,
    owner: usize,
    graphics: &BTreeMap<usize, Vec<Arc<PcbGraphic>>>,
    result: &mut PcbLocatedFeatures,
) -> Result<Option<Arc<PcbGraphic>>, ()> {
    let PcbFootprintFeatureSelector::ProfileGraphic { geometry_id, .. } = selector else {
        return Ok(None);
    };
    let rows = graphics
        .get(&owner)
        .into_iter()
        .flatten()
        .filter(|graphic| graphic.uuid.as_deref() == Some(geometry_id))
        .collect::<Vec<_>>();
    match rows.as_slice() {
        [graphic] => Ok(Some((*graphic).clone())),
        [] => {
            diagnose(
                result,
                index,
                PcbFeatureDiagnosticKind::GeometryMissing,
                "Exact Source geometry token was not found on this footprint's Edge.Cuts members",
            );
            Err(())
        }
        _ => {
            diagnose(
                result,
                index,
                PcbFeatureDiagnosticKind::GeometryAmbiguous,
                "Multiple Edge.Cuts members on this footprint have this Source geometry token",
            );
            Err(())
        }
    }
}

fn diagnose(
    result: &mut PcbLocatedFeatures,
    selector_index: usize,
    kind: PcbFeatureDiagnosticKind,
    message: &str,
) {
    result.diagnostics.push(PcbFeatureDiagnostic {
        selector_index,
        kind,
        message: message.into(),
    });
}

fn digest(source: &str) -> String {
    Sha256::digest(source.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn error(message: &'static str) -> Error {
    Error {
        phase: ErrorPhase::Tree,
        kind: ErrorKind::UnexpectedToken,
        message: message.into(),
        position: None,
        token: None,
    }
}

#[cfg(test)]
#[path = "pcb_feature_locator_tests.rs"]
mod tests;
