"""
Arc graphic element in a symbol.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, List, Optional

from .kicad_base import find_element
from .kicad_primitives import Stroke
from .kicad_sym_rectangle import SymFill, SymFillType
from .kicad_sexpr import SexpList
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties


if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext


def legacy_arc_points(start, end, center):
    """Start, mid and end of an arc stored the pre-7.0 way, in file coordinates.

    ``(radius (at cx cy) (length r) (angles a1 a2))`` with no mid point. In
    KiCad's Y-down orientation it keeps the center, swaps the stored ends, and
    swaps them back when the arc would exceed 180 degrees; the mid point sits
    half way along the sweep
    (eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_parser.cpp:1766-1792;
    common/eda_shape.cpp:1346-1372). Twin of the Rust ``legacy_arc``.
    """
    import math

    def internal(point):
        return (point[0], -point[1])

    s, e, c = internal(start), internal(end), internal(center)

    def sweep(first_point, last_point):
        def angle(point):
            return math.degrees(math.atan2(point[1] - c[1], point[0] - c[0])) % 360.0

        first = angle(first_point)
        last = angle(last_point)
        if last == first:
            last = first + 360.0
        while last < first:
            last += 360.0
        return first, last - first

    arc_start, arc_end = e, s
    first, span = sweep(arc_start, arc_end)
    if span > 180.0:
        arc_start, arc_end = s, e
        first, span = sweep(arc_start, arc_end)
    radius = math.hypot(arc_start[0] - c[0], arc_start[1] - c[1])
    middle = math.radians(first + span / 2.0)
    mid = (c[0] + radius * math.cos(middle), c[1] + radius * math.sin(middle))
    return internal(arc_start), internal(mid), internal(arc_end)


@dataclass
class SymArc:
    """Arc graphic element in a symbol.

    KiCad arcs are defined by start, mid, and end points.
    The mid point defines the arc's curvature direction.
    """
    start_x: float
    start_y: float
    mid_x: float
    mid_y: float
    end_x: float
    end_y: float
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
    def from_sexp(cls, sexp: list) -> 'SymArc':
        """Parse from (arc (start X Y) (mid X Y) (end X Y) ...)."""
        from .kicad_line_ending import take_line_endings

        reader = SexpReader(sexp, start_index=1)
        start_elem = reader.take_last('start')
        mid_elem = reader.take_last('mid')
        end_elem = reader.take_last('end')

        start_x = float(start_elem[1]) if start_elem and len(start_elem) > 1 else 0.0
        start_y = float(start_elem[2]) if start_elem and len(start_elem) > 2 else 0.0
        mid_x = float(mid_elem[1]) if mid_elem and len(mid_elem) > 1 else 0.0
        mid_y = float(mid_elem[2]) if mid_elem and len(mid_elem) > 2 else 0.0
        end_x = float(end_elem[1]) if end_elem and len(end_elem) > 1 else 0.0
        end_y = float(end_elem[2]) if end_elem and len(end_elem) > 2 else 0.0
        radius_elem = reader.take_last('radius')
        center_elem = find_element(radius_elem, 'at') if radius_elem else None
        if not mid_elem and center_elem and len(center_elem) > 2:
            (start_x, start_y), (mid_x, mid_y), (end_x, end_y) = legacy_arc_points(
                (start_x, start_y),
                (end_x, end_y),
                (float(center_elem[1]), float(center_elem[2])),
            )

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['arc', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['arc', fill_elem]) if fill_elem is not None else SymFill()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            start_x=start_x, start_y=start_y,
            mid_x=mid_x, mid_y=mid_y,
            end_x=end_x, end_y=end_y,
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

        result: SexpList = ['arc']
        result.append(['start', self.start_x, self.start_y])
        result.append(['mid', self.mid_x, self.mid_y])
        result.append(['end', self.end_x, self.end_y])
        result.append(self.stroke.to_sexp())
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', self.uuid or ''])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of the arc."""
        from .kicad_geometry import BoundingBox
        bbox = BoundingBox()
        bbox.expand((self.start_x, self.start_y))
        bbox.expand((self.mid_x, self.mid_y))
        bbox.expand((self.end_x, self.end_y))
        return bbox

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> list[str]:
        """Render arc to SVG path element."""
        from .kicad_geometry import SvgRenderContext
        if ctx is None:
            ctx = SvgRenderContext()

        # Calculate arc parameters from three points
        # This is a simplified version - full implementation would calculate center/radius
        fill = "none" if self.fill.type == SymFillType.NONE else ctx.fill
        stroke_width = self.stroke.width if self.stroke.width > 0 else 0.1

        # Use quadratic bezier as approximation through mid point
        d = (f"M {ctx.fmt(self.start_x)} {ctx.fmt(self.start_y)} "
             f"Q {ctx.fmt(self.mid_x)} {ctx.fmt(self.mid_y)} "
             f"{ctx.fmt(self.end_x)} {ctx.fmt(self.end_y)}")

        return [f'<path d="{d}" fill="{fill}" stroke="{ctx.stroke}" '
                f'stroke-width="{stroke_width}"/>']


__all__ = ['SymArc']
