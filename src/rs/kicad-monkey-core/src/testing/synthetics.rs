//! Find KiCad Monkey's synthetic test cases.
//!
//! Synthetic cases are small KiCad projects authored for one feature. They
//! live in git at `tests/cases/<topic>/<case>/` in the KiCad Monkey source
//! tree, and each one is a whole project:
//!
//! - `input/` holds the `.kicad_pro`, the `.kicad_sch` and the `.kicad_pcb`
//!   (the board may be blank);
//! - `reference_output/` holds the checked-in kicad-cli references, when the
//!   case has any;
//! - `output/` is ignored by git and holds results for people to look at;
//! - `case_metadata.json` describes the case, hashes its files and records
//!   the kicad-cli version that made the references.
//!
//! `WN_KICAD_SYNTHETICS` names the folder that holds the topics. When it is
//! unset or blank, the in-repo `tests/cases` folder is used, so the cases can
//! move later by changing only the variable. Python has the same resolver,
//! `kicad_monkey.testing.synthetics`, and the two behave alike.
//!
//! Cases are shared test input: a test that runs kicad-cli (which writes a
//! `.kicad_prl` next to any project it opens) or writes anything else copies
//! the input to a temporary folder first.

use std::ffi::OsStr;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The environment variable that names the synthetic cases folder.
pub const SYNTHETICS_ENV: &str = "WN_KICAD_SYNTHETICS";
/// The file that makes a `<topic>/<case>/` folder a case.
pub const CASE_METADATA_FILE: &str = "case_metadata.json";
/// Trimmed from both ends of the variable's value.
const BLANKS: [char; 4] = [' ', '\t', '\r', '\n'];

/// `tests/cases` of the KiCad Monkey source tree this crate was built from.
#[must_use]
pub fn default_synthetic_cases_root() -> PathBuf {
    let mut root = PathBuf::new();
    for component in Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/cases")
        .components()
    {
        match component {
            Component::ParentDir => {
                root.pop();
            }
            Component::CurDir => {}
            other => root.push(other.as_os_str()),
        }
    }
    root
}

/// The synthetic cases folder for a `WN_KICAD_SYNTHETICS` value.
///
/// `value` is the variable's value, or `None` when it is unset. An unset
/// value, or one of only spaces, tabs and line breaks, selects
/// [`default_synthetic_cases_root`]. Any other value, with those characters
/// trimmed from both ends, must be an absolute path. The folder must exist.
///
/// # Errors
///
/// `InvalidInput` for a relative or non-Unicode value, `NotFound` when the
/// folder does not exist.
pub fn resolve_synthetic_cases_root(value: Option<&OsStr>) -> io::Result<PathBuf> {
    let text = match value {
        None => "",
        Some(value) => value.to_str().ok_or_else(|| {
            invalid_input(format!(
                "{SYNTHETICS_ENV} is not valid Unicode: {}",
                value.to_string_lossy()
            ))
        })?,
    }
    .trim_matches(BLANKS);
    let root = if text.is_empty() {
        default_synthetic_cases_root()
    } else {
        let root = Path::new(text);
        if !root.is_absolute() {
            return Err(invalid_input(format!(
                "{SYNTHETICS_ENV} must be an absolute path: {text}"
            )));
        }
        root.components().collect()
    };
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "KiCad synthetic cases folder not found: {} \
                 (set {SYNTHETICS_ENV} to the folder that holds <topic>/<case>/)",
                root.display()
            ),
        ));
    }
    Ok(root)
}

/// The synthetic cases folder that `WN_KICAD_SYNTHETICS` selects.
///
/// # Errors
///
/// As [`resolve_synthetic_cases_root`].
pub fn synthetic_cases_root() -> io::Result<PathBuf> {
    resolve_synthetic_cases_root(std::env::var_os(SYNTHETICS_ENV).as_deref())
}

/// The `<topic>/<case>/` folder, which holds `case_metadata.json`.
///
/// # Errors
///
/// `InvalidInput` when `topic` or `case` is not a plain folder name (ASCII
/// letters, digits, `_` and `-`), `NotFound` when the folder or its
/// metadata does not exist, and the errors of [`synthetic_cases_root`].
pub fn synthetic_case(topic: &str, case: &str) -> io::Result<PathBuf> {
    check_name(topic, "topic")?;
    check_name(case, "case")?;
    let case_dir = synthetic_cases_root()?.join(topic).join(case);
    if !case_dir.join(CASE_METADATA_FILE).is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("KiCad synthetic case not found: {}", case_dir.display()),
        ));
    }
    Ok(case_dir)
}

/// Enumerate every `<topic>/<case>/` folder holding `case_metadata.json`,
/// sorted by `(topic, case)`. When `topic` is `Some`, filters to that topic.
///
/// # Errors
///
/// `InvalidInput` when `topic` is not a plain folder name, or any I/O error
/// from [`synthetic_cases_root`] or directory traversal.
pub fn iter_synthetic_cases(topic: Option<&str>) -> io::Result<Vec<PathBuf>> {
    let root = synthetic_cases_root()?;
    let topic_dirs: Vec<PathBuf> = match topic {
        Some(name) => {
            check_name(name, "topic")?;
            let dir = root.join(name);
            if dir.is_dir() { vec![dir] } else { Vec::new() }
        }
        None => {
            let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect();
            dirs.sort();
            dirs
        }
    };
    let mut out = Vec::new();
    for topic_dir in topic_dirs {
        let mut cases: Vec<PathBuf> = std::fs::read_dir(&topic_dir)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && path.join(CASE_METADATA_FILE).is_file())
            .collect();
        cases.sort();
        out.extend(cases);
    }
    Ok(out)
}

fn check_name(name: &str, label: &str) -> io::Result<()> {
    let plain = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if plain {
        Ok(())
    } else {
        Err(invalid_input(format!(
            "synthetic case {label} must be a plain folder name: \"{name}\""
        )))
    }
}

fn invalid_input(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
