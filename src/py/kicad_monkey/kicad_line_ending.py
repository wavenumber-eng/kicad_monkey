"""KiCad v11 stroke line endings / arrowheads (20260710 sym, 20260818 sch/pcb).

Implements the exact S-expression model, effective sizing, body shortening,
outward tangent rules, and polygon geometry from KiCad's
``common/line_ending.cpp`` and ``common/eda_shape.cpp``.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum
import math
from typing import Any, Sequence

from ._api_markers import public_api
from .kicad_primitives import Stroke
from .kicad_base import find_element, get_value

DEFAULT_RATIO_LENGTH = 5.0
DEFAULT_RATIO_WIDTH = 5.0

FIRST_SYM_LINE_ENDING_VERSION = 20260710
FIRST_SCH_LINE_ENDING_VERSION = 20260818
FIRST_PCB_LINE_ENDING_VERSION = 20260818

# 16-point Gauss-Legendre quadrature nodes and weights on [0, 1]
_GL16_NODES = (
    0.005299532504175034,
    0.027712488463383712,
    0.06718439880608414,
    0.12229779582249848,
    0.19106187779867814,
    0.2709916111713863,
    0.35919822461037054,
    0.4524937450811813,
    0.5475062549188187,
    0.6408017753896295,
    0.7290083888286137,
    0.8089381222013219,
    0.8777022041775015,
    0.9328156011939159,
    0.9722875115366163,
    0.994700467495825,
)
_GL16_WEIGHTS = (
    0.013576229705877047,
    0.031126761969323946,
    0.04757925584124639,
    0.062314485627766936,
    0.07479799440828837,
    0.08457825969750127,
    0.09130170752246179,
    0.09472530522753425,
    0.09472530522753425,
    0.09130170752246179,
    0.08457825969750127,
    0.07479799440828837,
    0.062314485627766936,
    0.04757925584124639,
    0.031126761969323946,
    0.013576229705877047,
)


@public_api
class LineEndingStyle(Enum):
    """KiCad ``LINE_ENDING_STYLE`` tokens."""

    NONE = "none"
    ARROW = "arrow"
    ARROW_OPEN = "arrow_open"
    CIRCLE = "circle"
    SQUARE = "square"

    @classmethod
    def from_token(cls, token: str | None) -> "LineEndingStyle":
        norm = str(token or "").strip().lower()
        for member in cls:
            if member.value == norm:
                return member
        return cls.NONE


@public_api
@dataclass
class LineEnding:
    """KiCad ``(start_shape ...)`` / ``(end_shape ...)`` sibling declaration."""

    style: LineEndingStyle = LineEndingStyle.NONE
    length: float | None = None
    width: float | None = None
    stroke: Stroke | None = None

    @property
    def is_active(self) -> bool:
        return self.style != LineEndingStyle.NONE

    @classmethod
    def from_sexp(cls, sexp: list[Any]) -> "LineEnding":
        """Parse ``(start_shape <style> [(length mm)] [(width mm)] [(stroke ...)])``."""
        style_tok = sexp[1] if len(sexp) > 1 and isinstance(sexp[1], str) else "none"
        style = LineEndingStyle.from_token(style_tok)
        raw_len = get_value(sexp, "length")
        raw_wid = get_value(sexp, "width")
        length = float(raw_len) if raw_len is not None else None
        width = float(raw_wid) if raw_wid is not None else None
        stroke_elem = find_element(sexp, "stroke")
        stroke = Stroke.from_sexp(stroke_elem) if stroke_elem is not None else None
        return cls(style=style, length=length, width=width, stroke=stroke)

    def to_sexp(self, tag: str = "start_shape") -> list[Any]:
        """Serialize to ``(<tag> <style> ...)`` matching KiCad's S-expr writer."""
        result: list[Any] = [tag, self.style.value]
        if self.length is not None and self.length > 0.0:
            result.append(["length", self.length])
        if self.width is not None and self.width > 0.0:
            result.append(["width", self.width])
        if self.stroke is not None and float(self.stroke.width or 0.0) > 0.0:
            result.append(self.stroke.to_sexp())
        return result

    @property
    def stroke_width_mm(self) -> float:
        if self.stroke is None:
            return 0.0
        return max(0.0, float(self.stroke.width or 0.0))

    def effective_size_mm(self, line_width_mm: float) -> tuple[float, float]:
        """Match KiCad ``LINE_ENDING::GetEffectiveSize``."""
        lw = max(0.0, float(line_width_mm))
        auto_len = lw * DEFAULT_RATIO_LENGTH
        auto_wid = lw * DEFAULT_RATIO_WIDTH
        raw_len = float(self.length or 0.0)
        raw_wid = float(self.width or 0.0)
        if raw_len > 0.0:
            eff_len = raw_len
        elif raw_wid > 0.0:
            eff_len = raw_wid
        else:
            eff_len = auto_len
        if raw_wid > 0.0:
            eff_wid = raw_wid
        elif raw_len > 0.0:
            eff_wid = raw_len
        else:
            eff_wid = auto_wid
        return eff_len, eff_wid

    def shorten_depth_mm(self, line_width_mm: float) -> float:
        """Match KiCad ``LINE_ENDING::GetShortenDepth``."""
        if not self.is_active:
            return 0.0
        eff_len, _ = self.effective_size_mm(line_width_mm)
        if self.style == LineEndingStyle.ARROW:
            raw = eff_len
        elif self.style == LineEndingStyle.ARROW_OPEN:
            raw = 0.0
        else:
            raw = 0.5 * eff_len
        sw = self.stroke_width_mm
        if sw > 0.0:
            raw = max(0.0, raw - 0.5 * sw)
        return raw

    def curve_orientation_depth_mm(self, line_width_mm: float) -> float:
        """Match KiCad ``LINE_ENDING::GetCurveOrientationDepth``."""
        if self.style == LineEndingStyle.ARROW_OPEN:
            return self.effective_size_mm(line_width_mm)[0]
        return self.shorten_depth_mm(line_width_mm)

    def plot_stroke_width_mm(self, line_width_mm: float) -> float:
        """Return stroke width passed to ``PlotPoly`` matching ``LINE_ENDING::Plot``."""
        sw = self.stroke_width_mm
        if self.style == LineEndingStyle.ARROW_OPEN:
            return sw if sw > 0.0 else max(0.0, float(line_width_mm))
        return sw if sw > 0.0 else 0.0

    @property
    def is_filled(self) -> bool:
        return self.is_active and self.style != LineEndingStyle.ARROW_OPEN

    def polygon_mm(
        self,
        point: tuple[float, float],
        tangent_rad: float,
        line_width_mm: float,
    ) -> list[tuple[float, float]]:
        """Return world-space polygon/polyline points matching ``LINE_ENDING::GetShapes``.

        ``tangent_rad`` is ``atan2(dy, dx)`` pointing outward from the body
        toward the endpoint in the caller's coordinate frame.
        """
        if not self.is_active:
            return []
        size_x, size_y = self.effective_size_mm(line_width_mm)
        if size_x <= 0.0 and size_y <= 0.0:
            return []
        local: list[tuple[float, float]] = []
        if self.style == LineEndingStyle.ARROW:
            hw = 0.5 * size_y
            local = [(0.0, 0.0), (-size_x, hw), (-size_x, -hw), (0.0, 0.0)]
        elif self.style == LineEndingStyle.ARROW_OPEN:
            hw = 0.5 * size_y
            local = [(-size_x, -hw), (0.0, 0.0), (-size_x, hw)]
        elif self.style == LineEndingStyle.CIRCLE:
            hx, hy = 0.5 * size_x, 0.5 * size_y
            n_seg = 32
            local = [
                (
                    hx * math.cos(2.0 * math.pi * i / n_seg),
                    hy * math.sin(2.0 * math.pi * i / n_seg),
                )
                for i in range(n_seg + 1)
            ]
        elif self.style == LineEndingStyle.SQUARE:
            hx, hy = 0.5 * size_x, 0.5 * size_y
            local = [(hx, hy), (hx, -hy), (-hx, -hy), (-hx, hy), (hx, hy)]
        else:
            return []
        c = math.cos(tangent_rad)
        s = math.sin(tangent_rad)
        px, py = point
        return [(px + x * c - y * s, py + x * s + y * c) for x, y in local]


def parse_line_endings(sexp: list[Any]) -> tuple[LineEnding | None, LineEnding | None]:
    """Extract optional sibling ``(start_shape ...)`` and ``(end_shape ...)`` forms."""
    start_elem = find_element(sexp, "start_shape")
    end_elem = find_element(sexp, "end_shape")
    start_shape = LineEnding.from_sexp(start_elem) if start_elem is not None else None
    end_shape = LineEnding.from_sexp(end_elem) if end_elem is not None else None
    if start_shape is not None and not start_shape.is_active:
        start_shape = None
    if end_shape is not None and not end_shape.is_active:
        end_shape = None
    return start_shape, end_shape


def take_line_endings(reader: Any) -> tuple[LineEnding | None, LineEnding | None]:
    """Claim ``start_shape`` and ``end_shape`` from a ``SexpReader``."""
    start_elem = reader.take_last("start_shape")
    end_elem = reader.take_last("end_shape")
    start_shape = LineEnding.from_sexp(start_elem) if start_elem is not None else None
    end_shape = LineEnding.from_sexp(end_elem) if end_elem is not None else None
    if start_shape is not None and not start_shape.is_active:
        start_shape = None
    if end_shape is not None and not end_shape.is_active:
        end_shape = None
    return start_shape, end_shape


def append_line_endings(
    result: list[Any],
    start_shape: LineEnding | None,
    end_shape: LineEnding | None,
) -> None:
    """Append active ``start_shape`` / ``end_shape`` S-expressions onto ``result``."""
    if start_shape is not None and start_shape.is_active:
        result.append(start_shape.to_sexp("start_shape"))
    if end_shape is not None and end_shape.is_active:
        result.append(end_shape.to_sexp("end_shape"))


def has_active_endings(
    start_shape: LineEnding | None,
    end_shape: LineEnding | None,
) -> bool:
    return bool(
        (start_shape is not None and start_shape.is_active)
        or (end_shape is not None and end_shape.is_active)
    )


def shorten_segment_mm(
    start: tuple[float, float],
    end: tuple[float, float],
    start_shape: LineEnding | None,
    end_shape: LineEnding | None,
    line_width_mm: float,
) -> tuple[tuple[float, float], tuple[float, float]] | None:
    """Shorten a line segment for active endings; return ``None`` if fully consumed."""
    dx = end[0] - start[0]
    dy = end[1] - start[1]
    length = math.hypot(dx, dy)
    if length <= 1e-12:
        return (start, end)
    sd = start_shape.shorten_depth_mm(line_width_mm) if start_shape is not None else 0.0
    ed = end_shape.shorten_depth_mm(line_width_mm) if end_shape is not None else 0.0
    if sd + ed >= length:
        return None
    ux, uy = dx / length, dy / length
    return (
        (start[0] + ux * sd, start[1] + uy * sd),
        (end[0] - ux * ed, end[1] - uy * ed),
    )


def segment_tangents(
    start: tuple[float, float],
    end: tuple[float, float],
) -> tuple[float, float]:
    """Return outward ``(start_tangent_rad, end_tangent_rad)`` for a segment."""
    end_t = math.atan2(end[1] - start[1], end[0] - start[0])
    start_t = end_t + math.pi
    return start_t, end_t


def _is_closed_poly(points: Sequence[tuple[float, float]]) -> bool:
    if len(points) < 3:
        return False
    return math.hypot(points[0][0] - points[-1][0], points[0][1] - points[-1][1]) <= 1e-6


def shorten_polyline_mm(
    points: Sequence[tuple[float, float]],
    start_shape: LineEnding | None,
    end_shape: LineEnding | None,
    line_width_mm: float,
) -> list[tuple[float, float]] | None:
    """Shorten an open polyline for active endings matching ``ShortenPolyForEndings``."""
    pts = list(points)
    if len(pts) < 2 or _is_closed_poly(pts):
        return pts
    sd = start_shape.shorten_depth_mm(line_width_mm) if start_shape is not None else 0.0
    ed = end_shape.shorten_depth_mm(line_width_mm) if end_shape is not None else 0.0
    if len(pts) == 2:
        shortened = shorten_segment_mm(pts[0], pts[1], start_shape, end_shape, line_width_mm)
        return [shortened[0], shortened[1]] if shortened is not None else None
    if sd > 0.0:
        dx = pts[1][0] - pts[0][0]
        dy = pts[1][1] - pts[0][1]
        seg_len = math.hypot(dx, dy)
        if seg_len > 1e-12:
            if sd >= seg_len:
                pts[0] = pts[1]
            else:
                pts[0] = (pts[0][0] + dx * (sd / seg_len), pts[0][1] + dy * (sd / seg_len))
    if ed > 0.0:
        dx = pts[-2][0] - pts[-1][0]
        dy = pts[-2][1] - pts[-1][1]
        seg_len = math.hypot(dx, dy)
        if seg_len > 1e-12:
            if ed >= seg_len:
                pts[-1] = pts[-2]
            else:
                pts[-1] = (pts[-1][0] + dx * (ed / seg_len), pts[-1][1] + dy * (ed / seg_len))
    return pts


def polyline_tangents(points: Sequence[tuple[float, float]]) -> tuple[float, float] | None:
    """Return outward ``(start_tangent_rad, end_tangent_rad)`` for an open polyline."""
    if len(points) < 2 or _is_closed_poly(points):
        return None
    start_t = math.atan2(points[0][1] - points[1][1], points[0][0] - points[1][0])
    end_t = math.atan2(points[-1][1] - points[-2][1], points[-1][0] - points[-2][0])
    return start_t, end_t


def _arc_from_3pts(
    start: tuple[float, float],
    mid: tuple[float, float],
    end: tuple[float, float],
) -> tuple[float, float, float, float, float] | None:
    ax, ay = start
    bx, by = mid
    cx, cy = end
    d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by))
    if abs(d) <= 1e-9:
        return None
    a2 = ax * ax + ay * ay
    b2 = bx * bx + by * by
    c2 = cx * cx + cy * cy
    ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d
    uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d
    r = math.hypot(ax - ux, ay - uy)
    if r <= 1e-9:
        return None
    a0 = math.atan2(ay - uy, ax - ux)
    am = math.atan2(by - uy, bx - ux)
    a1 = math.atan2(cy - uy, cx - ux)
    ccw_m = (am - a0) % (2.0 * math.pi)
    ccw_1 = (a1 - a0) % (2.0 * math.pi)
    sweep = ccw_1 if ccw_m <= ccw_1 else ccw_1 - 2.0 * math.pi
    return ux, uy, r, a0, sweep


def arc_tangents_and_shortened(
    start: tuple[float, float],
    mid: tuple[float, float],
    end: tuple[float, float],
    start_shape: LineEnding | None,
    end_shape: LineEnding | None,
    line_width_mm: float,
) -> tuple[
    tuple[tuple[float, float], tuple[float, float], tuple[float, float]] | None,
    float,
    float,
]:
    """Return ``(shortened_3pts_or_None, start_outward_tangent, end_outward_tangent)``."""
    parsed = _arc_from_3pts(start, mid, end)
    if parsed is None:
        st, et = segment_tangents(start, end)
        short = shorten_segment_mm(start, end, start_shape, end_shape, line_width_mm)
        if short is None:
            return None, st, et
        s0, e0 = short
        return (s0, (0.5 * (s0[0] + e0[0]), 0.5 * (s0[1] + e0[1])), e0), st, et
    cx, cy, r, a0, sweep = parsed
    a1 = a0 + sweep
    # Unshortened geometric outward tangents matching KiCad common/eda_shape.cpp:4167-4187
    if sweep < 0.0:
        start_t = a0 + 0.5 * math.pi
        end_t = a1 - 0.5 * math.pi
    else:
        start_t = a0 - 0.5 * math.pi
        end_t = a1 + 0.5 * math.pi
    arc_len = abs(r * sweep)
    sd = start_shape.shorten_depth_mm(line_width_mm) if start_shape is not None else 0.0
    ed = end_shape.shorten_depth_mm(line_width_mm) if end_shape is not None else 0.0
    if sd + ed >= arc_len:
        return None, start_t, end_t
    sign = 1.0 if sweep >= 0.0 else -1.0
    new_a0 = a0 + sign * (sd / r)
    new_sweep = sign * (abs(sweep) - (sd + ed) / r)
    new_am = new_a0 + 0.5 * new_sweep
    new_a1 = new_a0 + new_sweep
    return (
        (
            (cx + r * math.cos(new_a0), cy + r * math.sin(new_a0)),
            (cx + r * math.cos(new_am), cy + r * math.sin(new_am)),
            (cx + r * math.cos(new_a1), cy + r * math.sin(new_a1)),
        ),
        start_t,
        end_t,
    )


def _bezier_eval(
    pts: Sequence[tuple[float, float]], t: float
) -> tuple[float, float]:
    mt = 1.0 - t
    p0, p1, p2, p3 = pts[0], pts[1], pts[2], pts[3]
    return (
        mt**3 * p0[0] + 3.0 * mt**2 * t * p1[0] + 3.0 * mt * t**2 * p2[0] + t**3 * p3[0],
        mt**3 * p0[1] + 3.0 * mt**2 * t * p1[1] + 3.0 * mt * t**2 * p2[1] + t**3 * p3[1],
    )


def _bezier_speed(pts: Sequence[tuple[float, float]], t: float) -> float:
    mt = 1.0 - t
    p0, p1, p2, p3 = pts[0], pts[1], pts[2], pts[3]
    dx = 3.0 * (mt**2 * (p1[0] - p0[0]) + 2.0 * mt * t * (p2[0] - p1[0]) + t**2 * (p3[0] - p2[0]))
    dy = 3.0 * (mt**2 * (p1[1] - p0[1]) + 2.0 * mt * t * (p2[1] - p1[1]) + t**2 * (p3[1] - p2[1]))
    return math.hypot(dx, dy)


def _bezier_arc_length(pts: Sequence[tuple[float, float]], t_end: float) -> float:
    if t_end <= 0.0:
        return 0.0
    total = 0.0
    for node, weight in zip(_GL16_NODES, _GL16_WEIGHTS, strict=True):
        total += weight * _bezier_speed(pts, node * t_end)
    return total * t_end


def _bezier_t_at_distance(pts: Sequence[tuple[float, float]], target: float) -> float:
    lo, hi = 0.0, 1.0
    for _ in range(24):
        mid = 0.5 * (lo + hi)
        if _bezier_arc_length(pts, mid) < target:
            lo = mid
        else:
            hi = mid
    return 0.5 * (lo + hi)


def _bezier_split(
    pts: Sequence[tuple[float, float]], t: float
) -> tuple[list[tuple[float, float]], list[tuple[float, float]]]:
    def _lerp(a: tuple[float, float], b: tuple[float, float]) -> tuple[float, float]:
        return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)

    p0, p1, p2, p3 = pts[0], pts[1], pts[2], pts[3]
    q0, q1, q2 = _lerp(p0, p1), _lerp(p1, p2), _lerp(p2, p3)
    r0, r1 = _lerp(q0, q1), _lerp(q1, q2)
    s0 = _lerp(r0, r1)
    return [p0, q0, r0, s0], [s0, r1, q2, p3]


def _bezier_subcurve(
    pts: Sequence[tuple[float, float]], t0: float, t1: float
) -> list[tuple[float, float]]:
    _, right = _bezier_split(pts, t0)
    if t1 >= 1.0 or t0 >= 1.0:
        return right
    u = (t1 - t0) / (1.0 - t0)
    left, _ = _bezier_split(right, u)
    return left


def bezier_tangents_and_shortened(
    pts: Sequence[tuple[float, float]],
    start_shape: LineEnding | None,
    end_shape: LineEnding | None,
    line_width_mm: float,
) -> tuple[list[tuple[float, float]] | None, float, float]:
    """Return ``(shortened_4pts_or_None, start_outward_tangent, end_outward_tangent)``."""
    p0, p1, p2, p3 = pts[0], pts[1], pts[2], pts[3]
    total_len = _bezier_arc_length(pts, 1.0)
    sd = start_shape.shorten_depth_mm(line_width_mm) if start_shape is not None else 0.0
    ed = end_shape.shorten_depth_mm(line_width_mm) if end_shape is not None else 0.0
    shortened: list[tuple[float, float]] | None
    if total_len <= 1e-12 or sd + ed >= total_len:
        shortened = None
    else:
        t0 = _bezier_t_at_distance(pts, sd) if sd > 0.0 else 0.0
        t1 = _bezier_t_at_distance(pts, total_len - ed) if ed > 0.0 else 1.0
        shortened = _bezier_subcurve(pts, t0, t1) if t1 > t0 else None

    # Outward tangents matching common/eda_shape.cpp:4189-4288
    if start_shape is not None and start_shape.style == LineEndingStyle.ARROW_OPEN and total_len > 1e-12:
        d = min(total_len, start_shape.curve_orientation_depth_mm(line_width_mm))
        sample = _bezier_eval(pts, _bezier_t_at_distance(pts, d))
        start_t = math.atan2(p0[1] - sample[1], p0[0] - sample[0])
    elif shortened is not None and sd > 0.0:
        start_t = math.atan2(p0[1] - shortened[0][1], p0[0] - shortened[0][0])
    else:
        dx, dy = p0[0] - p1[0], p0[1] - p1[1]
        if math.hypot(dx, dy) <= 1e-12:
            dx, dy = p0[0] - p3[0], p0[1] - p3[1]
        start_t = math.atan2(dy, dx)

    if end_shape is not None and end_shape.style == LineEndingStyle.ARROW_OPEN and total_len > 1e-12:
        d = min(total_len, end_shape.curve_orientation_depth_mm(line_width_mm))
        sample = _bezier_eval(pts, _bezier_t_at_distance(pts, max(0.0, total_len - d)))
        end_t = math.atan2(p3[1] - sample[1], p3[0] - sample[0])
    elif shortened is not None and ed > 0.0:
        end_t = math.atan2(p3[1] - shortened[3][1], p3[0] - shortened[3][0])
    else:
        dx, dy = p3[0] - p2[0], p3[1] - p2[1]
        if math.hypot(dx, dy) <= 1e-12:
            dx, dy = p3[0] - p0[0], p3[1] - p0[1]
        end_t = math.atan2(dy, dx)

    return shortened, start_t, end_t


def line_ending_plot_poly_ops(
    point: tuple[float, float],
    tangent_rad: float,
    ending: LineEnding | None,
    line_width_mm: float,
    *,
    stroke_color: str | None = None,
) -> list[Any]:
    """Emit zero or one ``PlotPoly`` ``KiCadPlotterOp`` for one active line ending."""
    if ending is None or not ending.is_active:
        return []
    poly_mm = ending.polygon_mm(point, tangent_rad, line_width_mm)
    if len(poly_mm) < 2:
        return []
    from .kicad_plotter_ir import (
        KiCadFillType,
        KiCadLineStyle,
        KiCadPlotterOp,
        styled_plotter_op,
    )

    pts_nm = [(int(round(x * 1_000_000)), int(round(y * 1_000_000))) for x, y in poly_mm]
    fill = KiCadFillType.FILLED_SHAPE if ending.is_filled else KiCadFillType.NO_FILL
    w_nm = int(round(ending.plot_stroke_width_mm(line_width_mm) * 1_000_000))
    op = KiCadPlotterOp.plot_poly(points=pts_nm, fill=fill, width_nm=w_nm)
    if stroke_color is not None:
        op = styled_plotter_op(
            op,
            stroke_color=stroke_color,
            fill_color=stroke_color if ending.is_filled else None,
            line_style=KiCadLineStyle.SOLID,
        )
    return [op]


__all__ = [
    "DEFAULT_RATIO_LENGTH",
    "DEFAULT_RATIO_WIDTH",
    "FIRST_PCB_LINE_ENDING_VERSION",
    "FIRST_SCH_LINE_ENDING_VERSION",
    "FIRST_SYM_LINE_ENDING_VERSION",
    "LineEnding",
    "LineEndingStyle",
    "append_line_endings",
    "arc_tangents_and_shortened",
    "bezier_tangents_and_shortened",
    "has_active_endings",
    "line_ending_plot_poly_ops",
    "parse_line_endings",
    "polyline_tangents",
    "segment_tangents",
    "shorten_polyline_mm",
    "shorten_segment_mm",
    "take_line_endings",
]
