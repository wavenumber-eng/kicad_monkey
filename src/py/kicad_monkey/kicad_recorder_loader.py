"""
Loader for ``kicad.plotter_recorder.v1`` JSON dumps.

The KiCad recorder build (``tools/kicad-cli/MANIFEST.toml``) wraps every
real plotter in a ``RECORDING_PLOTTER`` proxy. With
``KICAD_RECORDER_OUTPUT=<prefix>`` set, each plotter output file still
gets written and the proxy also writes ``<prefix>.<output-file-name>.json``
(for example ``sallen_key.sallen_key.svg.json``), schema id
``kicad.plotter_recorder.v1``, holding every ``PLOTTER`` call of that plot.
Schematic, symbol, footprint and board plots in SVG, PDF, PS, DXF and
Gerber are all recorded. This module loads such a dump and translates it
into the canonical ``kicad.plotter_ir.a0`` document type
(:class:`~kicad_monkey.kicad_plotter_ir.KiCadPlotterDocument`) that the
rest of the kicad_monkey toolkit consumes.

The two schemas differ in field naming on a handful of ops because the
recorder field names track the C++ method-parameter names verbatim,
while the Python IR predates the recorder and uses earlier-chosen
names. The translation table is intentionally small and lives here
(rather than mutating either schema) so both representations stay
faithful to their source-of-truth:

    SetDash:         width_nm        -> line_width_nm
    PenTo:           plume           -> action
    StartPlot:       page_number     -> page_name (unless page_name is given)
    SetPageSettings: type            -> page_type
    LINE_STYLE:      DASHDOT         -> DASH_DOT
    LINE_STYLE:      DASHDOTDOT      -> DASH_DOT_DOT

All other ops (Circle, ArcThreePoint, BezierCurve, Rect, PlotPoly,
Text, PlotImage, Flash*Pad family, ThickSegment, ThickArc, SetColor,
SetCurrentLineWidth, SetViewport, StartBlock, EndBlock, EndPlot) match
field-for-field. Op kinds the plotter IR has no member for (ThickRect,
ThickCircle, FilledCircle, ThickOval, ThickPoly, PlotGerberRegion,
PlotPolyAsRegion, FlashPadChamferRoundRect and the kinds in
:data:`RECORDER_METADATA_KINDS`) keep their recorder kind string.
Additive payload keys (Gerber attributes under ``gbr``, Text ``mirrored``
and ``keep_upright``, ``line_chain`` descriptions) pass through.

Recorder geometry payloads are KiCad plotter internal units, not nm, even
when a payload key has an ``_nm`` suffix. At document-load time we use the
first ``SetViewport.ius_per_decimil`` value to normalize op coordinates and
lengths into the canonical plotter-IR nanometre coordinate space. Canvas and
page-size metadata are already in nm and are not scaled. The same viewport
tells the editor family apart: board and footprint plots use 1 nm internal
units, schematic and symbol plots 100 nm.
"""

from __future__ import annotations

import copy
import json
from pathlib import Path
from typing import Any

from .kicad_plotter_ir import (
    KiCadPlotterDocument,
    KiCadPlotterOp,
    KiCadPlotterRecord,
    _coerce_kind,
)


# =============================================================================
# Schema constant and op vocabulary
# =============================================================================


KICAD_PLOTTER_RECORDER_SCHEMA = "kicad.plotter_recorder.v1"


# PLOTTER state and lifecycle calls. They draw nothing; kicad_monkey's
# declarative IR carries this state inside each geometric op. PenTo is
# here because the comparators fold pen runs separately.
RECORDER_STATE_KINDS: frozenset[str] = frozenset(
    {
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
)


# Calls the RECORDING_PLOTTER proxy also records: plot metadata, output
# coordinate formats, Gerber polarity and attributes, PDF pages, and
# hyperlink and bookmark areas. They draw nothing either.
RECORDER_METADATA_KINDS: frozenset[str] = frozenset(
    {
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
)


RECORDER_NON_DRAWING_KINDS: frozenset[str] = (
    RECORDER_STATE_KINDS | RECORDER_METADATA_KINDS
)


# One decimil is 0.0001 inch = 2540 nm. Recorder geometry payloads are
# KiCad plotter internal units, and SetViewport tells us how many of
# those units fit in one decimil.
_NM_PER_DECIMIL = 2540.0


# Board and footprint plots use pcbnew's 1 nm internal unit; schematic and
# symbol plots use eeschema's 100 nm unit.
_PCB_NM_PER_INTERNAL_UNIT = 1


_COORD_OR_LENGTH_KEYS: frozenset[str] = frozenset(
    {
        "x",
        "y",
        "cx",
        "cy",
        "x1",
        "y1",
        "x2",
        "y2",
        "start_x",
        "start_y",
        "mid_x",
        "mid_y",
        "end_x",
        "end_y",
        "ctrl1_x",
        "ctrl1_y",
        "ctrl2_x",
        "ctrl2_y",
        "offset_x_nm",
        "offset_y_nm",
        "width_nm",
        "height_nm",
        "line_width_nm",
        "diameter_nm",
        "radius_nm",
        "size_x_nm",
        "size_y_nm",
        "corner_radius_nm",
        "pen_width_nm",
        "tolerance_nm",
    }
)


# Payload keys holding ``[x, y]`` points, at any list depth: point lists,
# trapezoid corners, and polygon sets (polygons, then contours, then points).
_POINT_LIST_KEYS: frozenset[str] = frozenset({"points", "corners", "polygons"})


_PAGE_SIZE_KINDS: frozenset[str] = frozenset({"SetPageSettings"})


# =============================================================================
# Translation tables
# =============================================================================


_LINE_STYLE_RENAMES: dict[str, str] = {
    "DASHDOT": "DASH_DOT",
    "DASHDOTDOT": "DASH_DOT_DOT",
}


def _normalise_line_style(value: Any) -> Any:
    if isinstance(value, str):
        return _LINE_STYLE_RENAMES.get(value, value)
    return value


def _kind_str(op: KiCadPlotterOp) -> str:
    kind = op.kind
    return str(getattr(kind, "value", kind))


def _is_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _scale_number_to_nm(value: Any, nm_per_internal_unit: float) -> Any:
    if isinstance(value, bool):
        return value
    if isinstance(value, int):
        return int(round(float(value) * nm_per_internal_unit))
    if isinstance(value, float):
        return float(value) * nm_per_internal_unit
    return value


def _is_point(value: Any) -> bool:
    return (
        isinstance(value, (list, tuple))
        and len(value) >= 2
        and _is_number(value[0])
        and _is_number(value[1])
    )


def _scale_points(value: Any, nm_per_internal_unit: float) -> Any:
    """Scale every ``[x, y, ...]`` point in a list nested to any depth."""
    if _is_point(value):
        return [
            _scale_number_to_nm(value[0], nm_per_internal_unit),
            _scale_number_to_nm(value[1], nm_per_internal_unit),
            *copy.deepcopy(list(value[2:])),
        ]
    if isinstance(value, list):
        return [_scale_points(item, nm_per_internal_unit) for item in value]
    return copy.deepcopy(value)


def _scale_point_record(value: Any, nm_per_internal_unit: float) -> Any:
    """Scale a dict of named points and lengths, such as a ThickArc ``shape``
    (``start``/``mid``/``end``) or one ``line_chain`` arc."""
    if not isinstance(value, dict):
        return copy.deepcopy(value)
    out: dict[str, Any] = {}
    for key, item in value.items():
        if _is_point(item):
            out[key] = _scale_points(item, nm_per_internal_unit)
        elif key in _COORD_OR_LENGTH_KEYS:
            out[key] = _scale_number_to_nm(item, nm_per_internal_unit)
        else:
            out[key] = copy.deepcopy(item)
    return out


def _scale_line_chain(value: Any, nm_per_internal_unit: float) -> Any:
    """Scale a ``line_chain`` description: its true arcs carry geometry; the
    closed flag, point count and point-to-arc index do not."""
    if not isinstance(value, dict):
        return copy.deepcopy(value)
    out = copy.deepcopy(value)
    arcs = value.get("arcs")
    if isinstance(arcs, list):
        out["arcs"] = [_scale_point_record(arc, nm_per_internal_unit) for arc in arcs]
    return out


def _scale_box(value: Any, nm_per_internal_unit: float) -> Any:
    """Scale a ``[left, top, right, bottom]`` box (hyperlinks, bookmarks)."""
    if not isinstance(value, list):
        return copy.deepcopy(value)
    return [_scale_number_to_nm(item, nm_per_internal_unit) for item in value]


def _viewport_nm_per_internal_unit(ops: list[KiCadPlotterOp]) -> float | None:
    for op in ops:
        if _kind_str(op) != "SetViewport":
            continue
        try:
            raw_ius_per_decimil = op.payload.get("ius_per_decimil")
            if raw_ius_per_decimil is None:
                return None
            ius_per_decimil = float(raw_ius_per_decimil)
        except (TypeError, ValueError):
            return None
        if ius_per_decimil <= 0.0:
            return None
        return _NM_PER_DECIMIL / ius_per_decimil
    return None


def _normalise_op_units(
    op: KiCadPlotterOp,
    *,
    nm_per_internal_unit: float,
) -> KiCadPlotterOp:
    kind = _kind_str(op)
    if kind in _PAGE_SIZE_KINDS:
        return op

    payload = copy.deepcopy(op.payload)
    for key in list(payload):
        if key in _COORD_OR_LENGTH_KEYS:
            payload[key] = _scale_number_to_nm(payload[key], nm_per_internal_unit)
        elif key in _POINT_LIST_KEYS:
            payload[key] = _scale_points(payload[key], nm_per_internal_unit)
        elif key == "shape":
            payload[key] = _scale_point_record(payload[key], nm_per_internal_unit)
        elif key == "line_chain":
            payload[key] = _scale_line_chain(payload[key], nm_per_internal_unit)
        elif key == "box":
            payload[key] = _scale_box(payload[key], nm_per_internal_unit)

    return KiCadPlotterOp(kind=op.kind, payload=payload)


def normalise_recorder_op_units(
    ops: list[KiCadPlotterOp],
) -> tuple[list[KiCadPlotterOp], float | None]:
    """
    Convert recorder op payload coordinates from KiCad plotter internal
    units to nanometres using the first SetViewport op.

    Returns ``(ops, nm_per_internal_unit)``. If no usable viewport is
    present, the original ops are returned unchanged with ``None``.
    """
    nm_per_internal_unit = _viewport_nm_per_internal_unit(ops)
    if nm_per_internal_unit is None:
        return ops, None
    return (
        [
            _normalise_op_units(op, nm_per_internal_unit=nm_per_internal_unit)
            for op in ops
        ],
        nm_per_internal_unit,
    )


def recorder_source_kind(nm_per_internal_unit: float | None) -> str:
    """
    Return the plotter-IR ``source_kind`` of a recording from its internal
    unit size: ``"PCB"`` for pcbnew's 1 nm unit (board and footprint plots),
    ``"SCH"`` otherwise (eeschema's 100 nm unit, or no viewport at all).

    A recording does not say whether a plot came from a board or a single
    footprint, or from a schematic or a single symbol; callers that know
    pass ``source_kind`` to :func:`load_recorder_dict`.
    """
    if (
        nm_per_internal_unit is not None
        and round(nm_per_internal_unit) == _PCB_NM_PER_INTERNAL_UNIT
    ):
        return "PCB"
    return "SCH"


# =============================================================================
# Op translation
# =============================================================================


def translate_recorder_op(raw_op: dict[str, Any]) -> KiCadPlotterOp:
    """
    Translate one recorder op dict (``{"kind": ..., "payload": {...}}``)
    into a canonical :class:`KiCadPlotterOp` whose payload uses the
    ``kicad.plotter_ir.a0`` field names.

    Unknown op kinds round-trip with their raw kind string preserved
    (matching :class:`KiCadPlotterOp` forward-compat behaviour).
    """
    if not isinstance(raw_op, dict):
        raise TypeError(f"recorder op must be a dict, got {type(raw_op).__name__}")

    kind = str(raw_op.get("kind", ""))
    payload = copy.deepcopy(raw_op.get("payload") or {})

    if kind == "PenTo" and "plume" in payload:
        payload["action"] = payload.pop("plume")
    elif kind == "PlotImage":
        width_px = payload.get("width_px")
        height_px = payload.get("height_px")
        scale_factor = payload.get("scale_factor")
        if (
            width_px is not None
            and height_px is not None
            and scale_factor is not None
        ):
            try:
                payload.setdefault("width_nm", float(width_px) * float(scale_factor))
                payload.setdefault("height_nm", float(height_px) * float(scale_factor))
            except (TypeError, ValueError):
                pass
    elif kind == "SetDash":
        if "width_nm" in payload and "line_width_nm" not in payload:
            payload["line_width_nm"] = payload.pop("width_nm")
        if "line_style" in payload:
            payload["line_style"] = _normalise_line_style(payload["line_style"])
    elif kind == "StartPlot" and "page_number" in payload and "page_name" not in payload:
        # PDF plots also pass the page name; then both are kept.
        payload["page_name"] = payload.pop("page_number")
    elif kind == "SetPageSettings" and "type" in payload:
        payload["page_type"] = payload.pop("type")

    return KiCadPlotterOp(kind=_coerce_kind(kind), payload=payload)


# =============================================================================
# Canvas translation
# =============================================================================


def translate_recorder_canvas(raw_canvas: Any) -> dict[str, Any] | None:
    """
    Translate the recorder ``canvas`` block into the IR ``canvas``
    field. The recorder uses ``type`` (mirroring ``PAGE_INFO::GetType()``);
    the IR uses ``page_type`` to match the ``SetPageSettings`` op.
    """
    if not isinstance(raw_canvas, dict):
        return None

    out = copy.deepcopy(raw_canvas)
    if "type" in out and "page_type" not in out:
        out["page_type"] = out.pop("type")
    return out


# =============================================================================
# Document loaders
# =============================================================================


def load_recorder_dict(
    data: dict[str, Any],
    *,
    source_path: str | Path | None = None,
    document_id: str | None = None,
    source_kind: str | None = None,
) -> KiCadPlotterDocument:
    """
    Translate a parsed ``kicad.plotter_recorder.v1`` dict into a
    :class:`KiCadPlotterDocument` containing a single
    ``"recorder_dump"`` record holding all translated ops in order.

    The recorder schema is flat (one ops list per dump file); we wrap
    those ops into one synthetic record so downstream tooling that
    iterates ``doc.records[].operations[]`` works without special-case
    code.

    ``source_kind`` defaults to :func:`recorder_source_kind` of the
    recording's internal unit. The recording's ``format``,
    ``output_file`` and ``plotter_config``, when present, are kept in
    ``extras`` as ``recorder_format``, ``recorder_output_file`` and
    ``recorder_plotter_config``.
    """
    if not isinstance(data, dict):
        raise TypeError(f"recorder payload must be a dict, got {type(data).__name__}")

    schema = str(data.get("schema", "")).strip()
    if schema != KICAD_PLOTTER_RECORDER_SCHEMA:
        raise ValueError(
            f"Unexpected recorder schema: {schema!r} "
            f"(expected {KICAD_PLOTTER_RECORDER_SCHEMA!r})"
        )

    ops_data = data.get("ops") or []
    if not isinstance(ops_data, list):
        raise ValueError("recorder 'ops' must be a list")

    translated_ops = [
        translate_recorder_op(op)
        for op in ops_data
        if isinstance(op, dict)
    ]
    operations, nm_per_internal_unit = normalise_recorder_op_units(translated_ops)

    canvas = translate_recorder_canvas(data.get("canvas"))

    source_str = str(source_path) if source_path is not None else None
    object_id = document_id
    if object_id is None and source_str:
        object_id = Path(source_str).stem
    if object_id is None:
        object_id = "recorder_dump"

    record = KiCadPlotterRecord(
        uuid="",
        kind="recorder_dump",
        object_id=object_id,
        operations=operations,
    )

    extras: dict[str, Any] = {}
    if nm_per_internal_unit is not None:
        extras["recorder_units"] = {
            "source_unit": "plotter_internal",
            "nm_per_internal_unit": nm_per_internal_unit,
        }
    for key in ("format", "output_file", "plotter_config"):
        if key in data:
            extras[f"recorder_{key}"] = copy.deepcopy(data[key])

    return KiCadPlotterDocument(
        records=[record],
        source_path=source_str,
        source_kind=source_kind or recorder_source_kind(nm_per_internal_unit),
        document_id=document_id,
        canvas=canvas,
        coordinate_space={"unit": "nm", "y_axis": "down"},
        extras=extras,
    )


def load_recorder_file(
    path: str | Path,
    *,
    source_kind: str | None = None,
) -> KiCadPlotterDocument:
    """
    Load and translate a ``kicad.plotter_recorder.v1`` JSON file, normally
    named ``<prefix>.<output-file-name>.json``. The document id is the file
    name without ``.json``.
    """
    file_path = Path(path)
    raw = json.loads(file_path.read_text(encoding="utf-8-sig"))
    return load_recorder_dict(
        raw,
        source_path=file_path,
        document_id=file_path.stem,
        source_kind=source_kind,
    )


__all__ = [
    "KICAD_PLOTTER_RECORDER_SCHEMA",
    "RECORDER_METADATA_KINDS",
    "RECORDER_NON_DRAWING_KINDS",
    "RECORDER_STATE_KINDS",
    "load_recorder_dict",
    "load_recorder_file",
    "normalise_recorder_op_units",
    "recorder_source_kind",
    "translate_recorder_canvas",
    "translate_recorder_op",
]
