use kicad_monkey_core::{PcbPoint, effective_pcb_arc_geometry};
use serde_json::Value;

#[test]
fn pinned_cpp_integer_center_and_angle_vectors_match_exactly() {
    let fixtures: Value = serde_json::from_str(include_str!(
        "../../../../tests/data/effective_pcb_arc_vectors.json"
    ))
    .unwrap();
    for case in fixtures["cases"].as_array().unwrap() {
        let points: [PcbPoint; 3] = std::array::from_fn(|index| PcbPoint {
            x: case["mm"][index][0].to_string().parse().unwrap(),
            y: case["mm"][index][1].to_string().parse().unwrap(),
        });
        let original = points;
        let result = effective_pcb_arc_geometry(points);
        if case.get("error").is_some() {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("centre is undefined")
            );
        } else {
            let actual = result.unwrap();
            let expected = &case["expected"];
            let point = |index: usize| {
                (
                    expected[index][0].as_i64().unwrap(),
                    expected[index][1].as_i64().unwrap(),
                )
            };
            assert_eq!(
                [actual.0, actual.1, actual.2, actual.3],
                [point(0), point(1), point(2), point(3)],
                "{}",
                case["name"]
            );
            let scalar = |index: usize| expected[index].to_string().parse::<f64>().unwrap();
            assert_eq!(
                [actual.4, actual.5, actual.6],
                [scalar(4), scalar(5), scalar(6)],
                "{}",
                case["name"]
            );
        }
        assert_eq!(points, original);
    }
}

#[test]
fn nonfinite_source_values_fail_before_integer_clamping() {
    for value in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        let points = [
            PcbPoint { x: value, y: 0.0 },
            PcbPoint { x: 0.0, y: 1.0 },
            PcbPoint { x: -1.0, y: 0.0 },
        ];
        assert!(
            effective_pcb_arc_geometry(points)
                .unwrap_err()
                .to_string()
                .contains("must be finite")
        );
    }
}

#[test]
fn source_orientation_refuses_overflowing_products_and_difference() {
    for pairs in [
        [(2000.0, 2000.0), (-2000.0, 2000.0), (2000.0, -2000.0)],
        [
            (-2147.483637, 2147.483637),
            (0.0, -2147.483637),
            (2147.483637, 2147.483637),
        ],
    ] {
        let points = pairs.map(|(x, y)| PcbPoint { x, y });
        assert!(
            effective_pcb_arc_geometry(points)
                .unwrap_err()
                .to_string()
                .contains("orientation exceeds the defined source integer range")
        );
    }
    let points =
        [(-1000.0, 1000.0), (0.0, -1000.0), (1000.0, 1000.0)].map(|(x, y)| PcbPoint { x, y });
    let result = effective_pcb_arc_geometry(points).unwrap();
    assert_eq!(
        (result.3, result.4, result.5, result.6),
        (
            (0, 250000000),
            1250000000.0,
            143.13010235415598,
            253.73979529168804
        )
    );
}
