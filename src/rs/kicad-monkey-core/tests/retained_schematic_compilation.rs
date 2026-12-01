use kicad_monkey_contracts::generated::source_bundle_manifest::{
    SourceBundleManifestA0, SourceBundleSource, SourceKind,
};
use kicad_monkey_core::{
    KiCadContactSource, KiCadDiagnosticCode, KiCadDiagnosticSeverity, KiCadDnpPresentation,
    KiCadNamingField, KiCadPagePlotOptions, KiCadPageSource, KiCadSchematicCompilation,
    PLOTTER_TEXT_MAX_ERROR, PlotterOperation, PlotterTextCacheResources, PlotterTextFont,
    SchematicPlotDocument, SchematicPlotOperation, SchematicPlotRecord, SourceBundle,
    build_kicad_netlist,
};
use std::collections::BTreeMap;

const FLAT: &str = r#"(kicad_sch
  (uuid root)
  (lib_symbols (symbol "Demo:One" (symbol "Demo:One_1_1"
    (pin passive line (at 0 0 0) (name "P") (number "1")))))
  (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 0 0) (uuid r1)
    (unit 1) (on_board no) (property "Reference" "R1") (property "Value" "One")
    (pin "1" (uuid r1-pin)))
  (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 20 0 0) (uuid r2)
    (unit 1) (property "Reference" "R2") (property "Value" "One")
    (pin "1" (uuid r2-pin)))
  (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 40 0 0) (uuid r3)
    (unit 1) (property "Reference" "R3") (property "Value" "One")
    (pin "1" (uuid r3-pin)))
  (wire (pts (xy 0 0) (xy 20 0)) (uuid joined-wire))
  (label "SIGNAL" (at 0 0 0) (uuid signal-label))
  (no_connect (at 0 0) (uuid nc-r1))
  (no_connect (at 40 0) (uuid nc-r3)))"#;

#[test]
fn selected_schematic_variant_reuses_physical_sources_without_a_pcb() {
    let root = r#"(kicad_sch (version 20260306) (uuid root)
      (lib_symbols (symbol "Demo:One" (symbol "Demo:One_1_1"
        (pin passive line (at 0 0 0) (name "P") (number "1")))))
      (symbol (lib_id "Demo:One") (uuid r1) (unit 1) (at 0 0 0)
        (property "Reference" "R1") (property "Value" "Base") (property "MPN" "same")
        (pin "1" (uuid r1-pin))
        (instances (project "demo" (path "/root" (reference "R1") (unit 1)
          (variant (name "Production") (dnp yes) (in_bom no) (on_board no)
            (field (name "Value") (value "Selected"))
            (field (name "MPN") (value ""))))))))"#;
    let project = br#"{"schematic":{"variants":[{"name":"Production"}]}}"#;
    let owner = KiCadSchematicCompilation::build(bundle_with_project(root, None, project)).unwrap();
    let before = owner.components().to_vec();
    let selected = owner.variant_components("Production").unwrap();
    assert!(
        !selected.diagnostics.iter().any(|issue| issue.blocking),
        "{:?}",
        selected.diagnostics
    );
    let components = selected.components.unwrap();
    assert_eq!(components.len(), 1);
    let component = &components[0];
    assert_eq!(component.reference, "R1");
    assert_eq!(component.value, "Selected");
    assert_eq!(component.fields["MPN"], "");
    assert!(component.dnp);
    assert!(!component.in_bom);
    assert!(!component.on_board);
    assert_eq!(
        owner.components(),
        before,
        "selection does not mutate the physical compilation"
    );
    assert!(owner.variant_components("unknown").is_err());
}

#[test]
fn full_compile_retains_offboard_sources_and_pin_specific_no_connect() {
    let owner = compile(FLAT, None);
    assert_eq!(owner.components().len(), 3);
    let signal = owner
        .scalar()
        .nets
        .iter()
        // A local label is qualified by its hierarchy path, including root '/'.
        .position(|row| row.name == "/SIGNAL")
        .expect("root-local SIGNAL net");
    let members = &owner.scalar().nets[signal].terminals;
    assert_eq!(
        members.len(),
        2,
        "both physical pins survive the full compile"
    );
    assert_eq!(
        members
            .iter()
            .map(|row| (row.designator.as_str(), row.pin.as_str()))
            .collect::<std::collections::BTreeSet<_>>(),
        [("R1", "1"), ("R2", "1")].into_iter().collect(),
    );
    let contacts = &owner.bindings().contacts;
    let no_connect = |reference: &str| {
        let component = owner
            .components()
            .iter()
            .position(|row| row.facts.reference == reference)
            .unwrap();
        contacts
            .iter()
            .find(|row| {
                row.physical_pin
                    .is_some_and(|pin| pin.component_index == component)
            })
            .unwrap()
            .no_connect
    };
    assert_eq!(no_connect("R1"), Some(true));
    assert_eq!(
        no_connect("R2"),
        Some(false),
        "NC must not leak across a wire island"
    );
    assert_eq!(no_connect("R3"), Some(true));
    assert!(
        owner
            .scalar()
            .nets
            .iter()
            .any(|row| row.terminals.len() == 1 && row.terminals[0].designator == "R3")
    );
    assert_eq!(owner.bindings().wires.len(), 1);
    let wire = &owner.bindings().wires[0];
    let occurrence = owner
        .index()
        .occurrence(wire.member.occurrence_index)
        .unwrap();
    assert_eq!(
        owner
            .index()
            .definition(&occurrence.source_path)
            .unwrap()
            .wires[wire.wire_index]
            .uuid,
        "joined-wire"
    );
    let contribution = owner
        .bindings()
        .naming_contributions
        .iter()
        .find(|row| row.effective_text == "SIGNAL")
        .unwrap();
    let field = owner
        .naming_field(contribution.field.as_ref().unwrap())
        .unwrap();
    assert_eq!(
        (
            field.document_path,
            field.object_uuid,
            field.field_name,
            field.raw_value
        ),
        ("root.kicad_sch", "signal-label", "Text", "SIGNAL")
    );
    let exported = build_kicad_netlist(owner.index(), None).unwrap();
    assert!(!exported.components.iter().any(|row| row.reference == "R1"));
    assert!(
        owner
            .components()
            .iter()
            .any(|row| row.facts.reference == "R1" && !row.facts.on_board)
    );
    assert_eq!(
        contacts
            .iter()
            .map(|row| row.graph_terminal_index)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        contacts.len()
    );
}

const PAIR_ROOT: &str = r#"(kicad_sch (uuid root)
  (lib_symbols (symbol "Demo:Pair"
    (symbol "Demo:Pair_1_1" (pin passive line (at 0 0 0) (name "A") (number "1")))
    (symbol "Demo:Pair_2_1" (pin passive line (at 0 0 0) (name "B") (number "2")))))
  (sheet (uuid child-sheet) (property "Sheetname" "Child") (property "Sheetfile" "child.kicad_sch"))
  (symbol (lib_id "Demo:Pair") (lib_name "Demo:Pair") (at 0 0 0) (unit 1) (uuid z-body)
    (property "Reference" "U1") (property "Value" "RootValue") (property "Custom" "RootField")))"#;
const PAIR_CHILD: &str = r#"(kicad_sch (uuid child)
  (lib_symbols (symbol "Demo:Pair"
    (symbol "Demo:Pair_1_1" (pin passive line (at 0 0 0) (name "A") (number "1")))
    (symbol "Demo:Pair_2_1" (pin passive line (at 0 0 0) (name "B") (number "2")))))
  (symbol (lib_id "Demo:Pair") (lib_name "Demo:Pair") (at 0 0 0) (unit 2) (uuid a-body) (dnp yes)
    (property "Reference" "U1") (property "Value" "ChildValue") (property "Custom" "ChildField")))"#;

#[test]
fn cross_page_multipart_retains_all_members_and_declared_provider_resolution() {
    let owner = compile(PAIR_ROOT, Some(PAIR_CHILD));
    assert_eq!(owner.components().len(), 1);
    let component = &owner.components()[0];
    assert_eq!(component.sources.len(), 2);
    assert_eq!(
        component
            .pins
            .iter()
            .map(|row| row.number.as_str())
            .collect::<Vec<_>>(),
        ["1", "2"]
    );
    assert_eq!(component.facts.value, "RootValue");
    assert_eq!(component.facts.fields["Custom"], "RootField");
    assert!(
        component.facts.dnp,
        "lowest-UUID primary supplies the base policy"
    );
    for source in &component.sources {
        assert!(
            owner
                .bindings()
                .bodies
                .iter()
                .any(|row| row.source == *source && row.component_index == Some(0))
        );
        assert!(
            owner
                .issues()
                .iter()
                .any(|row| row.occurrence_index == Some(source.occurrence_index)
                    && row.reason.contains("differing unit fields/policies"))
        );
    }
    let raw_values = component
        .sources
        .iter()
        .map(|source| {
            let (_, symbol) = owner.symbol(*source).unwrap();
            symbol
                .properties
                .iter()
                .find(|row| row.key == "Value")
                .unwrap()
                .value
                .as_str()
        })
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(
        raw_values,
        ["RootValue", "ChildValue"].into_iter().collect()
    );
}

#[test]
fn multipart_cache_names_and_library_pin_text_visibility_do_not_change_compatibility() {
    let child = PAIR_CHILD.replace("Demo:Pair", "Demo:Pair_1").replace(
        "(symbol \"Demo:Pair_1\"",
        "(symbol \"Demo:Pair_1\" (pin_numbers hide)",
    );
    let owner = compile(PAIR_ROOT, Some(&child));
    assert_eq!(owner.components().len(), 1);
    assert_eq!(owner.components()[0].sources.len(), 2);
    assert_eq!(
        owner.components()[0]
            .pins
            .iter()
            .map(|row| row.number.as_str())
            .collect::<Vec<_>>(),
        ["1", "2"]
    );
}

/// KiCad's netlist takes a multi-unit reference once and keeps each unit's
/// own cached symbol (eeschema/netlist_exporters/netlist_exporter_base.cpp:
/// 231-303), so a repeated unit and differing unit definitions compile and
/// are reported as info, never refused.
#[test]
fn repeated_units_and_differing_unit_definitions_compile_with_info() {
    let same_unit = PAIR_CHILD.replace("(unit 2)", "(unit 1)");
    let owner = KiCadSchematicCompilation::build(bundle(PAIR_ROOT, Some(&same_unit)))
        .expect("a repeated unit compiles");
    assert_eq!(owner.components().len(), 1);
    assert!(owner.diagnostics().iter().any(|row| {
        row.code == KiCadDiagnosticCode::ComponentUnitRepeated
            && row.severity() == KiCadDiagnosticSeverity::Info
    }));
    let different_library = PAIR_CHILD.replace("(name \"B\")", "(name \"Different\")");
    let owner = KiCadSchematicCompilation::build(bundle(PAIR_ROOT, Some(&different_library)))
        .expect("differing unit definitions compile");
    assert_eq!(owner.components().len(), 1);
    assert!(owner.diagnostics().iter().any(|row| {
        row.code == KiCadDiagnosticCode::ComponentUnitDefinitionsDiffer
            && row.severity() == KiCadDiagnosticSeverity::Info
    }));
}

/// One object KiCad Monkey cannot draw is left out with an error and the rest
/// of the page is drawn. KiCad itself refuses the whole file for an image it
/// cannot decode (sch_io_kicad_sexpr_parser.cpp:4223-4224); something on the
/// page is preferred to nothing.
#[test]
fn undecodable_image_is_left_out_with_an_error_and_the_rest_draws() {
    let root = r#"(kicad_sch (version 20231120) (generator eeschema) (uuid root) (paper "A4")
      (image (at 50 50) (uuid "bad-image") (data "bm90IGFuIGltYWdl"))
      (wire (pts (xy 0 0) (xy 10 0)) (uuid "kept-wire")))"#;
    let owner = compile(root, None);
    let occurrence = owner.index().occurrences().next().unwrap().index;
    let page = owner
        .page_plot(occurrence, KiCadPagePlotOptions::default())
        .expect("the page plots without the image");
    let kinds = page
        .document()
        .records
        .iter()
        .map(|record| match record {
            SchematicPlotRecord::Connectivity(_) => "connectivity",
            SchematicPlotRecord::Image(_) => "image",
            _ => "other",
        })
        .collect::<Vec<_>>();
    assert!(kinds.contains(&"connectivity") && !kinds.contains(&"image"));
    let reported = page
        .diagnostics()
        .iter()
        .map(|row| {
            (
                row.code,
                row.severity(),
                row.object_kind.as_str(),
                row.object_uuid.as_deref(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        reported,
        [(
            KiCadDiagnosticCode::ObjectNotDrawn,
            KiCadDiagnosticSeverity::Error,
            "image",
            Some("bad-image")
        )]
    );
}

/// A form nested far deeper than any KiCad token loads, compiles and plots:
/// the tree parser and the projection keep explicit stacks and trees drop
/// iteratively. KiCad itself refuses a file with an unknown top-level token
/// (sch_io_kicad_sexpr_parser.cpp:3567); KiCad Monkey ignores the unknown
/// form, as it ignores every unknown form, and draws the rest of the page.
#[test]
fn deeply_nested_unknown_form_does_not_stop_the_page() {
    const DEPTH: usize = 200_000;
    let mut deep = String::with_capacity(DEPTH * 4);
    for _ in 0..DEPTH {
        deep.push_str("(n ");
    }
    for _ in 0..DEPTH {
        deep.push(')');
    }
    let root = format!(
        "(kicad_sch (version 20250114) (uuid root) (paper \"A4\")          (wire (pts (xy 0 0) (xy 10 0)) (uuid w)) {deep})"
    );
    let owner = compile(&root, None);
    let occurrence = owner.index().occurrences().next().unwrap().index;
    let page = owner
        .page_plot(occurrence, KiCadPagePlotOptions::default())
        .expect("the page plots");
    assert!(
        page.document()
            .records
            .iter()
            .any(|record| matches!(record, SchematicPlotRecord::Connectivity(_)))
    );
    assert!(page.diagnostics().is_empty());
}

#[test]
fn expanded_physical_pins_reuse_compiler_expansion() {
    let stacked = FLAT.replace("(number \"1\")", "(number \"[1-2]\")");
    let owner = compile(&stacked, None);
    assert!(owner.components().iter().all(|row| {
        row.pins
            .iter()
            .map(|pin| pin.number.as_str())
            .collect::<Vec<_>>()
            == ["1", "2"]
    }));
    assert!(owner.bindings().scalar_terminals.iter().all(|row| {
        owner.components()[row.physical_pin.component_index].pins[row.physical_pin.pin_index].number
            != "[1-2]"
    }));
    assert!(
        owner
            .naming_field(&KiCadNamingField::LabelText {
                source_path: "root.kicad_sch".to_owned(),
                label_index: usize::MAX
            })
            .is_err()
    );
}

#[test]
fn implicit_hidden_power_uses_library_pin_name_and_never_unrelated_ic_value() {
    let source = r#"(kicad_sch (uuid root)
      (lib_symbols (symbol "Demo:IC" (symbol "Demo:IC_1_1"
        (pin passive line (at 0 0 0) (name "IN") (number "1"))
        (pin power_in line (at 10 0 0) hide (name "VCC") (number "2")))))
      (symbol (lib_id "Demo:IC") (lib_name "Demo:IC") (at 0 0 0) (unit 1) (uuid ic)
        (property "Reference" "U1") (property "Value" "Unrelated IC value")))"#;
    let owner = compile(source, None);
    assert!(owner.scalar().nets.iter().any(|row| {
        row.name == "VCC"
            && row
                .terminals
                .iter()
                .any(|pin| pin.designator == "U1" && pin.pin == "2")
    }));
    let contribution = owner
        .bindings()
        .naming_contributions
        .iter()
        .find(|row| row.effective_text == "VCC")
        .expect("implicit power driver retained");
    assert!(
        contribution.field.is_none(),
        "component Value is not the library pin name source"
    );
    assert!(owner.issues().iter().any(|row| {
        row.reason
            .contains("library-pin naming-field projection is unavailable")
    }));
    assert!(owner.bindings().contacts.iter().any(
        |row| matches!(&row.source, KiCadContactSource::Pin { pin_number, .. } if pin_number == "2")
            && row.physical_pin.is_some()
    ));
}

#[test]
fn pins_sharing_a_number_keep_their_own_saved_uuids_and_nets() {
    // KiCad hands each library pin its own saved placed pin, in saved order per
    // number (eeschema/sch_symbol.cpp:1201-1286). Two pins numbered "1" on two
    // nets are two terminals, as kicad-cli lists the pin on both nets.
    let source = r#"(kicad_sch (uuid root)
      (lib_symbols (symbol "Demo:Duplicate" (symbol "Demo:Duplicate_1_1"
        (pin passive line (at 0 0 0) (name "P") (number "1"))
        (pin passive line (at 20 0 0) (name "P") (number "1")))))
      (symbol (lib_id "Demo:Duplicate") (lib_name "Demo:Duplicate")
        (at 0 0 0) (unit 1) (uuid u1)
        (property "Reference" "U1") (property "Value" "Duplicate")
        (pin "1" (uuid pin-a)) (pin "1" (uuid pin-b)))
      (wire (pts (xy 0 0) (xy 10 0)) (uuid wire-a)))"#;
    let owner = compile(source, None);
    let terminals = &owner.graph().terminal_occurrences;
    let sources = terminals
        .iter()
        .map(|row| row.source_identity.sch_source_key_source_uuid.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(sources, [Some("pin-a"), Some("pin-b")]);
    assert_ne!(
        terminals[0].local_net_occurrence_ref,
        terminals[1].local_net_occurrence_ref
    );
    assert_eq!(owner.scalar().nets.len(), 2);
    assert!(owner.diagnostics().is_empty(), "{:?}", owner.diagnostics());

    // With no saved pin to tell them apart, the second pin has no stable
    // identity: the terminal keeps the first pin's net and the graph reports it.
    let unsaved = source.replace(r#"(pin "1" (uuid pin-a)) (pin "1" (uuid pin-b))"#, "");
    let owner = compile(&unsaved, None);
    assert_eq!(owner.graph().terminal_occurrences.len(), 1);
    assert_eq!(owner.scalar().nets.len(), 2);
    let reported = owner
        .diagnostics()
        .iter()
        .map(|row| (row.code, row.severity(), row.object_uuid.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        reported,
        [(
            KiCadDiagnosticCode::PinIdentityRepeated,
            KiCadDiagnosticSeverity::Warning,
            Some("u1")
        )]
    );
}

#[test]
fn repeated_native_pin_contact_keeps_the_first_pin_evidence_and_reports_a_difference() {
    // Two library primitives with no saved pin address one placed pin source.
    // Keeping both compiled drivers proves the graph's terminal-reuse path is
    // exercised.
    let source = r#"(kicad_sch (uuid root)
      (lib_symbols (symbol "Demo:Duplicate" (symbol "Demo:Duplicate_1_1"
        (pin passive line (at 0 0 0) (name "P") (number "1"))
        (pin passive line (at 0 0 0) (name "P") (number "1")))))
      (symbol (lib_id "Demo:Duplicate") (lib_name "Demo:Duplicate")
        (at 0 0 0) (unit 1) (uuid u1)
        (property "Reference" "U1") (property "Value" "Duplicate"))
      (wire (pts (xy 0 0) (xy 10 0)) (uuid common-wire))
      (no_connect (at 0 0) (uuid authored-nc)))"#;
    let owner = compile(source, None);
    let member = &owner.bindings().islands[0].member;
    assert_eq!(owner.subgraph(member.clone()).unwrap().pin_drivers.len(), 2);
    assert_eq!(owner.graph().terminal_occurrences.len(), 1);
    assert_eq!(owner.bindings().contacts.len(), 1);
    assert_eq!(owner.bindings().contacts[0].no_connect, Some(true));
    assert!(owner.bindings().contacts[0].physical_pin.is_some());

    // Move one primitive along the same wire: topology and source identity
    // still coincide, but the authored NC marker applies to one point. KiCad's
    // netlist keeps one pin per number; the contact keeps the first pin's
    // evidence and the difference is reported.
    let conflicting = source.replacen(
        "(pin passive line (at 0 0 0)",
        "(pin passive line (at 10 0 0)",
        1,
    );
    let owner = compile(&conflicting, None);
    assert_eq!(owner.graph().terminal_occurrences.len(), 1);
    assert_eq!(owner.bindings().contacts.len(), 1);
    assert_eq!(owner.scalar().nets.len(), 1);
    let reported = owner
        .diagnostics()
        .iter()
        .map(|row| (row.code, row.severity(), row.object_uuid.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        reported,
        [(
            KiCadDiagnosticCode::PinContactEvidenceDiffers,
            KiCadDiagnosticSeverity::Warning,
            Some("u1")
        )]
    );
    assert_eq!(owner.bindings().contacts[0].no_connect, Some(false));
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "integration test validates owned page plot wire, label, pin, and body coordinates end to end"
)]
fn owned_page_plot_captures_actual_wire_label_pin_and_body_locations() {
    let owner = compile(FLAT, None);
    let before = owner.scalar().clone();
    let fonts = page_fonts();
    let resources = PlotterTextCacheResources {
        fonts: &fonts,
        max_error: PLOTTER_TEXT_MAX_ERROR,
    };
    let page = owner
        .page_plot(
            1,
            KiCadPagePlotOptions {
                text_resources: Some(&resources),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(page.occurrence_index(), 1);
    assert_eq!(page.source_path(), "root.kicad_sch");
    assert!(page.source_bindings().iter().any(|row| matches!(
        row.source,
        KiCadPageSource::Wire { wire_index: 0 }
    ) && matches!(
        page.document().records[row.record_index],
        SchematicPlotRecord::Connectivity(_)
    )));
    assert!(page.source_bindings().iter().any(|row| matches!(
        row.source,
        KiCadPageSource::Contact(KiCadContactSource::NamingField {
            field: KiCadNamingField::LabelText { label_index: 0, .. },
            ..
        })
    )));
    assert_eq!(
        page.source_bindings()
            .iter()
            .filter(|row| matches!(row.source, KiCadPageSource::Symbol(_)))
            .count(),
        6
    );
    assert_eq!(
        page.document()
            .records
            .iter()
            .filter(|row| matches!(row, SchematicPlotRecord::SymbolInstance(_)))
            .count(),
        3
    );
    assert_eq!(
        page.document()
            .records
            .iter()
            .filter(|row| matches!(row, SchematicPlotRecord::SymbolOverplot(_)))
            .count(),
        3
    );
    let mut symbol_records = std::collections::HashMap::new();
    for row in page.source_bindings() {
        if let KiCadPageSource::Symbol(source) = &row.source {
            let families = symbol_records.entry(*source).or_insert((0, 0));
            match page.document().records[row.record_index] {
                SchematicPlotRecord::SymbolInstance(_) => families.0 += 1,
                SchematicPlotRecord::SymbolOverplot(_) => families.1 += 1,
                _ => panic!("body binding in wrong family"),
            }
        }
    }
    assert_eq!(symbol_records.len(), 3);
    assert!(symbol_records.values().all(|counts| *counts == (1, 1)));
    let pins = page
        .source_bindings()
        .iter()
        .filter(|row| {
            matches!(
                row.source,
                KiCadPageSource::Contact(KiCadContactSource::Pin { .. })
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(pins.len(), 6);
    for binding in pins {
        let block = binding.block.as_ref().unwrap();
        let operations = match &page.document().records[binding.record_index] {
            SchematicPlotRecord::SymbolInstance(row) => &row.operations,
            SchematicPlotRecord::SymbolOverplot(row) => &row.operations,
            _ => panic!("pin block in wrong record"),
        };
        assert!(matches!(
            operations[block.start_operation_index],
            SchematicPlotOperation::StartSymbolPinBlock(_)
        ));
        assert!(matches!(
            operations[block.end_operation_index],
            SchematicPlotOperation::EndBlock
        ));
    }
    assert_eq!(owner.scalar(), &before);
    assert!(
        page.issues()
            .iter()
            .any(|row| row.reason.contains("External worksheet bytes"))
    );
    assert!(
        owner
            .page_plot(usize::MAX, KiCadPagePlotOptions::default())
            .is_err()
    );
    // Without supplied outline metrics, text placement uses the stroke width-table
    // fallback (schematic_plotter_ir/text_metrics.rs) instead of failing.
    assert!(
        owner.page_plot(1, KiCadPagePlotOptions::default()).is_ok(),
        "missing optional font metrics fall back to width-table placement"
    );
}

#[test]
fn one_drawn_stacked_pin_keeps_both_compiler_contact_sources() {
    let source = FLAT.replace("(number \"1\")", "(number \"[1-2]\")");
    let owner = compile(&source, None);
    let fonts = page_fonts();
    let resources = PlotterTextCacheResources {
        fonts: &fonts,
        max_error: PLOTTER_TEXT_MAX_ERROR,
    };
    let page = owner
        .page_plot(
            1,
            KiCadPagePlotOptions {
                text_resources: Some(&resources),
                ..Default::default()
            },
        )
        .unwrap();
    let mut contacts = std::collections::BTreeMap::new();
    for binding in page.source_bindings() {
        if let KiCadPageSource::Contact(KiCadContactSource::Pin { pin_number, .. }) =
            &binding.source
        {
            let block = binding.block.as_ref().unwrap();
            contacts
                .entry((
                    binding.record_index,
                    block.start_operation_index,
                    block.end_operation_index,
                ))
                .or_insert_with(std::collections::BTreeSet::new)
                .insert(pin_number.as_str());
        }
    }
    assert_eq!(contacts.len(), 6);
    assert_eq!(
        contacts
            .keys()
            .filter(|(record, _, _)| matches!(
                page.document().records[*record],
                SchematicPlotRecord::SymbolInstance(_)
            ))
            .count(),
        3
    );
    assert_eq!(
        contacts
            .keys()
            .filter(|(record, _, _)| matches!(
                page.document().records[*record],
                SchematicPlotRecord::SymbolOverplot(_)
            ))
            .count(),
        3
    );
    for pins in contacts.values() {
        assert_eq!(*pins, ["1", "2"].into_iter().collect());
    }
}

#[test]
fn reused_document_page_plot_uses_exact_effective_unit_reference_and_ancestor_dnp() {
    let root = r#"(kicad_sch (uuid root)
      (sheet (uuid sheet-a) (dnp yes) (property "Sheetname" "A") (property "Sheetfile" "child.kicad_sch")
        (pin "SIG" input (at 20 0 0) (uuid entry-a)))
      (sheet (uuid sheet-b) (property "Sheetname" "B") (property "Sheetfile" "child.kicad_sch")
        (pin "SIG" input (at 40 0 0) (uuid entry-b))))"#;
    let child = r#"(kicad_sch (uuid child)
      (lib_symbols (symbol "Demo:Pair"
        (symbol "Demo:Pair_1_1" (pin passive line (at 0 0 0) (name "A") (number "1")))
        (symbol "Demo:Pair_2_1" (pin passive line (at 0 0 0) (name "B") (number "2")))))
      (hierarchical_label "SIG" (at 0 0 0) (shape input) (uuid child-port))
      (symbol (lib_id "Demo:Pair") (lib_name "Demo:Pair") (at 0 0 0) (unit 1) (uuid reused-body)
        (property "Reference" "AUTHORED") (property "Value" "Pair")
        (instances (project "demo"
          (path "/root/sheet-a" (reference "UA") (unit 1))
          (path "/root/sheet-b" (reference "UB") (unit 2))))))"#;
    let owner = compile(root, Some(child));
    let fonts = page_fonts();
    let resources = PlotterTextCacheResources {
        fonts: &fonts,
        max_error: PLOTTER_TEXT_MAX_ERROR,
    };
    let parent = owner
        .page_plot(
            1,
            KiCadPagePlotOptions {
                text_resources: Some(&resources),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        parent
            .source_bindings()
            .iter()
            .filter(|row| matches!(
                row.source,
                KiCadPageSource::Contact(KiCadContactSource::NamingField {
                    field: KiCadNamingField::SheetPinName { .. },
                    ..
                })
            ))
            .count(),
        2
    );
    for (sheet, expected_reference, expected_unit, expected_dnp) in
        [("A", "UA", 1, true), ("B", "UB", 2, false)]
    {
        let occurrence = owner
            .index()
            .occurrences()
            .find(|row| row.sheet_name == sheet)
            .unwrap();
        let page = owner
            .page_plot(
                occurrence.index,
                KiCadPagePlotOptions {
                    text_resources: Some(&resources),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(page.source_path(), "child.kicad_sch");
        let symbol = page
            .document()
            .records
            .iter()
            .find_map(|row| match row {
                SchematicPlotRecord::SymbolInstance(symbol) => Some(symbol),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            (symbol.reference.as_str(), symbol.unit, symbol.dnp),
            (expected_reference, expected_unit, expected_dnp)
        );
        assert!(page.source_bindings().iter().any(|row| matches!(&row.source, KiCadPageSource::Contact(KiCadContactSource::Pin {symbol,pin_number,..}) if symbol.occurrence_index == occurrence.index && pin_number == &expected_unit.to_string())));
        assert!(page.source_bindings().iter().all(|row| match &row.source {
            KiCadPageSource::Symbol(symbol)
            | KiCadPageSource::Contact(KiCadContactSource::Pin { symbol, .. }) =>
                symbol.occurrence_index == occurrence.index,
            KiCadPageSource::Contact(KiCadContactSource::NamingField {
                occurrence_index, ..
            }) => *occurrence_index == occurrence.index,
            KiCadPageSource::Wire { .. } => true,
        }));
    }
}

#[test]
fn page_plot_can_leave_symbol_dnp_presentation_to_the_viewer() {
    let root = r#"(kicad_sch (uuid root)
      (lib_symbols (symbol "Demo:One" (symbol "Demo:One_1_1"
        (rectangle (start -5 -5) (end 5 5) (stroke (width 0)) (fill (type none)))
        (pin passive line (at 0 0 0) (name "P") (number "1")))))
      (symbol (lib_id "Demo:One") (lib_name "Demo:One") (at 0 0 0) (uuid r1) (dnp yes)
        (unit 1) (property "Reference" "R1") (property "Value" "One")
        (pin "1" (uuid r1-pin))))"#;
    let owner = compile(root, None);
    assert!(owner.components()[0].facts.dnp);
    let fonts = page_fonts();
    let resources = PlotterTextCacheResources {
        fonts: &fonts,
        max_error: PLOTTER_TEXT_MAX_ERROR,
    };
    let occurrence = owner.index().occurrences().next().unwrap().index;
    let symbol_plot = |dnp_presentation| {
        let page = owner
            .page_plot(
                occurrence,
                KiCadPagePlotOptions {
                    text_resources: Some(&resources),
                    dnp_presentation,
                    ..Default::default()
                },
            )
            .unwrap();
        page.document()
            .records
            .iter()
            .find_map(|row| match row {
                SchematicPlotRecord::SymbolInstance(symbol) => {
                    Some((symbol.dnp, symbol.operations.len()))
                }
                _ => None,
            })
            .unwrap()
    };
    let (drawn_dnp, drawn_operations) = symbol_plot(KiCadDnpPresentation::Drawn);
    let (omitted_dnp, omitted_operations) = symbol_plot(KiCadDnpPresentation::Omitted);
    assert!(
        drawn_dnp,
        "KiCad's own plot dims and crosses the unfitted symbol"
    );
    assert!(!omitted_dnp, "the viewer presents fitting itself");
    assert!(
        omitted_operations < drawn_operations,
        "the omitted plot has no DNP cross: {omitted_operations} of {drawn_operations} operations"
    );
    assert!(
        owner.components()[0].facts.dnp,
        "the component fact stays unfitted"
    );
}

#[test]
fn page_plot_replaces_the_plotted_colors_its_overrides_name() {
    let owner = compile(FLAT, None);
    let fonts = page_fonts();
    let resources = PlotterTextCacheResources {
        fonts: &fonts,
        max_error: PLOTTER_TEXT_MAX_ERROR,
    };
    let occurrence = owner.index().occurrences().next().unwrap().index;
    let plot = |color_overrides| {
        owner
            .page_plot(
                occurrence,
                KiCadPagePlotOptions {
                    text_resources: Some(&resources),
                    color_overrides,
                    ..Default::default()
                },
            )
            .unwrap()
    };
    let plain = plot(BTreeMap::new());
    // Wire green, pin/worksheet dark red and the page background, spelled as a
    // caller may send them; replacements keep the Plotter IR's #RRGGBBAA form.
    let styled = plot(BTreeMap::from([
        ("#009600ff".to_owned(), "#000000".to_owned()),
        (" #840000FF ".to_owned(), "#abcdef".to_owned()),
        ("#F5F4EFFF".to_owned(), "#ffffff00".to_owned()),
    ]));
    let before = plotted_colors(plain.document());
    let after = plotted_colors(styled.document());
    for color in ["#009600FF", "#840000FF", "#F5F4EFFF"] {
        assert!(before.iter().any(|row| row == color), "{color}: {before:?}");
    }
    assert_eq!(before.len(), after.len());
    for (plotted, styled) in before.iter().zip(&after) {
        let expected = match plotted.as_str() {
            "#009600FF" => "#000000FF",
            "#840000FF" => "#ABCDEFFF",
            "#F5F4EFFF" => "#FFFFFF00",
            other => other,
        };
        assert_eq!(styled, expected, "{plotted}");
    }
    // Only colours change: every record keeps its operations and bindings.
    let shape = |document: &SchematicPlotDocument| {
        document
            .records
            .iter()
            .map(SchematicPlotRecord::operation_count)
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(plain.document()), shape(styled.document()));
    assert_eq!(plain.source_bindings(), styled.source_bindings());
}

#[test]
fn page_plot_replaces_every_text_face_with_the_style_font() {
    let owner = compile(FLAT, None);
    let fonts = page_fonts();
    let resources = PlotterTextCacheResources {
        fonts: &fonts,
        max_error: PLOTTER_TEXT_MAX_ERROR,
    };
    let occurrence = owner.index().occurrences().next().unwrap().index;
    let plot = |font_face: Option<&str>| {
        owner
            .page_plot(
                occurrence,
                KiCadPagePlotOptions {
                    text_resources: Some(&resources),
                    font_face: font_face.map(str::to_owned),
                    ..Default::default()
                },
            )
            .unwrap()
    };
    // Each Text operation's face and placement, in order.
    let texts = |document: &SchematicPlotDocument| {
        let mut rows = Vec::new();
        for record in &document.records {
            for operation in record_operations(record) {
                let text = match operation {
                    SchematicPlotOperation::Plotter(PlotterOperation::Text(text)) => text,
                    SchematicPlotOperation::Text(row) => &row.text,
                    _ => continue,
                };
                rows.push((text.font_face.clone(), text.x, text.y, text.text.clone()));
            }
        }
        rows
    };
    let plain = plot(None);
    let styled = plot(Some("Fragment Mono"));
    let before = texts(plain.document());
    let after = texts(styled.document());
    assert!(!before.is_empty());
    assert!(
        before.iter().all(|row| row.0 != "Fragment Mono"),
        "{before:?}"
    );
    assert_eq!(before.len(), after.len());
    for (plotted, styled) in before.iter().zip(&after) {
        assert_eq!(styled.0, "Fragment Mono");
        assert_eq!(
            (&styled.1, &styled.2, &styled.3),
            (&plotted.1, &plotted.2, &plotted.3)
        );
    }
    assert_eq!(
        plotted_colors(plain.document()),
        plotted_colors(styled.document())
    );
}

fn record_operations(record: &SchematicPlotRecord) -> &[SchematicPlotOperation] {
    match record {
        SchematicPlotRecord::SheetHeader(row) => &row.operations,
        SchematicPlotRecord::Connectivity(row) => &row.operations,
        SchematicPlotRecord::Annotation(row) => &row.operations,
        SchematicPlotRecord::Graphic(row) => &row.operations,
        SchematicPlotRecord::RuleArea(row) => &row.operations,
        SchematicPlotRecord::Image(row) => &row.operations,
        SchematicPlotRecord::Table(row) => &row.operations,
        SchematicPlotRecord::SymbolInstance(row) => &row.operations,
        SchematicPlotRecord::SymbolOverplot(row) => &row.operations,
        SchematicPlotRecord::Sheet(row) => &row.operations,
    }
}

/// Every operation colour of a plotted page, in record and operation order.
fn plotted_colors(document: &SchematicPlotDocument) -> Vec<String> {
    let mut colors = Vec::new();
    let mut push = |color: Option<&String>| colors.extend(color.cloned());
    for record in &document.records {
        for operation in record_operations(record) {
            match operation {
                SchematicPlotOperation::Plotter(row) => match row {
                    PlotterOperation::ArcThreePoint(row) => {
                        push(row.stroke_color.as_ref());
                        push(row.fill_color.as_ref());
                    }
                    PlotterOperation::Circle(row) => {
                        push(row.stroke_color.as_ref());
                        push(row.fill_color.as_ref());
                    }
                    PlotterOperation::Rect(row) => {
                        push(row.stroke_color.as_ref());
                        push(row.fill_color.as_ref());
                    }
                    PlotterOperation::PlotPoly(row) => {
                        push(row.stroke_color.as_ref());
                        push(row.fill_color.as_ref());
                    }
                    PlotterOperation::BezierCurve(row) => push(row.stroke_color.as_ref()),
                    PlotterOperation::Text(row) => push(Some(&row.color)),
                    _ => {}
                },
                SchematicPlotOperation::PlotImage(row) => push(row.stroke_color.as_ref()),
                SchematicPlotOperation::Text(row) => push(Some(&row.text.color)),
                SchematicPlotOperation::StyledThickSegment(row) => push(Some(&row.stroke_color)),
                _ => {}
            }
        }
    }
    colors
}

#[test]
fn owned_multipart_display_reuses_numeric_and_already_suffix_like_base_policy() {
    let fonts = page_fonts();
    let resources = PlotterTextCacheResources {
        fonts: &fonts,
        max_error: PLOTTER_TEXT_MAX_ERROR,
    };
    let numeric = KiCadSchematicCompilation::build(bundle_with_project(
        PAIR_ROOT,
        Some(PAIR_CHILD),
        br#"{"schematic":{"subpart_first_id":49,"subpart_id_separator":46}}"#,
    ))
    .unwrap();
    for (occurrence, expected) in [(1, "U1.1"), (2, "U1.2")] {
        let page = numeric
            .page_plot(
                occurrence,
                KiCadPagePlotOptions {
                    text_resources: Some(&resources),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(page.document().records.iter().any(|record| match record {
            SchematicPlotRecord::SymbolInstance(symbol) => symbol.operations.iter().any(
                |op| matches!(op, SchematicPlotOperation::Text(text) if text.text.text == expected)
            ),
            _ => false,
        }));
    }
    let root = PAIR_ROOT.replace("\"U1\"", "\"U1A\"");
    let child = PAIR_CHILD.replace("\"U1\"", "\"U1A\"");
    let owner = compile(&root, Some(&child));
    let page = owner
        .page_plot(
            1,
            KiCadPagePlotOptions {
                text_resources: Some(&resources),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        page.document().records.iter().any(|record| match record {
            SchematicPlotRecord::SymbolInstance(symbol) => symbol.operations.iter().any(
                |op| matches!(op, SchematicPlotOperation::Text(text) if text.text.text == "U1AA")
            ),
            _ => false,
        }),
        "base ending in A still requires the provider's unit A suffix"
    );
}

fn page_fonts() -> Vec<PlotterTextFont<'static>> {
    // Source-association properties bind the committed metric fixture explicitly
    // to the default Arial selector. They make no font-fidelity claim.
    let vectors: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fonts/font_shaping_a0_vectors.json"
    )))
    .unwrap();
    let record: kicad_monkey_contracts::generated::shaping_record::ShapingRecordA0 =
        serde_json::from_value(
            vectors["records"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["case_id"] == "fixture_default_variation_axis")
                .unwrap()
                .clone(),
        )
        .unwrap();
    [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .map(|(bold, italic)| PlotterTextFont {
            face: "Arial",
            bold,
            italic,
            font_bytes: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fonts/shaping-variable-fixture.ttf"
            )),
            shaping: record.input.clone(),
            fake_bold: bold,
            fake_italic: italic,
        })
        .collect()
}

fn compile(root: &str, child: Option<&str>) -> KiCadSchematicCompilation {
    KiCadSchematicCompilation::build(bundle(root, child)).expect("retained source compile")
}

fn bundle(root: &str, child: Option<&str>) -> SourceBundle {
    bundle_with_project(root, child, b"{}")
}

fn bundle_with_project(root: &str, child: Option<&str>, project: &[u8]) -> SourceBundle {
    let mut buffers = vec![project.to_vec(), root.as_bytes().to_vec()];
    let mut sources = vec![
        descriptor("demo.kicad_pro", SourceKind::Project, 0, &buffers[0]),
        descriptor("root.kicad_sch", SourceKind::Schematic, 1, &buffers[1]),
    ];
    if let Some(child) = child {
        buffers.push(child.as_bytes().to_vec());
        sources.push(descriptor(
            "child.kicad_sch",
            SourceKind::Schematic,
            2,
            &buffers[2],
        ));
    }
    SourceBundle::from_manifest(
        SourceBundleManifestA0 {
            project_path: Some("demo.kicad_pro".to_owned()),
            root_schematic_path: "root.kicad_sch".to_owned(),
            schema: "kicad_monkey.source_bundle_manifest.a0".to_owned(),
            sources,
            type_: "kicad_monkey.source_bundle_manifest".to_owned(),
            version: "a0".to_owned(),
        },
        buffers,
    )
    .expect("authored source bundle")
}

fn descriptor(path: &str, kind: SourceKind, slot: u32, bytes: &[u8]) -> SourceBundleSource {
    SourceBundleSource {
        kind,
        path: path.to_owned(),
        slot: slot.into(),
        source_bytes: bytes.len().to_string().into(),
    }
}
