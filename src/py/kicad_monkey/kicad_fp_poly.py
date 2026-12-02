"""
KiCad Footprint Polygon Element

One class per file.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple, TYPE_CHECKING

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext
    from .kicad_pcb_polygon_ops import PolygonSet
from .kicad_base import (
    FillType,
    FRONT_SILKSCREEN_LAYER,
    find_all_elements,
    unquote_string,
)
from .kicad_line_ending import LineEnding, append_line_endings, take_line_endings
from .kicad_primitives import Stroke


@dataclass
class FpPoly:
    """Footprint polygon element."""
    points: List[Tuple[float, float]] = field(default_factory=list)
    layer: str = FRONT_SILKSCREEN_LAYER
    stroke: Stroke = field(default_factory=Stroke)
    fill: FillType = FillType.NO
    uuid: Optional[str] = None
    _raw_sexp: Optional[list] = field(default=None, repr=False)
    pts_segments: List[list] = field(default_factory=list)
    layers: Optional[List[str]] = field(default=None, kw_only=True)
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'FpPoly':
        reader = SexpReader(sexp)
        pts_elem = reader.take_last('pts')
        points = []
        if pts_elem:
            for xy in find_all_elements(pts_elem, 'xy'):
                if len(xy) >= 3:
                    points.append((float(xy[1]), float(xy[2])))
        # Match GrPoly's public ordered source view. Never silently discard a
        # curved/unknown child when downstream code requests analytic mapping.
        segments = list(pts_elem[1:]) if pts_elem and any(
            not isinstance(child, list) or len(child) != 3 or child[0] != 'xy'
            for child in pts_elem[1:]) else []

        fill_val = reader.take_value('fill', 'no')
        # Handle both "fill yes" and "fill solid" formats
        if fill_val == 'yes':
            fill = FillType.YES
        elif fill_val == 'solid':
            fill = FillType.SOLID
        else:
            fill = FillType.NO

        layers_elem = reader.take_last('layers')
        single_layer = reader.take_value('layer')
        if layers_elem and len(layers_elem) > 1:
            layers_list: Optional[List[str]] = [unquote_string(tok) for tok in layers_elem[1:]]
            layer = layers_list[0]
        else:
            layers_list = None
            layer = unquote_string(single_layer) if single_layer is not None else FRONT_SILKSCREEN_LAYER

        stroke_elem = reader.take_last('stroke')
        if stroke_elem is not None:
            stroke = Stroke.from_sexp(['fp_poly', stroke_elem])
        else:
            legacy_w = reader.take_value('width')
            stroke = Stroke(width=float(legacy_w)) if legacy_w is not None else Stroke()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            points=points,
            layer=layer,
            stroke=stroke,
            fill=fill,
            uuid=uuid,
            _raw_sexp=sexp,
            pts_segments=segments,
            layers=layers_list,
            start_shape=start_shape,
            end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
        )

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of this polygon.."""
        from .kicad_geometry import BoundingBox

        width = self.stroke.width if self.stroke else 0.12
        hw = width / 2

        bbox = BoundingBox()
        for x, y in self.points:
            bbox.expand((x - hw, y - hw))
            bbox.expand((x + hw, y + hw))

        return bbox

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> List[str]:
        """Render this polygon to SVG elements.."""
        from .kicad_geometry import SvgRenderContext

        if ctx is None:
            ctx = SvgRenderContext()

        if not ctx.layer_visible(self.layer):
            return []

        if not self.points:
            return []

        width = self.stroke.width if self.stroke else 0.12

        # Build path
        first_pt = self.points[0]
        path_d = f"M {ctx.fmt(first_pt[0] + ctx.offset_x)},{ctx.fmt(first_pt[1] + ctx.offset_y)}\n"
        for x, y in self.points[1:]:
            path_d += f"{ctx.fmt(x + ctx.offset_x)},{ctx.fmt(y + ctx.offset_y)}\n"
        path_d += "Z"

        if self.is_filled:
            return [
                f'<path d="{path_d}" '
                f'style="fill:{ctx.fill}; fill-opacity:1.0; stroke:none; fill-rule:evenodd;" />'
            ]
        else:
            return [
                f'<path d="{path_d}" '
                f'style="fill:none; stroke:{ctx.stroke}; stroke-width:{ctx.fmt(width)}; '
                f'stroke-linecap:round; stroke-linejoin:round;" />'
            ]

    def to_sexp(self) -> list:
        pts = ['pts'] + (list(self.pts_segments) if self.pts_segments else [['xy', p[0], p[1]] for p in self.points])
        layer_elem = (
            ['layers'] + [QuotedString(l) for l in self.layers]
            if self.layers
            else ['layer', QuotedString(self.layer)]
        )
        result = ['fp_poly', pts,
                  self.stroke.to_sexp(),
                  ['fill', self.fill.value]]
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(layer_elem)
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        return result

    @property
    def is_filled(self) -> bool:
        """Check if polygon is filled."""
        return self.fill in (FillType.SOLID, FillType.YES)

    def _to_poly(self, error: float = 0.005) -> 'PolygonSet':
        """Convert fp_poly to a PolygonSet."""
        from .kicad_pcb_polygon_ops import PolygonSet

        if not self.points:
            return PolygonSet()

        if self.is_filled:
            # Filled polygon - use points directly
            return PolygonSet(outlines=[list(self.points)])
        else:
            # Unfilled polygon - stroke outline only
            # For now, just return the outline
            return PolygonSet(outlines=[list(self.points)])
