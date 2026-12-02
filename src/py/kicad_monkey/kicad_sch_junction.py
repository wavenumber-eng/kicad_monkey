"""
KiCad Schematic Junction

Junction (connection dot) elements in schematic documents.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties


@dataclass
class SchJunction:
    """Junction (connection dot) at a wire intersection."""
    at_x: float = 0.0
    at_y: float = 0.0
    diameter: float = 0.0  # 0 = default size
    color: Optional[Tuple[int, int, int, float]] = None
    uuid: str = ""

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchJunction':
        """Parse from (junction (at X Y) (diameter D) (color R G B A) (uuid "..."))."""
        reader = SexpReader(sexp, start_index=1)
        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0

        diameter = float(reader.take_value('diameter', 0.0))

        color = None
        color_elem = reader.take_last('color')
        if color_elem and len(color_elem) >= 5:
            color = (
                int(color_elem[1]),
                int(color_elem[2]),
                int(color_elem[3]),
                float(color_elem[4])
            )

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            at_x=at_x, at_y=at_y,
            diameter=diameter, color=color,
            uuid=uuid,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['junction', ['at', self.at_x, self.at_y]]
        result.append(['diameter', self.diameter])

        if self.color:
            result.append(['color', self.color[0], self.color[1], self.color[2], self.color[3]])
        else:
            result.append(['color', 0, 0, 0, 0])

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result
