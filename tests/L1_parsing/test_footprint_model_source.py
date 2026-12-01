"""Source facts mirrored by native footprint_typed_slice controls."""
import pytest

from kicad_monkey.kicad_model import EmbeddedFile, Model
from kicad_monkey.kicad_sexpr import parse_sexp


@pytest.mark.parametrize("spelling,expected", [("", None), ("hide", True),
    ("(hide)", True), ("(hide yes)", True), ("(hide no)", False)])
def test_model_visibility_opacity_and_legacy_offset_roundtrip(spelling, expected):
    source = parse_sexp(f'(model "body.wrl" {spelling} (opacity .25) (at (xyz 1 -2 3)))')
    model = Model.from_sexp(source)
    assert model.hidden is expected
    assert model.opacity == .25
    assert model.offset == (25.4, -50.8, 76.19999999999999)
    written = Model.from_sexp(model.to_sexp())
    assert (written.path, written.hidden, written.opacity, written.offset) == (model.path, expected, .25, model.offset)


@pytest.mark.parametrize("fields", ["(hide yes) (hide no)", "hide (hide yes)",
    "(hide invalid)", "(at (xyz 1 0 0)) (offset (xyz 1 0 0))",
    "(offset (xyz nan 1 1))", "(opacity inf)"])
def test_ambiguous_model_source_is_not_silently_last_wins(fields):
    with pytest.raises(ValueError):
        Model.from_sexp(parse_sexp(f'(model "body.step" {fields})'))


@pytest.mark.parametrize("data,presence", [("", "absent"), ("(data)", "empty"),
    ('(data "encoded")', "encoded")])
def test_embedded_declaration_keeps_absent_empty_and_encoded(data, presence):
    source = parse_sexp(f'(file (name "body.step") (type model) {data})')
    file = EmbeddedFile.from_sexp(source)
    assert file.data_presence == presence
    assert EmbeddedFile.from_sexp(file.to_sexp()).data_presence == presence
