//! Exact selected-symbol edits, independent of application property policy.

use super::{Error, LibraryEdit, finish, invalid, root_and_spans};
use crate::sexpr::{Lexer, Patch, Sexp, Token, TokenKind, build_with_limit, decode_quoted};
use crate::sexpr_projection::FormSpan;
use crate::symbol_authoring::{
    AuthoredSymbol, AuthoredSymbolLibrary, AuthoredSymbolProperty, SymbolAuthoringLimits,
};
use std::collections::HashSet;

/// One direct Source property, including its exact decoded spelling.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolPropertyValue {
    pub name: String,
    pub value: String,
}

/// An explicit update or insertion selected by the caller.
///
/// `Some(existing_name)` must identify exactly one direct Source property; only
/// its value scalar is changed, using `property.value`. Its name, presentation,
/// private flag and unknown forms are retained. `None` inserts the complete
/// typed property and refuses an existing exact name. Case-fold matching,
/// default presentation and application metadata policy belong to the caller.
#[derive(Clone, Debug)]
pub struct SymbolPropertyUpdate<'a> {
    pub existing_name: Option<&'a str>,
    pub property: &'a AuthoredSymbolProperty,
}

/// Read only direct properties of one uniquely and exactly named root symbol.
/// Duplicates are returned in Source order so the caller cannot mistake an
/// ambiguous property for a unique match. Inherited properties are not merged.
pub fn symbol_property_values(
    source: &str,
    symbol_name: &str,
) -> Result<Vec<SymbolPropertyValue>, Error> {
    let (_, spans) = root_and_spans(source, &["kicad_symbol_lib"])?;
    let symbol = unique_symbol(source, &spans, symbol_name)?;
    Ok(properties(source, &spans, symbol)?
        .into_iter()
        .map(|property| property.value)
        .collect())
}

/// Prepare every requested edit before patching one selected symbol. Existing
/// property values are byte patches; inserted properties use the existing
/// typed symbol authoring validator and writer. Unknown and unselected bytes
/// survive, including other members of a complete library.
pub fn upsert_symbol_properties(
    source: &str,
    symbol_name: &str,
    updates: &[SymbolPropertyUpdate<'_>],
    limits: SymbolAuthoringLimits,
) -> Result<LibraryEdit, Error> {
    let (_, spans) = root_and_spans(source, &["kicad_symbol_lib"])?;
    let symbol = unique_symbol(source, &spans, symbol_name)?;
    let existing = properties(source, &spans, symbol)?;
    let mut selected = HashSet::new();
    let mut names = existing
        .iter()
        .map(|property| property.value.name.as_str())
        .collect::<HashSet<_>>();
    let mut patches = Vec::new();
    let mut inserted = Vec::new();
    for update in updates {
        if update.property.value.contains('\0') {
            return Err(invalid("Property value contains a NUL character"));
        }
        if let Some(name) = update.existing_name {
            if !selected.insert(name) {
                return Err(invalid("A property was selected more than once"));
            }
            let matches = existing
                .iter()
                .filter(|property| property.value.name == name)
                .collect::<Vec<_>>();
            let [property] = matches.as_slice() else {
                return Err(invalid("Selected Source property is absent or ambiguous"));
            };
            if property.value.value != update.property.value {
                patches.push(Patch::new(
                    property.value_range.start,
                    property.value_range.end,
                    build_with_limit(
                        &Sexp::Quoted(update.property.value.clone()),
                        limits.max_output_bytes,
                    )?,
                ));
            }
        } else {
            if !names.insert(update.property.name.as_str()) {
                return Err(invalid("Inserted property name already exists"));
            }
            inserted.push(update.property.clone());
        }
    }
    if !inserted.is_empty() {
        let text = authored_properties(inserted, limits)?;
        let offset = direct_children(&spans, symbol)
            .find(|span| span.head.as_deref() == Some("symbol"))
            .map_or(symbol.range.end - 1, |span| span.range.start);
        patches.push(Patch::new(offset, offset, text));
    }
    finish(source, &patches, limits.max_output_bytes)
}

/// Materialize the selected positive unit as unit 1 in one symbol's exact
/// inheritance chain. Unit 0 and all body styles survive. Other recognized
/// positive units are removed; unknown/non-owned forms and unrelated library
/// members retain their exact bytes. Source identifiers are exact decoded
/// names; no implicit aliases or case-fold lookup are performed.
///
/// Unit 1 is an exact no-op after validating the unique selected root, matching
/// the existing remote placement convention. Other selections require an
/// unambiguous, complete, acyclic parent chain and at least one matching unit.
/// This does not flatten inheritance, rename root symbols or project geometry.
pub fn materialize_symbol_unit(
    source: &str,
    symbol_name: &str,
    selected_unit: u32,
    max_output_bytes: usize,
) -> Result<LibraryEdit, Error> {
    if selected_unit == 0 {
        return Err(invalid("Selected unit must be positive"));
    }
    let (_, spans) = root_and_spans(source, &["kicad_symbol_lib"])?;
    let selected = unique_symbol(source, &spans, symbol_name)?;
    if selected_unit == 1 {
        return finish(source, &[], max_output_bytes);
    }
    let chain = inheritance_chain(source, &spans, selected)?;
    let mut patches = Vec::new();
    let mut found = false;
    for symbol in chain {
        let name = header_scalar(source, symbol, 0)?.0;
        let owner = crate::symbol_library::item_prefix(&name, symbol.start)?;
        let mut retained_names = HashSet::new();
        for child in
            direct_children(&spans, symbol).filter(|span| span.head.as_deref() == Some("symbol"))
        {
            let (child_name, range) = header_scalar(source, child, 0)?;
            let Some((prefix, unit, style)) = owned_unit(&owner, &child_name) else {
                if !retained_names.insert(child_name.replace("{slash}", "/")) {
                    return Err(invalid("Retained symbol body name is ambiguous"));
                }
                continue;
            };
            if unit != 0 && unit != selected_unit {
                patches.push(Patch::new(child.range.start, child.range.end, ""));
                continue;
            }
            let next = if unit == selected_unit {
                found = true;
                format!("{prefix}_1_{style}")
            } else {
                child_name.clone()
            };
            if !retained_names.insert(next.replace("{slash}", "/")) {
                return Err(invalid("Materialized symbol body name is ambiguous"));
            }
            if next != child_name {
                patches.push(Patch::new(
                    range.start,
                    range.end,
                    build_with_limit(&Sexp::Quoted(next), max_output_bytes)?,
                ));
            }
        }
    }
    if !found {
        return Err(invalid(
            "Selected unit was not found in the inheritance chain",
        ));
    }
    finish(source, &patches, max_output_bytes)
}

struct Property {
    value: SymbolPropertyValue,
    value_range: std::ops::Range<usize>,
}

fn properties(source: &str, spans: &[FormSpan], symbol: &FormSpan) -> Result<Vec<Property>, Error> {
    direct_children(spans, symbol)
        .filter(|span| span.head.as_deref() == Some("property"))
        .map(|span| {
            let (name, _) = header_scalar(source, span, 0)?;
            let (value, value_range) = header_scalar(source, span, 1)?;
            Ok(Property {
                value: SymbolPropertyValue { name, value },
                value_range,
            })
        })
        .collect()
}

fn direct_children<'a>(
    spans: &'a [FormSpan],
    parent: &'a FormSpan,
) -> impl Iterator<Item = &'a FormSpan> {
    spans.iter().filter(move |span| {
        span.depth == parent.depth + 1
            && span.range.start > parent.range.start
            && span.range.end < parent.range.end
    })
}

fn unique_symbol<'a>(
    source: &str,
    spans: &'a [FormSpan],
    name: &str,
) -> Result<&'a FormSpan, Error> {
    let mut matched = None;
    for span in spans
        .iter()
        .filter(|span| span.depth == 1 && span.head.as_deref() == Some("symbol"))
    {
        if header_scalar(source, span, 0)?.0 == name {
            if matched.is_some() {
                return Err(invalid("Selected root symbol name is ambiguous"));
            }
            matched = Some(span);
        }
    }
    matched.ok_or_else(|| invalid("Selected root symbol is absent"))
}

fn inheritance_chain<'a>(
    source: &str,
    spans: &'a [FormSpan],
    selected: &'a FormSpan,
) -> Result<Vec<&'a FormSpan>, Error> {
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    let mut next = selected;
    loop {
        if !visited.insert(next.range.start) {
            return Err(invalid("Selected inheritance chain is cyclic"));
        }
        result.push(next);
        let parents = direct_children(spans, next)
            .filter(|span| span.head.as_deref() == Some("extends"))
            .collect::<Vec<_>>();
        match parents.as_slice() {
            [] => return Ok(result),
            [parent] => {
                let name = header_scalar(source, parent, 0)?.0;
                next = unique_symbol(source, spans, &name)?;
            }
            _ => return Err(invalid("Selected symbol has ambiguous inheritance")),
        }
    }
}

fn owned_unit<'a>(owner: &str, child: &'a str) -> Option<(&'a str, u32, &'a str)> {
    let mut parts = child.rsplitn(3, '_');
    let style = parts.next()?;
    let unit = parts.next()?;
    let prefix = parts.next()?;
    if prefix.replace("{slash}", "/") != owner {
        return None;
    }
    if unit.is_empty()
        || style.is_empty()
        || !unit.bytes().all(|byte| byte.is_ascii_digit())
        || !style.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some((prefix, unit.parse().ok()?, style))
}

fn header_scalar(
    source: &str,
    span: &FormSpan,
    index: usize,
) -> Result<(String, std::ops::Range<usize>), Error> {
    let mut lexer = Lexer::new(span.text(source)?);
    lexer.next().transpose()?;
    lexer.next().transpose()?;
    let mut token = lexer
        .next()
        .transpose()?
        .ok_or_else(|| invalid("Source form has no scalar"))?;
    if span.head.as_deref() == Some("property")
        && token.kind == TokenKind::Atom
        && token.lexeme == "private"
    {
        token = lexer
            .next()
            .transpose()?
            .ok_or_else(|| invalid("Private Source property has no name"))?;
    }
    for _ in 0..index {
        token = lexer
            .next()
            .transpose()?
            .ok_or_else(|| invalid("Source form has no requested scalar"))?;
    }
    let value = token_scalar(&token)?;
    let start = span.range.start + token.position.offset;
    Ok((value, start..start + token.lexeme.len()))
}

fn token_scalar(token: &Token<'_>) -> Result<String, Error> {
    match token.kind {
        TokenKind::QuotedString => Ok(decode_quoted(token.lexeme)),
        TokenKind::Atom => Ok(token.lexeme.into()),
        _ => Err(invalid("Expected a Source string scalar")),
    }
}

fn authored_properties(
    properties: Vec<AuthoredSymbolProperty>,
    limits: SymbolAuthoringLimits,
) -> Result<String, Error> {
    let mut symbol = AuthoredSymbol::new("source-property-insertion");
    symbol.properties = properties;
    let mut envelope = AuthoredSymbolLibrary::default();
    envelope.symbols.push(symbol);
    let emitted = envelope.canonical_text(limits)?;
    let (_, spans) = root_and_spans(&emitted, &["kicad_symbol_lib"])?;
    let mut text = String::new();
    for span in spans
        .iter()
        .filter(|span| span.depth == 2 && span.head.as_deref() == Some("property"))
    {
        text.push('\n');
        text.push_str(span.text(&emitted)?);
        text.push('\n');
    }
    Ok(text)
}
