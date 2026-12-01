"""Footprint plot request contract and primary-field behaviour."""

from __future__ import annotations

import json
from pathlib import Path

import msgspec
import pytest

from kicad_monkey.contracts.generated import (
    decode_footprint_plot_request_a0,
)
from kicad_monkey.kicad_footprint import KiCadFootprint
from kicad_monkey.kicad_footprint_to_ir import footprint_to_ir


SOURCES_PATH = (
    Path(__file__).resolve().parent / "vectors" / "footprint_primary_field_sources.json"
)


def test_footprint_plot_request_requires_points_and_accepts_optional_text_budgets() -> None:
    request = {
        "type": "kicad_monkey.footprint_plot.request",
        "version": "a0",
        "max_source_bytes": "4096",
        "max_output_bytes": "4096",
        "max_depth": 32,
        "max_metadata_forms": 32,
        "max_text_carriers": 32,
        "max_text_bytes": "4096",
        "max_operations": 32,
        "max_points": 128,
    }
    decoded = decode_footprint_plot_request_a0(json.dumps(request).encode())
    assert decoded.max_points == 128
    assert decoded.max_text_carriers == 32
    assert decoded.max_text_bytes == "4096"
    legacy = dict(request)
    del legacy["max_text_carriers"]
    del legacy["max_text_bytes"]
    decode_footprint_plot_request_a0(json.dumps(legacy).encode())
    del legacy["max_points"]
    with pytest.raises(msgspec.ValidationError):
        decode_footprint_plot_request_a0(json.dumps(legacy).encode())


def test_legacy_monkey_primary_color_history_preserves_raw_and_plotter_views():
    import copy

    from kicad_monkey import kicad_footprint_primary_fields as reducer

    colored = '(fp_text reference "OLD" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1) (color 10 20 30 .5))))'
    update = '(property "Reference" "NEW" (at 0 0) (layer "F.SilkS"))'
    partial = '(property "Reference" "PARTIAL" (effects (font (thickness .2))))'
    replacement = (
        '(property "Reference" "COLOR" (effects (font (color -10 300 30 128))))'
    )
    reset = '(fp_text reference "RESET" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1))))'
    for children, expected in [
        (colored + update, (10, 20, 30, 0.5)),
        (colored + update + partial, (10, 20, 30, 0.5)),
        (colored + replacement, (-10, 300, 30, 128)),
        (replacement + reset, None),
        (reset + colored, (10, 20, 30, 0.5)),
    ]:
        footprint = KiCadFootprint.from_string(
            f'(footprint "A" (version 20240108) (layer "F.Cu") {children})'
        )
        original = copy.deepcopy(footprint.__dict__)
        (field,) = reducer.resolve_footprint_primary_fields(footprint)
        assert field.effects.font.color == expected
        assert footprint.__dict__ == original
        if children.startswith(colored):
            assert footprint.fp_texts[0].effects.font.color == (10, 20, 30, 0.5)

    for rgba, expected in [
        ("10 20 30 .5", "#0A141E80"),
        ("-10 300 30 128", "#00FF1E80"),
    ]:
        footprint = KiCadFootprint.from_string(
            f'(footprint "A" (version 20240108) (layer "F.Cu") (property "Reference" "R1" (at 0 0) (layer "F.SilkS") (effects (font (size 1 1) (color {rgba})))))'
        )
        document = footprint_to_ir(footprint).to_dict()
        colors = [
            op["color"]
            for record in document["records"]
            for op in record["operations"]
            if op["kind"] == "Text"
        ]
        assert colors == [expected]


@pytest.mark.parametrize(
    "color",
    [
        "(color)",
        "(color 1 2 3)",
        "(color 1 2 3 .5 9)",
        "(color 1.5 2 3 .5)",
        '(color "1" 2 3 .5)',
        "(color 1 2 3 nan)",
        "(color 9223372036854775808 2 3 .5)",
        "(color 1 2 3 .5 (future 9))",
        "color",
    ],
)


def test_primary_color_validity_is_checked_before_capability_recovery(color):
    from kicad_monkey import kicad_footprint_primary_fields as reducer
    from kicad_monkey.kicad_footprint_to_ir import footprint_to_record

    children = (
        '(property "Reference" "OLD" (at 0 0) (layer "F.SilkS") (effects (font (unknown 1))))'
        + f'(property "Reference" "BAD" (effects (font {color})))'
    )
    errors = []
    with pytest.raises(ValueError) as caught:
        footprint = KiCadFootprint.from_string(
            f'(footprint "A" (version 20240108) (layer "F.Cu") {children})'
        )
        footprint_to_record(footprint, primary_errors=errors)
    assert not isinstance(caught.value, reducer.FootprintPrimaryFieldCapabilityError)
    assert errors == []


@pytest.mark.parametrize(
    "effects",
    [
        "(effects (font (color 1 2 3 .5) (color 4 5 6 .6)))",
        "(effects (font (color 1 2 3 .5)) (font (color 4 5 6 .6)))",
        "(effects (font (color 1 2 3 .5))) (effects (font (color 4 5 6 .6)))",
        "(effects (font (color 1 2 3 .5) (future 1)))",
    ],
)


def test_primary_color_keeps_duplicate_and_unknown_attribute_refusals(effects):
    from kicad_monkey import kicad_footprint_primary_fields as reducer

    footprint = KiCadFootprint.from_string(
        f'(footprint "A" (version 20240108) (layer "F.Cu") (property "Reference" "R1" (at 0 0) (layer "F.SilkS") {effects}))'
    )
    with pytest.raises(reducer.FootprintPrimaryFieldCapabilityError):
        reducer.resolve_footprint_primary_fields(footprint)


def test_shared_text_vectors_keep_accepted_primary_history_and_color_coverage():
    """The old Source stays intact; winners and color each have a real witness."""
    from kicad_monkey import kicad_footprint_primary_fields as reducer

    sources = json.loads(SOURCES_PATH.read_text(encoding="utf-8"))["sources"]
    footprint = KiCadFootprint.from_string(
        sources["standalone-properties-text-and-text-box"]
    )
    fields = {
        field.name: field
        for field in reducer.resolve_footprint_primary_fields(footprint)
    }
    assert fields["Reference"].value == fields["Value"].value == "raw"
    assert (
        fields["Reference"].at_x,
        fields["Reference"].at_y,
        fields["Reference"].at_angle,
    ) == (3, 4, 15)
    assert (
        fields["Reference"].effects.font.size_x,
        fields["Reference"].effects.font.size_y,
    ) == (1, 1)
    assert fields["Reference"].effects.font.color is None
    assert (
        not fields["Reference"].effects.font.bold
        and not fields["Reference"].effects.font.italic
    )
    assert fields["Value"].layer == "F.Fab" and not fields["Value"].hide
    authored = next(prop for prop in footprint.properties if prop.name == "Reference")
    assert authored.value == "R${Value}" and authored.effects.font.color == (
        10,
        20,
        30,
        0.5,
    )
    assert [
        op["text"]
        for op in footprint_to_ir(footprint).to_dict()["records"][0]["operations"]
        if op["kind"] == "Text"
    ][:3] == ["raw", "raw", "${Note}"]

    edges = KiCadFootprint.from_string(
        sources["standalone-text-alias-and-polygon-box-edges"]
    )
    assert [(p.name, p.value) for p in edges.properties] == [
        ("reference", "LOW"),
        ("value", "lowv"),
    ]
    assert reducer.resolve_footprint_primary_values(edges) == {
        "Reference": "raw",
        "Value": "raw",
    }

    colored = KiCadFootprint.from_string(
        sources["unshadowed-primary-color-read-compatibility"]
    )
    colors = footprint_to_ir(colored).to_dict()["records"][0]["operations"]
    assert len(colors) == 1
    assert (
        colors[0]["text"],
        colors[0]["color"],
        colors[0]["bold"],
        colors[0]["italic"],
        colors[0]["orient_deg"],
    ) == ("R${Value}", "#0A141E80", True, True, 30)
