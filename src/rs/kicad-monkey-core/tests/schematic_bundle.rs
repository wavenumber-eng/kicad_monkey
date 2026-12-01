use kicad_monkey_contracts::decode_source_bundle_manifest_a0;
use kicad_monkey_contracts::generated::source_bundle_manifest::{
    SourceBundleManifestA0, SourceBundleSource, SourceKind,
};
use kicad_monkey_core::{
    KiCadDiagnosticCode, KiCadDiagnosticSeverity, SchematicBundleIndex, SchematicDefinition,
    SchematicLabelScope, SchematicPageContextOverrides, SchematicPagePlotErrorKind,
    SchematicPagePlotRequest, SchematicPinShape, SchematicPlotOperation, SchematicPlotRecord,
    SchematicPoint, SourceBundle, SourceBundleErrorKind, project_schematic_page_plot_artifact_a0,
    schematic_page_plot_document,
};
use std::sync::Arc;

fn manifest(sources: Vec<SourceBundleSource>) -> SourceBundleManifestA0 {
    SourceBundleManifestA0 {
        project_path: Some("design/root.kicad_pro".to_owned()),
        root_schematic_path: "design/root.kicad_sch".to_owned(),
        schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
        sources,
        type_: "kicad_monkey.source_bundle_manifest".to_owned(),
        version: "a0".to_owned(),
    }
}

fn descriptor(path: &str, kind: SourceKind, slot: u32, bytes: &[u8]) -> SourceBundleSource {
    SourceBundleSource {
        kind,
        path: path.to_owned(),
        slot: slot.into(),
        source_bytes: bytes.len().to_string().into(),
    }
}

fn hierarchy_bundle() -> SourceBundle {
    hierarchy_bundle_with_child_suffix(b"")
}

fn hierarchy_bundle_with_child_suffix(child_suffix: &[u8]) -> SourceBundle {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (version 20250114)
      (generator eeschema)
      (generator_version "9.0")
      (uuid root-uuid)
      (sheet
        (uuid sheet-a)
        (property "Sheetname" "First")
        (property "Sheetfile" "sub/child.kicad_sch")
        (on_board no)
        (dnp yes)
        (instances (project "root"
          (path "/root-uuid/sheet-a" (page "7")))))
      (sheet
        (uuid sheet-b)
        (property "Sheet name" "Second")
        (property "Sheet file" "sub/child.kicad_sch")
        (instances (project "root"
          (path "/root-uuid/sheet-b" (page "9")))))
      (sheet_instances (path "/" (page "11"))))"#
        .to_vec();
    let mut child = br#"(kicad_sch
      (version 20250114)
      (uuid child-source)
      (sheet
        (uuid leaf-placement)
        (property "Sheetname" "Leaf")
        (property "Sheetfile" "../leaf.kicad_sch")
        (in_bom no)
        (exclude_from_sim yes)))"#
        .to_vec();
    child.extend_from_slice(child_suffix);
    let leaf = b"(kicad_sch (version 20250114) (uuid leaf-source))".to_vec();
    let sources = vec![
        descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
        descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
        descriptor(
            "design/sub/child.kicad_sch",
            SourceKind::Schematic,
            2,
            &child,
        ),
        descriptor("design/leaf.kicad_sch", SourceKind::Schematic, 3, &leaf),
    ];
    SourceBundle::from_manifest(manifest(sources), vec![project, root, child, leaf])
        .expect("hierarchy bundle")
}

fn projectless_bundle(root: &[u8]) -> SourceBundle {
    SourceBundle::from_manifest(
        SourceBundleManifestA0 {
            project_path: None,
            root_schematic_path: "root.kicad_sch".to_owned(),
            schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
            sources: vec![descriptor("root.kicad_sch", SourceKind::Schematic, 0, root)],
            type_: "kicad_monkey.source_bundle_manifest".to_owned(),
            version: "a0".to_owned(),
        },
        vec![root.to_vec()],
    )
    .expect("project-less bundle")
}

#[test]
fn shared_manifest_decodes_strictly_and_preserves_exact_byte_slots() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../tests/L0_foundation/vectors/source_bundle_a0_vectors.json"
    ))
    .expect("vectors");
    let manifest = decode_source_bundle_manifest_a0(
        &serde_json::to_vec(&vectors["manifest"]).expect("manifest JSON"),
    )
    .expect("strict manifest");
    let buffers = vectors["buffers_utf8"]
        .as_array()
        .expect("buffers")
        .iter()
        .map(|value| value.as_str().expect("buffer").as_bytes().to_vec())
        .collect::<Vec<_>>();
    let bundle = SourceBundle::from_manifest(manifest, buffers).expect("bundle");
    assert_eq!(bundle.sources().len(), 2);
    assert_eq!(bundle.total_bytes(), 47);
    assert_eq!(bundle.project().expect("project").bytes(), b"{}");
    assert_eq!(
        bundle.root_schematic().bytes(),
        b"(kicad_sch (version 20250114) (uuid root-id))"
    );
}

#[test]
fn manifest_slots_paths_sizes_kinds_and_project_json_fail_closed() {
    let project = b"{}".to_vec();
    let root = b"(kicad_sch)".to_vec();
    let base = vec![
        descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
        descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
    ];

    let mut duplicate_slot = base.clone();
    duplicate_slot[1].slot = 0.into();
    assert_eq!(
        SourceBundle::from_manifest(
            manifest(duplicate_slot),
            vec![project.clone(), root.clone()],
        )
        .expect_err("duplicate slot")
        .kind,
        SourceBundleErrorKind::Slot
    );

    let mut wrong_size = base.clone();
    wrong_size[1].source_bytes = "999".to_owned().into();
    assert_eq!(
        SourceBundle::from_manifest(manifest(wrong_size), vec![project.clone(), root.clone()],)
            .expect_err("wrong byte count")
            .kind,
        SourceBundleErrorKind::Contract
    );

    let mut escaping = base.clone();
    escaping[1].path = "../root.kicad_sch".to_owned();
    assert_eq!(
        SourceBundle::from_manifest(manifest(escaping), vec![project.clone(), root.clone()],)
            .expect_err("escaping path")
            .kind,
        SourceBundleErrorKind::Path
    );

    // A project that is not a JSON object stays in the bundle. Reading it is
    // one project_unreadable row naming the file; the schematic still loads.
    let bundle = SourceBundle::from_manifest(manifest(base), vec![b"[]".to_vec(), root])
        .expect("a non-object project stays in the bundle");
    let index =
        SchematicBundleIndex::build(&bundle).expect("the schematic loads without its project");
    assert!(index.diagnostics().iter().any(|row| {
        row.code == KiCadDiagnosticCode::ProjectUnreadable
            && row.source_path == "design/root.kicad_pro"
    }));
}

#[test]
fn schematics_are_scanned_once_and_repeated_pages_realize_distinct_occurrences() {
    let bundle = hierarchy_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("schematic hierarchy");
    assert_eq!(index.definitions().len(), 3);
    assert_eq!(index.occurrences().len(), 5);
    let occurrences = index.occurrences().collect::<Vec<_>>();
    assert_eq!(
        occurrences
            .iter()
            .map(|occurrence| occurrence.source_path.as_str())
            .collect::<Vec<_>>(),
        vec![
            "design/root.kicad_sch",
            "design/sub/child.kicad_sch",
            "design/leaf.kicad_sch",
            "design/sub/child.kicad_sch",
            "design/leaf.kicad_sch",
        ]
    );
    assert_eq!(occurrences[1].parent_index, Some(1));
    assert_eq!(occurrences[2].parent_index, Some(2));
    assert_eq!(occurrences[3].parent_index, Some(1));
    assert_eq!(occurrences[4].parent_index, Some(4));
    assert_eq!(occurrences[1].occurrence_address, "/root-uuid/sheet-a");
    assert_eq!(occurrences[3].occurrence_address, "/root-uuid/sheet-b");
}

#[test]
fn occurrence_aware_plot_artifacts_keep_repeated_child_pages_distinct() {
    let bundle = hierarchy_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("schematic index");
    let addresses = index
        .occurrences()
        .filter(|occurrence| occurrence.source_path == "design/sub/child.kicad_sch")
        .map(|occurrence| occurrence.occurrence_address.clone())
        .collect::<Vec<_>>();
    assert_eq!(addresses.len(), 2);

    let first = schematic_page_plot_document(
        &bundle,
        &index,
        SchematicPagePlotRequest::new(format!("{}/", addresses[0])),
    )
    .expect("first repeated child");
    let second = schematic_page_plot_document(
        &bundle,
        &index,
        SchematicPagePlotRequest::new(&addresses[1]),
    )
    .expect("second repeated child");
    assert_eq!(first.document().document_id, "child-source");
    assert_eq!(second.document().document_id, "child-source");
    assert_ne!(first.occurrence_address(), second.occurrence_address());
    assert_eq!(first.source_path(), "design/sub/child.kicad_sch");

    let first = project_schematic_page_plot_artifact_a0(first).expect("projected repeated child");
    let second =
        project_schematic_page_plot_artifact_a0(second).expect("second projected repeated child");
    assert_eq!(first.occurrence_address(), addresses[0]);
    assert_eq!(second.occurrence_address(), addresses[1]);
    assert_eq!(first.document().document_id, "child-source");
    assert_eq!(second.document().document_id, "child-source");

    let mut overridden_request = SchematicPagePlotRequest::new(&addresses[0]);
    overridden_request.context_overrides = SchematicPageContextOverrides {
        source_path: Some("preview/child.kicad_sch".to_owned()),
        document_id: Some("preview-child".to_owned()),
        sheet_name: Some("Preview Child".to_owned()),
    };
    let overridden = schematic_page_plot_document(&bundle, &index, overridden_request)
        .expect("overridden child context");
    assert_eq!(overridden.source_path(), "preview/child.kicad_sch");
    assert_eq!(overridden.document().document_id, "preview-child");
    let rendered_text = schematic_texts(overridden.document()).collect::<Vec<_>>();
    assert!(rendered_text.contains(&"Id: 7/5"));

    let missing =
        schematic_page_plot_document(&bundle, &index, SchematicPagePlotRequest::new("/absent"))
            .unwrap_err();
    assert_eq!(missing.kind, SchematicPagePlotErrorKind::MissingOccurrence);

    let malformed = schematic_page_plot_document(
        &bundle,
        &index,
        SchematicPagePlotRequest::new("relative/path"),
    )
    .unwrap_err();
    assert_eq!(
        malformed.kind,
        SchematicPagePlotErrorKind::MalformedSelector
    );
}

/// KiCad 10.0.8 names the root sheet when it loads the project, and the root
/// page's title block shows it as `${SHEETNAME}`: "root" for this project
/// without top-level sheets, "Root" without a project.
#[test]
fn root_page_title_block_shows_kicad_root_sheet_name() {
    let worksheet = b"(kicad_wks (setup (left_margin 0) (right_margin 0) (top_margin 0) (bottom_margin 0)) (tbtext \"name=${SHEETNAME}\" (pos 0 0 ltcorner)))";
    let page_texts = |bundle: &SourceBundle| {
        let index = SchematicBundleIndex::build(bundle).expect("schematic index");
        let address = index
            .occurrences()
            .next()
            .expect("root occurrence")
            .occurrence_address
            .clone();
        let mut request = SchematicPagePlotRequest::new(address);
        request.worksheet_source = Some(worksheet.to_vec());
        let page = schematic_page_plot_document(bundle, &index, request).expect("root page");
        let texts = schematic_texts(page.document())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        (index.root_sheet_name().to_owned(), texts)
    };
    let (name, texts) = page_texts(&hierarchy_bundle());
    assert_eq!(name, "root");
    assert!(texts.contains(&"name=root".to_owned()), "{texts:?}");
    let (name, texts) = page_texts(&projectless_bundle(b"(kicad_sch (uuid lone))"));
    assert_eq!(name, "Root");
    assert!(texts.contains(&"name=Root".to_owned()), "{texts:?}");
}

#[test]
fn occurrence_plot_rejects_stale_indexes_for_complete_and_projectless_bundles() {
    let bundle = hierarchy_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("schematic index");
    let same_project_different_schematic = hierarchy_bundle_with_child_suffix(b"\n ");
    let error = schematic_page_plot_document(
        &same_project_different_schematic,
        &index,
        SchematicPagePlotRequest::new("/root-uuid"),
    )
    .unwrap_err();
    assert_eq!(error.kind, SchematicPagePlotErrorKind::BundleMismatch);

    let first = projectless_bundle(b"(kicad_sch (uuid first))");
    let second = projectless_bundle(b"(kicad_sch (uuid second))");
    let index = SchematicBundleIndex::build(&first).expect("project-less index");
    let address = index
        .occurrences()
        .next()
        .expect("project-less root occurrence")
        .occurrence_address
        .clone();
    let root =
        schematic_page_plot_document(&first, &index, SchematicPagePlotRequest::new(&address))
            .expect("root occurrence plot");
    assert_eq!(root.occurrence_address(), address);
    let error =
        schematic_page_plot_document(&second, &index, SchematicPagePlotRequest::new(address))
            .unwrap_err();
    assert_eq!(error.kind, SchematicPagePlotErrorKind::BundleMismatch);
}

fn schematic_texts(
    document: &kicad_monkey_core::SchematicPlotDocument,
) -> impl Iterator<Item = &str> {
    document.records.iter().flat_map(|record| {
        let operations = match record {
            SchematicPlotRecord::SheetHeader(value) => &value.operations,
            SchematicPlotRecord::Connectivity(value) => &value.operations,
            SchematicPlotRecord::Annotation(value) => &value.operations,
            SchematicPlotRecord::Graphic(value) => &value.operations,
            SchematicPlotRecord::RuleArea(value) => &value.operations,
            SchematicPlotRecord::Image(value) => &value.operations,
            SchematicPlotRecord::Table(value) => &value.operations,
            SchematicPlotRecord::SymbolInstance(value) => &value.operations,
            SchematicPlotRecord::SymbolOverplot(value) => &value.operations,
            SchematicPlotRecord::Sheet(value) => &value.operations,
        };
        operations.iter().filter_map(|operation| match operation {
            SchematicPlotOperation::Plotter(kicad_monkey_core::PlotterOperation::Text(value)) => {
                Some(value.text.as_str())
            }
            SchematicPlotOperation::Text(value) => Some(value.text.text.as_str()),
            _ => None,
        })
    })
}

#[test]
fn profiled_index_preserves_results_and_separates_internal_phases() {
    let bundle = hierarchy_bundle();
    let (index, profile) =
        SchematicBundleIndex::build_profiled(&bundle).expect("profiled schematic hierarchy");

    assert_eq!(index.definitions().len(), 3);
    assert_eq!(index.occurrences().len(), 5);
    assert!(
        profile
            .parse_definitions_ns
            .saturating_add(profile.realize_occurrences_ns)
            .saturating_add(profile.assemble_indexes_ns)
            > 0
    );
}

#[test]
fn hierarchy_occurrences_fold_parent_policy_without_mutating_definitions() {
    let bundle = hierarchy_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("schematic hierarchy");
    let occurrences = index.occurrences().collect::<Vec<_>>();
    assert!(occurrences[1].effective_dnp);
    assert!(!occurrences[1].effective_on_board);
    assert!(!occurrences[2].effective_in_bom);
    assert!(occurrences[2].effective_exclude_from_sim);
    assert!(occurrences[2].effective_dnp);
    assert!(!occurrences[2].effective_on_board);
    assert!(!occurrences[4].effective_in_bom);
    assert!(occurrences[4].effective_exclude_from_sim);
    assert!(!occurrences[4].effective_dnp);
    assert!(occurrences[4].effective_on_board);
}

/// As KiCad loads them, a missing sheet file keeps its sheet symbol and gets
/// an empty page with an error on the sheet; a sheet that repeats an ancestor
/// gets no page and is removed from its parent, an info
/// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:217-296;
/// eeschema/sch_sheet_path.cpp:1116-1144).
#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test exercises missing sheets and hierarchy cycles in one fixture"
)]
fn hierarchy_missing_sheets_get_empty_pages_and_cycles_are_left_out() {
    let project = b"{}".to_vec();
    let missing_root = br#"(kicad_sch
      (sheet (uuid missing) (property "Sheetfile" "missing.kicad_sch")))"#
        .to_vec();
    let missing_bundle = SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor(
                "design/root.kicad_sch",
                SourceKind::Schematic,
                1,
                &missing_root,
            ),
        ]),
        vec![project.clone(), missing_root],
    )
    .expect("missing-reference bundle boundary");
    let index =
        SchematicBundleIndex::build(&missing_bundle).expect("a missing sheet is an empty page");
    let pages = index.occurrences().collect::<Vec<_>>();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[1].source_path, "design/missing.kicad_sch");
    let empty = index.definition(&pages[1].source_path).expect("empty page");
    assert!(empty.symbols.is_empty() && empty.sheets.is_empty());
    let diagnostics = index.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, KiCadDiagnosticCode::SheetFileMissing);
    assert_eq!(diagnostics[0].severity(), KiCadDiagnosticSeverity::Error);
    assert_eq!(diagnostics[0].source_path, "design/root.kicad_sch");
    assert_eq!(diagnostics[0].object_kind, "sheet");
    assert_eq!(diagnostics[0].object_uuid.as_deref(), Some("missing"));
    assert!(diagnostics[0].message.contains("missing.kicad_sch"));

    let cycle_root = br#"(kicad_sch
      (sheet (uuid child) (property "Sheetfile" "sub/child.kicad_sch")))"#
        .to_vec();
    let cycle_child = br#"(kicad_sch
      (sheet (uuid root) (property "Sheetfile" "../root.kicad_sch")))"#
        .to_vec();
    let cycle_bundle = SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor(
                "design/root.kicad_sch",
                SourceKind::Schematic,
                1,
                &cycle_root,
            ),
            descriptor(
                "design/sub/child.kicad_sch",
                SourceKind::Schematic,
                2,
                &cycle_child,
            ),
        ]),
        vec![project, cycle_root, cycle_child],
    )
    .expect("cycle bundle boundary");
    let index =
        SchematicBundleIndex::build(&cycle_bundle).expect("a repeated ancestor is left out");
    let pages = index.occurrences().collect::<Vec<_>>();
    assert_eq!(pages.len(), 2);
    assert_eq!(
        index
            .removed_sheets("design/sub/child.kicad_sch")
            .collect::<Vec<_>>(),
        [0]
    );
    let diagnostics = index.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, KiCadDiagnosticCode::SheetRecursion);
    assert_eq!(diagnostics[0].severity(), KiCadDiagnosticSeverity::Info);
    assert_eq!(diagnostics[0].source_path, "design/sub/child.kicad_sch");
    assert_eq!(diagnostics[0].object_uuid.as_deref(), Some("root"));
}

/// R holds A and B; A uses B and B uses A. KiCad loads B's file once, under
/// R/A, and removes B's recursive sheet from that shared screen, so R/B has no
/// child (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:217-262). The
/// pages are R, R/A, R/A/B and R/B, as in KiCad and the Python lane, with one
/// `sheet_recursion` row.
#[test]
fn a_sheet_cycle_reached_from_two_entry_points_is_removed_from_its_file_once() {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (sheet (uuid a) (property "Sheetname" "A") (property "Sheetfile" "a.kicad_sch"))
      (sheet (uuid b) (property "Sheetname" "B") (property "Sheetfile" "b.kicad_sch")))"#
        .to_vec();
    let a = br#"(kicad_sch
      (sheet (uuid a-b) (property "Sheetname" "B") (property "Sheetfile" "b.kicad_sch")))"#
        .to_vec();
    let b = br#"(kicad_sch
      (sheet (uuid b-a) (property "Sheetname" "A") (property "Sheetfile" "a.kicad_sch")))"#
        .to_vec();
    let bundle = SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
            descriptor("design/a.kicad_sch", SourceKind::Schematic, 2, &a),
            descriptor("design/b.kicad_sch", SourceKind::Schematic, 3, &b),
        ]),
        vec![project, root, a, b],
    )
    .expect("cycle bundle boundary");
    let index = SchematicBundleIndex::build(&bundle).expect("a repeated ancestor is left out");
    let pages = index
        .occurrences()
        .map(|page| (page.human_address.as_str(), page.source_path.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        pages,
        [
            ("/", "design/root.kicad_sch"),
            ("/A/", "design/a.kicad_sch"),
            ("/A/B/", "design/b.kicad_sch"),
            ("/B/", "design/b.kicad_sch"),
        ]
    );
    assert_eq!(
        index
            .removed_sheets("design/b.kicad_sch")
            .collect::<Vec<_>>(),
        [0]
    );
    assert_eq!(index.removed_sheets("design/a.kicad_sch").count(), 0);
    let diagnostics = index.diagnostics();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    assert_eq!(diagnostics[0].code, KiCadDiagnosticCode::SheetRecursion);
    assert_eq!(diagnostics[0].source_path, "design/b.kicad_sch");
    assert_eq!(diagnostics[0].object_uuid.as_deref(), Some("b-a"));
}

/// KiCad loads a sheet's file under whatever name the sheet gives; a legacy
/// `.sch` file the s-expression loader cannot read is an empty page with an
/// error, and the project still loads
/// (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:264-283).
#[test]
fn sheet_file_with_another_name_loads_and_an_unreadable_one_is_an_empty_page() {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (sheet (uuid legacy) (property "Sheetfile" "legacy.sch")))"#
        .to_vec();
    let legacy = b"EESchema Schematic File Version 4\n$EndSCHEMATC\n".to_vec();
    let bundle = SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
            descriptor("design/legacy.sch", SourceKind::Schematic, 2, &legacy),
        ]),
        vec![project, root, legacy],
    )
    .expect("a sheet file need not be named .kicad_sch");
    let index = SchematicBundleIndex::build(&bundle).expect("an unreadable sheet is an empty page");
    let pages = index.occurrences().collect::<Vec<_>>();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[1].source_path, "design/legacy.sch");
    let empty = index.definition(&pages[1].source_path).expect("empty page");
    assert!(empty.symbols.is_empty() && empty.sheets.is_empty());
    let diagnostics = index.diagnostics();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].code,
        KiCadDiagnosticCode::SheetFileUnreadable
    );
    assert_eq!(diagnostics[0].severity(), KiCadDiagnosticSeverity::Error);
    assert_eq!(diagnostics[0].source_path, "design/root.kicad_sch");
    assert_eq!(diagnostics[0].object_uuid.as_deref(), Some("legacy"));
}

#[test]
fn typed_connectivity_carriers_preserve_scope_and_wire_topology() {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (version 20250114)
      (uuid root-uuid)
      (wire (pts (xy 0 0) (xy 10 0)) (uuid wire-a))
      (wire (pts (xy 10 0) (xy 20 0)) (uuid wire-b))
      (bus (pts (xy 0 10) (xy 20 10)) (uuid bus-a))
      (bus_entry (at 5 10) (size 0 -10) (uuid entry-a))
      (junction (at 10 0) (uuid junction-a))
      (no_connect (at 30 0) (uuid nc-a))
      (label "LOCAL" (at 0 0 0) (uuid label-a))
      (global_label "GLOBAL" (shape output) (at 20 0 0) (uuid label-b))
      (hierarchical_label "PORT" (shape bidirectional) (at 5 0 0) (uuid label-c)))"#
        .to_vec();
    let bundle = SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
        ]),
        vec![project, root],
    )
    .expect("typed schematic bundle");
    let index = SchematicBundleIndex::build(&bundle).expect("typed schematic index");
    let definition = index
        .definition("design/root.kicad_sch")
        .expect("root definition");

    assert_carrier_inventory(definition);
    assert_wire_topology(definition);
}

fn assert_carrier_inventory(definition: &SchematicDefinition) {
    assert_eq!(definition.wires.len(), 2);
    assert_eq!(definition.buses.len(), 1);
    assert_eq!(definition.bus_entries.len(), 1);
    assert_eq!(definition.junctions.len(), 1);
    assert_eq!(definition.no_connects.len(), 1);
    assert_eq!(definition.labels.len(), 3);
    assert_eq!(definition.labels[0].scope, SchematicLabelScope::Local);
    assert_eq!(definition.labels[1].scope, SchematicLabelScope::Global);
    assert_eq!(definition.labels[1].shape, "output");
    assert_eq!(
        definition.labels[2].scope,
        SchematicLabelScope::Hierarchical
    );
    assert_eq!(definition.labels[2].shape, "bidirectional");
}

fn assert_wire_topology(definition: &SchematicDefinition) {
    let origin = SchematicPoint { x_iu: 0, y_iu: 0 };
    let far_wire = SchematicPoint {
        x_iu: 200_000,
        y_iu: 0,
    };
    assert!(definition.connectivity.connected(origin, far_wire));
    assert_eq!(
        definition
            .connectivity
            .component(origin)
            .expect("wire component"),
        &[
            SchematicPoint { x_iu: 0, y_iu: 0 },
            SchematicPoint {
                x_iu: 100_000,
                y_iu: 0,
            },
            SchematicPoint {
                x_iu: 200_000,
                y_iu: 0,
            },
        ]
    );
    assert!(!definition.connectivity.connected(
        SchematicPoint {
            x_iu: 0,
            y_iu: 100_000
        },
        SchematicPoint {
            x_iu: 200_000,
            y_iu: 100_000,
        }
    ));
    assert!(
        definition
            .connectivity
            .component(SchematicPoint {
                x_iu: 300_000,
                y_iu: 0
            })
            .is_none()
    );
}

#[test]
fn hierarchical_sheet_pins_are_typed() {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (sheet
        (uuid child)
        (property "Sheetfile" "child.kicad_sch")
        (pin "DATA" bidirectional (at 12.7 25.4 180) (uuid pin-a))
        (pin "READY" output (at 0 0 0))
        (pin "MISSING" (at 0 0 0))
        (pin "UNKNOWN" bogus (at 0 0 0))))"#
        .to_vec();
    let child = b"(kicad_sch)".to_vec();
    let bundle = SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
            descriptor("design/child.kicad_sch", SourceKind::Schematic, 2, &child),
        ]),
        vec![project, root, child],
    )
    .expect("sheet pin bundle");
    let index = SchematicBundleIndex::build(&bundle).expect("sheet pin index");
    let pin = &index
        .definition("design/root.kicad_sch")
        .expect("root")
        .sheets[0]
        .pins[0];
    assert_eq!(pin.name, "DATA");
    assert_eq!(pin.shape, SchematicPinShape::Bidirectional);
    assert_eq!(pin.uuid, "pin-a");
    assert_eq!(
        pin.at,
        SchematicPoint {
            x_iu: 127_000,
            y_iu: 254_000
        }
    );
    let pins = &index
        .definition("design/root.kicad_sch")
        .expect("root")
        .sheets[0]
        .pins;
    assert_eq!(pins[1].shape, SchematicPinShape::Output);
    assert_eq!(pins[2].shape, SchematicPinShape::Input);
    assert_eq!(pins[3].shape, SchematicPinShape::Input);
}

#[test]
fn placed_symbols_preserve_source_fields_and_children() {
    let bundle = placed_symbol_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("placed symbol index");
    let symbol = &index
        .definition("design/root.kicad_sch")
        .expect("root")
        .symbols[0];
    assert_eq!(
        (symbol.lib_id.as_str(), symbol.lib_name.as_str()),
        ("Device:R", "R")
    );
    assert_eq!(
        symbol.at,
        SchematicPoint {
            x_iu: 127_000,
            y_iu: 254_000
        }
    );
    assert_eq!(
        (symbol.angle_degrees, symbol.unit, symbol.convert),
        (90.0, 2, 2)
    );
    assert_eq!(symbol.mirror.as_deref(), Some("x"));
    assert!(symbol.exclude_from_sim && symbol.dnp && symbol.fields_autoplaced);
    assert!(!symbol.in_bom && !symbol.on_board && !symbol.in_pos_files);
    assert_eq!(symbol.properties[0].key, "Reference");
    assert_eq!(symbol.properties[1].value, "10k");
    assert_eq!(symbol.pins[0].number, "1");
    assert_eq!(symbol.pins[0].alternate.as_deref(), Some("ALT"));
    assert_eq!(symbol.pins[1].uuid, "pin-2");
}

#[test]
fn modern_and_legacy_symbol_instance_overlays_are_typed_and_indexed() {
    let bundle = placed_symbol_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("placed symbol index");
    let definition = index.definition("design/root.kicad_sch").expect("root");
    let symbol = &definition.symbols[0];
    let instance = symbol
        .unique_instance_for_path("/root/")
        .expect("unique modern path")
        .expect("normalized modern path");
    assert_eq!(
        (
            instance.project.as_ref(),
            instance.reference.as_str(),
            instance.unit
        ),
        ("demo", "R1", 2)
    );
    let variant = instance.variant("DNP").expect("variant overlay");
    assert_eq!((variant.dnp, variant.in_bom), (Some(true), Some(false)));
    assert_eq!(variant.exclude_from_sim, None);
    assert_eq!(
        (
            variant.fields[0].name.as_str(),
            variant.fields[0].value.as_str()
        ),
        ("MPN", "variant-part")
    );
    let legacy = definition
        .legacy_symbol_instance("/symbol-b/")
        .expect("normalized legacy path");
    assert_eq!(
        (
            legacy.reference.as_str(),
            legacy.unit,
            legacy.value.as_str(),
            legacy.footprint.as_str()
        ),
        ("R9", 3, "legacy-value", "Legacy:Part")
    );
}

#[test]
fn effective_symbols_select_modern_legacy_and_variant_overlays() {
    let bundle = placed_symbol_bundle();
    let index = SchematicBundleIndex::build(&bundle).expect("effective symbol index");
    assert_eq!(index.project_name(), "root");
    let effective = index
        .effective_symbols(1, Some("DNP"))
        .expect("effective root symbols");
    assert_eq!(effective.len(), 2);
    assert_eq!(
        (
            effective[0].reference.as_str(),
            effective[0].unit,
            effective[0].value.as_str()
        ),
        ("R1", 2, "10k")
    );
    assert!(effective[0].dnp);
    assert!(!effective[0].in_bom);
    assert_eq!(effective[0].fields["MPN"], "variant-part");
    assert_eq!(
        (
            effective[1].reference.as_str(),
            effective[1].unit,
            effective[1].value.as_str()
        ),
        ("R9", 3, "1u")
    );
    assert!(index.effective_symbols(0, None).is_err());
}

fn placed_symbol_bundle() -> SourceBundle {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (symbol
        (lib_id "Device:R") (lib_name "R") (at 12.7 25.4 90) (mirror x)
        (unit 2) (convert 2) (exclude_from_sim yes) (in_bom no)
        (on_board no) (in_pos_files no) (dnp yes) (fields_autoplaced)
        (uuid symbol-a)
        (property "Reference" "R1") (property "Value" "10k")
        (pin "1" (uuid pin-1) (alternate "ALT")) (pin "2" (uuid pin-2))
        (instances
          (project "demo"
            (path "/root" (reference "R1") (unit 2)
              (variant (name "DNP") (dnp yes) (in_bom no)
                (field (name "MPN") (value "variant-part")))))))
      (symbol (lib_id "Device:C") (uuid symbol-b)
        (property "Reference" "C") (property "Value" "1u"))
      (symbol_instances
        (path "/symbol-b" (reference "R9") (unit 3)
          (value "legacy-value") (footprint "Legacy:Part"))))"#
        .to_vec();
    SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
        ]),
        vec![project, root],
    )
    .expect("placed symbol bundle")
}

#[test]
fn modern_symbol_instance_paths_require_exact_project_ownership() {
    let project = b"{}".to_vec();
    let root = br#"(kicad_sch
      (symbol (uuid symbol-a)
        (instances
          (project "demo")
          (foreign (path "/not-owned" (reference "R1") (unit 1))))))"#
        .to_vec();
    let bundle = SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
        ]),
        vec![project, root],
    )
    .expect("foreign instance bundle");
    let error = index_refusal(&bundle);
    assert_eq!(error.kind, SourceBundleErrorKind::Schematic);
    assert!(error.message.contains("outside its owning project"));
}

#[test]
fn symbol_instance_lookup_is_project_aware_and_rejects_ambiguity() {
    let bundle = schematic_with_root(
        br#"(kicad_sch
          (symbol (uuid symbol-a)
            (instances
              (project "alpha"
                (path "/same" (reference "A1"))
                (path "/same/" (reference "A2")))
              (project "beta"
                (path "/same" (reference "B1"))
                (path "/other" (reference "B2"))))))"#
            .to_vec(),
    );
    let index = SchematicBundleIndex::build(&bundle).expect("duplicate path index");
    let symbol = &index
        .definition("design/root.kicad_sch")
        .expect("root")
        .symbols[0];
    assert_eq!(
        symbol
            .instance_for_project("alpha", "/same")
            .expect_err("same-project duplicate must be ambiguous")
            .matches,
        2
    );
    assert_eq!(
        symbol
            .instance_for_project("beta", "/same/")
            .expect("unique beta path")
            .expect("beta path")
            .reference,
        "B1"
    );
    assert_eq!(
        symbol
            .unique_instance_for_path("/same")
            .expect_err("cross-project path must be ambiguous")
            .matches,
        3
    );
    assert_eq!(
        symbol
            .unique_instance_for_path("/other/")
            .expect("unique path")
            .expect("other path")
            .reference,
        "B2"
    );
    assert!(
        symbol
            .instance_for_project("missing", "/same")
            .expect("missing project is not ambiguous")
            .is_none()
    );
}

#[test]
fn repeated_instance_paths_share_one_project_name_allocation() {
    let project_name = "project-".to_owned() + &"x".repeat(64 * 1024);
    let mut paths = String::new();
    for index in 0..512 {
        paths.push_str(&format!(
            "(path \"/sheet/{index}\" (reference \"R{index}\") (unit 1))"
        ));
    }
    let root = format!(
        "(kicad_sch (symbol (uuid symbol-a) (instances (project \"{project_name}\" {paths}))))"
    );
    let bundle = schematic_with_root(root.into_bytes());
    let index = SchematicBundleIndex::build(&bundle).expect("shared project allocation index");
    let instances = &index
        .definition("design/root.kicad_sch")
        .expect("root")
        .symbols[0]
        .instances;
    assert_eq!(instances.len(), 512);
    assert!(
        instances
            .iter()
            .all(|instance| Arc::ptr_eq(&instances[0].project, &instance.project))
    );
}

fn schematic_with_root(root: Vec<u8>) -> SourceBundle {
    let project = b"{}".to_vec();
    SourceBundle::from_manifest(
        manifest(vec![
            descriptor("design/root.kicad_pro", SourceKind::Project, 0, &project),
            descriptor("design/root.kicad_sch", SourceKind::Schematic, 1, &root),
        ]),
        vec![project, root],
    )
    .expect("single schematic bundle")
}

/// A parse refusal the index now keeps beside an empty page: the file's
/// error, as `unreadable_sources` reports it.
fn index_refusal(bundle: &kicad_monkey_core::SourceBundle) -> kicad_monkey_core::SourceBundleError {
    let index = kicad_monkey_core::SchematicBundleIndex::build(bundle)
        .expect("the index draws an empty page instead of stopping");
    index
        .unreadable_sources()
        .next()
        .map(|(_, error)| error.clone())
        .expect("an unreadable source")
}
