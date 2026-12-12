//! Standalone symbol extraction with `(extends ...)` flattening, properties, and unit counts.

use std::collections::{BTreeSet, HashSet};

use super::*;
use crate::sexpr::{Sexp, build_with_limit, parse};

/// Extract one named symbol from a `.kicad_sym` source as a standalone `(kicad_symbol_lib ...)`.
///
/// If the symbol declares `(extends "<Parent>")`, the full inheritance chain within `source`
/// is resolved and flattened so the returned library is completely self-contained.
pub fn extract_standalone_symbol(
    source: &str,
    symbol_name: &str,
    max_output_bytes: usize,
) -> Result<String, Error> {
    SymbolLibraryView::parse(source)?.extract_standalone_symbol(symbol_name, max_output_bytes)
}

impl SymbolLibraryView<'_> {
    /// Extract one named symbol into a self-contained `(kicad_symbol_lib ...)` document.
    pub fn extract_standalone_symbol(
        &self,
        symbol_name: &str,
        max_output_bytes: usize,
    ) -> Result<String, Error> {
        let chain = self.resolve_extends_chain(symbol_name)?;
        let header = library_header_forms(self.source)?;
        let symbol_text = if chain.len() == 1 {
            chain[0].root.text(self.source)?.to_owned()
        } else {
            let flattened = flatten_chain(self.source, &chain)?;
            build_with_limit(&flattened, max_output_bytes)?
        };
        let output = wrap_symbol_library(&header, &symbol_text);
        if output.len() > max_output_bytes {
            return Err(Error::build(
                ErrorKind::ResourceLimit,
                "Extracted symbol exceeds max_output_bytes",
            ));
        }
        Ok(output)
    }

    /// Return resolved `(key, value)` property pairs for one symbol (merging any `extends` ancestors).
    pub fn symbol_property_values(
        &self,
        symbol_name: &str,
    ) -> Result<Vec<(String, String)>, Error> {
        let chain = self.resolve_extends_chain(symbol_name)?;
        let mut ordered: Vec<(String, String)> = Vec::new();
        for index in chain {
            for (key, value) in own_properties(self.source, index)? {
                if let Some(existing) = ordered.iter_mut().find(|(k, _)| *k == key) {
                    existing.1 = value;
                } else {
                    ordered.push((key, value));
                }
            }
        }
        Ok(ordered)
    }

    /// Return the number of distinct units (`>= 1`) for a symbol (following `extends` if present).
    pub fn symbol_unit_count(&self, symbol_name: &str) -> Result<u32, Error> {
        let chain = self.resolve_extends_chain(symbol_name)?;
        let mut units = BTreeSet::new();
        for index in chain {
            let sym_name = header_value(self.source, &index.root)?;
            let prefix = item_prefix(&sym_name, index.root.start)?;
            collect_unit_numbers(self.source, index, &prefix, &mut units)?;
        }
        let positive = units.into_iter().filter(|unit| *unit > 0).count();
        let count = positive.max(1);
        u32::try_from(count)
            .map_err(|_| Error::build(ErrorKind::ResourceLimit, "Symbol unit count exceeds u32"))
    }

    fn resolve_extends_chain<'b>(
        &'b self,
        symbol_name: &str,
    ) -> Result<Vec<&'b SymbolIndex>, Error> {
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut current_name = symbol_name.to_owned();
        loop {
            if !visited.insert(current_name.clone()) {
                return Err(Error::build(
                    ErrorKind::UnexpectedToken,
                    format!("Cyclic symbol extends chain involving '{current_name}'"),
                ));
            }
            let index = self.unique_symbol(&current_name).map_err(|error| {
                if chain.is_empty() {
                    error
                } else {
                    Error::build(
                        ErrorKind::UnexpectedToken,
                        format!(
                            "Extended parent symbol '{current_name}' was not found or is ambiguous in library"
                        ),
                    )
                }
            })?;
            chain.push(index);
            let Some(extends_span) = index.extends.as_ref() else {
                break;
            };
            current_name = header_value(self.source, extends_span)?.into_owned();
        }
        chain.reverse();
        Ok(chain)
    }
}

/// Flatten a chain `[root_ancestor, ..., leaf_child]` into a standalone `(symbol ...)` AST.
pub(crate) fn flatten_symbol_sexp_chain(chain: &[Sexp]) -> Result<Sexp, Error> {
    let Some((first, rest)) = chain.split_first() else {
        return Err(Error::build(
            ErrorKind::EmptyExpression,
            "Cannot flatten an empty symbol chain",
        ));
    };
    let mut merged = first.clone();
    for derived in rest {
        merged = merge_derived_symbol(merged, derived)?;
    }
    strip_extends(&mut merged);
    Ok(merged)
}

fn flatten_chain(source: &str, chain: &[&SymbolIndex]) -> Result<Sexp, Error> {
    let parsed = chain
        .iter()
        .map(|index| parse(index.root.text(source)?))
        .collect::<Result<Vec<_>, _>>()?;
    flatten_symbol_sexp_chain(&parsed)
}

fn merge_derived_symbol(mut base: Sexp, derived: &Sexp) -> Result<Sexp, Error> {
    let Sexp::List(base_items) = &mut base else {
        return Err(source_error("Expected symbol list form", Position::START));
    };
    let Sexp::List(derived_items) = derived else {
        return Err(source_error("Expected symbol list form", Position::START));
    };
    if base_items.len() < 2 || derived_items.len() < 2 {
        return Err(source_error("Expected named symbol form", Position::START));
    }
    let old_name = scalar_text(&base_items[1])?.to_owned();
    let new_name = scalar_text(&derived_items[1])?.to_owned();
    let old_prefix = item_prefix(&old_name, Position::START)?.into_owned();
    let new_prefix = item_prefix(&new_name, Position::START)?.into_owned();

    base_items[1] = Sexp::Quoted(new_name);
    rename_subsymbols(&mut base_items[2..], &old_prefix, &new_prefix)?;

    for child in &derived_items[2..] {
        let Some(head) = list_head(child) else {
            continue;
        };
        if head == "extends" {
            continue;
        }
        if head == "property" {
            merge_property(base_items, child)?;
        } else if head == "symbol" {
            merge_subsymbol(base_items, child);
        } else if is_overridable_flag(head) {
            replace_or_insert_before_subsymbols(base_items, head, child.clone());
        } else {
            insert_before_subsymbols(base_items, child.clone());
        }
    }
    Ok(base)
}

fn rename_subsymbols(
    children: &mut [Sexp],
    old_prefix: &str,
    new_prefix: &str,
) -> Result<(), Error> {
    if old_prefix == new_prefix {
        return Ok(());
    }
    for child in children {
        let Sexp::List(items) = child else {
            continue;
        };
        if items.first().is_some_and(|head| head.is_atom("symbol")) && items.len() >= 2 {
            let unit_name = scalar_text(&items[1])?;
            let normalized = rename::slash_name(unit_name);
            let suffix = rename::owned_suffix(&normalized, old_prefix, Position::START)?;
            items[1] = Sexp::Quoted(format!("{new_prefix}{suffix}"));
        }
    }
    Ok(())
}

fn merge_property(base_items: &mut Vec<Sexp>, prop: &Sexp) -> Result<(), Error> {
    let Sexp::List(prop_items) = prop else {
        return Ok(());
    };
    if prop_items.len() < 2 {
        return Ok(());
    }
    let key = scalar_text(&prop_items[1])?;
    for existing in base_items.iter_mut().skip(2) {
        if let Sexp::List(existing_items) = existing
            && existing_items
                .first()
                .is_some_and(|h| h.is_atom("property"))
            && existing_items.len() >= 2
            && scalar_text(&existing_items[1]).is_ok_and(|k| k == key)
        {
            *existing = prop.clone();
            return Ok(());
        }
    }
    insert_before_subsymbols(base_items, prop.clone());
    Ok(())
}

fn merge_subsymbol(base_items: &mut Vec<Sexp>, subsymbol: &Sexp) {
    let sub_name = match subsymbol {
        Sexp::List(items) if items.len() >= 2 => {
            scalar_text(&items[1]).ok().map(rename::slash_name)
        }
        _ => None,
    };
    if let Some(name) = sub_name {
        for existing in base_items.iter_mut().skip(2) {
            if let Sexp::List(existing_items) = existing
                && existing_items.first().is_some_and(|h| h.is_atom("symbol"))
                && existing_items.len() >= 2
                && scalar_text(&existing_items[1])
                    .ok()
                    .map(rename::slash_name)
                    .as_deref()
                    == Some(name.as_ref())
            {
                *existing = subsymbol.clone();
                return;
            }
        }
    }
    base_items.push(subsymbol.clone());
}

fn replace_or_insert_before_subsymbols(base_items: &mut Vec<Sexp>, head: &str, form: Sexp) {
    for existing in base_items.iter_mut().skip(2) {
        if list_head(existing) == Some(head) {
            *existing = form;
            return;
        }
    }
    insert_before_subsymbols(base_items, form);
}

fn insert_before_subsymbols(base_items: &mut Vec<Sexp>, form: Sexp) {
    let pos = base_items
        .iter()
        .enumerate()
        .skip(2)
        .find(|(_, item)| list_head(item) == Some("symbol"))
        .map_or(base_items.len(), |(index, _)| index);
    base_items.insert(pos, form);
}

fn strip_extends(symbol: &mut Sexp) {
    if let Sexp::List(items) = symbol {
        items.retain(|child| list_head(child) != Some("extends"));
    }
}

fn is_overridable_flag(head: &str) -> bool {
    matches!(
        head,
        "in_bom"
            | "on_board"
            | "exclude_from_sim"
            | "pin_numbers"
            | "pin_names"
            | "power"
            | "embedded_fonts"
            | "duplicate_pin_numbers_are_jumpers"
    )
}

fn list_head(sexp: &Sexp) -> Option<&str> {
    let Sexp::List(items) = sexp else {
        return None;
    };
    let Sexp::Atom(head) = items.first()? else {
        return None;
    };
    Some(head.as_str())
}

fn scalar_text(sexp: &Sexp) -> Result<&str, Error> {
    match sexp {
        Sexp::Atom(text) | Sexp::Quoted(text) => Ok(text.as_str()),
        _ => Err(source_error(
            "Expected string or atom value",
            Position::START,
        )),
    }
}

fn library_header_forms(source: &str) -> Result<Vec<String>, Error> {
    let selector = Selector {
        paths: Some(BTreeSet::from([
            vec!["kicad_symbol_lib".into(), "version".into()],
            vec!["kicad_symbol_lib".into(), "generator".into()],
            vec!["kicad_symbol_lib".into(), "generator_version".into()],
        ])),
        min_depth: Some(1),
        max_depth: Some(1),
        ..Selector::default()
    };
    let spans = scan_form_spans(source, &selector)?;
    let mut forms = Vec::new();
    let mut has_version = false;
    let mut has_generator = false;
    for span in spans {
        if span.head.as_deref() == Some("version") {
            has_version = true;
        } else if span.head.as_deref() == Some("generator") {
            has_generator = true;
        }
        forms.push(span.text(source)?.to_owned());
    }
    if !has_version {
        forms.insert(0, "(version 20241209)".to_owned());
    }
    if !has_generator {
        forms.push("(generator \"kicad_monkey\")".to_owned());
    }
    Ok(forms)
}

fn wrap_symbol_library(header: &[String], symbol_text: &str) -> String {
    let mut out = String::from("(kicad_symbol_lib\n");
    for form in header {
        out.push_str("  ");
        out.push_str(form);
        out.push('\n');
    }
    out.push_str("  ");
    out.push_str(symbol_text);
    out.push_str("\n)\n");
    out
}

fn own_properties(source: &str, index: &SymbolIndex) -> Result<Vec<(String, String)>, Error> {
    let selector = Selector {
        paths: Some(BTreeSet::from([vec!["symbol".into(), "property".into()]])),
        min_depth: Some(1),
        max_depth: Some(1),
        ..Selector::default()
    };
    let text = index.root.text(source)?;
    let spans = scan_form_spans(text, &selector).map_err(|e| rebase_error(e, &index.root))?;
    let mut props = Vec::with_capacity(spans.len());
    for span in spans {
        let prop_text = span.text(text).map_err(|e| rebase_error(e, &index.root))?;
        let (key, value) = parse_property_pair(prop_text)
            .map_err(|e| rebase_error(rebase_error(e, &span), &index.root))?;
        props.push((key, value));
    }
    Ok(props)
}

fn parse_property_pair(text: &str) -> Result<(String, String), Error> {
    let mut lexer = Lexer::new(text);
    expect_kind(lexer.next(), TokenKind::Left)?;
    let head = next_value(lexer.next())?;
    if head.kind != TokenKind::Atom || head.lexeme != "property" {
        return Err(source_error("Expected property form", head.position));
    }
    let key = decoded(next_value(lexer.next())?).into_owned();
    let value = decoded(next_value(lexer.next())?).into_owned();
    Ok((key, value))
}

fn collect_unit_numbers(
    source: &str,
    index: &SymbolIndex,
    prefix: &str,
    units: &mut BTreeSet<i32>,
) -> Result<(), Error> {
    let selector = Selector {
        paths: Some(BTreeSet::from([vec!["symbol".into(), "symbol".into()]])),
        min_depth: Some(1),
        max_depth: Some(1),
        ..Selector::default()
    };
    let text = index.root.text(source)?;
    let spans = scan_form_spans(text, &selector).map_err(|e| rebase_error(e, &index.root))?;
    for span in spans {
        let sub_name = header_value(text, &span).map_err(|e| rebase_error(e, &index.root))?;
        let normalized = rename::slash_name(&sub_name);
        if let Some(rest) = normalized
            .strip_prefix(prefix)
            .and_then(|s| s.strip_prefix('_'))
            && let Some((unit_str, _style)) = rest.split_once('_')
            && let Ok(unit) = unit_str.parse::<i32>()
        {
            units.insert(unit);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MULTI_SYMBOL_LIB: &str = r#"(kicad_symbol_lib
  (version 20241209)
  (generator "kicad_symbol_editor")
  (symbol "BaseOpAmp"
    (in_bom yes)
    (on_board yes)
    (property "Reference" "U" (at 0 0 0) (effects (font (size 1.27 1.27))))
    (property "Value" "BaseOpAmp" (at 0 -2.54 0) (effects (font (size 1.27 1.27))))
    (property "Description" "Base dual op-amp" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))
    (symbol "BaseOpAmp_1_1"
      (pin input line (at -5.08 2.54 0) (length 2.54) (name "+" (effects (font (size 1.27 1.27)))) (number "3" (effects (font (size 1.27 1.27)))))
    )
    (symbol "BaseOpAmp_2_1"
      (pin input line (at -5.08 2.54 0) (length 2.54) (name "+" (effects (font (size 1.27 1.27)))) (number "5" (effects (font (size 1.27 1.27)))))
    )
    (symbol "BaseOpAmp_3_1"
      (pin power_in line (at 0 5.08 270) (length 2.54) (name "V+" (effects (font (size 1.27 1.27)))) (number "8" (effects (font (size 1.27 1.27)))))
    )
  )
  (symbol "MidOpAmp"
    (extends "BaseOpAmp")
    (property "Value" "MidOpAmp" (at 0 -2.54 0) (effects (font (size 1.27 1.27))))
    (property "MPN" "MID-100" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))
  )
  (symbol "LeafOpAmp"
    (extends "MidOpAmp")
    (in_bom no)
    (property "Value" "LeafOpAmp" (at 0 -2.54 0) (effects (font (size 1.27 1.27))))
    (property "Description" "Low-noise op-amp" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))
  )
)"#;

    #[test]
    fn resolves_unit_counts_and_inherited_properties() {
        let view = SymbolLibraryView::parse(MULTI_SYMBOL_LIB).unwrap();
        assert_eq!(view.symbol_unit_count("BaseOpAmp").unwrap(), 3);
        assert_eq!(view.symbol_unit_count("LeafOpAmp").unwrap(), 3);

        let props = view.symbol_property_values("LeafOpAmp").unwrap();
        assert!(props.contains(&("Reference".into(), "U".into())));
        assert!(props.contains(&("Value".into(), "LeafOpAmp".into())));
        assert!(props.contains(&("Description".into(), "Low-noise op-amp".into())));
        assert!(props.contains(&("MPN".into(), "MID-100".into())));
    }

    #[test]
    fn extracts_standalone_and_flattens_multi_level_extends() {
        let view = SymbolLibraryView::parse(MULTI_SYMBOL_LIB).unwrap();
        let extracted = view
            .extract_standalone_symbol("LeafOpAmp", 1024 * 1024)
            .unwrap();
        assert!(!extracted.contains("(extends"));
        assert!(extracted.contains("\"LeafOpAmp_1_1\""));
        assert!(extracted.contains("\"LeafOpAmp_2_1\""));
        assert!(extracted.contains("\"LeafOpAmp_3_1\""));
        assert!(!extracted.contains("BaseOpAmp_1_1"));

        let reparsed = SymbolLibraryView::parse(&extracted).unwrap();
        assert_eq!(reparsed.symbol_count(), 1);
        let summary = reparsed.symbols().next().unwrap().unwrap();
        assert_eq!(summary.name, "LeafOpAmp");
        assert_eq!(summary.extends, None);
        assert!(!summary.in_bom);
        assert_eq!(summary.subsymbol_count, 3);
        assert_eq!(summary.pin_count, 3);
    }

    #[test]
    fn rejects_cyclic_and_missing_extends() {
        let cyclic = r#"(kicad_symbol_lib (version 20241209)
            (symbol "A" (extends "B"))
            (symbol "B" (extends "A"))
        )"#;
        let err = extract_standalone_symbol(cyclic, "A", 1024 * 1024).unwrap_err();
        assert!(err.message.contains("Cyclic"), "got: {}", err.message);

        let missing = r#"(kicad_symbol_lib (version 20241209)
            (symbol "Child" (extends "Ghost"))
        )"#;
        let err = extract_standalone_symbol(missing, "Child", 1024 * 1024).unwrap_err();
        assert!(err.message.contains("Ghost"), "got: {}", err.message);
    }
}
