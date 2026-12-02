"""KiCad schematic ``(table ...)`` and ``(table_cell ...)`` models."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

from .kicad_base import unquote_string
from .kicad_primitives import Effects, Stroke
from .kicad_sexp_preserve import (
    SexpReader,
    append_custom_properties,
    append_unclaimed,
    parse_uuid_field,
    take_custom_properties,
)
from .kicad_sexpr import QuotedString
from .kicad_sym_rectangle import SymFill


@dataclass
class SchTableCell:
    """Schematic table cell; layout-compatible with ``SchTextBox``."""

    text: str = ""
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    size_x: float = 0.0
    size_y: float = 0.0
    margins: Optional[Tuple[float, float, float, float]] = None
    span: Tuple[int, int] = (1, 1)
    exclude_from_sim: bool = False
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    effects: Optional[Effects] = None
    uuid: str = ""

    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_exclude_from_sim: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_stroke: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_fill: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> "SchTableCell":
        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)
        ex_present, ex_val, _ = reader.take_flag("exclude_from_sim")
        exclude_from_sim = bool(ex_val) if ex_present else False

        at_elem = reader.take_last("at")
        x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0
        angle = float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0

        size_elem = reader.take_last("size")
        size_x = float(size_elem[1]) if size_elem and len(size_elem) > 1 else 0.0
        size_y = float(size_elem[2]) if size_elem and len(size_elem) > 2 else 0.0

        margins_elem = reader.take_last("margins")
        margins: Optional[Tuple[float, float, float, float]] = None
        if margins_elem and len(margins_elem) >= 5:
            margins = (
                float(margins_elem[1]),
                float(margins_elem[2]),
                float(margins_elem[3]),
                float(margins_elem[4]),
            )

        span_elem = reader.take_last("span")
        span = (
            int(span_elem[1]) if span_elem and len(span_elem) > 1 else 1,
            int(span_elem[2]) if span_elem and len(span_elem) > 2 else 1,
        )

        stroke_elem = reader.take_last("stroke")
        fill_elem = reader.take_last("fill")
        effects_elem = reader.take_last("effects")
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value("uuid"))
        custom_properties = take_custom_properties(reader)

        return cls(
            text=text,
            at_x=x,
            at_y=y,
            at_angle=angle,
            size_x=size_x,
            size_y=size_y,
            margins=margins,
            span=span,
            exclude_from_sim=exclude_from_sim,
            stroke=Stroke.from_sexp(["table_cell", stroke_elem]) if stroke_elem else Stroke(),
            fill=SymFill.from_sexp(["table_cell", fill_elem]) if fill_elem else SymFill(),
            effects=Effects.from_sexp(["table_cell", effects_elem]) if effects_elem else None,
            uuid=uuid,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _has_exclude_from_sim=ex_present,
            _has_stroke=stroke_elem is not None,
            _has_fill=fill_elem is not None,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ["table_cell", QuotedString(self.text)]
        if self._has_exclude_from_sim or self.exclude_from_sim:
            result.append(["exclude_from_sim", "yes" if self.exclude_from_sim else "no"])
        result.append(["at", self.at_x, self.at_y, self.at_angle])
        result.append(["size", self.size_x, self.size_y])
        if self.margins is not None:
            result.append(["margins", *self.margins])
        result.append(["span", self.span[0], self.span[1]])
        if self._has_stroke:
            result.append(self.stroke.to_sexp())
        if self._has_fill or self.fill != SymFill():
            result.append(self.fill.to_sexp())
        if self.effects is not None:
            result.append(self.effects.to_sexp())
        if self.uuid or self._has_empty_uuid:
            result.append(["uuid", QuotedString(self.uuid)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchTable:
    """Schematic table container."""

    cells: list[SchTableCell] = field(default_factory=list)
    uuid: str = ""

    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_cells: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _cells_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> "SchTable":
        reader = SexpReader(sexp, start_index=1)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value("uuid"))
        cells_elem = reader.take_last("cells")
        cells: list[SchTableCell] = []
        cells_unknown: List[Any] = []
        if cells_elem is not None:
            cr = SexpReader(cells_elem, start_index=1)
            cells = [SchTableCell.from_sexp(e) for e in cr.take_all("table_cell")]
            cells_unknown = cr.remaining()
        custom_properties = take_custom_properties(reader)
        return cls(
            cells=cells,
            uuid=uuid,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _has_cells=cells_elem is not None,
            _cells_unknown=cells_unknown,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ["table"]
        if self.uuid or self._has_empty_uuid:
            result.append(["uuid", QuotedString(self.uuid)])
        append_unclaimed(result, self._unknown_sexp)
        if self.cells or self._has_cells or self._cells_unknown:
            cells_block: list = ["cells", *[cell.to_sexp() for cell in self.cells]]
            append_unclaimed(cells_block, self._cells_unknown)
            result.append(cells_block)
        append_custom_properties(result, self.custom_properties)
        return result


__all__ = ["SchTable", "SchTableCell"]
