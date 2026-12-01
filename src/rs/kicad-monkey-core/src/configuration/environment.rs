//! Explicit-input counterpart of KiCadEnvironment's user configuration discovery.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Platform {
    Windows,
    Linux,
    Macos,
}

/// APPDATA on Windows, HOME on Linux/macOS. No additional environment-variable
/// precedence is introduced. Callers capture the selected process inputs.
pub fn config_base(
    platform: Platform,
    app_data: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    match platform {
        Platform::Windows => app_data
            .filter(|path| !path.as_os_str().is_empty())
            .map(|path| path.join("kicad")),
        Platform::Linux => home.map(|path| path.join(".config/kicad")),
        Platform::Macos => home.map(|path| path.join("Library/Preferences/kicad")),
    }
}

/// A version directory has exactly two nonempty decimal components.
pub fn version_pair(name: &str) -> Option<(String, String)> {
    let (major, minor) = name.split_once('.')?;
    if major.is_empty()
        || minor.is_empty()
        || !major.bytes().all(|v| v.is_ascii_digit())
        || !minor.bytes().all(|v| v.is_ascii_digit())
    {
        return None;
    }
    Some((digits(major), digits(minor)))
}

fn digits(value: &str) -> String {
    let value = value.trim_start_matches('0');
    if value.is_empty() {
        "0".into()
    } else {
        value.into()
    }
}

fn compare(left: &str, right: &str) -> std::cmp::Ordering {
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

/// Return existing version directories in numeric order. Missing base is empty;
/// an unreadable base is an error, never evidence that no configuration exists.
pub fn config_paths(base: &Path, min_major: u64) -> std::io::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(base) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(version) = name.to_str().and_then(version_pair) else {
            continue;
        };
        if compare(&version.0, &min_major.to_string()).is_ge() && entry.path().is_dir() {
            paths.push((version, entry.path()));
        }
    }
    paths.sort_by(|(left, _), (right, _)| {
        compare(&left.0, &right.0).then_with(|| compare(&left.1, &right.1))
    });
    Ok(paths.into_iter().map(|(_, path)| path).collect())
}
