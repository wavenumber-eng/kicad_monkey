//! Face metrics that a sizing basis other than the em needs.

/// The em of a text whose Windows font cell is `cell` tall, in the cell's
/// units. The cell is the face's OS/2 usWinAscent + usWinDescent, with no
/// hhea or typographic fallback (GFX `windows_cell_height`). `None` for bytes
/// that are not a face, or a face without an OS/2 cell.
pub fn windows_cell_em(font_bytes: &[u8], face_index: u32, cell: f64) -> Option<f64> {
    let face = ttf_parser::Face::parse(font_bytes, face_index).ok()?;
    let os2 = face.tables().os2?;
    let win = f64::from(os2.windows_ascender()) - f64::from(os2.windows_descender());
    (win > 0.0 && cell.is_finite()).then(|| cell * f64::from(face.units_per_em()) / win)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/stroke_font/kicad-stroke.ttf"
    ));

    #[test]
    fn a_cell_height_is_scaled_by_units_per_em_over_the_os2_cell() {
        let face = ttf_parser::Face::parse(FONT, 0).unwrap();
        let os2 = face.tables().os2.unwrap();
        let win = f64::from(os2.windows_ascender()) - f64::from(os2.windows_descender());
        let em = windows_cell_em(FONT, 0, 2.0).unwrap();
        assert_eq!(em, 2.0 * f64::from(face.units_per_em()) / win);
        assert_eq!(windows_cell_em(b"not a face", 0, 2.0), None);
    }
}
