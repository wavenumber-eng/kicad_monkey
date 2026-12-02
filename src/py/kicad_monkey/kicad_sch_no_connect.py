"""
KiCad Schematic No Connect

No-connect markers for pins that are intentionally left unconnected.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties


@dataclass
class SchNoConnect:
    """No-connect marker at a pin location."""
    at_x: float = 0.0
    at_y: float = 0.0
    uuid: str = ""

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchNoConnect':
        """Parse from (no_connect (at X Y) (uuid "..."))."""
        reader = SexpReader(sexp, start_index=1)
        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            at_x=at_x, at_y=at_y, uuid=uuid,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['no_connect', ['at', self.at_x, self.at_y]]
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result
