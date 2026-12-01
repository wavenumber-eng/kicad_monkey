//! Explicit host model lookup, mirroring Python's KiCadModelResolver.
//! Installed-KiCad discovery is host work. No process environment is read here.

use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use unicode_casefold::UnicodeCaseFold;

#[derive(Clone, Debug)]
pub struct KiCadModelSearchContext {
    pub variables: HashMap<String, String>,
    pub fallback_model_dir: Option<PathBuf>,
    pub search_dirs: Vec<PathBuf>,
    pub resolve_wrl_siblings: bool,
    pub max_search_entries: usize,
}

impl Default for KiCadModelSearchContext {
    fn default() -> Self {
        Self {
            variables: HashMap::new(),
            fallback_model_dir: None,
            search_dirs: vec![],
            resolve_wrl_siblings: true,
            max_search_entries: 20_000,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KiCadModelResolutionStatus {
    Resolved,
    Missing,
    VariableUnresolved,
}

pub struct KiCadModelResolution {
    pub authored_locator: String,
    pub status: KiCadModelResolutionStatus,
    pub resolved_name: Option<String>,
    pub payload: Option<Vec<u8>>,
    pub via_sibling: bool,
    pub standard_library_reference: bool,
}

impl std::fmt::Debug for KiCadModelResolution {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("KiCadModelResolution")
            .field("authored_locator", &self.authored_locator)
            .field("status", &self.status)
            .field("resolved_name", &self.resolved_name)
            .field("payload_bytes", &self.payload.as_ref().map(Vec::len))
            .field("via_sibling", &self.via_sibling)
            .field(
                "standard_library_reference",
                &self.standard_library_reference,
            )
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct KiCadModelResolver {
    context: KiCadModelSearchContext,
}

impl KiCadModelResolver {
    pub fn from_context(context: &KiCadModelSearchContext) -> Result<Self, String> {
        if context.max_search_entries == 0 {
            return Err("KiCad model search entry limit must be positive".into());
        }
        Ok(Self {
            context: context.clone(),
        })
    }

    pub fn context(&self) -> KiCadModelSearchContext {
        self.context.clone()
    }

    #[allow(
        clippy::cognitive_complexity,
        reason = "3D model resolver evaluates KiCad env vars, project roots, and fallback search roots explicitly"
    )]
    pub fn resolve(
        &self,
        authored_locator: &str,
        project_root: Option<&Path>,
        max_bytes: usize,
    ) -> Result<KiCadModelResolution, String> {
        if max_bytes == 0 {
            return Err("KiCad model byte limit must be positive".into());
        }
        let locator = authored_locator.trim();
        let standard = standard_reference(locator);
        let (primary, unresolved) =
            expand_model_path(locator, project_root, &self.context.variables);
        let mut candidates = Vec::new();
        if let Some(primary) = primary {
            candidates.push(primary);
        }
        // Tail fallback deliberately supports leading ${NAME}, not $NAME/%NAME%.
        if let Some(tail) = leading_variable_tail(locator) {
            if standard && let Some(root) = &self.context.fallback_model_dir {
                candidates.push(root.join(tail));
            }
            candidates.extend(self.context.search_dirs.iter().map(|root| root.join(tail)));
        }
        let mut non_step = None;
        for candidate in &candidates {
            if let Some(found) = existing_model_file(candidate, self.context.resolve_wrl_siblings) {
                if is_step(&found.0) {
                    return self.read(locator, found, standard, max_bytes);
                }
                if non_step.is_none() {
                    non_step = Some(found);
                }
            }
        }
        if let Some(found) = non_step {
            return self.read(locator, found, standard, max_bytes);
        }
        let normalized = locator.replace('\\', "/");
        if !normalized.is_empty() && !normalized.contains('/') && !normalized.contains("${") {
            let mut matches = HashMap::new();
            let mut visited = 0;
            let wanted: String = normalized.case_fold().collect();
            for root in &self.context.search_dirs {
                let mut single = root.is_file().then(|| root.clone());
                let mut directories = if root.is_dir() {
                    vec![fs::read_dir(root).map_err(safe_io_error)?]
                } else {
                    vec![]
                };
                loop {
                    let candidate = if let Some(single) = single.take() {
                        single
                    } else if let Some(entries) = directories.last_mut() {
                        match entries.next() {
                            Some(entry) => entry.map_err(safe_io_error)?.path(),
                            None => {
                                directories.pop();
                                continue;
                            }
                        }
                    } else {
                        break;
                    };
                    visited += 1;
                    if visited > self.context.max_search_entries {
                        return Err("KiCad model search exceeds entry limit".into());
                    }
                    // Like Path.rglob: count all entries, do not descend symlink dirs.
                    if candidate.is_dir() && !candidate.is_symlink() {
                        directories.push(fs::read_dir(&candidate).map_err(safe_io_error)?);
                    }
                    if candidate.is_file()
                        && candidate.file_name().is_some_and(|name| {
                            name.to_string_lossy().case_fold().collect::<String>() == wanted
                        })
                        && let Some(found) =
                            existing_model_file(&candidate, self.context.resolve_wrl_siblings)
                    {
                        let identity = found.0.canonicalize().map_err(safe_io_error)?;
                        matches.insert(identity, found);
                    }
                }
            }
            if matches.len() > 1 {
                return Err(format!(
                    "Ambiguous KiCad external model: {} candidates",
                    matches.len()
                ));
            }
            if let Some(found) = matches.into_values().next() {
                return self.read(locator, found, standard, max_bytes);
            }
        }
        Ok(KiCadModelResolution {
            authored_locator: locator.into(),
            status: if candidates.is_empty() && unresolved {
                KiCadModelResolutionStatus::VariableUnresolved
            } else {
                KiCadModelResolutionStatus::Missing
            },
            resolved_name: None,
            payload: None,
            via_sibling: false,
            standard_library_reference: standard,
        })
    }

    fn read(
        &self,
        locator: &str,
        (path, via_sibling): (PathBuf, bool),
        standard: bool,
        max_bytes: usize,
    ) -> Result<KiCadModelResolution, String> {
        let file = fs::File::open(&path).map_err(safe_io_error)?;
        if file.metadata().map_err(safe_io_error)?.len() > max_bytes as u64 {
            return Err("KiCad external model exceeds file limit".into());
        }
        let mut payload = Vec::new();
        file.take((max_bytes as u64).saturating_add(1))
            .read_to_end(&mut payload)
            .map_err(safe_io_error)?;
        if payload.is_empty() || payload.len() > max_bytes {
            return Err("KiCad external model is empty or exceeds file limit".into());
        }
        Ok(KiCadModelResolution {
            authored_locator: locator.into(),
            status: KiCadModelResolutionStatus::Resolved,
            resolved_name: path
                .file_name()
                .map(|value| value.to_string_lossy().into_owned()),
            payload: Some(payload),
            via_sibling,
            standard_library_reference: standard,
        })
    }
}

fn safe_io_error(error: std::io::Error) -> String {
    format!(
        "Failed to read KiCad external model; operating-system error {}",
        error
            .raw_os_error()
            .map(|value| value.to_string())
            .unwrap_or_else(|| "unknown".into())
    )
}

fn is_step(path: &Path) -> bool {
    path.extension().is_some_and(|value| {
        matches!(
            value.to_string_lossy().to_ascii_lowercase().as_str(),
            "step" | "stp"
        )
    })
}

fn existing_model_file(path: &Path, siblings: bool) -> Option<(PathBuf, bool)> {
    if siblings
        && path
            .extension()
            .is_some_and(|value| value.eq_ignore_ascii_case("wrl"))
    {
        for extension in ["step", "stp"] {
            let candidate = path.with_extension(extension);
            if candidate.is_file() {
                return Some((candidate, true));
            }
        }
    }
    path.is_file().then(|| (path.to_owned(), false))
}

fn leading_variable_tail(locator: &str) -> Option<&str> {
    let variable = locator.strip_prefix("${")?;
    let (_, tail) = variable.split_once('}')?;
    if variable.starts_with('}') {
        return None;
    }
    Some(tail.strip_prefix(['/', '\\']).unwrap_or(tail))
}

fn standard_reference(locator: &str) -> bool {
    let Some(variable) = locator
        .strip_prefix("${")
        .and_then(|value| value.split_once('}').map(|pair| pair.0))
    else {
        return false;
    };
    variable == "KISYS3DMOD"
        || variable
            .strip_prefix("KICAD")
            .and_then(|value| value.strip_suffix("_3DMODEL_DIR"))
            .is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
            })
}

fn expand_model_path(
    locator: &str,
    project_root: Option<&Path>,
    variables: &HashMap<String, String>,
) -> (Option<PathBuf>, bool) {
    let mut expanded = String::new();
    let mut unresolved = false;
    let mut position = 0;
    while position < locator.len() {
        let remaining = &locator[position..];
        let variable = if let Some(value) = remaining.strip_prefix("${") {
            value
                .find('}')
                .filter(|end| *end > 0)
                .map(|end| (&value[..end], end + 3))
        } else if let Some(value) = remaining.strip_prefix('%') {
            value
                .find('%')
                .filter(|end| *end > 0)
                .map(|end| (&value[..end], end + 2))
        } else if let Some(value) = remaining.strip_prefix('$') {
            let length = value
                .bytes()
                .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
                .count();
            (length > 0
                && (value.as_bytes()[0].is_ascii_alphabetic() || value.as_bytes()[0] == b'_'))
                .then(|| (&value[..length], length + 1))
        } else {
            None
        };
        if let Some((name, length)) = variable {
            let value = if name == "KIPRJMOD" {
                project_root.map(|root| root.to_string_lossy().into_owned())
            } else {
                variables.get(name).cloned()
            };
            if let Some(value) = value {
                expanded.push_str(&value);
            } else {
                unresolved = true;
                expanded.push_str(&remaining[..length]);
            }
            position += length;
        } else {
            let character = remaining.chars().next().expect("nonempty remainder");
            expanded.push(character);
            position += character.len_utf8();
        }
    }
    if unresolved {
        return (None, true);
    }
    let path = PathBuf::from(&expanded);
    if !path.is_absolute() && !expanded.is_empty() {
        return (project_root.map(|root| root.join(path)), false);
    }
    (Some(path), false)
}
