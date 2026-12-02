"""
KiCad Footprint Text Element

One class per file.
"""

from __future__ import annotations

from dataclasses import dataclass, field
import math
from typing import Any, List, Optional, TYPE_CHECKING

if TYPE_CHECKING:
    from .kicad_footprint import KiCadFootprint
    from .kicad_geometry import BoundingBox, SvgRenderContext, TextParams
from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import (
    FRONT_SILKSCREEN_LAYER,
    find_element,
    has_flag,
    unquote_string,
)
from .kicad_primitives import Effects, RenderCache


def keep_upright_draw_angle(angle: float) -> float:
    """Fold a locked (keep-upright) footprint text angle into (-90, 90].

    KiCad's draw rotation for footprint text without `(unlocked yes)` keeps
    the text readable by folding the absolute angle in half-turn steps; the
    save oracle stores the folded value without re-normalizing to [0, 360).
    """
    angle = angle % 360.0
    while angle > 90.0:
        angle -= 180.0
    while angle <= -90.0:
        angle += 180.0
    return angle


@dataclass
class FpText:
    """Footprint text element."""
    text_type: str  # reference, value, user
    text: str
    at_x: float
    at_y: float
    at_angle: float = 0.0
    layer: str = FRONT_SILKSCREEN_LAYER
    knockout: bool = False
    hide: bool = False
    unlocked: bool = False
    uuid: Optional[str] = None
    effects: Effects = field(default_factory=Effects)
    render_cache: Optional[RenderCache] = None
    render_cache_error: Optional[str] = None
    _hide_style: Optional[str] = field(default=None, repr=False, compare=False, kw_only=True)
    _hide_on_self: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _hide_explicit_no: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'FpText':
        text_type = sexp[1]
        text = unquote_string(sexp[2])
        reader = SexpReader(sexp, start_index=3)

        at_elem = reader.take_last('at')
        at_unlocked = False
        if at_elem:
            x = float(at_elem[1]) if len(at_elem) > 1 else 0.0
            y = float(at_elem[2]) if len(at_elem) > 2 else 0.0
            angle = 0.0
            for extra in at_elem[3:]:
                if extra == 'unlocked':
                    at_unlocked = True
                else:
                    angle = float(extra)
        else:
            x, y, angle = 0.0, 0.0, 0.0

        # Parse layer and knockout flag
        layer_elem = reader.take_last('layer')
        layer = unquote_string(layer_elem[1]) if layer_elem else FRONT_SILKSCREEN_LAYER
        knockout = has_flag(layer_elem, 'knockout') if layer_elem else False

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['fp_text', effects_elem]) if effects_elem is not None else Effects()
        hide_present, hide_val, hide_style = reader.take_flag('hide')
        hide_on_self = bool(hide_present and hide_val)
        hide_explicit_no = bool(hide_present and hide_val is False)
        hide = hide_on_self or bool(effects.hide)

        unlocked_present, unlocked_val, _ = reader.take_flag('unlocked')
        unlocked = bool(unlocked_val) if unlocked_present else at_unlocked
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        rc_elem = reader.take_last('render_cache')
        render_cache, render_cache_error = (
            RenderCache.read_optional(['fp_text', rc_elem]) if rc_elem is not None else (None, None)
        )

        return cls(
            text_type=text_type, text=text,
            at_x=x, at_y=y, at_angle=angle,
            layer=layer, knockout=knockout, hide=hide, unlocked=unlocked,
            uuid=uuid, effects=effects, render_cache=render_cache,
            render_cache_error=render_cache_error,
            _hide_style=hide_style,
            _hide_on_self=hide_on_self,
            _hide_explicit_no=hide_explicit_no,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of this text element.."""
        from .kicad_geometry import BoundingBox, rotate_point

        # Get font size (default to 1.27mm - KiCad default)
        font_width = 1.27
        font_height = 1.27
        if self.effects and self.effects.font:
            font_width = self.effects.font.size_x
            font_height = self.effects.font.size_y

        # Estimate text dimensions
        text = self.text or 'X'
        text_width = len(text) * font_width * 0.7
        text_height = font_height

        # Text is centered at position by default
        half_w = text_width / 2
        half_h = text_height / 2

        # Create corners and rotate if needed
        corners = [
            (-half_w, -half_h),
            (half_w, -half_h),
            (half_w, half_h),
            (-half_w, half_h),
        ]

        if self.at_angle != 0:
            corners = [rotate_point(cx, cy, -self.at_angle) for cx, cy in corners]

        bbox = BoundingBox()
        for cx, cy in corners:
            bbox.expand((self.at_x + cx, self.at_y + cy))

        return bbox

    @property
    def is_mirrored(self) -> bool:
        """Check if text is mirrored."""
        if self.effects.justify:
            return 'mirror' in self.effects.justify
        return False

    @property
    def h_align(self) -> str:
        """Get horizontal alignment."""
        if self.effects.justify:
            if 'left' in self.effects.justify:
                return 'left'
            if 'right' in self.effects.justify:
                return 'right'
        return 'center'

    @property
    def v_align(self) -> str:
        """Get vertical alignment."""
        if self.effects.justify:
            if 'top' in self.effects.justify:
                return 'top'
            if 'bottom' in self.effects.justify:
                return 'bottom'
        return 'center'

    @staticmethod
    def _rotate_point(x: float, y: float, angle: float) -> tuple[float, float]:
        radians = math.radians(angle)
        cos_a = math.cos(radians)
        sin_a = math.sin(radians)
        return (x * cos_a + y * sin_a, y * cos_a - x * sin_a)

    def to_text_params(self, footprint: 'Optional[KiCadFootprint]' = None) -> 'TextParams':
        """Convert footprint-local text to `TextParams` for outline rendering."""

        from .kicad_geometry import HAlign, TextParams, VAlign

        h_align_map = {'left': HAlign.LEFT, 'center': HAlign.CENTER, 'right': HAlign.RIGHT}
        v_align_map = {'top': VAlign.TOP, 'center': VAlign.CENTER, 'bottom': VAlign.BOTTOM}
        font = self.effects.font
        position_x = self.at_x
        position_y = self.at_y
        angle = self.at_angle
        if footprint is not None and not self.unlocked:
            angle = keep_upright_draw_angle(angle)

        if footprint is not None:
            fp_angle = float(getattr(footprint, "at_angle", 0.0) or 0.0)
            fp_x = float(getattr(footprint, "at_x", 0.0) or 0.0)
            fp_y = float(getattr(footprint, "at_y", 0.0) or 0.0)
            position_x, position_y = self._rotate_point(self.at_x, self.at_y, fp_angle)
            position_x += fp_x
            position_y += fp_y

        return TextParams(
            text=self.text,
            font_name=font.face or "Arial",
            size_x=font.size_x,
            size_y=font.size_y,
            position_x=position_x,
            position_y=position_y,
            angle=angle,
            bold=font.bold,
            italic=font.italic,
            mirrored=self.is_mirrored,
            h_align=h_align_map.get(self.h_align, HAlign.CENTER),
            v_align=v_align_map.get(self.v_align, VAlign.CENTER),
            stroke_width=font.effective_thickness,
            line_spacing=font.line_spacing or 1.0,
            knockout=self.knockout,
            layer=self.layer,
        )

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> List[str]:
        """Render this text element to SVG..

        Note: KiCad footprint SVG exports do not render text as <text> elements.
        Text is converted to stroked outlines for CAM output. This method returns
        an empty list to match that behavior. Future versions may add outline rendering.
        """
        from .kicad_geometry import SvgRenderContext

        if ctx is None:
            ctx = SvgRenderContext()

        if not ctx.layer_visible(self.layer):
            return []

        if self.hide:
            return []

        # Text is not rendered as SVG text elements in footprint exports
        # KiCad converts text to stroke outlines for CAM compatibility
        return []

    def to_sexp(self) -> list:
        result = ['fp_text', self.text_type, QuotedString(self.text)]

        # KiCad's reader requires the angle slot even when zero (drift inventory #1).
        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.unlocked:
            result.append(['unlocked', 'yes'])

        # Avoid double-emitting `hide` when hide originally lived inside (effects ...)
        emit_self_hide = self.hide and (self._hide_on_self or not self.effects.hide)
        if emit_self_hide:
            if self._hide_style == 'list':
                result.append(['hide', 'yes'])
            else:
                result.append('hide')
        elif not self.hide and self._hide_explicit_no:
            result.append(['hide', 'no'])

        layer_elem = ['layer', QuotedString(self.layer)]
        if self.knockout:
            layer_elem.append('knockout')
        result.append(layer_elem)

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])

        if not self.hide and self.effects.hide:
            result.append(Effects(
                font=self.effects.font,
                justify=self.effects.justify,
                hide=False,
                href=self.effects.href,
                _hide_style=self.effects._hide_style,
                _hide_explicit_no=self.effects._hide_explicit_no,
                _unknown_sexp=self.effects._unknown_sexp,
            ).to_sexp())
        else:
            result.append(self.effects.to_sexp())

        if self.render_cache:
            result.append(self.render_cache.to_sexp())
        elif self.render_cache_error and self._raw_sexp is not None:
            result.append(find_element(self._raw_sexp, 'render_cache'))

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result
