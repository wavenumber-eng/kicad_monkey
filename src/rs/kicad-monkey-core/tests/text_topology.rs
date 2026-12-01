use kicad_monkey_core::{TextContour, TextContourErrorKind, TextPoint, fracture_text_contours_a0};

#[test]
fn simplify_seam_picks_leftmost_horizontal_min_y_run_and_scans_hole_bridge() {
    // The exterior carries TWO horizontal min-y runs at y=0. Clipper2 defers
    // horizontal maxima onto a LIFO stack while sweeping actives
    // left-to-right, so horizontal tops are processed right-to-left and the
    // LEFTMOST horizontal run closes the ring last, storing the Simplify
    // seam: the fractured ring starts at (1.5, 1), one past the (0,0)-(1,0)
    // run (Wavenumber 'W' pinned this against the KiCad oracle). The hole's
    // stored order reaches its min-x UPPER vertex (1,2) first when scanned
    // from its own Simplify seam (one past (1.5,1.9)), pinning the
    // Wavenumber-style bridge that the old largest-y tie-break missed.
    // Expected output fixed against the Python reference fracture helpers.
    let input = [
        TextContour {
            points: [
                (0.0, 0.0),
                (1.0, 0.0),
                (1.5, 1.0),
                (2.0, 0.0),
                (3.0, 0.0),
                (3.0, 5.0),
                (0.0, 5.0),
            ]
            .map(|(x, y)| TextPoint { x, y })
            .to_vec(),
        },
        TextContour {
            points: [(1.0, 2.0), (1.0, 3.0), (2.0, 3.0), (2.0, 2.0), (1.5, 1.9)]
                .map(|(x, y)| TextPoint { x, y })
                .to_vec(),
        },
    ];
    let output = fracture_text_contours_a0(&input).unwrap();
    let actual: Vec<(f64, f64)> = output.contours[0]
        .points
        .iter()
        .map(|point| (point.x, point.y))
        .collect();
    assert_eq!(output.contours.len(), 1);
    assert_eq!(
        actual,
        [
            (1.5, 1.0),
            (2.0, 0.0),
            (3.0, 0.0),
            (3.0, 5.0),
            (0.0, 5.0),
            (0.0, 2.0),
            (1.0, 2.0),
            (1.0, 3.0),
            (2.0, 3.0),
            (2.0, 2.0),
            (1.5, 1.9),
            (1.0, 2.0),
            (0.0, 2.0),
            (0.0, 0.0),
            (1.0, 0.0),
        ]
    );
}

#[test]
fn reversed_winding_rings_normalize_before_fracture() {
    // Mirrored text flips every ring's winding, but `Fracture()`'s Clipper2
    // `Simplify()` emits a fixed orientation (exteriors positive shoelace
    // area, holes negative), so a holed group fed reversed rings must produce
    // the identical fractured output as its forward-wound twin.
    let forward = [
        TextContour {
            points: [
                (0.0, 0.0),
                (1.0, 0.0),
                (1.5, 1.0),
                (2.0, 0.0),
                (3.0, 0.0),
                (3.0, 5.0),
                (0.0, 5.0),
            ]
            .map(|(x, y)| TextPoint { x, y })
            .to_vec(),
        },
        TextContour {
            points: [(1.0, 2.0), (1.0, 3.0), (2.0, 3.0), (2.0, 2.0), (1.5, 1.9)]
                .map(|(x, y)| TextPoint { x, y })
                .to_vec(),
        },
    ];
    let reversed: Vec<TextContour> = forward
        .iter()
        .map(|contour| TextContour {
            points: contour.points.iter().rev().copied().collect(),
        })
        .collect();
    let expected = fracture_text_contours_a0(&forward).unwrap();
    let actual = fracture_text_contours_a0(&reversed).unwrap();
    assert_eq!(actual.contours, expected.contours);
}

#[test]
fn coincident_bridge_split_point_is_not_duplicated() {
    // The hole's bridge vertex (1, 2) lies exactly on the exterior's left
    // edge, so the bridge split point coincides with it. KiCad assembles the
    // fractured ring through SHAPE_LINE_CHAIN::Append, which drops points
    // equal to the last one, so the coincident pair collapses to a single
    // point. Expected output fixed against the Python reference fracture
    // helpers; small bold corpus glyphs (Arial C203/R80 at 0.6 mm) pin the
    // same rule against live save oracles.
    let input = [
        TextContour {
            points: [(1.0, 0.0), (4.0, 0.0), (4.0, 4.0), (1.0, 4.0)]
                .map(|(x, y)| TextPoint { x, y })
                .to_vec(),
        },
        TextContour {
            points: [(2.0, 1.5), (1.0, 2.0), (2.0, 3.0), (3.0, 2.0)]
                .map(|(x, y)| TextPoint { x, y })
                .to_vec(),
        },
    ];
    let output = fracture_text_contours_a0(&input).unwrap();
    assert_eq!(output.contours.len(), 1);
    let actual: Vec<(f64, f64)> = output.contours[0]
        .points
        .iter()
        .map(|point| (point.x, point.y))
        .collect();
    assert_eq!(
        actual,
        [
            (4.0, 4.0),
            (1.0, 4.0),
            (1.0, 2.0),
            (2.0, 3.0),
            (3.0, 2.0),
            (2.0, 1.5),
            (1.0, 2.0),
            (1.0, 0.0),
            (4.0, 0.0),
        ]
    );
}

#[test]
fn nonfinite_input_is_rejected_before_topology_publication() {
    let input = [TextContour {
        points: vec![
            TextPoint { x: 0.0, y: 0.0 },
            TextPoint {
                x: f64::NAN,
                y: 1.0,
            },
            TextPoint { x: 1.0, y: 0.0 },
        ],
    }];
    let error = fracture_text_contours_a0(&input).unwrap_err();
    assert_eq!(error.kind, TextContourErrorKind::InvalidInput);
    assert_eq!(error.path, "$.contours[0].points");
}

#[test]
fn nonfinite_derived_intersections_fail_closed() {
    let input = [
        TextContour {
            points: vec![
                TextPoint {
                    x: -1.0e308,
                    y: -1.0,
                },
                TextPoint { x: 1.0e308, y: 1.0 },
                TextPoint { x: 1.0e308, y: 2.0 },
                TextPoint {
                    x: -1.0e308,
                    y: 2.0,
                },
            ],
        },
        TextContour {
            points: vec![
                TextPoint { x: 0.0, y: 0.0 },
                TextPoint { x: 0.5, y: 0.5 },
                TextPoint { x: -0.5, y: 0.5 },
            ],
        },
    ];
    let error = fracture_text_contours_a0(&input).unwrap_err();
    assert_eq!(error.kind, TextContourErrorKind::InvalidInput);
    assert_eq!(error.path, "$.work.derived_coordinate");
}
