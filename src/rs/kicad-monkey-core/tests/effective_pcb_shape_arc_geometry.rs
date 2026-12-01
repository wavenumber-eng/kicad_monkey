use kicad_monkey_core::{PcbPoint, effective_pcb_shape_arc_geometry, pcb_shape_arc_input_points};
use serde_json::Value;

#[test]
fn original_input_quantization_does_not_fit_or_reject_undefined_circles() {
    let points = [
        PcbPoint {
            x: 0.0000005,
            y: -0.0000005,
        },
        PcbPoint {
            x: 3000.0,
            y: -3000.0,
        },
        PcbPoint { x: 2.0, y: 2.0 },
    ];
    let before = points;
    assert_eq!(
        pcb_shape_arc_input_points(points).unwrap(),
        [
            (1, -1),
            (2_147_483_637, -2_147_483_637),
            (2_000_000, 2_000_000)
        ]
    );
    assert_eq!(points, before);
    let undefined = [
        PcbPoint { x: 0.0, y: 0.0 },
        PcbPoint { x: 1.0, y: 1.0 },
        PcbPoint { x: 2.0, y: 2.0 },
    ];
    assert_eq!(
        pcb_shape_arc_input_points(undefined).unwrap(),
        [(0, 0), (1_000_000, 1_000_000), (2_000_000, 2_000_000)]
    );
    assert!(effective_pcb_shape_arc_geometry(undefined).is_err());
    assert!(
        pcb_shape_arc_input_points(
            [PcbPoint {
                x: f64::NAN,
                y: 0.0
            }; 3]
        )
        .is_err()
    );
}

#[test]
fn pinned_cpp_owner_state_vectors_match_exactly_without_input_mutation() {
    let fixtures: Value = serde_json::from_str(include_str!(
        "../../../../tests/data/effective_pcb_shape_arc_vectors.json"
    ))
    .unwrap();
    for case in fixtures["cases"].as_array().unwrap() {
        let points: [PcbPoint; 3] = std::array::from_fn(|index| PcbPoint {
            x: case["points_mm"][index][0].as_f64().unwrap(),
            y: case["points_mm"][index][1].as_f64().unwrap(),
        });
        let before = points;
        let actual = effective_pcb_shape_arc_geometry(points).unwrap();
        let expected = &case["expected"];
        let point = |key: &str| {
            (
                expected[key][0].as_i64().unwrap(),
                expected[key][1].as_i64().unwrap(),
            )
        };
        assert_eq!(
            (actual.0, actual.1, actual.2, actual.3),
            (point("start"), point("mid"), point("end"), point("center")),
            "{}",
            case["name"]
        );
        assert_eq!(actual.4, expected["radius"].as_i64().unwrap());
        assert_eq!(
            (actual.5, actual.6, actual.7),
            (
                expected["start_degrees"].as_f64().unwrap(),
                expected["end_degrees"].as_f64().unwrap(),
                expected["sweep_degrees"].as_f64().unwrap()
            ),
            "{}",
            case["name"]
        );
        assert_eq!(actual.8, expected["ends_swapped"].as_bool().unwrap());
        assert_eq!(points, before);
    }
}

#[test]
fn parser_half_iu_and_owner_minimum_radius_remain_explicit() {
    let actual = effective_pcb_shape_arc_geometry([
        PcbPoint {
            x: 0.0000005,
            y: 0.0,
        },
        PcbPoint {
            x: 0.0,
            y: 0.0000005,
        },
        PcbPoint {
            x: -0.0000005,
            y: 0.0,
        },
    ])
    .unwrap();
    assert_eq!(actual.4, 1);
    assert_eq!(actual.0.0.abs(), 1);
    let zero = effective_pcb_shape_arc_geometry([PcbPoint { x: 0.0, y: 0.0 }; 3]).unwrap();
    assert_eq!((zero.4, zero.7), (1, 360.0));
}

#[test]
fn undefined_owner_integer_operations_refuse() {
    assert!(
        effective_pcb_shape_arc_geometry([
            PcbPoint {
                x: f64::NAN,
                y: 0.0
            },
            PcbPoint { x: 0.0, y: 1.0 },
            PcbPoint { x: 1.0, y: 0.0 },
        ])
        .is_err()
    );
    assert!(
        effective_pcb_shape_arc_geometry([
            PcbPoint { x: 0.0, y: 0.0 },
            PcbPoint { x: 1.0, y: 1.0 },
            PcbPoint { x: 2.0, y: 2.0 },
        ])
        .is_err()
    );
}
