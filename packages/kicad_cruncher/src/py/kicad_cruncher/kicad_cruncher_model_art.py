"""Model illustration art drawn once per Geometer result and placed per copy, as acr.

A shaded result is keyed by the model, its pose, the footprint rotation and
the side (the request carries all four), so copies of a key differ only by a
translation. Each key's art is built once per command in local coordinates
``(x', -y)``, where ``x'`` is ``-x`` in the bottom view: its SVG primitives,
written straight from Geometer's rings (one even-odd path per layer, as acr's
``pcb_illustration_geometry_svg``), its bounds, the hidden-by-board envelope
and the label region enclosed by its outline lines. A copy adds its
footprint's canvas offset ``(at_x - ox, at_y - oy)``.

Each view writes a key's primitives once into its illustration layer's
``<defs>`` as ``toon-art-{side}-N``; a copy is ``<use href="#toon-art-{side}-N"
transform="translate(dx dy)">``, wrapped by a board-frame group that carries
the board mask where the copy needs one.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from itertools import chain
from typing import Any
from xml.etree import ElementTree as ET

from shapely.geometry import GeometryCollection, LineString, box
from shapely.ops import polygonize, unary_union

NS = "http://www.w3.org/2000/svg"
# An outline line is at least this share of the request's outline width (acr).
OUTLINE_WIDTH_SHARE = 0.9

Bounds = tuple[float, float, float, float]


def svg_element(name: str, attrs: dict | None = None) -> ET.Element:
    return ET.Element(f"{{{NS}}}{name}", {k: str(v) for k, v in (attrs or {}).items()})


def svg_number(value: float) -> str:
    """A coordinate with at most nine decimals and no exponent."""
    text = f"{value:.9f}".rstrip("0").rstrip(".")
    return "0" if text in {"", "-0"} else text


def place_transform(offset: tuple[float, float]) -> str:
    return f"translate({svg_number(offset[0])} {svg_number(offset[1])})"


def local_point(p: Any, side: str) -> tuple[float, float]:
    """A Geometer view point in local art coordinates ``(x', -y)``.

    ``x'`` is ``-x`` in the bottom view. A copy adds its footprint's canvas
    offset; the footprint rotation is in the Geometer request.
    """
    x, y = float(p[0]), float(p[1])
    return (-x if side == "bottom" else x), -y


def _ring_area(points: list[tuple[float, float]]) -> float:
    following = points[1:] + points[:1]
    return (
        abs(sum(x0 * y1 - x1 * y0 for (x0, y0), (x1, y1) in zip(points, following, strict=True)))
        / 2
    )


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
    points = (
        local_point(p, side)
        for surface in geometry.surfaces
        for layer in surface.layers
        for ring in layer.rings
        for p in ring.points
    )
    line_points = (local_point(p, side) for line in geometry.lines for p in (line.start, line.end))
    x0 = y0 = math.inf
    x1 = y1 = -math.inf
    for x, y in chain(points, line_points):
        if not math.isfinite(x) or not math.isfinite(y):
            return None
        x0, y0 = min(x0, x), min(y0, y)
        x1, y1 = max(x1, x), max(y1, y)
    if math.isinf(x0):
        return None
    radius = (
        max(
            [
                abs(float(geometry.presentation.seam_width)) / 2,
                *(abs(float(line.width)) / 2 for line in geometry.lines),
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

    Each layer is one even-odd path of its rings; rings with fewer than three
    points or no area are skipped. Each line is a round-capped ``<line>``.
    """
    primitives: list[dict] = []
    bounds: Bounds | None = None
    seam = float(geometry.presentation.seam_width)
    for surface in geometry.surfaces:
        for layer in surface.layers:
            if layer.opacity <= 0:
                continue
            commands = []
            for ring in layer.rings:
                if len(ring.points) < 3:
                    continue
                points = [local_point(p, side) for p in ring.points]
                if _ring_area(points) <= 1e-12:
                    continue
                commands.append(
                    "M" + "L".join(f"{svg_number(x)} {svg_number(y)}" for x, y in points) + "Z"
                )
                xs = [x for x, _ in points]
                ys = [y for _, y in points]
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
    for line in geometry.lines:
        a, b = local_point(line.start, side), local_point(line.end, side)
        primitives.append(
            {
                "kind": "line",
                "x1": a[0],
                "y1": a[1],
                "x2": b[0],
                "y2": b[1],
                "stroke": line.color,
                "stroke-width": line.width,
                "stroke-linecap": "round",
            }
        )
        half = float(line.width) / 2
        bounds = _grow(
            bounds,
            min(a[0], b[0]) - half,
            min(a[1], b[1]) - half,
            max(a[0], b[0]) + half,
            max(a[1], b[1]) + half,
        )
    return primitives, bounds


def enclosed_region(geometry: Any, side: str, outline_width: float) -> Any:
    """The area enclosed by the art's outline lines, holes filled, in local coordinates.

    It is the union of the bounded faces of the outline lines' arrangement
    (acr: ``unary_union(polygonize(unary_union(lines)))``), or the lines'
    bounding box when they enclose no face. A drawing with no outline lines
    has no region.
    """
    lines = [
        LineString([local_point(line.start, side), local_point(line.end, side)])
        for line in geometry.lines
        if float(line.width) >= OUTLINE_WIDTH_SHARE * outline_width
    ]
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
    "svg_element",
    "svg_number",
]
