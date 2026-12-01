use kicad_monkey_core::{
    SchematicAnnotationSelector as Selector, SchematicAnnotationShape as Shape,
    SchematicAnnotationSourceLimits as Limits, SchematicAuthoredAnnotationKind as Kind,
    SchematicDocument, SourceBundleErrorKind as Error,
};

fn document(rows: &str) -> SchematicDocument {
    SchematicDocument::parse_named_for_import_read_only(
        "annotations.kicad_sch",
        format!("(kicad_sch(version 20250114)(generator eeschema)(uuid Root){rows})"),
    )
    .unwrap()
    .document
}
fn selector(kind: Kind, ordinal: usize) -> Selector {
    Selector { kind, ordinal }
}

#[test]
fn native_a2_name_paint_matches_plot_positions_colors_and_open_diamonds() {
    let source = document(
        r#"(hierarchical_label "test{a_xyz}"(at 58.42 55.88 180)(shape bidirectional)(effects(font(size 1.27 1.27))(justify right)))
      (label "test{b_x}"(at 117.475 54.61 0)(effects(font(size 1.27 1.27))(justify left bottom)))
      (sheet(at 139.7 50.165)(size 26.035 14.605)(property "Sheetfile" "child.kicad_sch")(pin "{b_yz}" bidirectional(at 139.7 60.325 180)(effects(font(size 1.27 1.27))(justify left))))"#,
    );
    let view = source.annotation_sources(Limits::default()).unwrap();
    let hier = view
        .named_presentation(selector(Kind::HierarchicalLabel, 0))
        .unwrap()
        .unwrap();
    assert_eq!((hier.offset_iu().x_iu, hier.offset_iu().y_iu), (-14605, 0));
    assert_eq!(hier.rotation_degrees(), 0);
    assert_eq!((hier.horizontal(), hier.vertical()), ("right", "middle"));
    assert_eq!(hier.text_argb(), "#FF000084");
    assert_eq!(hier.contour_argb(), "#FF725600");
    assert_eq!(hier.pen_iu(), 1524);
    assert_eq!(
        hier.contour_iu()
            .iter()
            .map(|p| (p.x_iu, p.y_iu))
            .collect::<Vec<_>>(),
        vec![(0, 0), (-6350, -6350), (-12700, 0), (-6350, 6350), (0, 0)]
    );
    let local = view
        .named_presentation(selector(Kind::LocalLabel, 0))
        .unwrap()
        .unwrap();
    assert_eq!((local.offset_iu().x_iu, local.offset_iu().y_iu), (0, -3493));
    assert!(local.contour_iu().is_empty());
    let sheets = source.authored_sheet_sources(Limits::default()).unwrap();
    let entry = sheets
        .entry_presentation(
            kicad_monkey_core::SchematicSheetEntrySelector {
                sheet_ordinal: 0,
                entry_ordinal: 0,
            },
            Limits::default(),
        )
        .unwrap()
        .unwrap();
    assert_eq!((entry.offset_iu().x_iu, entry.offset_iu().y_iu), (14605, 0));
    assert_eq!(entry.contour_argb(), "#FF006464");
    assert_eq!(entry.text_argb(), "#FF000084");
    assert_eq!(
        entry
            .contour_iu()
            .iter()
            .map(|p| (p.x_iu, p.y_iu))
            .collect::<Vec<_>>(),
        vec![(0, 0), (6350, -6350), (12700, 0), (6350, 6350), (0, 0)]
    );
}

#[test]
fn native_name_paint_uses_nominal_xy_sizes_explicit_ink_pen_and_all_loaded_sides() {
    for (angle, justify, offset, rotation) in [
        (0, "right", (-20000, 0), 0),
        (90, "left", (0, -20000), 90),
        (180, "left", (20000, 0), 0),
        (270, "right", (0, 20000), 90),
    ] {
        let source = document(&format!(
            r#"(sheet(at 10 20)(size 30 40)(property "Sheetfile" "child.kicad_sch")(pin "N" input(at 10 25 {angle})(effects(font(size 2 1.7)(thickness 0.2)(color 1 2 3 1))(justify {justify}))))"#
        ));
        let view = source.authored_sheet_sources(Limits::default()).unwrap();
        let p = view
            .entry_presentation(
                kicad_monkey_core::SchematicSheetEntrySelector {
                    sheet_ordinal: 0,
                    entry_ordinal: 0,
                },
                Limits::default(),
            )
            .unwrap()
            .unwrap();
        // width1.7mm +0.15*height2mm; input entry intentionally uses output contour.
        assert_eq!((p.offset_iu().x_iu, p.offset_iu().y_iu), offset);
        assert_eq!(p.rotation_degrees(), rotation);
        assert_eq!(p.pen_iu(), 2000);
        assert_eq!(p.text_argb(), "#FF010203");
        assert_eq!(p.contour_argb(), "#FF010203");
        assert_eq!(p.contour_iu().len(), 6);
        assert!(
            p.contour_iu()
                .iter()
                .any(|p| p.x_iu.abs() == 10000 || p.y_iu.abs() == 10000),
            "native half-height is10000IU for2mm nominal height"
        );
        assert_eq!(
            *p.contour_iu().first().unwrap(),
            *p.contour_iu().last().unwrap()
        );
    }
}

#[test]
fn native_name_paint_never_expands_huge_ranges_and_refuses_only_its_unknown_facets() {
    let ordered = document(
        r#"(hierarchical_label "Ordered"(at 1 2 0)(shape bidirectional)(effects(font(size 1.27 1.27))(justify left right top bottom)))"#,
    );
    let ordered = ordered
        .annotation_sources(Limits::default())
        .unwrap()
        .named_presentation(selector(Kind::HierarchicalLabel, 0))
        .unwrap()
        .unwrap();
    assert_eq!(
        (ordered.horizontal(), ordered.vertical()),
        ("right", "bottom"),
        "native axis tokens apply sequentially; last token wins"
    );
    assert_eq!(
        (ordered.offset_iu().x_iu, ordered.offset_iu().y_iu),
        (-14605, 0)
    );
    for effects in [
        r#"(effects(font(size 1 1))(font(size 2 2)))"#,
        r#"(effects(font(size 1 1)(size 2 2)))"#,
        r#"(effects(font(size 1 1)(future 2)))"#,
        r#"(effects(font(size 1 1))(future 2))"#,
        r#"(effects(font(size 1 1))(justify left)(justify right))"#,
        r#"(effects(font(size 1 1))(justify center))"#,
        r#"(effects("font"("size" 1 1)))"#,
        r#"(effects(font(size 1 1)"bold"))"#,
        r#"(effects(font(size 1 1))(justify "left"))"#,
    ] {
        let source = document(&format!(r#"(label "Keep"(at 1 2 0){effects})"#));
        let view = source.annotation_sources(Limits::default()).unwrap();
        assert_eq!(
            view.named_presentation(selector(Kind::LocalLabel, 0))
                .unwrap_err()
                .kind,
            Error::Schematic
        );
        let row = view.record(selector(Kind::LocalLabel, 0)).unwrap().unwrap();
        assert_eq!(row.authored_name.unwrap().as_deref(), Some("Keep"));
        assert_eq!(row.site_position.unwrap().at.x_iu, 10000);
    }
    let source = document(
        r#"(label "D[0..2147483647]"(at 1 2 0)(effects(font(size 1.27 1.27))(justify left bottom)))
       (hierarchical_label "Keep"(at 1 2 45)(shape bidirectional)(effects(font(size 1.27 1.27))))
       (label "Ordered"(effects(font(size 1.27 1.27)))(at 1 2 0))"#,
    );
    let view = source.annotation_sources(Limits::default()).unwrap();
    assert_eq!(
        view.named_presentation(selector(Kind::LocalLabel, 0))
            .unwrap()
            .unwrap()
            .text_argb(),
        "#FF000084"
    );
    assert_eq!(
        view.named_presentation(selector(Kind::HierarchicalLabel, 0))
            .unwrap_err()
            .kind,
        Error::Schematic
    );
    let row = view
        .record(selector(Kind::HierarchicalLabel, 0))
        .unwrap()
        .unwrap();
    assert_eq!(row.authored_name.unwrap().as_deref(), Some("Keep"));
    assert_eq!(row.site_position.unwrap().at.x_iu, 10000);
    assert_eq!(
        view.named_presentation(selector(Kind::LocalLabel, 1))
            .unwrap_err()
            .kind,
        Error::Schematic
    );
    let low = source
        .annotation_sources(Limits {
            max_scan_bytes: source.source().len() * 2,
            ..Limits::default()
        })
        .unwrap();
    // Per-form presentation work is precharged before its additional AST/probe.
    assert_eq!(
        low.named_presentation(selector(Kind::LocalLabel, 0))
            .unwrap_err()
            .kind,
        Error::ResourceLimit
    );
}

#[test]
fn raw_names_and_sites_survive_independently_of_optional_display_failures() {
    let source = document(
        r#"(hierarchical_label "  G{A[7..0] ~{OE}}  "(at 1 2 bad)(shape future)(effects(font(size bad 1))))"#,
    );
    let view = source.annotation_sources(Limits::default()).unwrap();
    let row = view
        .record(selector(Kind::HierarchicalLabel, 0))
        .unwrap()
        .unwrap();
    assert_eq!(
        row.authored_name.unwrap().as_deref(),
        Some("  G{A[7..0] ~{OE}}  ")
    );
    assert_eq!(row.site_position.unwrap().at.x_iu, 10_000);
    assert_eq!(row.angle_degrees.unwrap_err().kind, Error::Schematic);
    assert_eq!(row.shape.unwrap_err().kind, Error::Schematic);
    assert_eq!(row.effects.unwrap_err().kind, Error::Schematic);
}

#[test]
fn parent_sheet_entries_are_read_without_child_definitions_and_keep_native_side_sites() {
    use kicad_monkey_core::{
        SchematicSheetContactTarget as Target, SchematicSheetEntrySelector as Entry,
    };
    let source = document(
        r#"(sheet(uuid Parent)(at 10 20)(size 30 40)
       (property "Sheetname" "  Block  "(at 10 19 0)(effects(font(size 1 1))))
       (property "Sheetfile" "missing/child.kicad_sch"(at 10 61 0)(effects(font(size 1 1))))
       (pin "DATA[7..0]" input(at 99 25 180)(uuid Left)(effects(font(size 1 1))))
       (pin "DATA[7..0]" output(at 99 30 0)(uuid Right)(effects(font(size 1 1)))))
       (wire(pts(xy 0 25)(xy 10 25)))
       (bus(pts(xy 40 30)(xy 50 30)))"#,
    );
    let view = source.authored_sheet_sources(Limits::default()).unwrap();
    assert!(view.belongs_to(&source));
    let row = &view.records()[0];
    assert_eq!(row.name.as_ref().unwrap().as_deref(), Some("  Block  "));
    assert_eq!(
        row.document_name.as_ref().unwrap().as_deref(),
        Some("missing/child.kicad_sch")
    );
    assert_eq!(row.entries.len(), 2);
    assert_eq!(row.entries[0].direction.as_ref().unwrap(), &Shape::Input);
    assert_eq!(row.entries[1].direction.as_ref().unwrap(), &Shape::Output);
    assert_eq!(
        row.entries[0].site_position.as_ref().unwrap().at.x_iu,
        100_000
    );
    assert_eq!(
        row.entries[1].site_position.as_ref().unwrap().at.x_iu,
        400_000
    );
    assert_eq!(
        row.entries[0].file_position.as_ref().unwrap().at.x_iu,
        990_000
    );
    let contacts = view
        .endpoint_contacts(&source, Limits::default(), None)
        .unwrap();
    assert!(contacts.iter().any(|contact| contact.entry
        == Entry {
            sheet_ordinal: 0,
            entry_ordinal: 0
        }
        && contact.target
            == Target::WireEndpoint {
                ordinal: 0,
                vertex: 1
            }));
    assert!(contacts.iter().any(|contact| contact.entry
        == Entry {
            sheet_ordinal: 0,
            entry_ordinal: 1
        }
        && contact.target
            == Target::BusEndpoint {
                ordinal: 0,
                vertex: 0
            }));
    assert!(
        !contacts
            .iter()
            .any(|contact| matches!(contact.target, Target::Entry(_))),
        "same names do not create contact"
    );
}

#[test]
fn unqualified_sheet_pin_order_keeps_authored_name_and_file_point_without_fake_site() {
    let source = document(
        r#"(sheet(uuid Parent)(pin "G{A B}" input(at 4 5 180)(uuid P))
       (at 10 20)(size 30 40)(property "Sheetname" "X")(property "Sheetfile" "absent.kicad_sch"))"#,
    );
    let view = source.authored_sheet_sources(Limits::default()).unwrap();
    let entry = &view.records()[0].entries[0];
    assert_eq!(entry.name.as_ref().unwrap(), "G{A B}");
    assert_eq!(entry.file_position.as_ref().unwrap().at.x_iu, 40_000);
    assert_eq!(
        entry.site_position.as_ref().unwrap_err().kind,
        Error::Schematic
    );
    assert!(
        view.endpoint_contacts(&source, Limits::default(), None)
            .unwrap()
            .is_empty()
    );
    let other = document(
        r#"(sheet(at 10 20)(size 30 40)(property "Sheetname" "Other")(property "Sheetfile" "different.kicad_sch"))"#,
    );
    assert_eq!(
        view.endpoint_contacts(&other, Limits::default(), None)
            .unwrap_err()
            .kind,
        Error::Contract
    );
}

#[test]
fn sheet_entry_contact_source_workspace_and_work_caps_are_precharged() {
    let source = document(
        r#"(sheet(at 10 20)(size 30 40)(property "Sheetfile" "absent.kicad_sch")
      (pin "N" input(at 10 25 180)(uuid P)))(wire(pts(xy 0 25)(xy 10 25)))"#,
    );
    let view = source.authored_sheet_sources(Limits::default()).unwrap();
    for limits in [
        Limits {
            max_source_bytes: 1,
            ..Limits::default()
        },
        Limits {
            max_contacts: 0,
            ..Limits::default()
        },
        Limits {
            max_contact_checks: 0,
            ..Limits::default()
        },
    ] {
        assert_eq!(
            view.endpoint_contacts(&source, limits, None)
                .unwrap_err()
                .kind,
            Error::ResourceLimit
        );
    }
    assert_eq!(
        view.endpoint_contacts(&source, Limits::default(), None)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn original_kind_ordinals_and_exact_duplicate_id_spelling_do_not_merge_rows() {
    let doc = document(
        r#"
        (label " local "(at 1 2 0)(uuid Exact/ID))
        (global_label "GLOBAL"(shape input)(at 3 4 90)(uuid Exact/ID))
        (label "~{RESET}"(at 5 6 180)(uuid Exact/ID))
        (no_connect(at 7 8)(uuid NC))
        (hierarchical_label "HIER"(shape output)(at 9 10 270)(uuid H))
        (directive_label ""(shape diamond)(at 11 12 0)(uuid D))
        (netclass_flag ""(shape round)(at 13 14 0)(uuid Old))
    "#,
    );
    let view = doc.annotation_sources(Limits::default()).unwrap();
    assert_eq!(
        view.selectors().collect::<Vec<_>>(),
        [
            selector(Kind::LocalLabel, 0),
            selector(Kind::GlobalLabel, 0),
            selector(Kind::LocalLabel, 1),
            selector(Kind::NoConnect, 0),
            selector(Kind::HierarchicalLabel, 0),
            selector(Kind::DirectiveLabel, 0),
            selector(Kind::LegacyNetclassFlag, 0),
        ]
    );
    let first = view.record(selector(Kind::LocalLabel, 0)).unwrap().unwrap();
    assert_eq!(first.uuid.unwrap().as_deref(), Some("Exact/ID"));
    assert_eq!(
        first.annotation.unwrap().facts().text.as_deref(),
        Some(" local ")
    );
    let nc = view.record(selector(Kind::NoConnect, 0)).unwrap().unwrap();
    assert!(nc.annotation.unwrap().facts().text.is_none());
    assert!(
        view.record(selector(Kind::LocalLabel, 99))
            .unwrap()
            .is_none()
    );
}

#[test]
fn uuid_paint_and_properties_are_independent_of_checked_name_and_anchor() {
    // The existing read-only opener admits these compact scalar facts. The
    // additive checked read reports ambiguity/paint failures independently.
    let doc = document(
        r#"
        (global_label "N"(at 1 2 bad)(uuid A)(uuid B)(shape future)
          (effects(font(size bad 1)))
          (property "Netclass" "Fast"(at 1 2 0))
          (property "Broken"))
    "#,
    );
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let row = view
        .record(selector(Kind::GlobalLabel, 0))
        .unwrap()
        .unwrap();
    assert_eq!(row.uuid.unwrap_err().kind, Error::Schematic);
    assert_eq!(row.angle_degrees.unwrap_err().kind, Error::Schematic);
    assert_eq!(row.shape.unwrap_err().kind, Error::Schematic);
    assert_eq!(row.effects.unwrap_err().kind, Error::Schematic);
    assert_eq!(row.properties[0].as_ref().unwrap().name, "Netclass");
    assert_eq!(row.properties[0].as_ref().unwrap().value, "Fast");
    assert_eq!(
        row.properties[1].as_ref().unwrap_err().kind,
        Error::Schematic
    );
    let native = row.annotation.unwrap();
    assert_eq!(native.facts().text.as_deref(), Some("N"));
    assert_eq!(native.facts().position.at.x_iu, 10_000);
    assert_eq!(native.facts().position.at.y_iu, 20_000);
}

#[test]
fn authored_shape_is_a_paint_token_without_port_role_inference() {
    for (token, shape) in [
        ("input", Shape::Input),
        ("output", Shape::Output),
        ("bidirectional", Shape::Bidirectional),
        ("tri_state", Shape::TriState),
        ("passive", Shape::Passive),
        ("dot", Shape::Dot),
        ("round", Shape::Round),
        ("diamond", Shape::Diamond),
        ("rectangle", Shape::Rectangle),
    ] {
        let doc = document(&format!(
            "(hierarchical_label \"N\"(at 1 2 0)(shape {token}))"
        ));
        let view = doc.annotation_sources(Limits::default()).unwrap();
        let row = view
            .record(selector(Kind::HierarchicalLabel, 0))
            .unwrap()
            .unwrap();
        assert_eq!(row.shape.unwrap(), Some(shape));
        assert_eq!(row.annotation.unwrap().facts().text.as_deref(), Some("N"));
    }
}

#[test]
fn native_loading_rounding_clamping_and_absent_position_defaults_are_explicit() {
    let doc = document(
        r#"
        (label "rounded"(at 0.00006 2000000000 0))
        (label "default")
    "#,
    );
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let row = view.record(selector(Kind::LocalLabel, 0)).unwrap().unwrap();
    let native = row.annotation.unwrap();
    assert_eq!(native.facts().position.at.x_iu, 1);
    assert!(native.facts().position.normalized);
    assert!(native.facts().position.clamped);
    let default = view
        .record(selector(Kind::LocalLabel, 1))
        .unwrap()
        .unwrap()
        .annotation
        .unwrap();
    assert_eq!(default.facts().position.at.x_iu, 0);
    assert_eq!(default.facts().position.at.y_iu, 0);
    assert_eq!(default.selector(), selector(Kind::LocalLabel, 1));
}

#[test]
fn text_effects_and_property_spelling_remain_authored_facts() {
    let doc = document(
        r#"(directive_label ""(at 1 2 90)(shape diamond)
        (effects(font(face "KiCad Font")(size 2 3)(thickness 0.2) bold)(justify left) hide)
        (property "Netclass" " Fast ")
        (property "Netclass" "Slow"))"#,
    );
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let row = view
        .record(selector(Kind::DirectiveLabel, 0))
        .unwrap()
        .unwrap();
    let effects = row.effects.unwrap().unwrap();
    assert_eq!(effects.font.face.as_deref(), Some("KiCad Font"));
    assert_eq!((effects.font.size_x, effects.font.size_y), (3., 2.));
    assert!(effects.font.bold && effects.hidden);
    assert_eq!(row.properties[0].as_ref().unwrap().value, " Fast ");
    assert_eq!(row.properties[1].as_ref().unwrap().value, "Slow");
}

#[test]
fn source_and_scan_ceilings_are_resource_failures() {
    let doc = document("(label \"N\"(at 1 2 0))");
    assert_eq!(
        doc.annotation_sources(Limits {
            max_source_bytes: 1,
            ..Limits::default()
        })
        .unwrap_err()
        .kind,
        Error::ResourceLimit
    );
    assert_eq!(
        doc.annotation_sources(Limits {
            max_scan_bytes: doc.source().len(),
            ..Limits::default()
        })
        .unwrap_err()
        .kind,
        Error::ResourceLimit
    );
}

#[test]
fn list_preflight_counts_quoted_heads_and_unknown_wrappers_before_span_allocation() {
    let doc = document(
        r#"(wrapper ("label" "A") ("label" "B") (nested(one)(two)))
        (label "N"(at 1 2 0))"#,
    );
    assert_eq!(
        doc.annotation_sources(Limits {
            max_list_forms: 6,
            ..Limits::default()
        })
        .unwrap_err()
        .kind,
        Error::ResourceLimit
    );
    let view = doc.annotation_sources(Limits::default()).unwrap();
    assert_eq!(
        view.selectors().collect::<Vec<_>>(),
        [selector(Kind::LocalLabel, 0)]
    );
}

#[test]
fn malformed_directive_anchor_does_not_erase_independent_uuid_and_paint() {
    // Directive forms do not participate in the old compact scalar parser.
    let doc = document(r#"(directive_label ""(at bad 2 0)(uuid Raw-ID)(shape dot))"#);
    let view = doc.annotation_sources(Limits::default()).unwrap();
    let row = view
        .record(selector(Kind::DirectiveLabel, 0))
        .unwrap()
        .unwrap();
    assert_eq!(row.annotation.unwrap_err().kind, Error::Schematic);
    assert_eq!(row.uuid.unwrap().as_deref(), Some("Raw-ID"));
    assert_eq!(row.shape.unwrap(), Some(Shape::Dot));
}

#[test]
fn no_connect_constructor_size_is_a_drawing_fact_without_theme_pen_authority() {
    let source = document("(no_connect(uuid NC)(at 1 2))");
    let view = source.annotation_sources(Limits::default()).unwrap();
    let row = view.record(selector(Kind::NoConnect, 0)).unwrap().unwrap();
    assert_eq!(row.no_connect_size_iu, Some(48 * 254));
    assert_eq!(row.site_position.unwrap().at.x_iu, 10_000);
}
