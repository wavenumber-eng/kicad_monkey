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
    column_count: int = 0
    border_external: bool = True
    border_header: bool = True
    border_stroke: Stroke = field(default_factory=Stroke)
    separators_rows: bool = True
    separators_cols: bool = True
    separators_stroke: Stroke = field(default_factory=Stroke)
    column_widths: list[float] = field(default_factory=list)
    row_heights: list[float] = field(default_factory=list)

    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_column_count: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_border: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _border_has_external: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _border_has_header: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _border_has_stroke: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _border_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _has_separators: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _separators_has_rows: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _separators_has_cols: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _separators_has_stroke: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _separators_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _has_column_widths: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_row_heights: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_cells: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _cells_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> "SchTable":
        reader = SexpReader(sexp, start_index=1)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value("uuid"))

        col_count_elem = reader.take_last("column_count")
        column_count = (
            int(col_count_elem[1])
            if col_count_elem and len(col_count_elem) > 1
            else 0
        )

        border_elem = reader.take_last("border")
        border_external = True
        border_header = True
        border_stroke = Stroke()
        border_has_external = False
        border_has_header = False
        border_has_stroke = False
        border_unknown: List[Any] = []
        if border_elem is not None:
            br = SexpReader(border_elem, start_index=1)
            ext_present, ext_val, _ = br.take_flag("external")
            if ext_present:
                border_has_external = True
                border_external = bool(ext_val)
            hdr_present, hdr_val, _ = br.take_flag("header")
            if hdr_present:
                border_has_header = True
                border_header = bool(hdr_val)
            b_stroke_elem = br.take_last("stroke")
            if b_stroke_elem is not None:
                border_has_stroke = True
                border_stroke = Stroke.from_sexp(["border", b_stroke_elem])
            border_unknown = br.remaining()

        sep_elem = reader.take_last("separators")
        separators_rows = True
        separators_cols = True
        separators_stroke = Stroke()
        separators_has_rows = False
        separators_has_cols = False
        separators_has_stroke = False
        separators_unknown: List[Any] = []
        if sep_elem is not None:
            sr = SexpReader(sep_elem, start_index=1)
            rows_present, rows_val, _ = sr.take_flag("rows")
            if rows_present:
                separators_has_rows = True
                separators_rows = bool(rows_val)
            cols_present, cols_val, _ = sr.take_flag("cols")
            if cols_present:
                separators_has_cols = True
                separators_cols = bool(cols_val)
            s_stroke_elem = sr.take_last("stroke")
            if s_stroke_elem is not None:
                separators_has_stroke = True
                separators_stroke = Stroke.from_sexp(["separators", s_stroke_elem])
            separators_unknown = sr.remaining()

        col_widths_elem = reader.take_last("column_widths")
        column_widths = (
            [float(v) for v in col_widths_elem[1:]]
            if col_widths_elem is not None
            else []
        )

        row_heights_elem = reader.take_last("row_heights")
        row_heights = (
            [float(v) for v in row_heights_elem[1:]]
            if row_heights_elem is not None
            else []
        )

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
            column_count=column_count,
            border_external=border_external,
            border_header=border_header,
            border_stroke=border_stroke,
            separators_rows=separators_rows,
            separators_cols=separators_cols,
            separators_stroke=separators_stroke,
            column_widths=column_widths,
            row_heights=row_heights,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _has_column_count=col_count_elem is not None,
            _has_border=border_elem is not None,
            _border_has_external=border_has_external,
            _border_has_header=border_has_header,
            _border_has_stroke=border_has_stroke,
            _border_unknown=border_unknown,
            _has_separators=sep_elem is not None,
            _separators_has_rows=separators_has_rows,
            _separators_has_cols=separators_has_cols,
            _separators_has_stroke=separators_has_stroke,
            _separators_unknown=separators_unknown,
            _has_column_widths=col_widths_elem is not None,
            _has_row_heights=row_heights_elem is not None,
            _has_cells=cells_elem is not None,
            _cells_unknown=cells_unknown,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ["table"]
        if self._has_column_count or self.column_count:
            result.append(["column_count", self.column_count])
        if (
            self._has_border
            or not self.border_external
            or not self.border_header
            or self.border_stroke != Stroke()
            or self._border_unknown
        ):
            border_block: list = ["border"]
            if self._border_has_external or not self.border_external:
                border_block.append(["external", "yes" if self.border_external else "no"])
            if self._border_has_header or not self.border_header:
                border_block.append(["header", "yes" if self.border_header else "no"])
            if self._border_has_stroke or self.border_stroke != Stroke():
                border_block.append(self.border_stroke.to_sexp())
            append_unclaimed(border_block, self._border_unknown)
            result.append(border_block)
        if (
            self._has_separators
            or not self.separators_rows
            or not self.separators_cols
            or self.separators_stroke != Stroke()
            or self._separators_unknown
        ):
            sep_block: list = ["separators"]
            if self._separators_has_rows or not self.separators_rows:
                sep_block.append(["rows", "yes" if self.separators_rows else "no"])
            if self._separators_has_cols or not self.separators_cols:
                sep_block.append(["cols", "yes" if self.separators_cols else "no"])
            if self._separators_has_stroke or self.separators_stroke != Stroke():
                sep_block.append(self.separators_stroke.to_sexp())
            append_unclaimed(sep_block, self._separators_unknown)
            result.append(sep_block)
        if self._has_column_widths or self.column_widths:
            result.append(["column_widths", *self.column_widths])
        if self._has_row_heights or self.row_heights:
            result.append(["row_heights", *self.row_heights])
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
