use super::*;

const SFNT: &[u8] = include_bytes!("../../tests/fixtures/font_container/single-cff.otf");
const WOFF2: &[u8] = include_bytes!("../../tests/fixtures/font_container/single-cff.woff2");

#[test]
fn cff_normalization_preserves_tables_glyphs_metrics_and_original_identity() {
    let result = prepare_font_container(WOFF2).unwrap();
    assert_eq!(result.source_container(), "woff2");
    assert_eq!(result.sfnt_media_type(), "font/otf");
    assert_ne!(result.source_sha256(), result.sfnt_sha256());
    assert_eq!(result.source_sha256(), digest(WOFF2));
    let original = ttf_parser::Face::parse(SFNT, 0).unwrap();
    let decoded = ttf_parser::Face::parse(result.sfnt_bytes(), 0).unwrap();
    assert_eq!(original.units_per_em(), decoded.units_per_em());
    assert_eq!(original.number_of_glyphs(), decoded.number_of_glyphs());
    for tag in [
        b"CFF ", b"cmap", b"hmtx", b"hhea", b"maxp", b"OS/2", b"post", b"name",
    ] {
        let tag = ttf_parser::Tag::from_bytes(tag);
        assert_eq!(
            original.raw_face().table(tag),
            decoded.raw_face().table(tag)
        );
    }
    for index in 0..original.number_of_glyphs() {
        let glyph = ttf_parser::GlyphId(index);
        assert_eq!(
            original.glyph_hor_advance(glyph),
            decoded.glyph_hor_advance(glyph)
        );
        assert_eq!(
            original.glyph_bounding_box(glyph),
            decoded.glyph_bounding_box(glyph)
        );
    }
    let repeat = prepare_font_container(WOFF2).unwrap();
    assert_eq!(result.sfnt_bytes(), repeat.sfnt_bytes());
}

#[test]
fn passthrough_does_not_rewrite_authored_sfnt() {
    let result = prepare_font_container(SFNT).unwrap();
    assert_eq!(result.source_sha256(), result.sfnt_sha256());
    assert_eq!(result.sfnt_bytes(), SFNT);
}

#[test]
fn advisory_size_does_not_replace_reconstructed_table_size() {
    let mut container = WOFF2.to_vec();
    container[16..20].copy_from_slice(&1_u32.to_be_bytes());
    let decoded = prepare_font_container(&container).unwrap();
    assert!(decoded.sfnt_bytes().len() > 1);
    assert_eq!(
        decoded.sfnt_bytes(),
        prepare_font_container(WOFF2).unwrap().sfnt_bytes()
    );
}

#[test]
fn truncation_collections_transforms_and_invalid_brotli_refuse() {
    assert!(prepare_font_container(&WOFF2[..47]).is_err());
    let mut collection = WOFF2.to_vec();
    collection[4..8].copy_from_slice(b"ttcf");
    assert_eq!(
        prepare_font_container(&collection).unwrap_err().kind,
        FontContainerErrorKind::UnsupportedProfile
    );
    let mut transformed = WOFF2.to_vec();
    transformed[48] |= 64;
    assert_eq!(
        prepare_font_container(&transformed).unwrap_err().kind,
        FontContainerErrorKind::UnsupportedProfile
    );
    let mut corrupt = WOFF2.to_vec();
    corrupt[90..].fill(0);
    assert!(prepare_font_container(&corrupt).is_err());
}

#[test]
fn base128_overflow_and_truncated_custom_tags_are_bounded() {
    let mut malformed = WOFF2.to_vec();
    malformed[49..54].fill(255);
    assert!(prepare_font_container(&malformed).is_err());
    let mut custom = WOFF2[..50].to_vec();
    custom[48] = 63;
    let size = custom.len() as u32;
    custom[8..12].copy_from_slice(&size.to_be_bytes());
    assert!(prepare_font_container(&custom).is_err());
}
