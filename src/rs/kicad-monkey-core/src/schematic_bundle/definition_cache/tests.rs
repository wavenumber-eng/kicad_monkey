use super::*;
use crate::{PcbLimits, PcbView};
use serde_json::{Value, json};

const ROOT: &str = r#"(kicad_sch (version 20260306) (uuid root)
 (sheet (uuid a) (property "Sheetname" "First") (property "Sheetfile" "child.kicad_sch"))
 (sheet (uuid b) (property "Sheetname" "Second") (property "Sheetfile" "child.kicad_sch"))
 (symbol_instances (path "/a/part" (reference "U1") (unit 1))
   (path "/b/part" (reference "U2") (unit 1))))"#;
const CHILD: &str = r#"(kicad_sch (version 20260306) (uuid child)
 (lib_symbols
   (symbol "Demo:Base" (property "Description" "captured base")
     (symbol "Base_1_1" (pin passive line (at 0 0 0) (length 2.54) (name "A") (number "1"))))
   (symbol "Demo:Part" (extends "Base")))
 (symbol (lib_id "Demo:Part") (at 1 2 27.799999999999997) (uuid part) (unit 1)
   (property "Reference" "U") (property "Value" "part")
   (property "Blank" "") (property "MPN" "first") (property "MPN" "last"))
 (wire (pts (xy 0 0) (xy 1 0))) (wire (pts (xy 1 0) (xy 2 0)))
 (junction (at 1 0) (uuid junction)) (label "SIGNAL" (at 2 0) (uuid label)))"#;
const PROJECT: &str = r#"{"schematic":{"variants":[{"name":"Production","description":"build"}]}}"#;
fn bundle(root: &str, child: &str, project: &str) -> SourceBundle {
    let files = [
        ("root.kicad_pro", "project", project),
        ("root.kicad_sch", "schematic", root),
        ("child.kicad_sch", "schematic", child),
    ];
    let manifest = serde_json::from_value(json!({"type":"kicad_monkey.source_bundle_manifest",
        "schema":"kicad_monkey.source_bundle_manifest.a0","version":"a0",
        "project_path":"root.kicad_pro","root_schematic_path":"root.kicad_sch",
        "sources":files.iter().enumerate().map(|(slot,(path,kind,source))|
            json!({"path":path,"kind":kind,"slot":slot,"source_bytes":source.len().to_string()})).collect::<Vec<_>>()})).unwrap();
    SourceBundle::from_manifest(
        manifest,
        files
            .iter()
            .map(|(_, _, source)| source.as_bytes().to_vec())
            .collect(),
    )
    .unwrap()
}
fn receipts(bundle: &SourceBundle, replay: bool) -> Vec<ParsedSchematicDefinition> {
    let mut result = bundle
        .sources()
        .filter(|source| source.kind() == SourceKind::Schematic)
        .map(|source| {
            let parsed =
                ParsedSchematicDefinition::parse_named(source.path(), source.text().unwrap())
                    .unwrap();
            if replay {
                ParsedSchematicDefinition::replay(
                    source.path(),
                    source.text().unwrap(),
                    &parsed.encode().unwrap(),
                )
                .unwrap()
            } else {
                parsed
            }
        })
        .collect::<Vec<_>>();
    result.reverse(); // Deliberately unlike either discovery or normal manifest order.
    result
}
fn assert_indexes_equal(fresh: &SchematicBundleIndex, replay: &SchematicBundleIndex) {
    assert_eq!(
        fresh.definitions().collect::<Vec<_>>(),
        replay.definitions().collect::<Vec<_>>()
    );
    assert_eq!(
        fresh.occurrences().collect::<Vec<_>>(),
        replay.occurrences().collect::<Vec<_>>()
    );
    for occurrence in fresh.occurrences() {
        assert_eq!(
            fresh.effective_symbols(occurrence.index, None).unwrap(),
            replay.effective_symbols(occurrence.index, None).unwrap()
        );
        assert_eq!(
            fresh.symbol_terminals(occurrence.index).unwrap(),
            replay.symbol_terminals(occurrence.index).unwrap()
        );
    }
}

#[test]
fn parsed_receipts_preserve_repeated_hierarchy_legacy_inheritance_terminals_and_connectivity() {
    let bundle = bundle(ROOT, CHILD, PROJECT);
    let fresh = SchematicBundleIndex::build(&bundle).unwrap();
    for persisted in [false, true] {
        let rebuilt = SchematicBundleIndex::build_from_admitted_definitions(
            &bundle,
            receipts(&bundle, persisted),
        )
        .unwrap();
        assert_indexes_equal(&fresh, &rebuilt);
        assert_eq!(
            rebuilt.effective_symbols(2, None).unwrap()[0].reference,
            "U1"
        );
        assert_eq!(
            rebuilt.effective_symbols(3, None).unwrap()[0].reference,
            "U2"
        );
        assert!(!rebuilt.symbol_terminals(2).unwrap().is_empty());
        let child = rebuilt.definition("child.kicad_sch").unwrap();
        assert_eq!(
            child.symbols[0].angle_degrees.to_bits(),
            27.799999999999997_f64.to_bits()
        );
        assert!(child.connectivity.connected(
            crate::SchematicPoint { x_iu: 0, y_iu: 0 },
            crate::SchematicPoint {
                x_iu: 20_000,
                y_iu: 0
            }
        ));
    }
}

#[test]
fn replay_rebuilds_modern_suffix_variant_indexes_and_exact_angle_bits() {
    let child = CHILD.replace(
        "(property \"MPN\" \"last\")",
        r#"(property "MPN" "last")
       (instances (project "root" (path "/prefix/a" (reference "MODERN") (unit 1)
         (variant (name "Production") (dnp yes) (field (name "MPN") (value ""))))))"#,
    );
    let child = child.replace("27.799999999999997", "23.456789");
    let bundle = bundle(ROOT, &child, PROJECT);
    let fresh = SchematicBundleIndex::build(&bundle).unwrap();
    let rebuilt =
        SchematicBundleIndex::build_from_admitted_definitions(&bundle, receipts(&bundle, true))
            .unwrap();
    assert_indexes_equal(&fresh, &rebuilt);
    let placed = &rebuilt.definition("child.kicad_sch").unwrap().symbols[0];
    assert_eq!(placed.angle_degrees.to_bits(), 23.456789_f64.to_bits());
    assert!(
        placed
            .unique_instance_for_path("/prefix/a")
            .unwrap()
            .unwrap()
            .variant("Production")
            .is_some()
    );
    assert_eq!(
        fresh.effective_symbols(2, Some("Production")).unwrap(),
        rebuilt.effective_symbols(2, Some("Production")).unwrap()
    );
    let board = PcbView::parse("(kicad_pcb (version 20260101))", PcbLimits::default()).unwrap();
    let first = fresh
        .selected_assembly_variant_context(&bundle, &board, "Production")
        .unwrap();
    let second = rebuilt
        .selected_assembly_variant_context(&bundle, &board, "Production")
        .unwrap();
    assert_eq!(first.symbols(), second.symbols());
    assert_eq!(first.sheets(), second.sheets());
    assert_eq!(first.diagnostics(), second.diagnostics());
    assert!(second.matches_sources(&bundle, board.source()));
}

#[test]
fn cache_replay_rejects_stale_named_bytes_profiles_corruption_and_private_lookup_fields() {
    let receipt = ParsedSchematicDefinition::parse_named("child.kicad_sch", CHILD).unwrap();
    let packet = receipt.encode().unwrap();
    for (path, source) in [
        ("foreign.kicad_sch", CHILD.to_owned()),
        ("child.kicad_sch", format!("{CHILD} ")),
    ] {
        assert!(matches!(
            ParsedSchematicDefinition::replay(path, &source, &packet),
            Err(SchematicDefinitionCacheError::Miss(_))
        ));
    }
    let base: Value = serde_json::from_slice(&packet).unwrap();
    assert!(
        !packet
            .windows(b"suffix_index".len())
            .any(|window| window == b"suffix_index")
    );
    for field in [
        "unknown",
        "connectivity",
        "legacy_symbol_instance_by_path",
        "library_pin_owner_by_symbol",
    ] {
        let mut altered = base.clone();
        altered["definition"][field] = json!([999999]);
        assert!(matches!(
            ParsedSchematicDefinition::replay(
                "child.kicad_sch",
                CHILD,
                &serde_json::to_vec(&altered).unwrap()
            ),
            Err(SchematicDefinitionCacheError::Miss(_))
        ));
    }
    let mut altered = base.clone();
    altered["definition"]["symbols"][0]["instance_by_path"] = json!({"fake":999999});
    assert!(matches!(
        ParsedSchematicDefinition::replay(
            "child.kicad_sch",
            CHILD,
            &serde_json::to_vec(&altered).unwrap()
        ),
        Err(SchematicDefinitionCacheError::Miss(_))
    ));
    assert!(matches!(
        ParsedSchematicDefinition::replay("child.kicad_sch", CHILD, b"{"),
        Err(SchematicDefinitionCacheError::Miss(_))
    ));
}

#[test]
fn admitted_definition_roster_rejects_duplicate_missing_foreign_and_current_source_mismatches() {
    let bundle = bundle(ROOT, CHILD, PROJECT);
    let mut duplicate = receipts(&bundle, true);
    duplicate.push(ParsedSchematicDefinition::parse_named("child.kicad_sch", CHILD).unwrap());
    assert!(SchematicBundleIndex::build_from_admitted_definitions(&bundle, duplicate).is_err());
    let mut missing = receipts(&bundle, true);
    missing.pop();
    assert!(SchematicBundleIndex::build_from_admitted_definitions(&bundle, missing).is_err());
    let mut foreign = receipts(&bundle, true);
    foreign.push(ParsedSchematicDefinition::parse_named("foreign.kicad_sch", CHILD).unwrap());
    assert!(SchematicBundleIndex::build_from_admitted_definitions(&bundle, foreign).is_err());
    let changed = self::bundle(ROOT, &format!("{CHILD} "), PROJECT);
    assert!(
        SchematicBundleIndex::build_from_admitted_definitions(&changed, receipts(&bundle, true))
            .is_err()
    );
}

#[test]
fn fresh_hierarchy_and_bundle_project_identity_are_not_replayed() {
    let original = bundle(ROOT, CHILD, PROJECT);
    let changed = bundle(
        ROOT,
        CHILD,
        r#"{"schematic":{"subpart_first_id":67,"variants":[{"name":"Production"}]}}"#,
    );
    let old = SchematicBundleIndex::build(&original).unwrap();
    let current =
        SchematicBundleIndex::build_from_admitted_definitions(&changed, receipts(&original, true))
            .unwrap();
    assert!(current.bundle_belongs_to(&changed));
    assert!(!old.bundle_belongs_to(&changed));
    assert_ne!(old.subpart_settings(), current.subpart_settings());
    let cyclic = ROOT.replace("child.kicad_sch", "root.kicad_sch");
    let cyclic = bundle(&cyclic, CHILD, PROJECT);
    // The hierarchy is realized afresh: a sheet that repeats an ancestor is
    // left out with an info, as KiCad loads it.
    let index =
        SchematicBundleIndex::build_from_admitted_definitions(&cyclic, receipts(&cyclic, true))
            .expect("a repeated ancestor is left out");
    assert!(
        index
            .diagnostics()
            .iter()
            .any(|row| row.code == crate::KiCadDiagnosticCode::SheetRecursion)
    );
}

#[test]
fn owned_packets_preserve_unknown_source_forms_and_detect_typed_body_corruption() {
    let source = CHILD.replace(
        "(uuid child)",
        "(uuid child) (future_unconsumed (opaque \"kept only in current bytes\"))",
    );
    let parsed = ParsedSchematicDefinition::parse_named("child.kicad_sch", &source).unwrap();
    let packet = parsed.encode().unwrap();
    let restored = ParsedSchematicDefinition::replay("child.kicad_sch", &source, &packet).unwrap();
    assert_eq!(parsed.definition(), restored.definition());
    let mut changed: Value = serde_json::from_slice(&packet).unwrap();
    changed["definition"]["symbols"][0]["uuid"] = json!("foreign");
    assert!(matches!(
        ParsedSchematicDefinition::replay(
            "child.kicad_sch",
            &source,
            &serde_json::to_vec(&changed).unwrap()
        ),
        Err(SchematicDefinitionCacheError::Miss(_))
    ));
    assert!(ParsedSchematicDefinition::parse_named("bad.kicad_sch", "(kicad_sch").is_err());
}
