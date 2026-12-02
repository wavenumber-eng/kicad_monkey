"""
KiCad Footprint Arc Element

One class per file.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, TYPE_CHECKING

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext
    from .kicad_pcb_polygon_ops import PolygonSet
from .kicad_base import (
    FRONT_SILKSCREEN_LAYER,
    unquote_string,
)
from .kicad_line_ending import LineEnding, append_line_endings, take_line_endings
from .kicad_primitives import Stroke


@dataclass
class FpArc:
    """Footprint arc element."""
    start_x: float
    start_y: float
    mid_x: float
    mid_y: float
    end_x: float
    end_y: float
    layer: str = FRONT_SILKSCREEN_LAYER
    stroke: Stroke = field(default_factory=Stroke)
    uuid: Optional[str] = None
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'FpArc':
        reader = SexpReader(sexp)
        start = reader.take_last('start')
        mid = reader.take_last('mid')
        end = reader.take_last('end')
        stroke_elem = reader.take_last('stroke')
        if stroke_elem is not None:
            stroke = Stroke.from_sexp(['fp_arc', stroke_elem])
        else:
            legacy_w = reader.take_value('width')
            stroke = Stroke(width=float(legacy_w)) if legacy_w is not None else Stroke()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            start_x=float(start[1]) if start else 0.0,
            start_y=float(start[2]) if start else 0.0,
            mid_x=float(mid[1]) if mid else 0.0,
            mid_y=float(mid[2]) if mid else 0.0,
            end_x=float(end[1]) if end else 0.0,
            end_y=float(end[2]) if end else 0.0,
            layer=unquote_string(reader.take_value('layer', FRONT_SILKSCREEN_LAYER)),
            stroke=stroke,
            uuid=uuid,
            start_shape=start_shape,
            end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of this arc.."""
        from .kicad_geometry import BoundingBox

        width = self.stroke.width if self.stroke else 0.12
        hw = width / 2

        # Conservative: use all three points
        bbox = BoundingBox()
        for x, y in [(self.start_x, self.start_y), (self.mid_x, self.mid_y), (self.end_x, self.end_y)]:
            bbox.expand((x - hw, y - hw))
            bbox.expand((x + hw, y + hw))

        return bbox

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> List[str]:
        """Render this arc to SVG elements.."""
        from .kicad_geometry import SvgRenderContext
        import math

        if ctx is None:
            ctx = SvgRenderContext()

        if not ctx.layer_visible(self.layer):
            return []

        width = self.stroke.width if self.stroke else 0.12

        # Calculate arc parameters from 3 points
        sx = self.start_x + ctx.offset_x
        sy = self.start_y + ctx.offset_y
        mx = self.mid_x + ctx.offset_x
        my = self.mid_y + ctx.offset_y
        ex = self.end_x + ctx.offset_x
        ey = self.end_y + ctx.offset_y

        # Calculate center and radius from 3 points
        # Using circumcircle formula
        d = 2 * (sx * (my - ey) + mx * (ey - sy) + ex * (sy - my))
        if abs(d) < 1e-10:
            # Points are collinear, draw line
            return [
                f'<path d="M{ctx.fmt(sx)} {ctx.fmt(sy)} L{ctx.fmt(ex)} {ctx.fmt(ey)}" '
                f'style="fill:none; stroke:{ctx.stroke}; stroke-width:{ctx.fmt(width)}; '
                f'stroke-linecap:round; stroke-linejoin:round;" />'
            ]

        ux = ((sx*sx + sy*sy) * (my - ey) + (mx*mx + my*my) * (ey - sy) + (ex*ex + ey*ey) * (sy - my)) / d
        uy = ((sx*sx + sy*sy) * (ex - mx) + (mx*mx + my*my) * (sx - ex) + (ex*ex + ey*ey) * (mx - sx)) / d
        r = math.sqrt((sx - ux)**2 + (sy - uy)**2)

        # Determine arc direction (large-arc and sweep flags)
        # Cross product to determine direction
        cross = (mx - sx) * (ey - sy) - (my - sy) * (ex - sx)
        sweep = 1 if cross > 0 else 0

        # Calculate arc angles to determine large arc flag
        start_angle = math.atan2(sy - uy, sx - ux)
        end_angle = math.atan2(ey - uy, ex - ux)
        mid_angle = math.atan2(my - uy, mx - ux)

        # Normalize angles
        def normalize(a: float) -> float:
            while a < 0:
                a += 2 * math.pi
            while a >= 2 * math.pi:
                a -= 2 * math.pi
            return a

        start_angle = normalize(start_angle)
        end_angle = normalize(end_angle)
        mid_angle = normalize(mid_angle)

        # Check if mid is between start and end
        if sweep == 1:
            if start_angle < end_angle:
                mid_between = start_angle <= mid_angle <= end_angle
            else:
                mid_between = mid_angle >= start_angle or mid_angle <= end_angle
        else:
            if start_angle > end_angle:
                mid_between = end_angle <= mid_angle <= start_angle
            else:
                mid_between = mid_angle <= start_angle or mid_angle >= end_angle

        large_arc = 0 if mid_between else 1

        return [
            f'<path d="M{ctx.fmt(sx)} {ctx.fmt(sy)} '
            f'A{ctx.fmt(r)} {ctx.fmt(r)} 0 {large_arc} {sweep} {ctx.fmt(ex)} {ctx.fmt(ey)}" '
            f'style="fill:none; stroke:{ctx.stroke}; stroke-width:{ctx.fmt(width)}; '
            f'stroke-linecap:round; stroke-linejoin:round;" />'
        ]

    def to_sexp(self) -> list:
        result = ['fp_arc',
                  ['start', self.start_x, self.start_y],
                  ['mid', self.mid_x, self.mid_y],
                  ['end', self.end_x, self.end_y],
                  self.stroke.to_sexp()]
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(['layer', QuotedString(self.layer)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        return result

    def _to_poly(self, error: float = 0.005) -> 'PolygonSet':
        """Convert arc to polygon with stroke width."""
        from .kicad_pcb_polygon_ops import PolygonSet, arc_to_polygon

        width = self.stroke.width
        if width <= 0:
            return PolygonSet()

        start = (self.start_x, self.start_y)
        mid = (self.mid_x, self.mid_y)
        end = (self.end_x, self.end_y)

        contour = arc_to_polygon(start, mid, end, width, error)
        return PolygonSet(outlines=[contour])
