"""Repeated Source attr declarations accumulate; token acquisition stays exact."""

import copy

import pytest
from kicad_monkey.kicad_pcb_footprint import Footprint
from kicad_monkey.kicad_sexpr import parse_sexp


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        ("", []),
        ("(attr)", []),
        ("(attr smd) (attr dnp)", ["smd", "dnp"]),
        ("(attr dnp) (attr smd)", ["dnp", "smd"]),
        ("(attr smd dnp) (attr)", ["smd", "dnp"]),
        ("(attr) (attr smd dnp)", ["smd", "dnp"]),
        (
            "(attr exclude_from_bom) (attr exclude_from_pos_files)",
            ["exclude_from_bom", "exclude_from_pos_files"],
        ),
        (
            "(attr exclude_from_pos_files) (attr exclude_from_bom)",
            ["exclude_from_pos_files", "exclude_from_bom"],
        ),
        ("(attr dnp dnp) (attr dnp)", ["dnp", "dnp", "dnp"]),
    ],
)
def test_repeated_attribute_membership_and_source_immutability(body, expected):
    source = parse_sexp(f'(footprint "Test" (layer "F.Cu") {body})')
    before = copy.deepcopy(source)
    footprint = Footprint.from_sexp(source)
    assert footprint.attr == expected
    assert footprint.is_dnp == ("dnp" in expected)
    assert footprint.is_excluded_from_bom == ("exclude_from_bom" in expected)
    assert footprint.is_excluded_from_pos_files == (
        "exclude_from_pos_files" in expected
    )
    assert source == before


def test_single_stanza_opaque_tokens_and_authored_constructor_are_unchanged():
    source = parse_sexp(
        '(footprint "Test" (attr smd dnp dnp opaque DNP " quoted " 17 (nested dnp)))'
    )
    before = copy.deepcopy(source)
    footprint = Footprint.from_sexp(source)
    assert footprint.attr == source[2][1:]
    assert source == before
    authored = Footprint(library_link="Authored", attr=["opaque", "dnp", "dnp"])
    assert authored.attr == ["opaque", "dnp", "dnp"]
    assert authored.is_dnp is True
