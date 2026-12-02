"""KiCad schematic top-level graphic shapes (polyline / rectangle / arc / circle / bezier).

KiCad emits these via ``SCH_IO_KICAD_SEXPR::saveShape`` for ``SCH_SHAPE``
items in ``eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:1332``,
which dispatches to ``formatPoly`` / ``formatRect`` / ``formatArc`` /
``formatCircle`` / ``formatBezier`` in
``eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr_common.cpp``.

The schematic-level wire format is the same as the lib-symbol form
emitted by ``sch_io_kicad_sexpr_lib_cache.cpp``, except:

* ``aIsPrivate`` is always ``false`` at sch-level (no ``private`` token).
* ``aInvertY`` is ``false`` at sch-level (Y axis is not flipped).
* ``aLocked`` may be ``true`` (sch-level shapes can be locked).
* ``uuid`` is wrapped via ``OUTPUTFORMATTER::Quotew``, so we emit it as
  a ``QuotedString``.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import find_all_elements
from .kicad_line_ending import LineEnding, append_line_endings, take_line_endings
from .kicad_primitives import Stroke
from .kicad_sym_rectangle import SymFill


@dataclass
class SchPolyline:
    """Top-level (notes-layer) polyline drawn on a schematic sheet."""

    points: List[Tuple[float, float]] = field(default_factory=list)
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    uuid: str = ""
    locked: bool = False
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchPolyline':
        reader = SexpReader(sexp, start_index=1)
        pts_elem = reader.take_last('pts')
        points: List[Tuple[float, float]] = []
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
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        return cls(
            points=points, stroke=stroke, fill=fill,
            uuid=uuid, locked=locked,
            start_shape=start_shape, end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ['polyline']
        result.append(['pts'] + [['xy', p[0], p[1]] for p in self.points])
        result.append(self.stroke.to_sexp())
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.locked:
            result.append(['locked', 'yes'])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchRectangle:
    """Top-level rectangle drawn on a schematic sheet."""

    start_x: float = 0.0
    start_y: float = 0.0
    end_x: float = 0.0
    end_y: float = 0.0
    radius: Optional[float] = None
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    uuid: str = ""
    locked: bool = False
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchRectangle':
        reader = SexpReader(sexp, start_index=1)
        start_elem = reader.take_last('start')
        end_elem = reader.take_last('end')

        start_x = float(start_elem[1]) if start_elem and len(start_elem) > 1 else 0.0
        start_y = float(start_elem[2]) if start_elem and len(start_elem) > 2 else 0.0
        end_x = float(end_elem[1]) if end_elem and len(end_elem) > 1 else 0.0
        end_y = float(end_elem[2]) if end_elem and len(end_elem) > 2 else 0.0

        radius_elem = reader.take_last('radius')
        radius: Optional[float] = None
        if radius_elem and len(radius_elem) > 1:
            radius = float(radius_elem[1])

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['rectangle', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['rectangle', fill_elem]) if fill_elem is not None else SymFill()
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        return cls(
            start_x=start_x, start_y=start_y,
            end_x=end_x, end_y=end_y,
            radius=radius,
            stroke=stroke, fill=fill,
            uuid=uuid, locked=locked,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ['rectangle']
        result.append(['start', self.start_x, self.start_y])
        result.append(['end', self.end_x, self.end_y])
        if self.radius is not None and self.radius > 0:
            result.append(['radius', self.radius])
        result.append(self.stroke.to_sexp())
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.locked:
            result.append(['locked', 'yes'])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchArc:
    """Top-level arc drawn on a schematic sheet."""

    start_x: float = 0.0
    start_y: float = 0.0
    mid_x: float = 0.0
    mid_y: float = 0.0
    end_x: float = 0.0
    end_y: float = 0.0
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    uuid: str = ""
    locked: bool = False
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchArc':
        reader = SexpReader(sexp, start_index=1)
        start = reader.take_last('start')
        mid = reader.take_last('mid')
        end = reader.take_last('end')

        sx = float(start[1]) if start and len(start) > 1 else 0.0
        sy = float(start[2]) if start and len(start) > 2 else 0.0
        mx = float(mid[1]) if mid and len(mid) > 1 else 0.0
        my = float(mid[2]) if mid and len(mid) > 2 else 0.0
        ex = float(end[1]) if end and len(end) > 1 else 0.0
        ey = float(end[2]) if end and len(end) > 2 else 0.0

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['arc', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['arc', fill_elem]) if fill_elem is not None else SymFill()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        return cls(
            start_x=sx, start_y=sy,
            mid_x=mx, mid_y=my,
            end_x=ex, end_y=ey,
            stroke=stroke, fill=fill,
            uuid=uuid, locked=locked,
            start_shape=start_shape, end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ['arc']
        result.append(['start', self.start_x, self.start_y])
        result.append(['mid', self.mid_x, self.mid_y])
        result.append(['end', self.end_x, self.end_y])
        result.append(self.stroke.to_sexp())
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.locked:
            result.append(['locked', 'yes'])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchCircle:
    """Top-level circle drawn on a schematic sheet."""

    center_x: float = 0.0
    center_y: float = 0.0
    radius: float = 0.0
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    uuid: str = ""
    locked: bool = False
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchCircle':
        reader = SexpReader(sexp, start_index=1)
        center = reader.take_last('center')
        cx = float(center[1]) if center and len(center) > 1 else 0.0
        cy = float(center[2]) if center and len(center) > 2 else 0.0

        radius_elem = reader.take_last('radius')
        radius = float(radius_elem[1]) if radius_elem and len(radius_elem) > 1 else 0.0

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['circle', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['circle', fill_elem]) if fill_elem is not None else SymFill()
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        return cls(
            center_x=cx, center_y=cy,
            radius=radius,
            stroke=stroke, fill=fill,
            uuid=uuid, locked=locked,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ['circle']
        result.append(['center', self.center_x, self.center_y])
        result.append(['radius', self.radius])
        result.append(self.stroke.to_sexp())
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.locked:
            result.append(['locked', 'yes'])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchBezier:
    """Top-level cubic Bezier drawn on a schematic sheet."""

    points: List[Tuple[float, float]] = field(default_factory=list)
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    uuid: str = ""
    locked: bool = False
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchBezier':
        reader = SexpReader(sexp, start_index=1)
        pts_elem = reader.take_last('pts')
        points: List[Tuple[float, float]] = []
        if pts_elem:
            for xy in find_all_elements(pts_elem, 'xy'):
                if len(xy) >= 3:
                    points.append((float(xy[1]), float(xy[2])))

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['bezier', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['bezier', fill_elem]) if fill_elem is not None else SymFill()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        return cls(
            points=points, stroke=stroke, fill=fill,
            uuid=uuid, locked=locked,
            start_shape=start_shape, end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ['bezier']
        result.append(['pts'] + [['xy', p[0], p[1]] for p in self.points])
        result.append(self.stroke.to_sexp())
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.locked:
            result.append(['locked', 'yes'])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchEllipse:
    """KiCad v11 (20260508) top-level ellipse drawn on a schematic sheet."""

    center_x: float = 0.0
    center_y: float = 0.0
    major_radius: float = 0.0
    minor_radius: float = 0.0
    rotation_angle: float = 0.0
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    uuid: str = ""
    locked: bool = False
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchEllipse':
        reader = SexpReader(sexp, start_index=1)
        center = reader.take_last('center')
        cx = float(center[1]) if center and len(center) > 2 else 0.0
        cy = float(center[2]) if center and len(center) > 2 else 0.0
        major = float(reader.take_value('major_radius', 0.0))
        minor = float(reader.take_value('minor_radius', 0.0))
        rot = float(reader.take_value('rotation_angle', 0.0))
        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['ellipse', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['ellipse', fill_elem]) if fill_elem is not None else SymFill()
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False
        return cls(
            center_x=cx,
            center_y=cy,
            major_radius=major,
            minor_radius=minor,
            rotation_angle=rot,
            stroke=stroke,
            fill=fill,
            uuid=uuid,
            locked=locked,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = [
            'ellipse',
            ['center', self.center_x, self.center_y],
            ['major_radius', self.major_radius],
            ['minor_radius', self.minor_radius],
            ['rotation_angle', self.rotation_angle],
            self.stroke.to_sexp(),
            self.fill.to_sexp(),
        ]
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.locked:
            result.append(['locked', 'yes'])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchEllipseArc:
    """KiCad v11 (20260508 / 20261130) top-level elliptical arc drawn on a schematic sheet."""

    center_x: float = 0.0
    center_y: float = 0.0
    major_radius: float = 0.0
    minor_radius: float = 0.0
    rotation_angle: float = 0.0
    start_angle: float = 0.0
    end_angle: float = 90.0
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    uuid: str = ""
    locked: bool = False
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchEllipseArc':
        reader = SexpReader(sexp, start_index=1)
        center = reader.take_last('center')
        cx = float(center[1]) if center and len(center) > 2 else 0.0
        cy = float(center[2]) if center and len(center) > 2 else 0.0
        major = float(reader.take_value('major_radius', 0.0))
        minor = float(reader.take_value('minor_radius', 0.0))
        rot = float(reader.take_value('rotation_angle', 0.0))
        s_ang = float(reader.take_value('start_angle', 0.0))
        e_ang = float(reader.take_value('end_angle', 90.0))
        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['ellipse_arc', stroke_elem]) if stroke_elem is not None else Stroke()
        start_shape_elem = reader.take_last('start_shape')
        end_shape_elem = reader.take_last('end_shape')
        start_shape = LineEnding.from_sexp(start_shape_elem) if start_shape_elem is not None else None
        end_shape = LineEnding.from_sexp(end_shape_elem) if end_shape_elem is not None else None
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['ellipse_arc', fill_elem]) if fill_elem is not None else SymFill()
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False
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
            uuid=uuid,
            locked=locked,
            start_shape=start_shape,
            end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = [
            'ellipse_arc',
            ['center', self.center_x, self.center_y],
            ['major_radius', self.major_radius],
            ['minor_radius', self.minor_radius],
            ['rotation_angle', self.rotation_angle],
            ['start_angle', self.start_angle],
            ['end_angle', self.end_angle],
            self.stroke.to_sexp(),
        ]
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(self.fill.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.locked:
            result.append(['locked', 'yes'])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


__all__ = ['SchPolyline', 'SchRectangle', 'SchArc', 'SchCircle', 'SchBezier', 'SchEllipse', 'SchEllipseArc']
