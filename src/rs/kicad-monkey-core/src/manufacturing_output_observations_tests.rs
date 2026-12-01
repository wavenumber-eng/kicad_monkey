use super::*;

fn observed(source: &str, format: ManufacturingOutputFormat) -> ManufacturingOutputObservations {
    observe_manufacturing_output(source.as_bytes(), format, Default::default()).unwrap()
}

#[test]
fn real_command_and_exact_kicad_comment_origins_preserve_ranges_and_byte_binding() {
    for (source, origin) in [
        (
            "G04 ignored TF.FileFunction,Copper,L9,Bot*\n%TF.FileFunction,Copper,L1,Top*%\n%TF.FilePolarity,Positive*%\nX0Y0D03*\nM02*",
            ManufacturingObservationOrigin::GerberAttribute,
        ),
        (
            "G04 ordinary %TF.FilePolarity,Negative\n*\nG04 #@! TF.FileFunction,Copper,L1,Top*\nG04 #@! TF.FilePolarity,Positive*\nX0Y0D03*",
            ManufacturingObservationOrigin::KiCadStructuredComment,
        ),
    ] {
        let result = observed(source, ManufacturingOutputFormat::GerberLayer);
        assert!(result.diagnostics().is_empty());
        let file = &result.files()[0];
        assert!(file.coherent());
        assert_eq!(file.attributes().len(), 2);
        assert_eq!(file.attributes()[0].origin(), origin);
        assert!(source[file.attributes()[0].range()].contains("TF.FileFunction,Copper,L1,Top*"));
        assert!(matches!(
            file.attributes()[0].value(),
            Some(ManufacturingAttributeValue::Function(
                ManufacturingFileFunction::Copper {
                    layer: 1,
                    side: ManufacturingCopperSide::Top
                }
            ))
        ));
        assert_eq!(
            file.attributes()[1].value(),
            Some(&ManufacturingAttributeValue::Polarity(
                ManufacturingPolarity::Positive
            ))
        );
        assert_eq!(
            result.sha256(),
            Sha256::digest(source.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        );
    }
}

#[test]
fn equal_conflicting_and_post_image_attributes_are_retained_without_first_wins() {
    let source = "%TF.FilePolarity,Positive*%\n%TF.FilePolarity,Positive*%\nX0Y0D03*\n%TF.FilePolarity,Negative*%";
    let result = observed(source, ManufacturingOutputFormat::GerberLayer);
    let file = &result.files()[0];
    assert!(!file.coherent());
    assert_eq!(file.attributes().len(), 3);
    assert_eq!(file.attributes()[2].raw(), "Negative");
    assert!(file.attributes()[2].value().is_none());
    assert!(
        result
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.message().contains("outside"))
    );
}

#[test]
fn job_preserves_raw_json_occurrences_escapes_duplicates_and_unknown_values() {
    let source = r#"{"FilesAttributes":[{"Path":"nested\\top.gbr","FileFunction":"Copper,L1,Top","FilePolarity":"Positive"},{"Path":"a.gbr","Path":"b.gbr","FilePolarity":"Negative"},{"Path":"c.gbr","FileFunction":"VendorCustom,Whatever","FilePolarity":"VendorPolarity"}]}"#;
    let result = observed(source, ManufacturingOutputFormat::GerberJob);
    assert_eq!(result.files().len(), 3);
    assert_eq!(result.files()[0].path(), Some("nested\\top.gbr"));
    assert_eq!(
        &source[result.files()[0].attributes()[0].range()],
        "\"Copper,L1,Top\""
    );
    assert!(!result.files()[1].coherent());
    assert_eq!(
        result.files()[2].attributes()[0].raw(),
        "VendorCustom,Whatever"
    );
    assert!(
        result.files()[2]
            .attributes()
            .iter()
            .all(|attribute| attribute.value().is_none())
    );
}

#[test]
fn ambiguous_paths_and_duplicate_groups_never_issue_a_coherent_job_join() {
    for source in [
        r#"{"FilesAttributes":[{"Path":"same.gbr"},{"Path":"same.gbr"}]}"#,
        r#"{"FilesAttributes":[{"Path":"a.gbr"}],"FilesAttributes":[{"Path":"b.gbr"}]}"#,
    ] {
        let result = observed(source, ManufacturingOutputFormat::GerberJob);
        assert_eq!(result.files().len(), 2);
        assert!(result.files().iter().all(|file| !file.coherent()));
        assert!(!result.diagnostics().is_empty());
    }
}

#[test]
fn malformed_sources_and_budget_failures_are_bounded_and_scoped() {
    for (source, format) in [
        (
            "%TF.FilePolarity,Positive*",
            ManufacturingOutputFormat::GerberLayer,
        ),
        (
            "{\"FilesAttributes\":[",
            ManufacturingOutputFormat::GerberJob,
        ),
        ("[]", ManufacturingOutputFormat::GerberJob),
    ] {
        assert!(!observed(source, format).diagnostics().is_empty());
    }
    let limits = ManufacturingObservationLimits {
        json_nodes: 2,
        ..Default::default()
    };
    let result = observe_manufacturing_output(
        br#"{"FilesAttributes":[{"Path":"a"}]}"#,
        ManufacturingOutputFormat::GerberJob,
        limits,
    )
    .unwrap();
    assert!(result.files().is_empty());
    assert!(!result.diagnostics().is_empty());
    let limits = ManufacturingObservationLimits {
        source_bytes: 1,
        ..Default::default()
    };
    assert!(
        observe_manufacturing_output(b"abc", ManufacturingOutputFormat::GerberLayer, limits)
            .is_err()
    );
}

#[test]
fn aperture_macro_data_and_unknown_standard_commands_never_supply_header_attributes() {
    let result = observed(
        "%AMfoo*TF.FilePolarity,Negative*%\n%TF.FilePolarity,Positive*%\nX0Y0D03*",
        ManufacturingOutputFormat::GerberLayer,
    );
    assert_eq!(result.files()[0].attributes().len(), 1);
    assert_eq!(result.files()[0].attributes()[0].raw(), "Positive");
    for prefix in ["I10J20D01*", "G1X0Y0D01*", "M02*", "UNKNOWN*"] {
        let result = observed(
            &format!("{prefix}%TF.FilePolarity,Negative*%"),
            ManufacturingOutputFormat::GerberLayer,
        );
        assert!(!result.files()[0].coherent());
        assert_eq!(result.files()[0].attributes().len(), 1);
        assert!(result.files()[0].attributes()[0].value().is_none());
    }
}

#[test]
fn singleton_native_configuration_preserves_header_but_mixed_parameter_context_has_no_authority() {
    let result = observed(
        "%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.8*%\n%TF.FileFunction,Copper,L1,Top*%\n%TF.FilePolarity,Positive*%\nX0Y0D03*",
        ManufacturingOutputFormat::GerberLayer,
    );
    assert!(result.files()[0].coherent());
    assert_eq!(result.files()[0].attributes().len(), 2);
    assert!(
        result.files()[0]
            .attributes()
            .iter()
            .all(|attribute| attribute.value().is_some())
    );
    for source in [
        "%UNKNOWN*TF.FileFunction,Copper,L1,Top*%",
        "%ABD10*TF.FileFunction,Copper,L1,Top*%",
        "%TF.FileFunction,Copper,L1,Top**%",
        "%TF.FileFunction,Copper,L1,Top***%",
        "%UNKNOWN*%\n%TF.FileFunction,Copper,L1,Top*%",
    ] {
        let result = observed(source, ManufacturingOutputFormat::GerberLayer);
        assert!(!result.files()[0].coherent());
        assert_eq!(result.files()[0].attributes().len(), 1);
        assert!(result.files()[0].attributes()[0].value().is_none());
        assert!(!result.diagnostics().is_empty());
    }
}

fn function_attribute(
    result: &ManufacturingOutputObservations,
) -> &ManufacturingAttributeObservation {
    result.files()[0]
        .attributes()
        .iter()
        .find(|attribute| attribute.name() == "FileFunction")
        .unwrap()
}

#[test]
fn exact_native_cross_format_functions_agree_only_on_present_common_facts() {
    for (job_text, layer_text) in [
        ("SolderPaste,Top", "Paste,Top"),
        ("SolderPaste,Bot", "Paste,Bot"),
        ("SolderMask,Top", "Soldermask,Top"),
        ("SolderMask,Bot", "Soldermask,Bot"),
        ("Profile", "Profile,NP"),
        ("Profile", "Profile,P"),
    ] {
        let job = observed(
            &format!(
                r#"{{"FilesAttributes":[{{"Path":"file.gbr","FileFunction":"{job_text}"}}]}}"#
            ),
            ManufacturingOutputFormat::GerberJob,
        );
        let layer = observed(
            &format!("%TF.FileFunction,{layer_text}*%"),
            ManufacturingOutputFormat::GerberLayer,
        );
        assert_eq!(
            compare_job_and_layer_file_function(
                function_attribute(&job),
                function_attribute(&layer)
            ),
            ManufacturingFunctionAgreement::CompatibleCommonFacts
        );
        assert_eq!(function_attribute(&job).raw(), job_text);
        assert_eq!(function_attribute(&layer).raw(), layer_text);
    }
    let job = observed(
        r#"{"FilesAttributes":[{"Path":"a","FileFunction":"VendorCustom,Top"}]}"#,
        ManufacturingOutputFormat::GerberJob,
    );
    let layer = observed(
        "%TF.FileFunction,VendorCustom,Top*%",
        ManufacturingOutputFormat::GerberLayer,
    );
    assert_eq!(
        compare_job_and_layer_file_function(function_attribute(&job), function_attribute(&layer)),
        ManufacturingFunctionAgreement::ExactLiteral
    );
    assert!(function_attribute(&job).value().is_none());
}

#[test]
fn agreement_rejects_side_case_optional_fact_conflicts_and_final_duplicate_contexts() {
    let job = observed(
        r#"{"FilesAttributes":[{"Path":"a","FileFunction":"SolderPaste,Top"}]}"#,
        ManufacturingOutputFormat::GerberJob,
    );
    for text in ["Paste,Bot", "paste,Top", "Paste,Top,1", "Soldermask,Top"] {
        let layer = observed(
            &format!("%TF.FileFunction,{text}*%"),
            ManufacturingOutputFormat::GerberLayer,
        );
        assert_eq!(
            compare_job_and_layer_file_function(
                function_attribute(&job),
                function_attribute(&layer)
            ),
            ManufacturingFunctionAgreement::Conflict
        );
    }
    for text in [
        "%TF.FileFunction,Paste,Top*%\n%TF.FileFunction,Paste,Top*%",
        "X0Y0D03*\n%TF.FileFunction,Paste,Top*%",
    ] {
        let layer = observed(text, ManufacturingOutputFormat::GerberLayer);
        let sealed = function_attribute(&layer).clone();
        assert_eq!(
            compare_job_and_layer_file_function(function_attribute(&job), &sealed),
            ManufacturingFunctionAgreement::UnqualifiedContext
        );
    }
    assert_eq!(
        compare_job_and_layer_file_function(function_attribute(&job), function_attribute(&job)),
        ManufacturingFunctionAgreement::UnqualifiedContext
    );
    let job = observed(
        r#"{"FilesAttributes":[{"Path":"a","FileFunction":"Profile,P"}]}"#,
        ManufacturingOutputFormat::GerberJob,
    );
    let layer = observed(
        "%TF.FileFunction,Profile,NP*%",
        ManufacturingOutputFormat::GerberLayer,
    );
    assert_eq!(
        compare_job_and_layer_file_function(function_attribute(&job), function_attribute(&layer)),
        ManufacturingFunctionAgreement::Conflict
    );
}
