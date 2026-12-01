"""Exact acquired project strings, without changing legacy coercive views."""
import copy

import pytest
from kicad_monkey import KiCadProject


def test_exact_strings_preserve_presence_case_spaces_and_snapshot():
    raw = {"text_variables": {"REV": "", "Rev": "A", " spaced key ": " exact value ", " ": " "}}
    project = KiCadProject.from_json_dict(raw)
    before = copy.deepcopy(project.__dict__)
    actual = project.exact_source_text_variables()
    assert actual == tuple(raw["text_variables"].items())
    assert project.__dict__ == before
    project.raw["text_variables"]["REV"] = "later"
    assert actual[0] == ("REV", "")


@pytest.mark.parametrize("raw", [{}, {"text_variables": {}}])
def test_missing_and_empty_variables_are_empty(raw):
    assert KiCadProject.from_json_dict(raw).exact_source_text_variables() == ()


@pytest.mark.parametrize("value", [None, False, 0, 1, [], {}])
def test_nonstring_values_refuse_without_changing_legacy_coercion(value):
    project = KiCadProject.from_json_dict({"text_variables": {"BAD": value}})
    expected_legacy = str(value or "")
    before = copy.deepcopy(project.__dict__)
    assert project.get_text_variable("BAD") == expected_legacy
    with pytest.raises(TypeError, match="values must be strings"):
        project.exact_source_text_variables()
    assert project.__dict__ == before


@pytest.mark.parametrize("container", [None, False, 0, "x", [], ["x"]])
def test_raw_container_refuses_without_typed_fallback(container):
    project = KiCadProject.from_json_dict({"text_variables": {"VALID": "typed"}})
    project.raw["text_variables"] = container
    with pytest.raises(TypeError, match="must be an object"):
        project.exact_source_text_variables()
    assert project.text_variables == {"VALID": "typed"}


def test_empty_names_refuse_without_trim_or_merge():
    project = KiCadProject.from_json_dict({"text_variables": {"": "value"}})
    with pytest.raises(ValueError, match="nonempty strings"):
        project.exact_source_text_variables()
