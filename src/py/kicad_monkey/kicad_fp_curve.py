"""FpCurve - Footprint cubic Bezier curve element (fp_curve)."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

from .kicad_base import (
    FRONT_SILKSCREEN_LAYER,
    QuotedString,
    find_all_elements,
    unquote_string,
)
from .kicad_line_ending import LineEnding, append_line_endings, take_line_endings
from .kicad_primitives import Stroke
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties


@dataclass
class FpCurve:
    """Footprint cubic Bezier curve element (``fp_curve``)."""

    points: List[Tuple[float, float]] = field(default_factory=list)
    layer: str = FRONT_SILKSCREEN_LAYER
    stroke: Stroke = field(default_factory=Stroke)
    uuid: Optional[str] = None
    start_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    end_shape: Optional[LineEnding] = field(default=None, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> "FpCurve":
        reader = SexpReader(sexp)
        pts_elem = reader.take_last("pts")
        points: List[Tuple[float, float]] = []
        if pts_elem:
            for xy in find_all_elements(pts_elem, "xy"):
                if len(xy) >= 3:
                    points.append((float(xy[1]), float(xy[2])))
        layer = unquote_string(reader.take_value("layer", FRONT_SILKSCREEN_LAYER))
        stroke_elem = reader.take_last("stroke")
        if stroke_elem is not None:
            stroke = Stroke.from_sexp(["fp_curve", stroke_elem])
        else:
            legacy_w = reader.take_value("width")
            stroke = Stroke(width=float(legacy_w)) if legacy_w is not None else Stroke()
        start_shape, end_shape = take_line_endings(reader)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value("uuid"))
        return cls(
            points=points,
            layer=layer,
            stroke=stroke,
            uuid=uuid,
            start_shape=start_shape,
            end_shape=end_shape,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        pts = ["pts"] + [["xy", p[0], p[1]] for p in self.points]
        result: list = [
            "fp_curve",
            pts,
            self.stroke.to_sexp(),
        ]
        append_line_endings(result, self.start_shape, self.end_shape)
        result.append(["layer", QuotedString(self.layer)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        if self.uuid or self._has_empty_uuid:
            result.append(["uuid", QuotedString(self.uuid or "")])
        return result


__all__ = ["FpCurve"]
