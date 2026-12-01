"""Actual-source effective primary fields, immutable raw history and capabilities."""

import copy

import pytest
from kicad_monkey import kicad_footprint_primary_fields as reducer
from kicad_monkey.kicad_footprint import KiCadFootprint
from kicad_monkey.kicad_fp_text import FpText
from kicad_monkey.kicad_pcb_footprint import Footprint
from kicad_monkey.kicad_property import Property


def source(children, version=20240108):
    return KiCadFootprint.from_string(
        f'(footprint "A" (version {version}) (layer "F.Cu") {children})'
    )


LEGACY = """(fp_text reference "OLD" (at 1 2 20) (layer "B.SilkS") hide
    (effects (font (face "Arial") (size 2 3) (thickness .2) bold italic)
      (justify left top mirror)))"""
PROPERTY = """(property "Reference" "NEW" (at 3 4 45) (layer "F.Fab"))"""


@pytest.mark.parametrize(
    "children,value,font,layer",
    [
        (LEGACY + PROPERTY, "NEW", "Arial", "F.Fab"),
        (PROPERTY + LEGACY, "OLD", "Arial", "B.SilkS"),
    ],
)
def test_source_order_and_whole_replacement(children, value, font, layer):
    fp = source(children)
    before = copy.deepcopy(fp.__dict__)
    (field,) = reducer.resolve_footprint_primary_fields(fp)
    assert (
        field.value == value
        and field.effects.font.face == font
        and field.layer == layer
    )
    assert reducer.resolve_footprint_primary_values(fp) == {"Reference": value}
    assert fp.__dict__ == before
    assert reducer.footprint_primary_field_source(fp, "Reference") == (
        "property" if value == "NEW" else "fp_text",
        0,
    )


@pytest.mark.parametrize("version,hidden", [(20230619, True), (20230620, False)])
def test_property_visibility_version_and_absent_effect_inheritance(version, hidden):
    fp = source(LEGACY + PROPERTY, version)
    (field,) = reducer.resolve_footprint_primary_fields(fp)
    assert field.hide is hidden
    assert field.effects.font.bold and field.effects.font.italic
    assert (field.effects.font.size_x, field.effects.font.size_y) == (3, 2)
    assert field.effects.justify == ["left", "top", "mirror"]


def test_partial_effects_preserve_font_leaves_but_reset_size_and_justify():
    fp = source(
        LEGACY + PROPERTY[:-1] + " (effects (font (thickness .3) (bold no)) (hide no)))"
    )
    (field,) = reducer.resolve_footprint_primary_fields(fp)
    assert field.effects.font.face == "Arial" and field.effects.font.italic
    assert not field.effects.font.bold
    assert (field.effects.font.size_x, field.effects.font.size_y) == (1.524, 1.524)
    assert field.effects.font.thickness == 0.3 and field.effects.justify == []
    assert field.hide is False


def test_raw_exact_names_do_not_promote_custom_space_or_lowercase_fields():
    fp = source(
        PROPERTY + '(property " Reference " "SPACE") (property "reference" "LOWER")'
    )
    assert reducer.resolve_footprint_primary_values(fp) == {"Reference": "NEW"}
    assert [p.value for p in fp.properties] == ["NEW", "SPACE", "LOWER"]


def test_metadata_only_empty_value_is_present_without_drawable_owner():
    fp = source('(property "Reference" "")')
    assert reducer.resolve_footprint_primary_values(fp) == {"Reference": ""}
    (field,) = reducer.resolve_footprint_primary_fields(fp)
    assert field.value == "" and not field.graphical
    assert reducer.footprint_primary_field_source(fp, "Value") is None


@pytest.mark.parametrize("mutation", ["typed_value", "raw_order", "family_order"])
def test_mutated_parsed_history_fails_explicitly(mutation):
    fp = source(PROPERTY + LEGACY + PROPERTY.replace('"NEW"', '"LAST"'))
    if mutation == "typed_value":
        fp.properties[0].value = "EDIT"
    elif mutation == "raw_order":
        fp._raw_sexp[-1], fp._raw_sexp[-2] = fp._raw_sexp[-2], fp._raw_sexp[-1]
    else:
        fp.properties.reverse()
    with pytest.raises(ValueError, match="stale|mutated"):
        reducer.resolve_footprint_primary_fields(fp)


def test_single_family_resolved_inputs_supported_and_mixed_ambiguous_inputs_refused():
    fp = Footprint(
        library_link="A",
        properties=[Property("Reference", "A"), Property("Reference", "B")],
    )
    assert reducer.resolve_footprint_primary_values(fp) == {"Reference": "B"}
    fp.fp_texts = [FpText("reference", "C", 0, 0)]
    with pytest.raises(ValueError, match="original source order"):
        reducer.resolve_footprint_primary_values(fp)


def test_old_cache_never_gets_rebound_to_updated_style_and_scalar_survives():
    cached = (
        LEGACY[:-1]
        + ' (render_cache "OLD" 20 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))))'
    )
    fp = source(cached + PROPERTY)
    before = copy.deepcopy(fp.__dict__)
    assert reducer.resolve_footprint_primary_values(fp) == {"Reference": "NEW"}
    with pytest.raises(ValueError, match="original input proof"):
        reducer.resolve_footprint_primary_fields(fp, field_name="Reference")
    assert fp.__dict__ == before and fp.fp_texts[0].render_cache is not None


def test_source_order_helper_covers_custom_property_and_user_text_interleaving():
    fp = source(
        '(property "Custom" "A")'
        + LEGACY
        + '(fp_text user "U" (at 0 0) (layer "F.SilkS"))'
        + PROPERTY
    )
    assert reducer.footprint_text_source_order(fp) == (
        ("property", 0),
        ("fp_text", 0),
        ("fp_text", 1),
        ("property", 1),
    )


@pytest.mark.parametrize("scope", ["standalone", "board"])
def test_plotter_emits_one_effective_primary_and_alias_uses_that_value(scope):
    from kicad_monkey.kicad_footprint_to_ir import footprint_to_record
    from kicad_monkey.kicad_pcb import KiCadPcb
    from kicad_monkey.kicad_pcb_to_ir import pcb_footprint_to_record

    children = (
        PROPERTY
        + LEGACY.replace(" hide", "")
        + """(fp_text user "%R" (at 0 0) (layer "F.SilkS")
      (effects (font (size 1 1))))"""
    )
    if scope == "standalone":
        fp = source(children)
        record = footprint_to_record(fp)
    else:
        fp = KiCadPcb.from_string(
            f'(kicad_pcb (version 20240108) (footprint "A" (layer "F.Cu") {children}))'
        ).footprints[0]
        record = pcb_footprint_to_record(fp)
        assert record.extras["reference"] == "OLD"
    text = [op.payload["text"] for op in record.operations if "text" in op.payload]
    assert text == ["OLD", "OLD"]
    if scope == "board":
        assert record.operations[0].payload["data_ref"] == "fp_text"
        assert record.operations[0].payload["object_id"] == "reference:0"
        assert record.operations[1].payload["object_id"] == "user:1"


@pytest.mark.parametrize("mutation", ["typed", "raw_bool"])
def test_recovery_never_suppresses_stale_source_or_malformed_boolean(mutation):
    from kicad_monkey.kicad_footprint_to_ir import footprint_to_record

    fp = source(
        PROPERTY
        + (
            ' (property "Value" "V" (at 0 0) (layer "F.Fab") (hide invalid))'
            if mutation == "raw_bool"
            else ""
        )
    )
    if mutation == "typed":
        fp.properties[0].value = "EDIT"
    errors = []
    with pytest.raises(ValueError) as caught:
        footprint_to_record(fp, primary_errors=errors)
    assert not isinstance(caught.value, reducer.FootprintPrimaryFieldCapabilityError)
    assert errors == []


@pytest.mark.parametrize("scope", ["standalone", "board"])
@pytest.mark.parametrize(
    "at,flags,hidden,bold,italic,unlocked,angle",
    [
        ("0 0", "(hide true)", True, False, False, False, 0),
        ("0 0", "(hide false)", False, False, False, False, 0),
        (
            "0 0",
            "(effects (font (size 1 1) (bold true) (italic false)))",
            False,
            True,
            False,
            False,
            0,
        ),
        (
            "0 0",
            "(effects (font (size 1 1) (bold false) (italic true)))",
            False,
            False,
            True,
            False,
            0,
        ),
        ("0 0", "(unlocked yes)", False, False, False, True, 0),
        ("0 0", "(unlocked no)", False, False, False, False, 0),
        ("0 0 unlocked", "", False, False, False, True, 0),
        ("0 0 150 unlocked", "", False, False, False, True, 150),
        ("0 0 150 unlocked", "(unlocked no)", False, False, False, False, 150),
    ],
)
def test_source_boolean_dialects_and_inline_legacy_rotation_flags(
    scope, at, flags, hidden, bold, italic, unlocked, angle
):
    from kicad_monkey.kicad_pcb import KiCadPcb

    children = f'(fp_text reference "A" (at {at}) (layer "F.SilkS" knockout) {flags})'
    fp = (
        source(children)
        if scope == "standalone"
        else KiCadPcb.from_string(
            f'(kicad_pcb (version 20240108) (footprint "A" (layer "F.Cu") {children}))'
        ).footprints[0]
    )
    before = copy.deepcopy(fp.__dict__)
    (field,) = reducer.resolve_footprint_primary_fields(fp)
    assert (
        field.hide,
        field.effects.font.bold,
        field.effects.font.italic,
        field.unlocked,
        field.at_angle,
        field.knockout,
    ) == (hidden, bold, italic, unlocked, angle, True)
    assert fp.__dict__ == before


@pytest.mark.parametrize("scope", ["standalone", "board"])
@pytest.mark.parametrize(
    "layout",
    [
        '(at 0 0 45 bogus) (layer "F.SilkS")',
        '(at 0 0 45 unlocked bogus) (layer "F.SilkS")',
        '(at 0 0) (layer "F.SilkS" bogus)',
        '(at 0 0) (layer "F.SilkS" knockout bogus)',
        '(at 0 0) (layer "F.SilkS") (unlocked true)',
        '(at 0 0) (layer "F.SilkS") (unlocked false)',
        '(at 0 0) (layer "F.SilkS") (unlocked)',
        '(at 0 0) (layer "F.SilkS") (hide "true")',
    ],
)
def test_malformed_layout_or_strict_boolean_precedes_unsupported_font_recovery(
    scope, layout
):
    from kicad_monkey.kicad_footprint_to_ir import footprint_to_record
    from kicad_monkey.kicad_pcb import KiCadPcb
    from kicad_monkey.kicad_pcb_to_ir import pcb_footprint_to_record

    children = f'(property "Reference" "A" {layout} (effects (font (unknown 1))))'
    errors = []
    with pytest.raises(ValueError) as caught:
        if scope == "standalone":
            fp, plotter = source(children), footprint_to_record
        else:
            fp = KiCadPcb.from_string(
                f'(kicad_pcb (version 20240108) (footprint "A" {children}))'
            ).footprints[0]
            plotter = pcb_footprint_to_record
        plotter(fp, primary_errors=errors)
    assert not isinstance(caught.value, reducer.FootprintPrimaryFieldCapabilityError)
    assert errors == []


def test_effective_latest_cache_keeps_authored_owner_and_cache_facts():
    cached = (
        PROPERTY[:-1]
        + ' (effects (font (size 1 1))) (render_cache "NEW" 45 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))))'
    )
    fp = source(LEGACY + cached)
    before = copy.deepcopy(fp.__dict__)
    (field,) = reducer.resolve_footprint_primary_fields(fp)
    assert field.render_cache == fp.properties[0].render_cache
    assert field._raw_sexp is fp.properties[0]._raw_sexp
    assert reducer.footprint_primary_field_source(fp, "Reference") == ("property", 0)
    assert fp.__dict__ == before


@pytest.mark.parametrize("scope", ["standalone", "board"])
def test_nonzero_source_root_partial_placement_is_explicitly_unqualified(scope):
    from kicad_monkey.kicad_pcb import KiCadPcb

    children = LEGACY + '(property "Reference" "NEW" (layer "F.Fab"))'
    actual = (
        f'(footprint "A" (version 20240108) (layer "F.Cu") (at 10 20 90) {children})'
    )
    fp = (
        KiCadFootprint.from_string(actual)
        if scope == "standalone"
        else KiCadPcb.from_string(
            f"(kicad_pcb (version 20240108) {actual})"
        ).footprints[0]
    )
    before = copy.deepcopy(fp.__dict__)
    assert reducer.resolve_footprint_primary_values(fp) == {"Reference": "NEW"}
    with pytest.raises(
        reducer.FootprintPrimaryFieldCapabilityError, match="source frame replay"
    ):
        reducer.resolve_footprint_primary_fields(fp, field_name="Reference")
    assert fp.__dict__ == before


@pytest.mark.parametrize(
    "attribute",
    [
        "hide (hide no)",
        "(effects (font bold (bold no)))",
        "(effects (font (unknown 1)))",
    ],
)
def test_unqualified_duplicates_and_unknown_styles_preserve_scalar_and_raw_records(
    attribute,
):
    fp = source(PROPERTY[:-1] + " " + attribute + ")")
    before = copy.deepcopy(fp.__dict__)
    assert reducer.resolve_footprint_primary_values(fp) == {"Reference": "NEW"}
    with pytest.raises(reducer.FootprintPrimaryFieldCapabilityError, match="qualified"):
        reducer.resolve_footprint_primary_fields(fp)
    assert fp.__dict__ == before


@pytest.mark.parametrize("scope", ["standalone", "board"])
def test_explicit_plotter_recovery_keeps_value_other_primary_and_pad_without_old_glyphs(
    scope,
):
    from kicad_monkey.kicad_footprint_to_ir import footprint_to_record
    from kicad_monkey.kicad_pcb import KiCadPcb
    from kicad_monkey.kicad_pcb_to_ir import pcb_footprint_to_record

    cached = (
        LEGACY[:-1]
        + ' (render_cache "OLD" 20 (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))))'
    )
    children = (
        cached
        + PROPERTY
        + """(property "Value" "GOOD" (at 0 0) (layer "F.SilkS")
      (effects (font (size 1 1)))) (pad "1" smd rect (at 0 0) (size 1 2) (layers "F.Cu"))"""
    )
    if scope == "standalone":
        fp, plotter = source(children), footprint_to_record
    else:
        fp = KiCadPcb.from_string(
            f'(kicad_pcb (version 20240108) (footprint "A" (layer "F.Cu") {children}))'
        ).footprints[0]
        plotter = pcb_footprint_to_record
    with pytest.raises(ValueError, match="original input proof"):
        plotter(fp)
    errors = []
    record = plotter(fp, primary_errors=errors)
    assert len(errors) == 1 and "original input proof" in str(errors[0])
    assert reducer.resolve_footprint_primary_values(fp) == {
        "Reference": "NEW",
        "Value": "GOOD",
    }
    assert [op.payload["text"] for op in record.operations if "text" in op.payload] == [
        "GOOD"
    ]
    from kicad_monkey.kicad_plotter_ir import KiCadPlotterOpKind

    pads = [
        op for op in record.operations if op.kind == KiCadPlotterOpKind.FLASH_PAD_RECT
    ]
    assert len(pads) == 1 and pads[0].payload["size_x_nm"] == 1_000_000


@pytest.mark.parametrize("scope", ["standalone", "board"])
@pytest.mark.parametrize(
    "children",
    [
        PROPERTY[:-1]
        + " (effects (font (size 1 1))) (effects (font (size 1 1))) (hide invalid))",
        PROPERTY[:-1] + " (effects (font (unknown 1))) (hide yes extra))",
        PROPERTY[:-1] + " (effects (font (size 1 1))) (effects (font (bold invalid))))",
        PROPERTY[:-1]
        + " (effects (font (unknown 1))))"
        + '(property "Reference" "LATER" (hide invalid))',
        PROPERTY[:-1]
        + " (effects (font (unknown 1))))"
        + '(property "Value" "LATER" (effects (font (size inf 1))))',
        PROPERTY[:-1]
        + " (effects (font (size 1 1))) (effects (font (thickness nan))))",
    ],
)
def test_capability_recovery_never_hides_later_recognized_malformed_source(
    scope, children
):
    from kicad_monkey.kicad_footprint_to_ir import footprint_to_record
    from kicad_monkey.kicad_pcb import KiCadPcb
    from kicad_monkey.kicad_pcb_to_ir import pcb_footprint_to_record

    errors = []
    with pytest.raises(ValueError) as caught:
        if scope == "standalone":
            fp, plotter = source(children), footprint_to_record
        else:
            fp = KiCadPcb.from_string(
                f'(kicad_pcb (version 20240108) (footprint "A" (layer "F.Cu") {children}))'
            ).footprints[0]
            plotter = pcb_footprint_to_record
        plotter(fp, primary_errors=errors)
    assert not isinstance(caught.value, reducer.FootprintPrimaryFieldCapabilityError)
    assert errors == []
