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

#[derive(Clone, Debug)]
struct DiscoveredInstallation {
    version: (u32, u32),
    /// Higher priority wins on version/major ties:
    /// 2 = explicit env override, 1 = stock KiCad root, 0 = KiCad-X root.
    priority: u8,
    root: PathBuf,
}

fn is_kicad_x_path(path: &Path) -> bool {
    for component in path.components().rev() {
        let Some(name) = component.as_os_str().to_str() else {
            continue;
        };
        if name.eq_ignore_ascii_case("kicad-x") {
            return true;
        }
        if name.eq_ignore_ascii_case("kicad") {
            return false;
        }
    }
    false
}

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
            PathBuf::from(r"C:\Program Files\Wavenumber\KiCad-X"),
            PathBuf::from(r"C:\Program Files (x86)\Wavenumber\KiCad-X"),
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
) -> Vec<DiscoveredInstallation> {
    let mut installations = Vec::new();
    for key in [
        "KICAD_EXE",
        "KICAD_CLI",
        "KICAD_INSTALL_ROOT",
        "KICAD_HOME",
        "KICAD_PATH",
    ] {
        if let Some(value) = env_value(environment, key) {
            add_installation(Path::new(value), 2, &mut installations);
        }
    }
    let mut stock_bases = Vec::new();
    let mut kicad_x_bases = Vec::new();
    if let Some(value) = env_value(environment, "LOCALAPPDATA") {
        stock_bases.push(Path::new(value).join("Programs/KiCad"));
        kicad_x_bases.push(Path::new(value).join("Programs/Wavenumber/KiCad-X"));
    }
    for key in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
        if let Some(value) = env_value(environment, key) {
            stock_bases.push(Path::new(value).join("KiCad"));
            kicad_x_bases.push(Path::new(value).join("Wavenumber/KiCad-X"));
        }
    }
    for root in platform_install_roots {
        if is_kicad_x_path(root) {
            kicad_x_bases.push(root.clone());
        } else {
            stock_bases.push(root.clone());
        }
    }
    for (priority, bases) in [(1u8, stock_bases), (0u8, kicad_x_bases)] {
        for base in bases {
            add_installation(&base, priority, &mut installations);
            for child in child_directories(&base, notes) {
                add_installation(&child, priority, &mut installations);
            }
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
    installations: &[DiscoveredInstallation],
    platform_install_roots: &[PathBuf],
    context: &mut KiCadModelSearchContext,
) {
    // Per major version, prefer non-.99 stable releases, then higher source priority
    // (explicit env > stock KiCad > KiCad-X), then highest minor version.
    let mut per_major: BTreeMap<u32, ((bool, u8, u32), PathBuf)> = BTreeMap::new();
    let mut fallback: Option<((bool, u8, u32, u32), PathBuf)> = None;

    for inst in installations {
        let Some(model_directory) = model_dir_for_install(&inst.root) else {
            continue;
        };
        let (major, minor) = inst.version;
        let non_beta = minor != 99;
        let major_rank = (non_beta, inst.priority, minor);
        let replace_major = per_major
            .get(&major)
            .is_none_or(|(existing_rank, _)| major_rank > *existing_rank);
        if replace_major {
            per_major.insert(major, (major_rank, model_directory.clone()));
        }
        let fallback_rank = (non_beta, inst.priority, major, minor);
        if fallback
            .as_ref()
            .is_none_or(|(existing_rank, _)| fallback_rank > *existing_rank)
        {
            fallback = Some((fallback_rank, model_directory));
        }
    }

    for (major, (_, model_directory)) in per_major {
        context.variables.insert(
            format!("KICAD{major}_3DMODEL_DIR"),
            model_directory.to_string_lossy().into_owned(),
        );
    }

    if let Some((_, dir)) = fallback {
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

fn config_bases_from_env(environment: &HashMap<String, String>) -> Vec<PathBuf> {
    if let Some(explicit) = env_value(environment, "KICAD_CONFIG_HOME") {
        return vec![PathBuf::from(explicit)];
    }
    let dir_names = crate::configuration::environment::CONFIG_DIR_NAMES;
    if cfg!(windows) {
        env_value(environment, "APPDATA")
            .map(|value| {
                dir_names
                    .iter()
                    .map(|name| Path::new(value).join(name))
                    .collect()
            })
            .unwrap_or_default()
    } else if cfg!(target_os = "macos") {
        env_value(environment, "HOME")
            .map(|value| {
                dir_names
                    .iter()
                    .map(|name| Path::new(value).join("Library/Preferences").join(name))
                    .collect()
            })
            .unwrap_or_default()
    } else if let Some(xdg) = env_value(environment, "XDG_CONFIG_HOME") {
        dir_names
            .iter()
            .map(|name| Path::new(xdg).join(name))
            .collect()
    } else {
        env_value(environment, "HOME")
            .map(|value| {
                dir_names
                    .iter()
                    .map(|name| Path::new(value).join(".config").join(name))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn read_latest_config(
    environment: &HashMap<String, String>,
    context: &mut KiCadModelSearchContext,
    notes: &mut Vec<String>,
) {
    let bases = config_bases_from_env(environment);
    if bases.is_empty() {
        return;
    }
    let mut versions = Vec::new();
    for (flavor_rank, base) in bases.iter().enumerate() {
        for path in child_directories(base, notes) {
            if let Some(ver) = version(&path) {
                versions.push((flavor_rank, ver, path));
            }
        }
    }
    if versions.is_empty() {
        return;
    }
    // Prefer stock KiCad (flavor_rank 0) over KiCad-X (flavor_rank 1) when both
    // exist, and non-.99 releases over .99 nightlies within the same priority tier.
    let selected = versions
        .iter()
        .max_by_key(|(flavor_rank, (major, minor), _)| {
            (
                *minor != 99,
                std::cmp::Reverse(*flavor_rank),
                *major,
                *minor,
            )
        });
    if let Some((_, _, directory)) = selected {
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

fn add_installation(
    candidate: &Path,
    priority: u8,
    installations: &mut Vec<DiscoveredInstallation>,
) {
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
    if let Some(ver) = version(&root)
        && !installations
            .iter()
            .any(|existing| existing.root == root && existing.priority >= priority)
    {
        installations.push(DiscoveredInstallation {
            version: ver,
            priority,
            root,
        });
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

    #[test]
    fn host_discovery_finds_kicad_x_standalone_and_preserves_stock_priority() {
        let root =
            std::env::temp_dir().join(format!("km-model-host-kicad-x-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        let local_app_data = root.join("local");
        let kicad_x_install = local_app_data.join("Programs/Wavenumber/KiCad-X/10.99");
        fs::create_dir_all(kicad_x_install.join("bin")).unwrap();
        fs::write(kicad_x_install.join("bin/kicad-cli.exe"), b"").unwrap();
        let kicad_x_models = kicad_x_install.join("share/kicad/3dmodels");
        fs::create_dir_all(&kicad_x_models).unwrap();

        let roaming = root.join("roaming");
        let home = root.join("home");
        let config_root = if cfg!(target_os = "macos") {
            home.join("Library/Preferences")
        } else {
            roaming.clone()
        };
        let kicad_x_cfg = config_root.join("kicad-x/10.99");
        fs::create_dir_all(&kicad_x_cfg).unwrap();
        fs::write(
            kicad_x_cfg.join("kicad_common.json"),
            serde_json::to_vec(&serde_json::json!({
                "environment": { "vars": { "KX_VAR": "from-kicad-x" } },
                "system": { "extra_3d_search_dirs": ["C:/kx_3d"] }
            }))
            .unwrap(),
        )
        .unwrap();

        let mut env = HashMap::new();
        env.insert(
            "LOCALAPPDATA".to_owned(),
            local_app_data.to_string_lossy().into_owned(),
        );
        env.insert("APPDATA".to_owned(), roaming.to_string_lossy().into_owned());
        env.insert("HOME".to_owned(), home.to_string_lossy().into_owned());
        env.insert(
            "XDG_CONFIG_HOME".to_owned(),
            roaming.to_string_lossy().into_owned(),
        );

        // Standalone KiCad-X: install + config vars discovered automatically.
        let (ctx, notes) = discover_model_search_context_from_env(Some(&root), &env, &[]);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(
            ctx.fallback_model_dir.as_deref(),
            Some(kicad_x_models.as_path())
        );
        assert_eq!(
            ctx.variables.get("KICAD10_3DMODEL_DIR").map(Path::new),
            Some(kicad_x_models.as_path())
        );
        assert_eq!(
            ctx.variables.get("KX_VAR").map(String::as_str),
            Some("from-kicad-x")
        );

        // Side-by-side stock KiCad 10.0 via platform root + KiCad-X 10.99 via LOCALAPPDATA:
        // stock 10.0 must win fallback_model_dir, KICAD10_3DMODEL_DIR, and kicad_common.json.
        let platform_stock_root = root.join("platform_stock/KiCad");
        let stock_install = platform_stock_root.join("10.0");
        fs::create_dir_all(stock_install.join("bin")).unwrap();
        fs::write(stock_install.join("bin/kicad-cli.exe"), b"").unwrap();
        let stock_models = stock_install.join("share/kicad/3dmodels");
        fs::create_dir_all(&stock_models).unwrap();

        let stock_cfg = config_root.join("kicad/10.0");
        fs::create_dir_all(&stock_cfg).unwrap();
        fs::write(
            stock_cfg.join("kicad_common.json"),
            serde_json::to_vec(&serde_json::json!({
                "environment": { "vars": { "KX_VAR": "from-stock" } }
            }))
            .unwrap(),
        )
        .unwrap();

        let (ctx_both, notes_both) =
            discover_model_search_context_from_env(Some(&root), &env, &[platform_stock_root]);
        assert!(notes_both.is_empty(), "{notes_both:?}");
        assert_eq!(
            ctx_both.fallback_model_dir.as_deref(),
            Some(stock_models.as_path())
        );
        assert_eq!(
            ctx_both.variables.get("KICAD10_3DMODEL_DIR").map(Path::new),
            Some(stock_models.as_path())
        );
        assert_eq!(
            ctx_both.variables.get("KX_VAR").map(String::as_str),
            Some("from-stock")
        );

        let _ = fs::remove_dir_all(&root);
    }
}
