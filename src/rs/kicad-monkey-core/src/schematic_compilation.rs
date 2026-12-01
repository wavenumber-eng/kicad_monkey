//! Immutable base compilation with exact provider/source joins; not a wire format.

use crate::compiled_schematic_graph::{build_graph_from_compiled, empty_graph};
use crate::schematic_design::{SchematicCompiledDesign, build_schematic_compiled_design};
use crate::{
    KiCadDiagnostic, KiCadDiagnosticCode, KiCadNetlistComponent, ProjectDocument, ProjectView,
    SchematicBundleIndex, SchematicDesignNetMember, SchematicDriverPriority, SchematicOccurrence,
    SchematicPlacedSymbol, SchematicScalarDesignNetlist, SchematicWireDriverKind,
    SchematicWireSubgraph, SourceBundle, SourceBundleError, SourceBundleErrorKind,
};
use kicad_monkey_contracts::generated::compiled_schematic_graph::CompiledSchematicGraphA0;

mod bindings;
mod page_plot;
mod source_fields;
pub use page_plot::{
    KiCadCompiledPagePlot, KiCadDnpPresentation, KiCadPagePlotError, KiCadPagePlotOptions,
    KiCadPageSource, KiCadPlotBlockRange, KiCadPlotSourceBinding, KiCadPlotTextSource,
};

/// Indices address only this compilation's retained index, not persistent model IDs.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct KiCadSymbolOccurrence {
    pub occurrence_index: usize,
    pub symbol_index: usize,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct KiCadPhysicalPinIndex {
    pub component_index: usize,
    pub pin_index: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadPhysicalPin {
    pub number: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadCompiledComponent {
    /// String fields use the existing provider materializer/merge policy. Use
    /// fields for component parameters; properties also contains export synthesis.
    pub facts: KiCadNetlistComponent,
    pub sources: Vec<KiCadSymbolOccurrence>,
    pub pins: Vec<KiCadPhysicalPin>,
}

/// Selected schematic assembly facts in the unchanged physical component order.
/// Blocking source diagnostics keep facts unavailable; no PCB acquisition or
/// alternate electrical compilation is implied by an assembly selection.
#[derive(Clone, Debug)]
pub struct KiCadSchematicVariant {
    pub components: Option<Vec<KiCadNetlistComponent>>,
    pub diagnostics: Vec<crate::KiCadVariantDiagnostic>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum KiCadNamingField {
    LabelText {
        source_path: String,
        label_index: usize,
    },
    SheetPinName {
        source_path: String,
        sheet_index: usize,
        pin_index: usize,
    },
    SymbolProperty {
        source_path: String,
        symbol_index: usize,
        property_index: usize,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KiCadNamingFieldView<'a> {
    pub document_path: &'a str,
    pub object_uuid: &'a str,
    pub owner_uuid: Option<&'a str>,
    pub field_name: &'a str,
    pub raw_value: &'a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KiCadContactSource {
    Pin {
        symbol: KiCadSymbolOccurrence,
        pin_number: String,
        source_pin_uuid: Option<String>,
    },
    NamingField {
        occurrence_index: usize,
        field: KiCadNamingField,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadPageBinding {
    pub graph_page_index: usize,
    pub occurrence_index: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadBodyBinding {
    pub graph_component_index: usize,
    pub source: KiCadSymbolOccurrence,
    pub component_index: Option<usize>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadContactBinding {
    pub graph_terminal_index: usize,
    pub source: KiCadContactSource,
    pub physical_pin: Option<KiCadPhysicalPinIndex>,
    pub no_connect: Option<bool>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadScalarTerminalBinding {
    pub net_index: usize,
    pub terminal_index: usize,
    pub physical_pin: KiCadPhysicalPinIndex,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadIslandBinding {
    pub graph_local_net_index: usize,
    pub member: SchematicDesignNetMember,
    pub net_index: Option<usize>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadWireBinding {
    pub member: SchematicDesignNetMember,
    pub wire_index: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadNamingContribution {
    pub member: SchematicDesignNetMember,
    pub field: Option<KiCadNamingField>,
    pub effective_text: String,
    pub kind: SchematicWireDriverKind,
    pub priority: SchematicDriverPriority,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadNetNaming {
    pub net_index: usize,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KiCadCompilationBindings {
    pub pages: Vec<KiCadPageBinding>,
    pub bodies: Vec<KiCadBodyBinding>,
    pub contacts: Vec<KiCadContactBinding>,
    pub scalar_terminals: Vec<KiCadScalarTerminalBinding>,
    pub islands: Vec<KiCadIslandBinding>,
    pub wires: Vec<KiCadWireBinding>,
    pub naming_contributions: Vec<KiCadNamingContribution>,
    pub net_naming: Vec<KiCadNetNaming>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KiCadCompilationIssueArea {
    Components,
    Terminals,
    Sources,
    NetClasses,
    Variants,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadCompilationIssue {
    pub area: KiCadCompilationIssueArea,
    pub occurrence_index: Option<usize>,
    pub reason: String,
}

#[derive(Debug)]
pub struct KiCadSchematicCompilation {
    bundle: SourceBundle,
    index: SchematicBundleIndex,
    project: Option<ProjectDocument>,
    compiled: SchematicCompiledDesign,
    graph: CompiledSchematicGraphA0,
    components: Vec<KiCadCompiledComponent>,
    bindings: KiCadCompilationBindings,
    issues: Vec<KiCadCompilationIssue>,
    diagnostics: Vec<KiCadDiagnostic>,
}

impl KiCadSchematicCompilation {
    pub fn build(bundle: SourceBundle) -> Result<Self, SourceBundleError> {
        let index = SchematicBundleIndex::build(&bundle)?;
        let mut diagnostics = index.diagnostics();
        let project = project_or_defaults(&bundle, &index, &mut diagnostics);
        let project_view = project.as_ref().map(ProjectDocument::view);
        let parts = build_schematic_compiled_design(&index, 1, index.subpart_settings())
            .and_then(|compiled| {
                diagnostics.extend(compiled.alias_cycle_diagnostics(&index));
                CompiledParts::build(&index, compiled, project_view)
            })
            .unwrap_or_else(|error| {
                diagnostics.push(connectivity_not_compiled(&index, &error));
                CompiledParts::unconnected(&index, project_view, &mut diagnostics)
            });
        diagnostics.extend(parts.diagnostics);
        Ok(Self {
            bundle,
            index,
            project,
            compiled: parts.compiled,
            graph: parts.graph,
            components: parts.components,
            bindings: parts.bindings,
            issues: parts.issues,
            diagnostics: crate::sorted_diagnostics(diagnostics),
        })
    }

    /// Everything the compilation drew or compiled by a repair instead of
    /// stopping, in the stable shared order. Page diagnostics are a subset.
    pub fn diagnostics(&self) -> &[KiCadDiagnostic] {
        &self.diagnostics
    }

    pub fn bundle(&self) -> &SourceBundle {
        &self.bundle
    }
    pub fn index(&self) -> &SchematicBundleIndex {
        &self.index
    }
    pub fn project(&self) -> Option<ProjectView<'_>> {
        self.project.as_ref().map(ProjectDocument::view)
    }
    pub fn scalar(&self) -> &SchematicScalarDesignNetlist {
        &self.compiled.netlist
    }
    pub fn graph(&self) -> &CompiledSchematicGraphA0 {
        &self.graph
    }
    pub fn components(&self) -> &[KiCadCompiledComponent] {
        &self.components
    }
    /// Resolve one exact catalogued variant using retained source evidence and
    /// the native materializer. Result indices address self.components().
    pub fn variant_components(
        &self,
        name: &str,
    ) -> Result<KiCadSchematicVariant, SourceBundleError> {
        let project = self
            .project()
            .ok_or_else(|| failure("variant requires a retained project"))?;
        let catalog = project
            .variants()
            .map_err(|error| failure(&format!("variant catalog: {error}")))?;
        if catalog
            .iter()
            .filter(|variant| variant.name == name)
            .count()
            != 1
        {
            return Err(failure("variant requires one exact catalog entry"));
        }
        let (symbols, diagnostics) =
            crate::schematic_bundle::schematic_variant_evidence(&self.index, &self.bundle, name)?;
        let components = if diagnostics.iter().any(|issue| issue.blocking) {
            None
        } else {
            Some(crate::kicad_netlist::materialize_variant_components(
                &self.index,
                Some(project),
                &self.components,
                &symbols,
            )?)
        };
        Ok(KiCadSchematicVariant {
            components,
            diagnostics,
        })
    }
    pub fn bindings(&self) -> &KiCadCompilationBindings {
        &self.bindings
    }
    pub fn issues(&self) -> &[KiCadCompilationIssue] {
        &self.issues
    }

    pub fn symbol(
        &self,
        source: KiCadSymbolOccurrence,
    ) -> Result<(&SchematicOccurrence, &SchematicPlacedSymbol), SourceBundleError> {
        source_fields::symbol(&self.index, source)
    }
    pub fn subgraph(
        &self,
        member: SchematicDesignNetMember,
    ) -> Result<&SchematicWireSubgraph, SourceBundleError> {
        member
            .occurrence_index
            .checked_sub(1)
            .and_then(|position| self.compiled.occurrences.get(position))
            .filter(|row| row.occurrence_index == member.occurrence_index)
            .and_then(|row| row.subgraphs.get(member.subgraph_index))
            .ok_or_else(|| failure("compiled subgraph selector is out of range"))
    }
    pub fn naming_field(
        &self,
        field: &KiCadNamingField,
    ) -> Result<KiCadNamingFieldView<'_>, SourceBundleError> {
        source_fields::naming_field(&self.index, field)
    }
}

/// What compiling the design's connectivity, components and bindings yields.
struct CompiledParts {
    compiled: SchematicCompiledDesign,
    graph: CompiledSchematicGraphA0,
    components: Vec<KiCadCompiledComponent>,
    bindings: KiCadCompilationBindings,
    issues: Vec<KiCadCompilationIssue>,
    diagnostics: Vec<KiCadDiagnostic>,
}

impl CompiledParts {
    fn build(
        index: &SchematicBundleIndex,
        compiled: SchematicCompiledDesign,
        project: Option<ProjectView<'_>>,
    ) -> Result<Self, SourceBundleError> {
        let (graph, mut bindings, mut diagnostics) = build_graph_from_compiled(index, &compiled)?;
        let mut issues = Vec::new();
        let components = crate::kicad_netlist::build_complete_components(
            index,
            &compiled,
            project,
            &mut issues,
            &mut diagnostics,
        )?;
        bindings::complete_bindings(
            index,
            &compiled,
            &graph,
            &components,
            &mut bindings,
            &mut issues,
        )?;
        Ok(Self {
            compiled,
            graph,
            components,
            bindings,
            issues,
            diagnostics,
        })
    }

    /// The pages, hierarchy and components with no connectivity. When even that
    /// structure does not compile, its error is reported and the parts keep no
    /// graph, components or bindings. Pages plot from the index either way.
    fn unconnected(
        index: &SchematicBundleIndex,
        project: Option<ProjectView<'_>>,
        diagnostics: &mut Vec<KiCadDiagnostic>,
    ) -> Self {
        Self::build(index, SchematicCompiledDesign::unconnected(index), project).unwrap_or_else(
            |error| {
                diagnostics.push(structure_not_compiled(index, &error));
                Self {
                    compiled: SchematicCompiledDesign::unconnected(index),
                    graph: empty_graph(),
                    components: Vec::new(),
                    bindings: KiCadCompilationBindings::default(),
                    issues: Vec::new(),
                    diagnostics: Vec::new(),
                }
            },
        )
    }
}

fn connectivity_not_compiled(
    index: &SchematicBundleIndex,
    error: &SourceBundleError,
) -> KiCadDiagnostic {
    let root = index
        .occurrences()
        .next()
        .map(|occurrence| occurrence.source_path.clone())
        .unwrap_or_default();
    KiCadDiagnostic::new(
        KiCadDiagnosticCode::ConnectivityNotCompiled,
        error.source_path.clone().unwrap_or(root),
        "schematic",
        None,
        format!(
            "connectivity was not compiled ({}); pages are drawn without nets",
            error.message
        ),
    )
}

/// The second `connectivity_not_compiled` row: the structure without nets did
/// not compile either, so components and the compiled graph are left out too.
fn structure_not_compiled(
    index: &SchematicBundleIndex,
    error: &SourceBundleError,
) -> KiCadDiagnostic {
    let mut diagnostic = connectivity_not_compiled(index, error);
    diagnostic.message = format!(
        "the pages, hierarchy and components without nets were not compiled either ({}); \
         components and the compiled graph are left out, and pages are drawn without them",
        error.message
    );
    diagnostic
}

/// Parse the project; an unreadable project leaves its settings out, and the
/// schematic compiles with KiCad's defaults.
fn project_or_defaults(
    bundle: &SourceBundle,
    index: &SchematicBundleIndex,
    diagnostics: &mut Vec<KiCadDiagnostic>,
) -> Option<ProjectDocument> {
    let source = bundle.project()?;
    match ProjectDocument::from_reader(source.bytes()) {
        Ok(project) => Some(project),
        Err(error) => {
            let reported = index
                .diagnostics()
                .iter()
                .any(|row| row.code == KiCadDiagnosticCode::ProjectUnreadable);
            if !reported {
                diagnostics.push(KiCadDiagnostic::new(
                    KiCadDiagnosticCode::ProjectUnreadable,
                    source.path(),
                    "project",
                    None,
                    format!("project file could not be read ({error}); its settings are left out"),
                ));
            }
            None
        }
    }
}

pub(crate) fn failure(message: &str) -> SourceBundleError {
    SourceBundleError::new(SourceBundleErrorKind::Schematic, None, message)
}
pub(crate) use source_fields::{label_field, power_field};

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    const ROOT: &str = r#"(kicad_sch (uuid root)
      (lib_symbols (symbol "Demo:One" (symbol "Demo:One_1_1"
        (pin passive line (at 0 0 0) (name "P") (number "1")))))
      (symbol (lib_id "Demo:One") (at 0 0 0) (uuid r1) (unit 1)
        (property "Reference" "R1") (property "Value" "One") (pin "1" (uuid r1-pin)))
      (wire (pts (xy 0 0) (xy 20 0)) (uuid w)))"#;

    fn bundle() -> SourceBundle {
        let manifest = serde_json::from_value(json!({
            "type": "kicad_monkey.source_bundle_manifest",
            "schema": "kicad_monkey.source_bundle_manifest.a0",
            "version": "a0",
            "root_schematic_path": "root.kicad_sch",
            "sources": [{"path": "root.kicad_sch", "kind": "schematic", "slot": 0,
                "source_bytes": ROOT.len().to_string()}],
        }))
        .unwrap();
        SourceBundle::from_manifest(manifest, vec![ROOT.as_bytes().to_vec()]).unwrap()
    }

    /// A project file nested past `PROJECT_MAX_JSON_DEPTH` is unreadable: one
    /// error row names the file, and the schematic compiles without it.
    #[test]
    fn over_deep_project_is_one_row_naming_the_file() {
        let depth = crate::project::PROJECT_MAX_JSON_DEPTH + 88;
        let project = format!("{}0{}", "{\"a\":".repeat(depth), "}".repeat(depth));
        let manifest = serde_json::from_value(json!({
            "type": "kicad_monkey.source_bundle_manifest",
            "schema": "kicad_monkey.source_bundle_manifest.a0",
            "version": "a0",
            "root_schematic_path": "root.kicad_sch",
            "project_path": "root.kicad_pro",
            "sources": [
                {"path": "root.kicad_pro", "kind": "project", "slot": 0,
                    "source_bytes": project.len().to_string()},
                {"path": "root.kicad_sch", "kind": "schematic", "slot": 1,
                    "source_bytes": ROOT.len().to_string()},
            ],
        }))
        .unwrap();
        let bundle = SourceBundle::from_manifest(
            manifest,
            vec![project.into_bytes(), ROOT.as_bytes().to_vec()],
        )
        .expect("the bundle keeps an unreadable project");
        let compilation = KiCadSchematicCompilation::build(bundle)
            .expect("the schematic compiles without its project");
        let rows = compilation
            .diagnostics()
            .iter()
            .filter(|row| row.code == KiCadDiagnosticCode::ProjectUnreadable)
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source_path, "root.kicad_pro");
        assert_eq!(rows[0].severity(), crate::KiCadDiagnosticSeverity::Error);
        assert!(
            rows[0].message.contains("stack-safety"),
            "{}",
            rows[0].message
        );
        assert_eq!(compilation.index().occurrences().len(), 1);
    }

    /// When connectivity does not compile, the compilation keeps its pages,
    /// hierarchy and components without nets, and reports one error that is
    /// not a drawing diagnostic. Real inputs still reach this path: a symbol
    /// whose pins share a number on different nets, which the compiled graph
    /// refuses (the Rust-only known limit in
    /// `docs/design/native-retained-schematic-compilation.md`).
    #[test]
    fn unconnected_parts_keep_pages_and_components_without_nets() {
        let bundle = bundle();
        let index = SchematicBundleIndex::build(&bundle).unwrap();
        let mut diagnostics = Vec::new();
        let parts = CompiledParts::unconnected(&index, None, &mut diagnostics);
        assert!(diagnostics.is_empty());
        assert!(parts.compiled.netlist.nets.is_empty());
        assert!(parts.graph.local_net_occurrences.is_empty());
        assert_eq!(parts.graph.page_occurrences.len(), 1);
        assert_eq!(parts.components.len(), 1);
        let diagnostic = connectivity_not_compiled(&index, &failure("refused"));
        assert_eq!(
            diagnostic.code,
            KiCadDiagnosticCode::ConnectivityNotCompiled
        );
        assert_eq!(diagnostic.severity(), crate::KiCadDiagnosticSeverity::Error);
        assert_eq!(diagnostic.source_path, "root.kicad_sch");
        assert!(diagnostic.message.contains("refused"));
        assert!(!diagnostic.code.concerns_drawing());
        // When the structure without nets does not compile either, that error
        // is a second row instead of being discarded.
        let structure = structure_not_compiled(&index, &failure("refused again"));
        assert_eq!(structure.code, KiCadDiagnosticCode::ConnectivityNotCompiled);
        assert!(
            structure
                .message
                .contains("were not compiled either (refused again)"),
            "{}",
            structure.message
        );
    }
}
