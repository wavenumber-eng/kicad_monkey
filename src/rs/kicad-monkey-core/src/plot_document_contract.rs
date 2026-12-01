//! Shared metadata and errors for typed Plotter-IR projection.

use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlotProjectionErrorKind {
    ResourceLimit,
    NumericRange,
    InvalidModel,
    ContractValidation,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlotProjectionError {
    pub kind: PlotProjectionErrorKind,
    message: String,
}

impl PlotProjectionError {
    pub(crate) fn new(kind: PlotProjectionErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for PlotProjectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for PlotProjectionError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlotDocumentMetadata {
    pub document_id: String,
    pub source_path: Option<String>,
}
