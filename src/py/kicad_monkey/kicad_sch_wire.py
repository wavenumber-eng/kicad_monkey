"""
KiCad Schematic Wire, Bus, and Bus Entry Elements

Wire connectivity elements in schematic documents.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

from .kicad_sexpr import QuotedString, SexpList
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import find_all_elements, unquote_string
from .kicad_line_ending import LineEnding, append_line_endings, take_line_endings
from .kicad_primitives import Stroke


@dataclass
class SchWire:
    """Wire connecting two points in a schematic."""
    points: List[Tuple[float, float]] = field(default_factory=list)
    stroke: Stroke = field(default_factory=Stroke)
    uuid: str = ""
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchWire':
        """Parse from (wire (pts ...) (stroke ...) (uuid "..."))."""
        reader = SexpReader(sexp, start_index=1)
        points = []
        pts_elem = reader.take_last('pts')
        if pts_elem:
            for xy in find_all_elements(pts_elem, 'xy'):
                if len(xy) >= 3:
                    points.append((float(xy[1]), float(xy[2])))

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['wire', stroke_elem]) if stroke_elem is not None else Stroke()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            points=points, stroke=stroke, uuid=uuid,
            start_shape=start_shape, end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        pts: SexpList = ['pts']
        for x, y in self.points:
            pts.append(['xy', x, y])

        result = ['wire', pts, self.stroke.to_sexp()]
        append_line_endings(result, self.start_shape, self.end_shape)
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    @property
    def start(self) -> Tuple[float, float]:
        """Get start point of wire."""
        return self.points[0] if self.points else (0.0, 0.0)

    @property
    def end(self) -> Tuple[float, float]:
        """Get end point of wire."""
        return self.points[-1] if self.points else (0.0, 0.0)


@dataclass
class SchBus:
    """Bus connecting two points in a schematic."""
    points: List[Tuple[float, float]] = field(default_factory=list)
    stroke: Stroke = field(default_factory=Stroke)
    uuid: str = ""
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchBus':
        """Parse from (bus (pts ...) (stroke ...) (uuid "..."))."""
        reader = SexpReader(sexp, start_index=1)
        points = []
        pts_elem = reader.take_last('pts')
        if pts_elem:
            for xy in find_all_elements(pts_elem, 'xy'):
                if len(xy) >= 3:
                    points.append((float(xy[1]), float(xy[2])))

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['bus', stroke_elem]) if stroke_elem is not None else Stroke()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            points=points, stroke=stroke, uuid=uuid,
            start_shape=start_shape, end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        pts: SexpList = ['pts']
        for x, y in self.points:
            pts.append(['xy', x, y])

        result = ['bus', pts, self.stroke.to_sexp()]
        append_line_endings(result, self.start_shape, self.end_shape)
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchBusEntry:
    """Bus entry connecting a wire to a bus."""
    at_x: float = 0.0
    at_y: float = 0.0
    size_x: float = 2.54
    size_y: float = 2.54
    stroke: Stroke = field(default_factory=Stroke)
    uuid: str = ""

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchBusEntry':
        """Parse from (bus_entry (at X Y) (size W H) ...)."""
        reader = SexpReader(sexp, start_index=1)
        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0

        size_elem = reader.take_last('size')
        size_x = float(size_elem[1]) if size_elem and len(size_elem) > 1 else 2.54
        size_y = float(size_elem[2]) if size_elem and len(size_elem) > 2 else 2.54

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['bus_entry', stroke_elem]) if stroke_elem is not None else Stroke()
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            at_x=at_x, at_y=at_y,
            size_x=size_x, size_y=size_y,
            stroke=stroke, uuid=uuid,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = [
            'bus_entry',
            ['at', self.at_x, self.at_y],
            ['size', self.size_x, self.size_y],
            self.stroke.to_sexp()
        ]
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchBusAlias:
    """Bus alias definition."""
    name: str = ""
    members: List[str] = field(default_factory=list)

    _has_members: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchBusAlias':
        """Parse from (bus_alias "name" (members ...))."""
        name = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        members = []
        members_elem = reader.take_last('members')
        has_members = members_elem is not None
        if members_elem:
            for member in members_elem[1:]:
                members.append(unquote_string(member))

        return cls(
            name=name, members=members,
            _has_members=has_members,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['bus_alias', QuotedString(self.name)]
        if self.members or self._has_members:
            members_elem = ['members']
            for member in self.members:
                members_elem.append(QuotedString(member))
            result.append(members_elem)
        append_unclaimed(result, self._unknown_sexp)
        return result
