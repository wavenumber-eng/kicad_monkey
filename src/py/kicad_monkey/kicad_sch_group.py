"""KiCad schematic top-level (group ...) annotation.

KiCad emits this via ``SCH_IO_KICAD_SEXPR::saveGroup`` for
``SCH_GROUP_T`` items in
``eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:1656``. The wire
format is::

    (group "name"
        (uuid "...")
        [(locked yes)]
        [(lib_id "Lib:DesignBlock")]
        (members "uuid1" "uuid2" ...)
    )

Empty groups are not emitted at all (``saveGroup`` early-returns when
``GetItems().empty()`` per line 1659), so we never have to round-trip
a member-less group.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import unquote_string


@dataclass
class SchGroup:
    """Top-level grouping annotation on a schematic sheet."""

    name: str = ""
    uuid: str = ""
    locked: bool = False
    lib_id: Optional[str] = None
    members: List[str] = field(default_factory=list)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchGroup':
        name = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        lib_id_elem = reader.take_last('lib_id')
        lib_id = unquote_string(lib_id_elem[1]) if lib_id_elem and len(lib_id_elem) > 1 else None

        members: List[str] = []
        members_elem = reader.take_last('members')
        if members_elem:
            for tok in members_elem[1:]:
                members.append(unquote_string(tok) if isinstance(tok, str) else str(tok))

        return cls(
            name=name, uuid=uuid, locked=locked,
            lib_id=lib_id, members=members,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ['group', QuotedString(self.name)]
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.locked:
            result.append(['locked', 'yes'])
        if self.lib_id is not None:
            result.append(['lib_id', QuotedString(self.lib_id)])
        members_elem: list = ['members']
        for m in self.members:
            members_elem.append(QuotedString(m))
        result.append(members_elem)
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


__all__ = ['SchGroup']
