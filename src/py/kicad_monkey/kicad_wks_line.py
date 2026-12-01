"""
KiCad Worksheet Line Element.

S-expression format:
    (line (name "segm1:Line") (start X Y [corner]) (end X Y [corner])
        (linewidth W) (repeat N) (incrx X) (incry Y))
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed
from .kicad_base import find_element, unquote_string
from .kicad_wks_primitives import WksPoint, WksRepeat, parse_option


# Sentinel for "linewidth not set"
import math
_LINEWIDTH_UNSET = float('nan')


@dataclass
class WksLine:
    """Line element in a worksheet."""
    start: WksPoint = field(default_factory=WksPoint)
    end: WksPoint = field(default_factory=WksPoint)
    linewidth: float = field(default=_LINEWIDTH_UNSET)
    name: str = ""
    comment: str = ""
    option: str = ""  # "" / "page1only" / "notonpage1"
    repeat: WksRepeat = field(default_factory=WksRepeat)

    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'WksLine':
        """Parse from (line ...) element."""
        reader = SexpReader(sexp, start_index=1)
        start_elem = reader.take_last('start')
        end_elem = reader.take_last('end')
        start = cls._parse_point(['line', start_elem] if start_elem else [], 'start')
        end = cls._parse_point(['line', end_elem] if end_elem else [], 'end')

        lw_elem = reader.take_last('linewidth')
        linewidth = float(lw_elem[1]) if lw_elem and len(lw_elem) > 1 else _LINEWIDTH_UNSET
        name = unquote_string(reader.take_value('name', ''))
        comment = unquote_string(reader.take_value('comment', ''))
        opt_elem = reader.take_last('option')
        option = parse_option(['line', opt_elem] if opt_elem else [])
        repeat_count = int(reader.take_value('repeat', 1))
        incr_x = float(reader.take_value('incrx', 0.0))
        incr_y = float(reader.take_value('incry', 0.0))
        incr_label = int(reader.take_value('incrlabel', 0))
        repeat = WksRepeat(count=repeat_count, incr_x=incr_x, incr_y=incr_y, incr_label=incr_label)

        return cls(
            start=start,
            end=end,
            linewidth=linewidth,
            name=name,
            comment=comment,
            option=option,
            repeat=repeat,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    @staticmethod
    def _parse_point(sexp: list, tag: str) -> WksPoint:
        """Parse a point from (tag X Y [corner])."""
        elem = find_element(sexp, tag)
        if not elem:
            return WksPoint()

        x = float(elem[1]) if len(elem) > 1 else 0.0
        y = float(elem[2]) if len(elem) > 2 else 0.0

        # Check for corner reference
        from .kicad_wks_primitives import WksCorner
        corner = WksCorner.NONE
        if len(elem) > 3 and isinstance(elem[3], str):
            try:
                corner = WksCorner(elem[3])
            except ValueError:
                pass

        return WksPoint(x=x, y=y, corner=corner)

    def to_sexp(self) -> list:
        """Serialize to S-expression list per ds_data_model_io.cpp:332."""
        result: list = ['line']

        # KiCad always emits (name "value") even when empty.
        result.append(['name', QuotedString(self.name)])
        result.append(self.start.to_sexp('start'))
        result.append(self.end.to_sexp('end'))

        if self.option:
            result.append(['option', self.option])

        if not math.isnan(self.linewidth):
            result.append(['linewidth', self.linewidth])

        result.extend(self.repeat.to_sexp_items())

        if self.comment:
            result.append(['comment', QuotedString(self.comment)])

        append_unclaimed(result, self._unknown_sexp)
        return result
