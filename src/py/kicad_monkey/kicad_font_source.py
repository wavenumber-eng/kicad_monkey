"""Source font classification, without installed-font lookup or name rewriting."""

from ._api_markers import public_api


@public_api
def is_builtin_stroke_font_face(face: str | None) -> bool:
    """Match KiCad FONT::GetFont's empty or exact KiCad Font prefix rule."""
    if face is None:
        return True
    if not isinstance(face, str):
        raise TypeError("font face must be a source string or None")
    return face == "" or face.startswith("KiCad Font")
