//! Deterministic SVG serializer for KiCad Plotter-IR documents.
//!
//! Renders typed KiCad footprint, symbol, board, and schematic-page Plotter-IR
//! documents directly into reproducible SVG with validated styling, layer
//! filtering, viewport fitting, and source-identity preservation.

#![forbid(unsafe_code)]

mod context;
mod direct;
mod sink;

pub use context::{
    LayerPattern, LayerSelection, PlotterOperationKind, SvgBackground, SvgColor, SvgFillMode,
    SvgIdentityMode, SvgLineStyle, SvgPrimitiveClass, SvgProfile, SvgRenderContextA1,
    SvgRenderContextBuilder, SvgSemanticRole, SvgStyleOverride, SvgVisibility,
    ValidatedSvgRenderContextA1,
};
pub use direct::{
    SvgBounds, SvgFitOptions, SvgViewport, SvgWarning, ViewportPolicy, render_board_document_svg,
    render_board_svg, render_footprint_svg, render_schematic_page_svg, render_schematic_svg,
    render_symbol_svg,
};

/// Structured error returned by SVG context validation or rendering.
#[derive(Debug)]
pub struct SvgError {
    kind: SvgErrorKind,
    message: String,
}

/// Machine-readable category for an [`SvgError`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SvgErrorKind {
    /// Render context configuration failed validation.
    InvalidContext,
    /// Input Plotter-IR document failed structural or semantic validation.
    InvalidDocument,
    /// Explicit or fitted viewport had invalid or non-positive dimensions.
    InvalidViewport,
    /// Layer or style selector pattern is unsupported.
    UnsupportedSelector,
    /// Document or output exceeded a configured resource limit.
    ResourceLimit,
    /// Uncached text prevented exact fit-bounds computation when disallowed.
    UnsupportedFitText,
    /// Fit-to-content requested on a document with no visible geometry.
    EmptyBounds,
    /// Coordinate or extent arithmetic overflowed integer bounds.
    ArithmeticOverflow,
    /// Plotter-IR `StartBlock` / `EndBlock` nesting was unbalanced.
    UnbalancedBlock,
    /// SVG/XML serialization rejected invalid characters or control bytes.
    Serialization,
    /// Uncategorized internal rendering failure.
    Other,
}

impl SvgError {
    /// Construct a new structured SVG error.
    pub fn new(kind: SvgErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// Return the machine-readable error category.
    pub const fn kind(&self) -> SvgErrorKind {
        self.kind
    }

    /// Return the human-readable diagnostic message.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for SvgError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SvgError {}

#[cfg(test)]
mod error_tests {
    use super::{SvgError, SvgErrorKind};

    #[test]
    fn every_public_error_kind_is_stored_explicitly() {
        for kind in [
            SvgErrorKind::InvalidContext,
            SvgErrorKind::InvalidDocument,
            SvgErrorKind::InvalidViewport,
            SvgErrorKind::UnsupportedSelector,
            SvgErrorKind::ResourceLimit,
            SvgErrorKind::UnsupportedFitText,
            SvgErrorKind::EmptyBounds,
            SvgErrorKind::ArithmeticOverflow,
            SvgErrorKind::UnbalancedBlock,
            SvgErrorKind::Serialization,
            SvgErrorKind::Other,
        ] {
            let error = SvgError::new(kind, "message deliberately has no classification words");
            assert_eq!(error.kind(), kind);
        }
    }
}

/// Rendered SVG document together with resolved viewport, bounds, and telemetry.
#[derive(Debug)]
pub struct SvgArtifact {
    /// Plotter-IR family tag (e.g., `"board"`, `"footprint"`, `"symbol"`, `"schematic"`).
    pub source_kind: &'static str,
    /// Stable document identifier propagated from the Plotter-IR source.
    pub document_id: String,
    /// Serialized UTF-8 SVG document text.
    pub svg: String,
    /// Hierarchical page occurrence address when rendering a schematic sheet instance.
    pub occurrence_address: Option<String>,
    /// Final rendered viewport in nanometres.
    pub viewport: SvgViewport,
    /// Tight visible geometry bounding box in nanometres, if any geometry was emitted.
    pub visible_bounds: Option<SvgBounds>,
    /// Non-fatal warnings recorded during rendering or bounds estimation.
    pub warnings: Vec<SvgWarning>,
    /// Ids the source repeats, one entry per later element, in document
    /// order. Those elements were written as `<id>-2`, `<id>-3`, ...
    /// (skipping a suffix another id uses) instead of being refused.
    pub repeated_ids: Vec<String>,
    /// Accounting counters for processed operations and emitted SVG output.
    pub metrics: SvgMetrics,
}

/// Deterministic work and size counters reported on every [`SvgArtifact`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SvgMetrics {
    /// Number of Plotter-IR records traversed.
    pub records: usize,
    /// Number of drawing operations traversed.
    pub operations: usize,
    /// Total polyline/polygon/arc vertices processed.
    pub points: usize,
    /// Total UTF-8 bytes of rendered text strings.
    pub text_bytes: usize,
    /// Total base64 bytes of embedded raster images.
    pub image_encoded_bytes: usize,
    /// Maximum nested `StartBlock` / `EndBlock` depth observed.
    pub block_depth: usize,
    /// Number of SVG elements emitted.
    pub svg_elements: usize,
    /// Byte-weighted rendering work counter.
    pub render_work: usize,
    /// Final serialized SVG byte length.
    pub svg_bytes: usize,
    /// Operation-weighted bounds calculation counter.
    pub bounds_work: usize,
}
