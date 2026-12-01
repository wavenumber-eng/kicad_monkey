"""
KiCad Worksheet Polygon Element.

S-expression format:
    (polygon (name "poly1:Poly") (pos X Y [corner]) (rotate A) (linewidth W)
        (pts (xy X Y) (xy X Y) ...)
        (pts (xy X Y) ...)  ; Each pts section is an independent filled contour
    )
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

import math

from .kicad_sexpr import QuotedString, SexpList
from .kicad_sexp_preserve import SexpReader, append_unclaimed
from .kicad_base import find_element, find_all_elements, unquote_string
from .kicad_wks_primitives import WksPoint, WksCorner, WksRepeat, parse_option


_LINEWIDTH_UNSET = float('nan')


@dataclass
class WksPolygon:
    """Polygon element in a worksheet."""
    pos: WksPoint = field(default_factory=WksPoint)
    rotate: float = 0.0
    linewidth: float = field(default=_LINEWIDTH_UNSET)
    name: str = ""
    comment: str = ""
    option: str = ""
    repeat: WksRepeat = field(default_factory=WksRepeat)

    point_sets: List[List[Tuple[float, float]]] = field(default_factory=list)

    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'WksPolygon':
        """Parse from (polygon ...) element."""
        reader = SexpReader(sexp, start_index=1)
        pos_elem = reader.take_last('pos')
        pos = cls._parse_pos(['polygon', pos_elem] if pos_elem else [])
        rotate = float(reader.take_value('rotate', 0.0))
        lw_elem = reader.take_last('linewidth')
        linewidth = float(lw_elem[1]) if lw_elem and len(lw_elem) > 1 else _LINEWIDTH_UNSET
        name = unquote_string(reader.take_value('name', ''))
        comment = unquote_string(reader.take_value('comment', ''))
        opt_elem = reader.take_last('option')
        option = parse_option(['polygon', opt_elem] if opt_elem else [])
        repeat_count = int(reader.take_value('repeat', 1))
        incr_x = float(reader.take_value('incrx', 0.0))
        incr_y = float(reader.take_value('incry', 0.0))
        incr_label = int(reader.take_value('incrlabel', 0))
        repeat = WksRepeat(count=repeat_count, incr_x=incr_x, incr_y=incr_y, incr_label=incr_label)

        point_sets = []
        for pts_elem in reader.take_all('pts'):
            points = []
            for xy_elem in find_all_elements(pts_elem, 'xy'):
                if len(xy_elem) >= 3:
                    x = float(xy_elem[1])
                    y = float(xy_elem[2])
                    points.append((x, y))
            if points:
                point_sets.append(points)

        return cls(
            pos=pos,
            rotate=rotate,
            linewidth=linewidth,
            name=name,
            comment=comment,
            option=option,
            repeat=repeat,
            point_sets=point_sets,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    @staticmethod
    def _parse_pos(sexp: list) -> WksPoint:
        """Parse position from (pos X Y [corner])."""
        elem = find_element(sexp, 'pos')
        if not elem:
            return WksPoint()

        x = float(elem[1]) if len(elem) > 1 else 0.0
        y = float(elem[2]) if len(elem) > 2 else 0.0

        corner = WksCorner.NONE
        if len(elem) > 3 and isinstance(elem[3], str):
            try:
                corner = WksCorner(elem[3])
            except ValueError:
                pass

        return WksPoint(x=x, y=y, corner=corner)

    def to_sexp(self) -> list:
        """Serialize to S-expression list per ds_data_model_io.cpp:357."""
        result: list = ['polygon']

        result.append(['name', QuotedString(self.name)])
        result.append(self.pos.to_sexp('pos'))

        if self.option:
            result.append(['option', self.option])

        result.extend(self.repeat.to_sexp_items())

        if self.rotate != 0.0:
            result.append(['rotate', self.rotate])

        if not math.isnan(self.linewidth) and self.linewidth != 0.0:
            result.append(['linewidth', self.linewidth])

        if self.comment:
            result.append(['comment', QuotedString(self.comment)])

        # Pts sections come last per format(DS_DATA_ITEM_POLYGONS*).
        for points in self.point_sets:
            pts: SexpList = ['pts']
            for x, y in points:
                pts.append(['xy', x, y])
            result.append(pts)

        append_unclaimed(result, self._unknown_sexp)
        return result
