//! Batched selector reads over one Source span index, without plotting.

use super::{
    SymbolPlotSelectors, SymbolSpanLookup, children, extends_name, model_error,
    parse_selected_symbol, selected_name, selector_ids,
};
use crate::sexpr::{Error, Position, Sexp};
use crate::sexpr_projection::{FormSpan, Selector, scan_form_spans};
use std::collections::{BTreeMap, HashSet};

/// One top-level symbol in exact Source order. An invalid/missing name has no
/// decoded identity. A member failure does not discard its healthy neighbors;
/// duplicate exact names are reported for every ambiguous member and consumer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolPlotSelectorEntry {
    pub name: Option<String>,
    pub selectors: Result<SymbolPlotSelectors, Error>,
}

/// Inventory a complete library with one span scan and at most one parse of
/// each member. Inheritance is resolved iteratively with memoized facts: shared
/// parents are never reparsed, and long chains do not use recursive stack space.
///
/// Selector identities, authored-body override, common-only/empty defaults and
/// missing/cyclic inheritance match [`super::symbol_plot_selectors`]. Source
/// syntax/root failures are outer errors; malformed members and ambiguous names
/// are local results. This does not validate graphics, realize text, plot, change
/// Source bytes or introduce a generic-model import profile.
pub fn symbol_plot_selector_inventory(source: &str) -> Result<Vec<SymbolPlotSelectorEntry>, Error> {
    inventory_with(source, scan_library, parse_selected_symbol)
}

enum Facts {
    Own(Result<SymbolPlotSelectors, ()>),
    Parent(Option<String>),
    Failed(Error),
}

struct Member {
    name: Option<String>,
    position: Position,
    facts: Facts,
}

#[derive(Clone)]
enum Resolved {
    Selectors(SymbolPlotSelectors),
    MissingBodyName,
    Failed(Error),
}

impl Resolved {
    fn result(&self, position: Position) -> Result<SymbolPlotSelectors, Error> {
        match self {
            Self::Selectors(selectors) => Ok(selectors.clone()),
            Self::MissingBodyName => Err(model_error("Subsymbol name is missing", position)),
            Self::Failed(error) => Err(error.clone()),
        }
    }
}

fn inventory_with(
    source: &str,
    scan: impl FnOnce(&str) -> Result<Vec<FormSpan>, Error>,
    mut parse: impl FnMut(&str, &FormSpan) -> Result<Sexp, Error>,
) -> Result<Vec<SymbolPlotSelectorEntry>, Error> {
    let spans = scan(source)?;
    let members = spans
        .iter()
        .map(|span| member(source, span, &mut parse))
        .collect::<Vec<_>>();
    let index = index_members(&members);
    let mut memo = vec![None; members.len()];
    Ok(members
        .iter()
        .enumerate()
        .map(|(target, member)| {
            let resolved = resolve(target, &members, &index, &mut memo);
            SymbolPlotSelectorEntry {
                name: member.name.clone(),
                selectors: if member.name.as_deref() == Some("") {
                    Err(model_error(
                        "symbol_name must not be empty",
                        Position::START,
                    ))
                } else {
                    resolved.result(member.position)
                },
            }
        })
        .collect())
}

fn scan_library(source: &str) -> Result<Vec<FormSpan>, Error> {
    let spans = scan_form_spans(
        source,
        &Selector {
            min_depth: Some(0),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;
    let mut roots = spans.iter().filter(|span| span.depth == 0);
    let root = roots.next();
    if roots.next().is_some()
        || root.and_then(|span| span.head.as_deref()) != Some("kicad_symbol_lib")
    {
        return Err(model_error(
            "Expected exactly one kicad_symbol_lib root",
            root.map_or(Position::START, |span| span.start),
        ));
    }
    Ok(spans
        .into_iter()
        .filter(|span| span.depth == 1 && span.head.as_deref() == Some("symbol"))
        .collect())
}

fn member(
    source: &str,
    span: &FormSpan,
    parse: &mut impl FnMut(&str, &FormSpan) -> Result<Sexp, Error>,
) -> Member {
    let name = match selected_name(source, span) {
        Ok(name) => name,
        Err(error) => {
            return Member {
                name: None,
                position: span.start,
                facts: Facts::Failed(error),
            };
        }
    };
    let facts = match parse(source, span) {
        Ok(form) if children(&form, "symbol").next().is_some() => Facts::Own(selector_ids(&form)),
        Ok(form) => Facts::Parent(extends_name(&form)),
        Err(error) => Facts::Failed(error),
    };
    Member {
        name: Some(name),
        position: span.start,
        facts,
    }
}

fn index_members(members: &[Member]) -> BTreeMap<&str, SymbolSpanLookup> {
    let mut index = BTreeMap::new();
    for (ordinal, member) in members.iter().enumerate() {
        if let Some(name) = member.name.as_deref() {
            index
                .entry(name)
                .and_modify(|entry| *entry = SymbolSpanLookup::Duplicate(member.position))
                .or_insert(SymbolSpanLookup::Unique(ordinal));
        }
    }
    index
}

fn resolve(
    target: usize,
    members: &[Member],
    index: &BTreeMap<&str, SymbolSpanLookup>,
    memo: &mut [Option<Resolved>],
) -> Resolved {
    let mut current = target;
    let mut path = Vec::new();
    let mut seen = HashSet::new();
    let resolved = loop {
        if let Some(resolved) = &memo[current] {
            break resolved.clone();
        }
        if !seen.insert(current) {
            break defaults();
        }
        path.push(current);
        let member = &members[current];
        if let Some(SymbolSpanLookup::Duplicate(position)) =
            member.name.as_deref().and_then(|name| index.get(name))
        {
            break Resolved::Failed(model_error("Duplicate library symbol name", *position));
        }
        match &member.facts {
            Facts::Own(Ok(selectors)) => break Resolved::Selectors(selectors.clone()),
            Facts::Own(Err(())) => break Resolved::MissingBodyName,
            Facts::Failed(error) => break Resolved::Failed(error.clone()),
            Facts::Parent(parent) => match parent.as_deref().and_then(|name| index.get(name)) {
                Some(SymbolSpanLookup::Unique(ordinal)) => current = *ordinal,
                Some(SymbolSpanLookup::Duplicate(position)) => {
                    break Resolved::Failed(model_error(
                        "Duplicate library symbol name",
                        *position,
                    ));
                }
                None => break defaults(),
            },
        }
    };
    for ordinal in path {
        memo[ordinal] = Some(resolved.clone());
    }
    resolved
}

fn defaults() -> Resolved {
    Resolved::Selectors(SymbolPlotSelectors {
        units: vec![1],
        styles: vec![1],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_uses_one_scan_and_one_parse_per_member_with_shared_long_inheritance() {
        let mut source = String::from("(kicad_symbol_lib (symbol Base (symbol Base_9_3))");
        for ordinal in 1..=128 {
            let parent = if ordinal == 1 {
                "Base".into()
            } else {
                format!("Child{}", ordinal - 1)
            };
            source.push_str(&format!("(symbol Child{ordinal} (extends {parent}))"));
        }
        source.push(')');
        let mut scans = 0;
        let mut parses = 0;
        let entries = inventory_with(
            &source,
            |text| {
                scans += 1;
                scan_library(text)
            },
            |text, span| {
                parses += 1;
                parse_selected_symbol(text, span)
            },
        )
        .unwrap();
        assert_eq!(scans, 1);
        assert_eq!(parses, 129);
        assert_eq!(entries.len(), 129);
        for entry in entries {
            assert_eq!(
                entry.selectors.unwrap(),
                SymbolPlotSelectors {
                    units: vec![9],
                    styles: vec![3]
                }
            );
        }
    }
}
