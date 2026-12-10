"""KiCad schematic hatch-fill polygon generation.

Mirrors ``EDA_SHAPE::UpdateHatching`` (``common/eda_shape.cpp:783-903``),
``SCH_SHAPE::GetHatchLineWidth`` / ``GetHatchLineSpacing``
(``eeschema/sch_shape.h:72-80``), and ``SHAPE_POLY_SET::GenerateHatchLines``
(``libs/kimath/src/geometry/shape_poly_set.cpp:4279-4390``).

Both the Python and Rust schematic Plotter-IR lanes share this exact algorithm
so hatched graphics and text boxes produce identical ``PlotPoly`` strip ops.
"""

from __future__ import annotations

import math
from typing import List, Sequence, Tuple

PointNm = Tuple[int, int]

_HATCH_CAP_ANGLES_RAD: Tuple[float, ...] = tuple(
    math.radians(deg) for deg in (-90.0, -45.0, 0.0, 45.0, 90.0)
)
_CIRCLE_SEGMENTS = 64
_CORNER_SEGMENTS = 8


def _ki_round(value: float) -> int:
    if value >= 0.0:
        return int(math.floor(value + 0.5))
    return int(math.ceil(value - 0.5))


def _trunc_div(a: int, b: int) -> int:
    """Integer division truncating toward zero (matches C++ ``a / b``)."""
    if a < 0:
        return -((-a) // b)
    return a // b


def hatch_slopes(fill_value: str) -> Tuple[float, ...]:
    """Return KiCad hatch scan slopes for a schematic fill mode."""
    if fill_value == "HATCH":
        return (-1.0,)
    if fill_value == "REVERSE_HATCH":
        return (1.0,)
    if fill_value == "CROSS_HATCH":
        return (1.0, -1.0)
    return ()


def rect_boundary_nm(
    x1: int, y1: int, x2: int, y2: int, corner_radius_nm: int = 0
) -> List[PointNm]:
    """Convert a schematic rectangle (optionally rounded) to an open polygon ring."""
    left, right = (x1, x2) if x1 <= x2 else (x2, x1)
    top, bottom = (y1, y2) if y1 <= y2 else (y2, y1)
    if right <= left or bottom <= top:
        return []
    r = min(max(0, int(corner_radius_nm)), (right - left) // 2, (bottom - top) // 2)
    if r <= 0:
        return [(left, top), (right, top), (right, bottom), (left, bottom)]

    # Clockwise rounded corners in Y-down screen coordinates.
    corners = (
        (right - r, top + r, -math.pi / 2.0, 0.0),
        (right - r, bottom - r, 0.0, math.pi / 2.0),
        (left + r, bottom - r, math.pi / 2.0, math.pi),
        (left + r, top + r, math.pi, 1.5 * math.pi),
    )
    pts: List[PointNm] = []
    for cx, cy, start_a, end_a in corners:
        for step in range(_CORNER_SEGMENTS + 1):
            a = start_a + (end_a - start_a) * (step / _CORNER_SEGMENTS)
            pt = (_ki_round(cx + r * math.cos(a)), _ki_round(cy + r * math.sin(a)))
            if not pts or pts[-1] != pt:
                pts.append(pt)
    if len(pts) > 1 and pts[-1] == pts[0]:
        pts.pop()
    return pts


def circle_boundary_nm(cx: int, cy: int, diameter_nm: int) -> List[PointNm]:
    """Sample a schematic circle into a closed polygon ring."""
    if diameter_nm <= 0:
        return []
    r = diameter_nm / 2.0
    pts: List[PointNm] = []
    for i in range(_CIRCLE_SEGMENTS):
        a = (2.0 * math.pi * i) / _CIRCLE_SEGMENTS
        pt = (_ki_round(cx + r * math.cos(a)), _ki_round(cy + r * math.sin(a)))
        if not pts or pts[-1] != pt:
            pts.append(pt)
    if len(pts) > 1 and pts[-1] == pts[0]:
        pts.pop()
    return pts


def polyline_boundary_nm(points: Sequence[Sequence[int]]) -> List[PointNm]:
    """Extract an open vertex ring of >=3 vertices from a polyline."""
    pts: List[PointNm] = [(int(p[0]), int(p[1])) for p in points]
    while len(pts) > 1 and pts[-1] == pts[0]:
        pts.pop()
    return pts if len(pts) >= 3 else []


def _point_on_segment(px: int, py: int, ax: int, ay: int, bx: int, by: int) -> bool:
    if px < min(ax, bx) - 1 or px > max(ax, bx) + 1:
        return False
    if py < min(ay, by) - 1 or py > max(ay, by) + 1:
        return False
    dx = bx - ax
    dy = by - ay
    seg_len_sq = dx * dx + dy * dy
    if seg_len_sq == 0:
        return abs(px - ax) <= 1 and abs(py - ay) <= 1
    cross = abs((px - ax) * dy - (py - ay) * dx)
    return cross * cross <= seg_len_sq


def _polygon_contains(ring: Sequence[PointNm], px: int, py: int) -> bool:
    """Even-odd point-in-polygon check with 1 nm boundary tolerance."""
    n = len(ring)
    inside = False
    for i in range(n):
        ax, ay = ring[i]
        bx, by = ring[(i + 1) % n]
        if _point_on_segment(px, py, ax, ay, bx, by):
            return True
        if (ay > py) != (by > py):
            x_intersect = ax + (py - ay) * (bx - ax) / (by - ay)
            if px < x_intersect:
                inside = not inside
    return inside


def _oval_strip_polygon(p1: PointNm, p2: PointNm, line_width_nm: int) -> List[PointNm]:
    """Expand a hatch segment into a filled oval strip polygon of width ``line_width_nm``."""
    dx = float(p2[0] - p1[0])
    dy = float(p2[1] - p1[1])
    length = math.hypot(dx, dy)
    if length <= 0.0:
        return []
    ux = dx / length
    uy = dy / length
    radius = line_width_nm / 2.0
    base_angle = math.atan2(uy, ux)

    pts: List[PointNm] = []
    # Cap around p2 (-90 deg .. +90 deg relative to segment direction)
    for delta in _HATCH_CAP_ANGLES_RAD:
        a = base_angle + delta
        pt = (_ki_round(p2[0] + radius * math.cos(a)), _ki_round(p2[1] + radius * math.sin(a)))
        if not pts or pts[-1] != pt:
            pts.append(pt)
    # Cap around p1 (+90 deg .. +270 deg relative to segment direction)
    for delta in _HATCH_CAP_ANGLES_RAD:
        a = base_angle + math.pi + delta
        pt = (_ki_round(p1[0] + radius * math.cos(a)), _ki_round(p1[1] + radius * math.sin(a)))
        if not pts or pts[-1] != pt:
            pts.append(pt)
    if len(pts) < 3:
        return []
    if pts[-1] != pts[0]:
        pts.append(pts[0])
    return pts


def generate_hatch_polygons_nm(
    ring: Sequence[PointNm],
    fill_value: str,
    effective_width_nm: int,
) -> List[List[PointNm]]:
    """Generate filled hatch-strip polygons matching KiCad ``EDA_SHAPE::UpdateHatching``.

    * ``line_width_nm = effective_width_nm // 2`` (``SCH_SHAPE::GetHatchLineWidth``)
    * ``spacing_nm = line_width_nm * 40`` (``SCH_SHAPE::GetHatchLineSpacing``)
    * If ``major_axis // spacing_nm > 100``: ``spacing_nm = major_axis // 100``
    """
    slopes = hatch_slopes(fill_value)
    if not slopes or len(ring) < 3 or effective_width_nm <= 0:
        return []

    line_width_nm = effective_width_nm // 2
    if line_width_nm <= 0:
        return []
    spacing_nm = line_width_nm * 40
    if spacing_nm <= 0:
        return []

    min_x = min(p[0] for p in ring)
    max_x = max(p[0] for p in ring)
    min_y = min(p[1] for p in ring)
    max_y = max(p[1] for p in ring)
    major_axis = max(max_x - min_x, max_y - min_y)
    if major_axis <= 0:
        return []

    if major_axis // spacing_nm > 100:
        spacing_nm = major_axis // 100
    if spacing_nm <= 0:
        return []

    n = len(ring)
    strips: List[List[PointNm]] = []
    for slope in slopes:
        if slope > 0.0:
            max_a = _ki_round(max_y - slope * min_x)
            min_a = _ki_round(min_y - slope * max_x)
        else:
            max_a = _ki_round(max_y - slope * max_x)
            min_a = _ki_round(min_y - slope * min_x)
        min_a = _trunc_div(min_a, spacing_nm) * spacing_nm

        a = min_a
        while a < max_a:
            intersections: List[PointNm] = []
            for i in range(n):
                x0, y0 = ring[i]
                x1, y1 = ring[(i + 1) % n]
                d0 = y0 - slope * x0 - a
                d1 = y1 - slope * x1 - a
                if d0 == 0.0 and d1 == 0.0:
                    continue
                if (d0 <= 0.0 and d1 >= 0.0) or (d0 >= 0.0 and d1 <= 0.0):
                    denom = d0 - d1
                    if denom == 0.0:
                        continue
                    t = d0 / denom
                    ix = _ki_round(x0 + t * (x1 - x0))
                    iy = _ki_round(y0 + t * (y1 - y0))
                    if min_x <= ix <= max_x and min_y <= iy <= max_y:
                        intersections.append((ix, iy))

            if len(intersections) > 2:
                intersections.sort(key=lambda pt: (-pt[0], -pt[1]))

            for ip in range(len(intersections) - 1):
                p1 = intersections[ip]
                p2 = intersections[ip + 1]
                if p1 == p2:
                    continue
                mid_x = _trunc_div(p1[0] + p2[0], 2)
                mid_y = _trunc_div(p1[1] + p2[1], 2)
                if _polygon_contains(ring, mid_x, mid_y):
                    strip = _oval_strip_polygon(p1, p2, line_width_nm)
                    if len(strip) >= 3:
                        strips.append(strip)

            a += spacing_nm

    return strips
