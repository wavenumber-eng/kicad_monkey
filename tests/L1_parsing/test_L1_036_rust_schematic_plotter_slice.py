"""Schematic plot document contract decoding."""

from __future__ import annotations

import json
from pathlib import Path

import msgspec
import pytest

from kicad_monkey.contracts.generated import decode_schematic_plot_document_a0


PACKAGE_ROOT = Path(__file__).resolve().parents[2]
VECTOR_PATH = PACKAGE_ROOT / "tests" / "data" / "schematic_plot_documents.json"


def _clone(value: dict) -> dict:
    return json.loads(json.dumps(value))


def _vector(payload: dict, vector_id: str) -> dict:
    return next(vector for vector in payload["vectors"] if vector["id"] == vector_id)


def test_schematic_contract_rejects_noncanonical_structure_and_semantics() -> None:
    payload = json.loads(VECTOR_PATH.read_text(encoding="utf-8"))
    compact = _vector(
        payload, "custom-worksheet-connectivity-and-annotation-family-order"
    )["expected"]
    graphics = _vector(
        payload, "schematic-graphics-rules-images-and-table-family-order"
    )["expected"]
    symbols = _vector(
        payload, "placed-symbols-pins-fields-dnp-and-overplots"
    )["expected"]
    sheets = _vector(
        payload, "hierarchical-sheets-follow-symbol-overplots"
    )["expected"]
    undecorated_sheets = _vector(
        payload, "hierarchical-sheet-undecorated-shapes-and-zero-width-border"
    )["expected"]

    mutations = []

    unknown_record = _clone(compact)
    unknown_record["records"][1]["kind"] = "future_wire"
    mutations.append(unknown_record)

    unknown_operation = _clone(compact)
    unknown_operation["records"][1]["operations"][0]["kind"] = "Future"
    mutations.append(unknown_operation)

    malformed_point = _clone(compact)
    malformed_point["records"][1]["operations"][0]["points"][0] = [0]
    mutations.append(malformed_point)

    missing_canvas = _clone(compact)
    del missing_canvas["canvas"]
    mutations.append(missing_canvas)

    wrong_order = _clone(compact)
    wrong_order["records"][1:3] = reversed(wrong_order["records"][1:3])
    mutations.append(wrong_order)

    wrong_identity = _clone(compact)
    wrong_identity["records"][1]["object_id"] = "not-w"
    mutations.append(wrong_identity)

    wrong_local_index = _clone(compact)
    wrong_local_index["records"][5]["operations"][1]["index"] = 2
    mutations.append(wrong_local_index)

    wrong_total = _clone(compact)
    wrong_total["total_operations"] -= 1
    mutations.append(wrong_total)

    wrong_annotation_phase = _clone(compact)
    wrong_annotation_phase["records"][6:8] = reversed(
        wrong_annotation_phase["records"][6:8]
    )
    mutations.append(wrong_annotation_phase)

    local_with_decoration = _clone(compact)
    local_with_decoration["records"][6]["operations"].append(
        _clone(local_with_decoration["records"][7]["operations"][1])
    )
    local_with_decoration["records"][6]["operations"][1]["index"] = 1
    local_with_decoration["records"][6]["operation_count"] = 2
    local_with_decoration["total_operations"] += 1
    mutations.append(local_with_decoration)

    reversed_global_ops = _clone(compact)
    reversed_global_ops["records"][7]["operations"].reverse()
    for index, operation in enumerate(reversed_global_ops["records"][7]["operations"]):
        operation["index"] = index
    mutations.append(reversed_global_ops)

    reversed_netclass_marker = _clone(compact)
    reversed_netclass_marker["records"][9]["operations"][0:2] = reversed(
        reversed_netclass_marker["records"][9]["operations"][0:2]
    )
    for index, operation in enumerate(reversed_netclass_marker["records"][9]["operations"]):
        operation["index"] = index
    mutations.append(reversed_netclass_marker)

    text_box_text_first = _clone(compact)
    operations = text_box_text_first["records"][11]["operations"]
    operations.insert(0, operations.pop(2))
    for index, operation in enumerate(operations):
        operation["index"] = index
    mutations.append(text_box_text_first)

    wrong_graphics_phase = _clone(graphics)
    wrong_graphics_phase["records"][1:3] = reversed(
        wrong_graphics_phase["records"][1:3]
    )
    mutations.append(wrong_graphics_phase)

    reversed_graphic_fill = _clone(graphics)
    reversed_graphic_fill["records"][2]["operations"].reverse()
    for index, operation in enumerate(
        reversed_graphic_fill["records"][2]["operations"]
    ):
        operation["index"] = index
    mutations.append(reversed_graphic_fill)

    wrong_rule_shape = _clone(graphics)
    wrong_rule_shape["records"][6]["shape"] = "circle"
    mutations.append(wrong_rule_shape)

    unclosed_rule_polyline = _clone(graphics)
    unclosed_rule_polyline["records"][10]["operations"][0]["points"].pop()
    mutations.append(unclosed_rule_polyline)

    mismatched_image_extent = _clone(graphics)
    mismatched_image_extent["records"][11]["width_nm"] += 1
    mutations.append(mismatched_image_extent)

    invalid_image_payload = _clone(graphics)
    invalid_image_payload["records"][12]["operations"][0]["image_data_b64"] = "%%%"
    mutations.append(invalid_image_payload)

    wrong_table_cell_count = _clone(graphics)
    wrong_table_cell_count["records"][14]["cell_count"] = 2
    mutations.append(wrong_table_cell_count)

    table_text_first = _clone(graphics)
    table_operations = table_text_first["records"][14]["operations"]
    table_operations.insert(0, table_operations.pop(2))
    for index, operation in enumerate(table_operations):
        operation["index"] = index
    mutations.append(table_text_first)

    table_with_cache = _clone(graphics)
    table_with_cache["records"][14]["operations"][2]["render_cache_polygons"] = [
        [[0, 0], [1, 0], [0, 1]]
    ]
    mutations.append(table_with_cache)

    wrong_symbol_identity = _clone(symbols)
    wrong_symbol_identity["records"][1]["object_id"] = "other"
    mutations.append(wrong_symbol_identity)

    wrong_symbol_phase = _clone(symbols)
    wrong_symbol_phase["records"][2:4] = reversed(
        wrong_symbol_phase["records"][2:4]
    )
    mutations.append(wrong_symbol_phase)

    wrong_pin_parent = _clone(symbols)
    wrong_pin_parent["records"][1]["operations"][3]["extra_attrs"][
        "symbol-uuid"
    ] = "placed-2"
    mutations.append(wrong_pin_parent)

    foreign_pin_attr = _clone(symbols)
    foreign_pin_attr["records"][1]["operations"][3]["extra_attrs"]["foreign"] = "x"
    mutations.append(foreign_pin_attr)

    pin_hyperlink = _clone(symbols)
    pin_hyperlink["records"][1]["operations"][5]["context"] = {
        "hyperlink": {"href": "https://example.test/pin"}
    }
    mutations.append(pin_hyperlink)

    wrong_overplot_uuid = _clone(symbols)
    wrong_overplot_uuid["records"][3]["uuid"] = "wrong:overplot"
    mutations.append(wrong_overplot_uuid)

    wrong_sheet_phase = _clone(sheets)
    wrong_sheet_phase["records"][4:6] = reversed(
        wrong_sheet_phase["records"][4:6]
    )
    mutations.append(wrong_sheet_phase)

    wrong_sheet_identity = _clone(sheets)
    wrong_sheet_identity["records"][5]["object_id"] = "Other"
    mutations.append(wrong_sheet_identity)

    reversed_sheet_body = _clone(sheets)
    reversed_sheet_body["records"][5]["operations"][0:2] = reversed(
        reversed_sheet_body["records"][5]["operations"][0:2]
    )
    for index, operation in enumerate(
        reversed_sheet_body["records"][5]["operations"]
    ):
        operation["index"] = index
    mutations.append(reversed_sheet_body)

    mismatched_transparent_outline = _clone(sheets)
    mismatched_transparent_outline["records"][6]["operations"][1]["x2"] += 1
    mutations.append(mismatched_transparent_outline)

    text_before_sheet_pin_block = _clone(sheets)
    pin_operations = text_before_sheet_pin_block["records"][5]["operations"]
    pin_operations[2:4] = reversed(pin_operations[2:4])
    for index, operation in enumerate(pin_operations):
        operation["index"] = index
    mutations.append(text_before_sheet_pin_block)

    wrong_sheet_pin_parent = _clone(sheets)
    wrong_sheet_pin_parent["records"][5]["operations"][2]["extra_attrs"][
        "sheet-uuid"
    ] = "sheet-clear"
    mutations.append(wrong_sheet_pin_parent)

    wrong_sheet_pin_shape = _clone(sheets)
    wrong_sheet_pin_shape["records"][5]["operations"][10]["extra_attrs"][
        "shape"
    ] = "input"
    mutations.append(wrong_sheet_pin_shape)

    malformed_sheet_pin_decoration = _clone(sheets)
    malformed_sheet_pin_decoration["records"][5]["operations"][20]["points"][
        0
    ][0] += 1
    mutations.append(malformed_sheet_pin_decoration)

    inconsistent_sheet_dnp = _clone(sheets)
    inconsistent_sheet_dnp["records"][5]["dnp"] = False
    mutations.append(inconsistent_sheet_dnp)

    malformed_sheet_dnp_marker = _clone(sheets)
    malformed_sheet_dnp_marker["records"][5]["operations"][-1][
        "width_nm"
    ] += 1
    mutations.append(malformed_sheet_dnp_marker)

    leaked_sheet_instance_metadata = _clone(sheets)
    leaked_sheet_instance_metadata["records"][5]["exclude_from_sim"] = True
    mutations.append(leaked_sheet_instance_metadata)

    decorated_shape_without_decoration = _clone(undecorated_sheets)
    decorated_shape_without_decoration["records"][1]["operations"][2][
        "extra_attrs"
    ]["shape"] = "input"
    mutations.append(decorated_shape_without_decoration)

    for mutation in mutations:
        with pytest.raises(msgspec.ValidationError):
            decode_schematic_plot_document_a0(json.dumps(mutation).encode("utf-8"))
