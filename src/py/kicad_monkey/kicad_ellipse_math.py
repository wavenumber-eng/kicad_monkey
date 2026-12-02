"""Shared KiCad v11 ellipse geometry, bold 1.6x stroke width, polyline closing fixup,
and legacy PNG PPI scale migration helpers.

Calibrated directly against KiCad 10.99 / 11.0 source:
- libs/kimath/src/geometry/ellipse.cpp & shape_ellipse.cpp (20260508)
- common/eda_text.cpp GetEffectiveTextPenWidth / BOLD_STROKE_MULTIPLIER (20260826)
- eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp (20260623, 20260803)
"""

from __future__ import annotations

from contextvars import ContextVar
import math
from typing import Sequence, Tuple

BOLD_STROKE_MULTIPLIER = 1.6
VERSION_BOLD_STROKE_MULTIPLIER = 20260826
VERSION_PNG_PPI_FIX = 20260623
VERSION_LEGACY_300DPI_IMAGE = 20230121

_ACTIVE_FILE_VERSION: ContextVar[int | None] = ContextVar(
    "_kicad_active_file_version", default=None
)


def current_file_version(explicit: int | None = None) -> int | None:
    """Return explicit file version or active context file version."""
    return explicit if explicit is not None else _ACTIVE_FILE_VERSION.get()


def set_active_file_version(version: int | None):
    """Set the active KiCad file version for nested IR builders."""
    return _ACTIVE_FILE_VERSION.set(version)


def reset_active_file_version(token) -> None:
    """Restore the previous active KiCad file version."""
    _ACTIVE_FILE_VERSION.reset(token)


def _normalize_ellipse_params(
    major_r: float,
    minor_r: float,
    rot_deg: float,
    start_deg: float | None = None,
    end_deg: float | None = None,
) -> tuple[float, float, float, float | None, float | None]:
    a = abs(float(major_r))
    b = abs(float(minor_r))
    rot = float(rot_deg)
    s = None if start_deg is None else float(start_deg)
    e = None if end_deg is None else float(end_deg)
    if a < b:
        a, b = b, a
        rot += 90.0
        if s is not None:
            s -= 90.0
        if e is not None:
            e -= 90.0
    return a, b, rot, s, e


def sample_ellipse_points_mm(
    cx: float,
    cy: float,
    major_r: float,
    minor_r: float,
    rot_deg: float,
    start_deg: float | None = None,
    end_deg: float | None = None,
    *,
    max_error_mm: float = 0.005,
    min_segments: int = 32,
    close: bool = True,
) -> list[tuple[float, float]]:
    """Sample a KiCad Y-down ellipse or elliptical arc into polyline points (mm).

    Follows KiCad ``ELLIPSE::Evaluate(t)``:
        lx = a * cos(t), ly = b * sin(t)
        pt = center + R(rot_deg) * (lx, ly)
    where ``t`` is eccentric anomaly in degrees and ``rot_deg`` is clockwise in Y-down.
    """
    a, b, rot, s_deg, e_deg = _normalize_ellipse_params(
        major_r, minor_r, rot_deg, start_deg, end_deg
    )
    if a <= 1e-12 and b <= 1e-12:
        return [(cx, cy)]

    is_arc = s_deg is not None and e_deg is not None
    if is_arc:
        assert s_deg is not None and e_deg is not None
        sweep_deg = (e_deg - s_deg) % 360.0
        if sweep_deg <= 1e-9:
            sweep_deg = 360.0
        t0 = math.radians(s_deg)
        sweep_rad = math.radians(sweep_deg)
    else:
        t0 = 0.0
        sweep_rad = 2.0 * math.pi

    # Adaptive segment count based on chord sagitta error <= max_error_mm
    r_max = max(a, b)
    if r_max > max_error_mm and max_error_mm > 0.0:
        dtheta = 2.0 * math.acos(max(-1.0, min(1.0, 1.0 - max_error_mm / r_max)))
        adaptive = int(math.ceil(sweep_rad / max(dtheta, 1e-4)))
    else:
        adaptive = min_segments
    segs = max(min_segments if not is_arc else max(16, int(min_segments * sweep_rad / (2.0 * math.pi))), min(adaptive, 256))

    rot_rad = math.radians(rot)
    cr = math.cos(rot_rad)
    sr = math.sin(rot_rad)

    pts: list[tuple[float, float]] = []
    count = segs + 1
    for i in range(count):
        if not is_arc and i == segs:
            if close and pts:
                pts.append(pts[0])
            break
        t = t0 + sweep_rad * (i / segs)
        lx = a * math.cos(t)
        ly = b * math.sin(t)
        wx = cx + lx * cr - ly * sr
        wy = cy + lx * sr + ly * cr
        pts.append((wx, wy))
    return pts


def ellipse_bounds_mm(
    cx: float,
    cy: float,
    major_r: float,
    minor_r: float,
    rot_deg: float,
    start_deg: float | None = None,
    end_deg: float | None = None,
    stroke_width: float = 0.0,
) -> tuple[float, float, float, float]:
    """Return ``(min_x, min_y, max_x, max_y)`` in mm including half stroke width."""
    pts = sample_ellipse_points_mm(
        cx, cy, major_r, minor_r, rot_deg, start_deg, end_deg, max_error_mm=0.02, min_segments=48
    )
    hw = max(0.0, float(stroke_width)) * 0.5
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    return (min(xs) - hw, min(ys) - hw, max(xs) + hw, max(ys) + hw)


def normalize_filled_polyline_points(
    points: Sequence[Tuple[float, float]],
    *,
    is_filled: bool,
) -> list[Tuple[float, float]]:
    """KiCad 20260803 closing-edge normalization on filled schematic/symbol polylines.

    If filled, ``len(points) >= 3``, and the last vertex duplicates the penultimate
    vertex (legacy double-click finish artifact), replace the last vertex with the first.
    """
    pts = list(points)
    if (
        is_filled
        and len(pts) >= 3
        and abs(pts[-1][0] - pts[-2][0]) <= 1e-9
        and abs(pts[-1][1] - pts[-2][1]) <= 1e-9
    ):
        pts[-1] = pts[0]
    return pts


def is_kicad_stroke_font(face: str | None) -> bool:
    """Return True if font face resolves to KiCad's built-in stroke font."""
    if not face:
        return True
    norm = face.strip().lower()
    return norm in ("", "kicad font", "default")


def effective_stroke_thickness_mm(
    thickness: float | None,
    size_x: float,
    size_y: float,
    *,
    bold: bool = False,
    face: str | None = None,
    file_version: int | None = None,
) -> float:
    """Resolve KiCad ``EDA_TEXT::GetEffectiveTextPenWidth()`` with 20260826 bold 1.6x gating."""
    min_size = min(abs(size_x), abs(size_y))
    if thickness is not None and thickness > 0.0:
        pen_width = float(thickness)
        if (
            bold
            and file_version is not None
            and file_version >= VERSION_BOLD_STROKE_MULTIPLIER
            and is_kicad_stroke_font(face)
        ):
            pen_width *= BOLD_STROKE_MULTIPLIER
            if min_size > 0.0:
                pen_width = min(pen_width, min_size * 0.25)
        return pen_width

    text_width = abs(size_x) or abs(size_y)
    if not text_width:
        return 0.15
    pen_width = text_width / 5.0 if bold else text_width / 8.0
    if min_size > 0.0:
        pen_width = min(pen_width, min_size * 0.25)
    return pen_width
