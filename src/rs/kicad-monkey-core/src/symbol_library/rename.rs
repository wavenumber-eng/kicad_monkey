use super::*;
use crate::sexpr::{Sexp, build_with_limit};

impl SymbolLibraryView<'_> {
    /// Rename one exact stored root and its direct owned unit identifiers only.
    ///
    /// Names are decoded S-expression scalars, not escaped library-item names.
    /// Unsupported LIB_ID or owned-unit spellings refuse this mutation without
    /// tightening the read-only view. Fields, inheritance and unknown forms stay
    /// byte-for-byte unchanged.
    pub fn rename_symbol(
        &self,
        old_stored_name: &str,
        new_stored_name: &str,
        max_output_bytes: usize,
    ) -> Result<SymbolLibraryEdit, Error> {
        let index = self.unique_symbol(old_stored_name)?;
        let old_item = item_prefix(old_stored_name, index.root.start)?;
        let new_item = item_prefix(new_stored_name, index.root.start)?;
        reject_destination(self, index, new_stored_name, &new_item)?;
        let mut edits = vec![(
            header_value_range(self.source, &index.root)?,
            quoted(new_stored_name, max_output_bytes)?,
        )];
        append_units(self.source, index, &old_item, &new_item, &mut edits)?;
        if old_stored_name == new_stored_name {
            check_unchanged_budget(self.source, max_output_bytes)?;
            return unchanged(self.source);
        }
        let patches = edits
            .iter()
            .map(|(range, replacement)| Patch::new(range.start, range.end, replacement.clone()))
            .collect::<Vec<_>>();
        Ok(SymbolLibraryEdit {
            source: apply_patches_with_limit(self.source, &patches, max_output_bytes)?,
            changed: true,
        })
    }
}

// KiCad 10.0.6 LIB_ID::Parse splits at the first colon. Its schematic reader
// additionally normalizes {slash}. This private ownership projection does not
// change the public source view or the requested stored root token.
pub(crate) fn item_prefix(name: &str, position: Position) -> Result<Cow<'_, str>, Error> {
    let normalized = slash_name(name);
    let item = normalized
        .split_once(':')
        .map_or(normalized.as_ref(), |(_, item)| item);
    if item.is_empty() || item.contains([':', '\t', '\n', '\r', '\\', '<', '>', '"', '\0']) {
        return Err(source_error(
            "Unsupported symbol library identifier",
            position,
        ));
    }
    Ok(Cow::Owned(item.to_owned()))
}

fn reject_destination(
    view: &SymbolLibraryView<'_>,
    selected: &SymbolIndex,
    name: &str,
    item: &str,
) -> Result<(), Error> {
    for index in &view.symbols {
        if index.root.range == selected.root.range {
            continue;
        }
        let other_name = header_value(view.source, &index.root)?;
        let same_item =
            item_prefix(&other_name, index.root.start).is_ok_and(|other_item| other_item == item);
        if other_name == name || same_item {
            return Err(source_error(
                "Symbol destination name already exists",
                index.root.start,
            ));
        }
    }
    Ok(())
}

fn append_units(
    source: &str,
    index: &SymbolIndex,
    old_item: &str,
    new_item: &str,
    edits: &mut Vec<(Range<usize>, String)>,
) -> Result<(), Error> {
    let selector = Selector {
        paths: Some(BTreeSet::from([vec!["symbol".into(), "symbol".into()]])),
        min_depth: Some(1),
        max_depth: Some(1),
        ..Selector::default()
    };
    let text = index.root.text(source)?;
    let spans = scan_form_spans(text, &selector).map_err(|e| rebase_error(e, &index.root))?;
    let mut names = BTreeSet::new();
    for span in spans {
        let name = header_value(text, &span).map_err(|e| rebase_error(e, &index.root))?;
        let normalized = slash_name(&name);
        let suffix = owned_suffix(&normalized, old_item, index.root.start)?;
        if !names.insert(normalized.to_string()) {
            return Err(source_error(
                "Owned symbol unit name is ambiguous",
                index.root.start,
            ));
        }
        if old_item == new_item {
            continue;
        }
        let range = header_value_range(text, &span).map_err(|e| rebase_error(e, &index.root))?;
        edits.push((
            (index.root.range.start + range.start)..(index.root.range.start + range.end),
            quoted(&format!("{new_item}{suffix}"), usize::MAX)?,
        ));
    }
    Ok(())
}

pub(super) fn owned_suffix<'a>(
    name: &'a str,
    prefix: &str,
    position: Position,
) -> Result<&'a str, Error> {
    let suffix = name.strip_prefix(prefix).and_then(|s| s.strip_prefix('_'));
    let valid = suffix.is_some_and(|suffix| {
        let parts = suffix.split('_').collect::<Vec<_>>();
        parts.len() == 2 && parts.iter().all(|part| signed_digits(part))
    });
    if !valid {
        return Err(source_error(
            "Unsupported owned symbol unit identifier",
            position,
        ));
    }
    Ok(&name[prefix.len()..])
}

pub(super) fn slash_name(name: &str) -> Cow<'_, str> {
    if name.contains("{slash}") {
        Cow::Owned(name.replace("{slash}", "/"))
    } else {
        Cow::Borrowed(name)
    }
}

fn signed_digits(value: &str) -> bool {
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

fn quoted(value: &str, limit: usize) -> Result<String, Error> {
    build_with_limit(&Sexp::Quoted(value.to_owned()), limit)
}

fn check_unchanged_budget(source: &str, limit: usize) -> Result<(), Error> {
    if source.len() > limit {
        return Err(Error::build(
            ErrorKind::ResourceLimit,
            "Renamed source exceeds max_output_bytes",
        ));
    }
    Ok(())
}
