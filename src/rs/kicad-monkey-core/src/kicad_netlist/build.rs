use super::glob::{GlobPattern, GlobWorkBudget};
use super::merge::merge_component_group;
use super::resource::{
    StringBudget, check_count, ensure_capacity, limit_error, project_error, schematic_error,
};
use super::variables::{ExpansionWorkBudget, VariableResolver};
use super::{
    KiCadDesignSheet, KiCadLibPart, KiCadLibPartPin, KiCadNet, KiCadNetClass, KiCadNetlist,
    KiCadNetlistComponent, KiCadNetlistComponentUnit, KiCadNetlistEndpoint,
    KiCadNetlistGraphicalIds, KiCadNetlistTerminal,
};
use crate::{
    ProjectNetSettings, ProjectView, SchematicBundleIndex, SchematicEffectiveSymbol,
    SchematicLibrarySymbol, SchematicOccurrence, SchematicPlacedSymbol, SourceBundleError,
    build_schematic_scalar_design_nets,
};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

#[path = "build_libparts.rs"]
mod libparts;
use libparts::build_libparts;

pub fn build_kicad_netlist(
    index: &SchematicBundleIndex,
    project: Option<ProjectView<'_>>,
) -> Result<KiCadNetlist, SourceBundleError> {
    let mut budget = StringBudget::new(usize::MAX);
    let mut expansion_work = ExpansionWorkBudget::new(usize::MAX);
    let scalar = build_schematic_scalar_design_nets(index, 1)?;
    let project_settings = project
        .map(|view| view.net_settings())
        .transpose()
        .map_err(project_error)?;
    let project_variables = project
        .map(|view| view.text_variables())
        .transpose()
        .map_err(project_error)?
        .unwrap_or_default();
    let variable_index = project_variable_index(project_variables, &mut expansion_work)?;
    let mut netlist = KiCadNetlist {
        nets: build_nets(index, scalar.nets, project_settings.as_ref(), &mut budget)?,
        components: build_components(index, &variable_index, &mut budget, &mut expansion_work)?,
        libparts: build_libparts(index, &mut budget)?,
        libraries: Vec::new(),
        net_classes: build_net_classes(project_settings.as_ref(), &mut budget)?,
        sheets: build_sheets(index, &mut budget)?,
    };
    // The model is complete before publication. This also catches accidental
    // divergence between nested and aggregate limits during later expansion.
    validate_counts(&netlist)?;
    netlist.nets.shrink_to_fit();
    Ok(netlist)
}

fn build_net_classes(
    settings: Option<&ProjectNetSettings>,
    budget: &mut StringBudget,
) -> Result<Vec<KiCadNetClass>, SourceBundleError> {
    let Some(settings) = settings else {
        return Ok(Vec::new());
    };
    let by_name = settings
        .classes
        .iter()
        .filter(|class| !class.name.is_empty())
        .map(|class| (class.name.as_str(), class))
        .collect::<HashMap<_, _>>();
    let mut classes = Vec::with_capacity(settings.classes.len().saturating_add(1));
    let mut seen = HashSet::with_capacity(settings.classes.len().saturating_add(1));
    for declared in &settings.classes {
        if declared.name.is_empty() || !seen.insert(declared.name.as_str()) {
            continue;
        }
        let class = by_name[declared.name.as_str()];
        budget.reserve_many([class.name.len(), class.description.len()])?;
        classes.push(KiCadNetClass {
            name: class.name.clone(),
            description: class.description.clone(),
        });
    }
    if seen.insert("Default") {
        budget.reserve("Default".len())?;
        classes.push(KiCadNetClass {
            name: "Default".to_owned(),
            description: String::new(),
        });
    }
    Ok(classes)
}

fn project_variable_index(
    variables: Vec<(String, String)>,
    work: &mut ExpansionWorkBudget,
) -> Result<HashMap<String, String>, SourceBundleError> {
    let mut index = HashMap::with_capacity(variables.len());
    for (name, value) in variables {
        index.insert(work.fold(&name)?, value);
    }
    Ok(index)
}

/// Whether a net terminal's symbol is on the board: by its own
/// `(on_board ...)` flag, the gate the components block applies
/// ([`omitted_component`]), and by every placed-sheet ancestor's, as KiCad's
/// `makeListOfNets` asks `SCH_SHEET_PATH::GetExcludedFromBoard`.
fn terminal_on_board(
    index: &SchematicBundleIndex,
    terminal: &crate::SchematicDesignNetTerminal,
) -> bool {
    let Some(occurrence) = index.occurrence(terminal.occurrence_index) else {
        return true;
    };
    occurrence.effective_on_board
        && index
            .definition(&occurrence.source_path)
            .and_then(|definition| definition.symbols.get(terminal.symbol_index))
            .is_none_or(|placed| placed.on_board)
}

fn build_nets(
    index: &SchematicBundleIndex,
    nets: Vec<crate::SchematicDesignNet>,
    settings: Option<&ProjectNetSettings>,
    budget: &mut StringBudget,
) -> Result<Vec<KiCadNet>, SourceBundleError> {
    check_count(nets.len(), usize::MAX, "KiCad netlist net count")?;
    let class_names = settings.map(class_names).unwrap_or_default();
    let exact_classes = settings.map(exact_class_assignments).unwrap_or_default();
    let patterns = settings.map(compile_class_patterns).unwrap_or_default();
    let mut wildcard_work = GlobWorkBudget::new(usize::MAX);
    let mut terminal_count = 0usize;
    let mut result = Vec::with_capacity(nets.len());
    for net in nets {
        terminal_count = terminal_count
            .checked_add(net.terminals.len())
            .ok_or_else(|| limit_error("KiCad netlist terminal count overflows"))?;
        check_count(terminal_count, usize::MAX, "KiCad netlist terminal count")?;
        budget.reserve(net.name.len())?;
        let mut terminals = Vec::with_capacity(net.terminals.len());
        for terminal in net.terminals {
            // KiCad's board netlist lists no pin of an `(on_board no)` symbol
            // or of a symbol on an `(on_board no)` sheet, as its components
            // block lists no such symbol. The pin stays in
            // the design compile, where it joins and names the net; a net
            // left with no other pin is not listed (its code stays unused).
            if !terminal_on_board(index, &terminal) {
                continue;
            }
            budget.reserve_many([
                terminal.designator.len(),
                terminal.pin.len(),
                terminal.pin_name.len(),
                terminal.pin_type.len(),
                terminal.sheet_path.len(),
                terminal.source_pin_id.len(),
                terminal.svg_id.len(),
            ])?;
            terminals.push(KiCadNetlistTerminal {
                designator: terminal.designator,
                pin: terminal.pin,
                pin_name: terminal.pin_name,
                pin_type: terminal.pin_type,
                sheet_path: terminal.sheet_path,
                source_pin_id: terminal.source_pin_id,
                svg_id: terminal.svg_id,
            });
        }
        if terminals.is_empty() {
            continue;
        }
        let net_class = settings
            .map(|_| {
                resolve_class(
                    &net.name,
                    &class_names,
                    &exact_classes,
                    &patterns,
                    &mut wildcard_work,
                )
            })
            .transpose()?
            .unwrap_or_default();
        let driver_kind = net
            .driver_kind
            .map_or_else(String::new, |kind| kind.as_str().to_owned());
        budget.reserve_many([net_class.len(), driver_kind.len()])?;
        result.push(KiCadNet {
            name: net.name,
            code: net.code,
            terminals,
            driver_priority: net.driver_priority as i8,
            driver_kind,
            auto_named: net.auto_named,
            net_class,
            aliases: Vec::new(),
            graphical: KiCadNetlistGraphicalIds {
                wires: net.graphical.wires,
                junctions: net.graphical.junctions,
                labels: net.graphical.labels,
                power_ports: net.graphical.power_ports,
                ports: net.graphical.ports,
                sheet_entries: net.graphical.sheet_entries,
            },
            endpoints: net
                .endpoints
                .into_iter()
                .map(|endpoint| KiCadNetlistEndpoint {
                    endpoint_id: endpoint.endpoint_id,
                    role: endpoint.role,
                    element_id: endpoint.element_id,
                    object_id: endpoint.object_id,
                    name: endpoint.name,
                    source_sheet: endpoint.source_sheet,
                    connection_point: endpoint
                        .connection_point
                        .map(|point| (point.x_iu, point.y_iu)),
                })
                .collect(),
        });
    }
    Ok(result)
}

fn class_names(settings: &ProjectNetSettings) -> HashSet<&str> {
    settings
        .classes
        .iter()
        .filter(|class| !class.name.is_empty())
        .map(|class| class.name.as_str())
        .chain(std::iter::once("Default"))
        .collect()
}

fn exact_class_assignments(settings: &ProjectNetSettings) -> HashMap<&str, &[String]> {
    settings
        .assignments
        .iter()
        .map(|(net, classes)| (net.as_str(), classes.as_slice()))
        .collect()
}

fn compile_class_patterns(settings: &ProjectNetSettings) -> Vec<(GlobPattern, &str)> {
    settings
        .patterns
        .iter()
        .filter(|pattern| !pattern.pattern.is_empty())
        .map(|pattern| {
            (
                GlobPattern::compile(&pattern.pattern),
                pattern.netclass_name.as_str(),
            )
        })
        .collect()
}

fn resolve_class(
    net: &str,
    classes: &HashSet<&str>,
    assignments: &HashMap<&str, &[String]>,
    patterns: &[(GlobPattern, &str)],
    work: &mut GlobWorkBudget,
) -> Result<String, SourceBundleError> {
    if let Some(class) = assignments.get(net).and_then(|assigned| {
        assigned
            .iter()
            .map(String::as_str)
            .find(|class| classes.contains(class))
    }) {
        return Ok(class.to_owned());
    }
    for (pattern, class) in patterns {
        if classes.contains(class) && pattern.matches(net, work)? {
            return Ok((*class).to_owned());
        }
    }
    Ok("Default".to_owned())
}

/// Occurrence scope, reference, and for a single-unit symbol its own source.
/// KiCad's netlist merges symbols by reference only for multi-unit parts;
/// single-unit symbols that share a reference stay separate components
/// (eeschema/netlist_exporters/netlist_exporter_base.cpp:261-267).
type ComponentKey = (String, String, Option<(usize, usize)>);

/// Whether the placed symbol's library part has more than one unit.
fn multi_unit(definition: &crate::SchematicDefinition, placed: &SchematicPlacedSymbol) -> bool {
    definition
        .library_pin_symbol_for_placement(placed)
        .is_some_and(|symbol| {
            symbol
                .subsymbols
                .iter()
                .map(|unit| unit.unit)
                .max()
                .unwrap_or(1)
                > 1
        })
}

#[derive(Clone)]
pub(super) struct ComponentCandidate {
    pub(super) unit: i64,
    pub(super) order: usize,
    pub(super) component: KiCadNetlistComponent,
    pub(super) source: crate::KiCadSymbolOccurrence,
}

pub(crate) fn build_complete_components(
    index: &SchematicBundleIndex,
    compiled: &crate::schematic_design::SchematicCompiledDesign,
    project: Option<ProjectView<'_>>,
    issues: &mut Vec<crate::KiCadCompilationIssue>,
    diagnostics: &mut Vec<crate::KiCadDiagnostic>,
) -> Result<Vec<crate::KiCadCompiledComponent>, SourceBundleError> {
    let mut budget = StringBudget::new(usize::MAX);
    let mut work = ExpansionWorkBudget::new(usize::MAX);
    let variables = project
        .map(|view| view.text_variables())
        .transpose()
        .map_err(project_error)?
        .unwrap_or_default();
    let variable_index = project_variable_index(variables, &mut work)?;
    let mut collection = ComponentCollection::new(&variable_index, &mut budget, &mut work);
    collection.complete = true;
    for occurrence in sorted_occurrences_by_page(index) {
        collection.collect_occurrence(index, occurrence)?;
    }
    super::compiled_components::finish(
        index,
        compiled,
        collection.groups,
        collection.materializer.budget,
        (issues, diagnostics),
    )
}

fn build_components(
    index: &SchematicBundleIndex,
    project_variables: &HashMap<String, String>,
    budget: &mut StringBudget,
    expansion_work: &mut ExpansionWorkBudget,
) -> Result<Vec<KiCadNetlistComponent>, SourceBundleError> {
    let mut collection = ComponentCollection::new(project_variables, budget, expansion_work);
    for occurrence in sorted_occurrences_by_page(index) {
        collection.collect_occurrence(index, occurrence)?;
    }
    collection.finish()
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum NaturalPageToken {
    Number(u128),
    Text(String),
}

fn natural_page_key(page: &str) -> Vec<NaturalPageToken> {
    let mut tokens = Vec::new();
    let bytes = page.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if let Ok(num) = page[start..i].parse::<u128>() {
                tokens.push(NaturalPageToken::Number(num));
            } else {
                tokens.push(NaturalPageToken::Text(page[start..i].to_ascii_lowercase()));
            }
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_digit() {
                i += 1;
            }
            tokens.push(NaturalPageToken::Text(page[start..i].to_ascii_lowercase()));
        }
    }
    tokens
}

fn sorted_occurrences_by_page(index: &SchematicBundleIndex) -> Vec<&SchematicOccurrence> {
    let mut ordered: Vec<(u8, Vec<NaturalPageToken>, usize, &SchematicOccurrence)> = index
        .occurrences()
        .enumerate()
        .map(
            |(position, occurrence)| match occurrence_page_label(index, occurrence) {
                Some(label) if !label.is_empty() => {
                    (0u8, natural_page_key(&label), position, occurrence)
                }
                _ => (1u8, Vec::new(), position, occurrence),
            },
        )
        .collect();
    ordered.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    ordered
        .into_iter()
        .map(|(_, _, _, occurrence)| occurrence)
        .collect()
}

fn page_instance_label(instance: &crate::SchematicPageInstance) -> Option<String> {
    let trimmed = instance.page_label.trim();
    if !trimmed.is_empty() {
        return Some(trimmed.to_owned());
    }
    (instance.page_number != 0).then(|| instance.page_number.to_string())
}

fn lookup_exact_page_label(
    instances: &[crate::SchematicPageInstance],
    targets: &[&str],
) -> Option<String> {
    for target in targets {
        let normalized = normalize_page_path(target);
        if let Some(label) = instances
            .iter()
            .find(|instance| normalize_page_path(&instance.path) == normalized)
            .and_then(page_instance_label)
        {
            return Some(label);
        }
    }
    None
}

fn occurrence_page_label(
    index: &SchematicBundleIndex,
    occurrence: &SchematicOccurrence,
) -> Option<String> {
    if let (Some(parent_index), Some(sheet_index)) =
        (occurrence.parent_index, occurrence.parent_sheet_index)
        && let Some(parent) = index.occurrence(parent_index)
        && let Some(definition) = index.definition(&parent.source_path)
        && let Some(sheet) = definition.sheets.get(sheet_index)
    {
        if let Some(label) = lookup_exact_page_label(
            &sheet.page_instances,
            &[
                &parent.occurrence_address,
                &parent.legacy_address,
                &occurrence.occurrence_address,
                &occurrence.legacy_address,
            ],
        ) {
            return Some(label);
        }
        if let Some(label) = sheet.page_instances.first().and_then(page_instance_label) {
            return Some(label);
        }
    }
    if let Some(root) = index.occurrences().next()
        && let Some(root_def) = index.definition(&root.source_path)
        && let Some(label) = lookup_exact_page_label(
            &root_def.root_page_instances,
            &[
                &occurrence.occurrence_address,
                &occurrence.legacy_address,
                &occurrence.human_address,
            ],
        )
    {
        return Some(label);
    }
    occurrence.parent_index.is_none().then(|| "1".to_owned())
}

fn normalize_page_path(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() { "/" } else { trimmed }
}

struct ComponentCollection<'a> {
    materializer: ComponentMaterializer<'a>,
    groups: Vec<Vec<ComponentCandidate>>,
    group_index: HashMap<ComponentKey, usize>,
    order: usize,
    candidate_count: usize,
    seen_symbol_uuids: HashSet<(usize, String)>,
    complete: bool,
}

impl<'a> ComponentCollection<'a> {
    fn new(
        project_variables: &'a HashMap<String, String>,
        budget: &'a mut StringBudget,
        expansion_work: &'a mut ExpansionWorkBudget,
    ) -> Self {
        Self {
            materializer: ComponentMaterializer {
                project_variables,
                budget,
                expansion_work,
            },
            groups: Vec::new(),
            group_index: HashMap::new(),
            order: 0,
            candidate_count: 0,
            seen_symbol_uuids: HashSet::new(),
            complete: false,
        }
    }

    fn collect_occurrence(
        &mut self,
        index: &SchematicBundleIndex,
        occurrence: &SchematicOccurrence,
    ) -> Result<(), SourceBundleError> {
        let definition = index
            .definition(&occurrence.source_path)
            .ok_or_else(|| schematic_error("KiCad netlist occurrence definition is missing"))?;
        let parent_properties = parent_sheet_properties(index, occurrence)?;
        for effective in index.effective_symbols(occurrence.index, None)? {
            let placed = definition
                .symbols
                .get(effective.symbol_index)
                .ok_or_else(|| {
                    schematic_error("KiCad netlist effective symbol index is invalid")
                })?;
            let library = definition.library_symbol_for_placement(placed);
            if omitted_component(placed, &effective, library)
                && !(self.complete
                    && !placed.on_board
                    && !effective.reference.starts_with('#')
                    && !library.is_some_and(|symbol| symbol.power)
                    && effective.lib_id != "power:PWR_FLAG")
            {
                continue;
            }
            if !effective.uuid.is_empty()
                && !self
                    .seen_symbol_uuids
                    .insert((occurrence.index, effective.uuid.clone()))
            {
                if self.complete {
                    return Err(schematic_error(
                        "duplicate symbol UUID within one realized source occurrence",
                    ));
                }
                continue;
            }
            let own_source = (!multi_unit(definition, placed))
                .then_some((occurrence.index, effective.symbol_index));
            self.add_candidate(
                occurrence,
                placed,
                effective,
                library,
                (parent_properties, own_source),
            )?;
        }
        Ok(())
    }

    fn add_candidate(
        &mut self,
        occurrence: &SchematicOccurrence,
        placed: &SchematicPlacedSymbol,
        effective: SchematicEffectiveSymbol,
        library: Option<&SchematicLibrarySymbol>,
        (parent_properties, own_source): (
            &[crate::SchematicSymbolProperty],
            Option<(usize, usize)>,
        ),
    ) -> Result<(), SourceBundleError> {
        ensure_capacity(
            self.candidate_count,
            usize::MAX,
            "KiCad netlist component candidate count exceeds its limit",
        )?;
        self.candidate_count += 1;
        let component = self.materializer.materialize_symbol(
            occurrence,
            placed,
            &effective,
            library,
            parent_properties,
        )?;
        let key = (
            if self.complete {
                String::new()
            } else {
                occurrence.legacy_address.clone()
            },
            effective.reference.clone(),
            own_source,
        );
        let group = self.group_for(key)?;
        self.groups[group].push(ComponentCandidate {
            unit: effective.unit,
            order: self.order,
            component,
            source: crate::KiCadSymbolOccurrence {
                occurrence_index: occurrence.index,
                symbol_index: effective.symbol_index,
            },
        });
        self.order = self.order.saturating_add(1);
        Ok(())
    }

    fn group_for(&mut self, key: ComponentKey) -> Result<usize, SourceBundleError> {
        if let Some(group) = self.group_index.get(&key) {
            return Ok(*group);
        }
        ensure_capacity(
            self.groups.len(),
            usize::MAX,
            "KiCad netlist component count exceeds its limit",
        )?;
        let group = self.groups.len();
        self.group_index.insert(key, group);
        self.groups.push(Vec::new());
        Ok(group)
    }

    fn finish(self) -> Result<Vec<KiCadNetlistComponent>, SourceBundleError> {
        let mut result = Vec::with_capacity(self.groups.len());
        let mut emitted_multi = HashSet::new();
        for group in self.groups {
            let component = merge_component_group(group, self.materializer.budget)?;
            if component.units.len() > 1
                && !emitted_multi.insert(component.reference.to_lowercase())
            {
                continue;
            }
            result.push(component);
        }
        Ok(result)
    }
}

fn omitted_component(
    placed: &SchematicPlacedSymbol,
    effective: &SchematicEffectiveSymbol,
    library: Option<&SchematicLibrarySymbol>,
) -> bool {
    !placed.on_board
        || effective.reference.starts_with('#')
        || library.is_some_and(|symbol| symbol.power)
        || effective.lib_id == "power:PWR_FLAG"
}

struct ComponentMaterializer<'a> {
    project_variables: &'a HashMap<String, String>,
    budget: &'a mut StringBudget,
    expansion_work: &'a mut ExpansionWorkBudget,
}

/// Reuse base physical grouping and native field/multipart realization. Selected
/// evidence is joined by occurrence/symbol indices, never iteration order or ref.
pub(crate) fn materialize_variant_components(
    index: &SchematicBundleIndex,
    project: Option<ProjectView<'_>>,
    components: &[crate::KiCadCompiledComponent],
    symbols: &[crate::KiCadVariantSymbol],
) -> Result<Vec<KiCadNetlistComponent>, SourceBundleError> {
    let mut budget = StringBudget::new(usize::MAX);
    let mut work = ExpansionWorkBudget::new(usize::MAX);
    let variables = project
        .map(|view| view.text_variables())
        .transpose()
        .map_err(project_error)?
        .unwrap_or_default();
    let variables = project_variable_index(variables, &mut work)?;
    let mut materializer = ComponentMaterializer {
        project_variables: &variables,
        budget: &mut budget,
        expansion_work: &mut work,
    };
    let selected: BTreeMap<_, _> = symbols
        .iter()
        .map(|row| ((row.occurrence_index, row.symbol_index), row))
        .collect();
    if selected.len() != symbols.len() {
        return Err(schematic_error("duplicate exact selected variant symbol"));
    }
    let mut output = Vec::with_capacity(components.len());
    for component in components {
        let mut group = Vec::with_capacity(component.sources.len());
        for (order, source) in component.sources.iter().enumerate() {
            let selected = selected
                .get(&(source.occurrence_index, source.symbol_index))
                .ok_or_else(|| schematic_error("variant physical component source is missing"))?;
            if !selected.qualified {
                return Err(schematic_error("variant component source is unqualified"));
            }
            let occurrence = index
                .occurrence(source.occurrence_index)
                .ok_or_else(|| schematic_error("variant occurrence is missing"))?;
            let definition = index
                .definition(&occurrence.source_path)
                .ok_or_else(|| schematic_error("variant definition is missing"))?;
            let placed = definition
                .symbols
                .get(source.symbol_index)
                .ok_or_else(|| schematic_error("variant placed symbol is missing"))?;
            let parent = parent_sheet_properties(index, occurrence)?;
            let facts = materializer.materialize_symbol(
                occurrence,
                placed,
                &selected.effective,
                definition.library_symbol_for_placement(placed),
                parent,
            )?;
            group.push(ComponentCandidate {
                unit: selected.effective.unit,
                order,
                component: facts,
                source: *source,
            });
        }
        output.push(merge_component_group(group, materializer.budget)?);
    }
    Ok(output)
}

impl ComponentMaterializer<'_> {
    fn materialize_symbol(
        &mut self,
        occurrence: &SchematicOccurrence,
        placed: &SchematicPlacedSymbol,
        effective: &SchematicEffectiveSymbol,
        library: Option<&SchematicLibrarySymbol>,
        parent_properties: &[crate::SchematicSymbolProperty],
    ) -> Result<KiCadNetlistComponent, SourceBundleError> {
        let mut variables = VariableResolver::new(
            &effective.fields,
            self.project_variables,
            usize::MAX,
            self.expansion_work,
        )?;
        let value = variables.expand_blank(&effective.value, "Value")?;
        let footprint = shown_field(effective, &mut variables, "Footprint")?;
        let datasheet = shown_field(effective, &mut variables, "Datasheet")?;
        let description = shown_field(effective, &mut variables, "Description")?;
        let fields = user_fields(effective, &mut variables, self.budget)?;
        let properties = component_properties(
            occurrence,
            effective,
            library,
            parent_properties,
            &fields,
            self.budget,
        )?;
        let (libsource_lib, libsource_part) = component_libsource(placed);
        let libsource_description = library
            .and_then(|symbol| library_property(symbol, "Description"))
            .unwrap_or_default()
            .to_owned();
        let units = library
            .map(component_units)
            .transpose()?
            .unwrap_or_default();
        check_count(
            units.len(),
            usize::MAX,
            "KiCad netlist component unit count",
        )?;
        let unit_pin_count = units.iter().map(|unit| unit.pins.len()).sum();
        check_count(
            unit_pin_count,
            usize::MAX,
            "KiCad netlist component-unit pin count",
        )?;
        self.budget.reserve_many([
            effective.reference.len(),
            value.len(),
            footprint.len(),
            datasheet.len(),
            description.len(),
            libsource_lib.len(),
            libsource_part.len(),
            libsource_description.len(),
            occurrence.human_address.len(),
            occurrence.legacy_address.len(),
            effective.uuid.len(),
        ])?;
        for unit in &units {
            self.budget.reserve(unit.name.len())?;
            for pin in &unit.pins {
                self.budget.reserve(pin.len())?;
            }
        }
        Ok(KiCadNetlistComponent {
            reference: effective.reference.clone(),
            value,
            footprint,
            datasheet,
            description,
            fields,
            libsource_lib,
            libsource_part,
            libsource_description,
            sheet_path_names: nonempty_owned(&occurrence.human_address, "/"),
            sheet_path_uuids: nonempty_owned(&occurrence.legacy_address, "/"),
            instance_uuids: nonempty_vec(&effective.uuid),
            properties,
            units,
            in_bom: effective.in_bom,
            on_board: effective.on_board,
            dnp: effective.dnp,
        })
    }
}

fn component_properties(
    occurrence: &SchematicOccurrence,
    effective: &SchematicEffectiveSymbol,
    library: Option<&SchematicLibrarySymbol>,
    parent_properties: &[crate::SchematicSymbolProperty],
    fields: &BTreeMap<String, String>,
    budget: &mut StringBudget,
) -> Result<BTreeMap<String, String>, SourceBundleError> {
    let mut properties = BTreeMap::new();
    for (name, value) in fields {
        insert_property(&mut properties, name, value, budget)?;
    }
    for property in parent_properties {
        if !property.key.is_empty() {
            insert_property(&mut properties, &property.key, &property.value, budget)?;
        }
    }
    let (sheet_name, sheet_file) = if occurrence.parent_index.is_none() {
        (
            portable_stem(&occurrence.source_path),
            portable_name(&occurrence.source_path),
        )
    } else {
        (
            occurrence.sheet_name.as_str(),
            occurrence.sheet_file.as_str(),
        )
    };
    insert_property(&mut properties, "Sheetname", sheet_name, budget)?;
    insert_property(&mut properties, "Sheetfile", sheet_file, budget)?;
    for (excluded, name) in [
        (!effective.in_bom, "exclude_from_bom"),
        (!effective.on_board, "exclude_from_board"),
        (!effective.in_pos_files, "exclude_from_pos_files"),
        (effective.dnp, "dnp"),
    ] {
        if excluded {
            insert_property(&mut properties, name, "", budget)?;
        }
    }
    if let Some(library) = library {
        for name in ["ki_keywords", "ki_fp_filters"] {
            if let Some(value) = library_property(library, name)
                && !value.is_empty()
            {
                insert_property(&mut properties, name, value, budget)?;
            }
        }
    }
    Ok(properties)
}

fn insert_property(
    properties: &mut BTreeMap<String, String>,
    name: &str,
    value: &str,
    budget: &mut StringBudget,
) -> Result<(), SourceBundleError> {
    if properties.contains_key(name) {
        return Ok(());
    }
    ensure_capacity(
        properties.len(),
        usize::MAX,
        "KiCad netlist component field count exceeds its limit",
    )?;
    budget.reserve_many([name.len(), value.len()])?;
    properties.insert(name.to_owned(), value.to_owned());
    Ok(())
}

fn parent_sheet_properties<'a>(
    index: &'a SchematicBundleIndex,
    occurrence: &SchematicOccurrence,
) -> Result<&'a [crate::SchematicSymbolProperty], SourceBundleError> {
    let (Some(parent_index), Some(sheet_index)) =
        (occurrence.parent_index, occurrence.parent_sheet_index)
    else {
        return Ok(&[]);
    };
    let parent = index
        .occurrence(parent_index)
        .ok_or_else(|| schematic_error("KiCad netlist parent occurrence is missing"))?;
    let definition = index
        .definition(&parent.source_path)
        .ok_or_else(|| schematic_error("KiCad netlist parent definition is missing"))?;
    definition
        .sheets
        .get(sheet_index)
        .map(|sheet| sheet.properties.as_slice())
        .ok_or_else(|| schematic_error("KiCad netlist parent sheet is missing"))
}

fn build_sheets(
    index: &SchematicBundleIndex,
    budget: &mut StringBudget,
) -> Result<Vec<KiCadDesignSheet>, SourceBundleError> {
    check_count(
        index.occurrences().len(),
        usize::MAX,
        "KiCad netlist sheet count",
    )?;
    index
        .occurrences()
        .enumerate()
        .map(|(position, occurrence)| {
            let definition = index
                .definition(&occurrence.source_path)
                .ok_or_else(|| schematic_error("KiCad netlist occurrence definition is missing"))?;
            let name = nonempty_owned(&occurrence.human_address, "/");
            let tstamps = nonempty_owned(&occurrence.legacy_address, "/");
            let (title, company, revision, date) =
                definition
                    .title_block
                    .as_ref()
                    .map_or(("", "", "", ""), |block| {
                        (
                            block.title.as_str(),
                            block.company.as_str(),
                            block.revision.as_str(),
                            block.date.as_str(),
                        )
                    });
            budget.reserve_many([
                name.len(),
                tstamps.len(),
                title.len(),
                company.len(),
                revision.len(),
                date.len(),
            ])?;
            Ok(KiCadDesignSheet {
                number: position + 1,
                name,
                tstamps,
                title: title.to_owned(),
                company: company.to_owned(),
                revision: revision.to_owned(),
                date: date.to_owned(),
            })
        })
        .collect()
}

fn component_units(
    symbol: &SchematicLibrarySymbol,
) -> Result<Vec<KiCadNetlistComponentUnit>, SourceBundleError> {
    let unit_count = symbol
        .subsymbols
        .iter()
        .map(|subsymbol| subsymbol.unit)
        .max()
        .unwrap_or(1)
        .max(1);
    let unit_count_usize = usize::try_from(unit_count)
        .map_err(|_| limit_error("KiCad netlist component unit count overflows"))?;
    check_count(
        unit_count_usize,
        usize::MAX,
        "KiCad netlist component unit count",
    )?;
    let mut common = Vec::new();
    let mut by_unit = vec![Vec::new(); unit_count_usize];
    for subsymbol in &symbol.subsymbols {
        if subsymbol.unit == 0 {
            common.extend(&subsymbol.pins);
        } else if let Ok(index) = usize::try_from(subsymbol.unit.saturating_sub(1))
            && let Some(pins) = by_unit.get_mut(index)
        {
            pins.extend(&subsymbol.pins);
        }
    }
    by_unit
        .into_iter()
        .enumerate()
        .map(|(index, unit_pins)| {
            let unit = i64::try_from(index)
                .map_err(|_| limit_error("KiCad netlist component unit index overflows"))?
                .saturating_add(1);
            let mut pins = common.iter().copied().chain(unit_pins).collect::<Vec<_>>();
            pins.sort_by_key(|pin| (pin.at.x_iu, -pin.at.y_iu));
            let mut seen = HashSet::new();
            let mut numbers = Vec::new();
            for pin in pins {
                if pin.number.is_empty() {
                    continue;
                }
                let expanded = crate::schematic_connectivity::stacked_pins::expand_stacked_pin(
                    &pin.number,
                    "",
                )?;
                for number in expanded {
                    if !number.is_empty() && seen.insert(number.clone()) {
                        ensure_capacity(
                            numbers.len(),
                            usize::MAX,
                            "KiCad netlist component-unit pin count exceeds its limit",
                        )?;
                        numbers.push(number);
                    }
                }
            }
            Ok(KiCadNetlistComponentUnit {
                name: unit_name(unit),
                pins: numbers,
            })
        })
        .collect()
}

fn user_fields(
    effective: &SchematicEffectiveSymbol,
    variables: &mut VariableResolver<'_, '_>,
    budget: &mut StringBudget,
) -> Result<BTreeMap<String, String>, SourceBundleError> {
    let mut fields = BTreeMap::new();
    for (name, value) in &effective.fields {
        if is_standard_field(name) {
            continue;
        }
        ensure_capacity(
            fields.len(),
            usize::MAX,
            "KiCad netlist component field count",
        )?;
        let expanded = variables.expand_blank(value, name)?;
        budget.reserve_many([name.len(), expanded.len()])?;
        fields.insert(name.clone(), expanded);
    }
    Ok(fields)
}

fn shown_field(
    effective: &SchematicEffectiveSymbol,
    variables: &mut VariableResolver<'_, '_>,
    name: &str,
) -> Result<String, SourceBundleError> {
    let matched = effective.fields.get(name).or_else(|| {
        effective
            .fields
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    });
    matched.map_or_else(
        || Ok(String::new()),
        |value| variables.expand_blank(value, name),
    )
}

fn validate_counts(netlist: &KiCadNetlist) -> Result<(), SourceBundleError> {
    check_count(netlist.nets.len(), usize::MAX, "KiCad netlist net count")?;
    check_count(
        netlist.components.len(),
        usize::MAX,
        "KiCad netlist component count",
    )?;
    check_count(
        netlist.libparts.len(),
        usize::MAX,
        "KiCad netlist libpart count",
    )?;
    check_count(
        netlist.sheets.len(),
        usize::MAX,
        "KiCad netlist sheet count",
    )
}

fn component_libsource(symbol: &SchematicPlacedSymbol) -> (String, String) {
    if symbol.lib_name.is_empty() {
        let (library, part) = split_lib_id(&symbol.lib_id);
        (library.to_owned(), part.to_owned())
    } else {
        (String::new(), symbol.lib_name.clone())
    }
}

fn library_property<'a>(symbol: &'a SchematicLibrarySymbol, name: &str) -> Option<&'a str> {
    symbol
        .properties
        .iter()
        .find(|property| property.key == name)
        .map(|property| property.value.as_str())
}

fn split_lib_id(value: &str) -> (&str, &str) {
    value.split_once(':').unwrap_or(("", value))
}

fn natural_pin_cmp(left: &str, right: &str) -> Ordering {
    match (left.parse::<i128>(), right.parse::<i128>()) {
        (Ok(left), Ok(right)) => left.cmp(&right),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => left.cmp(right),
    }
}

fn unit_name(unit: i64) -> String {
    u32::try_from(unit.saturating_sub(1))
        .ok()
        .and_then(|offset| char::from_u32(u32::from(b'A').saturating_add(offset)))
        .map_or_else(|| unit.to_string(), |value| value.to_string())
}

fn is_standard_field(value: &str) -> bool {
    value.eq_ignore_ascii_case("Reference")
        || value.eq_ignore_ascii_case("Value")
        || value.eq_ignore_ascii_case("Footprint")
        || value.eq_ignore_ascii_case("Datasheet")
        || value.eq_ignore_ascii_case("Description")
}

fn portable_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn portable_stem(path: &str) -> &str {
    portable_name(path)
        .strip_suffix(".kicad_sch")
        .unwrap_or_else(|| portable_name(path))
}

fn nonempty_owned(value: &str, fallback: &str) -> String {
    if value.is_empty() {
        fallback.to_owned()
    } else {
        value.to_owned()
    }
}

fn nonempty_vec(value: &str) -> Vec<String> {
    if value.is_empty() {
        Vec::new()
    } else {
        vec![value.to_owned()]
    }
}
