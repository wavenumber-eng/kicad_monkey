use crate::{
    KiCadNetlist, KiCadNetlistJsonMetadata, PcbView, ProjectDocument, ProjectView,
    SchematicBundleIndex, SourceBundle, SourceBundleError, SourceBundleErrorKind,
    build_compiled_schematic_graph, build_kicad_netlist, build_kicad_netlist_json,
};
use kicad_monkey_contracts::generated::compiled_schematic_graph::CompiledSchematicGraphA0;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, Write};

mod components;
mod hierarchy;
mod indexes;
mod pnp;
mod resource;
mod schematic_instances;
mod variants;

pub use schematic_instances::KiCadSchematicInstance;

pub const KICAD_DESIGN_JSON_SCHEMA: &str = "kicad_monkey.design.a0";
pub const KICAD_DESIGN_JSON_GENERATOR: &str = "kicad_monkey";

#[derive(Debug)]
pub struct KiCadDesignFacts<'index> {
    index: &'index SchematicBundleIndex,
    project: Option<ProjectDocument>,
    graph: CompiledSchematicGraphA0,
    netlist: KiCadNetlist,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KiCadDesignFactsBuildProfile {
    pub project_parse_ns: u64,
    pub compiled_graph_ns: u64,
    pub netlist_ns: u64,
}

impl KiCadDesignFacts<'_> {
    pub fn project(&self) -> Option<ProjectView<'_>> {
        self.project.as_ref().map(ProjectDocument::view)
    }

    pub fn graph(&self) -> &CompiledSchematicGraphA0 {
        &self.graph
    }

    pub fn netlist(&self) -> &KiCadNetlist {
        &self.netlist
    }

    pub fn into_parts(self) -> (CompiledSchematicGraphA0, KiCadNetlist) {
        (self.graph, self.netlist)
    }

    pub fn schematic_instances(&self) -> Result<Vec<KiCadSchematicInstance>, KiCadDesignJsonError> {
        schematic_instances::schematic_instances(self)
    }
}

pub fn build_kicad_design_facts<'index>(
    index: &'index SchematicBundleIndex,
    bundle: &SourceBundle,
) -> Result<KiCadDesignFacts<'index>, SourceBundleError> {
    build_kicad_design_facts_internal(index, bundle, false).map(|(facts, _profile)| facts)
}

pub fn build_kicad_design_facts_profiled<'index>(
    index: &'index SchematicBundleIndex,
    bundle: &SourceBundle,
) -> Result<(KiCadDesignFacts<'index>, KiCadDesignFactsBuildProfile), SourceBundleError> {
    build_kicad_design_facts_internal(index, bundle, true)
}

fn build_kicad_design_facts_internal<'index>(
    index: &'index SchematicBundleIndex,
    bundle: &SourceBundle,
    profile: bool,
) -> Result<(KiCadDesignFacts<'index>, KiCadDesignFactsBuildProfile), SourceBundleError> {
    if !index.bundle_belongs_to(bundle) {
        return Err(SourceBundleError::new(
            SourceBundleErrorKind::Contract,
            None,
            "project source does not belong to the schematic index",
        ));
    }
    let project_started = profile.then(std::time::Instant::now);
    let project = bundle
        .project()
        .map(|source| ProjectDocument::from_reader(source.bytes()))
        .transpose()
        .map_err(|error| {
            SourceBundleError::new(
                SourceBundleErrorKind::Project,
                bundle.project_path(),
                format!("project document is invalid: {error}"),
            )
        })?;
    let project_parse_ns = elapsed_ns(project_started);
    let project_view = project.as_ref().map(ProjectDocument::view);
    let ((graph, compiled_graph_ns), (netlist, netlist_ns)) = crate::parallel::join(
        || {
            let started = profile.then(std::time::Instant::now);
            let graph = build_compiled_schematic_graph(index);
            (graph, elapsed_ns(started))
        },
        || {
            let started = profile.then(std::time::Instant::now);
            let netlist = build_kicad_netlist(index, project_view);
            (netlist, elapsed_ns(started))
        },
    );
    let graph = graph?;
    let netlist = netlist?;
    Ok((
        KiCadDesignFacts {
            index,
            project,
            graph,
            netlist,
        },
        KiCadDesignFactsBuildProfile {
            project_parse_ns,
            compiled_graph_ns,
            netlist_ns,
        },
    ))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KiCadDesignJsonBuildProfile {
    pub binding_and_preflight_ns: u64,
    pub netlist_json_ns: u64,
    pub project_variants_options_ns: u64,
    pub sheets_ns: u64,
    pub components_ns: u64,
    pub hierarchy_and_nets_ns: u64,
    pub compiled_graph_value_ns: u64,
    pub pnp_ns: u64,
    pub classes_and_indexes_ns: u64,
    pub output_limit_serialization_ns: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KiCadDesignSourcePath {
    pub filename: String,
    pub path: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KiCadDesignJsonPaths {
    pub project_name: Option<String>,
    pub project_filename: Option<String>,
    pub project_path: Option<String>,
    pub schematic_paths: BTreeMap<String, KiCadDesignSourcePath>,
}

#[derive(Clone, Copy, Debug)]
pub struct KiCadDesignPcb<'a> {
    pub source_filename: &'a str,
    pub view: &'a PcbView<'a>,
}

#[derive(Debug)]
pub struct KiCadDesignJsonError {
    message: String,
}

impl KiCadDesignJsonError {
    fn context(context: &str, error: impl fmt::Display) -> Self {
        Self {
            message: format!("{context}: {error}"),
        }
    }
}

impl fmt::Display for KiCadDesignJsonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for KiCadDesignJsonError {}

fn elapsed_ns(started: Option<std::time::Instant>) -> u64 {
    started.map_or(0, |started| {
        u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
    })
}

impl From<SourceBundleError> for KiCadDesignJsonError {
    fn from(error: SourceBundleError) -> Self {
        Self::context("could not resolve design variant", error)
    }
}

pub fn build_kicad_design_json(
    index: &SchematicBundleIndex,
    facts: &KiCadDesignFacts<'_>,
    paths: &KiCadDesignJsonPaths,
    pcb: Option<KiCadDesignPcb<'_>>,
    include_indexes: bool,
) -> Result<Value, KiCadDesignJsonError> {
    build_kicad_design_json_internal(index, facts, paths, pcb, include_indexes, false)
        .map(|(value, _profile)| value)
}

pub fn build_kicad_design_json_profiled(
    index: &SchematicBundleIndex,
    facts: &KiCadDesignFacts<'_>,
    paths: &KiCadDesignJsonPaths,
    pcb: Option<KiCadDesignPcb<'_>>,
    include_indexes: bool,
) -> Result<(Value, KiCadDesignJsonBuildProfile), KiCadDesignJsonError> {
    build_kicad_design_json_internal(index, facts, paths, pcb, include_indexes, true)
}

struct NonGraphSections {
    project: Value,
    variants: Value,
    options: Value,
    sheets: Value,
    components: Value,
    hierarchy: Value,
    nets: Value,
    pnp: Option<Value>,
    net_classes: Option<(Value, Value)>,
    indexes: Option<Value>,
    netlist_json_ns: u64,
    project_variants_options_ns: u64,
    sheets_ns: u64,
    components_ns: u64,
    hierarchy_and_nets_ns: u64,
    pnp_ns: u64,
    classes_and_indexes_ns: u64,
}

fn build_non_graph_sections(
    index: &SchematicBundleIndex,
    project: Option<ProjectView<'_>>,
    netlist: &KiCadNetlist,
    paths: &KiCadDesignJsonPaths,
    pcb: Option<KiCadDesignPcb<'_>>,
    include_indexes: bool,
    profile: bool,
) -> Result<NonGraphSections, KiCadDesignJsonError> {
    let netlist_json_started = profile.then(std::time::Instant::now);
    let mut netlist_json = build_kicad_netlist_json(netlist, KiCadNetlistJsonMetadata::default());
    let netlist_json_ns = elapsed_ns(netlist_json_started);
    let project_started = profile.then(std::time::Instant::now);
    let project_val = project_json(project, paths)?;
    let variants_val = variants::variants_json(index, project)?;
    let options_val = options_json(project);
    let project_variants_options_ns = elapsed_ns(project_started);
    let sheets_started = profile.then(std::time::Instant::now);
    let sheets_val = hierarchy::sheets_json(index, netlist, paths);
    let sheets_ns = elapsed_ns(sheets_started);
    let components_started = profile.then(std::time::Instant::now);
    let components_val = components::components_json(netlist, &netlist_json);
    let components_ns = elapsed_ns(components_started);
    let hierarchy_started = profile.then(std::time::Instant::now);
    let hierarchy_val = hierarchy::schematic_hierarchy_json(index, paths);
    let nets_val = netlist_json["nets"].take();
    let hierarchy_and_nets_ns = elapsed_ns(hierarchy_started);
    let pnp_started = profile.then(std::time::Instant::now);
    let pnp_val = match pcb {
        Some(pcb) => pnp::pnp_json(pcb, netlist, &netlist_json)?,
        None => None,
    };
    let pnp_ns = elapsed_ns(pnp_started);
    let indexes_started = profile.then(std::time::Instant::now);
    let net_classes = (!netlist.net_classes.is_empty()).then(|| {
        (
            netlist_json["net_classes"].take(),
            indexes::net_name_to_classes(netlist),
        )
    });
    drop(netlist_json);
    let indexes_val = include_indexes.then(|| indexes::indexes_json(netlist));
    let classes_and_indexes_ns = elapsed_ns(indexes_started);
    Ok(NonGraphSections {
        project: project_val,
        variants: variants_val,
        options: options_val,
        sheets: sheets_val,
        components: components_val,
        hierarchy: hierarchy_val,
        nets: nets_val,
        pnp: pnp_val,
        net_classes,
        indexes: indexes_val,
        netlist_json_ns,
        project_variants_options_ns,
        sheets_ns,
        components_ns,
        hierarchy_and_nets_ns,
        pnp_ns,
        classes_and_indexes_ns,
    })
}

fn build_kicad_design_json_internal(
    index: &SchematicBundleIndex,
    facts: &KiCadDesignFacts<'_>,
    paths: &KiCadDesignJsonPaths,
    pcb: Option<KiCadDesignPcb<'_>>,
    include_indexes: bool,
    profile: bool,
) -> Result<(Value, KiCadDesignJsonBuildProfile), KiCadDesignJsonError> {
    let preflight_started = profile.then(std::time::Instant::now);
    validate_facts_binding(index, facts)?;
    let project = facts.project();
    let graph = facts.graph();
    let netlist = facts.netlist();
    resource::preflight_design_json(index, project, netlist, graph, paths, pcb, include_indexes)?;
    let binding_and_preflight_ns = elapsed_ns(preflight_started);
    let (sections, (graph_value, compiled_graph_value_ns)) = crate::parallel::join(
        || {
            build_non_graph_sections(
                index,
                project,
                netlist,
                paths,
                pcb,
                include_indexes,
                profile,
            )
        },
        || {
            let graph_started = profile.then(std::time::Instant::now);
            let encoded = serde_json::to_value(graph)
                .map_err(|error| KiCadDesignJsonError::context("could not encode graph", error));
            (encoded, elapsed_ns(graph_started))
        },
    );
    let sections = sections?;
    let graph_val = graph_value?;
    let mut result = serde_json::Map::new();
    result.insert("schema".to_owned(), json!(KICAD_DESIGN_JSON_SCHEMA));
    result.insert("generator".to_owned(), json!(KICAD_DESIGN_JSON_GENERATOR));
    result.insert("project".to_owned(), sections.project);
    result.insert("variants".to_owned(), sections.variants);
    result.insert("options".to_owned(), sections.options);
    result.insert("sheets".to_owned(), sections.sheets);
    result.insert("components".to_owned(), sections.components);
    result.insert("schematic_hierarchy".to_owned(), sections.hierarchy);
    result.insert("nets".to_owned(), sections.nets);
    result.insert("compiled_schematic_graph".to_owned(), graph_val);
    if let Some(payload) = sections.pnp {
        result.insert("pnp".to_owned(), payload);
    }
    if let Some((classes, by_name)) = sections.net_classes {
        result.insert("net_classes".to_owned(), classes);
        result.insert("net_name_to_classes".to_owned(), by_name);
    }
    if let Some(indexes) = sections.indexes {
        result.insert("indexes".to_owned(), indexes);
    }
    let result = Value::Object(result);
    let output_limit_started = profile.then(std::time::Instant::now);
    enforce_output_limit(&result, usize::MAX)?;
    let output_limit_serialization_ns = elapsed_ns(output_limit_started);
    Ok((
        result,
        KiCadDesignJsonBuildProfile {
            binding_and_preflight_ns,
            netlist_json_ns: sections.netlist_json_ns,
            project_variants_options_ns: sections.project_variants_options_ns,
            sheets_ns: sections.sheets_ns,
            components_ns: sections.components_ns,
            hierarchy_and_nets_ns: sections.hierarchy_and_nets_ns,
            compiled_graph_value_ns,
            pnp_ns: sections.pnp_ns,
            classes_and_indexes_ns: sections.classes_and_indexes_ns,
            output_limit_serialization_ns,
        },
    ))
}

fn validate_facts_binding(
    index: &SchematicBundleIndex,
    bound: &KiCadDesignFacts<'_>,
) -> Result<(), KiCadDesignJsonError> {
    if !std::ptr::eq(index, bound.index) {
        return Err(KiCadDesignJsonError::context(
            "compiled schematic graph does not belong to the supplied bundle",
            "graph was built from a different schematic index",
        ));
    }
    Ok(())
}

fn enforce_output_limit(
    value: &Value,
    max_output_bytes: usize,
) -> Result<(), KiCadDesignJsonError> {
    if max_output_bytes == usize::MAX {
        return Ok(());
    }
    let mut writer = LimitedWriter::new(max_output_bytes);
    serde_json::to_writer(&mut writer, value).map_err(|error| {
        KiCadDesignJsonError::context("KiCad design JSON output limit exceeded", error)
    })
}

struct LimitedWriter {
    written: usize,
    limit: usize,
}

impl LimitedWriter {
    const fn new(limit: usize) -> Self {
        Self { written: 0, limit }
    }
}

impl Write for LimitedWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let next = self
            .written
            .checked_add(buffer.len())
            .filter(|next| *next <= self.limit)
            .ok_or_else(|| io::Error::other(format!("output exceeds {} bytes", self.limit)))?;
        self.written = next;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn project_json(
    project: Option<ProjectView<'_>>,
    paths: &KiCadDesignJsonPaths,
) -> Result<Value, KiCadDesignJsonError> {
    let variables = project
        .map(|view| view.text_variables())
        .transpose()
        .map_err(|error| KiCadDesignJsonError::context("could not read text variables", error))?
        .unwrap_or_default()
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    Ok(json!({
        "name": paths.project_name,
        "filename": paths.project_filename,
        "path": paths.project_path,
        "text_variables": variables,
    }))
}

fn options_json(project: Option<ProjectView<'_>>) -> Value {
    let first_id = project.and_then(|view| view.get_path("schematic.subpart_first_id"));
    let separator = project.and_then(|view| view.get_path("schematic.subpart_id_separator"));
    json!({
        "net_identifier_scope": "KICAD_PROJECT",
        "allow_ports_to_name_nets": true,
        "allow_sheet_entries_to_name_nets": true,
        "allow_single_pin_nets": true,
        "append_sheet_numbers_to_local_nets": false,
        "power_port_names_take_priority": true,
        "higher_level_names_take_priority": true,
        "auto_sheet_numbering": true,
        "kicad_schematic_format": "sexpr",
        "kicad_supported_oracle_versions": ["9", "10"],
        "kicad_subpart_first_id": first_id,
        "kicad_subpart_id_separator": separator,
    })
}

#[cfg(test)]
mod tests {
    use super::{LimitedWriter, enforce_output_limit};
    use serde_json::json;
    use std::io::Write;

    #[test]
    fn output_limit_accepts_exact_and_rejects_one_under() {
        let value = json!({"items": [1, 2, 3]});
        let encoded = serde_json::to_vec(&value).unwrap();
        enforce_output_limit(&value, encoded.len()).expect("exact output limit");
        let error = enforce_output_limit(&value, encoded.len() - 1).expect_err("one byte over");
        assert!(error.to_string().contains("output exceeds"));
    }

    #[test]
    fn limited_writer_rejects_counter_overflow() {
        let mut writer = LimitedWriter {
            written: usize::MAX,
            limit: usize::MAX,
        };
        assert!(writer.write(&[0]).is_err());
    }
}
