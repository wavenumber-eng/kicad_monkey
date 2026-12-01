//! Balanced library-table decoding and typed row authoring. Applications choose
//! which existing rows to retain; their complete original forms are preserved.

use crate::sexpr::{self, Error, ErrorKind, Sexp};
use crate::sexpr_projection::StructuralIndex;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableKind {
    Symbol,
    Footprint,
}

impl TableKind {
    pub fn head(self) -> &'static str {
        match self {
            Self::Symbol => "sym_lib_table",
            Self::Footprint => "fp_lib_table",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LibraryEntry {
    pub name: String,
    pub library_type: String,
    pub uri: String,
    pub options: String,
    pub description: String,
    pub hidden: bool,
}

#[derive(Clone, Debug)]
pub struct ExistingEntry<'a> {
    pub name: String,
    pub library_type: String,
    pub uri: String,
    pub source: &'a str,
}

pub struct LibraryTableView<'a> {
    kind: TableKind,
    entries: Vec<ExistingEntry<'a>>,
}

impl<'a> LibraryTableView<'a> {
    pub fn parse(source: &'a str, kind: TableKind) -> Result<Self, Error> {
        let root = sexpr::parse(source)?;
        if list(&root)
            .and_then(|values| values.first())
            .and_then(scalar)
            != Some(kind.head())
        {
            return Err(invalid("Unexpected KiCad library-table root"));
        }
        let index = StructuralIndex::new(source)?;
        let mut entries: Vec<ExistingEntry<'a>> = Vec::new();
        let mut positions = std::collections::HashMap::<String, usize>::new();
        for form in index
            .forms()
            .iter()
            .filter(|form| form.depth == 1 && form.head.as_deref() == Some("lib"))
        {
            let raw = form.text(source)?;
            let value = sexpr::parse(raw)?;
            let name = field(&value, "name").unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let entry = ExistingEntry {
                name: name.into(),
                library_type: field(&value, "type").unwrap_or_default().into(),
                uri: field(&value, "uri").unwrap_or_default().into(),
                source: raw,
            };
            if let Some(&prior) = positions.get(name) {
                entries[prior] = entry;
            } else {
                positions.insert(name.to_owned(), entries.len());
                entries.push(entry);
            }
        }
        Ok(Self { kind, entries })
    }

    pub fn entries(&self) -> &[ExistingEntry<'a>] {
        &self.entries
    }

    pub fn render(&self, generated: &[LibraryEntry], retained: &[usize]) -> Result<String, Error> {
        let mut result = format!("({}\n (version 7)\n", self.kind.head());
        for entry in generated {
            result.push_str("  ");
            result.push_str(&render_entry(entry)?);
            result.push('\n');
        }
        for &index in retained {
            let entry = self
                .entries
                .get(index)
                .ok_or_else(|| invalid("Library-table retained index is out of range"))?;
            result.push_str("  ");
            result.push_str(entry.source);
            result.push('\n');
        }
        result.push_str(")\n");
        Ok(result)
    }
}

pub fn render_entry(entry: &LibraryEntry) -> Result<String, Error> {
    let mut fields = vec![Sexp::Atom("lib".into())];
    for (name, value) in [
        ("name", &entry.name),
        ("type", &entry.library_type),
        ("uri", &entry.uri),
        ("options", &entry.options),
        ("descr", &entry.description),
    ] {
        fields.push(Sexp::List(vec![
            Sexp::Atom(name.into()),
            Sexp::Quoted(value.clone()),
        ]));
    }
    if entry.hidden {
        fields.push(Sexp::List(vec![Sexp::Atom("hidden".into())]));
    }
    sexpr::build(&Sexp::List(fields))
}

fn scalar(value: &Sexp) -> Option<&str> {
    match value {
        Sexp::Atom(text) | Sexp::Quoted(text) => Some(text),
        _ => None,
    }
}

fn field<'a>(root: &'a Sexp, name: &str) -> Option<&'a str> {
    list(root)?
        .iter()
        .filter_map(list)
        .find(|values| values.first().and_then(scalar) == Some(name))?
        .get(1)
        .and_then(scalar)
}

fn list(value: &Sexp) -> Option<&[Sexp]> {
    match value {
        Sexp::List(values) => Some(values),
        _ => None,
    }
}

fn invalid(message: &'static str) -> Error {
    Error::build(ErrorKind::InvalidBuildValue, message)
}
