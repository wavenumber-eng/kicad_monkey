//! Standalone symbol extraction from KiCad `.kicad_sch` `(lib_symbols ...)` sections.

use std::collections::{BTreeSet, HashMap, HashSet};

use sha2::{Digest, Sha256};

use super::*;
use crate::sexpr::{Sexp, build_with_limit, parse};

/// One standalone `.kicad_sym` extracted from a schematic's `(lib_symbols ...)` block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtractedSchematicSymbol {
    pub name: String,
    pub source_name: String,
    pub kicad_sym: String,
}

/// Result of extracting all embedded library symbols from a `.kicad_sch` document.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExtractedSchematicSymbols {
    pub symbols: Vec<ExtractedSchematicSymbol>,
    pub warnings: Vec<String>,
}

/// Extract every symbol embedded in a `.kicad_sch` `(lib_symbols ...)` block as a standalone
/// `.kicad_sym` library, stripping `LibName:` prefixes and flattening intra-block `extends`.
pub fn extract_schematic_library_symbols(
    source: &str,
    max_output_bytes: usize,
) -> Result<ExtractedSchematicSymbols, Error> {
    validate_schematic_root(source)?;
    let header = schematic_header_forms(source)?;
    let Some(lib_span) = find_lib_symbols_span(source)? else {
        return Ok(ExtractedSchematicSymbols::default());
    };
    let lib_text = lib_span.text(source)?;
    let sym_spans = scan_form_spans(
        lib_text,
        &Selector {
            paths: Some(BTreeSet::from([vec![
                "lib_symbols".into(),
                "symbol".into(),
            ]])),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )
    .map_err(|e| rebase_error(e, &lib_span))?;

    let mut entries = Vec::with_capacity(sym_spans.len());
    let mut by_name: HashMap<String, usize> = HashMap::new();
    let mut warnings = Vec::new();
    for span in &sym_spans {
        match parse_symbol_entry(lib_text, span) {
            Ok((raw_name, ast)) => {
                if !by_name.contains_key(&raw_name) {
                    by_name.insert(raw_name.clone(), entries.len());
                    entries.push((raw_name, ast));
                } else {
                    warnings.push(format!(
                        "Skipped duplicate embedded schematic symbol '{raw_name}'"
                    ));
                }
            }
            Err(error) => warnings.push(format!("Skipped malformed embedded symbol: {error}")),
        }
    }

    let mut result = ExtractedSchematicSymbols {
        symbols: Vec::new(),
        warnings,
    };
    let mut used_names: HashMap<String, [u8; 32]> = HashMap::new();
    let mut total_output_bytes = 0usize;
    for (index, (raw_name, _)) in entries.iter().enumerate() {
        let remaining = max_output_bytes.saturating_sub(total_output_bytes);
        if remaining == 0 {
            result.warnings.push(format!(
                "Stopped extracting embedded schematic symbols at '{raw_name}': aggregate output budget ({max_output_bytes} bytes) exhausted"
            ));
            break;
        }
        match build_extracted_symbol(
            index,
            raw_name,
            &entries,
            &by_name,
            &header,
            &mut used_names,
            &mut result.warnings,
            remaining,
        ) {
            Ok(Some(extracted)) => {
                if total_output_bytes
                    .checked_add(extracted.kicad_sym.len())
                    .is_none_or(|n| n > max_output_bytes)
                {
                    result.warnings.push(format!(
                        "Stopped extracting embedded schematic symbols at '{raw_name}': aggregate output budget ({max_output_bytes} bytes) exceeded"
                    ));
                    break;
                }
                total_output_bytes += extracted.kicad_sym.len();
                result.symbols.push(extracted);
            }
            Ok(None) => {}
            Err(error) if error.kind == ErrorKind::ResourceLimit => {
                result.warnings.push(format!(
                    "Stopped extracting embedded schematic symbols at '{raw_name}': {error}"
                ));
                break;
            }
            Err(error) => result
                .warnings
                .push(format!("Skipped embedded symbol '{raw_name}': {error}")),
        }
    }
    Ok(result)
}

#[allow(
    clippy::too_many_arguments,
    reason = "Internal symbol extraction pipeline passing shared dedup/warning state"
)]
fn build_extracted_symbol(
    index: usize,
    raw_name: &str,
    entries: &[(String, Sexp)],
    by_name: &HashMap<String, usize>,
    header: &[String],
    used_names: &mut HashMap<String, [u8; 32]>,
    warnings: &mut Vec<String>,
    max_output_bytes: usize,
) -> Result<Option<ExtractedSchematicSymbol>, Error> {
    let chain = resolve_sch_extends_chain(index, entries, by_name)?;
    let mut flattened = extract::flatten_symbol_sexp_chain(&chain)?;
    let stripped = strip_lib_prefix(raw_name)?;
    rewrite_symbol_name(&mut flattened, &stripped)?;

    let body = build_with_limit(&flattened, max_output_bytes)?;
    let body_hash: [u8; 32] = Sha256::digest(body.as_bytes()).into();
    let folded = stripped.to_lowercase();
    let (final_name, final_body, final_hash) = if let Some(prev_hash) = used_names.get(&folded) {
        if prev_hash == &body_hash {
            return Ok(None);
        }
        let disambiguated = disambiguate_name(raw_name, &stripped, used_names);
        rewrite_symbol_name(&mut flattened, &disambiguated)?;
        warnings.push(format!(
            "Disambiguated embedded symbol '{raw_name}' as '{disambiguated}'"
        ));
        let disambiguated_body = build_with_limit(&flattened, max_output_bytes)?;
        let disambiguated_hash: [u8; 32] = Sha256::digest(disambiguated_body.as_bytes()).into();
        (disambiguated, disambiguated_body, disambiguated_hash)
    } else {
        (stripped, body, body_hash)
    };

    let wrapped = wrap_lib(header, &final_body);
    if wrapped.len() > max_output_bytes {
        return Err(Error::build(
            ErrorKind::ResourceLimit,
            "Extracted schematic symbol exceeds max_output_bytes",
        ));
    }
    SymbolLibraryView::parse(&wrapped)?;
    used_names.insert(final_name.to_lowercase(), final_hash);
    Ok(Some(ExtractedSchematicSymbol {
        name: final_name,
        source_name: raw_name.to_owned(),
        kicad_sym: wrapped,
    }))
}

fn validate_schematic_root(source: &str) -> Result<(), Error> {
    let roots = scan_form_spans(
        source,
        &Selector {
            min_depth: Some(0),
            max_depth: Some(0),
            ..Selector::default()
        },
    )?;
    let [root] = roots.as_slice() else {
        return Err(source_error(
            "Expected exactly one top-level schematic form",
            Position::START,
        ));
    };
    if root.head.as_deref() != Some("kicad_sch") {
        return Err(source_error("Expected a kicad_sch root", root.start));
    }
    Ok(())
}

fn find_lib_symbols_span(source: &str) -> Result<Option<FormSpan>, Error> {
    let spans = scan_form_spans(
        source,
        &Selector {
            paths: Some(BTreeSet::from([vec![
                "kicad_sch".into(),
                "lib_symbols".into(),
            ]])),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;
    Ok(spans.into_iter().next())
}

fn schematic_header_forms(source: &str) -> Result<Vec<String>, Error> {
    let spans = scan_form_spans(
        source,
        &Selector {
            paths: Some(BTreeSet::from([
                vec!["kicad_sch".into(), "version".into()],
                vec!["kicad_sch".into(), "generator".into()],
            ])),
            min_depth: Some(1),
            max_depth: Some(1),
            ..Selector::default()
        },
    )?;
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

fn parse_symbol_entry(lib_text: &str, span: &FormSpan) -> Result<(String, Sexp), Error> {
    let name = header_value(lib_text, span)?.into_owned();
    let ast = parse(span.text(lib_text)?)?;
    Ok((name, ast))
}

fn resolve_sch_extends_chain(
    start_index: usize,
    entries: &[(String, Sexp)],
    by_name: &HashMap<String, usize>,
) -> Result<Vec<Sexp>, Error> {
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut current = start_index;
    loop {
        if !visited.insert(current) {
            return Err(Error::build(
                ErrorKind::UnexpectedToken,
                format!(
                    "Cyclic symbol extends chain involving '{}'",
                    entries[current].0
                ),
            ));
        }
        let (ref current_name, ref ast) = entries[current];
        chain.push(ast.clone());
        let Some(parent_ref) = find_extends_value(ast) else {
            break;
        };
        let parent_idx = lookup_parent(current_name, &parent_ref, by_name).ok_or_else(|| {
            Error::build(
                ErrorKind::UnexpectedToken,
                format!("Extended parent symbol '{parent_ref}' was not found in lib_symbols"),
            )
        })?;
        current = parent_idx;
    }
    chain.reverse();
    Ok(chain)
}

fn lookup_parent(
    child_name: &str,
    parent_ref: &str,
    by_name: &HashMap<String, usize>,
) -> Option<usize> {
    if let Some(&idx) = by_name.get(parent_ref) {
        return Some(idx);
    }
    if !parent_ref.contains(':')
        && let Some((lib, _)) = child_name.split_once(':')
    {
        let qualified = format!("{lib}:{parent_ref}");
        if let Some(&idx) = by_name.get(&qualified) {
            return Some(idx);
        }
    }
    None
}

fn find_extends_value(ast: &Sexp) -> Option<String> {
    let Sexp::List(items) = ast else {
        return None;
    };
    for child in items.iter().skip(2) {
        if let Sexp::List(parts) = child
            && parts.first().is_some_and(|h| h.is_atom("extends"))
            && let Some(Sexp::Atom(val) | Sexp::Quoted(val)) = parts.get(1)
        {
            return Some(val.clone());
        }
    }
    None
}

fn strip_lib_prefix(raw_name: &str) -> Result<String, Error> {
    Ok(item_prefix(raw_name, Position::START)?.into_owned())
}

fn rewrite_symbol_name(symbol: &mut Sexp, new_name: &str) -> Result<(), Error> {
    let Sexp::List(items) = symbol else {
        return Err(source_error("Expected symbol list form", Position::START));
    };
    if items.len() < 2 {
        return Err(source_error("Expected named symbol form", Position::START));
    }
    let old_name = match &items[1] {
        Sexp::Atom(s) | Sexp::Quoted(s) => s.clone(),
        _ => return Err(source_error("Expected symbol name scalar", Position::START)),
    };
    let old_prefix = item_prefix(&old_name, Position::START)?.into_owned();
    let new_prefix = item_prefix(new_name, Position::START)?.into_owned();
    items[1] = Sexp::Quoted(new_name.to_owned());
    for child in items.iter_mut().skip(2) {
        if let Sexp::List(sub_items) = child
            && sub_items.first().is_some_and(|h| h.is_atom("symbol"))
            && let Some(Sexp::Atom(sub_name) | Sexp::Quoted(sub_name)) = sub_items.get(1)
        {
            let normalized = rename::slash_name(sub_name);
            let stripped_sub = normalized
                .split_once(':')
                .map_or(normalized.as_ref(), |(_, item)| item);
            if let Ok(suffix) = rename::owned_suffix(stripped_sub, &old_prefix, Position::START) {
                sub_items[1] = Sexp::Quoted(format!("{new_prefix}{suffix}"));
            }
        }
    }
    Ok(())
}

fn disambiguate_name(raw_name: &str, stripped: &str, used: &HashMap<String, [u8; 32]>) -> String {
    let base = if let Some((lib, _)) = raw_name.split_once(':') {
        let clean_lib: String = lib
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "_-".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        format!("{clean_lib}_{stripped}")
    } else {
        stripped.to_owned()
    };
    if !used.contains_key(&base.to_lowercase()) {
        return base;
    }
    let mut counter = 2usize;
    loop {
        let candidate = format!("{base}_{counter}");
        if !used.contains_key(&candidate.to_lowercase()) {
            return candidate;
        }
        counter += 1;
    }
}

fn wrap_lib(header: &[String], symbol_body: &str) -> String {
    let mut out = String::from("(kicad_symbol_lib\n");
    for form in header {
        out.push_str("  ");
        out.push_str(form);
        out.push('\n');
    }
    out.push_str("  ");
    out.push_str(symbol_body);
    out.push_str("\n)\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SCH: &str = r#"(kicad_sch
  (version 20231120)
  (generator "eeschema")
  (lib_symbols
    (symbol "Device:R"
      (in_bom yes)
      (on_board yes)
      (property "Reference" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (property "Value" "R" (at 0 -2.54 0) (effects (font (size 1.27 1.27))))
      (symbol "R_0_1"
        (rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none)))
      )
      (symbol "R_1_1"
        (pin passive line (at 0 3.81 270) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Device:R_Small"
      (extends "R")
      (property "Value" "R_Small" (at 0 -2.54 0) (effects (font (size 1.27 1.27))))
    )
    (symbol "Custom:R"
      (in_bom yes)
      (property "Reference" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (symbol "R_1_1"
        (pin passive line (at 0 5.08 270) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
      )
    )
  )
)"#;

    #[test]
    fn extracts_sch_lib_symbols_strips_prefix_flattens_extends_and_disambiguates() {
        let extracted = extract_schematic_library_symbols(SAMPLE_SCH, 1024 * 1024).unwrap();
        assert_eq!(extracted.symbols.len(), 3);
        let r = extracted.symbols.iter().find(|s| s.name == "R").unwrap();
        assert_eq!(r.source_name, "Device:R");
        assert!(r.kicad_sym.contains("(symbol \"R\""));
        assert!(!r.kicad_sym.contains("Device:R"));

        let r_small = extracted
            .symbols
            .iter()
            .find(|s| s.name == "R_Small")
            .unwrap();
        assert!(!r_small.kicad_sym.contains("(extends"));
        assert!(r_small.kicad_sym.contains("\"R_Small_0_1\""));
        assert!(r_small.kicad_sym.contains("\"R_Small_1_1\""));

        let custom_r = extracted
            .symbols
            .iter()
            .find(|s| s.name == "Custom_R")
            .unwrap();
        assert!(custom_r.kicad_sym.contains("\"Custom_R_1_1\""));
        assert!(!extracted.warnings.is_empty());
    }

    #[test]
    fn enforces_aggregate_max_output_bytes_across_extends_children() {
        let mut derived = String::new();
        for idx in 1..=20 {
            derived.push_str(&format!(
                "    (symbol \"Device:R_Copy_{idx}\" (extends \"R\") (property \"Value\" \"R_{idx}\" (at 0 -2.54 0) (effects (font (size 1.27 1.27)))))\n"
            ));
        }
        let sch = format!(
            r#"(kicad_sch
  (version 20231120)
  (generator "eeschema")
  (lib_symbols
    (symbol "Device:R"
      (in_bom yes)
      (property "Reference" "R" (at 0 0 0) (effects (font (size 1.27 1.27))))
      (property "Value" "R" (at 0 -2.54 0) (effects (font (size 1.27 1.27))))
      (symbol "R_0_1"
        (rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none)))
      )
    )
{derived}  )
)"#
        );
        let limit = 1400;
        let extracted = extract_schematic_library_symbols(&sch, limit).unwrap();
        let total_bytes: usize = extracted.symbols.iter().map(|s| s.kicad_sym.len()).sum();
        assert!(
            total_bytes <= limit,
            "total bytes {total_bytes} exceeded {limit}"
        );
        assert!(
            extracted.symbols.len() < 21,
            "expected truncation before all 21 symbols"
        );
        assert!(
            extracted
                .warnings
                .iter()
                .any(|w| w.contains("Stopped extracting embedded schematic symbols")),
            "expected quota warning, got {:?}",
            extracted.warnings
        );
    }
}
