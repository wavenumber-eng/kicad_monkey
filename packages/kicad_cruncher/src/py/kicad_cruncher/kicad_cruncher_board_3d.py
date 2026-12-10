"""Pure-Python KiCad whole-board STEP and GLB exporter powered by ``wn-geometer``.

Lowers a KiCad ``.kicad_pcb`` through :class:`~kicad_monkey.fab.view.kicad_fab_view.KiCadFabView`,
Shapely 2D booleans, and Geometer's CAD-neutral ``micro_step``, ``step_assembly``,
and ``glb_assembly`` interfaces. No native ``k3`` binary is invoked.
"""

from __future__ import annotations

import fnmatch
import hashlib
import math
import re
import tempfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from geometer import (
    glb_assembly,
    step_assembly,
)
from geometer.micro_step import (
    StepAnnulus,
    StepBody,
    StepDisk,
    StepExtrusionProfile,
    StepRing,
    StepShape2D,
    write_micro_step,
)
from kicad_monkey import KiCadPcb
from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView
from kicad_monkey.geom.generated.models import (
    GeomAnnulus2D,
    GeomCapsule2D,
    GeomChamferedRectangle2D,
    GeomDisk2D,
    GeomEllipse2D,
    GeomPathSegmentBezier,
    GeomPathSegmentCircularArc,
    GeomPlanarRegion,
    GeomRectangle2D,
    GeomRing2D,
    GeomRoundedRectangle2D,
    GeomSweptPath2D,
    GeomTrapezoid2D,
)
from kicad_monkey.kicad_model_resolver import resolve_board_step_resolver
from msgspec import UnsetType
from shapely import union_all
from shapely.geometry import LineString, MultiPolygon, Point, Polygon
from shapely.geometry.base import BaseGeometry

from kicad_cruncher.kicad_cruncher_board_3d_config import Board3DConfig
from kicad_cruncher.kicad_cruncher_pcb_model_pose import kicad_model_pose

_NM_TO_MM = 1e-6
_MIN_POLY_AREA = 1e-8
_DEFAULT_CORE_RGB = (0.55, 0.56, 0.45)
_DEFAULT_COPPER_RGB = (0.76, 0.62, 0.28)
_DEFAULT_MASK_RGB = (0.09, 0.42, 0.23)
_DEFAULT_MASK_OPACITY = 0.85
_DEFAULT_SILK_RGB = (0.96, 0.96, 0.96)
_DEFAULT_MASK_THICKNESS_MM = 0.015
_DEFAULT_SILK_THICKNESS_MM = 0.010
_DEFAULT_COPPER_THICKNESS_MM = 0.035
_VIA_BARREL_WALL_MM = 0.025


@dataclass(frozen=True)
class Board3DExportResult:
    """Summary of one exported whole-board STEP or GLB artifact."""

    output_path: Path
    bytes_written: int
    component_instances: int
    extruded_bodies: int
    warnings: tuple[str, ...] = ()
    html_path: Path | None = None


@dataclass(frozen=True)
class _PhysicalLayer:
    name: str
    kind: str  # dielectric|copper_*|via_barrel|mask_*|silk_*
    z0_mm: float
    z1_mm: float
    rgb: tuple[float, float, float]
    opacity: float
    geom: BaseGeometry


@dataclass
class _BoardModel:
    board_name: str
    thickness_mm: float
    profile_geom: BaseGeometry
    layers: list[_PhysicalLayer] = field(default_factory=list)
    mask_top_rgb: tuple[float, float, float] = _DEFAULT_MASK_RGB
    mask_bottom_rgb: tuple[float, float, float] = _DEFAULT_MASK_RGB
    mask_opacity: float = _DEFAULT_MASK_OPACITY
    silk_top_rgb: tuple[float, float, float] = _DEFAULT_SILK_RGB
    silk_bottom_rgb: tuple[float, float, float] = _DEFAULT_SILK_RGB
    top_copper_geom: BaseGeometry | None = None
    bottom_copper_geom: BaseGeometry | None = None
    top_mask_geom: BaseGeometry | None = None
    bottom_mask_geom: BaseGeometry | None = None
    top_silk_geom: BaseGeometry | None = None
    bottom_silk_geom: BaseGeometry | None = None
    warnings: list[str] = field(default_factory=list)


def _hex_to_rgb(hex_str: str) -> tuple[float, float, float]:
    h = hex_str.strip().lstrip("#")
    return (
        int(h[0:2], 16) / 255.0,
        int(h[2:4], 16) / 255.0,
        int(h[4:6], 16) / 255.0,
    )


def _contrasting_silk_rgb(mask_rgb: tuple[float, float, float]) -> tuple[float, float, float]:
    luma = 0.2126 * mask_rgb[0] + 0.7152 * mask_rgb[1] + 0.0722 * mask_rgb[2]
    return (0.06, 0.06, 0.06) if luma >= (160.0 / 255.0) else (0.96, 0.96, 0.96)


def _is_unset(value: object) -> bool:
    return value is None or isinstance(value, UnsetType)


def _apply_affine(pt: tuple[float, float], placement: Any) -> tuple[float, float]:
    if _is_unset(placement):
        return pt
    x, y = pt
    a = float(getattr(placement, "a", 1.0))
    b = float(getattr(placement, "b", 0.0))
    c = float(getattr(placement, "c", 0.0))
    d = float(getattr(placement, "d", 1.0))
    tx = float(getattr(placement, "tx", 0.0)) * _NM_TO_MM
    ty = float(getattr(placement, "ty", 0.0)) * _NM_TO_MM
    return (a * x + c * y + tx, b * x + d * y + ty)


def _sample_arc(
    p0: tuple[float, float],
    p1: tuple[float, float],
    center: tuple[float, float],
    ccw: bool,
    major: bool,
) -> list[tuple[float, float]]:
    cx, cy = center
    r = math.hypot(p0[0] - cx, p0[1] - cy)
    if r < 1e-6:
        return [p1]
    a0 = math.atan2(p0[1] - cy, p0[0] - cx)
    a1 = math.atan2(p1[1] - cy, p1[0] - cx)
    sweep = (a1 - a0) % (2.0 * math.pi) if ccw else -((a0 - a1) % (2.0 * math.pi))
    if abs(sweep) < 1e-9:
        sweep = 2.0 * math.pi if ccw else -2.0 * math.pi
    if major and abs(sweep) < math.pi:
        sweep = sweep + 2.0 * math.pi if ccw else sweep - 2.0 * math.pi
    elif not major and abs(sweep) > math.pi + 1e-6:
        sweep = sweep - 2.0 * math.pi if ccw else sweep + 2.0 * math.pi
    steps = max(4, min(64, int(math.ceil(abs(sweep) / (math.pi / 16.0)))))
    out: list[tuple[float, float]] = []
    for i in range(1, steps):
        ang = a0 + sweep * (i / steps)
        out.append((cx + r * math.cos(ang), cy + r * math.sin(ang)))
    out.append(p1)
    return out


def _sample_bezier(
    p0: tuple[float, float],
    p1: tuple[float, float],
    controls: list[tuple[float, float]],
    steps: int = 16,
) -> list[tuple[float, float]]:
    pts = [p0, *controls, p1]
    n = len(pts) - 1
    out: list[tuple[float, float]] = []
    for i in range(1, steps + 1):
        t = i / steps
        u = 1.0 - t
        if n == 2:
            x = u * u * pts[0][0] + 2 * u * t * pts[1][0] + t * t * pts[2][0]
            y = u * u * pts[0][1] + 2 * u * t * pts[1][1] + t * t * pts[2][1]
        elif n == 3:
            x = (
                u * u * u * pts[0][0]
                + 3 * u * u * t * pts[1][0]
                + 3 * u * t * t * pts[2][0]
                + t * t * t * pts[3][0]
            )
            y = (
                u * u * u * pts[0][1]
                + 3 * u * u * t * pts[1][1]
                + 3 * u * t * t * pts[2][1]
                + t * t * t * pts[3][1]
            )
        else:
            x, y = p1
        out.append((x, y))
    return out


def _sample_segment(
    p0: tuple[float, float],
    p1: tuple[float, float],
    seg: Any,
    *,
    full_turn: bool = False,
) -> list[tuple[float, float]]:
    if isinstance(seg, GeomPathSegmentCircularArc):
        ctr = seg.center
        ccw = seg.direction == "ccw"
        if full_turn and math.hypot(p1[0] - p0[0], p1[1] - p0[1]) < 1e-6:
            cx = float(ctr.x) * _NM_TO_MM
            cy = float(ctr.y) * _NM_TO_MM
            r = math.hypot(p0[0] - cx, p0[1] - cy)
            if r < 1e-6:
                return [p1]
            a0 = math.atan2(p0[1] - cy, p0[0] - cx)
            sweep = 2.0 * math.pi if ccw else -2.0 * math.pi
            steps = 32
            return [
                (
                    cx + r * math.cos(a0 + sweep * (i / steps)),
                    cy + r * math.sin(a0 + sweep * (i / steps)),
                )
                for i in range(1, steps)
            ] + [p0]
        return _sample_arc(
            p0,
            p1,
            (float(ctr.x) * _NM_TO_MM, float(ctr.y) * _NM_TO_MM),
            ccw,
            bool(seg.major_arc),
        )
    if isinstance(seg, GeomPathSegmentBezier):
        ctrls = [(float(c.x) * _NM_TO_MM, float(c.y) * _NM_TO_MM) for c in seg.control_points]
        return _sample_bezier(p0, p1, ctrls)
    return [p1]


def _ring_to_coords_mm(ring: Any, placement: Any = None) -> list[tuple[float, float]]:
    raw_pts = getattr(ring, "points", ()) or ()
    raw_segs = getattr(ring, "segs", ()) or ()
    if len(raw_pts) < 2:
        return []
    pts = [(float(p.x) * _NM_TO_MM, float(p.y) * _NM_TO_MM) for p in raw_pts]
    n = len(pts)
    coords: list[tuple[float, float]] = [pts[0]]
    for idx in range(n):
        p0 = pts[idx]
        p1 = pts[(idx + 1) % n]
        seg = raw_segs[idx] if idx < len(raw_segs) else None
        coords.extend(_sample_segment(p0, p1, seg))
    if not _is_unset(placement):
        coords = [_apply_affine(pt, placement) for pt in coords]
    return coords if len(coords) >= 4 else []


def _clean_polygon(geom: BaseGeometry) -> BaseGeometry:
    if geom.is_empty:
        return Polygon()
    if not geom.is_valid:
        geom = geom.buffer(0.0)
    return geom


def _geom_area_to_shapely(shape: Any, placement: Any = None) -> BaseGeometry | None:
    if isinstance(shape, GeomDisk2D):
        cx, cy = float(shape.center.x) * _NM_TO_MM, float(shape.center.y) * _NM_TO_MM
        cx, cy = _apply_affine((cx, cy), placement)
        r = float(shape.radius) * _NM_TO_MM
        if r <= 1e-6:
            return None
        return Point(cx, cy).buffer(r, quad_segs=16)
    if isinstance(shape, GeomRectangle2D):
        cx, cy = float(shape.center.x) * _NM_TO_MM, float(shape.center.y) * _NM_TO_MM
        w = float(shape.width) * _NM_TO_MM * 0.5
        h = float(shape.height) * _NM_TO_MM * 0.5
        if w <= 1e-6 or h <= 1e-6:
            return None
        corners = [
            _apply_affine((cx - w, cy - h), placement),
            _apply_affine((cx + w, cy - h), placement),
            _apply_affine((cx + w, cy + h), placement),
            _apply_affine((cx - w, cy + h), placement),
        ]
        return _clean_polygon(Polygon(corners))
    if isinstance(shape, GeomCapsule2D):
        cx, cy = float(shape.center.x) * _NM_TO_MM, float(shape.center.y) * _NM_TO_MM
        length = float(shape.length) * _NM_TO_MM
        width = float(shape.width) * _NM_TO_MM
        r = width * 0.5
        if r <= 1e-6:
            return None
        half_span = max(0.0, (length - width) * 0.5)
        if half_span <= 1e-6:
            return Point(_apply_affine((cx, cy), placement)).buffer(r, quad_segs=16)
        p0 = _apply_affine((cx - half_span, cy), placement)
        p1 = _apply_affine((cx + half_span, cy), placement)
        return LineString([p0, p1]).buffer(r, quad_segs=12, cap_style="round")
    if isinstance(shape, GeomRoundedRectangle2D):
        cx, cy = float(shape.center.x) * _NM_TO_MM, float(shape.center.y) * _NM_TO_MM
        w = float(shape.width) * _NM_TO_MM * 0.5
        h = float(shape.height) * _NM_TO_MM * 0.5
        cr = min(float(shape.radius) * _NM_TO_MM, w, h)
        iw, ih = max(w - cr, 0.0), max(h - cr, 0.0)
        if cr <= 1e-6:
            corners = [
                _apply_affine((cx - w, cy - h), placement),
                _apply_affine((cx + w, cy - h), placement),
                _apply_affine((cx + w, cy + h), placement),
                _apply_affine((cx - w, cy + h), placement),
            ]
            return _clean_polygon(Polygon(corners))
        if iw <= 1e-6 and ih <= 1e-6:
            return Point(_apply_affine((cx, cy), placement)).buffer(cr, quad_segs=16)
        inner = Polygon(
            [
                _apply_affine((cx - iw, cy - ih), placement),
                _apply_affine((cx + iw, cy - ih), placement),
                _apply_affine((cx + iw, cy + ih), placement),
                _apply_affine((cx - iw, cy + ih), placement),
            ]
        )
        return _clean_polygon(inner.buffer(cr, quad_segs=8, join_style="round"))
    if isinstance(shape, GeomChamferedRectangle2D):
        cx, cy = float(shape.center.x) * _NM_TO_MM, float(shape.center.y) * _NM_TO_MM
        w = float(shape.width) * _NM_TO_MM * 0.5
        h = float(shape.height) * _NM_TO_MM * 0.5
        ch = min(float(shape.chamfer) * _NM_TO_MM, w, h)
        cs = set(shape.corners or ())
        pts: list[tuple[float, float]] = []
        if "lower_left" in cs and ch > 1e-6:
            pts.extend([(cx - w + ch, cy - h), (cx - w, cy - h + ch)])
        else:
            pts.append((cx - w, cy - h))
        if "upper_left" in cs and ch > 1e-6:
            pts.extend([(cx - w, cy + h - ch), (cx - w + ch, cy + h)])
        else:
            pts.append((cx - w, cy + h))
        if "upper_right" in cs and ch > 1e-6:
            pts.extend([(cx + w - ch, cy + h), (cx + w, cy + h - ch)])
        else:
            pts.append((cx + w, cy + h))
        if "lower_right" in cs and ch > 1e-6:
            pts.extend([(cx + w, cy - h + ch), (cx + w - ch, cy - h)])
        else:
            pts.append((cx + w, cy - h))
        return _clean_polygon(Polygon([_apply_affine(p, placement) for p in pts]))
    if isinstance(shape, GeomTrapezoid2D):
        cx, cy = float(shape.center.x) * _NM_TO_MM, float(shape.center.y) * _NM_TO_MM
        w = float(shape.width) * _NM_TO_MM * 0.5
        h = float(shape.height) * _NM_TO_MM * 0.5
        dx = float(shape.delta_x) * _NM_TO_MM * 0.5
        dy = float(shape.delta_y) * _NM_TO_MM * 0.5
        pts = [
            _apply_affine((cx - w - dx, cy - h - dy), placement),
            _apply_affine((cx + w + dx, cy - h + dy), placement),
            _apply_affine((cx + w - dx, cy + h - dy), placement),
            _apply_affine((cx - w + dx, cy + h + dy), placement),
        ]
        return _clean_polygon(Polygon(pts))
    if isinstance(shape, GeomAnnulus2D):
        cx, cy = _apply_affine(
            (float(shape.center.x) * _NM_TO_MM, float(shape.center.y) * _NM_TO_MM), placement
        )
        r_out = float(shape.outer_radius) * _NM_TO_MM
        r_in = float(shape.inner_radius) * _NM_TO_MM
        if r_out <= 1e-6:
            return None
        outer = Point(cx, cy).buffer(r_out, quad_segs=20)
        if r_in > 1e-6 and r_in < r_out - 1e-6:
            return _clean_polygon(outer.difference(Point(cx, cy).buffer(r_in, quad_segs=20)))
        return outer
    if isinstance(shape, GeomEllipse2D):
        cx, cy = float(shape.center.x) * _NM_TO_MM, float(shape.center.y) * _NM_TO_MM
        rx = float(shape.rx) * _NM_TO_MM
        ry = float(shape.ry) * _NM_TO_MM
        if rx <= 1e-6 or ry <= 1e-6:
            return None
        rot = math.radians(float(getattr(shape, "x_rot", 0.0) or 0.0))
        c_rot, s_rot = math.cos(rot), math.sin(rot)
        pts = []
        for i in range(32):
            ang = 2.0 * math.pi * (i / 32.0)
            lx, ly = rx * math.cos(ang), ry * math.sin(ang)
            pt = (cx + lx * c_rot - ly * s_rot, cy + lx * s_rot + ly * c_rot)
            pts.append(_apply_affine(pt, placement))
        return _clean_polygon(Polygon(pts))
    if isinstance(shape, GeomPlanarRegion):
        outer = _ring_to_coords_mm(shape.outer, placement)
        if len(outer) < 4:
            return None
        holes = [
            hc
            for h in (getattr(shape, "holes", ()) or ())
            if len(hc := _ring_to_coords_mm(h, placement)) >= 4
        ]
        return _clean_polygon(Polygon(outer, holes))
    if isinstance(shape, GeomRing2D):
        outer = _ring_to_coords_mm(shape, placement)
        if len(outer) < 4:
            return None
        return _clean_polygon(Polygon(outer))
    return None


def _stroke_to_shapely(stroke: Any) -> BaseGeometry | None:
    shape = getattr(stroke, "shape", None)
    if not isinstance(shape, GeomSweptPath2D):
        return None
    width = float(shape.width) * _NM_TO_MM
    if width <= 1e-6:
        return None
    half_w = width * 0.5
    raw_pts = shape.path.points
    raw_segs = shape.path.segs
    if not raw_pts:
        return None
    pts = [(float(p.x) * _NM_TO_MM, float(p.y) * _NM_TO_MM) for p in raw_pts]
    if len(pts) == 1:
        return Point(pts[0]).buffer(half_w, quad_segs=12)
    full_turn = bool(getattr(stroke, "full_turn", False) is True)
    coords: list[tuple[float, float]] = [pts[0]]
    for idx in range(len(pts) - 1):
        seg = raw_segs[idx] if idx < len(raw_segs) else None
        coords.extend(_sample_segment(pts[idx], pts[idx + 1], seg, full_turn=full_turn))
    if len(coords) < 2:
        return Point(coords[0]).buffer(half_w, quad_segs=12)
    is_point = (
        len(coords) == 2
        and math.hypot(coords[1][0] - coords[0][0], coords[1][1] - coords[0][1]) < 1e-6
    )
    if is_point:
        return Point(coords[0]).buffer(half_w, quad_segs=12)
    cap_style = "flat" if shape.cap == "butt" else "square" if shape.cap == "square" else "round"
    return LineString(coords).buffer(half_w, quad_segs=8, cap_style=cap_style)


def _fast_union(geoms: list[BaseGeometry]) -> BaseGeometry:
    valid = [g for g in geoms if g is not None and not g.is_empty]
    if not valid:
        return Polygon()
    return _clean_polygon(union_all(valid))


def _iter_polygons(geom: BaseGeometry) -> list[Polygon]:
    if geom.is_empty:
        return []
    if isinstance(geom, Polygon):
        return [geom] if geom.area > _MIN_POLY_AREA else []
    if isinstance(geom, MultiPolygon):
        return [p for p in geom.geoms if p.area > _MIN_POLY_AREA]
    geoms = getattr(geom, "geoms", None)
    if geoms is not None:
        out: list[Polygon] = []
        for sub in geoms:
            out.extend(_iter_polygons(sub))
        return out
    return []


def _detect_circle(coords: list[tuple[float, float]]) -> tuple[tuple[float, float], float] | None:
    if len(coords) < 12:
        return None
    pts = coords[:-1] if coords[0] == coords[-1] else coords
    if len(pts) < 12:
        return None
    cx = sum(p[0] for p in pts) / len(pts)
    cy = sum(p[1] for p in pts) / len(pts)
    radii = [math.hypot(p[0] - cx, p[1] - cy) for p in pts]
    avg_r = sum(radii) / len(radii)
    if avg_r < 0.01:
        return None
    tol = max(0.002, avg_r * 0.008)
    if all(abs(r - avg_r) <= tol for r in radii):
        return ((cx, cy), avg_r)
    return None


def _shapely_to_step_shapes(geom: BaseGeometry) -> list[StepShape2D]:
    shapes: list[StepShape2D] = []
    for poly in _iter_polygons(geom):
        ext = [(float(x), float(y)) for x, y in poly.exterior.coords]
        holes = [[(float(x), float(y)) for x, y in hole.coords] for hole in poly.interiors]
        outer_circle = _detect_circle(ext)
        if outer_circle is not None and not holes:
            shapes.append(
                StepDisk(cx=outer_circle[0][0], cy=outer_circle[0][1], radius=outer_circle[1])
            )
            continue
        if outer_circle is not None and len(holes) == 1:
            inner_circle = _detect_circle(holes[0])
            if (
                inner_circle is not None
                and math.hypot(
                    outer_circle[0][0] - inner_circle[0][0],
                    outer_circle[0][1] - inner_circle[0][1],
                )
                < 0.002
                and inner_circle[1] < outer_circle[1]
            ):
                shapes.append(
                    StepAnnulus(
                        cx=outer_circle[0][0],
                        cy=outer_circle[0][1],
                        outer_radius=outer_circle[1],
                        inner_radius=inner_circle[1],
                    )
                )
                continue
        try:
            outer_ring = StepRing.from_points(ext[:-1] if ext[0] == ext[-1] else ext)
        except ValueError:
            continue
        hole_rings: list[StepRing] = []
        for h in holes:
            try:
                hole_rings.append(StepRing.from_points(h[:-1] if h[0] == h[-1] else h))
            except ValueError:
                continue
        shapes.append(StepExtrusionProfile(outer=outer_ring, holes=tuple(hole_rings)))
    return shapes


def _geom_to_analytic_shapes(geom: BaseGeometry) -> list[dict[str, Any]]:
    """Convert Shapely geometry into ``geometer.glb_assembly.a0`` AnalyticShape dicts."""
    result: list[dict[str, Any]] = []
    for poly in _iter_polygons(geom):
        ext = [[float(x), float(y)] for x, y in list(poly.exterior.coords)[:-1]]
        if len(ext) < 3:
            continue
        holes = [
            {"points": [[float(x), float(y)] for x, y in list(h.coords)[:-1]]}
            for h in poly.interiors
            if len(h.coords) >= 4
        ]
        entry: dict[str, Any] = {"outer": {"points": ext}}
        if holes:
            entry["holes"] = holes
        result.append(entry)
    return result


def _collect_copper_layer(
    view: KiCadFabView,
    layer_key: str,
    cfg: Board3DConfig,
) -> BaseGeometry:
    items = view.layer(layer_key)
    lands = () if isinstance(items.lands, UnsetType) else items.lands
    strokes = () if isinstance(items.strokes, UnsetType) else items.strokes
    areas = () if isinstance(items.areas, UnsetType) else items.areas
    geoms: list[BaseGeometry] = []
    for land in lands:
        is_comp = not _is_unset(land.component)
        if is_comp and not cfg.component_copper:
            continue
        if not is_comp and not cfg.board_copper:
            continue
        g = _geom_area_to_shapely(land.shape, land.placement)
        if g is not None:
            geoms.append(g)
    for stroke in strokes:
        is_comp = not _is_unset(stroke.component)
        if is_comp and not cfg.component_copper:
            continue
        if not is_comp and not cfg.board_copper:
            continue
        g = _stroke_to_shapely(stroke)
        if g is not None:
            geoms.append(g)
    for area in areas:
        is_poly = area.kind == "polygon_copper"
        if is_poly and not cfg.copper_polygons:
            continue
        is_comp = not _is_unset(area.component)
        if is_comp and not cfg.component_copper:
            continue
        if not is_comp and not cfg.board_copper:
            continue
        g = _geom_area_to_shapely(area.shape, area.placement)
        if g is not None:
            geoms.append(g)
    return _fast_union(geoms)


def _collect_mask_openings(view: KiCadFabView, layer_key: str) -> BaseGeometry:
    items = view.layer(layer_key)
    lands = () if isinstance(items.lands, UnsetType) else items.lands
    strokes = () if isinstance(items.strokes, UnsetType) else items.strokes
    areas = () if isinstance(items.areas, UnsetType) else items.areas
    geoms: list[BaseGeometry] = []
    for land in lands:
        g = _geom_area_to_shapely(land.shape, land.placement)
        if g is not None:
            geoms.append(g)
    for stroke in strokes:
        g = _stroke_to_shapely(stroke)
        if g is not None:
            geoms.append(g)
    for area in areas:
        g = _geom_area_to_shapely(area.shape, area.placement)
        if g is not None:
            geoms.append(g)
    return _fast_union(geoms)


def _collect_silkscreen(
    view: KiCadFabView,
    layer_key: str,
    cfg: Board3DConfig,
    *,
    include_designators: bool,
) -> BaseGeometry:
    if not cfg.silkscreen:
        return Polygon()
    items = view.layer(layer_key)
    lands = () if isinstance(items.lands, UnsetType) else items.lands
    strokes = () if isinstance(items.strokes, UnsetType) else items.strokes
    areas = () if isinstance(items.areas, UnsetType) else items.areas
    geoms: list[BaseGeometry] = []
    for stroke in strokes:
        is_comp = not _is_unset(stroke.component)
        is_desig = view.is_designator_source(stroke.source) or (
            getattr(stroke, "text_role", None) == "designator"
        )
        if is_desig:
            if not include_designators:
                continue
        elif is_comp:
            if not cfg.footprint_graphics:
                continue
        elif not cfg.board_graphics:
            continue
        g = _stroke_to_shapely(stroke)
        if g is not None:
            geoms.append(g)
    for area in areas:
        is_comp = not _is_unset(area.component)
        is_desig = view.is_designator_source(area.source) or (
            getattr(area, "text_role", None) == "designator"
        )
        if is_desig:
            if not include_designators:
                continue
        elif is_comp:
            if not cfg.footprint_graphics:
                continue
        elif not cfg.board_graphics:
            continue
        g = _geom_area_to_shapely(area.shape, area.placement)
        if g is not None:
            geoms.append(g)
    for land in lands:
        is_comp = not _is_unset(land.component)
        if is_comp and not cfg.footprint_graphics:
            continue
        if not is_comp and not cfg.board_graphics:
            continue
        g = _geom_area_to_shapely(land.shape, land.placement)
        if g is not None:
            geoms.append(g)
    return _fast_union(geoms)


def _hole_to_shapely(hole: Any) -> BaseGeometry | None:
    shape = getattr(hole, "shape", None)
    if shape is not None and not isinstance(shape, UnsetType):
        return _geom_area_to_shapely(shape, getattr(hole, "placement", None))
    return None


def _infer_fallback_profile(view: KiCadFabView) -> BaseGeometry | None:
    min_x = math.inf
    min_y = math.inf
    max_x = -math.inf
    max_y = -math.inf

    def _expand(g: BaseGeometry | None) -> None:
        nonlocal min_x, min_y, max_x, max_y
        if g is None or g.is_empty:
            return
        bx0, by0, bx1, by1 = g.bounds
        if math.isfinite(bx0) and math.isfinite(by0) and math.isfinite(bx1) and math.isfinite(by1):
            min_x = min(min_x, bx0)
            min_y = min(min_y, by0)
            max_x = max(max_x, bx1)
            max_y = max(max_y, by1)

    for layer in view.layers():
        items = view.layer(layer.key)
        lands = () if isinstance(items.lands, UnsetType) else items.lands
        for land in lands:
            _expand(_geom_area_to_shapely(land.shape, getattr(land, "placement", None)))
        strokes = () if isinstance(items.strokes, UnsetType) else items.strokes
        for stroke in strokes:
            _expand(_stroke_to_shapely(stroke))
        areas = () if isinstance(items.areas, UnsetType) else items.areas
        for area in areas:
            _expand(_geom_area_to_shapely(area.shape, getattr(area, "placement", None)))
    for hole in view.holes():
        _expand(_hole_to_shapely(hole))
    for comp in view.components():
        pl = getattr(comp, "placement", None)
        if not _is_unset(pl):
            cx = float(getattr(pl, "tx", 0.0)) * _NM_TO_MM
            cy = float(getattr(pl, "ty", 0.0)) * _NM_TO_MM
            if math.isfinite(cx) and math.isfinite(cy):
                min_x = min(min_x, cx)
                min_y = min(min_y, cy)
                max_x = max(max_x, cx)
                max_y = max(max_y, cy)
    if not (math.isfinite(min_x) and math.isfinite(max_x)):
        return None
    pad = 1.0
    x0, y0, x1, y1 = min_x - pad, min_y - pad, max_x + pad, max_y + pad
    return Polygon([(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)])


def _build_physical_board(
    view: KiCadFabView,
    cfg: Board3DConfig,
    *,
    include_inner_copper: bool,
    include_designators: bool = True,
) -> _BoardModel:
    board_warnings: list[str] = []
    profile = view.profile()
    profile_geom: BaseGeometry | None = None
    if profile is not None:
        outer_coords = _ring_to_coords_mm(profile.outer)
        if len(outer_coords) >= 4:
            cutouts = [
                hc
                for c in profile.cutouts
                if len(hc := _ring_to_coords_mm(c.ring)) >= 4
            ]
            cand = _clean_polygon(Polygon(outer_coords, cutouts))
            if not cand.is_empty:
                profile_geom = cand
    if profile_geom is None:
        fallback = _infer_fallback_profile(view)
        if fallback is None or fallback.is_empty:
            raise ValueError("Board has no closed Edge.Cuts outline.")
        profile_geom = fallback
        board_warnings.append(
            "Board has no closed Edge.Cuts outline; "
            "using bounding box of board geometry as fallback outline."
        )

    stackup = view.stackup()
    appearance = view.appearance()
    thickness_mm = float(stackup.thickness) * _NM_TO_MM if stackup.thickness > 0 else 1.6

    # Resolve mask & silkscreen appearance
    top_mask_rgb = _DEFAULT_MASK_RGB
    bot_mask_rgb = _DEFAULT_MASK_RGB
    if not isinstance(appearance.top_solder_mask, UnsetType):
        top_mask_rgb = _hex_to_rgb(appearance.top_solder_mask.colour)
    if not isinstance(appearance.bottom_solder_mask, UnsetType):
        bot_mask_rgb = _hex_to_rgb(appearance.bottom_solder_mask.colour)
    elif not isinstance(appearance.top_solder_mask, UnsetType):
        bot_mask_rgb = top_mask_rgb
    if cfg.mask_color is not None:
        top_mask_rgb = _hex_to_rgb(cfg.mask_color)
        bot_mask_rgb = top_mask_rgb
    mask_opacity = cfg.mask_opacity if cfg.mask_opacity is not None else _DEFAULT_MASK_OPACITY

    top_silk_rgb = (
        _hex_to_rgb(appearance.top_silkscreen.colour)
        if not isinstance(appearance.top_silkscreen, UnsetType)
        else _contrasting_silk_rgb(top_mask_rgb)
    )
    bot_silk_rgb = (
        _hex_to_rgb(appearance.bottom_silkscreen.colour)
        if not isinstance(appearance.bottom_silkscreen, UnsetType)
        else _contrasting_silk_rgb(bot_mask_rgb)
    )
    core_rgb = (
        _hex_to_rgb(appearance.core.colour)
        if not isinstance(appearance.core, UnsetType)
        else _DEFAULT_CORE_RGB
    )

    # Layer Z elevations: top copper top at Z = 0, bottom copper bottom at Z = -thickness_mm
    copper_rows = [r for r in stackup.rows if r.kind == "copper"]
    copper_keys = [
        str(r.layer_key)
        for r in copper_rows
        if not _is_unset(r.layer_key) and str(r.layer_key)
    ]
    if not copper_keys:
        copper_keys = ["TOP", "BOTTOM"]

    top_mask_t = _DEFAULT_MASK_THICKNESS_MM
    bot_mask_t = _DEFAULT_MASK_THICKNESS_MM
    top_silk_t = _DEFAULT_SILK_THICKNESS_MM
    bot_silk_t = _DEFAULT_SILK_THICKNESS_MM
    for r in stackup.rows:
        rk = "" if _is_unset(r.layer_key) else str(r.layer_key)
        th = float(r.thickness) * _NM_TO_MM
        if th <= 0.0:
            continue
        if r.kind == "solder_mask":
            if rk == "TOPSOLDER":
                top_mask_t = th
            elif rk == "BOTTOMSOLDER":
                bot_mask_t = th
        elif r.kind == "overlay":
            if rk == "TOPOVERLAY":
                top_silk_t = th
            elif rk == "BOTTOMOVERLAY":
                bot_silk_t = th

    # Collect drills
    all_holes = list(view.holes())
    drill_geoms = [_hole_to_shapely(h) for h in all_holes] if cfg.drills == "cut" else []
    drill_union = _fast_union([g for g in drill_geoms if g is not None])

    def _cut(geom: BaseGeometry) -> BaseGeometry:
        if geom.is_empty:
            return geom
        clipped = geom.intersection(profile_geom)
        if not drill_union.is_empty:
            clipped = clipped.difference(drill_union)
        return _clean_polygon(clipped)

    model = _BoardModel(
        board_name=view.board().name,
        thickness_mm=thickness_mm,
        profile_geom=profile_geom,
        mask_top_rgb=top_mask_rgb,
        mask_bottom_rgb=bot_mask_rgb,
        mask_opacity=mask_opacity,
        silk_top_rgb=top_silk_rgb,
        silk_bottom_rgb=bot_silk_rgb,
        warnings=board_warnings,
    )

    # Dielectric core slab (0 -> -thickness_mm, inset by outer copper thicknesses)
    top_cu_t = _DEFAULT_COPPER_THICKNESS_MM
    bot_cu_t = _DEFAULT_COPPER_THICKNESS_MM
    for r in copper_rows:
        rk = "" if _is_unset(r.layer_key) else str(r.layer_key)
        if rk == "TOP" and r.thickness > 0:
            top_cu_t = float(r.thickness) * _NM_TO_MM
        elif rk == "BOTTOM" and r.thickness > 0:
            bot_cu_t = float(r.thickness) * _NM_TO_MM
    core_top = -min(top_cu_t, thickness_mm * 0.1)
    core_bot = -thickness_mm + min(bot_cu_t, thickness_mm * 0.1)
    if core_top <= core_bot:
        core_top = 0.0
        core_bot = -thickness_mm

    slab_geom = _cut(profile_geom)
    if not slab_geom.is_empty:
        model.layers.append(
            _PhysicalLayer(
                name="Dielectric_Core",
                kind="dielectric",
                z0_mm=core_bot,
                z1_mm=core_top,
                rgb=core_rgb,
                opacity=1.0,
                geom=slab_geom,
            )
        )

    # Outer copper
    if cfg.outer_copper:
        top_cu = _cut(_collect_copper_layer(view, "TOP", cfg))
        if not top_cu.is_empty:
            model.top_copper_geom = top_cu
            model.layers.append(
                _PhysicalLayer(
                    name="Copper_TOP",
                    kind="copper_top",
                    z0_mm=core_top,
                    z1_mm=0.0,
                    rgb=_DEFAULT_COPPER_RGB,
                    opacity=1.0,
                    geom=top_cu,
                )
            )
        bot_cu = _cut(_collect_copper_layer(view, "BOTTOM", cfg))
        if not bot_cu.is_empty:
            model.bottom_copper_geom = bot_cu
            model.layers.append(
                _PhysicalLayer(
                    name="Copper_BOTTOM",
                    kind="copper_bottom",
                    z0_mm=-thickness_mm,
                    z1_mm=core_bot,
                    rgb=_DEFAULT_COPPER_RGB,
                    opacity=1.0,
                    geom=bot_cu,
                )
            )

    # Inner copper layers evenly distributed across core span (or stackup heights)
    inner_keys = [k for k in copper_keys if k not in ("TOP", "BOTTOM")]
    if include_inner_copper and inner_keys:
        span = core_top - core_bot
        n_inner = len(inner_keys)
        for idx, ikey in enumerate(inner_keys, start=1):
            inner_cu = _cut(_collect_copper_layer(view, ikey, cfg))
            if inner_cu.is_empty:
                continue
            z_mid = core_top - span * (idx / (n_inner + 1))
            half_t = _DEFAULT_COPPER_THICKNESS_MM * 0.5
            model.layers.append(
                _PhysicalLayer(
                    name=f"Copper_{ikey}",
                    kind="copper_inner",
                    z0_mm=z_mid - half_t,
                    z1_mm=z_mid + half_t,
                    rgb=_DEFAULT_COPPER_RGB,
                    opacity=1.0,
                    geom=inner_cu,
                )
            )

    # Plated via barrels (opt-in; default False)
    if cfg.via_barrels:
        barrel_geoms: list[BaseGeometry] = []
        for h in all_holes:
            if not bool(getattr(h, "plated", False)):
                continue
            hg = _hole_to_shapely(h)
            if hg is None or hg.is_empty:
                continue
            outer_b = hg.buffer(_VIA_BARREL_WALL_MM, quad_segs=16)
            ring_b = _clean_polygon(outer_b.difference(hg))
            if not ring_b.is_empty:
                barrel_geoms.append(ring_b)
        barrels = _clean_polygon(_fast_union(barrel_geoms).intersection(profile_geom))
        if not barrels.is_empty:
            model.layers.append(
                _PhysicalLayer(
                    name="Via_Barrels",
                    kind="via_barrel",
                    z0_mm=-thickness_mm,
                    z1_mm=0.0,
                    rgb=_DEFAULT_COPPER_RGB,
                    opacity=1.0,
                    geom=barrels,
                )
            )

    # Solder mask films: profile minus openings minus drills
    top_openings = _collect_mask_openings(view, "TOPSOLDER")
    top_raw = profile_geom.difference(top_openings) if not top_openings.is_empty else profile_geom
    top_mask = _cut(top_raw)
    if not top_mask.is_empty:
        model.top_mask_geom = top_mask
        model.layers.append(
            _PhysicalLayer(
                name="SolderMask_TOP",
                kind="mask_top",
                z0_mm=0.0,
                z1_mm=top_mask_t,
                rgb=top_mask_rgb,
                opacity=mask_opacity,
                geom=top_mask,
            )
        )

    bot_openings = _collect_mask_openings(view, "BOTTOMSOLDER")
    bot_raw = profile_geom.difference(bot_openings) if not bot_openings.is_empty else profile_geom
    bot_mask = _cut(bot_raw)
    if not bot_mask.is_empty:
        model.bottom_mask_geom = bot_mask
        model.layers.append(
            _PhysicalLayer(
                name="SolderMask_BOTTOM",
                kind="mask_bottom",
                z0_mm=-thickness_mm - bot_mask_t,
                z1_mm=-thickness_mm,
                rgb=bot_mask_rgb,
                opacity=mask_opacity,
                geom=bot_mask,
            )
        )

    # Silkscreen films
    if cfg.silkscreen:
        top_silk = _cut(
            _collect_silkscreen(
                view, "TOPOVERLAY", cfg, include_designators=include_designators
            )
        )
        if not top_silk.is_empty:
            model.top_silk_geom = top_silk
            model.layers.append(
                _PhysicalLayer(
                    name="Silkscreen_TOP",
                    kind="silk_top",
                    z0_mm=top_mask_t,
                    z1_mm=top_mask_t + top_silk_t,
                    rgb=top_silk_rgb,
                    opacity=1.0,
                    geom=top_silk,
                )
            )
        bot_silk = _cut(
            _collect_silkscreen(
                view, "BOTTOMOVERLAY", cfg, include_designators=include_designators
            )
        )
        if not bot_silk.is_empty:
            model.bottom_silk_geom = bot_silk
            model.layers.append(
                _PhysicalLayer(
                    name="Silkscreen_BOTTOM",
                    kind="silk_bottom",
                    z0_mm=-thickness_mm - bot_mask_t - bot_silk_t,
                    z1_mm=-thickness_mm - bot_mask_t,
                    rgb=bot_silk_rgb,
                    opacity=1.0,
                    geom=bot_silk,
                )
            )

    return model


@dataclass(frozen=True)
class _StepOccurrence:
    name: str
    prototype_key: str
    step_bytes: bytes
    transform_row_major: list[float]
    extras: dict[str, str]


@dataclass(frozen=True)
class _ExtrudedOccurrence:
    name: str
    z0_mm: float
    z1_mm: float
    rgb: tuple[float, float, float]
    opacity: float
    geom: BaseGeometry
    extras: dict[str, str]


def _build_component_extras(
    occurrence_name: str,
    *,
    designator: str,
    footprint: str,
    value: str,
    side: str,
    metadata: str,
) -> dict[str, str]:
    if metadata == "minimal":
        return {"occurrence": occurrence_name}
    extras: dict[str, str] = {"occurrence": occurrence_name}
    if designator:
        extras["designator"] = designator
    if footprint:
        extras["footprint"] = footprint
    if value:
        extras["comment"] = value
    if side:
        extras["side"] = side
    return extras


def _collect_3d_occurrences(
    pcb: KiCadPcb,
    view: KiCadFabView,
    pcb_path: Path,
    board_stem: str,
    thickness_mm: float,
    cfg: Board3DConfig,
) -> tuple[list[_StepOccurrence], list[_ExtrudedOccurrence], list[str]]:
    if not cfg.component_models:
        return [], [], []

    warnings: list[str] = []
    step_occurrences: list[_StepOccurrence] = []
    extruded_occurrences: list[_ExtrudedOccurrence] = []
    resolver = resolve_board_step_resolver(
        pcb,
        project_root=pcb_path.parent,
        embedded_only=cfg.embedded_only,
    )

    # Index fitted components from FabView for consistent naming & DNP filtering
    comp_by_id = {c.id: c for c in view.components()}
    used_names: dict[str, int] = {}
    proto_ids_by_sha: dict[str, str] = {}
    used_proto_ids: set[str] = {"board", "pcb", "board_slab"}

    def _unique_name(base: str) -> str:
        count = used_names.get(base, 0) + 1
        used_names[base] = count
        return base if count == 1 else f"{base}__{count}"

    def _proto_id_for(sha: str, model_path: str, fallback_ref: str) -> str:
        existing = proto_ids_by_sha.get(sha)
        if existing is not None:
            return existing
        raw = model_path.strip().removeprefix("kicad-embed://")
        tail = raw.replace("\\", "/").rsplit("/", 1)[-1].strip()
        stem = Path(tail).stem.strip() if tail else ""
        cleaned = re.sub(r"[^A-Za-z0-9_.-]+", "_", stem or fallback_ref).strip("_")
        base = cleaned if cleaned and cleaned.lower() not in {"board", "pcb"} else "part"
        cand = base
        idx = 2
        while cand in used_proto_ids:
            cand = f"{base}_{idx}"
            idx += 1
        used_proto_ids.add(cand)
        proto_ids_by_sha[sha] = cand
        return cand

    for fp_idx, fp in enumerate(pcb.footprints or ()):
        comp_id = str(getattr(fp, "uuid", "") or f"fp:{fp_idx}")
        comp = comp_by_id.get(comp_id)
        if comp is not None and not comp.fitted:
            continue
        ref = (
            comp.designator
            if comp is not None and comp.designator
            else (
                str(fp.get_property_value("Reference", "") or "")
                if hasattr(fp, "get_property_value")
                else ""
            )
            or f"FP{fp_idx + 1}"
        )
        if cfg.exclude_component_models and any(
            fnmatch.fnmatchcase(ref.upper(), pat.upper()) for pat in cfg.exclude_component_models
        ):
            continue
        fp_name = (
            comp.footprint
            if comp is not None and comp.footprint
            else str(getattr(fp, "name", "") or "")
        )
        val_str = (
            ""
            if comp is None or _is_unset(comp.comment)
            else str(comp.comment)
        )
        side = "bottom" if str(getattr(fp, "layer", "") or "").startswith("B.") else "top"

        for model in getattr(fp, "models", None) or ():
            if getattr(model, "hide", False) or getattr(model, "hidden", False):
                continue
            resolved = resolver.resolve_model(fp, model, reference=ref, warnings=warnings)
            if resolved is None:
                continue
            pose = kicad_model_pose(pcb, fp, model)
            mat = [list(row) for row in pose.matrix]
            # Shift from board-centered Z=0 to top-copper Z=0 frame
            mat[2][3] -= thickness_mm * 0.5
            flat = [float(v) for row in mat for v in row]
            occ_name = _unique_name(f"{board_stem}__{ref}")
            digest = hashlib.sha256(resolved.data).hexdigest()
            proto_id = _proto_id_for(digest, str(getattr(model, "path", "") or ""), ref)
            step_occurrences.append(
                _StepOccurrence(
                    name=occ_name,
                    prototype_key=proto_id,
                    step_bytes=resolved.data,
                    transform_row_major=flat,
                    extras=_build_component_extras(
                        occ_name,
                        designator=ref,
                        footprint=fp_name,
                        value=val_str,
                        side=side,
                        metadata=cfg.metadata,
                    ),
                )
            )

    # KiCad v11 procedural extruded bodies from FabView
    for body in view.bodies():
        if body.kind != "extruded" or isinstance(body.outline, UnsetType):
            continue
        comp_key = None if isinstance(body.component, UnsetType) else body.component
        comp = comp_by_id.get(comp_key) if comp_key is not None else None
        if comp is not None and not comp.fitted:
            continue
        geom = _geom_area_to_shapely(body.outline)
        if geom is None or geom.is_empty:
            continue
        ref = comp.designator if comp is not None else "BODY"
        if cfg.exclude_component_models and any(
            fnmatch.fnmatchcase(ref.upper(), pat.upper()) for pat in cfg.exclude_component_models
        ):
            continue
        fp_name = comp.footprint if comp is not None else ""
        val_str = "" if comp is None or isinstance(comp.comment, UnsetType) else str(comp.comment)
        side = "bottom" if body.pose.side == "bottom" else "top"
        min_z = 0.0 if isinstance(body.min_z, UnsetType) else float(body.min_z) * _NM_TO_MM
        max_z = 0.0 if isinstance(body.max_z, UnsetType) else float(body.max_z) * _NM_TO_MM
        height = max_z - min_z
        if height <= 1e-6:
            continue
        if side == "top":
            z0 = min_z
            z1 = max_z
        else:
            z1 = -thickness_mm - min_z
            z0 = -thickness_mm - max_z
        rgb = (0.35, 0.35, 0.38)
        if not isinstance(body.colour, UnsetType) and body.colour:
            rgb = _hex_to_rgb(body.colour)
        opacity = 1.0 if isinstance(body.opacity, UnsetType) else float(body.opacity)
        occ_name = _unique_name(f"{board_stem}__{ref}__extruded")
        extruded_occurrences.append(
            _ExtrudedOccurrence(
                name=occ_name,
                z0_mm=z0,
                z1_mm=z1,
                rgb=rgb,
                opacity=opacity,
                geom=geom,
                extras=_build_component_extras(
                    occ_name,
                    designator=ref,
                    footprint=fp_name,
                    value=val_str,
                    side=side,
                    metadata=cfg.metadata,
                ),
            )
        )

    return step_occurrences, extruded_occurrences, warnings


def _write_board_micro_step(
    destination: Path,
    board: _BoardModel,
    extruded: list[_ExtrudedOccurrence],
    *,
    schema: str,
) -> None:
    bodies: list[StepBody] = []
    for layer in board.layers:
        shapes = _shapely_to_step_shapes(layer.geom)
        if not shapes:
            continue
        bodies.append(
            StepBody(
                name=layer.name,
                color_rgb=layer.rgb,
                z0_mm=layer.z0_mm,
                z1_mm=layer.z1_mm,
                shapes=tuple(shapes),
                opacity=layer.opacity,
            )
        )
    for ext in extruded:
        shapes = _shapely_to_step_shapes(ext.geom)
        if not shapes:
            continue
        bodies.append(
            StepBody(
                name=ext.name,
                color_rgb=ext.rgb,
                z0_mm=ext.z0_mm,
                z1_mm=ext.z1_mm,
                shapes=tuple(shapes),
                opacity=ext.opacity,
            )
        )
    write_micro_step(
        destination,
        model_name=board.board_name,
        bodies=tuple(bodies),
        schema=schema,  # type: ignore[arg-type]
    )


_IDENTITY_4X4: list[float] = [
    1.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 1.0, 0.0,
    0.0, 0.0, 0.0, 1.0,
]


def export_board_step(
    pcb_path: Path,
    output_path: Path,
    cfg: Board3DConfig,
    *,
    variant: str | None = None,
) -> Board3DExportResult:
    """Export one KiCad ``.kicad_pcb`` to a colored STEP assembly."""
    pcb = KiCadPcb.from_file(str(pcb_path))
    view = KiCadFabView(pcb, variant=variant)
    board = _build_physical_board(
        view,
        cfg,
        include_inner_copper=cfg.effective_inner_copper(default=False),
        include_designators=cfg.effective_designators(default=False),
    )
    board_stem = pcb_path.stem
    step_occs, ext_occs, occ_warnings = _collect_3d_occurrences(
        pcb, view, pcb_path, board_stem, board.thickness_mm, cfg
    )
    warnings = [*board.warnings, *occ_warnings]

    output_path.parent.mkdir(parents=True, exist_ok=True)

    if not step_occs:
        _write_board_micro_step(output_path, board, ext_occs, schema=cfg.step_schema)
        return Board3DExportResult(
            output_path=output_path,
            bytes_written=output_path.stat().st_size,
            component_instances=0,
            extruded_bodies=len(ext_occs),
            warnings=tuple(warnings),
        )

    with tempfile.TemporaryDirectory(prefix="kcr-step-") as tmp_str:
        tmp = Path(tmp_str)
        board_file = tmp / "board.step"
        _write_board_micro_step(board_file, board, ext_occs, schema=cfg.step_schema)

        definitions: list[dict[str, Any]] = [
            {
                "id": "board",
                "step": str(board_file),
                "strip_root": False,
                "preserve_representation": True,
            }
        ]
        occurrences: list[dict[str, Any]] = [
            {
                "definition": "board",
                "name": f"{board_stem}__PCB",
                "transform": _IDENTITY_4X4,
            }
        ]
        written_protos: set[str] = set()
        for occ in step_occs:
            if occ.prototype_key not in written_protos:
                written_protos.add(occ.prototype_key)
                proto_path = tmp / f"m_{len(written_protos)}.step"
                proto_path.write_bytes(occ.step_bytes)
                definitions.append(
                    {
                        "id": occ.prototype_key,
                        "step": str(proto_path),
                        "strip_root": True,
                        "optional": True,
                    }
                )
            occurrences.append(
                {
                    "definition": occ.prototype_key,
                    "name": occ.name,
                    "transform": occ.transform_row_major,
                }
            )

        manifest = {
            "schema": "geometer.step_assembly.a0",
            "name": board_stem,
            "protocol": cfg.step_schema,
            "definitions": definitions,
            "occurrences": occurrences,
        }
        asm_result = step_assembly(manifest, output_path)
        for diag in asm_result.diagnostics:
            warnings.append(f"{diag.code} ({diag.definition}): {diag.reason}")

    return Board3DExportResult(
        output_path=output_path,
        bytes_written=output_path.stat().st_size,
        component_instances=len(step_occs),
        extruded_bodies=len(ext_occs),
        warnings=tuple(warnings),
    )


def _rgba_list(rgb: tuple[float, float, float], opacity: float = 1.0) -> list[float]:
    return [float(rgb[0]), float(rgb[1]), float(rgb[2]), float(opacity)]


def _rgb_list(rgb: tuple[float, float, float]) -> list[float]:
    return [float(rgb[0]), float(rgb[1]), float(rgb[2])]


def _build_face_texture(
    board: _BoardModel,
    *,
    side: str,
    pixels_per_mm: float = 40.0,
    max_image_side: int = 4096,
) -> dict[str, Any]:
    copper = board.top_copper_geom if side == "top" else board.bottom_copper_geom
    mask = board.top_mask_geom if side == "top" else board.bottom_mask_geom
    silk = board.top_silk_geom if side == "top" else board.bottom_silk_geom
    mask_rgb = board.mask_top_rgb if side == "top" else board.mask_bottom_rgb
    silk_rgb = board.silk_top_rgb if side == "top" else board.silk_bottom_rgb

    layers: list[dict[str, Any]] = []
    if copper is not None and not copper.is_empty:
        shapes = _geom_to_analytic_shapes(copper)
        if shapes:
            layers.append(
                {
                    "color": _rgba_list(_DEFAULT_COPPER_RGB, 1.0),
                    "shapes": shapes,
                }
            )
    if mask is not None and not mask.is_empty:
        shapes = _geom_to_analytic_shapes(mask)
        if shapes:
            layers.append(
                {
                    "color": _rgba_list(mask_rgb, board.mask_opacity),
                    "shapes": shapes,
                }
            )
    if silk is not None and not silk.is_empty:
        shapes = _geom_to_analytic_shapes(silk)
        if shapes:
            layers.append(
                {
                    "color": _rgba_list(silk_rgb, 1.0),
                    "shapes": shapes,
                }
            )
    return {
        "name": f"board_{side}",
        "pixels_per_mm": pixels_per_mm,
        "max_image_side": max_image_side,
        "background": _rgba_list(_DEFAULT_CORE_RGB, 1.0),
        "layers": layers,
    }


def export_board_glb(
    pcb_path: Path,
    output_path: Path,
    cfg: Board3DConfig,
    *,
    variant: str | None = None,
) -> Board3DExportResult:
    """Export one KiCad ``.kicad_pcb`` to binary glTF 2.0 (plain or Draco)."""
    pcb = KiCadPcb.from_file(str(pcb_path))
    view = KiCadFabView(pcb, variant=variant)
    include_inner = cfg.surface_mode == "geometry" and cfg.effective_inner_copper(default=False)
    board = _build_physical_board(
        view,
        cfg,
        include_inner_copper=include_inner,
        include_designators=cfg.effective_designators(default=True),
    )
    board_stem = pcb_path.stem
    step_occs, ext_occs, occ_warnings = _collect_3d_occurrences(
        pcb, view, pcb_path, board_stem, board.thickness_mm, cfg
    )
    warnings = [*board.warnings, *occ_warnings]

    output_path.parent.mkdir(parents=True, exist_ok=True)
    minx, miny, maxx, maxy = board.profile_geom.bounds
    width = max(float(maxx - minx), 1e-3)
    height = max(float(maxy - miny), 1e-3)

    definitions: list[dict[str, Any]] = []
    occurrences: list[dict[str, Any]] = []

    if cfg.surface_mode == "texture":
        slab_layer = next((ly for ly in board.layers if ly.kind == "dielectric"), None)
        if slab_layer is not None:
            slab_shapes = _geom_to_analytic_shapes(slab_layer.geom)
            if slab_shapes:
                definitions.append(
                    {
                        "id": "board_slab",
                        "kind": "textured_slab",
                        "uv_frame": {
                            "min_x": float(minx),
                            "max_y": float(maxy),
                            "width": width,
                            "height": height,
                        },
                        "top_texture": _build_face_texture(
                            board,
                            side="top",
                            pixels_per_mm=cfg.effective_texture_pixels_per_mm(),
                            max_image_side=cfg.texture_max_size,
                        ),
                        "bottom_texture": _build_face_texture(
                            board,
                            side="bottom",
                            pixels_per_mm=cfg.effective_texture_pixels_per_mm(),
                            max_image_side=cfg.texture_max_size,
                        ),
                        "sections": [
                            {
                                "edge_color": _rgb_list(slab_layer.rgb),
                                "slabs": [
                                    {
                                        "z0_mm": -board.thickness_mm,
                                        "z1_mm": 0.0,
                                        "shapes": slab_shapes,
                                    }
                                ],
                            }
                        ],
                    }
                )
                occurrences.append(
                    {
                        "definition": "board_slab",
                        "name": f"{board_stem}__PCB",
                        "transform": _IDENTITY_4X4,
                    }
                )
        for idx, layer in enumerate(board.layers):
            if layer.kind != "via_barrel":
                continue
            shapes = _geom_to_analytic_shapes(layer.geom)
            if not shapes:
                continue
            def_id = f"__via_barrels_{idx}"
            definitions.append(
                {
                    "id": def_id,
                    "kind": "extrusion",
                    "z0_mm": layer.z0_mm,
                    "z1_mm": layer.z1_mm,
                    "shapes": shapes,
                    "color": _rgb_list(layer.rgb),
                    "opacity": float(layer.opacity),
                }
            )
            occurrences.append(
                {
                    "definition": def_id,
                    "name": layer.name,
                    "transform": _IDENTITY_4X4,
                }
            )
    else:
        for idx, layer in enumerate(board.layers):
            shapes = _geom_to_analytic_shapes(layer.geom)
            if not shapes:
                continue
            def_id = f"__layer_{idx}_{layer.kind}"
            definitions.append(
                {
                    "id": def_id,
                    "kind": "extrusion",
                    "z0_mm": layer.z0_mm,
                    "z1_mm": layer.z1_mm,
                    "shapes": shapes,
                    "color": _rgb_list(layer.rgb),
                    "opacity": float(layer.opacity),
                }
            )
            occurrences.append(
                {
                    "definition": def_id,
                    "name": layer.name,
                    "transform": _IDENTITY_4X4,
                }
            )

    for idx, ext in enumerate(ext_occs):
        shapes = _geom_to_analytic_shapes(ext.geom)
        if not shapes:
            continue
        def_id = f"__extruded_{idx}"
        definitions.append(
            {
                "id": def_id,
                "kind": "extrusion",
                "z0_mm": ext.z0_mm,
                "z1_mm": ext.z1_mm,
                "shapes": shapes,
                "color": _rgb_list(ext.rgb),
                "opacity": float(ext.opacity),
                "optional": True,
            }
        )
        occurrences.append(
            {
                "definition": def_id,
                "name": ext.name,
                "transform": _IDENTITY_4X4,
                "extras": ext.extras,
            }
        )

    with tempfile.TemporaryDirectory(prefix="kcr-glb-") as tmp_str:
        tmp = Path(tmp_str)
        written_protos: set[str] = set()
        for occ in step_occs:
            if occ.prototype_key not in written_protos:
                written_protos.add(occ.prototype_key)
                proto_path = tmp / f"m_{len(written_protos)}.step"
                proto_path.write_bytes(occ.step_bytes)
                definitions.append(
                    {
                        "id": occ.prototype_key,
                        "step": str(proto_path),
                        "strip_root": True,
                        "optional": True,
                    }
                )
            occurrences.append(
                {
                    "definition": occ.prototype_key,
                    "name": occ.name,
                    "transform": occ.transform_row_major,
                    "extras": occ.extras,
                }
            )

        manifest: dict[str, Any] = {
            "schema": "geometer.glb_assembly.a0",
            "name": board_stem,
            "compression": cfg.compression,
            "extras": {
                "board": board_stem,
                "surface_mode": cfg.surface_mode,
            },
            "definitions": definitions,
            "occurrences": occurrences,
        }
        asm_result = glb_assembly(manifest, output_path)
        for diag in asm_result.diagnostics:
            warnings.append(f"{diag.code} ({diag.definition}): {diag.reason}")

    html_path: Path | None = None
    if cfg.html_viewer:
        from kicad_cruncher._board_3d_viewer import build_embedded_glb_viewer_html

        html_path = output_path.with_suffix(".html")
        html_text = build_embedded_glb_viewer_html(output_path.name, output_path.read_bytes())
        html_path.write_text(html_text, encoding="utf-8", newline="\n")

    return Board3DExportResult(
        output_path=output_path,
        bytes_written=output_path.stat().st_size,
        component_instances=len(step_occs),
        extruded_bodies=len(ext_occs),
        warnings=tuple(warnings),
        html_path=html_path,
    )
