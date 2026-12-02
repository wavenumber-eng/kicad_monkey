"""KiCad schematic top-level (text_box ...) annotation.

KiCad emits this via ``SCH_IO_KICAD_SEXPR::saveTextBox`` for
``SCH_TEXTBOX_T`` items in
``eeschema/sch_io/kicad_sexpr/sch_io_kicad_sexpr.cpp:1508``. The wire
format is::

    (text_box "string"
        (exclude_from_sim yes/no)
        (at X Y angle) (size W H) (margins L T R B)
        (stroke ...)
        (fill ...)
        (effects ...)
        (uuid "...")
        [(locked yes)]
    )

This is the schematic-level form; the lib-symbol equivalent is
``SymTextBox`` and lacks ``exclude_from_sim`` / ``margins`` / ``locked``.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, List, Optional, Tuple

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import unquote_string
from .kicad_primitives import Effects, Stroke
from .kicad_sym_rectangle import SymFill

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox


@dataclass
class SchTextBox:
    """Top-level rectangular text box on a schematic sheet."""

    text: str = ""
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    size_x: float = 0.0
    size_y: float = 0.0
    margins: Optional[Tuple[float, float, float, float]] = None
    exclude_from_sim: bool = False
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    effects: Optional[Effects] = None
    uuid: str = ""
    locked: bool = False

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchTextBox':
        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        efs_present, efs_val, _ = reader.take_flag('exclude_from_sim')
        exclude_from_sim = bool(efs_val) if efs_present else False

        at_elem = reader.take_last('at')
        if at_elem:
            x = float(at_elem[1]) if len(at_elem) > 1 else 0.0
            y = float(at_elem[2]) if len(at_elem) > 2 else 0.0
            angle = float(at_elem[3]) if len(at_elem) > 3 else 0.0
        else:
            x, y, angle = 0.0, 0.0, 0.0

        size_elem = reader.take_last('size')
        size_x = float(size_elem[1]) if size_elem and len(size_elem) > 1 else 0.0
        size_y = float(size_elem[2]) if size_elem and len(size_elem) > 2 else 0.0

        margins_elem = reader.take_last('margins')
        margins: Optional[Tuple[float, float, float, float]] = None
        if margins_elem and len(margins_elem) >= 5:
            margins = (
                float(margins_elem[1]),
                float(margins_elem[2]),
                float(margins_elem[3]),
                float(margins_elem[4]),
            )

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['text_box', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['text_box', fill_elem]) if fill_elem is not None else SymFill()

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['text_box', effects_elem]) if effects_elem is not None else None

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        return cls(
            text=text,
            at_x=x, at_y=y, at_angle=angle,
            size_x=size_x, size_y=size_y,
            margins=margins,
            exclude_from_sim=exclude_from_sim,
            stroke=stroke, fill=fill,
            effects=effects,
            uuid=uuid,
            locked=locked,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ['text_box', QuotedString(self.text)]

        result.append(['exclude_from_sim', 'yes' if self.exclude_from_sim else 'no'])

        result.append(['at', self.at_x, self.at_y, self.at_angle])
        result.append(['size', self.size_x, self.size_y])
        if self.margins is not None:
            result.append(['margins', self.margins[0], self.margins[1],
                           self.margins[2], self.margins[3]])

        result.append(self.stroke.to_sexp())
        result.append(self.fill.to_sexp())

        if self.effects:
            result.append(self.effects.to_sexp())

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        if self.locked:
            result.append(['locked', 'yes'])

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        from .kicad_geometry import BoundingBox
        bbox = BoundingBox()
        bbox.expand((self.at_x, self.at_y))
        bbox.expand((self.at_x + self.size_x, self.at_y + self.size_y))
        return bbox


__all__ = ['SchTextBox']
