"""
Test L0_010: Recorder JSON loader (Phase F-6)

Pure-unit coverage for ``kicad_recorder_loader``: translates a
``kicad.plotter_recorder.v1`` JSON dump (written by the KiCad recorder
build's ``RECORDING_PLOTTER`` proxy as ``<prefix>.<output-file-name>.json``)
into a canonical ``kicad.plotter_ir.a0`` :class:`KiCadPlotterDocument`.

Exercises:
- Schema validation
- Per-op field-name translations (PenTo plume->action, SetDash
  width_nm->line_width_nm, StartPlot page_number->page_name,
  SetPageSettings type->page_type)
- LINE_STYLE value translation (DASHDOT->DASH_DOT,
  DASHDOTDOT->DASH_DOT_DOT)
- Canvas translation (type->page_type)
- Pass-through for ops/fields that match field-for-field
- Document wrapping (single ``recorder_dump`` record holding all ops)
- Forward-compat for unknown op kinds (raw string preserved)
- Proxy additions: unit scaling of nested points, chain arcs, arc shapes
  and link boxes; source kind from the internal unit; top-level format,
  output file and plotter configuration kept in extras
- Real board recordings: the 10.0.8 recorder build's Edge.Cuts SVG and
  Gerber dumps of the ``board_outline/cutouts`` synthetic case load as PCB
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from kicad_monkey import (
    KICAD_PLOTTER_RECORDER_SCHEMA,
    KiCadPlotterDocument,
    KiCadPlotterOp,
    KiCadPlotterOpKind,
    KiCadPlotterRecord,
    load_recorder_dict,
    load_recorder_file,
    normalise_recorder_op_units,
    translate_recorder_canvas,
    translate_recorder_op,
)
from kicad_monkey.kicad_recorder_loader import (
    RECORDER_METADATA_KINDS,
    RECORDER_NON_DRAWING_KINDS,
    RECORDER_STATE_KINDS,
    recorder_source_kind,
)
from kicad_monkey.testing.synthetics import synthetic_case


# ---------------------------------------------------------------------------
# Schema constant
# ---------------------------------------------------------------------------


def test_schema_constant_value():
    assert KICAD_PLOTTER_RECORDER_SCHEMA == "kicad.plotter_recorder.v1"


# ---------------------------------------------------------------------------
# Per-op field-name translation
# ---------------------------------------------------------------------------


def test_translate_pen_to_renames_plume_to_action():
    op = translate_recorder_op(
        {"kind": "PenTo", "payload": {"x": 1, "y": 2, "plume": "U"}}
    )
    assert op.kind == KiCadPlotterOpKind.PEN_TO
    assert op.payload == {"x": 1, "y": 2, "action": "U"}


def test_translate_pen_to_already_action_is_passthrough():
    op = translate_recorder_op(
        {"kind": "PenTo", "payload": {"x": 1, "y": 2, "action": "D"}}
    )
    assert op.payload == {"x": 1, "y": 2, "action": "D"}


def test_translate_set_dash_renames_width_to_line_width():
    op = translate_recorder_op(
        {"kind": "SetDash", "payload": {"width_nm": 0, "line_style": "SOLID"}}
    )
    assert op.kind == KiCadPlotterOpKind.SET_DASH
    assert op.payload == {"line_width_nm": 0, "line_style": "SOLID"}


def test_translate_set_dash_dashdot_value_normalised():
    op = translate_recorder_op(
        {"kind": "SetDash", "payload": {"width_nm": 5, "line_style": "DASHDOT"}}
    )
    assert op.payload == {"line_width_nm": 5, "line_style": "DASH_DOT"}


def test_translate_set_dash_dashdotdot_value_normalised():
    op = translate_recorder_op(
        {"kind": "SetDash", "payload": {"width_nm": 5, "line_style": "DASHDOTDOT"}}
    )
    assert op.payload == {"line_width_nm": 5, "line_style": "DASH_DOT_DOT"}


def test_translate_start_plot_renames_page_number():
    op = translate_recorder_op(
        {"kind": "StartPlot", "payload": {"page_number": "3"}}
    )
    assert op.kind == KiCadPlotterOpKind.START_PLOT
    assert op.payload == {"page_name": "3"}


def test_translate_start_plot_keeps_page_name_and_number_when_both_given():
    # PDF plots pass the page name as well as the page number.
    op = translate_recorder_op(
        {"kind": "StartPlot", "payload": {"page_number": "2", "page_name": "Power"}}
    )
    assert op.payload == {"page_number": "2", "page_name": "Power"}


def test_translate_set_page_settings_renames_type():
    op = translate_recorder_op(
        {
            "kind": "SetPageSettings",
            "payload": {
                "type": "A4",
                "width_nm": 297000000,
                "height_nm": 210000000,
                "portrait": False,
            },
        }
    )
    assert op.kind == KiCadPlotterOpKind.SET_PAGE_SETTINGS
    assert op.payload == {
        "page_type": "A4",
        "width_nm": 297000000,
        "height_nm": 210000000,
        "portrait": False,
    }


@pytest.mark.parametrize(
    "kind,payload",
    [
        ("Circle", {"cx": 1, "cy": 2, "diameter_nm": 100, "fill": "NO_FILL", "width_nm": 5}),
        (
            "Rect",
            {"x1": 0, "y1": 0, "x2": 10, "y2": 20, "fill": "NO_FILL", "width_nm": 5, "corner_radius_nm": 0},
        ),
        ("SetColor", {"color": "#FF0000FF"}),
        ("SetCurrentLineWidth", {"width_nm": 1524}),
        (
            "SetViewport",
            {"offset_x_nm": 0, "offset_y_nm": 0, "ius_per_decimil": 25.4, "scale": 1.0, "mirror": False},
        ),
        ("StartBlock", {}),
        ("EndBlock", {}),
        ("EndPlot", {}),
        (
            "PlotPoly",
            {"points": [[0, 0], [10, 0], [10, 10]], "fill": "FILLED_SHAPE", "width_nm": 0},
        ),
        (
            "ArcThreePoint",
            {
                "start_x": 0.0,
                "start_y": 0.0,
                "mid_x": 5.0,
                "mid_y": 5.0,
                "end_x": 10.0,
                "end_y": 0.0,
                "fill": "NO_FILL",
                "width_nm": 1524,
            },
        ),
    ],
)
def test_translate_passthrough_ops(kind, payload):
    """Ops whose recorder field names already match the IR are pass-through."""
    op = translate_recorder_op({"kind": kind, "payload": dict(payload)})
    assert op.payload == payload


def test_translate_unknown_op_kind_preserves_raw_string():
    op = translate_recorder_op(
        {"kind": "FutureOp", "payload": {"x": 1}}
    )
    # Forward-compat: unknown kind round-trips as raw string
    assert op.kind == "FutureOp"
    assert op.payload == {"x": 1}


def test_translate_plot_image_derives_internal_extents_from_pixel_payload():
    op = translate_recorder_op(
        {
            "kind": "PlotImage",
            "payload": {
                "x": 100,
                "y": 200,
                "width_px": 10,
                "height_px": 5,
                "scale_factor": 1270.0,
            },
        }
    )
    assert op.payload["width_nm"] == 12_700.0
    assert op.payload["height_nm"] == 6_350.0


def test_translate_op_missing_payload_is_empty_dict():
    op = translate_recorder_op({"kind": "EndPlot"})
    assert op.payload == {}


def test_translate_op_rejects_non_dict():
    with pytest.raises(TypeError):
        translate_recorder_op([1, 2, 3])


def test_normalise_recorder_op_units_scales_from_viewport():
    ops = [
        KiCadPlotterOp(
            kind=KiCadPlotterOpKind.SET_VIEWPORT,
            payload={
                "offset_x_nm": 0,
                "offset_y_nm": 0,
                "ius_per_decimil": 25.4,
                "scale": 1.0,
                "mirror": False,
            },
        ),
        KiCadPlotterOp(kind=KiCadPlotterOpKind.PEN_TO, payload={"x": 1, "y": 2}),
        KiCadPlotterOp(
            kind=KiCadPlotterOpKind.SET_DASH,
            payload={"line_width_nm": 1524, "line_style": "SOLID"},
        ),
        KiCadPlotterOp(
            kind=KiCadPlotterOpKind.RECT,
            payload={
                "x1": 10,
                "y1": 20,
                "x2": 30,
                "y2": 40,
                "width_nm": 5,
                "fill": "NO_FILL",
            },
        ),
        KiCadPlotterOp(
            kind=KiCadPlotterOpKind.PLOT_POLY,
            payload={"points": [[1, 2], [3, 4]], "width_nm": 0},
        ),
        KiCadPlotterOp(
            kind=KiCadPlotterOpKind.SET_PAGE_SETTINGS,
            payload={
                "page_type": "A4",
                "width_nm": 297000000,
                "height_nm": 210000000,
                "portrait": False,
            },
        ),
    ]

    out, nm_per_unit = normalise_recorder_op_units(ops)

    assert nm_per_unit == 100.0
    assert out[1].payload == {"x": 100, "y": 200}
    assert out[2].payload == {"line_width_nm": 152400, "line_style": "SOLID"}
    assert out[3].payload["x1"] == 1000
    assert out[3].payload["y2"] == 4000
    assert out[3].payload["width_nm"] == 500
    assert out[4].payload["points"] == [[100, 200], [300, 400]]
    assert out[5].payload["width_nm"] == 297000000


def test_normalise_recorder_op_units_without_viewport_is_passthrough():
    ops = [KiCadPlotterOp(kind=KiCadPlotterOpKind.PEN_TO, payload={"x": 1, "y": 2})]
    out, nm_per_unit = normalise_recorder_op_units(ops)
    assert out is ops
    assert nm_per_unit is None


# ---------------------------------------------------------------------------
# Canvas translation
# ---------------------------------------------------------------------------


def test_translate_canvas_renames_type():
    out = translate_recorder_canvas(
        {"type": "A4", "width_nm": 1, "height_nm": 2, "portrait": False}
    )
    assert out == {"page_type": "A4", "width_nm": 1, "height_nm": 2, "portrait": False}


def test_translate_canvas_already_page_type_passthrough():
    out = translate_recorder_canvas(
        {"page_type": "User", "width_nm": 1, "height_nm": 2, "portrait": True}
    )
    assert out == {"page_type": "User", "width_nm": 1, "height_nm": 2, "portrait": True}


def test_translate_canvas_none_returns_none():
    assert translate_recorder_canvas(None) is None


def test_translate_canvas_non_dict_returns_none():
    assert translate_recorder_canvas("A4") is None


# ---------------------------------------------------------------------------
# Document loading
# ---------------------------------------------------------------------------


def _minimal_recorder_dict() -> dict:
    return {
        "schema": KICAD_PLOTTER_RECORDER_SCHEMA,
        "canvas": {
            "type": "A4",
            "width_nm": 297000000,
            "height_nm": 210000000,
            "portrait": False,
        },
        "ops": [
            {"kind": "SetPageSettings", "payload": {"type": "A4", "width_nm": 297000000,
                                                     "height_nm": 210000000, "portrait": False}},
            {"kind": "StartPlot", "payload": {"page_number": "1"}},
            {"kind": "PenTo", "payload": {"x": 0, "y": 0, "plume": "U"}},
            {"kind": "SetDash", "payload": {"width_nm": 1524, "line_style": "SOLID"}},
            {"kind": "EndPlot", "payload": {}},
        ],
    }


def test_load_recorder_dict_returns_document():
    doc = load_recorder_dict(_minimal_recorder_dict())
    assert isinstance(doc, KiCadPlotterDocument)
    assert len(doc.records) == 1
    assert doc.records[0].kind == "recorder_dump"
    assert len(doc.records[0].operations) == 5
    assert doc.canvas == {
        "page_type": "A4",
        "width_nm": 297000000,
        "height_nm": 210000000,
        "portrait": False,
    }
    assert doc.coordinate_space == {"unit": "nm", "y_axis": "down"}
    assert doc.source_kind == "SCH"


def test_load_recorder_dict_translates_each_op():
    doc = load_recorder_dict(_minimal_recorder_dict())
    ops = doc.records[0].operations

    # Op 1: SetPageSettings - type -> page_type
    assert ops[0].payload["page_type"] == "A4"
    assert "type" not in ops[0].payload

    # Op 2: StartPlot - page_number -> page_name
    assert ops[1].payload == {"page_name": "1"}

    # Op 3: PenTo - plume -> action
    assert ops[2].payload == {"x": 0, "y": 0, "action": "U"}

    # Op 4: SetDash - width_nm -> line_width_nm
    assert ops[3].payload == {"line_width_nm": 1524, "line_style": "SOLID"}

    # Op 5: EndPlot - empty
    assert ops[4].payload == {}


def test_load_recorder_dict_preserves_op_order():
    data = _minimal_recorder_dict()
    doc = load_recorder_dict(data)
    expected_kinds = ["SetPageSettings", "StartPlot", "PenTo", "SetDash", "EndPlot"]
    actual_kinds = [
        op.kind.value if hasattr(op.kind, "value") else str(op.kind)
        for op in doc.records[0].operations
    ]
    assert actual_kinds == expected_kinds


def test_load_recorder_dict_rejects_wrong_schema():
    bad = {"schema": "wrong.schema.v1", "ops": []}
    with pytest.raises(ValueError, match="recorder schema"):
        load_recorder_dict(bad)


def test_load_recorder_dict_rejects_missing_schema():
    with pytest.raises(ValueError):
        load_recorder_dict({"ops": []})


def test_load_recorder_dict_rejects_non_dict_payload():
    with pytest.raises(TypeError):
        load_recorder_dict([1, 2, 3])


def test_load_recorder_dict_rejects_non_list_ops():
    bad = {"schema": KICAD_PLOTTER_RECORDER_SCHEMA, "ops": "not a list"}
    with pytest.raises(ValueError, match="must be a list"):
        load_recorder_dict(bad)


def test_load_recorder_dict_skips_non_dict_ops_in_list():
    """Forward-compat: malformed entries in ops list are skipped."""
    data = {
        "schema": KICAD_PLOTTER_RECORDER_SCHEMA,
        "ops": [
            {"kind": "EndPlot", "payload": {}},
            "garbage",
            {"kind": "EndBlock", "payload": {}},
        ],
    }
    doc = load_recorder_dict(data)
    assert len(doc.records[0].operations) == 2


def test_load_recorder_dict_empty_ops_yields_empty_record():
    data = {"schema": KICAD_PLOTTER_RECORDER_SCHEMA, "ops": []}
    doc = load_recorder_dict(data)
    assert len(doc.records) == 1
    assert doc.records[0].operations == []


def test_load_recorder_dict_no_canvas_yields_none():
    data = {"schema": KICAD_PLOTTER_RECORDER_SCHEMA, "ops": []}
    doc = load_recorder_dict(data)
    assert doc.canvas is None


def test_load_recorder_dict_object_id_from_document_id():
    doc = load_recorder_dict(_minimal_recorder_dict(), document_id="my_sheet")
    assert doc.document_id == "my_sheet"
    assert doc.records[0].object_id == "my_sheet"


def test_load_recorder_dict_object_id_from_source_path_stem():
    doc = load_recorder_dict(
        _minimal_recorder_dict(), source_path="/x/y/foo.foo.svg.json"
    )
    # No document_id given - falls back to source path stem
    assert doc.records[0].object_id == "foo.foo.svg"


def test_load_recorder_dict_default_object_id():
    doc = load_recorder_dict(_minimal_recorder_dict())
    assert doc.records[0].object_id == "recorder_dump"


# ---------------------------------------------------------------------------
# File loading
# ---------------------------------------------------------------------------


def test_load_recorder_file_round_trip(tmp_path: Path):
    payload = _minimal_recorder_dict()
    # The recorder names each dump <prefix>.<output-file-name>.json.
    file_path = tmp_path / "sample.sample.svg.json"
    file_path.write_text(json.dumps(payload), encoding="utf-8")

    doc = load_recorder_file(file_path)
    assert isinstance(doc, KiCadPlotterDocument)
    assert doc.source_path == str(file_path)
    assert doc.document_id == "sample.sample.svg"
    assert doc.records[0].object_id == "sample.sample.svg"
    assert len(doc.records[0].operations) == 5


def test_load_recorder_file_strips_utf8_bom(tmp_path: Path):
    """Loader uses utf-8-sig encoding, so a UTF-8 BOM is tolerated."""
    payload = _minimal_recorder_dict()
    text = "\ufeff" + json.dumps(payload)
    file_path = tmp_path / "bom.json"
    file_path.write_bytes(text.encode("utf-8"))

    doc = load_recorder_file(file_path)
    assert len(doc.records[0].operations) == 5


# ---------------------------------------------------------------------------
# RECORDING_PLOTTER proxy additions
# ---------------------------------------------------------------------------


def _viewport_op(ius_per_decimil: float) -> dict:
    return {
        "kind": "SetViewport",
        "payload": {
            "offset_x_nm": 0,
            "offset_y_nm": 0,
            "ius_per_decimil": ius_per_decimil,
            "scale": 1.0,
            "mirror": False,
        },
    }


def _proxy_recorder_dict(ius_per_decimil: float, *ops: dict) -> dict:
    return {
        "schema": KICAD_PLOTTER_RECORDER_SCHEMA,
        "canvas": {"type": "A4", "width_nm": 297000000, "height_nm": 210000000, "portrait": False},
        "ops": [_viewport_op(ius_per_decimil), *ops],
        "format": "SVG",
        "output_file": "demo.svg",
        "plotter_config": {"creator": "Eeschema-SVG", "layers_to_export": []},
    }


def test_recorder_state_kinds_value():
    assert RECORDER_STATE_KINDS == {
        "SetColor",
        "SetCurrentLineWidth",
        "SetDash",
        "SetViewport",
        "SetPageSettings",
        "StartPlot",
        "EndPlot",
        "StartBlock",
        "EndBlock",
        "PenTo",
    }


def test_recorder_metadata_kinds_value():
    assert RECORDER_METADATA_KINDS == {
        "SetColorMode",
        "SetNegative",
        "SetCreator",
        "SetTitle",
        "SetAuthor",
        "SetSubject",
        "SetTextMode",
        "SetSvgCoordinatesFormat",
        "SetGerberCoordinatesFormat",
        "SetLayerPolarity",
        "ClearAllAttributes",
        "StartPage",
        "ClosePage",
        "HyperlinkBox",
        "HyperlinkMenu",
        "Bookmark",
    }


def test_recorder_non_drawing_kinds_is_state_and_metadata():
    assert RECORDER_NON_DRAWING_KINDS == RECORDER_STATE_KINDS | RECORDER_METADATA_KINDS


def test_recorder_source_kind_pcb_for_one_nm_internal_unit():
    assert recorder_source_kind(1.0) == "PCB"


def test_recorder_source_kind_sch_for_hundred_nm_internal_unit():
    assert recorder_source_kind(100.0) == "SCH"


def test_recorder_source_kind_sch_without_viewport():
    assert recorder_source_kind(None) == "SCH"


def test_load_recorder_dict_board_recording_is_pcb():
    doc = load_recorder_dict(_proxy_recorder_dict(2540.0))
    assert doc.source_kind == "PCB"
    assert doc.extras["recorder_units"]["nm_per_internal_unit"] == 1.0


def test_load_recorder_dict_schematic_recording_is_sch():
    doc = load_recorder_dict(_proxy_recorder_dict(25.4))
    assert doc.source_kind == "SCH"
    assert doc.extras["recorder_units"]["nm_per_internal_unit"] == 100.0


def test_load_recorder_dict_explicit_source_kind_wins():
    doc = load_recorder_dict(_proxy_recorder_dict(2540.0), source_kind="MOD")
    assert doc.source_kind == "MOD"


def test_load_recorder_file_explicit_source_kind_wins(tmp_path: Path):
    file_path = tmp_path / "r.R_unit1.svg.json"
    file_path.write_text(json.dumps(_proxy_recorder_dict(25.4)), encoding="utf-8")
    doc = load_recorder_file(file_path, source_kind="SYM")
    assert doc.source_kind == "SYM"
    assert doc.document_id == "r.R_unit1.svg"


def test_load_recorder_dict_keeps_format_output_file_and_plotter_config():
    doc = load_recorder_dict(_proxy_recorder_dict(25.4))
    assert doc.extras["recorder_format"] == "SVG"
    assert doc.extras["recorder_output_file"] == "demo.svg"
    assert doc.extras["recorder_plotter_config"] == {
        "creator": "Eeschema-SVG",
        "layers_to_export": [],
    }


def test_load_recorder_dict_without_proxy_keys_has_no_proxy_extras():
    doc = load_recorder_dict(_minimal_recorder_dict())
    assert doc.extras == {}


def test_load_recorder_dict_scales_thick_rect():
    doc = load_recorder_dict(
        _proxy_recorder_dict(
            25.4,
            {
                "kind": "ThickRect",
                "payload": {"x1": 1, "y1": 2, "x2": 3, "y2": 4, "width_nm": 5},
            },
        )
    )
    op = doc.records[0].operations[1]
    assert op.kind == "ThickRect"
    assert op.payload == {"x1": 100, "y1": 200, "x2": 300, "y2": 400, "width_nm": 500}


def test_load_recorder_dict_scales_thick_poly_polygon_set():
    doc = load_recorder_dict(
        _proxy_recorder_dict(
            25.4,
            {
                "kind": "ThickPoly",
                "payload": {
                    "polygons": [[[[0, 0], [10, 0], [10, 10]], [[2, 2], [3, 2], [3, 3]]]],
                    "width_nm": 1,
                },
            },
        )
    )
    op = doc.records[0].operations[1]
    assert op.kind == "ThickPoly"
    assert op.payload == {
        "polygons": [
            [
                [[0, 0], [1000, 0], [1000, 1000]],
                [[200, 200], [300, 200], [300, 300]],
            ]
        ],
        "width_nm": 100,
    }


def test_load_recorder_dict_scales_flash_pad_custom_polygons():
    doc = load_recorder_dict(
        _proxy_recorder_dict(
            2540.0,
            {
                "kind": "FlashPadCustom",
                "payload": {
                    "x": 7,
                    "y": 8,
                    "size_x_nm": 4,
                    "size_y_nm": 4,
                    "orient_deg": 0.0,
                    "outline_count": 1,
                    "polygons": [[[[0, 0], [4, 0], [4, 4]]]],
                },
            },
        )
    )
    op = doc.records[0].operations[1]
    # Board plots are already in nm: scaling by 1 leaves every value as is.
    assert op.payload["polygons"] == [[[[0, 0], [4, 0], [4, 4]]]]
    assert op.payload["outline_count"] == 1
    assert (op.payload["x"], op.payload["y"]) == (7, 8)


def test_load_recorder_dict_scales_line_chain_arcs_only():
    doc = load_recorder_dict(
        _proxy_recorder_dict(
            25.4,
            {
                "kind": "PlotPoly",
                "payload": {
                    "points": [[0, 0], [5, 5], [10, 0]],
                    "fill": "NO_FILL",
                    "width_nm": 1,
                    "line_chain": {
                        "closed": False,
                        "point_count": 3,
                        "arcs": [
                            {"start": [0, 0], "mid": [5, 5], "end": [10, 0], "width_nm": 1}
                        ],
                        "point_arc_index": [0, 0, 0],
                    },
                },
            },
        )
    )
    op = doc.records[0].operations[1]
    assert op.payload["points"] == [[0, 0], [500, 500], [1000, 0]]
    assert op.payload["line_chain"] == {
        "closed": False,
        "point_count": 3,
        "arcs": [{"start": [0, 0], "mid": [500, 500], "end": [1000, 0], "width_nm": 100}],
        "point_arc_index": [0, 0, 0],
    }


def test_load_recorder_dict_scales_thick_arc_shape_points():
    doc = load_recorder_dict(
        _proxy_recorder_dict(
            25.4,
            {
                "kind": "ThickArc",
                "payload": {
                    "cx": 0.0,
                    "cy": 0.0,
                    "start_angle_deg": 0.0,
                    "sweep_angle_deg": 90.0,
                    "radius_nm": 10.0,
                    "width_nm": 1,
                    "shape": {"start": [10, 0], "mid": [7, 7], "end": [0, 10]},
                },
            },
        )
    )
    op = doc.records[0].operations[1]
    assert op.payload["radius_nm"] == 1000.0
    assert op.payload["sweep_angle_deg"] == 90.0
    assert op.payload["shape"] == {"start": [1000, 0], "mid": [700, 700], "end": [0, 1000]}


def test_load_recorder_dict_scales_bookmark_box():
    doc = load_recorder_dict(
        _proxy_recorder_dict(
            25.4,
            {
                "kind": "Bookmark",
                "payload": {"box": [1, 2, 3, 4], "name": "R1", "group": "Symbols"},
            },
        )
    )
    op = doc.records[0].operations[1]
    assert op.kind == "Bookmark"
    assert op.payload == {"box": [100, 200, 300, 400], "name": "R1", "group": "Symbols"}


def test_load_recorder_dict_keeps_text_additions_and_gerber_attributes():
    gbr = {"aperture_attribute": "AperFunction,SMDPad,CuDef", "net_name": "GND", "copper": True}
    doc = load_recorder_dict(
        _proxy_recorder_dict(
            2540.0,
            {
                "kind": "Text",
                "payload": {
                    "x": 1,
                    "y": 2,
                    "text": "R1",
                    "size_x_nm": 3,
                    "size_y_nm": 3,
                    "mirrored": True,
                    "keep_upright": False,
                    "line_spacing": 1.0,
                    "gbr": gbr,
                },
            },
        )
    )
    op = doc.records[0].operations[1]
    assert op.payload["mirrored"] is True
    assert op.payload["keep_upright"] is False
    assert op.payload["line_spacing"] == 1.0
    assert op.payload["gbr"] == gbr


# ---------------------------------------------------------------------------
# Recorder build dumps of a real board
# ---------------------------------------------------------------------------


def test_load_recorder_file_reads_board_svg_and_gerber_recordings():
    # The recordings come from scripts/capture_synthetic_references.py. The
    # board's outer Edge.Cuts rectangle runs from (132, 50) to (210, 106) mm,
    # and every Edge.Cuts segment lies within it.
    references = synthetic_case("board_outline", "cutouts") / "reference_output"
    for name, recorder_format in (
        ("cutout_test.cutout_test-Edge_Cuts.svg.json", "SVG"),
        ("cutout_test.cutout_test-Edge_Cuts.gm1.json", "GERBER"),
    ):
        doc = load_recorder_file(references / name)
        assert doc.source_kind == "PCB", name
        assert doc.extras["recorder_format"] == recorder_format, name
        segments = [
            op.payload
            for op in doc.records[0].operations
            if op.kind == KiCadPlotterOpKind.THICK_SEGMENT
        ]
        assert segments, name
        for segment in segments:
            for x, y in (
                (segment["start_x"], segment["start_y"]),
                (segment["end_x"], segment["end_y"]),
            ):
                assert 132_000_000 <= x <= 210_000_000, (name, segment)
                assert 50_000_000 <= y <= 106_000_000, (name, segment)
