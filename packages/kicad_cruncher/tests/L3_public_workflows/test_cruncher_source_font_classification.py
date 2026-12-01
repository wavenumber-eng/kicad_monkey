"""Cruncher consumes the owning public Source helper through its normal dependency."""

from kicad_monkey import KiCadFootprint, is_builtin_stroke_font_face


def test_cruncher_public_source_dependency_preserves_exact_font_keyword():
    source = KiCadFootprint.from_string('''(footprint "Font" (version 20241229)
      (layer "F.Cu") (fp_text user "X" (at 0 0) (layer "F.SilkS")
        (effects (font (face "KiCad Font") (size 1 1)))))''')
    assert is_builtin_stroke_font_face(source.fp_texts[0].effects.font.face)
    assert not is_builtin_stroke_font_face(" KiCad Font")
