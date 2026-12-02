"""
GrPoly - Graphical polygon element (gr_poly)

Represents a polygon defined by a list of vertices.
Can be filled or unfilled (stroke only).
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, List, Optional, Tuple

from .kicad_base import (
    EDGE_CUTS_LAYER,
    ToPolyMixin,
    FillType,
    QuotedString,
    unquote_string,
)
from .kicad_line_ending import LineEnding, append_line_endings
from .kicad_primitives import Stroke
from .kicad_sexp_preserve import SexpReader, append_unclaimed, preserve_uuid, append_custom_properties, take_custom_properties
from .kicad_pcb_polygon_ops import PolygonSet, oval_to_polygon, DEFAULT_ERROR_MM

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox


@dataclass
class GrPoly(ToPolyMixin):
    """
    Graphical polygon element (gr_poly).

    A polygon defined by a list of (x, y) points.
    Can be filled (solid) or unfilled (stroke outline only).

    KiCad permits ``(pts ...)`` to mix ``(xy x y)`` and ``(arc (start ...)
    (mid ...) (end ...))`` children (see PCB_PLUGIN parser ``parsePoint``/
    ``parseArc`` paths). We capture the ordered child list verbatim in
    ``pts_segments`` so round-trip emit can replay arcs we do not model in
    the simple ``points`` view; ``points`` keeps the xy-only projection used
    by geometry/SVG consumers.
    """
    points: List[Tuple[float, float]] = field(default_factory=list)
    pts_segments: List[list] = field(default_factory=list)
    layer: str = EDGE_CUTS_LAYER
    stroke: Stroke = field(default_factory=Stroke)
    fill: FillType = FillType.NO
    uuid: Optional[str] = None
    locked: bool = field(default=False, kw_only=True)
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'GrPoly':
        """Parse from s-expression."""
        from .kicad_graphic_source import _graphic_locked

        locked = _graphic_locked(sexp)
        reader = SexpReader(sexp)
        reader.take_flag('locked')
        pts_elem = reader.take_last('pts')
        points: List[Tuple[float, float]] = []
        pts_segments: List[list] = []
        has_non_xy = False
        if pts_elem:
            for child in pts_elem[1:]:
                if not isinstance(child, list) or not child:
                    continue
                tag = child[0]
                if tag == 'xy' and len(child) >= 3:
                    points.append((float(child[1]), float(child[2])))
                elif tag == 'arc':
                    has_non_xy = True
                else:
                    has_non_xy = True
                pts_segments.append(child)
            if not has_non_xy:
                # Pure xy polygon — drop the verbatim copy; the ``points`` view
                # is sufficient and the synthesized emit matches upstream.
                pts_segments = []

        stroke_elem = reader.take_last('stroke')
        if stroke_elem is not None:
            stroke = Stroke.from_sexp(['gr_poly', stroke_elem])
        else:
            width = float(reader.take_value('width', 0.0))
            stroke = Stroke(width=width)

        fill_val = reader.take_value('fill', 'no')
        try:
            fill = FillType(fill_val) if isinstance(fill_val, str) else FillType.NO
        except ValueError:
            fill = FillType.NO

        start_shape_elem = reader.take_last('start_shape')
        end_shape_elem = reader.take_last('end_shape')
        start_shape = LineEnding.from_sexp(start_shape_elem) if start_shape_elem is not None else None
        end_shape = LineEnding.from_sexp(end_shape_elem) if end_shape_elem is not None else None
        if start_shape is not None and not start_shape.is_active:
            start_shape = None
        if end_shape is not None and not end_shape.is_active:
            end_shape = None

        return cls(
            points=points,
            pts_segments=pts_segments,
            layer=unquote_string(reader.take_value('layer', EDGE_CUTS_LAYER)),
            stroke=stroke,
            fill=fill,
            uuid=preserve_uuid(reader.take_value('uuid')),
            locked=locked,
            start_shape=start_shape,
            end_shape=end_shape,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to s-expression."""
        if self.pts_segments:
            # Replay arc-bearing pts verbatim (we do not model arc geometry).
            pts = ['pts'] + list(self.pts_segments)
        else:
            pts = ['pts'] + [['xy', p[0], p[1]] for p in self.points]
        result = ['gr_poly', pts,
                  self.stroke.to_sexp(),
                  ['fill', self.fill.value]]
        append_line_endings(result, self.start_shape, self.end_shape)
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['layer', QuotedString(self.layer)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        if self.uuid is not None:
            result.append(['uuid', QuotedString(self.uuid)])
        return result

    @property
    def width(self) -> float:
        """Get stroke width."""
        return self.stroke.width

    @property
    def is_filled(self) -> bool:
        """Check if polygon is filled."""
        return self.fill in (FillType.SOLID, FillType.YES)

    def get_bounds(self) -> "BoundingBox":
        """Return KiCad-style source geometry bounds."""
        from .kicad_pcb_shape_bounds import poly_bounds

        return poly_bounds(self.points, self.stroke.width)

    def _to_poly(self, error: float = DEFAULT_ERROR_MM) -> PolygonSet:
        """
        Convert polygon element to polygon set.

        For filled polygons: returns the points directly.
        For unfilled polygons: creates capsules for each edge.
        """
        if not self.points:
            return PolygonSet()

        w = self.stroke.width

        if self.is_filled:
            # Filled polygon - use points directly
            return PolygonSet(outlines=[list(self.points)])
        else:
            # Unfilled polygon - stroke outline only
            if w <= 0:
                return PolygonSet(outlines=[list(self.points)])

            # Create capsules for each edge
            all_contours = []
            n = len(self.points)
            for i in range(n):
                p1 = self.points[i]
                p2 = self.points[(i + 1) % n]
                contour = oval_to_polygon(p1, p2, w, error)
                all_contours.append(contour)

            return PolygonSet(outlines=all_contours)
