"""Board plot request contract."""

from __future__ import annotations

import json

import msgspec
import pytest

from kicad_monkey.contracts.generated import decode_board_plot_request_a0


def test_board_plot_request_requires_explicit_graphic_and_point_budgets() -> None:
    request = {
        "type": "kicad_monkey.board_plot.request",
        "version": "a0",
        "max_source_bytes": "65536",
        "max_output_bytes": "65536",
        "max_depth": 32,
        "max_graphics": 1000,
        "max_operations": 1000,
        "max_points": 10000,
        "max_text_bytes": "65536",
        "max_parse_nodes": 10000,
        "max_input_points": 10000,
        "max_input_polygons": 1000,
        "max_cache_polygons": 1000,
        "max_cache_contours": 10000,
    }
    decoded = decode_board_plot_request_a0(json.dumps(request).encode())
    assert decoded.max_graphics == 1000
    assert decoded.max_points == 10000
    for budget in (
        "max_graphics",
        "max_points",
        "max_text_bytes",
        "max_parse_nodes",
        "max_input_points",
        "max_input_polygons",
        "max_cache_polygons",
        "max_cache_contours",
    ):
        trimmed = dict(request)
        del trimmed[budget]
        with pytest.raises(msgspec.ValidationError):
            decode_board_plot_request_a0(json.dumps(trimmed).encode())
