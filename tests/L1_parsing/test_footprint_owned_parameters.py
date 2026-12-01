"""Actual library ownership and source-version custom-property classification."""

import copy

import pytest
from kicad_monkey import (
    FootprintPrimaryFieldCapabilityError,
    KiCadFootprint,
    is_standalone_footprint_custom_property,
    resolve_standalone_footprint_parameters,
)
from kicad_monkey.kicad_pcb_footprint import Footprint


def source(properties, version=20240108):
    marker = "" if version is None else f"(version {version})"
    return KiCadFootprint.from_string(f'(footprint "Owned" {marker} (layer "F.Cu") {properties})')


def test_exact_nonvisual_custom_properties_keep_value_presence_case_and_spaces():
    footprint = source('''(property "Foo" "first") (property "Foo" "last")
      (property "Empty" "") (property "MixedCase" "UPPER") (property "mixedcase" "lower")
      (property " Description " "user") (property "Foo Bar" "spaced") (property "foo_bar" "snake")''')
    before = copy.deepcopy(footprint.__dict__)
    assert resolve_standalone_footprint_parameters(footprint) == {
        "Foo": "last", "Empty": "", "MixedCase": "UPPER", "mixedcase": "lower",
        " Description ": "user", "Foo Bar": "spaced", "foo_bar": "snake",
    }
    assert footprint.__dict__ == before


@pytest.mark.parametrize("name", ["Reference", "Value", "Description", "Datasheet", "Footprint", "ki_fp_filters"])
@pytest.mark.parametrize("version", [20200101, 20240108])
def test_standard_and_always_reserved_names_are_not_library_user_attributes(name, version):
    assert resolve_standalone_footprint_parameters(source(f'(property "{name}" "system")', version)) == {}
    assert is_standalone_footprint_custom_property(name, file_version=version) is False


@pytest.mark.parametrize("name", ["ki_keywords", "ki_locked", "ki_description", "Sheetfile", "Sheet file", "Sheetname", "Sheet name"])
def test_legacy_system_fields_are_version_specific_not_reserved_prefixes(name):
    assert resolve_standalone_footprint_parameters(source(f'(property "{name}" "value")', 20200101)) == {}
    assert resolve_standalone_footprint_parameters(source(f'(property "{name}" "value")', 20240108)) == {name: "value"}
    assert is_standalone_footprint_custom_property(name, file_version=20230620)


def test_graphical_appearance_does_not_control_custom_property_storage():
    footprint = source('''(property "Visible" "label" (at 1 2) (layer "F.Fab")
      (effects (font (size 1 1)))) (property "Nonvisual" "note")''')
    assert resolve_standalone_footprint_parameters(footprint) == {"Visible": "label", "Nonvisual": "note"}


@pytest.mark.parametrize("version", [None, 0])
def test_unknown_actual_version_is_a_capability_outcome_for_present_properties(version):
    with pytest.raises(FootprintPrimaryFieldCapabilityError, match="positive file version"):
        resolve_standalone_footprint_parameters(source('(property "ki_description" "ambiguous")', version))


def test_no_property_bag_needs_no_guessed_version():
    assert resolve_standalone_footprint_parameters(source('', None)) == {}
    assert resolve_standalone_footprint_parameters(source('(property "Reference" "REF**") (property "Description" "standard")', None)) == {}


def test_stale_source_property_and_raw_snapshot_are_fatal():
    footprint = source('(property "Foo" "original")')
    footprint.properties[0].value = "EDITED"
    with pytest.raises(ValueError, match="stale"):
        resolve_standalone_footprint_parameters(footprint)


def test_board_occurrence_cannot_masquerade_as_owned_library_attributes():
    from kicad_monkey import parse_sexp
    footprint = Footprint.from_sexp(parse_sexp('(footprint "Owned" (property "Foo" "value"))'))
    with pytest.raises(TypeError, match="standalone"):
        resolve_standalone_footprint_parameters(footprint)
