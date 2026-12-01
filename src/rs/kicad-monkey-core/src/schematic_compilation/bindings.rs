use super::*;
use std::collections::{BTreeSet, HashMap};

pub(super) fn complete_bindings(
    index: &SchematicBundleIndex,
    compiled: &SchematicCompiledDesign,
    graph: &CompiledSchematicGraphA0,
    components: &[KiCadCompiledComponent],
    bindings: &mut KiCadCompilationBindings,
    issues: &mut Vec<KiCadCompilationIssue>,
) -> Result<(), SourceBundleError> {
    let mut components_by_source = HashMap::new();
    let mut pins = HashMap::new();
    for (component_index, component) in components.iter().enumerate() {
        for source in &component.sources {
            components_by_source.insert(*source, component_index);
        }
        for (pin_index, pin) in component.pins.iter().enumerate() {
            pins.insert(
                (component_index, pin.number.as_str()),
                KiCadPhysicalPinIndex {
                    component_index,
                    pin_index,
                },
            );
        }
    }
    for body in &mut bindings.bodies {
        body.component_index = components_by_source.get(&body.source).copied();
    }
    for contact in &mut bindings.contacts {
        if let KiCadContactSource::Pin {
            symbol, pin_number, ..
        } = &contact.source
        {
            contact.physical_pin = components_by_source
                .get(symbol)
                .and_then(|component| pins.get(&(*component, pin_number.as_str())))
                .copied();
            if contact.physical_pin.is_none() && graph.terminal_occurrences[contact.graph_terminal_index].role == kicad_monkey_contracts::generated::compiled_schematic_graph::TerminalRole::ComponentPin {
                issues.push(KiCadCompilationIssue { area: KiCadCompilationIssueArea::Terminals, occurrence_index: Some(symbol.occurrence_index), reason: "Compiled pin contact has no admitted physical pin owner".to_owned() });
            }
        }
    }
    bind_scalar_terminals(compiled, &components_by_source, &pins, bindings)?;
    retain_source_bindings(index, compiled, bindings, issues)?;
    issues.push(KiCadCompilationIssue { area: KiCadCompilationIssueArea::NetClasses, occurrence_index: None, reason: "Complete class membership is not projected; typed project net settings remain available".to_owned() });
    Ok(())
}

fn bind_scalar_terminals(
    compiled: &SchematicCompiledDesign,
    components: &HashMap<KiCadSymbolOccurrence, usize>,
    pins: &HashMap<(usize, &str), KiCadPhysicalPinIndex>,
    bindings: &mut KiCadCompilationBindings,
) -> Result<(), SourceBundleError> {
    // A pin claimed by repeated units can reach two nets. KiCad's netlist then
    // lists the node under each net; it is bound to each here, not refused.
    for (net_index, net) in compiled.netlist.nets.iter().enumerate() {
        for (terminal_index, terminal) in net.terminals.iter().enumerate() {
            let source = KiCadSymbolOccurrence {
                occurrence_index: terminal.occurrence_index,
                symbol_index: terminal.symbol_index,
            };
            let physical_pin = components
                .get(&source)
                .and_then(|component| pins.get(&(*component, terminal.pin.as_str())))
                .copied()
                .ok_or_else(|| {
                    failure("scalar terminal has no exact physical component/pin owner")
                })?;
            check_count(
                bindings.scalar_terminals.len().saturating_add(1),
                usize::MAX,
                "retained scalar terminal bindings",
            )?;
            bindings.scalar_terminals.push(KiCadScalarTerminalBinding {
                net_index,
                terminal_index,
                physical_pin,
            });
        }
    }
    Ok(())
}

fn retain_source_bindings(
    index: &SchematicBundleIndex,
    compiled: &SchematicCompiledDesign,
    bindings: &mut KiCadCompilationBindings,
    issues: &mut Vec<KiCadCompilationIssue>,
) -> Result<(), SourceBundleError> {
    let mut aliases = vec![BTreeSet::new(); compiled.netlist.nets.len()];
    let net_by_member = compiled
        .netlist
        .nets
        .iter()
        .enumerate()
        .flat_map(|(net_index, net)| {
            net.members
                .iter()
                .map(move |member| ((member.occurrence_index, member.subgraph_index), net_index))
        })
        .collect::<HashMap<_, _>>();
    let mut bytes = 0usize;
    for occurrence in &compiled.occurrences {
        let source_occurrence = index
            .occurrence(occurrence.occurrence_index)
            .ok_or_else(|| failure("compiled source occurrence is missing"))?;
        let definition = index
            .definition(&source_occurrence.source_path)
            .ok_or_else(|| failure("compiled source definition is missing"))?;
        let mut wires = HashMap::<&str, Vec<usize>>::new();
        for (wire_index, wire) in definition.wires.iter().enumerate() {
            wires.entry(&wire.uuid).or_default().push(wire_index);
        }
        for (subgraph_index, subgraph) in occurrence.subgraphs.iter().enumerate() {
            let member = SchematicDesignNetMember {
                occurrence_index: occurrence.occurrence_index,
                subgraph_index,
            };
            retain_wires(&member, subgraph, &wires, bindings, issues)?;
            for label in &subgraph.label_drivers {
                let field = label_field(index, occurrence.occurrence_index, label)?;
                reserve_strings(
                    &mut bytes,
                    definition
                        .source_path
                        .len()
                        .saturating_add(label.text.len()),
                )?;
                check_count(
                    bindings.naming_contributions.len().saturating_add(1),
                    usize::MAX,
                    "retained naming contributions",
                )?;
                bindings.naming_contributions.push(KiCadNamingContribution {
                    member: member.clone(),
                    field: Some(field),
                    effective_text: label.text.clone(),
                    kind: label.kind,
                    priority: label.priority,
                });
                if let Some(net_index) = net_by_member
                    .get(&(member.occurrence_index, member.subgraph_index))
                    .copied()
                {
                    retain_alias(
                        &label.text,
                        &compiled.netlist.nets[net_index].name,
                        &definition.source_path,
                        &mut aliases[net_index],
                        &mut bytes,
                    )?;
                }
            }
            retain_power(index, &member, subgraph, bindings, issues, &mut bytes)?;
        }
        if !definition.buses.is_empty() {
            issues.push(KiCadCompilationIssue {
                area: KiCadCompilationIssueArea::Sources,
                occurrence_index: Some(occurrence.occurrence_index),
                reason: "Aggregate bus member source contributors are not completely projected"
                    .to_owned(),
            });
        }
    }
    bindings.net_naming = aliases
        .into_iter()
        .enumerate()
        .map(|(net_index, aliases)| KiCadNetNaming {
            net_index,
            aliases: aliases.into_iter().collect(),
        })
        .collect();
    Ok(())
}

fn retain_wires(
    member: &SchematicDesignNetMember,
    subgraph: &SchematicWireSubgraph,
    wires: &HashMap<&str, Vec<usize>>,
    bindings: &mut KiCadCompilationBindings,
    issues: &mut Vec<KiCadCompilationIssue>,
) -> Result<(), SourceBundleError> {
    for wire in &subgraph.graphical.wires {
        if !wire.is_empty() && wires.get(wire.as_str()).is_some_and(|rows| rows.len() == 1) {
            check_count(
                bindings.wires.len().saturating_add(1),
                usize::MAX,
                "retained wire source bindings",
            )?;
            bindings.wires.push(KiCadWireBinding {
                member: member.clone(),
                wire_index: wires[wire.as_str()][0],
            });
        } else {
            issues.push(KiCadCompilationIssue {
                area: KiCadCompilationIssueArea::Sources,
                occurrence_index: Some(member.occurrence_index),
                reason: "Wire source UUID is missing, duplicated or absent from its exact retained document".to_owned(),
            });
        }
    }
    Ok(())
}

fn retain_alias(
    text: &str,
    primary: &str,
    source_path: &str,
    aliases: &mut BTreeSet<String>,
    bytes: &mut usize,
) -> Result<(), SourceBundleError> {
    if !text.is_empty()
        && text != primary
        && !aliases.contains(text)
        && !crate::is_schematic_bus_label(text).map_err(|error| {
            let kind = match error.kind {
                crate::SchematicBusExpansionErrorKind::ResourceLimit => {
                    SourceBundleErrorKind::ResourceLimit
                }
            };
            SourceBundleError::new(kind, Some(source_path), error.message)
        })?
    {
        reserve_strings(bytes, text.len())?;
        aliases.insert(text.to_owned());
    }
    Ok(())
}

fn retain_power(
    index: &SchematicBundleIndex,
    member: &SchematicDesignNetMember,
    subgraph: &SchematicWireSubgraph,
    bindings: &mut KiCadCompilationBindings,
    issues: &mut Vec<KiCadCompilationIssue>,
    bytes: &mut usize,
) -> Result<(), SourceBundleError> {
    let source_path = &index
        .occurrence(member.occurrence_index)
        .ok_or_else(|| failure("power driver occurrence is absent"))?
        .source_path;
    for pin in subgraph.pin_drivers.iter().filter(|pin| pin.is_power) {
        let field = power_field(index, member.occurrence_index, pin)?;
        if field.is_none() {
            issues.push(KiCadCompilationIssue {
                area: KiCadCompilationIssueArea::Sources,
                occurrence_index: Some(member.occurrence_index),
                reason: if pin.is_implicit_hidden_power {
                    "Implicit hidden-power name comes from a library pin; library-pin naming-field projection is unavailable"
                } else {
                    "Power naming driver has no authored Value property source"
                }.to_owned(),
            });
        }
        reserve_strings(
            bytes,
            source_path.len().saturating_add(pin.power_value.len()),
        )?;
        check_count(
            bindings.naming_contributions.len().saturating_add(1),
            usize::MAX,
            "retained naming contributions",
        )?;
        bindings.naming_contributions.push(KiCadNamingContribution {
            member: member.clone(),
            field,
            effective_text: pin.power_value.clone(),
            kind: pin.kind,
            priority: pin.priority,
        });
    }
    Ok(())
}

fn reserve_strings(used: &mut usize, bytes: usize) -> Result<(), SourceBundleError> {
    *used = used
        .checked_add(bytes)
        .ok_or_else(|| failure("retained source text size overflows"))?;
    check_count(*used, usize::MAX, "retained source binding strings")
}

fn check_count(count: usize, maximum: usize, description: &str) -> Result<(), SourceBundleError> {
    if count > maximum {
        Err(SourceBundleError::new(
            SourceBundleErrorKind::ResourceLimit,
            None,
            format!("{description} exceeds its limit"),
        ))
    } else {
        Ok(())
    }
}
