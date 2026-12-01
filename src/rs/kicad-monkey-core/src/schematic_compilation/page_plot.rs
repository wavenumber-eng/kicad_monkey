//! Owned native page Plotter-IR with source selectors, not a serialized schema.

use super::*;
use crate::KiCadDiagnostic;
use crate::schematic_plotter_ir::owned::{
    NativePlotBinding, NativePlotSource, OwnedPlotInput, OwnedPlotSymbol,
};
use crate::{
    PlotterOperation, PlotterTextCacheResources, SchematicPagePlotError, SchematicPagePlotRequest,
    SchematicPlotDocument, SchematicPlotOperation, SchematicPlotRecord, SchematicPlotVariables,
};
use std::collections::{BTreeMap, HashSet};
use std::fmt;

#[derive(Default)]
pub struct KiCadPagePlotOptions<'resources, 'font> {
    pub worksheet_source: Option<Vec<u8>>,
    pub text_resources: Option<&'resources PlotterTextCacheResources<'font>>,
    pub dnp_presentation: KiCadDnpPresentation,
    /// Source-colour overrides for the plotted page, as the Python
    /// `schematic_svg_role_color_overrides` builds them from theme role colours.
    /// Each operation colour (stroke, fill or text) whose spelling, with
    /// whitespace removed and in ASCII upper case, matches a key the same way
    /// is replaced by that key's value. A `#RRGGBB` or `#RRGGBBAA` value is
    /// written in the Plotter IR's own `#RRGGBBAA` upper-case form (`#RRGGBB`
    /// is opaque). Empty keeps KiCad's default theme.
    pub color_overrides: BTreeMap<String, String>,
    /// A font face that replaces the face of every plotted Text operation, as
    /// a theme's default font restyles the Python Plotter IR. Placement is
    /// unchanged. `None` keeps each text's own face.
    pub font_face: Option<String>,
}

/// How a page plot shows symbols that are not fitted.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KiCadDnpPresentation {
    /// As KiCad plots them: the symbol dimmed, with a red cross over it.
    #[default]
    Drawn,
    /// Symbols are drawn as if fitted, for a viewer that presents fitting
    /// itself for each variant. Sheet symbols keep their own DNP drawing.
    Omitted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadPlotBlockRange {
    pub start_operation_index: usize,
    pub end_operation_index: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KiCadPageSource {
    Symbol(KiCadSymbolOccurrence),
    Contact(KiCadContactSource),
    Wire { wire_index: usize },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadPlotSourceBinding {
    pub record_index: usize,
    /// Inclusive exact Start*Block / matching EndBlock positions. None selects
    /// whole-record source context, with nested block context taking precedence.
    pub block: Option<KiCadPlotBlockRange>,
    pub source: KiCadPageSource,
}

/// Live source-property evidence for one exact emitted text operation. This
/// sidecar is not Plotter JSON and never supplies electrical naming semantics.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadPlotTextSource {
    pub record_index: usize,
    pub operation_index: usize,
    pub symbol: KiCadSymbolOccurrence,
    pub parameter_name: String,
    /// True only for a unique, unprefixed, literal whole property display.
    pub whole_value: bool,
}

#[derive(Debug)]
pub enum KiCadPagePlotError {
    Source(SourceBundleError),
    Plot(SchematicPagePlotError),
}

impl fmt::Display for KiCadPagePlotError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => error.fmt(formatter),
            Self::Plot(error) => error.fmt(formatter),
        }
    }
}
impl std::error::Error for KiCadPagePlotError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Source(error) => Some(error),
            Self::Plot(error) => Some(error),
        }
    }
}
impl From<SourceBundleError> for KiCadPagePlotError {
    fn from(value: SourceBundleError) -> Self {
        Self::Source(value)
    }
}
impl From<SchematicPagePlotError> for KiCadPagePlotError {
    fn from(value: SchematicPagePlotError) -> Self {
        Self::Plot(value)
    }
}

#[derive(Debug)]
pub struct KiCadCompiledPagePlot {
    occurrence_index: usize,
    source_path: String,
    document: SchematicPlotDocument,
    bindings: Vec<KiCadPlotSourceBinding>,
    text_sources: Vec<KiCadPlotTextSource>,
    issues: Vec<KiCadCompilationIssue>,
    diagnostics: Vec<KiCadDiagnostic>,
}

impl KiCadCompiledPagePlot {
    /// Diagnostics for this page, beside its Plotter IR: what the index and
    /// compilation repaired on this page or in its file, and every object the
    /// plotter left out. Stable shared order.
    pub fn diagnostics(&self) -> &[KiCadDiagnostic] {
        &self.diagnostics
    }
    pub fn text_sources(&self) -> &[KiCadPlotTextSource] {
        &self.text_sources
    }
    pub fn occurrence_index(&self) -> usize {
        self.occurrence_index
    }
    pub fn source_path(&self) -> &str {
        &self.source_path
    }
    pub fn document(&self) -> &SchematicPlotDocument {
        &self.document
    }
    pub fn source_bindings(&self) -> &[KiCadPlotSourceBinding] {
        &self.bindings
    }
    pub fn issues(&self) -> &[KiCadCompilationIssue] {
        &self.issues
    }
}

impl KiCadSchematicCompilation {
    /// Render one retained base occurrence. Source identity, effective project
    /// facts and occurrence context cannot be overridden by this operation.
    pub fn page_plot(
        &self,
        occurrence_index: usize,
        options: KiCadPagePlotOptions<'_, '_>,
    ) -> Result<KiCadCompiledPagePlot, KiCadPagePlotError> {
        let occurrence = self
            .index
            .occurrence(occurrence_index)
            .ok_or_else(|| failure("page occurrence index is out of range"))?;
        let definition = self
            .index
            .definition(&occurrence.source_path)
            .ok_or_else(|| failure("owned page definition is absent"))?;
        let mut issues = Vec::new();
        if options.worksheet_source.is_none() {
            coverage(
                &mut issues,
                occurrence_index,
                "External worksheet bytes were not supplied; the provider built-in drawing sheet is used",
            );
        }
        if options.text_resources.is_none() {
            coverage(
                &mut issues,
                occurrence_index,
                "External font resources were not supplied; source text placement uses bounded approximate metrics",
            );
        }
        let mut request = SchematicPagePlotRequest::new(&occurrence.occurrence_address);
        request.worksheet_source = options.worksheet_source;
        request.text_resources = options.text_resources;
        if let Some(project) = self.project() {
            request.drawing_settings = project.schematic_drawing_settings();
            let variables = project
                .text_variables()
                .map_err(|error| failure(&format!("page project variables: {error}")))?;
            request.variables = SchematicPlotVariables::from_entries(variables);
        }
        let mut input = owned_input(&self.index, definition, occurrence_index)?;
        if options.dnp_presentation == KiCadDnpPresentation::Omitted {
            for symbol in &mut input.symbols {
                symbol.effective.dnp = false;
            }
        }
        let (artifact, captured, plotted) = crate::schematic_page_plot::owned_page_plot(
            &self.bundle,
            &self.index,
            occurrence,
            request,
            input,
        )?;
        let (mut document, _, source_path) = artifact.into_parts();
        restyle(
            &mut document,
            &options.color_overrides,
            options.font_face.as_deref(),
        );
        let (bindings, text_sources) = finalize_sources(
            self,
            definition,
            occurrence_index,
            &document,
            captured,
            &mut issues,
        )?;
        let address = occurrence.occurrence_address.clone();
        let page_source = occurrence.source_path.clone();
        let diagnostics = crate::sorted_diagnostics(
            self.diagnostics
                .iter()
                // Connectivity and component facts are compilation
                // diagnostics, not drawing diagnostics; they stay there.
                .filter(|row| row.code.concerns_drawing())
                .filter(|row| match row.occurrence.as_deref() {
                    Some(value) => value == address,
                    None => row.source_path == page_source,
                })
                .cloned()
                .chain(
                    plotted
                        .into_iter()
                        .map(|row| row.on_occurrence(address.clone())),
                ),
        );
        Ok(KiCadCompiledPagePlot {
            occurrence_index,
            source_path,
            document,
            bindings,
            text_sources,
            issues,
            diagnostics,
        })
    }
}

/// A colour's override key: whitespace removed, ASCII upper case.
fn color_key(color: &str) -> String {
    color
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}

/// A replacement colour in the Plotter IR's `#RRGGBBAA` upper-case form:
/// `#RRGGBB` is opaque. Any other spelling is kept as given.
fn plotter_color(color: &str) -> String {
    let key = color_key(color);
    let digits = key
        .strip_prefix('#')
        .filter(|digits| digits.bytes().all(|c| c.is_ascii_hexdigit()))
        .map(str::len);
    match digits {
        Some(6) => format!("{key}FF"),
        Some(8) => key,
        _ => color.to_owned(),
    }
}

/// Replace every plotted colour that `overrides` names, and every Text face
/// with `font_face`. Only operation colours and faces change; records,
/// geometry, placement and source bindings stay as plotted.
fn restyle(
    document: &mut SchematicPlotDocument,
    overrides: &BTreeMap<String, String>,
    font_face: Option<&str>,
) {
    if overrides.is_empty() && font_face.is_none() {
        return;
    }
    let overrides: BTreeMap<String, String> = overrides
        .iter()
        .map(|(source, target)| (color_key(source), plotter_color(target)))
        .collect();
    let remap = |color: &mut String| {
        if color.trim().is_empty() {
            return;
        }
        if let Some(target) = overrides.get(&color_key(color)) {
            color.clone_from(target);
        }
    };
    let remap_optional = |color: &mut Option<String>| {
        if let Some(color) = color {
            remap(color);
        }
    };
    let restyle_text = |text: &mut crate::PlotterText| {
        remap(&mut text.color);
        if let Some(face) = font_face {
            face.clone_into(&mut text.font_face);
        }
    };
    for record in &mut document.records {
        for operation in record_operations_mut(record) {
            match operation {
                SchematicPlotOperation::Plotter(operation) => match operation {
                    PlotterOperation::ArcThreePoint(row) => {
                        remap_optional(&mut row.stroke_color);
                        remap_optional(&mut row.fill_color);
                    }
                    PlotterOperation::Circle(row) => {
                        remap_optional(&mut row.stroke_color);
                        remap_optional(&mut row.fill_color);
                    }
                    PlotterOperation::Rect(row) => {
                        remap_optional(&mut row.stroke_color);
                        remap_optional(&mut row.fill_color);
                    }
                    PlotterOperation::PlotPoly(row) => {
                        remap_optional(&mut row.stroke_color);
                        remap_optional(&mut row.fill_color);
                    }
                    PlotterOperation::BezierCurve(row) => remap_optional(&mut row.stroke_color),
                    PlotterOperation::Text(row) => restyle_text(row),
                    // Plain segments and pad flashes carry no colour of their own.
                    PlotterOperation::ThickSegment(_)
                    | PlotterOperation::FlashPadCircle(_)
                    | PlotterOperation::FlashPadOval(_)
                    | PlotterOperation::FlashPadRect(_)
                    | PlotterOperation::FlashPadRoundRect(_)
                    | PlotterOperation::FlashPadCustom(_)
                    | PlotterOperation::FlashPadTrapez(_) => {}
                },
                SchematicPlotOperation::PlotImage(row) => remap_optional(&mut row.stroke_color),
                SchematicPlotOperation::Text(row) => restyle_text(&mut row.text),
                SchematicPlotOperation::StyledThickSegment(row) => remap(&mut row.stroke_color),
                SchematicPlotOperation::StartSymbolPinBlock(_)
                | SchematicPlotOperation::StartSheetPinBlock(_)
                | SchematicPlotOperation::EndBlock => {}
            }
        }
    }
}

fn record_operations_mut(record: &mut SchematicPlotRecord) -> &mut Vec<SchematicPlotOperation> {
    match record {
        SchematicPlotRecord::SheetHeader(row) => &mut row.operations,
        SchematicPlotRecord::Connectivity(row) => &mut row.operations,
        SchematicPlotRecord::Annotation(row) => &mut row.operations,
        SchematicPlotRecord::Graphic(row) => &mut row.operations,
        SchematicPlotRecord::RuleArea(row) => &mut row.operations,
        SchematicPlotRecord::Image(row) => &mut row.operations,
        SchematicPlotRecord::Table(row) => &mut row.operations,
        SchematicPlotRecord::SymbolInstance(row) => &mut row.operations,
        SchematicPlotRecord::SymbolOverplot(row) => &mut row.operations,
        SchematicPlotRecord::Sheet(row) => &mut row.operations,
    }
}

fn owned_input(
    index: &SchematicBundleIndex,
    definition: &crate::SchematicDefinition,
    occurrence: usize,
) -> Result<OwnedPlotInput, SourceBundleError> {
    let mut symbols = Vec::new();
    for effective in index.effective_symbols(occurrence, None)? {
        let placed = &definition.symbols[effective.symbol_index];
        let library_index = definition
            .library_symbol_for_placement(placed)
            .and_then(|library| {
                definition
                    .library_symbols
                    .iter()
                    .position(|row| std::ptr::eq(row, library))
            });
        let pin_library_index = definition
            .library_pin_symbol_for_placement(placed)
            .and_then(|library| {
                definition
                    .library_symbols
                    .iter()
                    .position(|row| std::ptr::eq(row, library))
            });
        symbols.push(OwnedPlotSymbol {
            effective,
            library_index,
            pin_library_index,
        });
    }
    let page_dnp = index
        .occurrence(occurrence)
        .ok_or_else(|| failure("owned page occurrence is absent"))?
        .effective_dnp;
    Ok(OwnedPlotInput {
        symbols,
        page_dnp,
        subparts: index.subpart_settings(),
        removed_sheets: index.removed_sheets(&definition.source_path).collect(),
    })
}

fn coverage(issues: &mut Vec<KiCadCompilationIssue>, occurrence_index: usize, reason: &str) {
    issues.push(KiCadCompilationIssue {
        area: KiCadCompilationIssueArea::Sources,
        occurrence_index: Some(occurrence_index),
        reason: reason.to_owned(),
    });
}

fn finalize_sources(
    owner: &KiCadSchematicCompilation,
    definition: &crate::SchematicDefinition,
    occurrence: usize,
    document: &SchematicPlotDocument,
    captured: Vec<NativePlotBinding>,
    issues: &mut Vec<KiCadCompilationIssue>,
) -> Result<(Vec<KiCadPlotSourceBinding>, Vec<KiCadPlotTextSource>), SourceBundleError> {
    let contacts = owner
        .bindings
        .contacts
        .iter()
        .filter_map(|row| match &row.source {
            KiCadContactSource::Pin {
                symbol,
                pin_number,
                source_pin_uuid,
            } if symbol.occurrence_index == occurrence => Some((
                symbol.symbol_index,
                pin_number.as_str(),
                source_pin_uuid.as_deref(),
            )),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let mut result = Vec::new();
    let mut text_sources = Vec::new();
    for row in captured {
        let record = document
            .records
            .get(row.record_index)
            .ok_or_else(|| failure("captured plot record is absent"))?;
        validate_block(record, row.block)?;
        if let NativePlotSource::Property {
            symbol_index,
            operation_index,
            name,
            whole_value,
        } = &row.source
        {
            definition
                .symbols
                .get(*symbol_index)
                .ok_or_else(|| failure("captured text symbol is absent"))?;
            let operations = match record {
                SchematicPlotRecord::SymbolInstance(row) => &row.operations,
                SchematicPlotRecord::SymbolOverplot(row) => &row.operations,
                _ => return Err(failure("captured property belongs to a non-symbol record")),
            };
            if operations.get(*operation_index).is_none() {
                return Err(failure("captured property operation is absent"));
            }
            text_sources.push(KiCadPlotTextSource {
                record_index: row.record_index,
                operation_index: *operation_index,
                symbol: KiCadSymbolOccurrence {
                    occurrence_index: occurrence,
                    symbol_index: *symbol_index,
                },
                parameter_name: name.clone(),
                whole_value: *whole_value,
            });
            continue;
        }
        let sources = resolve_sources(
            definition,
            occurrence,
            &row.source,
            &contacts,
            &definition.source_path,
            issues,
        )?;
        for source in sources {
            result.push(KiCadPlotSourceBinding {
                record_index: row.record_index,
                block: row
                    .block
                    .map(
                        |(start_operation_index, end_operation_index)| KiCadPlotBlockRange {
                            start_operation_index,
                            end_operation_index,
                        },
                    ),
                source,
            });
        }
    }
    Ok((result, text_sources))
}

fn resolve_sources(
    definition: &crate::SchematicDefinition,
    occurrence: usize,
    source: &NativePlotSource,
    contacts: &HashSet<(usize, &str, Option<&str>)>,
    source_path: &str,
    issues: &mut Vec<KiCadCompilationIssue>,
) -> Result<Vec<KiCadPageSource>, SourceBundleError> {
    let field = match source {
        NativePlotSource::Property { .. } => {
            return Err(failure("text source cannot be used as electrical evidence"));
        }
        NativePlotSource::Symbol(symbol_index) => {
            definition
                .symbols
                .get(*symbol_index)
                .ok_or_else(|| failure("captured symbol source is absent"))?;
            return Ok(vec![KiCadPageSource::Symbol(KiCadSymbolOccurrence {
                occurrence_index: occurrence,
                symbol_index: *symbol_index,
            })]);
        }
        NativePlotSource::Wire(wire_index) => {
            definition
                .wires
                .get(*wire_index)
                .ok_or_else(|| failure("captured wire source is absent"))?;
            return Ok(vec![KiCadPageSource::Wire {
                wire_index: *wire_index,
            }]);
        }
        NativePlotSource::Pin {
            symbol_index,
            number,
            source_pin_uuid,
        } => {
            return resolve_pin_sources(
                occurrence,
                (*symbol_index, number, source_pin_uuid.as_deref()),
                contacts,
                source_path,
                issues,
            );
        }
        NativePlotSource::Label { kind, scope_index } => {
            let scope = match kind {
                crate::SchematicAnnotationRecordKind::Label => crate::SchematicLabelScope::Local,
                crate::SchematicAnnotationRecordKind::GlobalLabel => {
                    crate::SchematicLabelScope::Global
                }
                crate::SchematicAnnotationRecordKind::HierarchicalLabel => {
                    crate::SchematicLabelScope::Hierarchical
                }
                _ => return Err(failure("unsupported captured label family")),
            };
            let label_index = definition
                .labels
                .iter()
                .enumerate()
                .filter(|(_, row)| row.scope == scope)
                .nth(*scope_index)
                .map(|(index, _)| index)
                .ok_or_else(|| failure("captured label source is absent"))?;
            KiCadNamingField::LabelText {
                source_path: definition.source_path.clone(),
                label_index,
            }
        }
        NativePlotSource::SheetPin {
            sheet_index,
            pin_index,
        } => {
            definition
                .sheets
                .get(*sheet_index)
                .and_then(|row| row.pins.get(*pin_index))
                .ok_or_else(|| failure("captured sheet pin source is absent"))?;
            KiCadNamingField::SheetPinName {
                source_path: definition.source_path.clone(),
                sheet_index: *sheet_index,
                pin_index: *pin_index,
            }
        }
    };
    Ok(vec![KiCadPageSource::Contact(
        KiCadContactSource::NamingField {
            occurrence_index: occurrence,
            field,
        },
    )])
}

fn resolve_pin_sources(
    occurrence: usize,
    pin: (usize, &str, Option<&str>),
    contacts: &HashSet<(usize, &str, Option<&str>)>,
    source_path: &str,
    issues: &mut Vec<KiCadCompilationIssue>,
) -> Result<Vec<KiCadPageSource>, SourceBundleError> {
    let (symbol_index, raw_number, source_pin_uuid) = pin;
    let numbers =
        crate::schematic_connectivity::stacked_pins::expand_stacked_pin(raw_number, source_path)?;
    let mut result = Vec::new();
    for number in numbers {
        let number = if number == "~" { String::new() } else { number };
        if contacts.contains(&(symbol_index, number.as_str(), source_pin_uuid)) {
            result.push(KiCadPageSource::Contact(KiCadContactSource::Pin {
                symbol: KiCadSymbolOccurrence {
                    occurrence_index: occurrence,
                    symbol_index,
                },
                pin_number: number,
                source_pin_uuid: source_pin_uuid.map(str::to_owned),
            }));
        } else {
            let reason = format!(
                "Drawn symbol {symbol_index} pin member {number:?} has no exact selectable compiled contact with its native source evidence; no electrical association is asserted for that member"
            );
            coverage(issues, occurrence, &reason);
        }
    }
    Ok(result)
}

fn validate_block(
    record: &SchematicPlotRecord,
    block: Option<(usize, usize)>,
) -> Result<(), SourceBundleError> {
    let Some((start, end)) = block else {
        return Ok(());
    };
    let operations = match record {
        SchematicPlotRecord::SymbolInstance(row) => &row.operations,
        SchematicPlotRecord::SymbolOverplot(row) => &row.operations,
        SchematicPlotRecord::Sheet(row) => &row.operations,
        _ => {
            return Err(failure(
                "captured block belongs to an invalid record family",
            ));
        }
    };
    let selected = operations
        .get(start..=end)
        .ok_or_else(|| failure("captured block positions are outside the actual record"))?;
    let mut depth = 0usize;
    for (index, operation) in selected.iter().enumerate() {
        match operation {
            SchematicPlotOperation::StartSymbolPinBlock(_)
            | SchematicPlotOperation::StartSheetPinBlock(_) => depth += 1,
            SchematicPlotOperation::EndBlock => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| failure("captured plot block closes before its start"))?;
                if depth == 0 && index + 1 != selected.len() {
                    return Err(failure("captured plot block ends after its matching close"));
                }
            }
            _ if index == 0 => {
                return Err(failure(
                    "captured plot block does not begin at a StartBlock",
                ));
            }
            _ => {}
        }
    }
    if depth != 0 || !matches!(selected.last(), Some(SchematicPlotOperation::EndBlock)) {
        return Err(failure("captured plot block is unbalanced"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_admitted_member_evidence_preserves_match_and_reports_unmatched_member() {
        // Synthetic validation-seam evidence: the current compiler normally
        // gives every expansion the raw compound pin's UUID. This mixed set
        // explicitly tests refusal to silently omit a differently owned member;
        // it does not claim the source compiler produces this situation.
        let (_, definition) = crate::SchematicDocument::parse_named_with_definition(
            "root.kicad_sch",
            "(kicad_sch (uuid root) (symbol (uuid u1)))".to_owned(),
        )
        .unwrap();
        let source = NativePlotSource::Pin {
            symbol_index: 0,
            number: "[1-2]".to_owned(),
            source_pin_uuid: None,
        };
        let contacts = [(0, "1", Some("pin1")), (0, "2", None)]
            .into_iter()
            .collect();
        let mut issues = Vec::new();
        let result = resolve_sources(
            &definition,
            1,
            &source,
            &contacts,
            &definition.source_path,
            &mut issues,
        )
        .unwrap();
        assert_eq!(result.len(), 1);
        assert!(
            matches!(&result[0],KiCadPageSource::Contact(KiCadContactSource::Pin {pin_number,..}) if pin_number == "2")
        );
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].occurrence_index, Some(1));
        assert!(issues[0].reason.contains("pin member \"1\""));
    }
}
