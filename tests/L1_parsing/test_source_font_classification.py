"""Pinned Source font keywords classify without rewriting the actual face."""

import copy

import pytest
from kicad_monkey import KiCadFootprint, is_builtin_stroke_font_face


@pytest.mark.parametrize("face,expected", [
    (None, True), ("", True), ("KiCad Font", True), ("KiCad Font Legacy", True),
    (" ", False), (" KiCad Font", False), ("kicad font", False), (" Named ", False),
])
def test_actual_font_face_is_classified_without_source_name_mutation(face, expected):
    declaration = "" if face is None else f'(face "{face}")'
    raw = KiCadFootprint.from_string(f'''(footprint "Font" (version 20241229) (layer "F.Cu")
      (fp_text user "X" (at 0 0) (layer "F.SilkS")
        (effects (font {declaration} (size 1 1)))))''')
    before = copy.deepcopy(raw.__dict__)
    # The existing DTO uses None for an explicitly empty face too; the exact
    # original declaration remains in the unchanged Source snapshot.
    assert raw.fp_texts[0].effects.font.face == (face if face else None)
    assert is_builtin_stroke_font_face(face) is expected
    assert is_builtin_stroke_font_face(raw.fp_texts[0].effects.font.face) is expected
    assert raw.__dict__ == before


def test_nonstring_source_font_names_are_not_coerced():
    with pytest.raises(TypeError):
        is_builtin_stroke_font_face(1)
