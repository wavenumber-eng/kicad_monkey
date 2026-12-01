"""A footprint's pad lands and holes, placed from KiCad's pad data.

A pad's position is saved relative to its footprint and its orientation as an
absolute angle (``pcb_io_kicad_sexpr.cpp``), so ``place_pad`` turns a pad's
shape by the difference before turning it with the footprint.

``footprint_pad_region`` is a footprint's pad land on one side, for
designators with no model drawing.

As Rust's ``pcb_svg/designator_pads.rs``: the real pad shapes on the side's
outer copper (``F.Cu``/``B.Cu`` or ``*.Cu``), electrical pads first and
non-plated holes only when nothing else is there, merged and wrapped in one
convex hull, so a round test point keeps a round region. Circles and ovals
are 32-gons and roundrect corners 6 segments per quarter, as in Rust.
Chamfered pads are cut as KiCad's ``TransformRoundChamferedRectToPolygon``.
"""

from __future__ import annotations

import math
from typing import Any

from shapely.geometry import Polygon
from shapely.ops import unary_union

from .kicad_cruncher_pcb_board_occlusion import place_pad, tag

Ring = list[tuple[float, float]]


def _side_pads(footprint: Any, side: str, *, front_and_back: bool = False) -> list[Any]:
    """The footprint's pads with a land on ``side``'s outer copper.

    ``front_and_back`` also takes KiCad's ``F&B.Cu`` (both outer layers), where
    non-plated holes are usually saved. The designator region leaves it out, as
    Rust's ``pad_is_visible_on_side`` does.
    """
    names = {"F.Cu" if side == "top" else "B.Cu", "*.Cu"}
    if front_and_back:
        names.add("F&B.Cu")
    return [pad for pad in footprint.pads if names.intersection(pad.layers)]


def footprint_pad_box(
    footprint: Any, side: str, origin: tuple[float, float]
) -> tuple[float, float, float, float] | None:
    """The box of every pad land on ``side``'s outer copper on the canvas, or ``None``.

    Non-plated pads count where they have a land there, as acr's component pad
    box (``DesignatorPads.box_mils``); the shapes are ``footprint_pad_region``'s.
    """
    polygons = [
        place_pad(polygon, footprint, pad, origin, drill=False)
        for pad in _side_pads(footprint, side, front_and_back=True)
        for polygon in _pad_polygons(pad)
    ]
    if not polygons:
        return None
    x0, y0, x1, y1 = unary_union(polygons).bounds
    return x0, y0, x1, y1


def footprint_pad_shapes(footprint: Any, side: str, origin: tuple[float, float]) -> list[Any]:
    """The ``pad_shape`` outlines on the canvas: each copper pad on ``side``.

    A pad is its ``footprint_pad_region`` shapes merged; then each non-plated
    hole, a circle or slot of its drill.
    """
    shapes = []
    for pad in _side_pads(footprint, side, front_and_back=True):
        if tag(pad.pad_type) == "np_thru_hole":
            continue
        placed = [
            place_pad(polygon, footprint, pad, origin, drill=False)
            for polygon in _pad_polygons(pad)
        ]
        if placed:
            shapes.extend(_polygons(unary_union(placed)))
    for pad in footprint.pads:
        if tag(pad.pad_type) != "np_thru_hole":
            continue
        diameter = _positive(getattr(pad, "drill", None))
        width = _positive(getattr(pad, "drill_width", None)) or diameter
        height = _positive(getattr(pad, "drill_height", None)) or diameter
        if width is not None and height is not None:
            hole = Polygon(_oval(width, height, 32))
            shapes.append(place_pad(hole, footprint, pad, origin, drill=True))
    return shapes


def _polygons(geometry: Any) -> list[Any]:
    if geometry.is_empty:
        return []
    if geometry.geom_type == "Polygon":
        return [geometry]
    return [part for part in getattr(geometry, "geoms", ()) if part.geom_type == "Polygon"]


def _positive(value: Any) -> float | None:
    try:
        number = float(value)
    except (TypeError, ValueError):
        return None
    return number if math.isfinite(number) and number > 0 else None


def footprint_pad_region(footprint: Any, side: str, origin: tuple[float, float]) -> Any | None:
    """The convex hull of the footprint's pads on ``side`` on the canvas, or ``None``."""
    candidates = _side_pads(footprint, side)
    electrical = [pad for pad in candidates if tag(pad.pad_type) != "np_thru_hole"]
    polygons = [
        place_pad(polygon, footprint, pad, origin, drill=False)
        for pad in electrical or candidates
        for polygon in _pad_polygons(pad)
    ]
    if not polygons:
        return None
    return unary_union(polygons).convex_hull


def _pad_polygons(pad: Any) -> list[Polygon]:
    shape = tag(pad.shape)
    width, height = float(pad.size_x), float(pad.size_y)
    radius_ratio = pad.roundrect_rratio if pad.roundrect_rratio is not None else 0.25
    chamfered = frozenset(pad.chamfer_corners or ()) & _CHAMFER_CORNERS
    chamfer_ratio = pad.chamfer_ratio if pad.chamfer_ratio is not None else 0.2
    # KiCad's parser makes a pad with a chamfer ratio above 0 or chamfered
    # corners a chamfered rectangle, whatever its shape token; the ratios it
    # leaves out are PAD's defaults (0.25 and 0.2).
    if chamfered or (pad.chamfer_ratio or 0) > 0:
        shape = "chamfered_rect"
    if shape == "circle":
        rings = [_ellipse(width / 2, height / 2, 32)]
    elif shape == "oval":
        rings = [_oval(width, height, 32)]
    elif shape == "roundrect":
        rings = [_roundrect(width, height, float(radius_ratio), 6)]
    elif shape == "chamfered_rect":
        rings = [
            _roundrect(
                width,
                height,
                float(radius_ratio),
                6,
                chamfer_ratio=float(chamfer_ratio),
                chamfered=chamfered,
            )
        ]
    elif shape == "trapezoid":
        rings = [
            _trapezoid(width, height, float(pad.rect_delta_x or 0), float(pad.rect_delta_y or 0))
        ]
    elif shape == "custom":
        # KiCad's PAD::MergePrimitivesAsPolygon: the anchor, a rect of the pad
        # size for (anchor rect), else a circle of diameter size x (PAD's
        # default anchor), with the primitives; the union follows.
        anchor = getattr(getattr(pad, "custom_options", None), "anchor", None)
        rings = [
            _rectangle(width, height) if anchor == "rect" else _ellipse(width / 2, width / 2, 32)
        ]
        rings.extend(_custom_rings(pad))
    else:
        rings = [_rectangle(width, height)]
    polygons = []
    for ring in rings:
        if len(ring) < 3:
            continue
        polygon = Polygon(ring)
        if polygon.area > 1e-12:
            polygons.append(polygon if polygon.is_valid else polygon.buffer(0))
    return polygons


def _custom_rings(pad: Any) -> list[Ring]:
    """A custom pad's polygon, rectangle and circle primitives in pad coordinates."""
    from kicad_monkey.kicad_base import find_element

    rings: list[Ring] = []
    for primitive in pad.custom_primitives:
        kind = str(primitive.primitive_type)
        if kind == "gr_poly":
            if len(primitive.points) >= 3 and not primitive.unsupported_point_kinds:
                rings.append([(float(x), float(y)) for x, y in primitive.points])
            continue
        raw = getattr(primitive, "_raw_sexp", None) or []
        if kind == "gr_rect":
            start, end = find_element(raw, "start"), find_element(raw, "end")
            if start and end:
                x0, y0, x1, y1 = float(start[1]), float(start[2]), float(end[1]), float(end[2])
                rings.append([(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
        elif kind == "gr_circle":
            center, end = find_element(raw, "center"), find_element(raw, "end")
            if center and end:
                cx, cy = float(center[1]), float(center[2])
                radius = math.hypot(float(end[1]) - cx, float(end[2]) - cy)
                rings.append([(x + cx, y + cy) for x, y in _ellipse(radius, radius, 32)])
    return rings


def _rectangle(width: float, height: float) -> Ring:
    x, y = width / 2, height / 2
    return [(-x, -y), (x, -y), (x, y), (-x, y)]


def _ellipse(radius_x: float, radius_y: float, segments: int) -> Ring:
    return [
        (
            radius_x * math.cos(math.tau * index / segments),
            radius_y * math.sin(math.tau * index / segments),
        )
        for index in range(segments)
    ]


def _oval(width: float, height: float, segments: int) -> Ring:
    if abs(width - height) <= 1e-12:
        return _ellipse(width / 2, height / 2, segments)
    horizontal = width > height
    radius = min(width, height) / 2
    offset = (max(width, height) - 2 * radius) / 2
    ring = []
    for index in range(segments):
        angle = math.tau * index / segments
        cosine, sine = math.cos(angle), math.sin(angle)
        if horizontal:
            ring.append((radius * cosine + (offset if cosine >= 0 else -offset), radius * sine))
        else:
            ring.append((radius * cosine, radius * sine + (offset if sine >= 0 else -offset)))
    return ring


_CHAMFER_CORNERS = frozenset({"top_left", "top_right", "bottom_left", "bottom_right"})
# The corners in ring order (KiCad's corner order, from bottom right) in pad
# coordinates, y down, each with its KiCad chamfer name and its arc's start angle.
_CORNERS = (
    (1.0, 1.0, "bottom_right", 0.0),
    (-1.0, 1.0, "bottom_left", 90.0),
    (-1.0, -1.0, "top_left", 180.0),
    (1.0, -1.0, "top_right", 270.0),
)


def _roundrect(
    width: float,
    height: float,
    ratio: float,
    segments: int,
    *,
    chamfer_ratio: float = 0.0,
    chamfered: frozenset[str] = frozenset(),
) -> Ring:
    """A rounded and chamfered rectangle, as KiCad's ``TransformRoundChamferedRectToPolygon``.

    A corner named in ``chamfered`` loses its rounding and is cut along both its
    edges by ``chamfer_ratio`` of the shorter side (left sharp when that is 0);
    the others are quarter circles of ``ratio`` of the shorter side, clamped to
    0.5 as ``PAD::SetRoundRectRadiusRatio``, ``segments`` per quarter. Corners
    that meet when two cuts span a side are kept once, as KiCad's
    ``CornerListRemoveDuplicates``.
    """
    shorter = min(width, height)
    radius = min(shorter * min(max(ratio, 0.0), 0.5), shorter / 2)
    if radius <= 1e-12 and not chamfered:
        return _rectangle(width, height)
    chamfer = max(0.0, chamfer_ratio * shorter)
    ring: Ring = []
    for sign_x, sign_y, name, start in _CORNERS:
        x, y = sign_x * width / 2, sign_y * height / 2
        if name in chamfered:
            if chamfer <= 0:
                ring.append((x, y))
                continue
            # The cut's end on the incoming edge, then on the outgoing edge.
            vertical, horizontal = (x, y - sign_y * chamfer), (x - sign_x * chamfer, y)
            ring.extend((vertical, horizontal) if start in (0.0, 180.0) else (horizontal, vertical))
        elif radius <= 1e-12:
            ring.append((x, y))
        else:
            cx, cy = x - sign_x * radius, y - sign_y * radius
            for index in range(segments + 1):
                angle = math.radians(start + 90.0 * index / segments)
                ring.append((cx + radius * math.cos(angle), cy + radius * math.sin(angle)))
    if len(chamfered) > 1 and 2 * chamfer >= shorter:
        ring = [
            point for index, point in enumerate(ring) if math.dist(point, ring[index - 1]) > 1e-12
        ]
    return ring


def _trapezoid(width: float, height: float, delta_x: float, delta_y: float) -> Ring:
    return [
        (-width / 2 - delta_x / 2, -height / 2 - delta_y / 2),
        (width / 2 + delta_x / 2, -height / 2 + delta_y / 2),
        (width / 2 - delta_x / 2, height / 2 - delta_y / 2),
        (-width / 2 + delta_x / 2, height / 2 + delta_y / 2),
    ]


__all__ = ["footprint_pad_box", "footprint_pad_region", "footprint_pad_shapes"]
