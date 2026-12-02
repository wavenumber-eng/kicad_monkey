"""
Text element in a symbol.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, List, Optional

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import unquote_string
from .kicad_primitives import Effects


if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext


@dataclass
class SymText:
    """Text element in a symbol.

    Static text that appears on the symbol graphics (not a property).
    """
    text: str
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    effects: Optional[Effects] = None
    hide: bool = False
    uuid: Optional[str] = None
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SymText':
        """Parse from (text "content" (at X Y A) (effects ...))."""
        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        at_elem = reader.take_last('at')
        if at_elem:
            x = float(at_elem[1]) if len(at_elem) > 1 else 0.0
            y = float(at_elem[2]) if len(at_elem) > 2 else 0.0
            angle = (float(at_elem[3]) if len(at_elem) > 3 else 0.0) / 10.0
        else:
            x, y, angle = 0.0, 0.0, 0.0

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['text', effects_elem]) if effects_elem is not None else None
        hide_present, hide_val, _ = reader.take_flag('hide')
        hide = (bool(hide_val) if hide_present else False) or (effects is not None and effects.hide)

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            text=text,
            at_x=x, at_y=y, at_angle=angle,
            effects=effects, hide=hide, uuid=uuid or None,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['text', QuotedString(self.text)]

        # KiCad's reader requires the angle slot even when zero (drift inventory #1).
        result.append(['at', self.at_x, self.at_y, int(round(self.at_angle * 10.0))])

        hidden = self.hide or (self.effects is not None and self.effects.hide)
        if self.effects:
            effects_emit = Effects(
                font=self.effects.font,
                justify=self.effects.justify,
                hide=hidden,
                href=self.effects.href,
                _hide_style=self.effects._hide_style,
                _hide_explicit_no=self.effects._hide_explicit_no,
                _unknown_sexp=self.effects._unknown_sexp,
            ).to_sexp()
            result.append(effects_emit)
        elif hidden:
            result.append(Effects(hide=True).to_sexp())

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', self.uuid or ''])

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of the text (approximate)."""
        from .kicad_geometry import BoundingBox
        font_size = 1.27
        if self.effects and self.effects.font:
            font_size = self.effects.font.size_y
        text_width = len(self.text or 'X') * font_size * 0.7
        half_w, half_h = text_width / 2, font_size / 2
        bbox = BoundingBox()
        bbox.expand((self.at_x - half_w, self.at_y - half_h))
        bbox.expand((self.at_x + half_w, self.at_y + half_h))
        return bbox

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> list[str]:
        """Render text to SVG element."""
        from .kicad_geometry import SvgRenderContext
        if ctx is None:
            ctx = SvgRenderContext()

        font_size = 1.27
        if self.effects and self.effects.font:
            font_size = self.effects.font.size_y

        # Handle rotation
        transform = ""
        if self.at_angle != 0:
            transform = f' transform="rotate({-self.at_angle} {ctx.fmt(self.at_x)} {ctx.fmt(self.at_y)})"'

        return [f'<text x="{ctx.fmt(self.at_x)}" y="{ctx.fmt(self.at_y)}" '
                f'font-size="{ctx.fmt(font_size)}" text-anchor="middle" '
                f'dominant-baseline="middle"{transform}>{self.text}</text>']


__all__ = ['SymText']
