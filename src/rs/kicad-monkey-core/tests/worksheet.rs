use kicad_monkey_core::{
    ErrorKind, WorksheetCorner, WorksheetDocument, WorksheetFormat, WorksheetItem, WorksheetView,
};
use std::io::{Cursor, Write};
use std::path::PathBuf;

const SYNTHETIC: &str = r#"(kicad_wks
  (version 20231118)
  (generator "pytest")
  (generator_version "10.0")
  (future_root "preserve")
  (setup (textsize 1.2 1.3) (linewidth 0.2) (textlinewidth 0.3)
    (left_margin 1) (right_margin 2) (top_margin 3) (bottom_margin 4))
  (line (name "line") (start 1 2 ltcorner) (end 3 4 rbcorner)
    (option page1only) (linewidth 0.4) (repeat 2) (incrx 5) (incry 6) (comment "L"))
  (rect (name "rect") (start 7 8 rtcorner) (end 9 10 lbcorner))
  (polygon (name "poly") (pos 11 12) (rotate 45) (linewidth 0.5)
    (pts (xy 0 0) (xy 1 0) (xy 1 1)) (pts (xy .2 .2)))
  (tbtext "%T" (name "text") (pos 13 14) (rotate 90)
    (font (face "Arial") (linewidth 0.1) (size 1 2) bold italic (color 1 2 3 0.5))
    (justify right bottom) (maxlen 20) (maxheight 3) (incrlabel 1))
  (bitmap (name "logo") (pos 15 16) (scale 2) (data "abc" "def")))"#;

#[test]
fn typed_view_preserves_complete_source_order_and_values() {
    let view = WorksheetView::parse(SYNTHETIC).expect("worksheet");
    assert_eq!(
        view.metadata().expect("metadata").format,
        WorksheetFormat::Modern
    );
    assert_eq!(view.metadata().expect("metadata").version, 20_231_118);
    let setup = view.setup().expect("setup");
    assert_eq!(
        [setup.text_size_x, setup.text_size_y, setup.line_width],
        [1.2, 1.3, 0.2]
    );
    let items = view.items().collect::<Result<Vec<_>, _>>().expect("items");
    assert_eq!(items.len(), 5);
    assert_complete_items(&items);
}

fn assert_complete_items(items: &[WorksheetItem]) {
    let WorksheetItem::Line(line) = &items[0] else {
        panic!("line")
    };
    assert_eq!(line.name, "line");
    assert_eq!(line.start.corner, WorksheetCorner::LeftTop);
    assert_eq!(line.end.corner, WorksheetCorner::RightBottom);
    assert_eq!(line.repeat.count, 2);
    let WorksheetItem::Rect(rect) = &items[1] else {
        panic!("rect")
    };
    assert_eq!(rect.line_width, None);
    let WorksheetItem::Polygon(polygon) = &items[2] else {
        panic!("polygon")
    };
    assert_eq!(polygon.point_sets.len(), 2);
    assert_eq!(polygon.point_sets[0].len(), 3);
    let WorksheetItem::Text(text) = &items[3] else {
        panic!("text")
    };
    assert_eq!(text.text, "%T");
    assert_eq!(text.justify, ["right", "bottom"]);
    assert!(text.font.bold && text.font.italic);
    assert_eq!(text.font.face, "Arial");
    assert_eq!(text.font.color.expect("color").alpha, 0.5);
    let WorksheetItem::Bitmap(bitmap) = &items[4] else {
        panic!("bitmap")
    };
    assert_eq!(bitmap.data_parts, ["abc", "def"]);
}

#[test]
fn legacy_defaults_match_python_semantics() {
    let view = WorksheetView::parse(
        "(page_layout (line (start) (end)) (tbtext) (bitmap (pngdata \"x\")))",
    )
    .expect("legacy");
    assert_eq!(
        view.metadata().expect("metadata").format,
        WorksheetFormat::Legacy
    );
    assert_eq!(view.setup().expect("setup"), Default::default());
    let items = view.items().collect::<Result<Vec<_>, _>>().expect("items");
    let WorksheetItem::Text(text) = &items[1] else {
        panic!("text")
    };
    assert_eq!(text.text, "");
    let WorksheetItem::Bitmap(bitmap) = &items[2] else {
        panic!("bitmap")
    };
    assert_eq!(bitmap.scale, 1.0);
    assert_eq!(bitmap.data_parts, ["x"]);
}

#[test]
fn all_durable_worksheets_have_exact_stable_owned_writes_and_equal_models() {
    for path in worksheet_paths() {
        let source = std::fs::read(&path).expect("fixture");
        let document = WorksheetDocument::from_reader(Cursor::new(&source))
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let first = document
            .view()
            .expect("view")
            .items()
            .collect::<Result<Vec<_>, _>>()
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let metadata = document.view().expect("view").metadata().expect("metadata");
        let setup = document.view().expect("view").setup().expect("setup");
        let mut output = Vec::new();
        document.write_to(&mut output).expect("write");
        assert_eq!(output, source, "{}", path.display());
        let second = WorksheetDocument::from_reader(Cursor::new(&output)).expect("reparse");
        assert_eq!(
            second.view().expect("view").metadata().expect("metadata"),
            metadata
        );
        assert_eq!(second.view().expect("view").setup().expect("setup"), setup);
        assert_eq!(
            second
                .view()
                .expect("view")
                .items()
                .collect::<Result<Vec<_>, _>>()
                .expect("second items"),
            first
        );
        let mut stable = Vec::new();
        second.write_to(&mut stable).expect("stable write");
        assert_eq!(stable, source);
    }
}

#[test]
fn top_level_forms_and_items_have_no_ceiling() {
    let unknowns = (0..17)
        .map(|index| format!("(future_{index} keep)"))
        .collect::<Vec<_>>()
        .join(" ");
    let source = format!("(kicad_wks {unknowns})");
    let view = WorksheetView::parse(&source).expect("unknown forms");
    assert_eq!(view.item_count(), 0);
    let one_item = WorksheetView::parse("(kicad_wks (future keep) (line))").expect("one item");
    assert_eq!(one_item.item_count(), 1);
}

#[test]
fn bitmap_modern_and_legacy_payload_selection_matches_python() {
    let source = r#"(kicad_wks
      (bitmap (data "a" 2 (nested "ignored") bare "b") (pngdata "unused"))
      (bitmap (pngdata "first" "second" 3)))"#;
    let view = WorksheetView::parse(source).expect("mixed bitmap children");
    let items = view.items().collect::<Result<Vec<_>, _>>().expect("items");
    let WorksheetItem::Bitmap(modern) = &items[0] else {
        panic!("modern bitmap")
    };
    assert_eq!(modern.data_parts, ["a", "bare", "b"]);
    let WorksheetItem::Bitmap(legacy) = &items[1] else {
        panic!("legacy bitmap")
    };
    assert_eq!(legacy.data_parts, ["first"]);
}

#[test]
fn every_item_reads_without_ceilings_and_sparse_point_sets_are_skipped() {
    let view = WorksheetView::parse(SYNTHETIC).expect("view");
    assert!(view.items().collect::<Result<Vec<_>, _>>().is_ok());

    let sparse =
        WorksheetView::parse("(kicad_wks (polygon (pts (xy 0 0)) (pts)))").expect("sparse polygon");
    let WorksheetItem::Polygon(polygon) = sparse.items().next().expect("polygon").expect("ok")
    else {
        panic!("polygon item")
    };
    assert_eq!(polygon.point_sets.len(), 1);
}

#[test]
fn reader_and_lazy_diagnostics_are_absolute() {
    WorksheetDocument::from_reader(Cursor::new(SYNTHETIC.as_bytes()))
        .expect("reader has no source ceiling");
    assert_eq!(
        WorksheetDocument::from_reader(Cursor::new([b'(', 0xff, b')']))
            .expect_err("UTF-8")
            .kind,
        ErrorKind::InvalidUtf8
    );
    let source = "(kicad_wks\n  (line (start nope 0) (end 0 0)))";
    let view = WorksheetView::parse(source).expect("lazy view");
    let error = view.items().next().expect("line").expect_err("number");
    assert_eq!(error.kind, ErrorKind::UnexpectedToken);
    assert!(error.position.expect("position").offset >= source.find("(line").unwrap());
}

#[test]
fn writer_io_failure_is_structured() {
    let document = WorksheetDocument::parse(SYNTHETIC.to_owned()).expect("document");
    assert_eq!(
        document.write_to(FailingWriter).expect_err("I/O").kind,
        ErrorKind::Io
    );
}

#[test]
fn setup_line_width_edit_updates_inserts_reparses_and_stabilizes() {
    let mut document = WorksheetDocument::parse(SYNTHETIC.to_owned()).expect("document");
    assert!(document.set_setup_line_width(0.75).expect("update"));
    assert!(!document.set_setup_line_width(0.75).expect("stable update"));
    assert_eq!(
        document
            .view()
            .expect("view")
            .setup()
            .expect("setup")
            .line_width,
        0.75
    );
    assert!(document.source().contains("(future_root \"preserve\")"));

    let missing = "(page_layout\r\n  (future keep)\r\n)";
    let mut document = WorksheetDocument::parse(missing.to_owned()).expect("legacy");
    assert!(document.set_setup_line_width(0.25).expect("insert setup"));
    assert!(
        document
            .source()
            .contains("\r\n  (setup (linewidth 0.25))\r\n")
    );
    assert!(document.source().contains("(future keep)"));
    assert_eq!(
        document
            .view()
            .expect("view")
            .setup()
            .expect("setup")
            .line_width,
        0.25
    );
}

#[test]
fn setup_edit_is_transactional_on_ambiguity_nonfinite_and_output_limits() {
    for source in [
        "(kicad_wks (setup) (setup))",
        "(kicad_wks (setup (linewidth 1) (linewidth 2)))",
    ] {
        let mut document = WorksheetDocument::parse(source.to_owned()).expect("view");
        assert_eq!(
            document
                .set_setup_line_width(3.0)
                .expect_err("ambiguous")
                .kind,
            ErrorKind::UnexpectedToken
        );
        assert_eq!(document.source(), source);
    }
    let mut document = WorksheetDocument::parse("(kicad_wks (setup))".to_owned()).expect("view");
    assert_eq!(
        document
            .set_setup_line_width(f64::NAN)
            .expect_err("finite")
            .kind,
        ErrorKind::UnexpectedToken
    );
}

fn worksheet_paths() -> Vec<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/L1_parsing/cases/worksheets/input");
    let mut paths = std::fs::read_dir(root)
        .expect("worksheet fixtures")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "kicad_wks")
        })
        .collect::<Vec<_>>();
    paths.sort();
    assert_eq!(paths.len(), 5);
    paths
}

struct FailingWriter;

impl Write for FailingWriter {
    fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("failure"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
