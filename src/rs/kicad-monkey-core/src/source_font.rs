//! KiCad's explicit builtin font-name rule; no installed font fallback.

/// Match pinned FONT::GetFont's exact empty-or-KiCad Font prefix test.
pub fn is_builtin_stroke_font_face(face: &str) -> bool {
    face.is_empty() || face.starts_with("KiCad Font")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_font_keyword_and_raw_names_are_distinct() {
        for name in ["", "KiCad Font", "KiCad Font Legacy"] {
            assert!(is_builtin_stroke_font_face(name), "{name:?}");
        }
        for name in [" ", " KiCad Font", "kicad font", " NoInstalledFont "] {
            assert!(!is_builtin_stroke_font_face(name), "{name:?}");
        }
    }
}
