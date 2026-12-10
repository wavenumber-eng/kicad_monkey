"""KiCad knockout text geometry lowering and layer punch-through booleans for Python FabView.

Mirrors ``kicad-monkey-fab/src/view/knockout.rs``: computes KiCad 10.0.8's
rotated knockout hull in KiCad's native ``+Y``-down whole-nm frame, performs
planar boolean difference ``hull \\ glyph_union`` in FabView ``+Y``-up whole-nm
coordinates, and punches knockout glyphs through any overlapping solid areas or
strokes on the same layer.
"""

from __future__ import annotations

import math
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from types import SimpleNamespace
from typing import Any, Literal

from msgspec import UNSET, UnsetType
from shapely import make_valid, unary_union
from shapely.geometry import LineString, Point, Polygon
from shapely.geometry.base import BaseGeometry

from kicad_monkey.fab.geometry.placed import (
    PlacedArc,
    PlacedCapsule,
    PlacedDisk,
    PlacedOutline,
    PlacedPiece,
    PlacedPoint,
    PlacedRect,
    PlacedShape,
    PlacedShapeError,
    arc_sweep,
    segments_from_path,
    shape_from_geometry,
)
from kicad_monkey.fab_view_contracts.generated import FabArea, FabStroke
from kicad_monkey.geom.generated import (
    GeomAffine2D,
    GeomAnnulus2D,
    GeomCapsule2D,
    GeomDisk2D,
    GeomEllipse2D,
    GeomPathSegmentCircularArc,
    GeomPathSegmentCircularArcByRadius,
    GeomPlanarRegion,
    GeomRing2D,
    GeomRoundedRectangle2D,
)
from kicad_monkey.kicad_pcb_to_ir import _kicad_knockout_box, _knockout_margin_nm

# Minimum surviving polygon area in nm^2 (1e4 nm^2 = 1e-8 mm^2).
_MIN_AREA_NM2 = 1e4
_DEFAULT_FONT = SimpleNamespace(size_x=1.27, size_y=1.27, thickness=None, bold=False, face=None)


@dataclass(frozen=True, slots=True)
class KnockoutEntry:
    """One knockout text's glyph union and its own emitted ``FabArea`` index slice."""

    glyph: BaseGeometry
    own_start: int
    own_end: int


def is_builtin_stroke_font_face(face: str | None) -> bool:
    """Match Rust ``kicad_monkey_core::is_builtin_stroke_font_face`` and KiCad ``FONT::GetFont``."""
    if not face:
        return True
    stripped = face.strip()
    return not stripped or stripped.startswith("KiCad Font") or stripped.lower() == "default"


def extract_polygons(geom: BaseGeometry) -> list[Polygon]:
    """Flatten any Shapely geometry into simple Polygons with area >= ``_MIN_AREA_NM2``."""
    if geom.is_empty:
        return []
    if isinstance(geom, Polygon):
        return [geom] if geom.area >= _MIN_AREA_NM2 else []
    out: list[Polygon] = []
    for part in getattr(geom, "geoms", ()):
        out.extend(extract_polygons(part))
    return out


def normalize_polygon_nm(
    outer: Sequence[tuple[int, int]] | Sequence[tuple[float, float]],
    holes: Sequence[Sequence[tuple[int, int]] | Sequence[tuple[float, float]]] = (),
) -> BaseGeometry:
    """Resolve raw (possibly slit-connected) nm rings into clean simple Shapely polygons."""
    if len(outer) < 3:
        return Polygon()
    valid_holes = [list(h) for h in holes if len(h) >= 3]
    poly = Polygon(list(outer), valid_holes)
    if not poly.is_valid:
        poly = make_valid(poly)
    parts = extract_polygons(poly)
    if not parts:
        return Polygon()
    return unary_union(parts)


def build_stroke_glyph_union_nm(
    polylines_up_nm: Sequence[Sequence[tuple[int, int]]],
    radius_nm: float,
) -> BaseGeometry:
    """Buffer realized `+Y`-up nm stroke polylines by ``radius_nm`` with round caps."""
    if radius_nm <= 0.0:
        return Polygon()
    buffered: list[BaseGeometry] = []
    for pl in polylines_up_nm:
        if len(pl) == 1:
            buffered.append(Point(pl[0]).buffer(radius_nm, quad_segs=6))
        elif len(pl) >= 2:
            buffered.append(
                LineString(pl).buffer(
                    radius_nm,
                    quad_segs=6,
                    cap_style="round",
                    join_style="round",
                )
            )
    if not buffered:
        return Polygon()
    return unary_union(buffered)


def scaled_knockout_font(font: Any, fp: Any | None) -> Any:
    """Return a font-like object with KiCad defaults and optional footprint scale applied."""
    base = font if font is not None else _DEFAULT_FONT
    if fp is None:
        return base
    transform = getattr(fp, "transform", None)
    if transform is None or getattr(transform, "is_unit_scale", True):
        return base
    sx = abs(float(getattr(transform, "scale_x", 1.0) or 1.0))
    sy = abs(float(getattr(transform, "scale_y", 1.0) or 1.0))
    lin = float(getattr(transform, "linear_scale", 1.0) or 1.0)
    raw_thick = getattr(base, "thickness", None)
    scaled_thick = float(raw_thick) * lin if raw_thick is not None else None
    return SimpleNamespace(
        size_x=float(getattr(base, "size_x", 1.27) or 1.27) * sx,
        size_y=float(getattr(base, "size_y", 1.27) or 1.27) * sy,
        thickness=scaled_thick,
        bold=bool(getattr(base, "bold", False)),
        face=getattr(base, "face", None),
    )


def build_knockout_hull_up_nm(
    points_down_nm: Sequence[tuple[int, int]],
    origin_down_nm: tuple[int, int],
    angle_deg: float,
    font: Any,
    *,
    file_version: int | None = None,
) -> Polygon | None:
    """Compute KiCad 10.0.8's rotated knockout box and convert it to `+Y`-up nm."""
    if not points_down_nm:
        return None
    eff_font = font if font is not None else _DEFAULT_FONT
    margin_nm = _knockout_margin_nm(eff_font, file_version=file_version)
    corners_down = _kicad_knockout_box(points_down_nm, origin_down_nm, angle_deg, margin_nm)
    if len(corners_down) < 3:
        return None
    pts_up = [(int(x), -int(y)) for x, y in corners_down]
    poly = Polygon(pts_up)
    if not poly.is_valid:
        parts = extract_polygons(make_valid(poly))
        if not parts:
            return None
        poly = parts[0]
    return poly if poly.area >= _MIN_AREA_NM2 else None


def shapely_poly_to_region(
    poly: Polygon,
    ring_builder: Callable[[Sequence[tuple[int, int]], bool], GeomRing2D | None],
) -> GeomPlanarRegion | None:
    """Convert a simple Shapely polygon in `+Y`-up nm into a canonical ``GeomPlanarRegion``."""
    if poly.is_empty or poly.area < _MIN_AREA_NM2:
        return None
    ext_pts = [(round(x), round(y)) for x, y in poly.exterior.coords]
    outer = ring_builder(ext_pts, True)
    if outer is None:
        return None
    holes: list[GeomRing2D] = []
    for interior in poly.interiors:
        h_pts = [(round(x), round(y)) for x, y in interior.coords]
        h_ring = ring_builder(h_pts, False)
        if h_ring is not None:
            holes.append(h_ring)
    return GeomPlanarRegion(outer=outer, holes=holes)


def emit_knockout_regions(
    hull: Polygon,
    glyph_union: BaseGeometry,
    *,
    area_kind: Any,
    component: str | UnsetType,
    source: str | UnsetType,
    ring_builder: Callable[[Sequence[tuple[int, int]], bool], GeomRing2D | None],
    target_areas: list[FabArea],
) -> tuple[int, int] | None:
    """Emit ``hull \\ glyph_union`` as canonical ``FabArea`` regions, returning emitted slice bounds."""
    start = len(target_areas)
    diff = hull.difference(glyph_union)
    id_affine = GeomAffine2D.identity()
    for poly in extract_polygons(diff):
        region = shapely_poly_to_region(poly, ring_builder)
        if region is not None:
            target_areas.append(
                FabArea(
                    kind=area_kind,
                    component=component,
                    source=source,
                    shape=region,
                    placement=id_affine,
                )
            )
    end = len(target_areas)
    return (start, end) if end > start else None


def _flatten_pieces(pieces: Sequence[PlacedPiece]) -> list[PlacedPoint]:
    pts: list[PlacedPoint] = []
    for piece in pieces:
        if isinstance(piece, PlacedArc):
            steps = max(4, min(64, math.ceil(abs(piece.sweep) / (math.tau / 32.0))))
            for idx in range(steps):
                pts.append(piece.point_at(idx / steps))
        else:
            pts.append(piece)
    return pts


def _placed_shape_to_shapely(shape: PlacedShape) -> BaseGeometry:
    if isinstance(shape, PlacedDisk):
        outer = Point(shape.center).buffer(shape.radius, quad_segs=16)
        if shape.hole > 0.0:
            inner = Point(shape.center).buffer(shape.hole, quad_segs=16)
            return outer.difference(inner)
        return outer
    if isinstance(shape, PlacedRect):
        return normalize_polygon_nm(shape.corners)
    if isinstance(shape, PlacedCapsule):
        if shape.start == shape.end:
            return Point(shape.start).buffer(shape.radius, quad_segs=12)
        return LineString([shape.start, shape.end]).buffer(
            shape.radius, quad_segs=12, cap_style="round", join_style="round"
        )
    if isinstance(shape, PlacedOutline):
        ext = _flatten_pieces(shape.pieces)
        holes = [_flatten_pieces(h) for h in shape.holes]
        return normalize_polygon_nm(ext, holes)
    return Polygon()


def _placed_shape_approx_bbox(shape: PlacedShape) -> tuple[float, float, float, float] | None:
    if isinstance(shape, PlacedDisk):
        cx, cy = shape.center
        r = abs(shape.radius)
        return (cx - r, cy - r, cx + r, cy + r)
    if isinstance(shape, PlacedRect):
        xs = [p[0] for p in shape.corners]
        ys = [p[1] for p in shape.corners]
        return (min(xs), min(ys), max(xs), max(ys))
    if isinstance(shape, PlacedCapsule):
        r = abs(shape.radius)
        return (
            min(shape.start[0], shape.end[0]) - r,
            min(shape.start[1], shape.end[1]) - r,
            max(shape.start[0], shape.end[0]) + r,
            max(shape.start[1], shape.end[1]) + r,
        )
    if isinstance(shape, PlacedOutline):
        pts = _flatten_pieces(shape.pieces)
        if not pts:
            return None
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        return (min(xs), min(ys), max(xs), max(ys))
    return None


def _apply_affine_pt(pt: tuple[float, float], pl: GeomAffine2D | UnsetType) -> tuple[float, float]:
    """Apply canonical column-vector ``GeomAffine2D``: ``x' = a*x + c*y + tx, y' = b*x + d*y + ty``."""
    if isinstance(pl, UnsetType) or pl is None:
        return pt
    return (pl.a * pt[0] + pl.c * pt[1] + pl.tx, pl.b * pt[0] + pl.d * pt[1] + pl.ty)


def _sample_ring_local(ring: GeomRing2D) -> list[PlacedPoint]:
    raw_pts = [(float(p[0]), float(p[1])) for p in ring.points]
    n = len(raw_pts)
    if n == 0:
        return []
    segs = getattr(ring, "segs", ()) or ()
    out: list[PlacedPoint] = []
    for idx in range(n):
        start = raw_pts[idx]
        end = raw_pts[(idx + 1) % n]
        out.append(start)
        seg = segs[idx] if idx < len(segs) else None
        if isinstance(seg, GeomPathSegmentCircularArc):
            center = (float(seg.center[0]), float(seg.center[1]))
            r = math.hypot(start[0] - center[0], start[1] - center[1])
            if r >= 1.0:
                a0 = math.atan2(start[1] - center[1], start[0] - center[0])
                sw = arc_sweep(start, end, center, seg.direction == "cw")
                steps = max(4, min(64, math.ceil(abs(sw) / (math.tau / 32.0))))
                for s in range(1, steps):
                    ang = a0 + sw * (s / steps)
                    out.append((center[0] + r * math.cos(ang), center[1] + r * math.sin(ang)))
        elif isinstance(seg, GeomPathSegmentCircularArcByRadius):
            dx, dy = end[0] - start[0], end[1] - start[1]
            chord = math.hypot(dx, dy)
            if chord > 0.0:
                r = float(seg.radius)
                h = math.sqrt(max(0.0, r * r - (chord * 0.5) ** 2))
                cw = seg.direction == "cw"
                if cw != bool(seg.major_arc):
                    h = -h
                center = (
                    (start[0] + end[0]) * 0.5 - dy * h / chord,
                    (start[1] + end[1]) * 0.5 + dx * h / chord,
                )
                a0 = math.atan2(start[1] - center[1], start[0] - center[0])
                sw = arc_sweep(start, end, center, cw)
                steps = max(4, min(64, math.ceil(abs(sw) / (math.tau / 32.0))))
                for s in range(1, steps):
                    ang = a0 + sw * (s / steps)
                    out.append((center[0] + r * math.cos(ang), center[1] + r * math.sin(ang)))
    return out


def _sample_ellipse_pts(
    cx: float, cy: float, rx: float, ry: float, rot_rad: float, steps: int = 32
) -> list[PlacedPoint]:
    c_rot, s_rot = math.cos(rot_rad), math.sin(rot_rad)
    pts: list[PlacedPoint] = []
    for i in range(steps):
        ang = math.tau * (i / steps)
        lx, ly = rx * math.cos(ang), ry * math.sin(ang)
        pts.append((cx + lx * c_rot - ly * s_rot, cy + lx * s_rot + ly * c_rot))
    return pts


def _fallback_area_to_shapely(shape: Any, pl: GeomAffine2D) -> BaseGeometry:
    """Handle ``GeomEllipse2D`` and non-rigidly placed analytic shapes rejected by ``placed.py``."""
    if isinstance(shape, GeomPlanarRegion):
        ext = [_apply_affine_pt(p, pl) for p in _sample_ring_local(shape.outer)]
        holes = [
            [_apply_affine_pt(p, pl) for p in _sample_ring_local(h)] for h in (shape.holes or ())
        ]
        return normalize_polygon_nm(ext, holes)
    if isinstance(shape, GeomEllipse2D):
        rot = math.radians(float(getattr(shape, "x_rot", 0.0) or 0.0))
        local = _sample_ellipse_pts(
            float(shape.center.x), float(shape.center.y), float(shape.rx), float(shape.ry), rot
        )
        return normalize_polygon_nm([_apply_affine_pt(p, pl) for p in local])
    if isinstance(shape, GeomDisk2D):
        local = _sample_ellipse_pts(
            float(shape.center.x),
            float(shape.center.y),
            float(shape.radius),
            float(shape.radius),
            0.0,
        )
        return normalize_polygon_nm([_apply_affine_pt(p, pl) for p in local])
    if isinstance(shape, GeomAnnulus2D):
        cx, cy = float(shape.center.x), float(shape.center.y)
        outer = [
            _apply_affine_pt(p, pl)
            for p in _sample_ellipse_pts(cx, cy, float(shape.outer_radius), float(shape.outer_radius), 0.0)
        ]
        holes = (
            [
                [
                    _apply_affine_pt(p, pl)
                    for p in _sample_ellipse_pts(
                        cx, cy, float(shape.inner_radius), float(shape.inner_radius), 0.0
                    )
                ]
            ]
            if float(shape.inner_radius) > 0.0
            else []
        )
        return normalize_polygon_nm(outer, holes)
    if isinstance(shape, (GeomCapsule2D, GeomRoundedRectangle2D)):
        # Flatten in local frame first via identity placement, then apply arbitrary affine.
        local_geom = _placed_shape_to_shapely(shape_from_geometry(shape, GeomAffine2D.identity()))
        polys = extract_polygons(local_geom)
        if not polys:
            return Polygon()
        mapped = [
            normalize_polygon_nm(
                [_apply_affine_pt((float(x), float(y)), pl) for x, y in p.exterior.coords],
                [
                    [_apply_affine_pt((float(x), float(y)), pl) for x, y in h.coords]
                    for h in p.interiors
                ],
            )
            for p in polys
        ]
        return unary_union(mapped)
    return Polygon()


def _area_to_shapely(area: FabArea) -> BaseGeometry:
    pl = GeomAffine2D.identity() if isinstance(area.placement, UnsetType) else area.placement
    try:
        placed = shape_from_geometry(area.shape, pl)
        return _placed_shape_to_shapely(placed)
    except PlacedShapeError:
        return _fallback_area_to_shapely(area.shape, pl)


def _area_approx_bbox(area: FabArea) -> tuple[float, float, float, float] | None:
    pl = GeomAffine2D.identity() if isinstance(area.placement, UnsetType) else area.placement
    try:
        placed = shape_from_geometry(area.shape, pl)
        return _placed_shape_approx_bbox(placed)
    except PlacedShapeError:
        geom = _fallback_area_to_shapely(area.shape, pl)
        return None if geom.is_empty else geom.bounds


def _stroke_approx_bbox(stroke: FabStroke) -> tuple[float, float, float, float] | None:
    """Cheap O(1) bounding box for a stroke so disjoint strokes skip Shapely buffering."""
    radius = float(stroke.shape.width) * 0.5
    if radius <= 0.0:
        return None
    pts = stroke.shape.path.points
    if not pts:
        return None
    xs = [float(p[0]) for p in pts]
    ys = [float(p[1]) for p in pts]
    min_x, max_x = min(xs), max(xs)
    min_y, max_y = min(ys), max(ys)
    segs = stroke.shape.path.segs
    for idx, seg in enumerate(segs):
        if isinstance(seg, GeomPathSegmentCircularArc) and idx < len(pts):
            cx, cy = float(seg.center[0]), float(seg.center[1])
            r = math.hypot(float(pts[idx][0]) - cx, float(pts[idx][1]) - cy)
            min_x = min(min_x, cx - r)
            max_x = max(max_x, cx + r)
            min_y = min(min_y, cy - r)
            max_y = max(max_y, cy + r)
        elif isinstance(seg, GeomPathSegmentCircularArcByRadius):
            r = abs(float(seg.radius))
            min_x -= r
            max_x += r
            min_y -= r
            max_y += r
    return (min_x - radius, min_y - radius, max_x + radius, max_y + radius)


def _stroke_to_shapely(stroke: FabStroke) -> BaseGeometry | None:
    try:
        segments, width, _cap = segments_from_path(stroke.shape, GeomAffine2D.identity())
    except PlacedShapeError:
        return None
    radius = width * 0.5
    if radius <= 0.0 or not segments:
        return None
    parts: list[BaseGeometry] = []
    full_turn = bool(stroke.full_turn) if not isinstance(stroke.full_turn, UnsetType) else False
    for seg in segments:
        if seg.center is None:
            if seg.start == seg.end:
                parts.append(Point(seg.start).buffer(radius, quad_segs=6))
            else:
                parts.append(
                    LineString([seg.start, seg.end]).buffer(
                        radius, quad_segs=6, cap_style="round", join_style="round"
                    )
                )
        else:
            cx, cy = seg.center
            arc_r = math.hypot(seg.start[0] - cx, seg.start[1] - cy)
            if arc_r < 1.0:
                parts.append(Point(seg.start).buffer(radius, quad_segs=6))
                continue
            a0 = math.atan2(seg.start[1] - cy, seg.start[0] - cx)
            if full_turn or seg.start == seg.end:
                sweep = -math.tau if seg.clockwise else math.tau
            else:
                sweep = arc_sweep(seg.start, seg.end, seg.center, seg.clockwise)
            steps = max(4, min(64, math.ceil(abs(sweep) / (math.tau / 32.0))))
            arc_pts: list[PlacedPoint] = []
            for idx in range(steps + 1):
                if idx == 0:
                    arc_pts.append(seg.start)
                elif idx == steps and not (full_turn or seg.start == seg.end):
                    arc_pts.append(seg.end)
                else:
                    ang = a0 + sweep * (idx / steps)
                    arc_pts.append((cx + arc_r * math.cos(ang), cy + arc_r * math.sin(ang)))
            parts.append(
                LineString(arc_pts).buffer(
                    radius, quad_segs=6, cap_style="round", join_style="round"
                )
            )
    if not parts:
        return None
    geom = unary_union(parts)
    return None if geom.is_empty else geom


def _area_kind_for_stroke(
    stroke_kind: str,
) -> Literal["region", "text_outline", "solder_mask_text", "paste_text"]:
    if stroke_kind == "text_stroke":
        return "text_outline"
    if stroke_kind == "solder_mask_text":
        return "solder_mask_text"
    if stroke_kind == "paste_text":
        return "paste_text"
    return "region"


def _bboxes_overlap(
    a: tuple[float, float, float, float],
    b: tuple[float, float, float, float],
) -> bool:
    return a[2] >= b[0] and a[0] <= b[2] and a[3] >= b[1] and a[1] <= b[3]


def apply_knockout_glyph_subtractions(
    areas_by_layer: dict[str, list[FabArea]],
    strokes_by_layer: dict[str, list[FabStroke]],
    knockout_glyphs: dict[str, list[KnockoutEntry]],
    ring_builder: Callable[[Sequence[tuple[int, int]], bool], GeomRing2D | None],
) -> None:
    """Subtract knockout glyph geometry from overlapping solid areas and strokes on the same layer."""
    id_affine = GeomAffine2D.identity()
    for fab_key, glyph_list in knockout_glyphs.items():
        if not glyph_list:
            continue
        glyph_entries = [(e.glyph.bounds, e) for e in glyph_list if not e.glyph.is_empty]
        if not glyph_entries:
            continue

        areas = areas_by_layer.get(fab_key, [])
        updated_areas: list[FabArea] = []
        for area_idx, area in enumerate(areas):
            abbox = _area_approx_bbox(area)
            if abbox is None:
                updated_areas.append(area)
                continue
            overlapping = [
                e.glyph
                for gbb, e in glyph_entries
                if not (e.own_start <= area_idx < e.own_end) and _bboxes_overlap(abbox, gbb)
            ]
            if not overlapping:
                updated_areas.append(area)
                continue
            local_glyphs = overlapping[0] if len(overlapping) == 1 else unary_union(overlapping)
            area_geom = _area_to_shapely(area)
            if (
                area_geom.area < _MIN_AREA_NM2
                or area_geom.intersection(local_glyphs).area < _MIN_AREA_NM2
            ):
                updated_areas.append(area)
                continue
            diff = area_geom.difference(local_glyphs)
            for poly in extract_polygons(diff):
                region = shapely_poly_to_region(poly, ring_builder)
                if region is not None:
                    updated_areas.append(
                        FabArea(
                            kind=area.kind,
                            net=area.net if area.net is not UNSET else UNSET,
                            component=area.component,
                            source=area.source,
                            shape=region,
                            placement=id_affine,
                        )
                    )

        strokes = strokes_by_layer.get(fab_key, [])
        updated_strokes: list[FabStroke] = []
        for stroke in strokes:
            sbbox = _stroke_approx_bbox(stroke)
            if sbbox is None:
                updated_strokes.append(stroke)
                continue
            overlapping = [e.glyph for gbb, e in glyph_entries if _bboxes_overlap(sbbox, gbb)]
            if not overlapping:
                updated_strokes.append(stroke)
                continue
            stroke_geom = _stroke_to_shapely(stroke)
            if stroke_geom is None:
                updated_strokes.append(stroke)
                continue
            local_glyphs = overlapping[0] if len(overlapping) == 1 else unary_union(overlapping)
            if stroke_geom.intersection(local_glyphs).area < _MIN_AREA_NM2:
                updated_strokes.append(stroke)
                continue
            diff = stroke_geom.difference(local_glyphs)
            area_kind = _area_kind_for_stroke(stroke.kind)
            for poly in extract_polygons(diff):
                region = shapely_poly_to_region(poly, ring_builder)
                if region is not None:
                    updated_areas.append(
                        FabArea(
                            kind=area_kind,
                            net=stroke.net if stroke.net is not UNSET else UNSET,
                            component=stroke.component,
                            source=stroke.source,
                            shape=region,
                            placement=id_affine,
                        )
                    )

        areas_by_layer[fab_key] = updated_areas
        if fab_key in strokes_by_layer:
            strokes_by_layer[fab_key] = updated_strokes
