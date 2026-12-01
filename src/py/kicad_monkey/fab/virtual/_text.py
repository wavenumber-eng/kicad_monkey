"""Shared vector text rendering for KiCad virtual fab layers (KiCad Stroke & TrueType).

Every virtual layer label (cutout ``"CUTOUT"`` text, diode/capacitor polarity
labels, pad labels, and assembly designators) goes through this module so
``font_mode`` (``"stroke"`` vs ``"truetype"``) behaves consistently across
Gerber, IPC-2581, SVG, and baked KiCad layers.
"""

from __future__ import annotations

import math
from functools import lru_cache
from pathlib import Path

from kicad_monkey.fab.geometry.placed import (
    COINCIDENT_NM,
    PlacedArea,
    PlacedItem,
    PlacedOutline,
    PlacedPoint,
    PlacedStroke,
)
from kicad_monkey.kicad_stroke_font import get_glyph, get_space_width

from ._types import VirtualFontMode, VirtualStrokeFont

_MIN_STROKE_WIDTH_NM = 15_000.0
DEFAULT_STROKE_WIDTH_RATIO = 0.14


def _transform_point(
    x: float,
    y: float,
    center: PlacedPoint,
    angle_rad: float,
    mirror_x: bool,
) -> PlacedPoint:
    lx = -x if mirror_x else x
    cos_a = math.cos(angle_rad)
    sin_a = math.sin(angle_rad)
    rx = lx * cos_a - y * sin_a
    ry = lx * sin_a + y * cos_a
    return (center[0] + rx, center[1] + ry)


def _newstroke_text_polylines(
    text: str,
) -> tuple[list[list[tuple[float, float]]], float, float, float, float]:
    """Return unit-cap-height (+Y up) polylines and bounds for ``text`` using KiCad Newstroke."""
    space_w = get_space_width()
    cursor_x = 0.0
    polylines: list[list[tuple[float, float]]] = []
    min_x = math.inf
    max_x = -math.inf
    min_y = math.inf
    max_y = -math.inf
    for ch in text:
        if ch == " ":
            cursor_x += space_w
            continue
        glyph = get_glyph(ch)
        if glyph is None:
            cursor_x += space_w
            continue
        for stroke in glyph.strokes:
            pts: list[tuple[float, float]] = []
            for px, py in stroke:
                x = cursor_x + float(px)
                y = -float(py)
                pts.append((x, y))
                min_x = min(min_x, x)
                max_x = max(max_x, x)
                min_y = min(min_y, y)
                max_y = max(max_y, y)
            if pts:
                polylines.append(pts)
        cursor_x += float(glyph.width)
    if not math.isfinite(min_x) or not polylines:
        return [], 0.0, max(cursor_x, 0.5), 0.0, 1.0
    return polylines, min_x, max_x, min_y, max_y


def measure_stroke_aspect(
    text: str,
    *,
    stroke_font: VirtualStrokeFont = "sans_serif",
) -> float:
    """Return width / height aspect ratio of ``text`` in KiCad Newstroke."""
    _ = stroke_font
    if not text:
        return 1.0
    _, min_x, max_x, min_y, max_y = _newstroke_text_polylines(text)
    height = max(max_y - min_y, 0.7)
    width = max(max_x - min_x, 0.35)
    return max(width / height, 0.35)


def measure_text_aspect(
    text: str,
    *,
    font_mode: VirtualFontMode = "stroke",
    stroke_font: VirtualStrokeFont = "sans_serif",
    font_family: str = "Arial",
    font_bold: bool = True,
) -> float:
    """Return width / height aspect ratio for ``text`` in the requested font mode."""
    if font_mode == "truetype":
        tt_aspect = _measure_truetype_aspect(
            text, font_family=font_family, font_bold=font_bold
        )
        if tt_aspect is not None:
            return tt_aspect
    return measure_stroke_aspect(text, stroke_font=stroke_font)


def _render_stroke_centered(
    text: str,
    center_nm: PlacedPoint,
    height_nm: float,
    *,
    angle_deg: float,
    mirror_x: bool,
    stroke_font: VirtualStrokeFont,
    stroke_width_ratio: float,
    layer_name: str,
    layer_key: str,
    kind: str,
    id_prefix: str,
) -> tuple[PlacedItem, ...]:
    _ = stroke_font
    polylines, min_x, max_x, min_y, max_y = _newstroke_text_polylines(text)
    if not polylines:
        return ()
    span_y = max(max_y - min_y, 0.7)
    scale = height_nm / span_y
    mid_x = 0.5 * (min_x + max_x)
    mid_y = 0.5 * (min_y + max_y)
    stroke_width = max(height_nm * stroke_width_ratio, _MIN_STROKE_WIDTH_NM)
    angle_rad = math.radians(angle_deg)
    items: list[PlacedItem] = []
    seg_index = 0
    for poly in polylines:
        for idx in range(len(poly) - 1):
            p0 = _transform_point(
                (poly[idx][0] - mid_x) * scale,
                (poly[idx][1] - mid_y) * scale,
                center_nm,
                angle_rad,
                mirror_x,
            )
            p1 = _transform_point(
                (poly[idx + 1][0] - mid_x) * scale,
                (poly[idx + 1][1] - mid_y) * scale,
                center_nm,
                angle_rad,
                mirror_x,
            )
            if math.dist(p0, p1) <= COINCIDENT_NM:
                continue
            items.append(
                PlacedStroke(
                    layer=layer_name,
                    net=None,
                    kind=kind,
                    id=f"{id_prefix}.s{seg_index}",
                    source=None,
                    start=p0,
                    end=p1,
                    center=None,
                    clockwise=False,
                    width=stroke_width,
                    cap="round",
                    layer_key=layer_key,
                )
            )
            seg_index += 1
    return tuple(items)


@lru_cache(maxsize=8)
def _find_ttf_font(font_family: str, font_bold: bool) -> Path | None:
    assets_fonts = Path(__file__).resolve().parents[4] / "assets" / "fonts"
    fallback_names = (
        ("kicad-stroke-bold.ttf", "kicad-stroke.ttf")
        if font_bold
        else ("kicad-stroke.ttf",)
    )
    lowered = font_family.strip().lower()
    if "kicad" in lowered or "newstroke" in lowered:
        for name in fallback_names:
            p = assets_fonts / name
            if p.is_file():
                return p
    stems: list[str] = []
    if lowered in ("arial", "helvetica", "sans-serif", ""):
        stems = (
            ["arialbd.ttf", "DejaVuSans-Bold.ttf"]
            if font_bold
            else ["arial.ttf", "DejaVuSans.ttf"]
        )
    for d in (
        Path("C:/Windows/Fonts"),
        Path("/usr/share/fonts"),
        Path("/System/Library/Fonts"),
    ):
        if not d.is_dir():
            continue
        for stem in stems:
            direct = d / stem
            if direct.is_file():
                return direct
    for name in fallback_names:
        p = assets_fonts / name
        if p.is_file():
            return p
    return None


def _flatten_ft_contour(
    pts: list[PlacedPoint], tags: list[int], steps: int = 6
) -> list[PlacedPoint]:
    n = len(pts)
    if n < 2:
        return []
    on_curve = [bool(t & 1) for t in tags]
    expanded: list[tuple[PlacedPoint, bool]] = []
    for i in range(n):
        p = pts[i]
        on = on_curve[i]
        p_next = pts[(i + 1) % n]
        on_next = on_curve[(i + 1) % n]
        expanded.append((p, on))
        if not on and not on_next:
            expanded.append(
                (((p[0] + p_next[0]) * 0.5, (p[1] + p_next[1]) * 0.5), True)
            )
    first_on = next((i for i, (_, on) in enumerate(expanded) if on), 0)
    expanded = expanded[first_on:] + expanded[:first_on]
    out: list[PlacedPoint] = []
    m = len(expanded)
    i = 0
    while i < m:
        p0, on0 = expanded[i]
        if not on0:
            i += 1
            continue
        out.append(p0)
        p1, on1 = expanded[(i + 1) % m]
        if on1:
            i += 1
        else:
            p2, _ = expanded[(i + 2) % m]
            for s in range(1, steps):
                t = s / steps
                mt = 1.0 - t
                qx = mt * mt * p0[0] + 2.0 * mt * t * p1[0] + t * t * p2[0]
                qy = mt * mt * p0[1] + 2.0 * mt * t * p1[1] + t * t * p2[1]
                out.append((qx, qy))
            i += 2
    return out


def _truetype_polygons_unit(
    text: str, *, font_family: str, font_bold: bool
) -> (
    tuple[
        list[tuple[list[PlacedPoint], list[list[PlacedPoint]]]],
        float,
        float,
        float,
        float,
    ]
    | None
):
    font_path = _find_ttf_font(font_family, font_bold)
    if font_path is None:
        return None
    try:
        import freetype  # type: ignore[import-untyped]
        from shapely.geometry import Polygon as ShapelyPolygon
    except Exception:
        return None
    try:
        face = freetype.Face(str(font_path))
        face.set_char_size(1000 * 64)
    except Exception:
        return None

    pen_x = 0.0
    all_contours: list[list[PlacedPoint]] = []
    for ch in text:
        try:
            face.load_char(ch, int(getattr(freetype, "FT_LOAD_NO_BITMAP", 0)))
        except Exception:
            pen_x += 500.0
            continue
        outline = face.glyph.outline
        pts = [
            (float(px) / 64.0 + pen_x, float(py) / 64.0) for px, py in outline.points
        ]
        tags = list(outline.tags)
        start = 0
        for end in outline.contours:
            ring = _flatten_ft_contour(pts[start : end + 1], tags[start : end + 1])
            if len(ring) >= 3:
                all_contours.append(ring)
            start = end + 1
        pen_x += float(face.glyph.advance.x) / 64.0

    if not all_contours:
        return None

    outers: list[tuple[ShapelyPolygon, list[PlacedPoint]]] = []
    holes: list[tuple[ShapelyPolygon, list[PlacedPoint]]] = []
    for ring in all_contours:
        poly = ShapelyPolygon(ring)
        if not poly.is_valid:
            poly = poly.buffer(0)
        if poly.is_empty or not isinstance(poly, ShapelyPolygon) or poly.area <= 1e-6:
            continue
        area2 = sum(
            ring[i][0] * ring[(i + 1) % len(ring)][1]
            - ring[(i + 1) % len(ring)][0] * ring[i][1]
            for i in range(len(ring))
        )
        if area2 < 0:
            outers.append((poly, ring))
        else:
            holes.append((poly, ring))
    if not outers:
        outers = holes
        holes = []

    grouped: list[tuple[list[PlacedPoint], list[list[PlacedPoint]]]] = []
    min_x = math.inf
    max_x = -math.inf
    min_y = math.inf
    max_y = -math.inf
    for outer_poly, outer_ring in outers:
        assigned_holes = [
            hole_ring
            for hole_poly, hole_ring in holes
            if outer_poly.contains(hole_poly.representative_point())
        ]
        grouped.append((outer_ring, assigned_holes))
        for px, py in outer_ring:
            min_x = min(min_x, px)
            max_x = max(max_x, px)
            min_y = min(min_y, py)
            max_y = max(max_y, py)

    if not grouped or not math.isfinite(min_x) or max_y <= min_y:
        return None
    return grouped, min_x, max_x, min_y, max_y


def _measure_truetype_aspect(
    text: str, *, font_family: str, font_bold: bool
) -> float | None:
    res = _truetype_polygons_unit(text, font_family=font_family, font_bold=font_bold)
    if res is None:
        return None
    _, min_x, max_x, min_y, max_y = res
    span_y = max(max_y - min_y, 1e-6)
    span_x = max(max_x - min_x, 1e-6)
    return max(span_x / span_y, 0.35)


def _render_truetype_centered(
    text: str,
    center_nm: PlacedPoint,
    height_nm: float,
    *,
    angle_deg: float,
    mirror_x: bool,
    font_family: str,
    font_bold: bool,
    layer_name: str,
    layer_key: str,
    kind: str,
    id_prefix: str,
) -> tuple[PlacedItem, ...]:
    res = _truetype_polygons_unit(text, font_family=font_family, font_bold=font_bold)
    if res is None:
        return ()
    grouped, min_x, max_x, min_y, max_y = res
    scale = height_nm / max(max_y - min_y, 1e-6)
    mid_x = 0.5 * (min_x + max_x)
    mid_y = 0.5 * (min_y + max_y)
    angle_rad = math.radians(angle_deg)
    items: list[PlacedItem] = []
    for index, (outer_ring, hole_rings) in enumerate(grouped):
        placed_outer = tuple(
            _transform_point(
                (px - mid_x) * scale,
                (py - mid_y) * scale,
                center_nm,
                angle_rad,
                mirror_x,
            )
            for px, py in outer_ring
        )
        placed_holes = tuple(
            tuple(
                _transform_point(
                    (px - mid_x) * scale,
                    (py - mid_y) * scale,
                    center_nm,
                    angle_rad,
                    mirror_x,
                )
                for px, py in hring
            )
            for hring in hole_rings
            if len(hring) >= 3
        )
        items.append(
            PlacedArea(
                layer=layer_name,
                net=None,
                kind=kind,
                id=f"{id_prefix}.g{index}",
                source=None,
                shape=PlacedOutline(pieces=placed_outer, holes=placed_holes),
                layer_key=layer_key,
            )
        )
    return tuple(items)


def centered_text_items(
    text: str,
    center_nm: PlacedPoint,
    height_nm: float,
    *,
    angle_deg: float = 0.0,
    mirror_x: bool = False,
    font_mode: VirtualFontMode = "stroke",
    stroke_font: VirtualStrokeFont = "sans_serif",
    font_family: str = "Arial",
    font_bold: bool = True,
    stroke_width_ratio: float = DEFAULT_STROKE_WIDTH_RATIO,
    layer_name: str,
    layer_key: str,
    kind: str = "text_stroke",
    id_prefix: str = "label",
) -> tuple[PlacedItem, ...]:
    """Render ``text`` centered at ``center_nm`` with ink height ``height_nm``."""
    cleaned = text.strip()
    if not cleaned or height_nm <= 0.0:
        return ()
    if font_mode == "truetype":
        outline_kind = "text_outline" if kind == "text_stroke" else kind
        ttf_items = _render_truetype_centered(
            cleaned,
            center_nm,
            height_nm,
            angle_deg=angle_deg,
            mirror_x=mirror_x,
            font_family=font_family,
            font_bold=font_bold,
            layer_name=layer_name,
            layer_key=layer_key,
            kind=outline_kind,
            id_prefix=id_prefix,
        )
        if ttf_items:
            return ttf_items
    return _render_stroke_centered(
        cleaned,
        center_nm,
        height_nm,
        angle_deg=angle_deg,
        mirror_x=mirror_x,
        stroke_font=stroke_font,
        stroke_width_ratio=stroke_width_ratio,
        layer_name=layer_name,
        layer_key=layer_key,
        kind=kind,
        id_prefix=id_prefix,
    )


__all__ = [
    "DEFAULT_STROKE_WIDTH_RATIO",
    "centered_text_items",
    "measure_stroke_aspect",
    "measure_text_aspect",
]
