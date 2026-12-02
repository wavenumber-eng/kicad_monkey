use kicad_monkey_core::schematic_documentation_source::*;
use kicad_monkey_core::{SchematicDocument, SourceBundleErrorKind};

fn document(rows: &str) -> SchematicDocument {
    SchematicDocument::parse_named_for_import_read_only(
        "documentation.kicad_sch",
        format!("(kicad_sch(version 20250114)(uuid Root)(lib_symbols){rows})"),
    )
    .unwrap()
    .document
}
fn selector(kind: SchematicDocumentationKind, ordinal: usize) -> SchematicDocumentationSelector {
    SchematicDocumentationSelector { kind, ordinal }
}

#[test]
fn native_rule_area_boundary_keeps_original_open_points_and_both_source_locators() {
    let doc = document(
        r#"(rule_area(dnp unreadable)(polyline(uuid " Exact ")
        (pts(xy 1 2)(xy 4 2)(xy 4 6))(stroke(width bad))(fill(type bad))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let selector = selector(SchematicDocumentationKind::RuleArea, 0);
    let row = read.record(selector).unwrap().unwrap();
    assert_eq!(row.uuid.unwrap().as_deref(), Some(" Exact "));
    assert!(row.stroke.is_err() && row.fill.is_err() && row.flags.is_err());
    let boundary = read.native_rule_area_outline(selector).unwrap().unwrap();
    assert_eq!(boundary.selector, selector);
    assert_eq!(boundary.form.source, row.form.source);
    assert_eq!(boundary.form.source_range, row.form.source_range);
    assert_eq!(boundary.polyline.ordinal, 1);
    assert!(boundary.polyline.source.starts_with("(polyline"));
    assert_eq!(
        &doc.source()[boundary.polyline.source_range],
        boundary.polyline.source
    );
    assert_eq!(
        boundary
            .points
            .iter()
            .map(|point| (point.at.x_iu, point.at.y_iu))
            .collect::<Vec<_>>(),
        [(10_000, 20_000), (40_000, 20_000), (40_000, 60_000)]
    );
    // The Source operation supplies a closed boundary without inventing an
    // authored extra point or deriving coordinates from paint/functional flags.
    assert_ne!(
        boundary.points.first().unwrap().at,
        boundary.points.last().unwrap().at
    );
}

#[test]
fn rule_area_outline_is_independent_of_unqualified_uuid_and_preserves_authored_duplicate_points() {
    let doc = document(
        r#"(rule_area(uuid UnsupportedOuter)(polyline(uuid A)(uuid B)
        (pts(xy 0 0)(xy 3 0)(xy 3 0)(xy 0 3)(xy 0 0))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    assert!(read.root_uuid_inventory().unwrap()[0].uuid.is_err());
    let boundary = read
        .native_rule_area_outline(selector(SchematicDocumentationKind::RuleArea, 0))
        .unwrap()
        .unwrap();
    assert_eq!(boundary.points.len(), 5);
    assert_eq!(boundary.points[1].at, boundary.points[2].at);
    assert_eq!(boundary.points[0].at, boundary.points[4].at);
}

#[test]
fn native_rule_area_closure_does_not_invent_a_target_region_vertex_or_area_requirement() {
    for points in [
        "(xy 0 0)",
        "(xy 0 0)(xy 0 0)",
        "(xy 0 0)(xy 3 0)",
        "(xy 0 0)(xy 3 0)(xy 0 0)",
        "(xy 0 0)(xy 3 0)(xy 6 0)",
        "(xy 0 0)(xy 3 3)(xy 0 3)(xy 3 0)",
    ] {
        let doc = document(&format!("(rule_area(polyline(pts{points})))"));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let mut read = view.reader();
        let row = read
            .record(selector(SchematicDocumentationKind::RuleArea, 0))
            .unwrap()
            .unwrap();
        let Some(SchematicDocumentationGeometry::Polyline(raw)) = row.geometry.unwrap() else {
            panic!("raw selected polyline");
        };
        assert_eq!(
            read.native_rule_area_outline(selector(SchematicDocumentationKind::RuleArea, 0))
                .unwrap()
                .unwrap()
                .points,
            raw,
            "{points}"
        );
    }
}

#[test]
fn rule_area_outline_refuses_unqualified_shape_and_numeric_profiles_without_losing_siblings() {
    for area in [
        "(rule_area)",
        "(rule_area(polyline(pts)))",
        "(rule_area(polyline(pts(xy 0 0)(xy 1 0)(xy 0 1)))(polyline(pts(xy 2 2)(xy 3 2)(xy 2 3))))",
        "(rule_area(polyline(pts(xy 0 0)(xy 1 0)(xy 0 1)))(rectangle(start 0 0)(end 2 2)))",
        "(rule_area(\"polyline\"(pts(xy 0 0)(xy 1 0)(xy 0 1))))",
        "(rule_area(polyline(\"pts\"(xy 0 0)(xy 1 0)(xy 0 1))))",
        "(rule_area(polyline(pts(\"xy\" 0 0)(xy 1 0)(xy 0 1))))",
        "(rule_area(polyline(pts(xy \"0\" 0)(xy 1 0)(xy 0 1))))",
        "(rule_area(polyline(pts(xy bad 0)(xy 1 0)(xy 0 1))))",
    ] {
        let doc = document(&format!("{area}(rectangle(uuid Good)(start 1 2)(end 3 4))"));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let mut read = view.reader();
        assert_eq!(
            read.native_rule_area_outline(selector(SchematicDocumentationKind::RuleArea, 0))
                .unwrap_err()
                .kind,
            SourceBundleErrorKind::Schematic,
            "{area}"
        );
        let sibling = read
            .record(selector(SchematicDocumentationKind::Rectangle, 0))
            .unwrap()
            .unwrap();
        assert_eq!(sibling.uuid.unwrap().as_deref(), Some("Good"));
        assert!(sibling.geometry.unwrap().is_some());
    }
}

#[test]
fn rule_area_outline_checks_selection_and_aggregate_resources_before_point_output() {
    let doc = document("(rule_area(polyline(pts(xy 0 0)(xy 3 0)(xy 0 3))))");
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    assert_eq!(
        read.native_rule_area_outline(selector(SchematicDocumentationKind::Text, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::Contract
    );
    assert!(
        read.native_rule_area_outline(selector(SchematicDocumentationKind::RuleArea, 1))
            .unwrap()
            .is_none()
    );
    for limit in [2, 3] {
        let view = doc
            .documentation_sources(SchematicDocumentationSourceLimits {
                max_points: limit,
                ..Default::default()
            })
            .unwrap();
        let mut read = view.reader();
        if limit == 3 {
            assert_eq!(
                read.native_rule_area_outline(selector(SchematicDocumentationKind::RuleArea, 0))
                    .unwrap()
                    .unwrap()
                    .points
                    .len(),
                3
            );
        }
        assert_eq!(
            read.native_rule_area_outline(selector(SchematicDocumentationKind::RuleArea, 0))
                .unwrap_err()
                .kind,
            SourceBundleErrorKind::ResourceLimit
        );
    }
    let view = doc.documentation_sources(SchematicDocumentationSourceLimits {
        max_scan_bytes: 1,
        ..Default::default()
    });
    assert_eq!(view.unwrap_err().kind, SourceBundleErrorKind::ResourceLimit);
}

#[test]
fn original_file_order_kind_ordinals_and_exact_ids_survive_bad_neighbors() {
    use SchematicDocumentationKind as K;
    let doc = document(
        r#"(text "First"(uuid " Exact ")(at 1 2 270))
        (rectangle(uuid " Exact ")(start 2 3)(end 5 7))
        (rectangle(uuid Broken)(end 1 2))
        (text "Last"(uuid " Exact ")(at 8 9 90))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    assert_eq!(
        view.selectors().collect::<Vec<_>>(),
        [
            selector(K::Text, 0),
            selector(K::Rectangle, 0),
            selector(K::Rectangle, 1),
            selector(K::Text, 1)
        ]
    );
    let mut read = view.reader();
    let first = read.record(selector(K::Text, 0)).unwrap().unwrap();
    assert_eq!(first.uuid.unwrap().as_deref(), Some(" Exact "));
    assert_eq!(first.text.unwrap().as_deref(), Some("First"));
    assert_eq!(
        doc.source()[first.form.source_range.clone()],
        *first.form.source
    );
    let broken = read.record(selector(K::Rectangle, 1)).unwrap().unwrap();
    assert_eq!(broken.uuid.unwrap().as_deref(), Some("Broken"));
    assert_eq!(
        broken.geometry.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert_eq!(
        read.record(selector(K::Text, 1))
            .unwrap()
            .unwrap()
            .text
            .unwrap()
            .as_deref(),
        Some("Last")
    );
}

#[test]
fn selected_child_parsing_keeps_text_geometry_and_uuid_when_style_has_integer_overflow() {
    let doc = document(
        r#"(text "Useful"(uuid Label)(at 1.00005 2 -90)
        (effects(font(size 9223372036854775808 1))))
        (circle(uuid C)(center 3 4)(radius bad)(stroke(width 0.15)(type dash_dot_dot)))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let row = read
        .record(selector(SchematicDocumentationKind::Text, 0))
        .unwrap()
        .unwrap();
    assert_eq!(row.uuid.unwrap().as_deref(), Some("Label"));
    assert_eq!(row.text.unwrap().as_deref(), Some("Useful"));
    assert_eq!(
        row.effects.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    let Some(SchematicDocumentationGeometry::Text(pose)) = row.geometry.unwrap() else {
        panic!("text pose")
    };
    assert_eq!(pose.authored_angle_degrees, Some(-90.));
    assert_eq!(pose.at.unwrap().at.x_iu, 10_001);
    let circle = read
        .record(selector(SchematicDocumentationKind::Circle, 0))
        .unwrap()
        .unwrap();
    assert!(circle.geometry.is_err());
    assert!(circle.stroke.unwrap().unwrap().style.is_some());
}

#[test]
fn raw_textbox_pose_legacy_end_size_and_missing_margins_remain_distinct() {
    let doc = document(
        r#"(text_box "Box"(uuid B)(at 3 4 270)(start 1 2)(end 9 10)(size 5 6)
        (effects(font(size 1 2))hide))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let row = view
        .reader()
        .record(selector(SchematicDocumentationKind::TextBox, 0))
        .unwrap()
        .unwrap();
    let Some(SchematicDocumentationGeometry::TextBox {
        pose,
        legacy_start,
        legacy_end,
        size,
        margins,
    }) = row.geometry.unwrap()
    else {
        panic!("box")
    };
    assert_eq!(pose.authored_angle_degrees, Some(270.));
    assert_eq!(pose.at.unwrap().at.y_iu, 40_000);
    assert_eq!(legacy_start.unwrap().at.x_iu, 10_000);
    assert_eq!(legacy_end.unwrap().at.x_iu, 90_000);
    assert_eq!(size.unwrap().at.x_iu, 50_000);
    assert!(margins.is_none());
    assert!(row.effects.unwrap().unwrap().hidden);
}

#[test]
fn each_shape_uses_its_authored_points_and_keeps_appearance_tokens() {
    let doc = document(
        r#"(polyline(pts(xy 1 2)(xy 3 4))(fill(type hatch))(stroke(width -1)(type default)))
        (rectangle(start 2 3)(end 4 5)(radius 0.25))
        (circle(center 5 6)(radius 2))
        (arc(start 1 0)(mid 0 1)(end -1 0))
        (bezier(pts(xy 0 0)(xy 1 2)(xy 3 4)(xy 5 6)))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    for selector in view.selectors() {
        let row = read.record(selector).unwrap().unwrap();
        assert!(row.geometry.unwrap().is_some());
    }
    let row = view
        .reader()
        .record(selector(SchematicDocumentationKind::Polyline, 0))
        .unwrap()
        .unwrap();
    assert_eq!(row.stroke.unwrap().unwrap().width_mm, Some(-1.));
    assert_eq!(
        row.fill.unwrap().unwrap().kind,
        Some(SchematicDocumentationFillKind::Hatch)
    );
    let row = view
        .reader()
        .record(selector(SchematicDocumentationKind::Rectangle, 0))
        .unwrap()
        .unwrap();
    assert!(matches!(
        row.geometry.unwrap(),
        Some(SchematicDocumentationGeometry::Rectangle {
            authored_corner_radius: Some(0.25),
            ..
        })
    ));
}

#[test]
fn group_member_source_keys_are_exact_and_lock_is_authored_only() {
    let doc = document(
        r#"(group "Name"(uuid G)(lib_id "lib:group")(locked yes)(members " A " " A " "Missing"))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let row = view
        .reader()
        .record(selector(SchematicDocumentationKind::Group, 0))
        .unwrap()
        .unwrap();
    let group = row.group.unwrap().unwrap();
    assert_eq!(group.name.as_deref(), Some("Name"));
    assert_eq!(group.members, [" A ", " A ", "Missing"]);
    assert_eq!(group.locked, Some(true));
    assert_eq!(group.lib_id.as_deref(), Some("lib:group"));
    assert!(row.geometry.unwrap().is_none());
}

#[test]
fn image_payload_and_table_cells_remain_lazy_without_erasing_original_ids() {
    let doc = document(
        r#"(image(uuid Image)(at 2 3)(data definitely_not_an_image))
        (table(uuid Table)(cells(table_cell 9223372036854775808)))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let image = read
        .record(selector(SchematicDocumentationKind::Image, 0))
        .unwrap()
        .unwrap();
    assert_eq!(image.uuid.unwrap().as_deref(), Some("Image"));
    let handle = image.image.unwrap();
    assert_eq!(
        handle.selector(),
        selector(SchematicDocumentationKind::Image, 0)
    );
    assert!(
        handle
            .source_form()
            .source
            .contains("definitely_not_an_image")
    );
    let table = read
        .record(selector(SchematicDocumentationKind::Table, 0))
        .unwrap()
        .unwrap();
    assert_eq!(table.uuid.unwrap().as_deref(), Some("Table"));
    assert!(table.table.is_some());
}

#[test]
fn rule_area_wrapper_keeps_child_identity_shape_and_separate_functional_flags() {
    let doc = document(
        r#"(rule_area(in_bom no)(on_board yes)(exclude_from_sim yes)(dnp no)
        (polyline(uuid Inner)(pts(xy 1 2)(xy 3 4)(xy 5 6))(stroke(width 0)(type dash))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let row = view
        .reader()
        .record(selector(SchematicDocumentationKind::RuleArea, 0))
        .unwrap()
        .unwrap();
    assert_eq!(row.uuid.unwrap().as_deref(), Some("Inner"));
    assert!(matches!(
        row.geometry.unwrap(),
        Some(SchematicDocumentationGeometry::Polyline(_))
    ));
    assert_eq!(row.flags.unwrap().in_bom, Some(false));
}

#[test]
fn quoted_heads_and_malformed_rows_obey_item_token_and_list_preallocation_ceilings() {
    let doc = document(r#"("rectangle"(start 1 2)(end 3 4))(rectangle(start bad 2)(end 3 4))"#);
    for limits in [
        SchematicDocumentationSourceLimits {
            max_rows: 1,
            ..Default::default()
        },
        SchematicDocumentationSourceLimits {
            max_tokens: 4,
            ..Default::default()
        },
        SchematicDocumentationSourceLimits {
            max_list_forms: 3,
            ..Default::default()
        },
        SchematicDocumentationSourceLimits {
            max_source_bytes: 1,
            ..Default::default()
        },
    ] {
        assert_eq!(
            doc.documentation_sources(limits).unwrap_err().kind,
            SourceBundleErrorKind::ResourceLimit
        );
    }
}

#[test]
fn point_and_member_limits_are_aggregate_fatal_and_precede_output_vectors() {
    let doc = document(r#"(polyline(pts(xy 1 2)(xy 3 4)))(group "G"(members A B))"#);
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_points: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader()
            .record(selector(SchematicDocumentationKind::Polyline, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_group_members: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader()
            .record(selector(SchematicDocumentationKind::Group, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let doc = document("(rectangle(start 1 2)(end 3 4))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_rows: 1,
            ..Default::default()
        })
        .unwrap();
    let mut read = view.reader();
    read.record(selector(SchematicDocumentationKind::Rectangle, 0))
        .unwrap();
    assert_eq!(
        read.record(selector(SchematicDocumentationKind::Rectangle, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
}

#[test]
fn malformed_child_reads_are_charged_and_do_not_reset_the_session_budget() {
    let doc = document("(rectangle(uuid R)(start bad 2)(end 3 4))");
    let limits = SchematicDocumentationSourceLimits {
        max_scan_bytes: doc.source().len() * 8,
        ..Default::default()
    };
    let view = doc.documentation_sources(limits).unwrap();
    let mut read = view.reader();
    let first = read
        .record(selector(SchematicDocumentationKind::Rectangle, 0))
        .unwrap()
        .unwrap();
    assert!(first.geometry.is_err());
    let mut refused = false;
    for _ in 0..20 {
        match read.record(selector(SchematicDocumentationKind::Rectangle, 0)) {
            Err(error) => {
                assert_eq!(error.kind, SourceBundleErrorKind::ResourceLimit);
                refused = true;
                break;
            }
            Ok(row) => {
                assert!(row.unwrap().geometry.is_err())
            }
        }
    }
    assert!(refused);
}

#[test]
fn ambiguous_nested_effects_refuse_only_paint_without_selecting_a_winner() {
    for effects in [
        "(font(size 1 1)(size 2 2))",
        "(font(size 1 1))(font(size 2 2))",
        "(font(size 1 1)(color 1 2 3 1)(color 4 5 6 1))",
        "(font(size 1 1))(href A)(href B)",
        "(font(size 1))(justify left)",
        "(font(size 1 1)(color 1 2 3))",
        "(font(size 1 1)bold(bold no))",
        "(font(face(nested))(size 1 1))",
        "font",
        "(font(size 1 1))href",
        "(font(size))",
    ] {
        let doc = document(&format!(
            "(text \"Useful\"(uuid ID)(at 1 2 0)(effects {effects}))"
        ));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let row = view
            .reader()
            .record(selector(SchematicDocumentationKind::Text, 0))
            .unwrap()
            .unwrap();
        assert_eq!(
            row.effects.unwrap_err().kind,
            SourceBundleErrorKind::Schematic,
            "{effects}"
        );
        assert_eq!(row.text.unwrap().as_deref(), Some("Useful"));
        assert_eq!(row.uuid.unwrap().as_deref(), Some("ID"));
        assert!(row.geometry.unwrap().is_some());
    }
}

#[test]
fn native_free_text_pose_qualifies_keepupright_boundaries_separately_from_authored_angle() {
    for (raw, effective) in [
        (-225., 90),
        (-90., 90),
        (-45., 0),
        (0., 0),
        (45., 0),
        (45.000001, 90),
        (135., 90),
        (135.000001, 0),
        (225., 0),
        (225.000001, 90),
        (315., 0),
        (360., 0),
        (405., 0),
    ] {
        let doc = document(&format!(
            "(text \"T\"(at 1.00005 2 {raw})(effects(font(size 1 1))hide))"
        ));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let selector = selector(SchematicDocumentationKind::Text, 0);
        let raw_row = view.reader().record(selector).unwrap().unwrap();
        assert!(raw_row.effects.unwrap().unwrap().hidden);
        let pose = view.reader().native_text_pose(selector).unwrap().unwrap();
        assert_eq!(pose.authored_angle_degrees, Some(raw));
        assert_eq!(pose.angle_degrees, effective, "{raw}");
        assert_eq!(pose.at.at.x_iu, 10_001);
        assert!(pose.visible);
        assert!(!pose.used_default_angle);
        assert!(!pose.used_default_position);
    }
}

#[test]
fn native_text_pose_is_independent_of_broken_paint_and_discloses_constructor_defaults() {
    let doc = document("(text \"T\"(uuid T)(effects(font(size 9223372036854775808 1))))");
    let view = doc.documentation_sources(Default::default()).unwrap();
    let pose = view
        .reader()
        .native_text_pose(selector(SchematicDocumentationKind::Text, 0))
        .unwrap()
        .unwrap();
    assert_eq!((pose.at.at.x_iu, pose.at.at.y_iu), (0, 0));
    assert_eq!(pose.angle_degrees, 0);
    assert!(pose.used_default_angle);
    assert!(pose.used_default_position);
}

#[test]
fn native_text_pose_rejects_wrong_kinds_and_bounds_repeated_normalization_work() {
    let doc = document("(text \"T\"(at 1 2 720))(rectangle(start 0 0)(end 1 1))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_native_angle_steps: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader()
            .native_text_pose(selector(SchematicDocumentationKind::Rectangle, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::Contract
    );
    assert_eq!(
        view.reader()
            .native_text_pose(selector(SchematicDocumentationKind::Text, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let doc = document("(text \"T\"(at 1 2 360))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_native_angle_steps: 1,
            ..Default::default()
        })
        .unwrap();
    let mut read = view.reader();
    let text_selector = selector(SchematicDocumentationKind::Text, 0);
    assert_eq!(
        read.native_text_pose(text_selector)
            .unwrap()
            .unwrap()
            .angle_degrees,
        0
    );
    assert_eq!(
        read.native_text_pose(text_selector).unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let doc = document("(text \"T\"(at 1 2 1e300))");
    let view = doc.documentation_sources(Default::default()).unwrap();
    assert_eq!(
        view.reader()
            .native_text_pose(selector(SchematicDocumentationKind::Text, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::new();
    for block in bytes.chunks(3) {
        let a = block[0];
        let b = block.get(1).copied().unwrap_or(0);
        let c = block.get(2).copied().unwrap_or(0);
        output.push(ALPHABET[(a >> 2) as usize] as char);
        output.push(ALPHABET[((a & 3) << 4 | b >> 4) as usize] as char);
        output.push(if block.len() > 1 {
            ALPHABET[((b & 15) << 2 | c >> 6) as usize] as char
        } else {
            '='
        });
        output.push(if block.len() > 2 {
            ALPHABET[(c & 63) as usize] as char
        } else {
            '='
        });
    }
    output
}
fn header_png(width: u32, height: u32, ppm: Option<(u32, u32)>) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(b"\x08\x06\0\0\0\0\0\0\0");
    if let Some((x, y)) = ppm {
        bytes.extend_from_slice(b"\0\0\0\x09pHYs");
        bytes.extend_from_slice(&x.to_be_bytes());
        bytes.extend_from_slice(&y.to_be_bytes());
        bytes.extend_from_slice(b"\x01\0\0\0\0");
    }
    bytes.extend_from_slice(b"\0\0\0\0IEND\0\0\0\0");
    bytes
}
fn image_handle<'a>(
    view: &SchematicDocumentationSourceView<'a>,
) -> SchematicDocumentationImageSource<'a> {
    view.reader()
        .record(selector(SchematicDocumentationKind::Image, 0))
        .unwrap()
        .unwrap()
        .image
        .unwrap()
}

#[test]
fn image_header_approximation_preserves_bytes_and_uses_horizontal_ppi_for_both_axes() {
    let bytes = header_png(2, 3, Some((23622, 11811)));
    let encoded = base64(&bytes);
    let split = encoded.len() / 2;
    let doc = SchematicDocument::parse_named_for_import_read_only(
        "v11.kicad_sch",
        format!(
            "(kicad_sch(version 20260623)(uuid Root)(lib_symbols)(image(uuid Image)(at 1.00005 2)(scale 2)(data \"{}\" \"{}\")))",
            &encoded[..split],
            &encoded[split..]
        ),
    )
    .unwrap()
    .document;
    let view = doc.documentation_sources(Default::default()).unwrap();
    let image = view.reader().image_data(&image_handle(&view)).unwrap();
    assert_eq!(image.bytes, bytes);
    let header = image.header.unwrap();
    assert_eq!((header.pixel_width, header.pixel_height), (2, 3));
    assert_eq!(
        (header.horizontal_ppi, header.vertical_ppi),
        (Some(600), Some(300))
    );
    let frame = image.header_placement.unwrap();
    assert_eq!((frame.width_nm, frame.height_nm), (169333, 254000));
    assert_eq!((frame.center.at.x_iu, frame.center.at.y_iu), (10001, 20000));
    assert_eq!(frame.authored_scale, Some(2.));
    assert!(!frame.used_fallback_ppi);
    assert!(!frame.legacy_header_scale_adjustment);
    // Era 2 [20230719, 20260623): wxPNGHandler integer px/cm truncation (23622 -> 236 -> 599 PPI).
    let era2_doc = SchematicDocument::parse_named_for_import_read_only(
        "era2.kicad_sch",
        doc.source().replace("20260623", "20250114"),
    )
    .unwrap()
    .document;
    let era2_view = era2_doc.documentation_sources(Default::default()).unwrap();
    let era2 = era2_view
        .reader()
        .image_data(&image_handle(&era2_view))
        .unwrap()
        .header_placement
        .unwrap();
    assert!(era2.legacy_header_scale_adjustment);
    assert_eq!((era2.width_nm, era2.height_nm), (169616, 254424));
    // Era 1 (<= 20230121): legacy 300-PPI assumption.
    // Synthetic header intentionally has no IDAT/valid CRC. This API only
    // proves byte/header approximation, never successful native decoding.
    let old_doc = SchematicDocument::parse_named_for_import_read_only(
        "old.kicad_sch",
        doc.source().replace("20260623", "20230121"),
    )
    .unwrap()
    .document;
    let old_view = old_doc.documentation_sources(Default::default()).unwrap();
    let old = old_view
        .reader()
        .image_data(&image_handle(&old_view))
        .unwrap()
        .header_placement
        .unwrap();
    assert!(old.legacy_header_scale_adjustment);
    assert_eq!((old.width_nm, old.height_nm), (338667, 508000));
}

#[test]
fn image_payload_survives_unreadable_header_pose_scale_and_version_locally() {
    let bad_header = document(&format!(
        "(image(at 1 2)(data \"{}\"))",
        base64(b"not an image")
    ));
    let view = bad_header
        .documentation_sources(Default::default())
        .unwrap();
    let data = view.reader().image_data(&image_handle(&view)).unwrap();
    assert_eq!(data.bytes, b"not an image");
    assert_eq!(
        data.header.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert_eq!(
        data.header_placement.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    let bytes = header_png(2, 3, None);
    for frame in [
        "(at bad 2)",
        "(at 1 2)(scale 0)",
        "(at 1 2)(scale -1)",
        "(at 1 2)(scale 1e300)",
        "",
    ] {
        let doc = document(&format!(
            "(image(uuid Image){frame}(data \"{}\"))",
            base64(&bytes)
        ));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let data = view.reader().image_data(&image_handle(&view)).unwrap();
        assert_eq!(data.bytes, bytes);
        assert_eq!(data.header.unwrap().pixel_width, 2);
        assert_eq!(
            data.header_placement.unwrap_err().kind,
            SourceBundleErrorKind::Schematic,
            "{frame}"
        );
    }
    let doc = SchematicDocument::parse_named_for_import_read_only(
        "bad-version.kicad_sch",
        format!(
            "(kicad_sch(version bad)(uuid Root)(lib_symbols)(image(at 1 2)(data \"{}\")))",
            base64(&bytes)
        ),
    )
    .unwrap()
    .document;
    let view = doc.documentation_sources(Default::default()).unwrap();
    let data = view.reader().image_data(&image_handle(&view)).unwrap();
    assert_eq!(data.bytes, bytes);
    assert_eq!(
        data.header_placement.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
}

#[test]
fn image_payload_and_header_limits_precede_allocations_and_accumulate_per_reader() {
    let bytes = header_png(2, 3, None);
    let encoded = base64(&bytes);
    let doc = document(&format!("(image(at 1 2)(data \"{encoded}\"))"));
    for limits in [
        SchematicDocumentationSourceLimits {
            max_image_encoded_bytes: 1,
            ..Default::default()
        },
        SchematicDocumentationSourceLimits {
            max_image_decoded_bytes: 1,
            ..Default::default()
        },
        SchematicDocumentationSourceLimits {
            max_image_total_decoded_bytes: 1,
            ..Default::default()
        },
        SchematicDocumentationSourceLimits {
            max_image_pixels: 1,
            ..Default::default()
        },
        SchematicDocumentationSourceLimits {
            max_image_total_raster_bytes: 1,
            ..Default::default()
        },
    ] {
        let view = doc.documentation_sources(limits).unwrap();
        let handle = image_handle(&view);
        assert_eq!(
            view.reader().image_data(&handle).unwrap_err().kind,
            SourceBundleErrorKind::ResourceLimit
        );
    }
    let upper = encoded.len().div_ceil(4) * 3;
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_image_total_decoded_bytes: upper,
            ..Default::default()
        })
        .unwrap();
    let handle = image_handle(&view);
    let mut read = view.reader();
    assert!(read.image_data(&handle).unwrap().header_placement.is_ok());
    assert_eq!(
        read.image_data(&handle).unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_image_total_raster_bytes: 24,
            ..Default::default()
        })
        .unwrap();
    let handle = image_handle(&view);
    let mut read = view.reader();
    read.image_data(&handle).unwrap();
    assert_eq!(
        read.image_data(&handle).unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
}

#[test]
fn image_handles_are_original_source_bound_and_malformed_payloads_stay_local() {
    let bytes = header_png(2, 3, None);
    let doc = document(&format!("(image(at 1 2)(data \"{}\"))", base64(&bytes)));
    let other = document(
        doc.source()
            .split("(lib_symbols)")
            .nth(1)
            .unwrap()
            .strip_suffix(')')
            .unwrap(),
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let other_view = other.documentation_sources(Default::default()).unwrap();
    assert_eq!(
        other_view
            .reader()
            .image_data(&image_handle(&view))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::Contract
    );
    for data in [
        "(data \"AAAA\")(data \"AAAA\")",
        "(data(nested A))",
        "(data \"!not-base64!\")",
        "(data)",
    ] {
        let doc = document(&format!(
            "(image(uuid Broken)(at 1 2){data})(text \"Good\"(uuid Good)(at 3 4 0))"
        ));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let mut read = view.reader();
        assert_eq!(
            read.image_data(&image_handle(&view)).unwrap_err().kind,
            SourceBundleErrorKind::Schematic
        );
        assert_eq!(
            read.record(selector(SchematicDocumentationKind::Text, 0))
                .unwrap()
                .unwrap()
                .text
                .unwrap()
                .as_deref(),
            Some("Good")
        );
    }
}

#[test]
fn root_uuid_inventory_precedes_kind_geometry_and_admission_filtering() {
    let doc = document(
        r#"(wire(uuid Same)(pts(xy 0 0)(xy 1 1)))
        (rectangle(uuid Same)(start 1 2)(end bad 4))
        (text "Good"(uuid Same)(at 1 2 0))
        (future_extension(uuid " Exact ")(nested(uuid NotRoot)))
        (image(uuid Broken)(uuid Competing)(data "!"))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let rows = view.reader().root_uuid_inventory().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows.iter()
            .filter(|row| row.uuid.as_ref().ok().and_then(Option::as_deref) == Some("Same"))
            .count(),
        3
    );
    assert_eq!(rows[0].authored_head.as_deref(), Some("wire"));
    assert_eq!(rows[3].uuid.as_ref().unwrap().as_deref(), Some(" Exact "));
    assert_eq!(
        rows[4].uuid.as_ref().unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    for row in rows {
        assert_eq!(
            doc.source()[row.form.source_range.clone()],
            *row.form.source
        );
        assert!(row.original_root_ordinal >= 3);
    }
}

#[test]
fn root_uuid_inventory_is_bounded_and_repeated_reads_remain_charged() {
    let doc =
        document("(future_extension(uuid A))(future_extension(uuid B))(future_extension(uuid C))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_rows: 2,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader().root_uuid_inventory().unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let doc = document("(future_extension(uuid A))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_rows: 4,
            ..Default::default()
        })
        .unwrap();
    let mut reader = view.reader();
    assert_eq!(reader.root_uuid_inventory().unwrap().len(), 1);
    assert_eq!(
        reader.root_uuid_inventory().unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
}

#[test]
fn rule_area_effective_uuid_is_one_original_root_occurrence_independent_of_geometry_and_paint() {
    let doc = document(
        r#"(rule_area(exclude_from_sim no)(polyline(uuid " Exact ")(pts(xy 0 0)(xy 3 0)(xy 0 3))))
        (rule_area(dnp unreadable)(polyline(uuid " Exact ")(pts(xy bad 0))(stroke(width bad))))
        (rectangle(uuid " Exact ")(start 1 2)(end 3 4))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let rows = read.root_uuid_inventory().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|row| row.uuid.as_ref().unwrap().as_deref() == Some(" Exact "))
    );
    assert_eq!(rows[0].authored_head.as_deref(), Some("rule_area"));
    assert_eq!(
        rows[1].original_root_ordinal,
        rows[0].original_root_ordinal + 1
    );
    assert_eq!(
        rows[2].original_root_ordinal,
        rows[1].original_root_ordinal + 1
    );
    for row in &rows[..2] {
        assert!(row.form.source.starts_with("(rule_area"));
        assert_eq!(
            &doc.source()[row.form.source_range.clone()],
            row.form.source
        );
    }
    assert!(
        !rows
            .iter()
            .any(|row| row.authored_head.as_deref() == Some("polyline"))
    );
    let malformed = read
        .record(selector(SchematicDocumentationKind::RuleArea, 1))
        .unwrap()
        .unwrap();
    assert_eq!(malformed.uuid.unwrap().as_deref(), Some(" Exact "));
    assert_eq!(
        malformed.geometry.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert_eq!(
        malformed.stroke.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert_eq!(
        malformed.flags.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
}

#[test]
fn rule_area_identity_refusal_is_local_and_never_falls_back_to_an_outer_uuid() {
    for area in [
        "(rule_area)",
        "(rule_area(uuid Outer)(polyline(uuid Child)(pts(xy 0 0)(xy 3 0)(xy 0 3))))",
        "(rule_area(polyline(uuid First))(polyline(uuid Last)))",
        "(rule_area(rectangle(uuid Child)(start 0 0)(end 3 4)))",
        "(rule_area(polyline(uuid Child))(future_extension(uuid Other)))",
        "(\"rule_area\"(polyline(uuid Child)))",
        "(rule_area(\"polyline\"(uuid Child)))",
        "(rule_area(polyline(\"uuid\" Child)))",
        "(rule_area(polyline(uuid First)(uuid Last)))",
        "(rule_area(polyline(uuid (nested))))",
    ] {
        let doc = document(&format!("{area}(rectangle(uuid Good)(start 0 0)(end 3 4))"));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let mut read = view.reader();
        let rows = read.root_uuid_inventory().unwrap();
        assert_eq!(rows.len(), 2, "{area}");
        assert_eq!(
            rows[0].uuid.as_ref().unwrap_err().kind,
            SourceBundleErrorKind::Schematic,
            "{area}"
        );
        assert_eq!(rows[1].uuid.as_ref().unwrap().as_deref(), Some("Good"));
        let sibling = read
            .record(selector(SchematicDocumentationKind::Rectangle, 0))
            .unwrap()
            .unwrap();
        assert!(sibling.geometry.unwrap().is_some(), "{area}");
    }
    let doc = document("(rule_area(rectangle(uuid Child)(start 0 0)(end 3 4)))");
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    assert_eq!(
        read.root_uuid_inventory().unwrap()[0]
            .uuid
            .as_ref()
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::Schematic
    );
    let raw = read
        .record(selector(SchematicDocumentationKind::RuleArea, 0))
        .unwrap()
        .unwrap();
    assert_eq!(raw.uuid.unwrap().as_deref(), Some("Child"));
    assert!(
        raw.geometry.unwrap().is_some(),
        "identity-only refusal must not erase independent authored geometry"
    );
}

#[test]
fn missing_rule_area_uuid_and_unrelated_nested_ids_do_not_create_root_rows() {
    let doc = document(
        r#"(rule_area(polyline(pts(xy 0 0)(xy 3 0)(xy 0 3))))
        (future_extension(uuid Outer)(nested(uuid NotRoot)))
        (polyline(uuid Ordinary)(pts(xy 0 0)(xy 3 0)))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let rows = view.reader().root_uuid_inventory().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].authored_head.as_deref(), Some("future_extension"));
    assert_eq!(rows[0].uuid.as_ref().unwrap().as_deref(), Some("Outer"));
    assert_eq!(rows[1].uuid.as_ref().unwrap().as_deref(), Some("Ordinary"));
    assert!(
        !rows
            .iter()
            .any(|row| row.uuid.as_ref().ok().and_then(Option::as_deref) == Some("NotRoot"))
    );
}

#[test]
fn effective_rule_area_identity_keeps_aggregate_row_and_scan_failures_outer_resource_errors() {
    let doc = document("(rule_area(polyline(uuid Area)(pts(xy 0 0)(xy 3 0)(xy 0 3))))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_rows: 4,
            ..Default::default()
        })
        .unwrap();
    let mut read = view.reader();
    assert_eq!(read.root_uuid_inventory().unwrap().len(), 1);
    assert_eq!(
        read.root_uuid_inventory().unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_scan_bytes: doc.source().len() * 2,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader().root_uuid_inventory().unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
}

#[test]
fn native_box_frame_uses_last_position_end_precedence_and_raw_angle_without_rotating_body() {
    let doc = document(
        r#"(text_box "Box"(at 3 4 270)(start 1 2)(end 9 10)(size 5 6)
        (margins 0.1 0.2 0.3 0.4)(effects(font(size 1 2))hide))
        (text_box "At wins"(start 1 2)(at 3 4 -90)(size 5 6))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let frame = read
        .native_text_box_frame(selector(SchematicDocumentationKind::TextBox, 0))
        .unwrap()
        .unwrap();
    assert_eq!((frame.start.at.x_iu, frame.start.at.y_iu), (10000, 20000));
    assert_eq!((frame.end.at.x_iu, frame.end.at.y_iu), (90000, 100000));
    assert_eq!(frame.angle_degrees, 270.);
    assert!(frame.used_legacy_start && frame.used_legacy_end);
    assert_eq!(frame.margins.unwrap().values_iu, [1000, 2000, 3000, 4000]);
    let effects = frame.effects.unwrap();
    assert_eq!(
        (effects.font_width_iu, effects.font_height_iu),
        (20000, 10000)
    );
    assert!(effects.effects.hidden);
    assert!(!effects.used_constructor_justification);
    let frame = read
        .native_text_box_frame(selector(SchematicDocumentationKind::TextBox, 1))
        .unwrap()
        .unwrap();
    assert_eq!((frame.start.at.x_iu, frame.start.at.y_iu), (30000, 40000));
    assert_eq!((frame.end.at.x_iu, frame.end.at.y_iu), (80000, 100000));
    assert_eq!(frame.angle_degrees, -90.);
    assert!(!frame.used_legacy_start && !frame.used_legacy_end);
}

#[test]
fn native_box_defaults_distinguish_constructor_paint_from_present_stroke_and_effects() {
    for (children, margin, justification, normalized) in [
        ("", 9525, vec!["left", "top"], false),
        ("(stroke(type solid))", 10287, vec!["left", "top"], false),
        ("(stroke(width -1))", 4525, vec!["left", "top"], false),
        ("(effects)", 9525, vec![], false),
        ("(effects(font(size 0 300)))", 8, vec![], true),
    ] {
        let doc = document(&format!("(text_box \"Box\"(size 1 2){children})"));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let frame = view
            .reader()
            .native_text_box_frame(selector(SchematicDocumentationKind::TextBox, 0))
            .unwrap()
            .unwrap();
        assert!(frame.used_default_position);
        assert_eq!((frame.start.at.x_iu, frame.start.at.y_iu), (0, 0));
        assert_eq!((frame.end.at.x_iu, frame.end.at.y_iu), (10000, 20000));
        assert_eq!(frame.angle_degrees, 0.);
        let effects = frame.effects.unwrap();
        assert_eq!(effects.effects.justify, justification);
        assert_eq!(effects.normalized, normalized);
        let margins = frame.margins.unwrap();
        assert_eq!(margins.values_iu, [margin; 4], "{children}");
        assert!(margins.used_legacy_default);
    }
}

#[test]
fn native_box_body_survives_unreadable_effects_or_margins_without_inventing_their_defaults() {
    for (children, good_effects, good_margins) in [
        (
            "(effects(font(size 1 1)(face(nested))))(margins 0 0 0 0)",
            false,
            true,
        ),
        ("(effects(font(size 1 1)))(margins bad 0 0 0)", true, false),
        ("(effects(font(size 9223372036854775808 1)))", false, false),
    ] {
        let doc = document(&format!(
            "(text_box \"Body\"(at 1 2 90)(size 3 4){children})"
        ));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let frame = view
            .reader()
            .native_text_box_frame(selector(SchematicDocumentationKind::TextBox, 0))
            .unwrap()
            .unwrap();
        assert_eq!((frame.start.at.x_iu, frame.end.at.y_iu), (10000, 60000));
        assert_eq!(frame.effects.is_ok(), good_effects, "{children}");
        assert_eq!(frame.margins.is_ok(), good_margins, "{children}");
    }
}

#[test]
fn native_box_frame_rejects_missing_size_undefined_addition_wrong_kind_and_resource_exhaustion() {
    for children in ["(at 1 2 0)", "(at 1e9 1e9 0)(size 1e9 1e9)"] {
        let doc = document(&format!(
            "(text_box \"Bad\"{children})(text \"Good\"(at 1 2 0))"
        ));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let mut read = view.reader();
        assert_eq!(
            read.native_text_box_frame(selector(SchematicDocumentationKind::TextBox, 0))
                .unwrap_err()
                .kind,
            SourceBundleErrorKind::Schematic
        );
        assert!(
            read.native_text_pose(selector(SchematicDocumentationKind::Text, 0))
                .unwrap()
                .is_some()
        );
    }
    let doc = document("(text_box \"B\"(at 1 2 0)(size 3 4))(text \"T\"(at 1 2 0))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_points: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader()
            .native_text_box_frame(selector(SchematicDocumentationKind::TextBox, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
    assert_eq!(
        view.reader()
            .native_text_box_frame(selector(SchematicDocumentationKind::Text, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::Contract
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    assert!(
        view.reader()
            .native_text_box_frame(selector(SchematicDocumentationKind::TextBox, 99))
            .unwrap()
            .is_none()
    );
}

#[test]
fn native_box_empty_boolean_blocks_use_true_without_changing_raw_shared_effects() {
    for (flags, expected) in [
        ("(font(bold)(italic))(hide)", (true, true, true)),
        ("(font bold italic)hide", (true, true, true)),
        ("(font(bold no)(italic yes))(hide no)", (false, true, false)),
    ] {
        let doc = document(&format!("(text_box \"B\"(size 3 4)(effects{flags}))"));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let mut read = view.reader();
        let selector = selector(SchematicDocumentationKind::TextBox, 0);
        let authored = read
            .record(selector)
            .unwrap()
            .unwrap()
            .effects
            .unwrap()
            .unwrap();
        let native = read
            .native_text_box_frame(selector)
            .unwrap()
            .unwrap()
            .effects
            .unwrap();
        assert_eq!(
            (
                native.effects.font.bold,
                native.effects.font.italic,
                native.effects.hidden
            ),
            expected,
            "{flags}"
        );
        if flags.contains("(bold)") {
            assert!(!authored.font.bold && !authored.font.italic && !authored.hidden);
            assert!(native.normalized);
        }
    }
}

#[test]
fn native_box_effects_refuse_quoted_numbers_and_keyword_coercions_locally() {
    for effects in [
        r#"(font(size "1" "2"))"#,
        r#"(font(thickness "0.1"))"#,
        r#"(font(line_spacing "1"))"#,
        r#"(font(bold "yes"))"#,
        r#"(font("bold"))"#,
        r#"(justify "left")"#,
        r#"(unsupported paint)"#,
    ] {
        let doc = document(&format!(
            "(text_box \"Body\"(at 1 2 0)(size 3 4)(margins 0 0 0 0)(effects{effects}))"
        ));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let frame = view
            .reader()
            .native_text_box_frame(selector(SchematicDocumentationKind::TextBox, 0))
            .unwrap()
            .unwrap();
        assert_eq!((frame.start.at.x_iu, frame.end.at.y_iu), (10000, 60000));
        assert_eq!(
            frame.effects.unwrap_err().kind,
            SourceBundleErrorKind::Schematic,
            "{effects}"
        );
        assert!(frame.margins.is_ok());
    }
}

#[test]
fn native_box_justify_reports_final_axes_in_original_order_without_rewriting_authored_tokens() {
    let doc = document(
        r#"(text_box "Body"(at 1 2 0)(size 3 4)(margins 0.1 0.2 0.3 0.4)
        (effects(font(size 1 1))(justify left right top bottom mirror right)))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let selector = selector(SchematicDocumentationKind::TextBox, 0);
    let authored = read
        .record(selector)
        .unwrap()
        .unwrap()
        .effects
        .unwrap()
        .unwrap();
    assert_eq!(
        authored.justify,
        ["left", "right", "top", "bottom", "mirror", "right"]
    );
    let frame = read.native_text_box_frame(selector).unwrap().unwrap();
    assert_eq!((frame.start.at.x_iu, frame.end.at.y_iu), (10000, 60000));
    assert_eq!(frame.margins.unwrap().values_iu, [1000, 2000, 3000, 4000]);
    let effects = frame.effects.unwrap();
    assert_eq!(effects.effects.justify, ["right", "bottom"]);
    assert!(effects.normalized);
}

#[test]
fn root_paint_classes_follow_native_root_types_and_line_layers_not_model_hosts() {
    use SchematicDocumentationNativeLineLayer as L;
    use SchematicDocumentationNativePaintClass as C;
    let doc = document(
        r#"
        (image(uuid I)(at 1 2)(data "!"))
        (symbol(lib_id Missing:Power)(at 1 2 0)(unit 1)(uuid S))
        (directive_label ""(uuid D)(at 1 2 0))
        (hierarchical_label "H"(uuid H)(at 1 2 0))
        (global_label "G"(uuid G)(at 1 2 0))
        (label "L"(uuid L)(at 1 2 0))
        (wire(uuid W)(pts(xy 0 0)(xy 1 1)))
        (bus(uuid B)(pts(xy 0 0)(xy 1 1)))
        (bus_entry(uuid E)(at 1 2)(size 1 1))
        (no_connect(uuid N)(at 1 2))
        (text_box "T"(uuid TB)(at 1 2 0)(size 3 4))
        (text "T"(uuid T)(at 1 2 0))
        (rectangle(uuid R)(start 1 2)(end 3 4))
        (junction(uuid J)(at 1 2))
        (group "Editing only"(uuid Group)(members R))
        (future_extension(uuid Unknown))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let rows = view.reader().root_paint_inventory().unwrap();
    let keyed = rows
        .iter()
        .filter_map(|row| {
            row.uuid
                .as_ref()
                .unwrap()
                .as_deref()
                .map(|key| (key, row.native_class.as_ref().unwrap()))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    for (key, expected) in [
        ("I", C::Image),
        ("S", C::Symbol),
        ("D", C::DirectiveLabel),
        ("H", C::HierarchicalLabel),
        ("G", C::GlobalLabel),
        ("L", C::LocalLabel),
        ("W", C::Line(L::Wire)),
        ("B", C::Line(L::Bus)),
        ("E", C::BusWireEntry),
        ("N", C::NoConnect),
        ("TB", C::TextBox),
        ("T", C::Text),
        ("R", C::Shape),
        ("J", C::Junction),
    ] {
        assert_eq!(*keyed[key], Some(expected), "{key}");
    }
    assert_eq!(*keyed["Group"], None);
    assert_eq!(*keyed["Unknown"], None);
    for row in rows {
        assert_eq!(
            doc.source()[row.form.source_range.clone()],
            *row.form.source
        );
        assert_eq!(row.original_root_ordinal, row.form.ordinal);
    }
    let ranks = [
        C::Image,
        C::Sheet,
        C::Symbol,
        C::DirectiveLabel,
        C::RuleArea,
        C::HierarchicalLabel,
        C::GlobalLabel,
        C::LocalLabel,
        C::Table,
        C::Line(L::Notes),
        C::Line(L::Bus),
        C::Line(L::Wire),
        C::BusWireEntry,
        C::NoConnect,
        C::TextBox,
        C::Text,
        C::Shape,
        C::Junction,
    ]
    .map(C::fixed_rank);
    assert!(ranks.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn root_polyline_class_counts_native_loaded_points_before_any_consumer_deduplication() {
    use SchematicDocumentationNativeLineLayer as L;
    use SchematicDocumentationNativePaintClass as C;
    let doc = document(
        r#"
        (polyline(uuid Two)(pts(xy 0 0)(xy 1 1))(fill(type color)))
        (polyline(uuid Three)(pts(xy 0 0)(xy 1 1)(xy 1 1)))
        (polyline(uuid TooFew)(pts(xy 0 0)))
        (polyline(uuid BadPoint)(pts(xy 0 0)("xy" 1 1)))
        (polyline(uuid BadPts)("pts"(xy 0 0)(xy 1 1)))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let rows = view.reader().root_paint_inventory().unwrap();
    let keyed = rows
        .iter()
        .filter(|row| row.uuid.as_ref().unwrap().is_some())
        .collect::<Vec<_>>();
    assert_eq!(
        keyed[0].native_class.as_ref().unwrap(),
        &Some(C::Line(L::Notes))
    );
    assert_eq!(keyed[1].native_class.as_ref().unwrap(), &Some(C::Shape));
    for row in &keyed[2..] {
        assert_eq!(
            row.native_class.as_ref().unwrap_err().kind,
            SourceBundleErrorKind::Schematic
        );
        assert!(row.uuid.as_ref().unwrap().is_some());
    }
}

#[test]
fn root_paint_class_and_uuid_refusals_remain_independent() {
    use SchematicDocumentationNativePaintClass as C;
    let doc = document(
        r#"
        (rectangle(uuid A)(uuid B)(start 1 2)(end 3 4))
        ("rectangle"(uuid Exact)(start 1 2)(end 3 4))
        (text "Good"(uuid Good)(at 1 2 0))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let rows = view.reader().root_paint_inventory().unwrap();
    let rectangle = &rows[3];
    assert_eq!(
        rectangle.uuid.as_ref().unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert_eq!(rectangle.native_class.as_ref().unwrap(), &Some(C::Shape));
    assert_eq!(rows[4].uuid.as_ref().unwrap().as_deref(), Some("Exact"));
    assert_eq!(
        rows[4].native_class.as_ref().unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert_eq!(rows[5].native_class.as_ref().unwrap(), &Some(C::Text));
}

#[test]
fn root_paint_inventory_charges_all_root_rows_and_aggregate_repeated_reads() {
    let doc = document("(future_extension(uuid A))(future_extension(uuid B))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_rows: 4,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader().root_paint_inventory().unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let doc = document("(future_extension(uuid A))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_rows: 4,
            ..Default::default()
        })
        .unwrap();
    let mut reader = view.reader();
    assert_eq!(reader.root_paint_inventory().unwrap().len(), 4);
    assert_eq!(
        reader.root_paint_inventory().unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let doc = document("(polyline(uuid P)(pts(xy 0 0)(xy 1 1)))");
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_points: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader().root_paint_inventory().unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
}

fn table_handle<'a>(
    view: &SchematicDocumentationSourceView<'a>,
    ordinal: usize,
) -> SchematicDocumentationTableSource<'a> {
    view.reader()
        .record(selector(SchematicDocumentationKind::Table, ordinal))
        .unwrap()
        .unwrap()
        .table
        .unwrap()
}

#[test]
fn table_structure_and_native_cell_frame_do_not_infer_normalization_from_dimensions() {
    let doc = document(
        r#"(table(uuid Table)(column_count 1)(column_widths 50)(row_heights 60)
        (cells(table_cell "Stored"(uuid " Exact ")(at 3 4 0)(size 8 9)(margins 1 2 3 4))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let table = read.table_structure(&table_handle(&view, 0)).unwrap();
    assert_eq!(table.uuid.unwrap().as_deref(), Some("Table"));
    assert_eq!(table.column_count.unwrap(), Some(1));
    assert_eq!(table.column_widths.unwrap().unwrap()[0].iu, 500000);
    assert_eq!(table.row_heights.unwrap().unwrap()[0].iu, 600000);
    let cells = table.cells.unwrap();
    assert_eq!(cells.len(), 1);
    let cell = read.table_cell(&cells[0]).unwrap();
    assert_eq!(cell.uuid.unwrap().as_deref(), Some(" Exact "));
    assert_eq!(cell.text.unwrap(), "Stored");
    assert_eq!(
        cell.span.unwrap(),
        SchematicDocumentationTableSpan {
            columns: 1,
            rows: 1,
            used_constructor_default: true,
            native_plot_suppressed: false
        }
    );
    let frame = cell.frame.unwrap();
    assert_eq!((frame.start.at.x_iu, frame.start.at.y_iu), (30000, 40000));
    assert_eq!((frame.end.at.x_iu, frame.end.at.y_iu), (110000, 130000));
    assert_eq!(
        frame.margins.unwrap().values_iu,
        [10000, 20000, 30000, 40000]
    );
    assert_eq!(
        doc.source()[cell.form.source_range.clone()],
        *cell.form.source
    );
}

#[test]
fn table_cells_keep_original_scoped_keys_spans_and_independent_bad_paint() {
    let doc = document(
        r#"(table(uuid T)(column_count 2)(cells
        (table_cell "Master"(uuid Same)(span 2 1)(at 1 2 0)(size 3 4)(margins 0 0 0 0)(effects(font(size "1" 1))))
        (table_cell "Placeholder"(uuid Same)(span 0 1)(at 4 2 0)(size 3 4))))
        (table(uuid T2)(column_count 1)(cells(table_cell "Other table"(uuid Same)(at 8 9 0)(size 3 4))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let first = read
        .table_structure(&table_handle(&view, 0))
        .unwrap()
        .cells
        .unwrap();
    let second = read
        .table_structure(&table_handle(&view, 1))
        .unwrap()
        .cells
        .unwrap();
    assert_ne!(first[0].selector(), second[0].selector());
    assert_eq!(first[1].selector().ordinal, 1);
    let master = read.table_cell(&first[0]).unwrap();
    assert_eq!(master.uuid.unwrap().as_deref(), Some("Same"));
    assert_eq!(master.span.unwrap().columns, 2);
    let frame = master.frame.unwrap();
    assert_eq!(
        frame.effects.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert_eq!(frame.margins.unwrap().values_iu, [0; 4]);
    assert!(
        !read
            .table_cell(&first[0])
            .unwrap()
            .span
            .unwrap()
            .native_plot_suppressed
    );
    assert!(
        read.table_cell(&first[1])
            .unwrap()
            .span
            .unwrap()
            .native_plot_suppressed
    );
    assert_eq!(
        read.table_cell(&second[0])
            .unwrap()
            .uuid
            .unwrap()
            .as_deref(),
        Some("Same")
    );
}

#[test]
#[allow(
    clippy::cognitive_complexity,
    reason = "integration test verifies local table-structure refusal without dropping cells or border flags"
)]
fn table_structure_facets_refuse_locally_without_losing_cells_or_border_flags() {
    let doc = document(
        r#"(table(uuid T)(column_count 0)(column_widths "3")
        (border(external yes)(header no)(stroke(width bad)))
        (separators(rows no)(cols "yes")(stroke(width 0.1)(type dot)))
        (cells(table_cell "Good"(uuid Good)(at 1 2 0)(size 3 4))
        (table_cell "Bad span"(uuid BadSpan)(span bad 1)(at 1 2 0)(size 3 4))
        (future_cell(uuid Unknown))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let table = read.table_structure(&table_handle(&view, 0)).unwrap();
    assert_eq!(table.column_count.unwrap(), Some(0));
    assert_eq!(
        table.column_widths.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    let border = table.border.unwrap().unwrap();
    assert_eq!(border.external.unwrap(), Some(true));
    assert_eq!(border.header.unwrap(), Some(false));
    assert_eq!(
        border.stroke.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    let separators = table.separators.unwrap().unwrap();
    assert_eq!(separators.rows.unwrap(), Some(false));
    assert_eq!(
        separators.columns.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert!(separators.stroke.unwrap().is_some());
    let cells = table.cells.unwrap();
    assert_eq!(cells.len(), 3);
    assert!(read.table_cell(&cells[0]).unwrap().frame.is_ok());
    let bad = read.table_cell(&cells[1]).unwrap();
    assert_eq!(bad.span.unwrap_err().kind, SourceBundleErrorKind::Schematic);
    assert!(bad.frame.is_ok());
    let unknown = read.table_cell(&cells[2]).unwrap();
    assert_eq!(unknown.uuid.unwrap().as_deref(), Some("Unknown"));
    assert_eq!(
        unknown.frame.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    assert_eq!(
        unknown.text.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
}

#[test]
fn absent_table_dimensions_and_empty_cell_inventory_never_synthesize_a_grid() {
    let doc = document(
        r#"(table(uuid Empty)(column_count -2)(cells))
        (table(uuid Sparse)(cells(table_cell "Constructor"(uuid C)(size 3 4))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let empty = read.table_structure(&table_handle(&view, 0)).unwrap();
    assert_eq!(empty.column_count.unwrap(), Some(-2));
    assert!(empty.column_widths.unwrap().is_none());
    assert_eq!(
        empty.cells.unwrap_err().kind,
        SourceBundleErrorKind::Schematic
    );
    let sparse = read.table_structure(&table_handle(&view, 1)).unwrap();
    assert!(sparse.column_count.unwrap().is_none());
    assert!(sparse.row_heights.unwrap().is_none());
    let cell = read.table_cell(&sparse.cells.unwrap()[0]).unwrap();
    let frame = cell.frame.unwrap();
    assert!(frame.used_default_position);
    assert_eq!(frame.margins.unwrap().values_iu, [9525; 4]);
}

#[test]
fn table_cell_and_dimension_limits_precede_vectors_and_remain_aggregate() {
    let doc = document(r#"(table(cells(table_cell "A"(size 3 4))(future_cell(uuid B))))"#);
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_table_cells_per_table: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader()
            .table_structure(&table_handle(&view, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let doc =
        document(r#"(table(column_widths 1)(row_heights 2)(cells(table_cell "A"(size 3 4))))"#);
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_table_total_cells: 1,
            max_table_dimension_values: 4,
            ..Default::default()
        })
        .unwrap();
    let handle = table_handle(&view, 0);
    let mut read = view.reader();
    assert_eq!(
        read.table_structure(&handle).unwrap().cells.unwrap().len(),
        1
    );
    assert_eq!(
        read.table_structure(&handle).unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_table_dimension_values: 1,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader()
            .table_structure(&table_handle(&view, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let malformed =
        document(r#"(table(column_widths(nested bad))(cells(table_cell "A"(size 3 4))))"#);
    let view = malformed
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_table_dimension_values: 0,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader()
            .table_structure(&table_handle(&view, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
}

#[test]
fn table_and_cell_handles_refuse_foreign_source_allocations_with_the_same_content() {
    let rows = r#"(table(uuid T)(cells(table_cell "A"(uuid C)(size 3 4))))"#;
    let doc = document(rows);
    let other = document(rows);
    let view = doc.documentation_sources(Default::default()).unwrap();
    let other_view = other.documentation_sources(Default::default()).unwrap();
    let handle = table_handle(&view, 0);
    let cells = view
        .reader()
        .table_structure(&handle)
        .unwrap()
        .cells
        .unwrap();
    assert_eq!(
        other_view
            .reader()
            .table_structure(&handle)
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::Contract
    );
    assert_eq!(
        other_view.reader().table_cell(&cells[0]).unwrap_err().kind,
        SourceBundleErrorKind::Contract
    );
}

fn grid_cells(spans: [(i32, i32); 4]) -> String {
    spans.iter().enumerate().map(|(index,(columns,rows))|format!("(table_cell \"C{index}\"(uuid C{index})(at {} {} 0)(size 10 10)(span {columns} {rows}))",(index%2)*10,(index/2)*10)).collect()
}

#[test]
fn native_table_borders_use_stored_cell_bounds_and_explicit_stroke_width_provenance() {
    use SchematicDocumentationTableBorderKind as K;
    for (paint, width, constructor, parser_default) in [
        ("", 1524, true, false),
        ("(border(stroke(type solid)))", 1524, false, true),
        ("(border(stroke(width 0)))", 0, false, false),
    ] {
        let doc = document(&format!(
            r#"(table(uuid T)(column_count 1)(column_widths 100)(row_heights 200){paint}
            (cells(table_cell "C"(at 3 4 0)(size 8 9)(stroke(width 0.2)))))"#
        ));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let borders = view
            .reader()
            .table_border_geometry(&table_handle(&view, 0))
            .unwrap();
        assert_eq!((borders.columns, borders.rows), (1, 1));
        assert_eq!(borders.border_stroke.raw_width.iu, width);
        assert_eq!(borders.border_stroke.used_constructor_width, constructor);
        assert_eq!(
            borders.border_stroke.used_parser_default_width,
            parser_default
        );
        assert_eq!(borders.segments.len(), 4);
        let top = borders.segments[0];
        assert_eq!(top.kind, K::ExternalTop);
        assert_eq!(
            top.from,
            kicad_monkey_core::SchematicPoint {
                x_iu: 29000,
                y_iu: 39000
            }
        );
        assert_eq!(
            top.to,
            kicad_monkey_core::SchematicPoint {
                x_iu: 111000,
                y_iu: 39000
            }
        );
        assert!(
            borders
                .segments
                .iter()
                .enumerate()
                .all(|(index, segment)| segment.callback_ordinal == index)
        );
    }
}

#[test]
fn native_table_header_and_axis_specific_span_rules_preserve_callback_order() {
    use SchematicDocumentationTableBorderKind as K;
    use SchematicDocumentationTableStrokeClass as S;
    let cells = grid_cells([(1, 1); 4]);
    let doc = document(&format!("(table(column_count 2)(cells{cells}))"));
    let view = doc.documentation_sources(Default::default()).unwrap();
    let borders = view
        .reader()
        .table_border_geometry(&table_handle(&view, 0))
        .unwrap();
    assert_eq!(
        borders
            .segments
            .iter()
            .map(|segment| segment.kind)
            .collect::<Vec<_>>(),
        [
            K::Vertical { row: 0, column: 0 },
            K::Vertical { row: 1, column: 0 },
            K::Horizontal { row: 0, column: 0 },
            K::Horizontal { row: 0, column: 1 },
            K::ExternalTop,
            K::ExternalRight,
            K::ExternalBottom,
            K::ExternalLeft
        ]
    );
    assert_eq!(borders.segments[0].stroke, S::Border);
    assert_eq!(borders.segments[1].stroke, S::Separator);
    let doc = document(&format!(
        "(table(column_count 2)(border(external no)(header yes))(separators(rows no)(cols no))(cells{cells}))"
    ));
    let view = doc.documentation_sources(Default::default()).unwrap();
    let header = view
        .reader()
        .table_border_geometry(&table_handle(&view, 0))
        .unwrap();
    assert_eq!(header.segments.len(), 3);
    assert!(
        header
            .segments
            .iter()
            .all(|segment| segment.stroke == S::Border)
    );
    assert_eq!(header.segments[0].kind, K::Vertical { row: 0, column: 0 });
    let doc = document(&format!(
        "(table(column_count 2)(cells{}))",
        grid_cells([(0, 1), (1, 1), (1, 1), (1, 1)])
    ));
    let view = doc.documentation_sources(Default::default()).unwrap();
    let mut read = view.reader();
    let handle = table_handle(&view, 0);
    let cells = read.table_structure(&handle).unwrap().cells.unwrap();
    assert!(
        read.table_cell(&cells[0])
            .unwrap()
            .span
            .unwrap()
            .native_plot_suppressed
    );
    let borders = read.table_border_geometry(&handle).unwrap();
    assert!(
        borders
            .segments
            .iter()
            .any(|segment| segment.kind == K::Horizontal { row: 0, column: 0 })
    );
    assert!(
        !borders
            .segments
            .iter()
            .any(|segment| segment.kind == K::Vertical { row: 0, column: 0 })
    );
    let doc = document(&format!(
        "(table(column_count 2)(cells{}))",
        grid_cells([(2, 2), (0, 0), (0, 0), (0, 0)])
    ));
    let view = doc.documentation_sources(Default::default()).unwrap();
    let merged = view
        .reader()
        .table_border_geometry(&table_handle(&view, 0))
        .unwrap();
    assert_eq!(merged.segments.len(), 4);
    assert!(
        merged
            .segments
            .iter()
            .all(|segment| !matches!(segment.kind, K::Horizontal { .. } | K::Vertical { .. }))
    );
}

#[test]
fn native_table_corners_use_first_cardinal_angle_and_integer_half_width_for_every_cell() {
    use SchematicDocumentationTableBorderKind as K;
    let doc = document(
        r#"(table(column_count 2)(cells
        (table_cell "Reversed"(at 3 4 450)(end 1 2)(stroke(width 0.0003)))
        (table_cell "Other angle"(at 5 6 13)(size 2 2))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let borders = view
        .reader()
        .table_border_geometry(&table_handle(&view, 0))
        .unwrap();
    assert_eq!(borders.first_cell_angle_degrees, 90.);
    assert!(borders.normalized);
    assert_eq!(borders.segments[0].kind, K::Vertical { row: 0, column: 0 });
    assert_eq!(
        borders.segments[0].from,
        kicad_monkey_core::SchematicPoint {
            x_iu: 9999,
            y_iu: 19999
        }
    );
    assert_eq!(
        borders.segments[0].to,
        kicad_monkey_core::SchematicPoint {
            x_iu: 30001,
            y_iu: 19999
        }
    );
    let top = borders
        .segments
        .iter()
        .find(|segment| segment.kind == K::ExternalTop)
        .unwrap();
    assert_eq!(
        top.from,
        kicad_monkey_core::SchematicPoint {
            x_iu: 9999,
            y_iu: 40001
        }
    );
    assert_eq!(
        top.to,
        kicad_monkey_core::SchematicPoint {
            x_iu: 50000,
            y_iu: 60000
        }
    );
    assert_eq!(top.to_cell.ordinal, 1);
}

#[test]
fn negative_table_border_width_suppresses_external_only_and_callbacks_do_not_deduplicate() {
    use SchematicDocumentationTableBorderKind as K;
    let doc = document(&format!(
        "(table(column_count 2)(border(stroke(width -0.1)))(separators(rows no)(cols no))(cells{}))",
        grid_cells([(1, 1); 4])
    ));
    let view = doc.documentation_sources(Default::default()).unwrap();
    let borders = view
        .reader()
        .table_border_geometry(&table_handle(&view, 0))
        .unwrap();
    assert_eq!(borders.border_stroke.raw_width.iu, -1000);
    assert_eq!(borders.segments.len(), 3);
    assert!(
        borders
            .segments
            .iter()
            .all(|segment| matches!(segment.kind, K::Vertical { .. } | K::Horizontal { .. }))
    );
    let doc = document(r#"(table(column_count 1)(cells(table_cell "Point"(at 1 2 0)(size 0 0))))"#);
    let view = doc.documentation_sources(Default::default()).unwrap();
    let callbacks = view
        .reader()
        .table_border_geometry(&table_handle(&view, 0))
        .unwrap();
    assert_eq!(callbacks.segments.len(), 4);
    assert!(
        callbacks
            .segments
            .iter()
            .all(|segment| segment.from == segment.to)
    );
    assert!(
        callbacks
            .segments
            .iter()
            .all(|segment| segment.from == callbacks.segments[0].from)
    );
}

#[test]
fn unsupported_table_border_profiles_preserve_independent_readable_cell_facts() {
    for (count, cells) in [
        ("", r#"(table_cell "C"(uuid C)(size 3 4))"#.to_owned()),
        (
            "(column_count 0)",
            r#"(table_cell "C"(uuid C)(size 3 4))"#.to_owned(),
        ),
        (
            "(column_count 2)",
            r#"(table_cell "C"(uuid C)(size 3 4))"#.to_owned(),
        ),
        (
            "(column_count 1)",
            r#"(table_cell "C"(uuid C)(size 3 4)(span 2 1))"#.to_owned(),
        ),
        (
            "(column_count 1)",
            r#"(table_cell "C"(uuid C)(at 1 2 13)(size 3 4))"#.to_owned(),
        ),
        (
            "(column_count 1)",
            r#"(table_cell "C"(uuid C)(at 150000 1 0)(size 1 1)(stroke(width 1000000000)))"#
                .to_owned(),
        ),
    ] {
        let doc = document(&format!("(table{count}(cells{cells}))"));
        let view = doc.documentation_sources(Default::default()).unwrap();
        let handle = table_handle(&view, 0);
        let mut read = view.reader();
        assert_eq!(
            read.table_border_geometry(&handle).unwrap_err().kind,
            SourceBundleErrorKind::Schematic
        );
        let cells = read.table_structure(&handle).unwrap().cells.unwrap();
        let cell = read.table_cell(&cells[0]).unwrap();
        assert_eq!(cell.uuid.unwrap().as_deref(), Some("C"));
        assert!(cell.frame.is_ok());
    }
}

#[test]
fn table_border_output_and_angle_limits_are_aggregate_and_foreign_handles_stay_contract_errors() {
    let doc = document(r#"(table(column_count 1)(cells(table_cell "C"(at 1 2 360)(size 3 4))))"#);
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_table_border_segments: 3,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        view.reader()
            .table_border_geometry(&table_handle(&view, 0))
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_table_border_segments: 4,
            ..Default::default()
        })
        .unwrap();
    let mut read = view.reader();
    let handle = table_handle(&view, 0);
    assert_eq!(
        read.table_border_geometry(&handle).unwrap().segments.len(),
        4
    );
    assert_eq!(
        read.table_border_geometry(&handle).unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_native_angle_steps: 1,
            ..Default::default()
        })
        .unwrap();
    let mut read = view.reader();
    let handle = table_handle(&view, 0);
    assert_eq!(
        read.table_border_geometry(&handle)
            .unwrap()
            .first_cell_angle_degrees,
        0.
    );
    assert_eq!(
        read.table_border_geometry(&handle).unwrap_err().kind,
        SourceBundleErrorKind::ResourceLimit
    );
    let other = document(r#"(table(column_count 1)(cells(table_cell "C"(at 1 2 360)(size 3 4))))"#);
    let other_view = other.documentation_sources(Default::default()).unwrap();
    assert_eq!(
        other_view
            .reader()
            .table_border_geometry(&handle)
            .unwrap_err()
            .kind,
        SourceBundleErrorKind::Contract
    );
    let doc = document(
        r#"(table(column_count 1)(border(external no)(header no))(separators(rows no)(cols no))(cells(table_cell "C"(size 3 4))))"#,
    );
    let view = doc
        .documentation_sources(SchematicDocumentationSourceLimits {
            max_table_border_segments: 0,
            ..Default::default()
        })
        .unwrap();
    assert!(
        view.reader()
            .table_border_geometry(&table_handle(&view, 0))
            .unwrap()
            .segments
            .is_empty()
    );
}

#[test]
fn native_table_border_sizes_retain_extended_widths_between_defined_int32_endpoints() {
    let doc = document(
        r#"(table(column_count 1)(cells(table_cell "Wide"(at -150000 -150000 0)(end 150000 150000))))"#,
    );
    let view = doc.documentation_sources(Default::default()).unwrap();
    let borders = view
        .reader()
        .table_border_geometry(&table_handle(&view, 0))
        .unwrap();
    assert_eq!(borders.segments.len(), 4);
    assert_eq!(
        borders.segments[0].from,
        kicad_monkey_core::SchematicPoint {
            x_iu: -1_500_000_000,
            y_iu: -1_500_000_000
        }
    );
    assert_eq!(
        borders.segments[0].to,
        kicad_monkey_core::SchematicPoint {
            x_iu: 1_500_000_000,
            y_iu: -1_500_000_000
        }
    );
    assert!(borders.segments[0].to.x_iu - borders.segments[0].from.x_iu > i64::from(i32::MAX));
}
