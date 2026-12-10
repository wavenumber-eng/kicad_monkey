use kicad_monkey_core::library_edits::{
    EmbeddedModelEdits, FootprintArtwork, FootprintEdits, FootprintFieldText,
    FootprintFieldTextKind, KeptEmbeddedModel, PropertyFont, SymbolLibraryEdits,
    append_footprint_artwork, edit_footprint, edit_footprint_embedded_models, edit_symbol_library,
    normalize_nonpositive_direct_pad_sizes, remove_footprint_layer_forms,
};
use kicad_monkey_core::sexpr::{ErrorKind, Sexp, parse};
use kicad_monkey_core::sexpr_projection::{Selector, scan_form_spans};
use kicad_monkey_core::{
    AuthoredFootprintText, AuthoredGraphic, AuthoredGraphicGeometry, AuthoredPoint,
    AuthoredTextEffects, FootprintLimits, FootprintView, PcbAuthoringLimits,
};

const MAX: usize = 1_000_000;

fn named_forms(source: &str, name: &str) -> Vec<Sexp> {
    scan_form_spans(source, &Selector::default())
        .unwrap()
        .iter()
        .filter(|span| span.head.as_deref() == Some(name))
        .map(|span| parse(span.text(source).unwrap()).unwrap())
        .collect()
}

#[test]
fn pad_repair_is_direct_first_size_only_and_preserves_unknown_source_bytes() {
    let source = r#"# retained comment
(footprint "Pads"
  (unknown  1.2000 (size -3 -4))
  (pad "1" smd rect (size 0 2) (size 8 9) (padstack (layer "F.Cu" (size 0 -5))))
  (pad "2" smd rect (size 3 -1))
  (pad "3" smd rect (size 4 5))
  (pad "4" smd rect (padstack (layer "B.Cu" (size 0 0)))))"#;
    let edit = normalize_nonpositive_direct_pad_sizes(source, [0.001, 0.001], MAX).unwrap();
    assert_eq!(edit.changed_forms, 2);
    assert!(edit.source.contains("# retained comment"));
    assert!(edit.source.contains("(unknown  1.2000 (size -3 -4))"));
    assert!(
        edit.source
            .contains("(size 8 9) (padstack (layer \"F.Cu\" (size 0 -5)))")
    );
    assert!(edit.source.contains("(pad \"3\" smd rect (size 4 5))"));
    assert!(
        edit.source
            .contains("(padstack (layer \"B.Cu\" (size 0 0)))")
    );
    assert_eq!(edit.source.matches("(size 0.001 0.001)").count(), 2);
    assert_eq!(
        normalize_nonpositive_direct_pad_sizes(&edit.source, [0.001, 0.001], MAX)
            .unwrap()
            .changed_forms,
        0
    );
}

#[test]
fn pad_repair_rejects_malformed_axis_and_invalid_replacements_without_output() {
    for size in ["(size 0)", "(size unknown 1)", "(size 1 nan)"] {
        let source = format!("(footprint X (pad 1 smd rect {size}))");
        assert!(normalize_nonpositive_direct_pad_sizes(&source, [0.001, 0.001], MAX).is_err());
    }
    for dimensions in [[0.0, 1.0], [1.0, f64::INFINITY], [-1.0, 1.0]] {
        assert!(normalize_nonpositive_direct_pad_sizes("(footprint X)", dimensions, MAX).is_err());
    }
}

#[test]
fn complete_symbol_library_edits_retain_unknown_geometry_and_effect_children() {
    let source = r#"# library comment
(kicad_symbol_lib
 (version 20231120)
 (symbol "First"
  (property "Reference" "U" (effects (font (size 1 1) (italic yes)) (justify left)))
  (property "Value" "One" (effects (font (size 1 1))))
  (property "Vendor" "Acme")
  (symbol "First_1_1" (pin input line (name "A") (number "1")))
  (unknown  3.000 (vendor "kept")))
 (symbol "Second"
  (property "Reference" "J")
  (property "Value" "Two" (effects (font (size 2 2)) (hide yes)))
  (property "Vendor" "Other")))"#;
    let fonts = [PropertyFont {
        property_name: "Reference",
        face: "Chosen Face",
        size_mm: [2.5, 3.0],
        bold: true,
    }];
    let edits = SymbolLibraryEdits {
        retain_properties: Some(&["Reference", "Value"]),
        clear_property_values: &["Value"],
        property_fonts: &fonts,
    };
    let edit = edit_symbol_library(source, &edits, MAX).unwrap();
    assert_eq!(edit.changed_forms, 5);
    assert_eq!(named_forms(&edit.source, "property").len(), 4);
    assert!(edit.source.contains("(unknown  3.000 (vendor \"kept\"))"));
    assert!(
        edit.source
            .contains("(symbol \"First_1_1\" (pin input line (name \"A\") (number \"1\")))")
    );
    assert!(edit.source.contains("(justify left)"));
    assert!(edit.source.contains("(hide yes)"));
    assert!(edit.source.contains("(property \"Reference\" \"J\")"));
    assert_eq!(
        edit_symbol_library(&edit.source, &edits, MAX)
            .unwrap()
            .changed_forms,
        0
    );
    let references = named_forms(&edit.source, "property");
    assert_eq!(references[0], parse(r#"(property "Reference" "U" (effects (font (face "Chosen Face") (size 2.5 3) (bold yes)) (justify left)))"#).unwrap());
}

#[test]
fn symbol_edits_are_exact_named_and_empty_defaults_do_not_reformat() {
    let source =
        r#"(kicad_symbol_lib (symbol X (property " Reference " "custom") (property "Value" "X")))"#;
    assert_eq!(
        edit_symbol_library(source, &SymbolLibraryEdits::default(), MAX)
            .unwrap()
            .source,
        source
    );
    let edit = edit_symbol_library(
        source,
        &SymbolLibraryEdits {
            retain_properties: Some(&["Reference", "Value"]),
            ..Default::default()
        },
        MAX,
    )
    .unwrap();
    assert!(!edit.source.contains("custom"));
    assert!(edit.source.contains("(property \"Value\" \"X\")"));
}

#[test]
fn footprint_edits_apply_only_requested_artwork_properties_attrs_and_fonts() {
    let source = r#"(footprint "FP"
 (attr smd dnp exclude_from_bom (extension dnp))
 (attr exclude_from_pos_files)
 (property "Reference" "REF**" (layer "F.Fab") (effects (font (size 1 1) (thickness 0.12)) (justify left)))
 (property "Vendor" "Acme")
 (fp_text user "kept" (layer "F.SilkS"))
 (fp_line (start 0 0) (end 1 1) (layer "F.Fab"))
 (fp_line (start 0 0) (end 1 2) (layer "B.SilkS"))
 (extension  (layer "F.Fab") (value  1.000))
 (pad "1" smd rect (size 1 1) (layers "F.Cu" "F.Paste" "F.Mask")))"#;
    let edits = FootprintEdits {
        retain_properties: Some(&["Reference", "Value"]),
        remove_attribute_tokens: &["dnp", "exclude_from_bom", "exclude_from_pos_files"],
        remove_graphic_layers: &["F.Fab", "B.Fab"],
        text_face: Some("Application Font"),
    };
    let edit = edit_footprint(source, &edits, MAX).unwrap();
    assert_eq!(edit.changed_forms, 6);
    assert_eq!(
        named_forms(&edit.source, "attr"),
        vec![parse("(attr smd (extension dnp))").unwrap()]
    );
    assert!(!edit.source.contains("exclude_from_pos_files"));
    assert!(!edit.source.contains("Acme"));
    assert_eq!(named_forms(&edit.source, "fp_line").len(), 1);
    assert!(
        edit.source
            .contains("(extension  (layer \"F.Fab\") (value  1.000))")
    );
    assert!(edit.source.contains("(thickness 0.12)"));
    assert!(edit.source.contains("(justify left)"));
    assert_eq!(named_forms(&edit.source, "face").len(), 2);
    assert!(
        edit.source
            .contains("(pad \"1\" smd rect (size 1 1) (layers \"F.Cu\" \"F.Paste\" \"F.Mask\"))")
    );
    assert_eq!(
        edit_footprint(&edit.source, &edits, MAX)
            .unwrap()
            .changed_forms,
        0
    );
}

#[test]
fn explicit_layer_removal_covers_properties_and_unknown_heads_only_on_selected_layers() {
    let source = r#"(footprint FP
 (property "Reference" "REF**" (layer "F.Fab"))
 (property "Value" "kept value" (layer "F.SilkS"))
 (fp_line (layer "B.Fab") (start 0 0) (end 1 1))
 (extension (layer "User.1") (unknown  1.000))
 (extension (layer "UserOther") (unknown  2.000))
 (extension (layer "Eco2.User") (unknown  3.000))
 (extension (layer "Other.User") (unknown  4.000))
 (pad 1 smd rect (size 1 1) (layers "F.Cu" "F.Mask"))
 (embedded_files (file (name "payload.STEP") (type model) (data |retained|))))"#;
    let edit =
        remove_footprint_layer_forms(source, &["F.Fab", "B.Fab", "Eco2.User"], &["User"], MAX)
            .unwrap();
    assert_eq!(edit.changed_forms, 5);
    assert!(
        edit.source
            .contains("(property \"Value\" \"kept value\" (layer \"F.SilkS\"))")
    );
    assert!(
        edit.source
            .contains("(extension (layer \"Other.User\") (unknown  4.000))")
    );
    assert!(edit.source.contains("(data |retained|)"));
    assert_eq!(named_forms(&edit.source, "pad").len(), 1);
    assert_eq!(
        remove_footprint_layer_forms(
            &edit.source,
            &["F.Fab", "B.Fab", "Eco2.User"],
            &["User"],
            MAX
        )
        .unwrap()
        .changed_forms,
        0
    );
}

const MODELS: &str = r#"(footprint "FP"
 (model "kicad-embed://old.STEP" (offset  (xyz 1.0000 2 3)) (rotate (xyz 4 5 6)))
 (model "kicad-embed://unsupported.x_t" (offset (xyz 0 0 0)))
 (model "external.step" (scale  (xyz 1 1 1)))
 (embedded_files
  (file (name "old.STEP") (type model) (checksum "literal-checksum") (data  |unchanged-payload|) (extension kept))
  (file (name "unsupported.x_t") (type model) (data |unsupported-payload|))
  (file (name "Font.ttf") (type font) (data |font-payload|))
  (file (name "note.txt") (type other) (extension  "keep me")))
 (extension (name "not a file") (data  literal)))"#;

#[test]
fn explicit_model_edits_preserve_resource_payloads_transforms_and_other_files() {
    let edit = edit_footprint_embedded_models(
        MODELS,
        &EmbeddedModelEdits {
            renamed_pair: Some(KeptEmbeddedModel {
                model_index: 0,
                embedded_file_index: 0,
                original_model_uri: "kicad-embed://old.STEP",
                original_file_name: "old.STEP",
                target_name: "FP.STEP",
            }),
            remove_model_indices: &[1],
            remove_embedded_file_indices: &[1],
        },
        MAX,
    )
    .unwrap();
    assert_eq!(edit.changed_forms, 4);
    assert!(edit.source.contains("kicad-embed://FP.STEP"));
    assert!(edit.source.contains("(name \"FP.STEP\")"));
    assert!(!edit.source.contains("unsupported"));
    for literal in [
        "(offset  (xyz 1.0000 2 3)) (rotate (xyz 4 5 6))",
        "(checksum \"literal-checksum\") (data  |unchanged-payload|) (extension kept)",
        "(model \"external.step\" (scale  (xyz 1 1 1)))",
        "(file (name \"Font.ttf\") (type font) (data |font-payload|))",
        "(file (name \"note.txt\") (type other) (extension  \"keep me\"))",
        "(extension (name \"not a file\") (data  literal))",
    ] {
        assert!(edit.source.contains(literal), "missing literal: {literal}");
    }
    let renamed_only = EmbeddedModelEdits {
        renamed_pair: Some(KeptEmbeddedModel {
            model_index: 0,
            embedded_file_index: 0,
            original_model_uri: "kicad-embed://FP.STEP",
            original_file_name: "FP.STEP",
            target_name: "FP.STEP",
        }),
        ..Default::default()
    };
    assert_eq!(
        edit_footprint_embedded_models(&edit.source, &renamed_only, MAX)
            .unwrap()
            .changed_forms,
        0
    );
}

#[test]
fn model_edits_do_not_infer_removals_and_can_explicitly_remove_external_refs() {
    assert_eq!(
        edit_footprint_embedded_models(MODELS, &EmbeddedModelEdits::default(), MAX)
            .unwrap()
            .source,
        MODELS
    );
    let edit = edit_footprint_embedded_models(
        MODELS,
        &EmbeddedModelEdits {
            remove_model_indices: &[2],
            ..Default::default()
        },
        MAX,
    )
    .unwrap();
    assert!(!edit.source.contains("external.step"));
    assert!(edit.source.contains("unsupported.x_t"));
    assert!(edit.source.contains("Font.ttf"));
}

#[test]
fn unavailable_conflicting_or_nonembedded_selection_refuses_without_output() {
    for edits in [
        EmbeddedModelEdits {
            remove_model_indices: &[3],
            ..Default::default()
        },
        EmbeddedModelEdits {
            remove_embedded_file_indices: &[4],
            ..Default::default()
        },
        EmbeddedModelEdits {
            renamed_pair: Some(KeptEmbeddedModel {
                model_index: 0,
                embedded_file_index: 0,
                original_model_uri: "kicad-embed://old.STEP",
                original_file_name: "old.STEP",
                target_name: "FP.STEP",
            }),
            remove_model_indices: &[0],
            ..Default::default()
        },
        EmbeddedModelEdits {
            renamed_pair: Some(KeptEmbeddedModel {
                model_index: 2,
                embedded_file_index: 0,
                original_model_uri: "external.step",
                original_file_name: "old.STEP",
                target_name: "FP.STEP",
            }),
            ..Default::default()
        },
        EmbeddedModelEdits {
            renamed_pair: Some(KeptEmbeddedModel {
                model_index: 0,
                embedded_file_index: 2,
                original_model_uri: "kicad-embed://old.STEP",
                original_file_name: "old.STEP",
                target_name: "FP.STEP",
            }),
            ..Default::default()
        },
        EmbeddedModelEdits {
            renamed_pair: Some(KeptEmbeddedModel {
                model_index: 0,
                embedded_file_index: 0,
                original_model_uri: "kicad-embed://old.STEP",
                original_file_name: "old.STEP",
                target_name: "Font.ttf",
            }),
            ..Default::default()
        },
    ] {
        assert!(edit_footprint_embedded_models(MODELS, &edits, MAX).is_err());
    }
}

#[test]
fn caller_selected_casefold_pair_is_accepted_with_exact_original_receipts() {
    let source = r#"(footprint FP
 (model "kicad-embed://generic.step" (offset (xyz  1.000 2 3)))
 (embedded_files (file (name "GENERIC.STEP") (type model) (data |unchanged|))))"#;
    let edit = edit_footprint_embedded_models(
        source,
        &EmbeddedModelEdits {
            renamed_pair: Some(KeptEmbeddedModel {
                model_index: 0,
                embedded_file_index: 0,
                original_model_uri: "kicad-embed://generic.step",
                original_file_name: "GENERIC.STEP",
                target_name: "FP.STEP",
            }),
            ..Default::default()
        },
        MAX,
    )
    .unwrap();
    assert_eq!(edit.changed_forms, 2);
    assert!(edit.source.contains("kicad-embed://FP.STEP"));
    assert!(edit.source.contains("(name \"FP.STEP\")"));
    assert!(edit.source.contains("(offset (xyz  1.000 2 3))"));
    assert!(edit.source.contains("(data |unchanged|)"));
}

#[test]
fn stale_model_or_file_original_receipts_are_refused_without_casefolding() {
    for (uri, name) in [
        ("kicad-embed://OLD.STEP", "old.STEP"),
        ("kicad-embed://old.STEP", "OLD.STEP"),
    ] {
        let edits = EmbeddedModelEdits {
            renamed_pair: Some(KeptEmbeddedModel {
                model_index: 0,
                embedded_file_index: 0,
                original_model_uri: uri,
                original_file_name: name,
                target_name: "FP.STEP",
            }),
            ..Default::default()
        };
        assert!(edit_footprint_embedded_models(MODELS, &edits, MAX).is_err());
    }
}

fn line(uuid: &str) -> AuthoredGraphic {
    AuthoredGraphic {
        geometry: AuthoredGraphicGeometry::Line {
            start: AuthoredPoint {
                x_mm: 0.0,
                y_mm: 0.0,
            },
            end: AuthoredPoint {
                x_mm: 1.0,
                y_mm: 2.0,
            },
        },
        layer: "F.Fab".into(),
        net: None,
        locked: false,
        stroke_width_mm: 0.12,
        stroke_kind: "default".into(),
        fill: None,
        start_ending: None,
        end_ending: None,
        uuid: uuid.into(),
        custom_properties: Default::default(),
    }
}

#[test]
fn typed_artwork_append_preserves_existing_source_and_rejects_duplicate_identity() {
    let source = "# original\n(footprint FP (extension  1.0000))\n# trailing\n";
    let graphics = [line("aaaaaaaa-0000-0000-0000-000000000001")];
    let artwork = FootprintArtwork {
        graphics: &graphics,
        ..Default::default()
    };
    let edit = append_footprint_artwork(source, &artwork, PcbAuthoringLimits::default()).unwrap();
    assert!(
        edit.source
            .starts_with("# original\n(footprint FP (extension  1.0000)")
    );
    assert!(edit.source.ends_with(")\n# trailing\n"));
    assert_eq!(named_forms(&edit.source, "fp_line").len(), 1);
    assert!(
        append_footprint_artwork(&edit.source, &artwork, PcbAuthoringLimits::default()).is_err()
    );
    let uppercase = edit.source.replace("aaaaaaaa", "AAAAAAAA");
    assert!(append_footprint_artwork(&uppercase, &artwork, PcbAuthoringLimits::default()).is_err());
}

#[test]
fn artwork_append_uses_owner_validation_and_noop_honors_actual_source_limit() {
    let mut invalid = line("aaaaaaaa-0000-0000-0000-000000000001");
    invalid.stroke_width_mm = -1.0;
    assert!(
        append_footprint_artwork(
            "(footprint FP)",
            &FootprintArtwork {
                graphics: &[invalid],
                ..Default::default()
            },
            PcbAuthoringLimits::default()
        )
        .is_err()
    );
    let source = "(footprint FP)";
    let limits = PcbAuthoringLimits {
        max_output_bytes: source.len(),
        ..Default::default()
    };
    assert_eq!(
        append_footprint_artwork(source, &FootprintArtwork::default(), limits)
            .unwrap()
            .source,
        source
    );
}

fn authored_text(uuid: &str, text: &str) -> AuthoredFootprintText {
    AuthoredFootprintText {
        text: text.into(),
        at: AuthoredPoint {
            x_mm: 1.25,
            y_mm: -2.5,
        },
        angle_degrees: 0.0,
        layer: "F.Fab".into(),
        hidden: false,
        unlocked: false,
        knockout: false,
        effects: AuthoredTextEffects {
            size_x_mm: 0.75,
            size_y_mm: 0.5,
            thickness_mm: Some(0.1),
            ..Default::default()
        },
        render_cache: None,
        uuid: uuid.into(),
        custom_properties: Default::default(),
    }
}

#[test]
fn field_text_append_preserves_actual_roles_values_style_and_original_property() {
    let property = r#"(property "Reference" "ACTUAL-R" (at 3 4) (layer "F.SilkS"))"#;
    let source = format!("(footprint FP {property} (extension  1.0000))");
    let user = [authored_text(
        "aaaaaaaa-0000-0000-0000-000000000011",
        "ordinary user",
    )];
    let fields = [
        FootprintFieldText {
            kind: FootprintFieldTextKind::Reference,
            text: authored_text("aaaaaaaa-0000-0000-0000-000000000012", "ACTUAL-R"),
        },
        FootprintFieldText {
            kind: FootprintFieldTextKind::Value,
            text: authored_text("aaaaaaaa-0000-0000-0000-000000000013", ""),
        },
    ];
    let edit = append_footprint_artwork(
        &source,
        &FootprintArtwork {
            texts: &user,
            field_texts: &fields,
            ..Default::default()
        },
        PcbAuthoringLimits::default(),
    )
    .unwrap();
    assert!(edit.source.contains(property));
    assert!(edit.source.contains("(extension  1.0000)"));
    let view = FootprintView::parse(&edit.source, FootprintLimits::default()).unwrap();
    let texts = view.texts().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(
        texts
            .iter()
            .map(|text| (text.kind.as_str(), text.text.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("user", "ordinary user"),
            ("reference", "ACTUAL-R"),
            ("value", "")
        ]
    );
    let reference = &texts[1];
    assert_eq!(
        (reference.at_x, reference.at_y, reference.angle),
        (1.25, -2.5, 0.0)
    );
    assert_eq!(reference.layer, "F.Fab");
    assert!(!reference.hidden && !reference.unlocked && !reference.knockout);
    assert_eq!(
        reference.uuid.as_deref(),
        Some(fields[0].text.uuid.as_str())
    );
    assert!(
        named_forms(&edit.source, "font")
            .contains(&parse("(font (size 0.5 0.75) (thickness 0.1))").unwrap())
    );
    assert_eq!(
        view.properties()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn field_text_uses_common_presentation_validation_and_global_uuid_guards() {
    let field = FootprintFieldText {
        kind: FootprintFieldTextKind::Reference,
        text: authored_text("aaaaaaaa-0000-0000-0000-000000000021", "ACTUAL"),
    };
    let mut invalid = field.clone();
    invalid.text.effects.size_x_mm = 0.0;
    assert!(
        append_footprint_artwork(
            "(footprint FP)",
            &FootprintArtwork {
                field_texts: &[invalid],
                ..Default::default()
            },
            PcbAuthoringLimits::default()
        )
        .is_err()
    );
    // Hidden field text is valid source: it is written hidden.
    let mut hidden = field.clone();
    hidden.text.hidden = true;
    let written_hidden = append_footprint_artwork(
        "(footprint FP)",
        &FootprintArtwork {
            field_texts: &[hidden],
            ..Default::default()
        },
        PcbAuthoringLimits::default(),
    )
    .unwrap();
    assert!(
        written_hidden.source.contains("(layer \"F.Fab\") hide"),
        "{}",
        written_hidden.source
    );
    let graphics = [line(&field.text.uuid)];
    assert!(
        append_footprint_artwork(
            "(footprint FP)",
            &FootprintArtwork {
                graphics: &graphics,
                field_texts: std::slice::from_ref(&field),
                ..Default::default()
            },
            PcbAuthoringLimits::default()
        )
        .is_err()
    );
    let fields = [field];
    let artwork = FootprintArtwork {
        field_texts: &fields,
        ..Default::default()
    };
    let written =
        append_footprint_artwork("(footprint FP)", &artwork, PcbAuthoringLimits::default())
            .unwrap();
    assert!(
        append_footprint_artwork(&written.source, &artwork, PcbAuthoringLimits::default()).is_err()
    );
}

#[test]
fn all_edits_reject_wrong_roots_and_enforce_output_caps_even_on_noops() {
    assert!(edit_footprint("(kicad_pcb)", &FootprintEdits::default(), MAX).is_err());
    assert!(edit_symbol_library("(footprint FP)", &SymbolLibraryEdits::default(), MAX).is_err());
    assert!(
        edit_footprint(
            "(footprint A) (footprint B)",
            &FootprintEdits::default(),
            MAX
        )
        .is_err()
    );
    let source = "(module Legacy)";
    assert_eq!(
        edit_footprint(source, &FootprintEdits::default(), MAX)
            .unwrap()
            .source,
        source
    );
    assert_eq!(
        edit_footprint(source, &FootprintEdits::default(), source.len() - 1)
            .unwrap_err()
            .kind,
        ErrorKind::ResourceLimit
    );
}
