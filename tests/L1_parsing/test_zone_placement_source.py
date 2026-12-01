"""Source-owned placement presence and parsed KiCad keepout defaults."""

import copy

import pytest
from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_pcb_zone import Keepout, ZonePlacement


def board(placement="", keepout="(keepout)"):
    return KiCadPcb.from_string(f'''(kicad_pcb (version 20241229)
      (zone (layer "F.Cu") {keepout} {placement}
        (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1) (xy 0 1)))))''')


def test_parsed_keepout_defaults_follow_source_without_changing_constructor():
    source = board()
    before = copy.deepcopy(source.__dict__)
    keepout = source.zones[0].keepout
    assert (keepout.tracks, keepout.vias, keepout.copperpour) == ("not_allowed",) * 3
    assert (keepout.pads, keepout.footprints) == ("allowed", "allowed")
    assert Keepout().pads == Keepout().footprints == "not_allowed"
    parsed = KiCadPcb.from_string(source.to_string())
    assert parsed.zones[0].keepout == keepout
    assert source.__dict__ == before


@pytest.mark.parametrize("declarations,present,enabled,source_type,selector", [
    ('(sheetname " /S/ ")', False, False, "sheetname", " /S/ "),
    ('(enabled no) (sheetname "")', True, False, "sheetname", ""),
    ('(enabled yes) (component_class " X ")', True, True, "component_class", " X "),
    ('(enabled yes) (enabled no) (group "G")', True, False, "group", "G"),
    ('(enabled no) (enabled yes) (sheetname "S") (group "")', True, True, "group", ""),
])
def test_actual_placement_presence_order_and_selectors_survive_source_cycle(declarations, present, enabled, source_type, selector):
    source = board(f"(placement {declarations})")
    before = copy.deepcopy(source.__dict__)
    placement = source.zones[0].placement
    assert (placement.has_enabled, placement.enabled) == (present, enabled)
    assert (placement.source_type.value, placement.source) == (source_type, selector)
    parsed = KiCadPcb.from_string(source.to_string()).zones[0].placement
    assert parsed == placement
    assert source.__dict__ == before


@pytest.mark.parametrize("declaration", [
    "(enabled)", "(enabled yes extra)", '(enabled "yes")', "(enabled true)",
    "(enabled invalid)", "(enabled 1)", "(enabled (yes))", "enabled",
    '(unknown "X")', '(sheetname "S" extra)', '(group)', '(component_class 1)',
    '(enabled invalid) (enabled no)',
])
def test_malformed_source_placement_never_becomes_disabled(declaration):
    with pytest.raises(ValueError, match="zone placement"):
        board(f"(placement {declaration})")


def test_constructed_resolved_placement_still_authors_its_false_declaration():
    placement = ZonePlacement(enabled=False)
    assert placement.has_enabled
    assert ["enabled", "no"] in placement.to_sexp()


@pytest.mark.parametrize("declaration", [
    '(tracks)', '(tracks allowed extra)', '(tracks "allowed")',
    '(tracks invalid)', '(tracks 1)', '(tracks (allowed))',
    '(unknown allowed)', 'tracks',
    '(tracks invalid) (tracks allowed)', '(tracks allowed) (tracks invalid)',
])
def test_every_keepout_restriction_is_validated_before_effective_update(declaration):
    with pytest.raises(ValueError, match="keepout"):
        board(keepout=f"(keepout {declaration})")


def test_ordered_keepout_updates_and_repeated_stanza_constructor_defaults():
    source = board(keepout='(keepout (tracks allowed) (tracks not_allowed) (pads not_allowed)) (keepout (tracks allowed))')
    before = copy.deepcopy(source.__dict__)
    settings = source.zones[0].keepout
    assert settings.tracks == settings.pads == settings.footprints == "allowed"
    assert settings.vias == settings.copperpour == "not_allowed"
    assert KiCadPcb.from_string(source.to_string()).zones[0].keepout == settings
    assert source.__dict__ == before


def test_repeated_placement_stanzas_explicitly_refuse_unqualified_history():
    with pytest.raises(ValueError, match="zone placement repeated"):
        board('(placement (enabled no)) (placement (enabled yes))')
