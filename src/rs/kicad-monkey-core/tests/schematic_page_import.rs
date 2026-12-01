//! Source APIs consumed by the Appz single-page importer, without plotting.
use kicad_monkey_core::project::ProjectDocument;
use kicad_monkey_core::schematic_bundle::SchematicDocument;
use kicad_monkey_core::schematic_page::{schematic_paper, schematic_paper_extent_nm};

#[test]
fn paper_keeps_authored_scalars_and_native_mil_extents() {
    let document = SchematicDocument::parse("(kicad_sch (paper \"A4\"))".into()).unwrap();
    let paper = document.paper().unwrap();
    assert_eq!(paper.size, "A4");
    assert!(paper.source_range.is_some());
    assert_eq!(
        schematic_paper_extent_nm(&paper).unwrap(),
        (297_002_200, 210_007_200)
    );
    let portrait = schematic_paper("(kicad_sch (paper \"A3\" portrait))").unwrap();
    assert_eq!(
        schematic_paper_extent_nm(&portrait).unwrap(),
        (297_002_200, 419_989_000)
    );
    let user = schematic_paper("(kicad_sch (paper \"User\" 123.5 234.75 portrait))").unwrap();
    assert_eq!(
        schematic_paper_extent_nm(&user).unwrap(),
        (123_500_000, 234_750_000)
    );
    assert_eq!(schematic_paper("(kicad_sch)").unwrap().source_range, None);
    assert!(schematic_paper("(kicad_sch (paper \"User\" bad 12))").is_err());
    let negative = schematic_paper("(kicad_sch (paper \"User\" -1 12))").unwrap();
    assert_eq!(
        schematic_paper_extent_nm(&negative).unwrap(),
        (25_400_000, 25_400_000)
    );
    let landscape = schematic_paper(r#"(kicad_sch (paper "User" 234.75 123.5 portrait))"#).unwrap();
    assert_eq!(
        schematic_paper_extent_nm(&landscape).unwrap(),
        (123_500_000, 234_750_000)
    );
    let maximum = schematic_paper(r#"(kicad_sch (paper "User" 4000 5000))"#).unwrap();
    assert_eq!(
        schematic_paper_extent_nm(&maximum).unwrap(),
        (3_048_000_000, 3_048_000_000)
    );
}

#[test]
fn project_selection_is_explicit_and_typed() {
    let project = ProjectDocument::parse(
        r#"{"schematic":{"page_layout_descr_file":"./page.kicad_wks"}}"#.into(),
    )
    .unwrap();
    assert_eq!(
        project.view().schematic_worksheet_path().unwrap(),
        Some("./page.kicad_wks")
    );
    let project = ProjectDocument::parse(
        r#"{"schematic":{"page_layout_descr_file":"kicad-embed://page.kicad_wks"}}"#.into(),
    )
    .unwrap();
    assert_eq!(
        project.view().schematic_worksheet_path().unwrap(),
        Some("kicad-embed://page.kicad_wks")
    );
    let project =
        ProjectDocument::parse(r#"{"schematic":{"page_layout_descr_file":42}}"#.into()).unwrap();
    assert!(project.view().schematic_worksheet_path().is_err());
    assert_eq!(
        ProjectDocument::parse("{}".into())
            .unwrap()
            .view()
            .schematic_worksheet_path()
            .unwrap(),
        None
    );
}

#[test]
fn malformed_authored_paper_is_distinct_from_an_absent_default() {
    for declaration in [
        r#"(paper "User" -1)"#,
        r#"(paper "User")"#,
        r#"(paper "User" 100)"#,
        r#"(paper "NotARealPaper")"#,
        "(paper)",
        "(paper 42)",
    ] {
        let document = SchematicDocument::parse(format!("(kicad_sch {declaration})")).unwrap();
        assert!(
            document
                .paper()
                .and_then(|paper| schematic_paper_extent_nm(&paper))
                .is_err(),
            "{declaration}"
        );
    }
    let absent = SchematicDocument::parse("(kicad_sch)".into()).unwrap();
    assert_eq!(
        schematic_paper_extent_nm(&absent.paper().unwrap()).unwrap(),
        (297_002_200, 210_007_200)
    );
}

#[cfg(feature = "embedded-resource-zstd")]
#[test]
fn selected_resource_ignores_other_payloads_but_checks_ambiguity_and_checksum() {
    use kicad_monkey_core::schematic_embedded::schematic_embedded_file;
    // Explicitly empty data is valid KiCad state and does not need a checksum.
    let source = r#"(kicad_sch (embedded_files
      (file (name "broken.ttf") (type font) (data |not-base64|))
      (file (name "page.kicad_wks") (type worksheet) (data))))"#;
    let worksheet = schematic_embedded_file(source, "page.kicad_wks", "worksheet")
        .unwrap()
        .unwrap();
    assert!(worksheet.bytes.is_empty());
    assert!(
        schematic_embedded_file(source, "missing", "worksheet")
            .unwrap()
            .is_none()
    );
    let repeated = source.replace(
        "(data))))",
        "(data)) (file (name \"page.kicad_wks\") (type worksheet) (data))))",
    );
    assert!(schematic_embedded_file(&repeated, "page.kicad_wks", "worksheet").is_err());
    assert!(schematic_embedded_file(source, "broken.ttf", "font").is_err());
    let checked = r#"(kicad_sch (embedded_files (file (name "checked.kicad_wks") (type worksheet)
      (data |KLUv/SAFKQAAYnl0ZXM=|)
      (checksum "277089d91c0bdf4f2e6862ba7e4a07605119431f5d13f726dd352b06f1b206a9"))))"#;
    assert_eq!(
        schematic_embedded_file(checked, "checked.kicad_wks", "worksheet")
            .unwrap()
            .unwrap()
            .bytes,
        b"bytes"
    );
    let corrupt = checked.replace("277089d9", "00000000");
    assert!(schematic_embedded_file(&corrupt, "checked.kicad_wks", "worksheet").is_err());
}

#[test]
fn default_worksheet_source_is_available_without_rendering() {
    use kicad_monkey_core::worksheet::{DEFAULT_WORKSHEET_SOURCE, WorksheetView};
    let worksheet = WorksheetView::parse(DEFAULT_WORKSHEET_SOURCE).unwrap();
    assert!(worksheet.items().all(|item| item.is_ok()));
    assert!(worksheet.item_count() > 25);
}

#[test]
fn bitmap_source_checks_png_and_applies_the_native_default_dpi() {
    use kicad_monkey_core::worksheet::{WorksheetItem, WorksheetView};
    let source = r#"(kicad_wks (bitmap (scale 1) (data
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jHRkAAAAASUVORK5CYII=")))"#;
    let view = WorksheetView::parse(source).unwrap();
    let WorksheetItem::Bitmap(bitmap) = view.items().next().unwrap().unwrap() else {
        panic!("bitmap")
    };
    let image = bitmap.image_data().unwrap();
    assert!(image.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!((image.width_nm, image.height_nm), (84_667, 84_667));
    let mut invalid = bitmap;
    invalid.scale = -1.0;
    assert!(invalid.image_data().is_err());
}
