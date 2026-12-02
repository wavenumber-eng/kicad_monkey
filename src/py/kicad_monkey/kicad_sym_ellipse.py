"""KiCad v11 (20260508 / 20261130) Ellipse and Elliptical Arc graphic elements in a symbol."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, TYPE_CHECKING

from .kicad_ellipse_math import ellipse_bounds_mm
from .kicad_line_ending import LineEnding, append_line_endings, parse_line_endings
from .kicad_primitives import Stroke
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_sexpr import SexpList
from .kicad_sym_rectangle import SymFill

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox


@dataclass
class SymEllipse:
    """KiCad v11 ellipse graphic element in a symbol: ``(ellipse ...)``."""

    center_x: float
    center_y: float
    major_radius: float
    minor_radius: float
    rotation_angle: float = 0.0
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    private: bool = False
    uuid: Optional[str] = None
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SymEllipse':
        reader = SexpReader(sexp, start_index=1)
        private = reader.take_bare_atom('private')
        center_elem = reader.take_last('center')
        cx = float(center_elem[1]) if center_elem and len(center_elem) > 2 else 0.0
        cy = float(center_elem[2]) if center_elem and len(center_elem) > 2 else 0.0
        major = float(reader.take_value('major_radius', 0.0))
        minor = float(reader.take_value('minor_radius', 0.0))
        rot = float(reader.take_value('rotation_angle', 0.0))
        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['ellipse', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['ellipse', fill_elem]) if fill_elem is not None else SymFill()
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        return cls(
            center_x=cx,
            center_y=cy,
            major_radius=major,
            minor_radius=minor,
            rotation_angle=rot,
            stroke=stroke,
            fill=fill,
            private=private,
            uuid=uuid or None,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: SexpList = ['ellipse']
        if self.private:
            result.append('private')
        result.append(['center', self.center_x, self.center_y])
        result.append(['major_radius', self.major_radius])
        result.append(['minor_radius', self.minor_radius])
        result.append(['rotation_angle', self.rotation_angle])
        result.append(self.stroke.to_sexp())
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', self.uuid or ''])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        from .kicad_geometry import BoundingBox

        # Symbol Y is up, bounds of ellipse in symbol coords: mirror Y around center_y -> -rot_deg
        mn_x, mn_y, mx_x, mx_y = ellipse_bounds_mm(
            self.center_x, self.center_y, self.major_radius, self.minor_radius, -self.rotation_angle
        )
        return BoundingBox(min_x=mn_x, min_y=mn_y, max_x=mx_x, max_y=mx_y)


@dataclass
class SymEllipseArc:
    """KiCad v11 elliptical arc graphic element in a symbol: ``(ellipse_arc ...)``."""

    center_x: float
    center_y: float
    major_radius: float
    minor_radius: float
    rotation_angle: float = 0.0
    start_angle: float = 0.0
    end_angle: float = 90.0
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    private: bool = False
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    uuid: Optional[str] = None
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SymEllipseArc':
        reader = SexpReader(sexp, start_index=1)
        private = reader.take_bare_atom('private')
        center_elem = reader.take_last('center')
        cx = float(center_elem[1]) if center_elem and len(center_elem) > 2 else 0.0
        cy = float(center_elem[2]) if center_elem and len(center_elem) > 2 else 0.0
        major = float(reader.take_value('major_radius', 0.0))
        minor = float(reader.take_value('minor_radius', 0.0))
        rot = float(reader.take_value('rotation_angle', 0.0))
        s_ang = float(reader.take_value('start_angle', 0.0))
        e_ang = float(reader.take_value('end_angle', 90.0))
        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['ellipse_arc', stroke_elem]) if stroke_elem is not None else Stroke()
        start_elem = reader.take_last('start_shape')
        end_elem = reader.take_last('end_shape')
        start_shape = LineEnding.from_sexp(start_elem) if start_elem is not None else None
        end_shape = LineEnding.from_sexp(end_elem) if end_elem is not None else None
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['ellipse_arc', fill_elem]) if fill_elem is not None else SymFill()
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        return cls(
            center_x=cx,
            center_y=cy,
            major_radius=major,
            minor_radius=minor,
            rotation_angle=rot,
            start_angle=s_ang,
            end_angle=e_ang,
            stroke=stroke,
            fill=fill,
            private=private,
            start_shape=start_shape,
            end_shape=end_shape,
            uuid=uuid or None,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: SexpList = ['ellipse_arc']
        if self.private:
            result.append('private')
        result.append(['center', self.center_x, self.center_y])
        result.append(['major_radius', self.major_radius])
        result.append(['minor_radius', self.minor_radius])
        result.append(['rotation_angle', self.rotation_angle])
        result.append(['start_angle', self.start_angle])
        result.append(['end_angle', self.end_angle])
        result.append(self.stroke.to_sexp())
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', self.uuid or ''])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        from .kicad_geometry import BoundingBox

        # Convert Y-down sampled ellipse around (cx, -cy) back to Y-up symbol coords
        mn_x, mn_y_down, mx_x, mx_y_down = ellipse_bounds_mm(
            self.center_x,
            -self.center_y,
            self.major_radius,
            self.minor_radius,
            self.rotation_angle,
            self.start_angle,
            self.end_angle,
        )
        return BoundingBox(min_x=mn_x, min_y=-mx_y_down, max_x=mx_x, max_y=-mn_y_down)


__all__ = ['SymEllipse', 'SymEllipseArc']
