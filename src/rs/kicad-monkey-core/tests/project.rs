use kicad_monkey_core::project::PROJECT_MAX_JSON_DEPTH;
use kicad_monkey_core::{ProjectDocument, ProjectErrorKind, ProjectView};
use serde_json::json;
use std::io::{Cursor, Write};

const PROJECT: &str = r##"{
  "meta": {
    "filename": "demo.kicad_pro"
  },
  "text_variables": {
    "TITLE": "Demo",
    "REV": "A"
  },
  "schematic": {
    "subpart_first_id": 65,
    "subpart_id_separator": 46,
    "variants": [
      {
        "name": "Production",
        "description": "Loaded"
      },
      {
        "name": "No RF"
      }
    ]
  },
  "net_settings": {
    "classes": [
      {
        "name": "Default",
        "description": "General signals",
        "track_width": 0.25,
        "clearance": 0.2,
        "diff_pair_gap": 0.3,
        "diff_pair_width": 0.2,
        "diff_pair_via_gap": 0.4,
        "via_diameter": 0.8,
        "via_drill": 0.4,
        "microvia_diameter": 0.3,
        "microvia_drill": 0.1,
        "bus_width": 12.0,
        "wire_width": 6.0,
        "pcb_color": "#ff0000",
        "schematic_color": "#00ff00",
        "line_style": 2,
        "priority": 1,
        "tuning_profile": "fast"
      }
    ],
    "netclass_assignments": {
      "GND": [
        "Power"
      ]
    },
    "netclass_patterns": [
      {
        "pattern": "USB*",
        "netclass": "Diff"
      }
    ],
    "net_colors": {
      "GND": "#000000"
    }
  },
  "board": {
    "design_settings": {
      "diff_pair_dimensions": [
        {
          "width": 0.2,
          "gap": 0.25,
          "via_gap": 0.3
        }
      ],
      "tuning_pattern_settings": {
        "diff_pair_defaults": {
          "spacing": 0.6,
          "min_amplitude": 0.2,
          "max_amplitude": 1.0,
          "corner_style": 1,
          "corner_radius_percentage": 80,
          "single_sided": true
        },
        "diff_pair_skew_defaults": {},
        "single_track_defaults": {}
      }
    }
  }
}
"##;

#[test]
fn typed_project_fields_cover_compiler_and_board_settings() {
    let document = ProjectDocument::parse(PROJECT.to_owned()).expect("project");
    let view = document.view();
    assert_project_metadata(view);
    assert_net_settings(view);
    assert_board_settings(view);
}

#[test]
fn project_bus_aliases_match_kicad_normalization_and_monkey_collision_policy() {
    let document = ProjectDocument::parse(
        r#"{"schematic":{"bus_aliases":{" CTRL ":[" A ","",12," A "],"EMPTY":["   "],"CTRL":["B","B"],"IGNORED":"not-an-array","   ":["X"]}}}"#
            .to_owned(),
    )
    .expect("project");
    assert_eq!(
        document.view().bus_aliases().expect("aliases"),
        [
            kicad_monkey_core::ProjectBusAlias {
                name: "EMPTY".to_owned(),
                members: Vec::new(),
            },
            kicad_monkey_core::ProjectBusAlias {
                name: "CTRL".to_owned(),
                members: vec!["B".to_owned(), "B".to_owned()],
            },
        ]
    );
}

#[test]
fn project_bus_aliases_have_no_count_or_string_ceilings() {
    let source = r#"{"schematic":{"bus_aliases":{"A":["B","C"],"D":["E"]}}}"#;
    let aliases = ProjectDocument::parse(source.to_owned())
        .expect("source")
        .view()
        .bus_aliases()
        .expect("aliases");
    assert_eq!(aliases.len(), 2);
    assert_eq!(aliases[0].members, ["B", "C"]);
}

#[test]
fn project_bus_alias_mutations_commit_and_reparse() {
    let mut document = ProjectDocument::parse(r#"{"schematic":{}}"#.to_owned()).expect("project");
    assert!(
        document
            .set_path(
                "schematic.bus_aliases",
                json!({"AA": ["B", "C", "D"], "E": []})
            )
            .expect("alias mutation")
    );
    assert_eq!(
        document.view().bus_aliases().expect("aliases"),
        [
            kicad_monkey_core::ProjectBusAlias {
                name: "AA".to_owned(),
                members: vec!["B".to_owned(), "C".to_owned(), "D".to_owned()],
            },
            kicad_monkey_core::ProjectBusAlias {
                name: "E".to_owned(),
                members: Vec::new(),
            },
        ]
    );
}

#[test]
fn missing_or_wrong_shaped_project_bus_aliases_are_ignored() {
    for source in [
        r#"{}"#,
        r#"{"schematic":null}"#,
        r#"{"schematic":{"bus_aliases":[]}}"#,
        r#"{"schematic":{"bus_aliases":{"A":null}}}"#,
    ] {
        let aliases = ProjectDocument::parse(source.to_owned())
            .expect("project")
            .view()
            .bus_aliases()
            .expect("aliases");
        assert!(aliases.is_empty(), "{source}");
    }
}

#[test]
fn schematic_drawing_settings_convert_mils_and_enforce_the_plot_pen_floor() {
    let project = ProjectDocument::parse(
        r#"{"schematic":{"drawing":{"text_offset_ratio":0.08,"default_line_thickness":10.0}}}"#
            .to_owned(),
    )
    .expect("project");
    let settings = project.view().schematic_drawing_settings();
    assert_eq!(settings.text_offset_ratio, 0.08);
    assert_eq!(settings.default_line_width_nm, 254_000);

    let project = ProjectDocument::parse(
        r#"{"schematic":{"drawing":{"default_line_thickness":0.0}}}"#.to_owned(),
    )
    .expect("project");
    assert_eq!(
        project
            .view()
            .schematic_drawing_settings()
            .default_line_width_nm,
        84_700
    );
}

fn assert_project_metadata(view: ProjectView<'_>) {
    assert_eq!(
        view.text_variables().expect("variables"),
        [
            ("TITLE".to_owned(), "Demo".to_owned()),
            ("REV".to_owned(), "A".to_owned())
        ]
    );
    let variants = view.variants().expect("variants");
    assert_eq!(variants[0].name, "Production");
    assert_eq!(variants[0].description.as_deref(), Some("Loaded"));
    assert_eq!(variants[1].description, None);
    assert_eq!(
        view.get_path("meta.filename"),
        Some(&json!("demo.kicad_pro"))
    );
}

fn assert_net_settings(view: ProjectView<'_>) {
    let nets = view.net_settings().expect("net settings");
    assert_eq!(nets.classes.len(), 1);
    assert_eq!(nets.classes[0].name, "Default");
    assert_eq!(nets.classes[0].description, "General signals");
    assert_eq!(nets.classes[0].track_width, Some(0.25));
    assert_eq!(nets.classes[0].line_style, Some(2));
    assert_eq!(
        nets.assignments,
        [("GND".to_owned(), vec!["Power".to_owned()])]
    );
    assert_eq!(nets.patterns[0].pattern, "USB*");
    assert_eq!(nets.colors, [("GND".to_owned(), "#000000".to_owned())]);
}

fn assert_board_settings(view: ProjectView<'_>) {
    let board = view.board_design_settings().expect("board settings");
    assert_eq!(board.diff_pair_dimensions[0].via_gap, Some(0.3));
    assert_eq!(board.tuning.diff_pair_defaults.spacing, Some(0.6));
    assert_eq!(board.tuning.diff_pair_defaults.single_sided, Some(true));
}

#[test]
fn exact_and_canonical_writes_are_stable_and_ordered() {
    let document = ProjectDocument::from_reader(Cursor::new(PROJECT.as_bytes())).expect("project");
    let mut output = Vec::new();
    document.write_to(&mut output).expect("exact write");
    assert_eq!(output, PROJECT.as_bytes());
    assert_eq!(document.canonical_text().expect("canonical"), PROJECT);
    let reparsed =
        ProjectDocument::parse(document.canonical_text().expect("canonical")).expect("reparse");
    assert_eq!(reparsed.canonical_text().expect("second"), PROJECT);
}

#[test]
fn promoted_collections_read_without_ceilings() {
    let document = ProjectDocument::parse(PROJECT.to_owned()).expect("project");
    assert_eq!(
        document.view().text_variables().expect("variables").len(),
        2
    );
    assert_eq!(document.view().variants().expect("variants").len(), 2);
    assert_eq!(
        document.view().net_settings().expect("nets").classes.len(),
        1
    );
    assert_eq!(
        document
            .view()
            .board_design_settings()
            .expect("board")
            .diff_pair_dimensions
            .len(),
        1
    );
    assert_eq!(
        document.canonical_text().expect("output").len(),
        PROJECT.len()
    );
}

#[test]
fn null_variant_description_matches_python_none() {
    let document = ProjectDocument::parse(
        r#"{"schematic":{"variants":[{"name":"Null","description":null}]}}"#.to_owned(),
    )
    .expect("project");
    assert_eq!(
        document.view().variants().expect("variants"),
        [kicad_monkey_core::ProjectVariant {
            name: "Null".to_owned(),
            description: None,
        }]
    );
}

#[test]
fn removed_null_variant_description_matches_python_none() {
    let mut document = ProjectDocument::parse(
        r#"{"schematic":{"variants":[{"name":"Null","description":null}]}}"#.to_owned(),
    )
    .expect("project");
    assert_eq!(
        document.remove_variant("Null").expect("remove"),
        Some(kicad_monkey_core::ProjectVariant {
            name: "Null".to_owned(),
            description: None,
        })
    );
}

#[test]
fn dense_project_json_has_no_node_ceiling() {
    let values = (0..100_000)
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let source = format!(r#"{{"values":[{values}]}}"#);
    ProjectDocument::parse(source).expect("dense JSON");
}

/// serde_json builds, clones, serializes and drops `Value` recursively, so
/// nesting keeps one stack-safety bound, `PROJECT_MAX_JSON_DEPTH`.
#[test]
fn json_nesting_has_only_the_stack_safety_bound() {
    let nested = |depth: usize| format!("{}0{}", "{\"value\":".repeat(depth), "}".repeat(depth));
    ProjectDocument::parse(nested(PROJECT_MAX_JSON_DEPTH))
        .expect("valid JSON above Serde's implicit ceiling, at the bound");
    assert_eq!(
        ProjectDocument::parse(nested(PROJECT_MAX_JSON_DEPTH + 1))
            .expect_err("one over the stack-safety bound")
            .kind,
        ProjectErrorKind::ResourceLimit
    );
}

#[test]
fn netclass_assignments_keep_references_and_drop_empty_names() {
    let source = r#"{"net_settings":{"netclass_assignments":{"A":["One","","Two"],"B":[]}}}"#;
    let assignments = ProjectDocument::parse(source.to_owned())
        .expect("source")
        .view()
        .net_settings()
        .expect("settings")
        .assignments;
    assert_eq!(
        assignments,
        [
            ("A".to_owned(), vec!["One".to_owned(), "Two".to_owned()]),
            ("B".to_owned(), Vec::new()),
        ]
    );
}

#[test]
fn text_variable_variant_and_path_mutations_reparse_and_stabilize() {
    let mut document = ProjectDocument::parse(PROJECT.to_owned()).expect("project");
    mutate_variables(&mut document);
    mutate_variants(&mut document);
    assert!(document.set_path("meta.marker", json!(42)).expect("path"));
    assert!(
        !document
            .set_path("meta.marker", json!(42))
            .expect("stable path")
    );
    assert_eq!(document.view().get_path("meta.marker"), Some(&json!(42)));
    assert_eq!(
        document.view().text_variables().expect("variables"),
        [("TITLE".to_owned(), "Changed".to_owned())]
    );
    assert_eq!(document.view().variants().expect("variants").len(), 2);
    let stable = document.canonical_text().expect("canonical");
    assert_eq!(stable, document.source());
    assert_eq!(
        ProjectDocument::parse(stable.clone())
            .expect("reparse")
            .canonical_text()
            .expect("second"),
        stable
    );
}

fn mutate_variables(document: &mut ProjectDocument) {
    assert!(!document.set_text_variable("TITLE", "Demo").expect("no-op"));
    assert!(document.set_text_variable("TITLE", "Changed").expect("set"));
    assert!(document.remove_text_variable("REV").expect("remove"));
    assert!(!document.remove_text_variable("missing").expect("absent"));
}

fn mutate_variants(document: &mut ProjectDocument) {
    let added = document.add_variant("Test", None).expect("add");
    assert_eq!(added.name, "Test");
    assert!(document.rename_variant("Test", "Renamed").expect("rename"));
    assert!(
        !document
            .rename_variant("missing", "Unused")
            .expect("absent")
    );
    assert_eq!(
        document.remove_variant("Renamed").expect("remove"),
        Some(kicad_monkey_core::ProjectVariant {
            name: "Renamed".to_owned(),
            description: None,
        })
    );
}

#[test]
fn mutations_reject_conflicts_and_leave_source_unchanged() {
    let mut document = ProjectDocument::parse(PROJECT.to_owned()).expect("project");
    for error in [
        document.add_variant("", None).expect_err("empty").kind,
        document
            .add_variant("Production", None)
            .expect_err("duplicate")
            .kind,
        document
            .rename_variant("No RF", "Production")
            .expect_err("rename duplicate")
            .kind,
        document.set_path("", json!(1)).expect_err("path").kind,
        document
            .set_path("meta.filename.child", json!(1))
            .expect_err("non-object")
            .kind,
    ] {
        assert!(matches!(
            error,
            ProjectErrorKind::Conflict | ProjectErrorKind::InvalidPath
        ));
        assert_eq!(document.source(), PROJECT);
    }
}

#[test]
fn reader_writer_and_mutations_have_no_size_ceilings() {
    let mut document =
        ProjectDocument::from_reader(Cursor::new(PROJECT.as_bytes())).expect("reader");
    let mut output = Vec::new();
    document.write_to(&mut output).expect("write");
    assert_eq!(output, PROJECT.as_bytes());
    let long = "x".repeat(1024 * 1024);
    assert!(
        document
            .set_text_variable("X", &long)
            .expect("long text variable")
    );
    assert_eq!(
        document
            .view()
            .text_variables()
            .expect("variables")
            .iter()
            .find(|(name, _)| name == "X")
            .map(|(_, value)| value.len()),
        Some(long.len())
    );
}

#[test]
fn invalid_input_and_io_failures_are_structured() {
    assert_eq!(
        ProjectDocument::from_reader(Cursor::new([0xff]))
            .expect_err("UTF-8")
            .kind,
        ProjectErrorKind::InvalidUtf8
    );
    assert_eq!(
        ProjectDocument::parse("{".to_owned())
            .expect_err("JSON")
            .kind,
        ProjectErrorKind::InvalidJson
    );
    assert_eq!(
        ProjectDocument::parse("[]".to_owned())
            .expect_err("root")
            .kind,
        ProjectErrorKind::RootNotObject
    );
    let document = ProjectDocument::parse(PROJECT.to_owned()).expect("project");
    assert_eq!(
        document.write_to(FailingWriter).expect_err("I/O").kind,
        ProjectErrorKind::Io
    );
}

/// Twin of Python's `test_root_sheet_name_follows_kicad_10_0_8`: the root
/// sheet's name as KiCad 10.0.8 loads it (common/project/project_file.cpp:
/// 692-755, eeschema/eeschema_helpers.cpp:140-196).
#[test]
fn root_sheet_name_follows_kicad_10_0_8() {
    let name = |sheets: serde_json::Value, root: &str, files: &[&str]| {
        let source = json!({"schematic": {"top_level_sheets": sheets}}).to_string();
        let document = ProjectDocument::parse(source).expect("project");
        document
            .view()
            .root_sheet_name("demo", root, |file| files.contains(&file))
    };
    let present = ["demo.kicad_sch", "other.kicad_sch"];
    // No entries: KiCad adds one named for the project.
    assert_eq!(name(json!([]), "demo.kicad_sch", &present), "demo");
    assert_eq!(name(json!([]), "other.kicad_sch", &present), "Root");
    // The entry for the loaded file names it; an empty name is "Root".
    let named = json!([{"filename": "./demo.kicad_sch", "name": "Main", "uuid": "u"}]);
    assert_eq!(name(named, "demo.kicad_sch", &present), "Main");
    let unnamed = json!([{"filename": "demo.kicad_sch", "name": ""}]);
    assert_eq!(name(unnamed, "demo.kicad_sch", &present), "Root");
    // An entry for a missing file is pointed at the project's own file.
    let stale = json!([{"filename": "template.kicad_sch", "name": "Template"}]);
    assert_eq!(name(stale, "demo.kicad_sch", &present), "demo");
    // Several top-level sheets keep their names, empty or not.
    let several = json!([
        {"filename": "demo.kicad_sch", "name": ""},
        {"filename": "other.kicad_sch", "name": "Other"}
    ]);
    assert_eq!(name(several.clone(), "demo.kicad_sch", &present), "");
    assert_eq!(name(several, "other.kicad_sch", &present), "Other");
    assert_eq!(kicad_monkey_core::project::ROOT_SHEET_DEFAULT_NAME, "Root");
}

struct FailingWriter;

impl Write for FailingWriter {
    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("failure"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
