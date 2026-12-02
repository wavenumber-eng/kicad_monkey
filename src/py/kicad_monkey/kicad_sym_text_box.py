"""
Text box element in a symbol.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, List, Optional

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import unquote_string
from .kicad_primitives import Effects, Stroke
from .kicad_sym_rectangle import SymFill, SymFillType


if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext


@dataclass
class SymTextBox:
    """Text box element in a symbol.

    A rectangular text container with optional border and fill.
    """
    text: str
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    size_x: float = 10.0
    size_y: float = 5.0
    stroke: Stroke = field(default_factory=Stroke)
    fill: SymFill = field(default_factory=SymFill)
    effects: Optional[Effects] = None
    uuid: Optional[str] = None
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SymTextBox':
        """Parse from (text_box "content" (at X Y A) (size W H) ...)."""
        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        at_elem = reader.take_last('at')
        if at_elem:
            x = float(at_elem[1]) if len(at_elem) > 1 else 0.0
            y = float(at_elem[2]) if len(at_elem) > 2 else 0.0
            angle = float(at_elem[3]) if len(at_elem) > 3 else 0.0
        else:
            x, y, angle = 0.0, 0.0, 0.0

        size_elem = reader.take_last('size')
        size_x = float(size_elem[1]) if size_elem and len(size_elem) > 1 else 10.0
        size_y = float(size_elem[2]) if size_elem and len(size_elem) > 2 else 5.0

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['text_box', stroke_elem]) if stroke_elem is not None else Stroke()
        fill_elem = reader.take_last('fill')
        fill = SymFill.from_sexp(['text_box', fill_elem]) if fill_elem is not None else SymFill()

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['text_box', effects_elem]) if effects_elem is not None else None

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            text=text,
            at_x=x, at_y=y, at_angle=angle,
            size_x=size_x, size_y=size_y,
            stroke=stroke, fill=fill,
            effects=effects, uuid=uuid or None,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['text_box', QuotedString(self.text)]

        # KiCad's reader requires the angle slot even when zero (drift inventory #1).
        result.append(['at', self.at_x, self.at_y, self.at_angle])

        result.append(['size', self.size_x, self.size_y])
        result.append(self.stroke.to_sexp())
        result.append(self.fill.to_sexp())

        if self.effects:
            result.append(self.effects.to_sexp())

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', self.uuid or ''])

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of the text box."""
        from .kicad_geometry import BoundingBox
        bbox = BoundingBox()
        # Text box position is top-left corner
        bbox.expand((self.at_x, self.at_y))
        bbox.expand((self.at_x + self.size_x, self.at_y + self.size_y))
        return bbox

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> list[str]:
        """Render text box to SVG elements."""
        from .kicad_geometry import SvgRenderContext
        if ctx is None:
            ctx = SvgRenderContext()

        fill = "none" if self.fill.type == SymFillType.NONE else ctx.fill
        stroke_width = self.stroke.width if self.stroke.width > 0 else 0.1

        lines = []

        # Draw box
        lines.append(f'<rect x="{ctx.fmt(self.at_x)}" y="{ctx.fmt(self.at_y)}" '
                    f'width="{ctx.fmt(self.size_x)}" height="{ctx.fmt(self.size_y)}" '
                    f'fill="{fill}" stroke="{ctx.stroke}" stroke-width="{stroke_width}"/>')

        # Draw text (centered in box)
        font_size = 1.27
        if self.effects and self.effects.font:
            font_size = self.effects.font.size_y

        text_x = self.at_x + self.size_x / 2
        text_y = self.at_y + self.size_y / 2
        lines.append(f'<text x="{ctx.fmt(text_x)}" y="{ctx.fmt(text_y)}" '
                    f'font-size="{ctx.fmt(font_size)}" text-anchor="middle" '
                    f'dominant-baseline="middle">{self.text}</text>')

        return lines


__all__ = ['SymTextBox']
