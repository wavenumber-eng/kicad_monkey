"""Model illustration art drawn once per Geometer C0 result and placed per copy.

A shaded result is keyed by the model, its pose, the footprint rotation and
the side (the request carries all four), so copies of a key differ only by a
translation. Each key's art is built once per command in local coordinates
``(x', -y)``, where ``x'`` is ``-x`` in the bottom view: its SVG primitives,
written straight from Geometer's C0 regions (one even-odd path per layer) and
chained C0 paths (one path per ``(color, width)`` group), its bounds, the
hidden-by-board envelope and the label region enclosed by its outline paths.
A copy adds its footprint's canvas offset ``(at_x - ox, at_y - oy)``.

Each view writes a key's primitives once into its illustration layer's
``<defs>`` as ``toon-art-{side}-N``; a copy is ``<use href="#toon-art-{side}-N"
transform="translate(dx dy)">``, wrapped by a board-frame group that carries
the board mask where the copy needs one.
"""

from __future__ import annotations

import math
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, field
from typing import Any
from xml.etree import ElementTree as ET

from shapely.geometry import GeometryCollection, LineString, box
from shapely.ops import polygonize, unary_union

NS = "http://www.w3.org/2000/svg"
# An outline path is at least this share of the request's outline width (acr).
OUTLINE_WIDTH_SHARE = 0.9

Point = tuple[float, float]
Bounds = tuple[float, float, float, float]
PointTransform = Callable[[Any], Point]


def svg_element(name: str, attrs: dict | None = None) -> ET.Element:
    return ET.Element(f"{{{NS}}}{name}", {k: str(v) for k, v in (attrs or {}).items()})


def svg_number(value: float) -> str:
    """A coordinate with at most nine decimals and no exponent."""
    text = f"{value:.9f}".rstrip("0").rstrip(".")
    return "0" if text in {"", "-0"} else text


def place_transform(offset: tuple[float, float]) -> str:
    return f"translate({svg_number(offset[0])} {svg_number(offset[1])})"


def local_point(p: Any, side: str) -> Point:
    """A Geometer view point in local art coordinates ``(x', -y)``.

    ``x'`` is ``-x`` in the bottom view. A copy adds its footprint's canvas
    offset; the footprint rotation is in the Geometer request.
    """
    x, y = float(p[0]), float(p[1])
    return (-x if side == "bottom" else x), -y


def _seg_kind(seg: Any) -> str:
    kind = getattr(seg, "kind", None)
    if kind is None and isinstance(seg, dict):
        kind = seg.get("kind")
    return str(getattr(kind, "value", kind) or "line")


def _arc_direction(seg: Any) -> str:
    direction = getattr(seg, "direction", None)
    if direction is None and isinstance(seg, dict):
        direction = seg.get("direction")
    return str(getattr(direction, "value", direction) or "ccw")


def _arc_params(seg: Any) -> tuple[float, str, bool]:
    if isinstance(seg, dict):
        return float(seg["radius"]), _arc_direction(seg), bool(seg["major_arc"])
    return float(seg.radius), _arc_direction(seg), bool(seg.major_arc)


def _bezier_controls(seg: Any) -> Sequence[Any]:
    if isinstance(seg, dict):
        return seg["control_points"]
    return seg.control_points


def svg_segment_command(
    p0: Any,
    p1: Any,
    seg: Any,
    transform: PointTransform,
    *,
    scale: float = 1.0,
    det_positive: bool,
    t0: Point | None = None,
    t1: Point | None = None,
) -> str:
    """Format one C0 path segment as an SVG path command.

    ``det_positive`` is True when the 2D affine map from Geometer +Y-up space to
    SVG +Y-down space has positive Jacobian determinant (e.g. bottom Toon
    ``(-x, -y)`` has ``det = +1``), and False when orientation-reversing (e.g.
    top Toon ``(x, -y)`` has ``det = -1``).
    """
    dst = transform(p1) if t1 is None else t1
    kind = _seg_kind(seg)
    if kind == "line":
        return f"L{svg_number(dst[0])} {svg_number(dst[1])}"
    if kind == "circular_arc_by_radius":
        src = transform(p0) if t0 is None else t0
        radius, direction, major_arc = _arc_params(seg)
        chord = math.hypot(dst[0] - src[0], dst[1] - src[1])
        if chord <= 1e-12:
            return ""
        r_svg = max(radius * scale, 0.5 * chord)
        large_arc = 1 if major_arc else 0
        sweep_flag = 1 if ((direction == "cw") ^ det_positive) else 0
        r_text = svg_number(r_svg)
        return (
            f"A{r_text} {r_text} 0 {large_arc} {sweep_flag} "
            f"{svg_number(dst[0])} {svg_number(dst[1])}"
        )
    if kind == "bezier":
        cps = _bezier_controls(seg)
        if len(cps) == 2:
            c1 = transform(cps[0])
            c2 = transform(cps[1])
            return (
                f"C{svg_number(c1[0])} {svg_number(c1[1])} "
                f"{svg_number(c2[0])} {svg_number(c2[1])} "
                f"{svg_number(dst[0])} {svg_number(dst[1])}"
            )
        if len(cps) == 1:
            c1 = transform(cps[0])
            return (
                f"Q{svg_number(c1[0])} {svg_number(c1[1])} "
                f"{svg_number(dst[0])} {svg_number(dst[1])}"
            )
    return f"L{svg_number(dst[0])} {svg_number(dst[1])}"


def svg_path_d(
    points: Sequence[Any],
    segs: Sequence[Any],
    transform: PointTransform,
    *,
    scale: float = 1.0,
    det_positive: bool,
) -> str:
    """Format an open or closed C0 path (``len(points) == len(segs) + 1``) into SVG ``d``."""
    if len(points) < 2 or len(segs) != len(points) - 1:
        return ""
    x0, y0 = float(points[0][0]), float(points[0][1])
    xn, yn = float(points[-1][0]), float(points[-1][1])
    closed = len(points) >= 3 and math.hypot(xn - x0, yn - y0) <= 1e-9
    t_pts = [transform(p) for p in points]
    parts = [f"M{svg_number(t_pts[0][0])} {svg_number(t_pts[0][1])}"]
    last_idx = len(segs) - 1
    for i, seg in enumerate(segs):
        if closed and i == last_idx and _seg_kind(seg) == "line":
            parts.append("Z")
            continue
        cmd = svg_segment_command(
            points[i],
            points[i + 1],
            seg,
            transform,
            scale=scale,
            det_positive=det_positive,
            t0=t_pts[i],
            t1=t_pts[i + 1],
        )
        if cmd:
            parts.append(cmd)
        if closed and i == last_idx:
            parts.append("Z")
    return "".join(parts)


def sample_segment_points(p0: Any, p1: Any, seg: Any) -> list[Point]:
    """Sample intermediate points + ``p1`` along a C0 segment in Geometer +Y-up space."""
    x0, y0 = float(p0[0]), float(p0[1])
    x1, y1 = float(p1[0]), float(p1[1])
    kind = _seg_kind(seg)
    if kind == "line":
        return [(x1, y1)]
    if kind == "circular_arc_by_radius":
        radius, direction, major_arc = _arc_params(seg)
        dx, dy = x1 - x0, y1 - y0
        chord = math.hypot(dx, dy)
        if chord <= 1e-12:
            return [(x1, y1)]
        half = 0.5 * chord
        r = max(radius, half)
        h = math.sqrt(max(0.0, r * r - half * half))
        mx, my = 0.5 * (x0 + x1), 0.5 * (y0 + y1)
        nx, ny = -dy / chord, dx / chord
        side_sign = 1.0 if ((direction == "ccw") != major_arc) else -1.0
        cx = mx + side_sign * h * nx
        cy = my + side_sign * h * ny
        a0 = math.atan2(y0 - cy, x0 - cx)
        a1 = math.atan2(y1 - cy, x1 - cx)
        tau = 2.0 * math.pi
        if direction == "ccw":
            da = (a1 - a0) % tau
            if da <= 1e-12:
                da = tau
        else:
            da = -((a0 - a1) % tau)
            if abs(da) <= 1e-12:
                da = -tau
        steps = max(2, min(64, int(math.ceil(abs(da) / (math.pi / 12.0)))))
        pts = [
            (cx + r * math.cos(a0 + da * k / steps), cy + r * math.sin(a0 + da * k / steps))
            for k in range(1, steps)
        ]
        pts.append((x1, y1))
        return pts
    if kind == "bezier":
        cps = _bezier_controls(seg)
        steps = 12
        if len(cps) == 2:
            c1x, c1y = float(cps[0][0]), float(cps[0][1])
            c2x, c2y = float(cps[1][0]), float(cps[1][1])
            pts = []
            for k in range(1, steps):
                t = k / steps
                u = 1.0 - t
                px = u * u * u * x0 + 3 * u * u * t * c1x + 3 * u * t * t * c2x + t * t * t * x1
                py = u * u * u * y0 + 3 * u * u * t * c1y + 3 * u * t * t * c2y + t * t * t * y1
                pts.append((px, py))
            pts.append((x1, y1))
            return pts
        if len(cps) == 1:
            c1x, c1y = float(cps[0][0]), float(cps[0][1])
            pts = []
            for k in range(1, steps):
                t = k / steps
                u = 1.0 - t
                px = u * u * x0 + 2 * u * t * c1x + t * t * x1
                py = u * u * y0 + 2 * u * t * c1y + t * t * y1
                pts.append((px, py))
            pts.append((x1, y1))
            return pts
    return [(x1, y1)]


def sample_path_points(points: Sequence[Any], segs: Sequence[Any]) -> list[Point]:
    """Sample a C0 path into a polyline in Geometer +Y-up space."""
    if not points:
        return []
    out: list[Point] = [(float(points[0][0]), float(points[0][1]))]
    for i, seg in enumerate(segs):
        out.extend(sample_segment_points(points[i], points[i + 1], seg))
    return out


def sample_ring_points(ring: Any) -> list[Point]:
    """Sample a C0 ring (no repeated end point) into a closed polygon point list."""
    points = ring.points
    if not points:
        return []
    segs = getattr(ring, "segs", None)
    if segs is None:
        return [(float(p[0]), float(p[1])) for p in points]
    n = len(points)
    out: list[Point] = [(float(points[0][0]), float(points[0][1]))]
    for i in range(n):
        sampled = sample_segment_points(points[i], points[(i + 1) % n], segs[i])
        if i == n - 1:
            out.extend(sampled[:-1])
        else:
            out.extend(sampled)
    return out


def _iter_layer_rings(layer: Any) -> Iterable[Any]:
    for region in layer.regions:
        yield region.outer
        holes = getattr(region, "holes", None)
        if holes:
            yield from holes


def _ring_area(points: list[Point]) -> float:
    if len(points) < 3:
        return 0.0
    following = points[1:] + points[:1]
    return (
        abs(sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in zip(points, following, strict=True)))
        / 2
    )


def _svg_ring_d(ring: Any, side: str) -> tuple[str, list[Point]] | None:
    """Return ``(subpath_d, local_sampled_points)`` for a non-degenerate C0 ring."""
    points = ring.points
    if len(points) < 3:
        return None
    sampled_local = [local_point(p, side) for p in sample_ring_points(ring)]
    if _ring_area(sampled_local) <= 1e-12:
        return None
    segs = getattr(ring, "segs", None)
    if segs is None:
        local_pts = [local_point(p, side) for p in points]
        d = "M" + "L".join(f"{svg_number(x)} {svg_number(y)}" for x, y in local_pts) + "Z"
        return d, sampled_local
    det_positive = side == "bottom"
    n = len(points)
    t_pts = [local_point(p, side) for p in points]
    parts = [f"M{svg_number(t_pts[0][0])} {svg_number(t_pts[0][1])}"]
    for i in range(n):
        nxt = (i + 1) % n
        seg = segs[i]
        if i == n - 1 and _seg_kind(seg) == "line":
            parts.append("Z")
            continue
        cmd = svg_segment_command(
            points[i],
            points[nxt],
            seg,
            lambda p: local_point(p, side),
            scale=1.0,
            det_positive=det_positive,
            t0=t_pts[i],
            t1=t_pts[nxt],
        )
        if cmd:
            parts.append(cmd)
        if i == n - 1:
            parts.append("Z")
    return "".join(parts), sampled_local


def hidden_envelope(geometry: Any, bounds: Any, side: str, thickness: float) -> Any:
    """Where a buried model's drawing lies, for the hidden-by-board test.

    Returns ``None`` when the test never hides the model, else the box of
    every drawn point in local art coordinates, grown by the widest fill or
    stroke expansion.
    """
    boundary = thickness / 2
    buried = bounds[5] < boundary - 1e-6 if side == "top" else bounds[2] > -boundary + 1e-6
    if not buried:
        return None
    x0 = y0 = math.inf
    x1 = y1 = -math.inf

    def include(raw_points: Iterable[Point]) -> bool:
        nonlocal x0, y0, x1, y1
        for p in raw_points:
            x, y = local_point(p, side)
            if not math.isfinite(x) or not math.isfinite(y):
                return False
            x0, y0 = min(x0, x), min(y0, y)
            x1, y1 = max(x1, x), max(y1, y)
        return True

    for surface in geometry.surfaces:
        for layer in surface.layers:
            for ring in _iter_layer_rings(layer):
                if not include(sample_ring_points(ring)):
                    return None
    for path in geometry.paths:
        if not include(sample_path_points(path.points, path.segs)):
            return None
    if math.isinf(x0):
        return None
    radius = (
        max(
            [
                abs(float(geometry.presentation.seam_width)) / 2,
                *(abs(float(path.width)) / 2 for path in geometry.paths),
            ]
        )
        + 1e-6
    )
    if not math.isfinite(radius):
        return None
    return box(x0 - radius, y0 - radius, x1 + radius, y1 + radius)


def _grow(bounds: Bounds | None, x0: float, y0: float, x1: float, y1: float) -> Bounds:
    if bounds is None:
        return x0, y0, x1, y1
    return min(bounds[0], x0), min(bounds[1], y0), max(bounds[2], x1), max(bounds[3], y1)


def local_art(geometry: Any, side: str) -> tuple[list[dict], Bounds | None]:
    """The art's SVG primitives and the box they paint, in local art coordinates.

    Each surface layer is one even-odd path of its regions' outer and hole
    rings; degenerate rings are skipped. Stroke paths sharing ``(color, width)``
    are grouped into one chained ``<path>`` preserving order of first appearance.
    """
    primitives: list[dict] = []
    bounds: Bounds | None = None
    seam = float(geometry.presentation.seam_width)
    det_positive = side == "bottom"
    for surface in geometry.surfaces:
        for layer in surface.layers:
            if layer.opacity <= 0:
                continue
            commands = []
            for ring in _iter_layer_rings(layer):
                built = _svg_ring_d(ring, side)
                if built is None:
                    continue
                ring_d, sampled_local = built
                commands.append(ring_d)
                xs = [x for x, _ in sampled_local]
                ys = [y for _, y in sampled_local]
                half = seam / 2
                bounds = _grow(
                    bounds, min(xs) - half, min(ys) - half, max(xs) + half, max(ys) + half
                )
            if not commands:
                continue
            primitives.append(
                {
                    "kind": "path",
                    "d": "".join(commands),
                    "fill": layer.fill,
                    "fill-rule": "evenodd",
                    "stroke": layer.fill,
                    "stroke-width": geometry.presentation.seam_width,
                    "stroke-linejoin": geometry.presentation.line_join,
                    "opacity": layer.opacity,
                }
            )

    grouped_paths: dict[tuple[str, float], list[str]] = {}
    for path in geometry.paths:
        path_d = svg_path_d(
            path.points,
            path.segs,
            lambda p: local_point(p, side),
            scale=1.0,
            det_positive=det_positive,
        )
        if not path_d:
            continue
        width = float(path.width)
        grouped_paths.setdefault((str(path.color), width), []).append(path_d)
        sampled_local = [local_point(p, side) for p in sample_path_points(path.points, path.segs)]
        if sampled_local:
            xs = [x for x, _ in sampled_local]
            ys = [y for _, y in sampled_local]
            half = width / 2
            bounds = _grow(
                bounds, min(xs) - half, min(ys) - half, max(xs) + half, max(ys) + half
            )

    for (color, width), subpaths in grouped_paths.items():
        primitives.append(
            {
                "kind": "path",
                "d": "".join(subpaths),
                "fill": "none",
                "stroke": color,
                "stroke-width": width,
                "stroke-linecap": "round",
                "stroke-linejoin": "round",
            }
        )
    return primitives, bounds


def enclosed_region(geometry: Any, side: str, outline_width: float) -> Any:
    """The area enclosed by the art's outline paths, holes filled, in local coordinates.

    It is the union of the bounded faces of the outline chords' arrangement
    (``unary_union(polygonize(unary_union(lines)))``), or their bounding box
    when they enclose no face. A drawing with no outline paths has no region.
    """
    lines: list[LineString] = []
    threshold = OUTLINE_WIDTH_SHARE * outline_width
    for path in geometry.paths:
        if float(path.width) < threshold:
            continue
        sampled = [local_point(p, side) for p in sample_path_points(path.points, path.segs)]
        for a, b in zip(sampled, sampled[1:], strict=False):
            if a != b:
                lines.append(LineString([a, b]))
    lines = [line for line in lines if line.length > 0]
    if not lines:
        return GeometryCollection()
    region = unary_union(list(polygonize(unary_union(lines))))
    if region.is_empty:
        return box(*unary_union(lines).bounds)
    return region


@dataclass
class LocalArt:
    """One Geometer result drawn once, in local art coordinates.

    The envelope is found at once; the primitives, bounds and label region
    wait for the first copy that needs them.
    """

    geometry: Any
    side: str
    envelope: Any | None
    outline_width: float
    _drawn: tuple[list[dict], Bounds | None] | None = None
    _region: Any | None = None

    @classmethod
    def build(cls, result: Any, side: str, thickness: float, outline_width: float) -> LocalArt:
        bounds = result.metadata.bounds_mm
        envelope = (
            hidden_envelope(result.geometry, bounds, side, thickness)
            if bounds is not None and math.isfinite(thickness) and thickness > 0
            else None
        )
        return cls(result.geometry, side, envelope, outline_width)

    def _draw(self) -> tuple[list[dict], Bounds | None]:
        if self._drawn is None:
            self._drawn = local_art(self.geometry, self.side)
        return self._drawn

    @property
    def primitives(self) -> list[dict]:
        return self._draw()[0]

    @property
    def empty(self) -> bool:
        return self._draw()[1] is None

    def placed_bounds(self, offset: tuple[float, float]) -> Bounds:
        bounds = self._draw()[1]
        assert bounds is not None
        x0, y0, x1, y1 = bounds
        return x0 + offset[0], y0 + offset[1], x1 + offset[0], y1 + offset[1]

    def hidden(self, offset: tuple[float, float], material: Any) -> bool:
        """Whether board material (prepared) covers this copy's whole envelope."""
        if self.envelope is None:
            return False
        x0, y0, x1, y1 = self.envelope.bounds
        dx, dy = offset
        return bool(material.covers(box(x0 + dx, y0 + dy, x1 + dx, y1 + dy)))

    def inside(self, offset: tuple[float, float], material: Any) -> bool:
        """Whether board material (prepared) covers this copy's art box.

        Then the art lies wholly on the material and opens no aperture.
        """
        return bool(material.covers(box(*self.placed_bounds(offset))))

    @property
    def region(self) -> Any:
        """The label region (``enclosed_region``), built once."""
        if self._region is None:
            self._region = enclosed_region(self.geometry, self.side, self.outline_width)
        return self._region


@dataclass
class ArtBook:
    """The command's local art, one per Geometer result key."""

    arts: dict[str, LocalArt] = field(default_factory=dict)

    def get(
        self, key: str, result: Any, side: str, thickness: float, outline_width: float
    ) -> LocalArt:
        art = self.arts.get(key)
        if art is None:
            art = self.arts[key] = LocalArt.build(result, side, thickness, outline_width)
        return art


class ArtDefs:
    """One layer's drawn results in its ``<defs>``: ``<prefix>-N``.

    ``N`` counts keys in the order the layer first draws them; an illustration
    layer's prefix is ``toon-art-{side}``.
    """

    def __init__(self, defs: ET.Element, prefix: str = "toon-art") -> None:
        self.defs = defs
        self.prefix = prefix
        self._ids: dict[str, int] = {}

    def art(self, key: str, art: LocalArt) -> str:
        number = self._ids.get(key)
        if number is None:
            number = self._ids[key] = len(self._ids)
            group = svg_element("g", {"id": f"{self.prefix}-{number}"})
            for primitive in art.primitives:
                data = dict(primitive)
                kind = data.pop("kind")
                group.append(svg_element(kind, data))
            self.defs.append(group)
        return f"{self.prefix}-{number}"

    def use(self, key: str, art: LocalArt, offset: tuple[float, float], **attrs: str) -> ET.Element:
        return svg_element(
            "use", {"href": "#" + self.art(key, art), "transform": place_transform(offset), **attrs}
        )


__all__ = [
    "ArtBook",
    "ArtDefs",
    "LocalArt",
    "enclosed_region",
    "hidden_envelope",
    "local_art",
    "local_point",
    "place_transform",
    "sample_path_points",
    "sample_ring_points",
    "sample_segment_points",
    "svg_element",
    "svg_number",
    "svg_path_d",
    "svg_segment_command",
]
