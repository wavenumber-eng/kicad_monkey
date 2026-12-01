use kicad_monkey_core::{
    TextContour, TextPoint, TextRenderCache, TextRenderCacheErrorKind, TextRenderCachePolygon,
    read_text_render_cache_a0, write_text_render_cache_a0,
};

#[test]
fn malformed_or_nonfinite_cache_input_is_terminal() {
    for source in [
        b"(wrong \"A\" 0)".as_slice(),
        b"(render_cache \"A\" NaN)".as_slice(),
        b"(render_cache \"A\" 0 (polygon (pts (xy 1))))".as_slice(),
        b"(render_cache \"A\" 0) trailing".as_slice(),
    ] {
        assert!(read_text_render_cache_a0(source).is_err());
    }

    let mut cache = TextRenderCache {
        text: "A".to_owned(),
        angle_degrees: 0.0,
        polygons: vec![TextRenderCachePolygon {
            contours: vec![TextContour {
                points: vec![
                    TextPoint { x: 0.0, y: 0.0 },
                    TextPoint { x: 1.0, y: 0.0 },
                    TextPoint { x: 0.0, y: 1.0 },
                ],
            }],
        }],
    };
    cache.polygons[0].contours[0].points[0].x = f64::INFINITY;
    let error = write_text_render_cache_a0(&cache).unwrap_err();
    assert_eq!(error.kind, TextRenderCacheErrorKind::InvalidInput);
}
