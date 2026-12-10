use kicad_monkey_contracts::generated::source_bundle_manifest::{
    SourceBundleManifestA0, SourceBundleSource, SourceKind,
};
use kicad_monkey_core::testing::synthetics::synthetic_case;
use kicad_monkey_core::{
    KiCadDiagnosticCode, KiCadDiagnosticSeverity, KiCadSchematicCompilation, SchematicBundleIndex,
    SourceBundle, build_schematic_scalar_design_nets,
};
use std::path::PathBuf;

/// The `bus_alias/project_hierarchy` case and its project stem.
const HIERARCHY: (&str, &str) = ("project_hierarchy", "project_bus_alias_hierarchy");
/// The `bus_alias/cycle` case and its project stem.
const CYCLE: (&str, &str) = ("cycle", "bus_alias_cycle");

#[test]
fn project_only_alias_fixture_matches_the_kicad_hierarchy_oracle() {
    let index = fixture_index();
    assert_eq!(
        index.project_bus_aliases(),
        [kicad_monkey_core::ProjectBusAlias {
            name: "CTRL".to_owned(),
            members: vec!["CTRL_A".to_owned(), "CTRL_B".to_owned()],
        }]
    );
    let design = build_schematic_scalar_design_nets(&index, 1).expect("project bus-alias design");
    let terminals = design
        .nets
        .iter()
        .filter(|net| matches!(net.name.as_str(), "/CTRL_A" | "/CTRL_B"))
        .map(|net| (net.name.as_str(), terminal_refs(net)))
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(terminals["/CTRL_A"], ["TP1.1", "TP101.1"]);
    assert_eq!(terminals["/CTRL_B"], ["TP102.1", "TP2.1"]);
}

#[test]
fn project_aliases_override_legacy_and_keep_unrelated_legacy_aliases() {
    let overriding = modified_fixture_bundle(
        serde_json::json!({"CTRL": ["CTRL_A", "CTRL_B"]}),
        &["OLD_A", "OLD_B"],
    );
    assert_eq!(merged_net_count(&overriding), 2);

    let empty_override =
        modified_fixture_bundle(serde_json::json!({"CTRL": []}), &["CTRL_A", "CTRL_B"]);
    assert_eq!(merged_net_count(&empty_override), 0);

    let unrelated = modified_fixture_bundle(
        serde_json::json!({"PROJECT_ONLY": ["P0"]}),
        &["CTRL_A", "CTRL_B"],
    );
    assert_eq!(merged_net_count(&unrelated), 2);
}

/// Two project aliases that refer to each other via nested groups no longer
/// stop connectivity: the repeat is one scalar bus member, and every net compiles.
#[test]
fn project_origin_alias_cycle_compiles() {
    let bundle = modified_fixture_bundle(
        serde_json::json!({"CTRL": ["{SECOND}"], "SECOND": ["{CTRL}"]}),
        &[],
    );
    let index =
        SchematicBundleIndex::build(&bundle).expect("cyclic aliases remain valid project JSON");
    let design = build_schematic_scalar_design_nets(&index, 1).expect("a cycle compiles");
    assert!(!design.nets.is_empty());
}

/// `bus_alias/cycle`: `CTRL` lists bare `CYCLE`, which lists bare `CTRL`.
/// Matching KiCad (`eeschema/sch_connection.cpp:184-205`), bare alias members
/// are plain nets rather than nested aliases, so `{CTRL}` expands to
/// `CTRL_A`, `CTRL_B`, `CYCLE` with no cycle warning and matches the kicad-cli
/// oracle. A group-wrapped alias cycle (`{CYCLE}` -> `{CTRL}`) still reports
/// `bus_alias_cycle` without looping.
#[test]
fn bus_alias_cycle_fixture_matches_the_kicad_oracle_and_reports_the_cycle() {
    let compilation = KiCadSchematicCompilation::build(case_bundle(CYCLE, "bus-alias-cycle"))
        .expect("the cycle fixture compiles");
    let mut nets = compilation
        .scalar()
        .nets
        .iter()
        .filter(|net| !net.terminals.is_empty())
        .map(|net| (net.name.as_str(), terminal_refs(net)))
        .collect::<Vec<_>>();
    nets.sort();
    assert_eq!(
        nets,
        [
            ("/CTRL_A", vec!["TP1.1".to_owned(), "TP101.1".to_owned()]),
            ("/CTRL_B", vec!["TP102.1".to_owned(), "TP2.1".to_owned()]),
        ]
    );
    let oracle =
        std::fs::read_to_string(case_root(CYCLE.0).join("../reference_output/bus_alias_cycle.xml"))
            .expect("KiCad oracle");
    for (name, nodes) in [("/CTRL_A", ["TP1", "TP101"]), ("/CTRL_B", ["TP102", "TP2"])] {
        let net = oracle
            .split("<net ")
            .find(|net| net.contains(&format!("name=\"{name}\"")))
            .expect("oracle net");
        for node in nodes {
            assert!(
                net.contains(&format!("ref=\"{node}\" pin=\"1\"")),
                "{name} {node}"
            );
        }
    }
    let rows = compilation
        .diagnostics()
        .iter()
        .filter(|row| row.severity() != KiCadDiagnosticSeverity::Info)
        .collect::<Vec<_>>();
    assert!(rows.is_empty(), "bare alias members do not loop: {rows:#?}");
}

#[test]
fn group_wrapped_bus_alias_cycle_breaks_cleanly_and_reports_diagnostic() {
    let group_compilation = KiCadSchematicCompilation::build(modified_fixture_bundle(
        serde_json::json!({
            "CTRL": ["CTRL_A", "CTRL_B", "{CYCLE}"],
            "CYCLE": ["{CTRL}"],
        }),
        &[],
    ))
    .expect("group-wrapped alias cycle compiles");
    let mut group_nets = group_compilation
        .scalar()
        .nets
        .iter()
        .filter(|net| !net.terminals.is_empty())
        .map(|net| (net.name.as_str(), terminal_refs(net)))
        .collect::<Vec<_>>();
    group_nets.sort();
    assert_eq!(
        group_nets,
        [
            ("/CTRL_A", vec!["TP1.1".to_owned(), "TP101.1".to_owned()]),
            ("/CTRL_B", vec!["TP102.1".to_owned(), "TP2.1".to_owned()]),
        ]
    );
    let cycle_rows = group_compilation
        .diagnostics()
        .iter()
        .filter(|row| row.code == KiCadDiagnosticCode::BusAliasCycle)
        .collect::<Vec<_>>();
    assert_eq!(cycle_rows.len(), 2, "{cycle_rows:#?}");
    let mut cycle_sources = cycle_rows
        .iter()
        .map(|row| row.source_path.as_str())
        .collect::<Vec<_>>();
    cycle_sources.sort_unstable();
    assert_eq!(
        cycle_sources,
        [
            "project-bus-alias/member_sheet.kicad_sch",
            "project-bus-alias/project_bus_alias_hierarchy.kicad_sch",
        ]
    );
    for row in &cycle_rows {
        assert_eq!(row.severity(), KiCadDiagnosticSeverity::Warning);
        assert_eq!(row.object_kind, "label");
        assert!(row.object_uuid.is_some());
        assert!(row.occurrence.is_some());
        assert!(
            row.message
                .contains("\"CTRL\" repeats inside its own expansion"),
            "{}",
            row.message
        );
        assert!(!row.code.concerns_drawing());
    }
}

fn merged_net_count(bundle: &SourceBundle) -> usize {
    let index = SchematicBundleIndex::build(bundle).expect("project alias index");
    build_schematic_scalar_design_nets(&index, 1)
        .expect("project alias design")
        .nets
        .iter()
        .filter(|net| net.terminals.len() == 2)
        .count()
}

fn terminal_refs(net: &kicad_monkey_core::SchematicDesignNet) -> Vec<String> {
    net.terminals
        .iter()
        .map(|terminal| format!("{}.{}", terminal.designator, terminal.pin))
        .collect()
}

fn fixture_index() -> SchematicBundleIndex {
    SchematicBundleIndex::build(&fixture_bundle()).expect("project bus-alias schematic index")
}

/// The `input/` folder of the `bus_alias/<case>` synthetic case.
fn case_root(case: &str) -> PathBuf {
    synthetic_case("bus_alias", case)
        .expect("bus_alias synthetic case")
        .join("input")
}

fn fixture_root() -> PathBuf {
    case_root(HIERARCHY.0)
}

fn fixture_bundle() -> SourceBundle {
    case_bundle(HIERARCHY, "project-bus-alias")
}

/// One alias case's project, root and child sheet under `folder` in the bundle.
fn case_bundle((case, stem): (&str, &str), folder: &str) -> SourceBundle {
    let root = case_root(case);
    let project = format!("{stem}.kicad_pro");
    let schematic = format!("{stem}.kicad_sch");
    let files = [
        (project.as_str(), SourceKind::Project),
        (schematic.as_str(), SourceKind::Schematic),
        ("member_sheet.kicad_sch", SourceKind::Schematic),
    ];
    let buffers = files
        .iter()
        .map(|(name, _)| std::fs::read(root.join(name)).expect("fixture source"))
        .collect::<Vec<_>>();
    let paths = files
        .iter()
        .map(|(name, kind)| (format!("{folder}/{name}"), *kind))
        .collect::<Vec<_>>();
    source_bundle(&paths, buffers)
}

fn modified_fixture_bundle(
    project_aliases: serde_json::Value,
    legacy_members: &[&str],
) -> SourceBundle {
    let root = fixture_root();
    let project = serde_json::to_vec(&serde_json::json!({
        "schematic": {
            "bus_aliases": project_aliases,
            "subpart_first_id": 65,
            "subpart_id_separator": 0,
        }
    }))
    .expect("project JSON");
    let legacy_form = format!(
        "(bus_alias \"CTRL\" (members {}))",
        legacy_members
            .iter()
            .map(|member| format!("\"{member}\""))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let inject_legacy = |name: &str| {
        std::fs::read_to_string(root.join(name))
            .expect("fixture schematic")
            .replacen("(kicad_sch", &format!("(kicad_sch\n  {legacy_form}"), 1)
            .into_bytes()
    };
    source_bundle(
        &[
            (
                "project-bus-alias/project_bus_alias_hierarchy.kicad_pro".to_owned(),
                SourceKind::Project,
            ),
            (
                "project-bus-alias/project_bus_alias_hierarchy.kicad_sch".to_owned(),
                SourceKind::Schematic,
            ),
            (
                "project-bus-alias/member_sheet.kicad_sch".to_owned(),
                SourceKind::Schematic,
            ),
        ],
        vec![
            project,
            inject_legacy("project_bus_alias_hierarchy.kicad_sch"),
            inject_legacy("member_sheet.kicad_sch"),
        ],
    )
}

fn source_bundle(paths: &[(String, SourceKind)], buffers: Vec<Vec<u8>>) -> SourceBundle {
    let sources = paths
        .iter()
        .enumerate()
        .map(|(slot, (path, kind))| descriptor(path, *kind, slot as u32, &buffers[slot]))
        .collect();
    SourceBundle::from_manifest(
        SourceBundleManifestA0 {
            project_path: Some(paths[0].0.clone()),
            root_schematic_path: paths[1].0.clone(),
            schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
            sources,
            type_: "kicad_monkey.source_bundle_manifest".to_owned(),
            version: "a0".to_owned(),
        },
        buffers,
    )
    .expect("project alias source bundle")
}

fn descriptor(path: &str, kind: SourceKind, slot: u32, bytes: &[u8]) -> SourceBundleSource {
    SourceBundleSource {
        kind,
        path: path.to_owned(),
        slot: slot.into(),
        source_bytes: bytes.len().to_string().into(),
    }
}
