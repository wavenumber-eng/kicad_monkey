//! `WN_KICAD_SYNTHETICS` resolution. These mirror the Python resolver tests in
//! `tests/L0_foundation/test_L0_068_synthetic_cases.py`; the two resolvers
//! behave alike. Setting the variable needs `unsafe` in Rust 2024, which the
//! workspace forbids, so these pass its value to
//! `resolve_synthetic_cases_root` and only the Python tests set it. The case
//! shape itself is data, checked once there.

use kicad_monkey_core::testing::synthetics::{
    CASE_METADATA_FILE, default_synthetic_cases_root, resolve_synthetic_cases_root, synthetic_case,
};
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static SEQUENCE: AtomicU32 = AtomicU32::new(0);

/// A fresh folder under the system temporary folder, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "km-synthetics-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("create scratch folder");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn in_repo_cases() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/cases")
        .canonicalize()
        .expect("in-repo tests/cases")
}

fn same_folder(left: &Path, right: &Path) -> bool {
    left.canonicalize().expect("left folder") == right.canonicalize().expect("right folder")
}

#[test]
fn default_root_is_this_source_trees_tests_cases() {
    let default = default_synthetic_cases_root();
    assert!(!default.components().any(|part| part.as_os_str() == ".."));
    assert!(same_folder(&default, &in_repo_cases()));
    assert_eq!(resolve_synthetic_cases_root(None).unwrap(), default);
}

#[test]
fn blank_value_selects_the_default() {
    for value in ["", " ", "\t\r\n "] {
        assert_eq!(
            resolve_synthetic_cases_root(Some(OsStr::new(value))).unwrap(),
            default_synthetic_cases_root(),
            "{value:?}"
        );
    }
}

#[test]
fn absolute_value_selects_that_folder() {
    let scratch = Scratch::new();
    let text = scratch.0.to_str().expect("UTF-8 temporary folder");
    assert_eq!(
        resolve_synthetic_cases_root(Some(OsStr::new(text))).unwrap(),
        scratch.0
    );
    let padded = format!(" {text}\n");
    assert_eq!(
        resolve_synthetic_cases_root(Some(OsStr::new(&padded))).unwrap(),
        scratch.0
    );
}

#[test]
fn relative_value_is_refused() {
    for value in ["tests/cases", "cases", "./cases"] {
        let error = resolve_synthetic_cases_root(Some(OsStr::new(value))).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput, "{value}");
        assert!(error.to_string().contains("must be an absolute path"));
    }
}

#[test]
fn missing_folder_is_not_found() {
    let scratch = Scratch::new();
    let missing = scratch.0.join("missing");
    let error = resolve_synthetic_cases_root(Some(missing.as_os_str())).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
    assert!(
        error
            .to_string()
            .contains("synthetic cases folder not found")
    );
}

#[test]
fn case_names_must_be_plain_folder_names() {
    for (topic, case) in [
        ("", "case"),
        ("topic", ""),
        ("..", "case"),
        ("topic", "."),
        ("a/b", "c"),
        ("a\\b", "c"),
        ("topic", "a b"),
        ("topic", "caf\u{e9}"),
    ] {
        let error = synthetic_case(topic, case).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput, "{topic}/{case}");
        assert!(error.to_string().contains("must be a plain folder name"));
    }
}

/// Reads whichever root the variable selects, as the tests that use cases do.
#[test]
fn a_case_folder_holds_its_metadata_and_a_missing_one_is_not_found() {
    let case_dir = synthetic_case("bus_alias", "cycle").expect("bus_alias/cycle case");
    assert!(case_dir.join(CASE_METADATA_FILE).is_file());
    assert!(case_dir.ends_with("bus_alias/cycle"));
    let error = synthetic_case("bus_alias", "no_such_case").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
    assert!(error.to_string().contains("synthetic case not found"));
}
