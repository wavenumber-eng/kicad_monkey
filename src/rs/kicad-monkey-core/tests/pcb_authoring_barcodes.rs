#![allow(clippy::float_cmp, reason = "authored millimetres read back exactly")]

use kicad_monkey_core::{
    AuthoredBarcode, AuthoredBarcodeEccLevel, AuthoredBarcodeKind, AuthoredLayer, AuthoredPcb,
    AuthoredPoint, AuthoredStandaloneFootprint, ErrorKind, PcbAuthoringLimits, PcbLimits, PcbView,
};

fn layers() -> Vec<AuthoredLayer> {
    [
        (0, "F.Cu", "signal"),
        (2, "B.Cu", "signal"),
        (5, "F.SilkS", "user"),
        (25, "Edge.Cuts", "user"),
    ]
    .into_iter()
    .map(|(ordinal, name, kind)| AuthoredLayer {
        ordinal,
        name: name.to_owned(),
        kind: kind.to_owned(),
        user_name: None,
    })
    .collect()
}

fn barcode(kind: AuthoredBarcodeKind, uuid: u64) -> AuthoredBarcode {
    AuthoredBarcode {
        at: AuthoredPoint {
            x_mm: 255.0,
            y_mm: 44.5,
        },
        angle_degrees: 180.0,
        layer: "F.SilkS".to_owned(),
        width_mm: 42.0,
        height_mm: 44.0,
        text: "differentcode".to_owned(),
        text_height_mm: 2.0,
        kind,
        ecc_level: None,
        locked: false,
        show_text: true,
        knockout: true,
        margins_mm: AuthoredPoint {
            x_mm: 1.0,
            y_mm: 2.0,
        },
        uuid: format!("00000000-0000-4000-8000-{uuid:012x}"),
        custom_properties: Default::default(),
    }
}

#[test]
fn board_barcodes_write_kicad_10_forms_that_read_back() {
    let mut qr = barcode(AuthoredBarcodeKind::Qr, 2);
    qr.layer = "F.Cu".to_owned();
    qr.ecc_level = Some(AuthoredBarcodeEccLevel::H);
    qr.locked = true;
    qr.show_text = false;
    qr.knockout = false;
    qr.margins_mm = AuthoredPoint {
        x_mm: 0.0,
        y_mm: 0.0,
    };
    let board = AuthoredPcb {
        layers: layers(),
        barcodes: vec![barcode(AuthoredBarcodeKind::DataMatrix, 1), qr],
        ..AuthoredPcb::default()
    };
    let source = board.canonical_text(PcbAuthoringLimits::default()).unwrap();
    let flat = source.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains(
        "(barcode (at 255 44.5 180) (layer \"F.SilkS\") (size 42 44) (text \"differentcode\") (text_height 2) (type datamatrix) (hide no) (knockout yes) (margins 1 2) (uuid"
    ), "{source}");
    let view = PcbView::parse(&source, PcbLimits::default()).unwrap();
    let read = view.barcodes().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].kind, "datamatrix");
    assert_eq!((read[0].width, read[0].height), (42.0, 44.0));
    assert_eq!((read[0].margins.x, read[0].margins.y), (1.0, 2.0));
    assert!(read[0].show_text && read[0].knockout && !read[0].locked);
    assert_eq!(read[1].kind, "qr");
    assert_eq!(read[1].ecc_level.as_deref(), Some("H"));
    assert!(read[1].locked && !read[1].show_text && !read[1].knockout);
    assert_eq!(read[1].layer, "F.Cu");
    assert_eq!(
        read[1].uuid.as_deref(),
        Some("00000000-0000-4000-8000-000000000002")
    );
}

#[test]
fn footprint_barcodes_are_written_inside_the_footprint() {
    let mut footprint = AuthoredStandaloneFootprint::new("Marked", "F.Cu");
    footprint
        .footprint
        .barcodes
        .push(barcode(AuthoredBarcodeKind::Code128, 3));
    let source = footprint
        .canonical_text(PcbAuthoringLimits::default())
        .unwrap();
    assert!(source.contains("(type code128)"), "{source}");
    assert!(source.starts_with("(footprint \"Marked\""));
}

#[test]
fn barcode_writer_refuses_values_kicad_cannot_hold() {
    let refuse = |barcode: AuthoredBarcode| {
        let board = AuthoredPcb {
            layers: layers(),
            barcodes: vec![barcode],
            ..AuthoredPcb::default()
        };
        let error = board
            .canonical_text(PcbAuthoringLimits::default())
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidBuildValue, "{error}");
    };
    let mut code39 = barcode(AuthoredBarcodeKind::Code39, 4);
    code39.ecc_level = Some(AuthoredBarcodeEccLevel::M);
    refuse(code39);
    let mut empty = barcode(AuthoredBarcodeKind::Qr, 5);
    empty.text.clear();
    refuse(empty);
    let mut unlisted = barcode(AuthoredBarcodeKind::Qr, 6);
    unlisted.layer = "B.SilkS".to_owned();
    refuse(unlisted);
}
