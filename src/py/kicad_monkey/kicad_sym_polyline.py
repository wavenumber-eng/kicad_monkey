"""
Polyline graphic element in a symbol.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, List, Optional, Tuple

from .kicad_base import find_all_elements
from .kicad_primitives import Stroke
from .kicad_sym_rectangle import SymFill, SymFillType
from .kicad_sexpr import SexpList
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties


if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext


@dataclass
class SymPolyline:
    """Polyline graphic element in a symbol.

    A series of connected line segments defined by a list of points.
    Can be filled to create a polygon.
    """
    points: List[Tuple[float, float]] = field(default_factory=list)
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    uuid: Optional[str] = None
    start_shape: Optional[Any] = field(default=None, kw_only=True)
    end_shape: Optional[Any] = field(default=None, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SymPolyline':
        """Parse from (polyline (pts (xy X Y) (xy X Y) ...) ...)."""
        from .kicad_line_ending import take_line_endings

        reader = SexpReader(sexp, start_index=1)
        pts_elem = reader.take_last('pts')
        points = []
        if pts_elem:
            for xy in find_all_elements(pts_elem, 'xy'):
                if len(xy) >= 3:
                    points.append((float(xy[1]), float(xy[2])))

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['polyline', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['polyline', fill_elem]) if fill_elem is not None else SymFill()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            points=points,
            stroke=stroke, fill=fill, uuid=uuid or None,
            start_shape=start_shape, end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        from .kicad_line_ending import append_line_endings

        result: SexpList = ['polyline']
        pts = ['pts'] + [['xy', p[0], p[1]] for p in self.points]
        result.append(pts)
        result.append(self.stroke.to_sexp())
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', self.uuid or ''])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of the polyline."""
        from .kicad_geometry import BoundingBox
        bbox = BoundingBox()
        for x, y in self.points:
            bbox.expand((x, y))
        return bbox

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> list[str]:
        """Render polyline to SVG element."""
        from .kicad_geometry import SvgRenderContext
        if ctx is None:
            ctx = SvgRenderContext()

        if not self.points:
            return []

        fill = "none" if self.fill.type == SymFillType.NONE else ctx.fill
        stroke_width = self.stroke.width if self.stroke.width > 0 else 0.1

        # Build SVG polyline points string
        points_str = " ".join(f"{ctx.fmt(x)},{ctx.fmt(y)}" for x, y in self.points)

        if self.fill.type != SymFillType.NONE and len(self.points) >= 3:
            # Use polygon for filled shapes
            return [f'<polygon points="{points_str}" fill="{fill}" '
                    f'stroke="{ctx.stroke}" stroke-width="{stroke_width}"/>']
        else:
            return [f'<polyline points="{points_str}" fill="none" '
                    f'stroke="{ctx.stroke}" stroke-width="{stroke_width}"/>']


__all__ = ['SymPolyline']
