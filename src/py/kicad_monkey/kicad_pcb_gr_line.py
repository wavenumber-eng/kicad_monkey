"""
GrLine - Graphical line segment element (gr_line)

Represents a line segment with stroke width, typically used for board outlines,
silkscreen graphics, and other layer-based graphics.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, List, Optional

from .kicad_base import (
    EDGE_CUTS_LAYER,
    ToPolyMixin,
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
class GrLine(ToPolyMixin):
    """
    Graphical line element (gr_line).

    A line segment defined by start and end points with a stroke width.
    The polygon representation is a capsule (stadium) shape.
    """
    start_x: float
    start_y: float
    end_x: float
    end_y: float
    angle: float = 0.0
    layer: str = EDGE_CUTS_LAYER
    stroke: Stroke = field(default_factory=Stroke)
    uuid: Optional[str] = None
    locked: bool = field(default=False, kw_only=True)
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'GrLine':
        """Parse from s-expression."""
        from .kicad_graphic_source import _graphic_locked

        locked = _graphic_locked(sexp)
        reader = SexpReader(sexp)
        reader.take_flag('locked')
        start = reader.take_last('start')
        end = reader.take_last('end')

        start_x = float(start[1]) if start else 0.0
        start_y = float(start[2]) if start else 0.0
        end_x = float(end[1]) if end else 0.0
        end_y = float(end[2]) if end else 0.0

        angle = float(reader.take_value('angle', 0.0))
        layer = unquote_string(reader.take_value('layer', EDGE_CUTS_LAYER))

        # Parse stroke (preserving stroke.color and unknown children)
        stroke_elem = reader.take_last('stroke')
        if stroke_elem is not None:
            stroke = Stroke.from_sexp(['gr_line', stroke_elem])
        else:
            width = float(reader.take_value('width', 0.0))
            stroke = Stroke(width=width)

        start_shape_elem = reader.take_last('start_shape')
        end_shape_elem = reader.take_last('end_shape')
        start_shape = LineEnding.from_sexp(start_shape_elem) if start_shape_elem is not None else None
        end_shape = LineEnding.from_sexp(end_shape_elem) if end_shape_elem is not None else None
        if start_shape is not None and not start_shape.is_active:
            start_shape = None
        if end_shape is not None and not end_shape.is_active:
            end_shape = None

        uuid = preserve_uuid(reader.take_value('uuid'))

        return cls(
            start_x=start_x, start_y=start_y,
            end_x=end_x, end_y=end_y,
            angle=angle,
            layer=layer,
            stroke=stroke,
            uuid=uuid,
            locked=locked,
            start_shape=start_shape,
            end_shape=end_shape,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to s-expression."""
        result = ['gr_line',
                  ['start', self.start_x, self.start_y],
                  ['end', self.end_x, self.end_y]]
        if self.angle != 0:
            result.append(['angle', self.angle])
        result.append(self.stroke.to_sexp())
        append_line_endings(result, self.start_shape, self.end_shape)
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['layer', QuotedString(self.layer)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        if self.uuid is not None:
            result.append(['uuid', QuotedString(self.uuid)])
        return result

    def _to_poly(self, error: float = DEFAULT_ERROR_MM) -> PolygonSet:
        """
        Convert line to polygon (capsule/stadium shape).

        The line is converted to an oval shape with semicircular ends.
        """
        width = self.stroke.width
        if width <= 0:
            # Zero-width line - no polygon
            return PolygonSet()

        start = (self.start_x, self.start_y)
        end = (self.end_x, self.end_y)

        contour = oval_to_polygon(start, end, width, error)
        return PolygonSet(outlines=[contour])

    def get_bounds(self) -> "BoundingBox":
        """Return KiCad-style source geometry bounds."""
        from .kicad_pcb_shape_bounds import segment_bounds

        return segment_bounds(self.start, self.end, self.stroke.width)

    @property
    def start(self) -> tuple[float, float]:
        """Get start point as tuple."""
        return (self.start_x, self.start_y)

    @property
    def end(self) -> tuple[float, float]:
        """Get end point as tuple."""
        return (self.end_x, self.end_y)

    @property
    def width(self) -> float:
        """Get stroke width."""
        return self.stroke.width
