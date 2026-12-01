//! Read-only, bounded host discovery for KiCad 3D model search paths.
//!
//! Mirrors Python `KiCadEnvironment` + `kicad_library_extraction._build_model_search`:
//! - Discovers installed KiCad `KICAD<major>_3DMODEL_DIR` directories and the highest
//!   non-`.99` `fallback_model_dir`.
//! - Reads user `environment.vars` and `system.extra_3d_search_dirs` from the latest
//!   non-`.99` `kicad_common.json` (`KICAD_CONFIG_HOME` -> platform config base).
//! - Overlays process environment variables (highest precedence).
//! - Enables `.wrl` -> sibling `.step`/`.stp` resolution by default.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::model_resolution::KiCadModelSearchContext;

const MAX_CONFIG_BYTES: usize = 4 * 1024 * 1024;
const MAX_DISCOVERY_ENTRIES: usize = 20_000;

/// Discover a [`KiCadModelSearchContext`] from the current host environment and optional project root.
///
/// Returns `(context, advisory_notes)` where `advisory_notes` lists non-fatal issues
/// encountered while inspecting optional KiCad config directories.
#[must_use]
pub fn discover_model_search_context(
    project_root: Option<&Path>,
) -> (KiCadModelSearchContext, Vec<String>) {
    let environment: HashMap<String, String> = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    let platform_roots = default_platform_install_roots();
    discover_model_search_context_from_env(project_root, &environment, &platform_roots)
}

/// Explicit-environment host discovery for deterministic testing and caller control.
#[must_use]
pub fn discover_model_search_context_from_env(
    _project_root: Option<&Path>,
    environment: &HashMap<String, String>,
    platform_install_roots: &[PathBuf],
) -> (KiCadModelSearchContext, Vec<String>) {
    let mut context = KiCadModelSearchContext {
        resolve_wrl_siblings: true,
        ..KiCadModelSearchContext::default()
    };
    let mut notes = Vec::new();
    let installations = discover_installations(environment, platform_install_roots, &mut notes);
    append_installation_defaults(&installations, platform_install_roots, &mut context);
    read_latest_config(environment, &mut context, &mut notes);
    // Process environment variables take precedence over install defaults & kicad_common.json.
    for (key, value) in environment {
        #[cfg(windows)]
        {
            let upper = key.to_ascii_uppercase();
            if upper != *key {
                context.variables.insert(upper, value.clone());
            }
        }
        context.variables.insert(key.clone(), value.clone());
    }
    (context, notes)
}

fn default_platform_install_roots() -> Vec<PathBuf> {
    if cfg!(windows) {
        vec![
            PathBuf::from(r"C:\Program Files\KiCad"),
            PathBuf::from(r"C:\Program Files (x86)\KiCad"),
        ]
    } else if cfg!(target_os = "macos") {
        vec![
            PathBuf::from("/Applications/KiCad"),
            PathBuf::from("/Applications/KiCad/KiCad.app/Contents/SharedSupport"),
        ]
    } else {
        vec![
            PathBuf::from("/usr"),
            PathBuf::from("/usr/local"),
            PathBuf::from("/app"),
        ]
    }
}

fn discover_installations(
    environment: &HashMap<String, String>,
    platform_install_roots: &[PathBuf],
    notes: &mut Vec<String>,
) -> BTreeMap<(u32, u32), PathBuf> {
    let mut installations = BTreeMap::new();
    for key in [
        "KICAD_EXE",
        "KICAD_CLI",
        "KICAD_INSTALL_ROOT",
        "KICAD_HOME",
        "KICAD_PATH",
    ] {
        if let Some(value) = env_value(environment, key) {
            add_installation(Path::new(value), &mut installations);
        }
    }
    let mut bases = Vec::new();
    if let Some(value) = env_value(environment, "LOCALAPPDATA") {
        bases.push(Path::new(value).join("Programs/KiCad"));
    }
    for key in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
        if let Some(value) = env_value(environment, key) {
            bases.push(Path::new(value).join("KiCad"));
        }
    }
    bases.extend_from_slice(platform_install_roots);
    for base in bases {
        add_installation(&base, &mut installations);
        for child in child_directories(&base, notes) {
            add_installation(&child, &mut installations);
        }
    }
    installations
}

fn model_dir_for_install(installation: &Path) -> Option<PathBuf> {
    let standard = installation.join("share/kicad/3dmodels");
    if standard.is_dir() {
        return Some(standard);
    }
    let flat = installation.join("3dmodels");
    if flat.is_dir() {
        return Some(flat);
    }
    None
}

fn append_installation_defaults(
    installations: &BTreeMap<(u32, u32), PathBuf>,
    platform_install_roots: &[PathBuf],
    context: &mut KiCadModelSearchContext,
) {
    for ((major, _minor), installation) in installations {
        if let Some(model_directory) = model_dir_for_install(installation) {
            context.variables.insert(
                format!("KICAD{major}_3DMODEL_DIR"),
                model_directory.to_string_lossy().into_owned(),
            );
        }
    }
    let fallback = installations
        .iter()
        .rev()
        .filter(|((_, minor), _)| *minor != 99)
        .find_map(|(_, installation)| model_dir_for_install(installation))
        .or_else(|| {
            installations
                .iter()
                .rev()
                .filter(|((_, minor), _)| *minor == 99)
                .find_map(|(_, installation)| model_dir_for_install(installation))
        });
    if let Some(dir) = fallback {
        context.fallback_model_dir = Some(dir);
    } else if !cfg!(windows) && !platform_install_roots.is_empty() {
        for base in platform_install_roots {
            if let Some(dir) = model_dir_for_install(base) {
                context.fallback_model_dir = Some(dir);
                break;
            }
        }
    }
}

fn config_base_from_env(environment: &HashMap<String, String>) -> Option<PathBuf> {
    if let Some(explicit) = env_value(environment, "KICAD_CONFIG_HOME") {
        return Some(PathBuf::from(explicit));
    }
    if cfg!(windows) {
        env_value(environment, "APPDATA").map(|value| Path::new(value).join("kicad"))
    } else if cfg!(target_os = "macos") {
        env_value(environment, "HOME")
            .map(|value| Path::new(value).join("Library/Preferences/kicad"))
    } else if let Some(xdg) = env_value(environment, "XDG_CONFIG_HOME") {
        Some(Path::new(xdg).join("kicad"))
    } else {
        env_value(environment, "HOME").map(|value| Path::new(value).join(".config/kicad"))
    }
}

fn read_latest_config(
    environment: &HashMap<String, String>,
    context: &mut KiCadModelSearchContext,
    notes: &mut Vec<String>,
) {
    let Some(base) = config_base_from_env(environment) else {
        return;
    };
    let mut versions = child_directories(&base, notes)
        .into_iter()
        .filter_map(|path| Some((version(&path)?, path)))
        .collect::<Vec<_>>();
    versions.sort_by_key(|(ver, _)| *ver);
    let selected = versions
        .iter()
        .rev()
        .find(|((_, minor), _)| *minor != 99)
        .or_else(|| versions.last());
    if let Some((_, directory)) = selected {
        read_config(&directory.join("kicad_common.json"), context, notes);
    }
}

fn env_value<'a>(environment: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    environment
        .get(key)
        .or_else(|| {
            environment
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, value)| value)
        })
        .map(String::as_str)
        .filter(|value| !value.is_empty())
}

fn version(path: &Path) -> Option<(u32, u32)> {
    let (major, minor) = path.file_name()?.to_str()?.split_once('.')?;
    if !major.bytes().all(|value| value.is_ascii_digit())
        || !minor.bytes().all(|value| value.is_ascii_digit())
    {
        return None;
    }
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn add_installation(candidate: &Path, installations: &mut BTreeMap<(u32, u32), PathBuf>) {
    let root = if candidate.is_file() {
        let Some(name) = candidate.file_name().and_then(|value| value.to_str()) else {
            return;
        };
        if !["kicad", "kicad.exe", "kicad-cli", "kicad-cli.exe"]
            .iter()
            .any(|value| name.eq_ignore_ascii_case(value))
        {
            return;
        }
        let Some(root) = candidate.parent().and_then(Path::parent) else {
            return;
        };
        root.to_owned()
    } else if candidate
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("bin"))
    {
        let Some(root) = candidate.parent() else {
            return;
        };
        root.to_owned()
    } else {
        candidate.to_owned()
    };
    if !["kicad", "kicad.exe", "kicad-cli", "kicad-cli.exe"]
        .iter()
        .any(|name| root.join("bin").join(name).is_file())
    {
        return;
    }
    if let Some(ver) = version(&root) {
        installations.entry(ver).or_insert(root);
    }
}

fn child_directories(root: &Path, notes: &mut Vec<String>) -> Vec<PathBuf> {
    if !root.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root) else {
        note(
            notes,
            "Optional KiCad installation/configuration directory could not be inspected.",
        );
        return Vec::new();
    };
    let mut result = Vec::new();
    for (index, entry) in entries.enumerate() {
        if index >= MAX_DISCOVERY_ENTRIES {
            note(
                notes,
                "Optional KiCad installation/configuration discovery reached its entry limit.",
            );
            break;
        }
        match entry {
            Ok(entry) if entry.path().is_dir() => result.push(entry.path()),
            Ok(_) => {}
            Err(_) => note(
                notes,
                "An optional KiCad installation/configuration entry could not be inspected.",
            ),
        }
    }
    result.sort();
    result
}

fn read_bounded_utf8(path: &Path, limit: usize) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    file.take((limit + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() > limit {
        return Err("exceeded size limit".to_owned());
    }
    String::from_utf8(buf).map_err(|e| e.to_string())
}

fn read_config(path: &Path, context: &mut KiCadModelSearchContext, notes: &mut Vec<String>) {
    if !path.is_file() {
        return;
    }
    let Ok(source) = read_bounded_utf8(path, MAX_CONFIG_BYTES) else {
        note(
            notes,
            "Optional KiCad model configuration could not be read within its input limit.",
        );
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&source) else {
        note(
            notes,
            "Malformed optional KiCad model configuration was ignored.",
        );
        return;
    };
    if !value.is_object() {
        return;
    }
    if let Some(rows) = value
        .pointer("/environment/vars")
        .and_then(serde_json::Value::as_object)
    {
        for (name, val) in rows {
            if let Some(text) = val.as_str() {
                context.variables.insert(name.clone(), text.to_owned());
            }
        }
    }
    if let Some(rows) = value
        .pointer("/system/extra_3d_search_dirs")
        .and_then(serde_json::Value::as_array)
    {
        for dir in rows {
            if let Some(text) = dir.as_str().filter(|s| !s.is_empty()) {
                let path = PathBuf::from(text);
                if !context.search_dirs.contains(&path) {
                    context.search_dirs.push(path);
                }
            }
        }
    }
}

fn note(notes: &mut Vec<String>, value: &str) {
    if !notes.iter().any(|existing| existing == value) {
        notes.push(value.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_resolution::KiCadModelResolver;

    #[test]
    fn host_discovery_reads_install_kicad_common_and_resolves_wrl_sibling() {
        let root = std::env::temp_dir().join(format!("km-model-host-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let install = root.join("KiCad/10.0");
        fs::create_dir_all(install.join("bin")).unwrap();
        fs::write(install.join("bin/kicad-cli.exe"), b"").unwrap();
        let model_dir = install.join("share/kicad/3dmodels/Resistor_SMD.3dshapes");
        fs::create_dir_all(&model_dir).unwrap();
        let step_file = model_dir.join("R_0603.step");
        fs::write(&step_file, b"ISO-10303-21;\nEND-ISO-10303-21;\n").unwrap();

        let custom_dir = root.join("custom_3d");
        fs::create_dir_all(&custom_dir).unwrap();
        let custom_step = custom_dir.join("CustomIC.step");
        fs::write(&custom_step, b"ISO-10303-21;\nEND-ISO-10303-21;\n").unwrap();

        let cfg_dir = root.join("cfg/10.0");
        fs::create_dir_all(&cfg_dir).unwrap();
        let kicad_common = serde_json::json!({
            "environment": { "vars": { "MY_3D_LIB": custom_dir.to_string_lossy() } },
            "system": { "extra_3d_search_dirs": [custom_dir.to_string_lossy()] }
        });
        fs::write(
            cfg_dir.join("kicad_common.json"),
            serde_json::to_vec_pretty(&kicad_common).unwrap(),
        )
        .unwrap();

        let mut env = HashMap::new();
        env.insert(
            "KICAD_CONFIG_HOME".to_owned(),
            root.join("cfg").to_string_lossy().into_owned(),
        );
        env.insert(
            "KICAD_INSTALL_ROOT".to_owned(),
            install.to_string_lossy().into_owned(),
        );

        let (ctx, notes) = discover_model_search_context_from_env(Some(&root), &env, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(ctx.resolve_wrl_siblings);
        assert_eq!(
            ctx.fallback_model_dir.as_deref(),
            Some(install.join("share/kicad/3dmodels").as_path())
        );

        let resolver = KiCadModelResolver::from_context(&ctx).unwrap();
        // Old KiCad 6 .wrl reference resolves via fallback_model_dir + .wrl -> .step sibling!
        let r_hit = resolver
            .resolve(
                "${KICAD6_3DMODEL_DIR}/Resistor_SMD.3dshapes/R_0603.wrl",
                Some(&root),
                1024,
            )
            .unwrap();
        assert_eq!(
            r_hit.status,
            crate::model_resolution::KiCadModelResolutionStatus::Resolved
        );
        assert_eq!(r_hit.resolved_name.as_deref(), Some("R_0603.step"));
        assert!(r_hit.via_sibling);
        assert!(r_hit.payload.is_some());

        // User kicad_common.json environment.vars resolves ${MY_3D_LIB}!
        let c_hit = resolver
            .resolve("${MY_3D_LIB}/CustomIC.step", Some(&root), 1024)
            .unwrap();
        assert_eq!(
            c_hit.status,
            crate::model_resolution::KiCadModelResolutionStatus::Resolved
        );
        assert_eq!(c_hit.resolved_name.as_deref(), Some("CustomIC.step"));
        assert!(c_hit.payload.is_some());

        let _ = fs::remove_dir_all(&root);
    }
}
