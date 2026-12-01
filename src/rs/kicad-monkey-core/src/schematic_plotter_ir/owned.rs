//! Private source sidecars for the retained compilation path, never Plotter JSON.

use super::*;
use crate::SchematicEffectiveSymbol;

pub(crate) struct OwnedPlotSymbol {
    pub effective: SchematicEffectiveSymbol,
    pub library_index: Option<usize>,
    pub pin_library_index: Option<usize>,
}

pub(crate) struct OwnedPlotInput {
    pub symbols: Vec<OwnedPlotSymbol>,
    pub page_dnp: bool,
    pub subparts: crate::SchematicSubpartSettings,
    /// Sheets KiCad removed because they repeat an ancestor; not drawn.
    pub removed_sheets: std::collections::BTreeSet<usize>,
}

#[derive(Clone, Debug)]
pub(crate) enum NativePlotSource {
    Symbol(usize),
    Property {
        symbol_index: usize,
        operation_index: usize,
        name: String,
        whole_value: bool,
    },
    Pin {
        symbol_index: usize,
        number: String,
        source_pin_uuid: Option<String>,
    },
    Label {
        kind: SchematicAnnotationRecordKind,
        scope_index: usize,
    },
    SheetPin {
        sheet_index: usize,
        pin_index: usize,
    },
    Wire(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct NativePlotBinding {
    pub record_index: usize,
    pub block: Option<(usize, usize)>,
    pub source: NativePlotSource,
}

pub(crate) struct OwnedPlotCapture {
    pub input: OwnedPlotInput,
    pub bindings: Vec<NativePlotBinding>,
}

impl PlotBudget {
    pub(super) fn capture_source(
        &mut self,
        record_index: usize,
        block: Option<(usize, usize)>,
        source: NativePlotSource,
    ) {
        if let Some(capture) = self.owned.as_mut() {
            capture.bindings.push(NativePlotBinding {
                record_index,
                block,
                source,
            });
        }
    }
}

pub(crate) fn render(
    source: &str,
    context: &SchematicPlotContext,
    drawing: SchematicDrawingSettings,
    text_resources: Option<&PlotterTextCacheResources<'_>>,
    input: OwnedPlotInput,
) -> Result<
    (
        SchematicPlotDocument,
        Vec<NativePlotBinding>,
        Vec<crate::KiCadDiagnostic>,
    ),
    Error,
> {
    validate_drawing_settings(drawing)?;
    let build = SchematicBuildContext {
        source,
        plot: context,
        scope: SchematicPlotScope::Sheets,
        drawing: Some(drawing),
        text_resources,
    };
    build_document(&build, None, Some(input))
        .map(|(document, bindings, diagnostics, _)| (document, bindings, diagnostics))
}
