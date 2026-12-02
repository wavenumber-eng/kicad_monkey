"""
KiCad Footprint Line Element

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
class FpLine:
    """Footprint line element."""
    start_x: float
    start_y: float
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
    def from_sexp(cls, sexp: list) -> 'FpLine':
        reader = SexpReader(sexp)
        start = reader.take_last('start')
        end = reader.take_last('end')
        layer = unquote_string(reader.take_value('layer', FRONT_SILKSCREEN_LAYER))
        stroke_elem = reader.take_last('stroke')
        if stroke_elem is not None:
            stroke = Stroke.from_sexp(['fp_line', stroke_elem])
        else:
            legacy_w = reader.take_value('width')
            stroke = Stroke(width=float(legacy_w)) if legacy_w is not None else Stroke()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            start_x=float(start[1]) if start else 0.0,
            start_y=float(start[2]) if start else 0.0,
            end_x=float(end[1]) if end else 0.0,
            end_y=float(end[2]) if end else 0.0,
            layer=layer,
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
        """Get bounding box of this line.."""
        from .kicad_geometry import BoundingBox

        width = self.stroke.width if self.stroke else 0.12
        hw = width / 2

        return BoundingBox(
            min_x=min(self.start_x, self.end_x) - hw,
            min_y=min(self.start_y, self.end_y) - hw,
            max_x=max(self.start_x, self.end_x) + hw,
            max_y=max(self.start_y, self.end_y) + hw
        )

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> List[str]:
        """Render this line to SVG elements.."""
        from .kicad_geometry import SvgRenderContext

        if ctx is None:
            ctx = SvgRenderContext()

        if not ctx.layer_visible(self.layer):
            return []

        sx = self.start_x + ctx.offset_x
        sy = self.start_y + ctx.offset_y
        ex = self.end_x + ctx.offset_x
        ey = self.end_y + ctx.offset_y
        width = self.stroke.width if self.stroke else 0.12

        return [
            f'<path d="M{ctx.fmt(sx)} {ctx.fmt(sy)} L{ctx.fmt(ex)} {ctx.fmt(ey)}" '
            f'style="fill:none; stroke:{ctx.stroke}; stroke-width:{ctx.fmt(width)}; '
            f'stroke-linecap:round; stroke-linejoin:round;" />'
        ]

    def to_sexp(self) -> list:
        result = ['fp_line',
                  ['start', self.start_x, self.start_y],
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
        """
        Convert line to polygon (capsule/stadium shape).

        The line is converted to an oval shape with semicircular ends.
        Uses local (footprint) coordinates.
        """
        from .kicad_pcb_polygon_ops import PolygonSet, oval_to_polygon

        width = self.stroke.width
        if width <= 0:
            # Zero-width line - no polygon
            return PolygonSet()

        start = (self.start_x, self.start_y)
        end = (self.end_x, self.end_y)

        contour = oval_to_polygon(start, end, width, error)
        return PolygonSet(outlines=[contour])
