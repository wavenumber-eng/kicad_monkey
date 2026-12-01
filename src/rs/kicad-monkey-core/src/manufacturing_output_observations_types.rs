//! Ephemeral source observations: no serialization or public proof constructor.
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManufacturingOutputFormat {
    GerberLayer,
    GerberJob,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManufacturingObservationOrigin {
    GerberAttribute,
    KiCadStructuredComment,
    GerberJob,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManufacturingPolarity {
    Positive,
    Negative,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManufacturingCopperSide {
    Top,
    Bottom,
    Inner,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ManufacturingFileFunction {
    Copper {
        layer: u32,
        side: ManufacturingCopperSide,
    },
    Drill {
        from: u32,
        to: u32,
        plating: String,
        process: String,
        operation: Option<String>,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ManufacturingAttributeValue {
    Function(ManufacturingFileFunction),
    Polarity(ManufacturingPolarity),
}
#[derive(Clone, Debug)]
pub struct ManufacturingAttributeObservation {
    pub(super) name: String,
    pub(super) raw: String,
    pub(super) range: Range<usize>,
    pub(super) origin: ManufacturingObservationOrigin,
    pub(super) value: Option<ManufacturingAttributeValue>,
    pub(super) qualified_context: bool,
}
impl ManufacturingAttributeObservation {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn raw(&self) -> &str {
        &self.raw
    }
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }
    pub fn origin(&self) -> ManufacturingObservationOrigin {
        self.origin
    }
    /// None preserves an unsupported declaration or a declaration outside its header.
    pub fn value(&self) -> Option<&ManufacturingAttributeValue> {
        self.value.as_ref()
    }
}
#[derive(Debug)]
pub struct ManufacturingFileObservation {
    pub(super) range: Range<usize>,
    pub(super) path: Option<String>,
    pub(super) attributes: Vec<ManufacturingAttributeObservation>,
    pub(super) coherent: bool,
}
impl ManufacturingFileObservation {
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }
    pub fn attributes(&self) -> &[ManufacturingAttributeObservation] {
        &self.attributes
    }
    /// Duplicate/malformed consumed fields are retained, but cannot supply a join.
    pub fn coherent(&self) -> bool {
        self.coherent
    }
}
#[derive(Debug)]
pub struct ManufacturingObservationDiagnostic {
    pub(super) range: Range<usize>,
    pub(super) message: String,
}
impl ManufacturingObservationDiagnostic {
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }
    pub fn message(&self) -> &str {
        &self.message
    }
}
#[derive(Debug)]
pub struct ManufacturingOutputObservations {
    pub(super) sha256: String,
    pub(super) format: ManufacturingOutputFormat,
    pub(super) files: Vec<ManufacturingFileObservation>,
    pub(super) diagnostics: Vec<ManufacturingObservationDiagnostic>,
}
impl ManufacturingOutputObservations {
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
    pub fn format(&self) -> ManufacturingOutputFormat {
        self.format
    }
    pub fn files(&self) -> &[ManufacturingFileObservation] {
        &self.files
    }
    pub fn diagnostics(&self) -> &[ManufacturingObservationDiagnostic] {
        &self.diagnostics
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ManufacturingObservationLimits {
    pub source_bytes: usize,
    pub records: usize,
    pub string_bytes: usize,
    pub commands: usize,
    pub json_nodes: usize,
}
impl Default for ManufacturingObservationLimits {
    fn default() -> Self {
        Self {
            source_bytes: 64 * 1024 * 1024,
            records: 8192,
            string_bytes: 4096,
            commands: 2_000_000,
            json_nodes: 1_000_000,
        }
    }
}
impl ManufacturingObservationLimits {
    pub(super) fn require_valid(self) -> Result<(), String> {
        let hard = Self::default();
        if [
            (self.source_bytes, hard.source_bytes),
            (self.records, hard.records),
            (self.string_bytes, hard.string_bytes),
            (self.commands, hard.commands),
            (self.json_nodes, hard.json_nodes),
        ]
        .iter()
        .any(|(value, max)| *value == 0 || value > max)
        {
            return Err(
                "Manufacturing observation budgets must be positive and within the hard ceilings"
                    .into(),
            );
        }
        Ok(())
    }
}
