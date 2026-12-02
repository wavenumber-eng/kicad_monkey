"""KiCad v11 (20260508) Footprint Ellipse and Elliptical Arc Elements."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, TYPE_CHECKING

from .kicad_base import FRONT_SILKSCREEN_LAYER, FillType, unquote_string
from .kicad_ellipse_math import ellipse_bounds_mm
from .kicad_line_ending import LineEnding, append_line_endings, parse_line_endings
from .kicad_primitives import Stroke
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_sexpr import QuotedString

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox


@dataclass
class FpEllipse:
    """KiCad v11 footprint ellipse element: ``(fp_ellipse ...)``."""

    center_x: float
    center_y: float
    major_radius: float
    minor_radius: float
    rotation_angle: float = 0.0
    layer: str = FRONT_SILKSCREEN_LAYER
    stroke: Stroke = field(default_factory=Stroke)
    fill: FillType = FillType.NO
    locked: bool = False
    uuid: Optional[str] = None
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @property
    def is_filled(self) -> bool:
        return self.fill in (FillType.SOLID, FillType.YES)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'FpEllipse':
        reader = SexpReader(sexp)
        center = reader.take_last('center')
        major = float(reader.take_value('major_radius', 0.0))
        minor = float(reader.take_value('minor_radius', 0.0))
        rot = float(reader.take_value('rotation_angle', 0.0))
        fill_val = reader.take_value('fill', 'no')
        try:
            fill = FillType(fill_val) if isinstance(fill_val, str) else FillType.NO
        except ValueError:
            fill = FillType.NO
        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['fp_ellipse', stroke_elem]) if stroke_elem is not None else Stroke()
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        return cls(
            center_x=float(center[1]) if center and len(center) > 2 else 0.0,
            center_y=float(center[2]) if center and len(center) > 2 else 0.0,
            major_radius=major,
            minor_radius=minor,
            rotation_angle=rot,
            layer=unquote_string(reader.take_value('layer', FRONT_SILKSCREEN_LAYER)),
            stroke=stroke,
            fill=fill,
            locked=locked,
            uuid=uuid,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def get_bounds(self) -> 'BoundingBox':
        from .kicad_geometry import BoundingBox

        sw = self.stroke.width if self.stroke else 0.12
        mn_x, mn_y, mx_x, mx_y = ellipse_bounds_mm(
            self.center_x, self.center_y, self.major_radius, self.minor_radius, self.rotation_angle, stroke_width=sw
        )
        return BoundingBox(min_x=mn_x, min_y=mn_y, max_x=mx_x, max_y=mx_y)

    def to_sexp(self) -> list:
        result: list = [
            'fp_ellipse',
            ['center', self.center_x, self.center_y],
            ['major_radius', self.major_radius],
            ['minor_radius', self.minor_radius],
            ['rotation_angle', self.rotation_angle],
            self.stroke.to_sexp(),
        ]
        if self.fill != FillType.NO:
            result.append(['fill', self.fill.value])
        else:
            result.append(['fill', 'no'])
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['layer', QuotedString(self.layer)])
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class FpEllipseArc:
    """KiCad v11 footprint elliptical arc element: ``(fp_ellipse_arc ...)``."""

    center_x: float
    center_y: float
    major_radius: float
    minor_radius: float
    rotation_angle: float = 0.0
    start_angle: float = 0.0
    end_angle: float = 90.0
    layer: str = FRONT_SILKSCREEN_LAYER
    stroke: Stroke = field(default_factory=Stroke)
    locked: bool = False
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    uuid: Optional[str] = None
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'FpEllipseArc':
        reader = SexpReader(sexp)
        center = reader.take_last('center')
        major = float(reader.take_value('major_radius', 0.0))
        minor = float(reader.take_value('minor_radius', 0.0))
        rot = float(reader.take_value('rotation_angle', 0.0))
        s_ang = float(reader.take_value('start_angle', 0.0))
        e_ang = float(reader.take_value('end_angle', 90.0))
        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['fp_ellipse_arc', stroke_elem]) if stroke_elem is not None else Stroke()
        start_elem = reader.take_last('start_shape')
        end_elem = reader.take_last('end_shape')
        start_shape = LineEnding.from_sexp(start_elem) if start_elem is not None else None
        end_shape = LineEnding.from_sexp(end_elem) if end_elem is not None else None
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        return cls(
            center_x=float(center[1]) if center and len(center) > 2 else 0.0,
            center_y=float(center[2]) if center and len(center) > 2 else 0.0,
            major_radius=major,
            minor_radius=minor,
            rotation_angle=rot,
            start_angle=s_ang,
            end_angle=e_ang,
            layer=unquote_string(reader.take_value('layer', FRONT_SILKSCREEN_LAYER)),
            stroke=stroke,
            locked=locked,
            start_shape=start_shape,
            end_shape=end_shape,
            uuid=uuid,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def get_bounds(self) -> 'BoundingBox':
        from .kicad_geometry import BoundingBox

        sw = self.stroke.width if self.stroke else 0.12
        mn_x, mn_y, mx_x, mx_y = ellipse_bounds_mm(
            self.center_x,
            self.center_y,
            self.major_radius,
            self.minor_radius,
            self.rotation_angle,
            self.start_angle,
            self.end_angle,
            stroke_width=sw,
        )
        return BoundingBox(min_x=mn_x, min_y=mn_y, max_x=mx_x, max_y=mx_y)

    def to_sexp(self) -> list:
        result: list = [
            'fp_ellipse_arc',
            ['center', self.center_x, self.center_y],
            ['major_radius', self.major_radius],
            ['minor_radius', self.minor_radius],
            ['rotation_angle', self.rotation_angle],
            ['start_angle', self.start_angle],
            ['end_angle', self.end_angle],
            self.stroke.to_sexp(),
        ]
        append_line_endings(result, self.start_shape, self.end_shape)
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['layer', QuotedString(self.layer)])
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


__all__ = ['FpEllipse', 'FpEllipseArc']
