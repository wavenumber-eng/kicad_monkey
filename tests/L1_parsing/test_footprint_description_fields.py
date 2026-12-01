"""Description source role, presence and exact declaration history."""

import copy

import pytest
from kicad_monkey import (
    FootprintPrimaryFieldCapabilityError,
    KiCadFootprint,
    footprint_primary_field_source,
    footprint_primary_property_name,
    resolve_footprint_primary_fields,
    resolve_footprint_primary_values,
)


def source(children, version=20240108):
    return KiCadFootprint.from_string(
        f'(footprint "A" (version {version}) (layer "F.Cu") {children})'
    )


@pytest.mark.parametrize("value", ["", "EXACT"])
@pytest.mark.parametrize("hidden", [False, True])
def test_description_presence_owner_and_raw_custom_names(value, hidden):
    fp = source(f'''(descr "LIBRARY")
      (property "Description" "{value}" (at 1 2 150) (layer "F.SilkS")
        (hide {'yes' if hidden else 'no'}) (effects (font (size 1 2))))
      (property "description" "LOWER") (property " Description " "SPACED")''')
    before = copy.deepcopy(fp.__dict__)
    assert resolve_footprint_primary_values(fp) == {"Description": value}
    (field,) = resolve_footprint_primary_fields(fp, field_name="Description")
    assert (field.name, field.value, field.hide, field.graphical) == ("Description", value, hidden, True)
    assert footprint_primary_field_source(fp, "Description") == ("property", 0)
    assert [footprint_primary_property_name(fp, index) for index in range(3)] == ["Description", None, None]
    assert fp.__dict__ == before


def test_description_history_retains_one_effective_owner_with_inherited_style():
    fp = source('''(property "Description" "OLD" (at 1 2 20) (layer "F.SilkS")
      (effects (font (face "NoInstalledFont") (size 2 3) bold)))
      (property "Description" "NEW" (at 3 4 -30) (layer "F.Fab"))''')
    before = copy.deepcopy(fp.__dict__)
    (field,) = resolve_footprint_primary_fields(fp)
    assert (field.name, field.value, field.at_x, field.at_y, field.at_angle) == ("Description", "NEW", 3, 4, -30)
    assert field.effects.font.face == "NoInstalledFont" and field.effects.font.bold
    assert footprint_primary_field_source(fp, "Description") == ("property", 1)
    assert fp.__dict__ == before


@pytest.mark.parametrize("version,primary", [(20230619, True), (20230620, False)])
@pytest.mark.parametrize("value", ["", "LEGACY"])
def test_legacy_description_alias_is_scalar_only_and_source_version_owned(version, primary, value):
    fp = source(f'(property "ki_description" "{value}")', version)
    before = copy.deepcopy(fp.__dict__)
    assert resolve_footprint_primary_values(fp) == ({"Description": value} if primary else {})
    assert footprint_primary_property_name(fp, 0) == ("Description" if primary else None)
    fields = resolve_footprint_primary_fields(fp)
    assert len(fields) == int(primary)
    if fields:
        assert fields[0].name == "Description" and fields[0].graphical is False
    assert fp.__dict__ == before


@pytest.mark.parametrize("last_alias", [False, True])
def test_legacy_description_scalar_update_preserves_existing_field_state(last_alias):
    full = '(property "Description" "EXACT" (at 1 2 20) (layer "F.Fab") (hide no))'
    alias = '(property "ki_description" "LEGACY")'
    fp = source(full + alias if last_alias else alias + full, 20200101)
    (field,) = resolve_footprint_primary_fields(fp)
    assert field.value == ("LEGACY" if last_alias else "EXACT")
    assert field.graphical and field.at_angle == 20 and field.hide is False
    assert resolve_footprint_primary_values(fp)["Description"] == field.value


def test_description_stale_cache_omits_only_graphical_capability_and_retains_scalar():
    fp = source('''(property "Description" "OLD" (at 1 2) (layer "F.SilkS")
      (effects (font (face "NoInstalledFont") (size 1 1)))
      (render_cache "OLD" 0 (polygon (pts (xy 0 0) (xy 1 0) (xy 0 1)))))
      (property "Description" "NEW" (at 1 2) (layer "F.SilkS"))''')
    before = copy.deepcopy(fp.__dict__)
    assert resolve_footprint_primary_values(fp) == {"Description": "NEW"}
    with pytest.raises(FootprintPrimaryFieldCapabilityError, match="original input proof"):
        resolve_footprint_primary_fields(fp, field_name="Description")
    assert fp.__dict__ == before


def test_legacy_description_invalid_graphical_tail_and_mutated_history_are_fatal():
    fp = source('(property "ki_description" "OLD" (at 1 2))', 20200101)
    with pytest.raises(ValueError, match="only its scalar"):
        resolve_footprint_primary_values(fp)
    fp = source('(property "Description" "OLD")')
    fp.properties[0].value = "MUTATED"
    with pytest.raises(ValueError, match="mutated"):
        resolve_footprint_primary_values(fp)
