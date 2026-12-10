use kicad_monkey_core::configuration::{
    environment::{self, Platform},
    library_table::{LibraryEntry, LibraryTableView, TableKind},
    preferences,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[test]
fn configuration_locations_use_only_existing_platform_inputs() {
    assert_eq!(
        environment::config_base(
            Platform::Windows,
            Some(Path::new("roaming")),
            Some(Path::new("home"))
        ),
        Some(PathBuf::from("roaming/kicad"))
    );
    assert_eq!(
        environment::config_base(Platform::Linux, None, Some(Path::new("home"))),
        Some(PathBuf::from("home/.config/kicad"))
    );
    assert_eq!(
        environment::config_base(Platform::Macos, None, Some(Path::new("home"))),
        Some(PathBuf::from("home/Library/Preferences/kicad"))
    );
    assert_eq!(
        environment::config_base(Platform::Windows, None, Some(Path::new("home"))),
        None
    );
    assert_eq!(
        environment::config_base(
            Platform::Windows,
            Some(Path::new("")),
            Some(Path::new("home"))
        ),
        None
    );
    assert_eq!(
        environment::config_base_for(
            Platform::Windows,
            Some(Path::new("roaming")),
            Some(Path::new("home")),
            "kicad-x"
        ),
        Some(PathBuf::from("roaming/kicad-x"))
    );
    assert_eq!(
        environment::config_base_for(
            Platform::Windows,
            Some(Path::new("roaming")),
            Some(Path::new("home")),
            ""
        ),
        None
    );
    for invalid in ["..", "../kicad", "a/b", r"a\b", "."] {
        assert_eq!(
            environment::config_base_for(
                Platform::Windows,
                Some(Path::new("roaming")),
                Some(Path::new("home")),
                invalid
            ),
            None,
            "expected None for invalid dir_name {invalid:?}"
        );
    }
    assert_eq!(
        environment::config_bases(
            Platform::Windows,
            Some(Path::new("roaming")),
            Some(Path::new("home"))
        ),
        vec![
            PathBuf::from("roaming/kicad"),
            PathBuf::from("roaming/kicad-x")
        ]
    );
    assert_eq!(
        environment::config_bases(Platform::Linux, None, Some(Path::new("home"))),
        vec![
            PathBuf::from("home/.config/kicad"),
            PathBuf::from("home/.config/kicad-x")
        ]
    );
    assert_eq!(
        environment::config_bases(Platform::Macos, None, Some(Path::new("home"))),
        vec![
            PathBuf::from("home/Library/Preferences/kicad"),
            PathBuf::from("home/Library/Preferences/kicad-x")
        ]
    );
}

#[test]
fn versions_are_numeric_sorted_and_absence_differs_from_wrong_kind() {
    let fixture = Fixture::new();
    for version in [
        "9.0",
        "10.12",
        "10.2",
        "11.0",
        "not-version",
        "10.1.2",
        "100000000000000000000000.0",
    ] {
        std::fs::create_dir(fixture.0.join(version)).unwrap();
    }
    std::fs::write(fixture.0.join("12.0"), b"not a directory").unwrap();
    let paths = environment::config_paths(&fixture.0, 10).unwrap();
    let names = paths
        .iter()
        .map(|path| path.file_name().unwrap().to_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        ["10.2", "10.12", "11.0", "100000000000000000000000.0"]
    );
    assert!(
        environment::config_paths(&fixture.0.join("missing"), 10)
            .unwrap()
            .is_empty()
    );
    assert!(environment::config_paths(&fixture.0.join("12.0"), 10).is_err());
}

#[test]
fn merge_keeps_unknown_user_fields_and_replaces_arrays_scalars_and_null() {
    let mut current = json!({"appearance":{"custom":true,"theme":"old"},"array":[1,2],"replace":{"old":true},"keep":"command --with args"});
    let template =
        json!({"appearance":{"theme":"new"},"array":[3],"replace":null,"new":{"nested":1}});
    preferences::merge(&mut current, &template).unwrap();
    assert_eq!(
        current,
        json!({"appearance":{"custom":true,"theme":"new"},"array":[3],"replace":null,"keep":"command --with args","new":{"nested":1}})
    );
    let unchanged = current.clone();
    assert!(preferences::merge(&mut current, &json!([])).is_err());
    assert_eq!(current, unchanged);
}

#[test]
fn tables_keep_complete_foreign_forms_and_last_duplicate_value_in_first_position() {
    let source = "(sym_lib_table\r\n(version 7)\r\n(lib (name \"Dup\") (uri \"old\"))\r\n(lib (name \"Keep Ω\") (type \"KiCad\") (uri \"https://foreign/\") (future (deep \"x\")))\r\n(lib (name \"Dup\") (uri \"new\")))";
    let table = LibraryTableView::parse(source, TableKind::Symbol).unwrap();
    assert_eq!(
        table
            .entries()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>(),
        ["Dup", "Keep Ω"]
    );
    assert_eq!(table.entries()[0].uri, "new");
    let output = table.render(&[], &[1]).unwrap();
    assert!(output.contains(
        "(lib (name \"Keep Ω\") (type \"KiCad\") (uri \"https://foreign/\") (future (deep \"x\")))"
    ));
    assert!(!output.contains("Dup"));
    assert!(output.starts_with("(sym_lib_table\n (version 7)\n"));
    assert!(table.render(&[], &[2]).is_err());
}

#[test]
fn typed_rows_roundtrip_quotes_unicode_hidden_and_delimiter_text() {
    let table = LibraryTableView::parse("(fp_lib_table)", TableKind::Footprint).unwrap();
    let row = LibraryEntry {
        name: "Ω\"quote".into(),
        library_type: "KiCad".into(),
        uri: "C:/a (b)/中文".into(),
        options: "key=value".into(),
        description: "line\ntext".into(),
        hidden: true,
    };
    let output = table.render(std::slice::from_ref(&row), &[]).unwrap();
    let reopened = LibraryTableView::parse(&output, TableKind::Footprint).unwrap();
    assert_eq!(reopened.entries()[0].name, row.name);
    assert_eq!(reopened.entries()[0].uri, row.uri);
    assert!(output.contains("(hidden)"));
    assert!(LibraryTableView::parse("(fp_lib_table", TableKind::Footprint).is_err());
    assert!(LibraryTableView::parse("(sym_lib_table)", TableKind::Footprint).is_err());
    assert!(LibraryTableView::parse("(fp_lib_table)", TableKind::Footprint).is_ok());
}

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "kicad-config-property-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        assert!(self.0.is_absolute());
        assert!(
            self.0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("kicad-config-property-")
        );
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
