"""
KiCad PCB Graphics - Graphical elements (gr_line, gr_arc, gr_circle, etc.)

``GrText``, ``GrLine``, ``GrRect``, ``GrArc``, ``GrCircle``, ``GrPoly``, and
``GrCurve`` are defined in their dedicated ``kicad_pcb_gr_*.py`` modules and
re-exported here; ``GrTextBox`` lives in this module.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple, TYPE_CHECKING

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext, TextParams
    from .kicad_pcb_polygon_ops import PolygonSet

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, preserve_uuid, append_custom_properties, take_custom_properties
from .kicad_base import (
    FRONT_SILKSCREEN_LAYER,
    find_element,
    parse_maybe_absent_bool,
    unquote_string,
)
from .kicad_primitives import Stroke, Effects, Font, RenderCache
from .kicad_pcb_gr_text import GrText
from .kicad_pcb_gr_line import GrLine
from .kicad_pcb_gr_rect import GrRect
from .kicad_pcb_gr_arc import GrArc
from .kicad_pcb_gr_circle import GrCircle
from .kicad_pcb_gr_poly import GrPoly
from .kicad_pcb_gr_curve import GrCurve
from .kicad_pcb_gr_ellipse import GrEllipse, GrEllipseArc


@dataclass
class GrTextBox:
    """Graphical text box element (gr_text_box)."""
    text: str = ""
    start_x: float = 0.0
    start_y: float = 0.0
    end_x: float = 0.0
    end_y: float = 0.0
    margins: Tuple[float, float, float, float] = (0.0, 0.0, 0.0, 0.0)  # left, top, right, bottom
    angle: float = 0.0
    polygon_points: Optional[List[Tuple[float, float]]] = None
    layer: str = FRONT_SILKSCREEN_LAYER
    locked: bool = False
    effects: Optional[Effects] = None
    stroke: Optional[Stroke] = None
    border: Optional[bool] = None
    knockout: Optional[bool] = None
    render_cache: Optional[RenderCache] = None
    uuid: Optional[str] = None
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @staticmethod
    def _parse_pts(sexp: list) -> list[Tuple[float, float]]:
        pts_elem = find_element(sexp, "pts")
        if not pts_elem:
            return []

        points: list[Tuple[float, float]] = []
        for point in pts_elem[1:]:
            if isinstance(point, list) and len(point) >= 3 and point[0] == "xy":
                points.append((float(point[1]), float(point[2])))
        return points

    @classmethod
    def from_sexp(cls, sexp: list) -> 'GrTextBox':
        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        start = reader.take_last('start')
        end = reader.take_last('end')
        pts_elem = reader.take_last('pts')
        polygon_points = cls._parse_pts(['gr_text_box', pts_elem]) if pts_elem is not None else []
        start_x = float(start[1]) if start else 0.0
        start_y = float(start[2]) if start else 0.0
        end_x = float(end[1]) if end else 0.0
        end_y = float(end[2]) if end else 0.0
        if polygon_points and not (start and end):
            xs = [point[0] for point in polygon_points]
            ys = [point[1] for point in polygon_points]
            start_x = min(xs)
            start_y = min(ys)
            end_x = max(xs)
            end_y = max(ys)

        margins_elem = reader.take_last('margins')
        margins = (0.0, 0.0, 0.0, 0.0)
        if margins_elem and len(margins_elem) >= 5:
            margins = (float(margins_elem[1]), float(margins_elem[2]),
                      float(margins_elem[3]), float(margins_elem[4]))

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['gr_text_box', effects_elem]) if effects_elem is not None else None

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['gr_text_box', stroke_elem]) if stroke_elem is not None else None

        locked = parse_maybe_absent_bool(sexp, 'locked')
        reader.take_flag('locked')
        border = parse_maybe_absent_bool(sexp, 'border')
        reader.take_flag('border')
        knockout = parse_maybe_absent_bool(sexp, 'knockout')
        reader.take_flag('knockout')
        rc_elem = reader.take_last('render_cache')
        render_cache = RenderCache.from_sexp(['gr_text_box', rc_elem]) if rc_elem is not None else None

        return cls(
            text=text,
            start_x=start_x, start_y=start_y,
            end_x=end_x, end_y=end_y,
            margins=margins,
            angle=float(reader.take_value('angle', 0.0)),
            polygon_points=polygon_points or None,
            layer=unquote_string(reader.take_value('layer', FRONT_SILKSCREEN_LAYER)),
            locked=bool(locked),
            effects=effects,
            stroke=stroke,
            border=border,
            knockout=knockout,
            render_cache=render_cache,
            uuid=preserve_uuid(reader.take_value('uuid')),
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        result = ['gr_text_box', QuotedString(self.text)]
        if self.locked:
            result.append(['locked', 'yes'])
        if self.polygon_points:
            result.append(["pts"] + [["xy", x, y] for x, y in self.polygon_points])
        else:
            result.extend([
                ['start', self.start_x, self.start_y],
                ['end', self.end_x, self.end_y],
            ])
        result.append(['margins', self.margins[0], self.margins[1],
                      self.margins[2], self.margins[3]])
        if self.angle != 0.0:
            result.append(['angle', self.angle])
        result.append(['layer', QuotedString(self.layer)])
        if self.uuid is not None:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.effects:
            result.append(self.effects.to_sexp())
        if self.border is not None:
            result.append(['border', 'yes' if self.border else 'no'])
        if self.stroke:
            result.append(self.stroke.to_sexp())
        if self.knockout is not None:
            result.append(['knockout', 'yes' if self.knockout else 'no'])
        if self.render_cache:
            result.append(self.render_cache.to_sexp())
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    @property
    def font(self) -> Font:
        """Return text-box font parameters, with KiCad defaults if absent."""

        return self.effects.font if self.effects else Effects().font

    @property
    def is_mirrored(self) -> bool:
        if self.effects and self.effects.justify:
            return 'mirror' in self.effects.justify
        return False

    @property
    def h_align(self) -> str:
        if self.effects and self.effects.justify:
            if 'left' in self.effects.justify:
                return 'left'
            if 'right' in self.effects.justify:
                return 'right'
        if self.effects:
            return 'center'
        return 'left'

    @property
    def v_align(self) -> str:
        if self.effects and self.effects.justify:
            if 'top' in self.effects.justify:
                return 'top'
            if 'bottom' in self.effects.justify:
                return 'bottom'
        return 'center'

    def _bbox_stroke_inflate(self) -> float:
        if self.stroke and self.stroke.width > 0.0:
            return self.stroke.width / 2.0
        return 0.0

    def _corners_in_sequence(self) -> list[Tuple[float, float]]:
        """Mirror KiCad's `EDA_SHAPE::GetCornersInSequence()` for rectangles."""

        inflate = self._bbox_stroke_inflate()
        if self.polygon_points:
            xs = [point[0] for point in self.polygon_points]
            ys = [point[1] for point in self.polygon_points]
            left = min(xs) - inflate
            right = max(xs) + inflate
            top = min(ys) - inflate
            bottom = max(ys) + inflate
        else:
            left = min(self.start_x, self.end_x) - inflate
            right = max(self.start_x, self.end_x) + inflate
            top = min(self.start_y, self.end_y) - inflate
            bottom = max(self.start_y, self.end_y) + inflate
        angle = self.angle % 360.0
        cardinal = (
            math.isclose(angle, 0.0, abs_tol=1e-9)
            or math.isclose(angle, 90.0, abs_tol=1e-9)
            or math.isclose(angle, 180.0, abs_tol=1e-9)
            or math.isclose(angle, 270.0, abs_tol=1e-9)
        )

        if self.polygon_points and not cardinal:
            corners = list(self.polygon_points)
            while len(corners) < 4:
                last_x, last_y = corners[-1]
                corners.append((last_x + 0.00001, last_y + 0.00001))

            min_x = min(corners, key=lambda point: point[0])
            max_x = max(corners, key=lambda point: point[0])
            min_y = min(corners, key=lambda point: point[1])
            max_y = max(corners, key=lambda point: point[1])

            if angle < 90.0:
                return [min_x, min_y, max_x, max_y]
            if angle < 180.0:
                return [max_y, min_x, min_y, max_x]
            if angle < 270.0:
                return [max_x, max_y, min_x, min_y]
            return [min_y, max_x, max_y, min_x]

        if math.isclose(angle, 90.0, abs_tol=1e-9):
            return [(left, bottom), (left, top), (right, top), (right, bottom)]
        if math.isclose(angle, 180.0, abs_tol=1e-9):
            return [(right, bottom), (left, bottom), (left, top), (right, top)]
        if math.isclose(angle, 270.0, abs_tol=1e-9):
            return [(right, top), (right, bottom), (left, bottom), (left, top)]
        return [(left, top), (right, top), (right, bottom), (left, bottom)]

    def _rotated_offset(self, x: float, y: float) -> Tuple[float, float]:
        radians = math.radians(self.angle)
        cos_a = math.cos(radians)
        sin_a = math.sin(radians)
        return (x * cos_a + y * sin_a, y * cos_a - x * sin_a)

    def _draw_position(self, *, is_flipped: bool = False) -> Tuple[float, float]:
        """Return KiCad's `PCB_TEXTBOX::GetDrawPos()` in millimeters."""

        corners = self._corners_in_sequence()
        mid_top = (
            (corners[0][0] + corners[1][0]) / 2.0,
            (corners[0][1] + corners[1][1]) / 2.0,
        )
        mid_bottom = (
            (corners[3][0] + corners[2][0]) / 2.0,
            (corners[3][1] + corners[2][1]) / 2.0,
        )
        mid_left = (
            (corners[0][0] + corners[3][0]) / 2.0,
            (corners[0][1] + corners[3][1]) / 2.0,
        )
        mid_right = (
            (corners[1][0] + corners[2][0]) / 2.0,
            (corners[1][1] + corners[2][1]) / 2.0,
        )
        center = (
            sum(point[0] for point in corners) / 4.0,
            sum(point[1] for point in corners) / 4.0,
        )

        h_align = self.h_align
        if self.is_mirrored != is_flipped:
            if h_align == 'left':
                h_align = 'right'
            elif h_align == 'right':
                h_align = 'left'
        v_align = self.v_align

        anchors = {
            ('left', 'top'): corners[0],
            ('center', 'top'): mid_top,
            ('right', 'top'): corners[1],
            ('left', 'center'): mid_left,
            ('center', 'center'): center,
            ('right', 'center'): mid_right,
            ('left', 'bottom'): corners[3],
            ('center', 'bottom'): mid_bottom,
            ('right', 'bottom'): corners[2],
        }
        anchor_x, anchor_y = anchors[(h_align, v_align)]

        margin_left, margin_top, margin_right, margin_bottom = self.margins
        offset_x = 0.0
        offset_y = 0.0
        if h_align == 'left':
            offset_x = margin_left
        elif h_align == 'right':
            offset_x = -margin_right
        if v_align == 'top':
            offset_y = margin_top
        elif v_align == 'bottom':
            offset_y = -margin_bottom

        offset_x, offset_y = self._rotated_offset(offset_x, offset_y)
        return (anchor_x + offset_x, anchor_y + offset_y)

    def _wrap_width(self) -> float:
        """Return KiCad's text-box column width in millimeters."""

        corners = self._corners_in_sequence()
        width = math.hypot(
            corners[1][0] - corners[0][0],
            corners[1][1] - corners[0][1],
        )
        angle = self.angle % 360.0
        if math.isclose(angle, 0.0, abs_tol=1e-9) or math.isclose(angle, 180.0, abs_tol=1e-9):
            width -= self.margins[0] + self.margins[2]
        else:
            width -= self.margins[1] + self.margins[3]
        return max(width, 0.0)

    def render_cache_text(self, text: Optional[str] = None) -> str:
        """Return resolved text after KiCad text-box wrapping."""

        from .kicad_geometry import HAlign, TextParams, VAlign
        from .kicad_text import KiCadTextRenderer

        h_align_map = {'left': HAlign.LEFT, 'center': HAlign.CENTER, 'right': HAlign.RIGHT}
        v_align_map = {'top': VAlign.TOP, 'center': VAlign.CENTER, 'bottom': VAlign.BOTTOM}
        font = self.font
        params = TextParams(
            text=self.text if text is None else text,
            font_name=font.face or "Arial",
            size_x=font.size_x,
            size_y=font.size_y,
            stroke_width=font.effective_thickness,
            bold=font.bold,
            italic=font.italic,
            h_align=h_align_map.get(self.h_align, HAlign.LEFT),
            v_align=v_align_map.get(self.v_align, VAlign.CENTER),
            line_spacing=font.line_spacing or 1.0,
            layer=self.layer,
        )
        return KiCadTextRenderer().linebreak_text(params, self._wrap_width())

    def to_text_params(self, text: Optional[str] = None) -> 'TextParams':
        """Convert board text-box content to `TextParams` for outline rendering."""

        from .kicad_geometry import HAlign, TextParams, VAlign

        h_align_map = {'left': HAlign.LEFT, 'center': HAlign.CENTER, 'right': HAlign.RIGHT}
        v_align_map = {'top': VAlign.TOP, 'center': VAlign.CENTER, 'bottom': VAlign.BOTTOM}
        font = self.font
        draw_x, draw_y = self._draw_position()
        wrapped_text = self.render_cache_text(text)

        return TextParams(
            text=wrapped_text,
            font_name=font.face or "Arial",
            size_x=font.size_x,
            size_y=font.size_y,
            position_x=draw_x,
            position_y=draw_y,
            angle=self.angle,
            bold=font.bold,
            italic=font.italic,
            mirrored=self.is_mirrored,
            h_align=h_align_map.get(self.h_align, HAlign.LEFT),
            v_align=v_align_map.get(self.v_align, VAlign.CENTER),
            stroke_width=font.effective_thickness,
            line_spacing=font.line_spacing or 1.0,
            knockout=bool(self.knockout),
            layer=self.layer,
        )

    def _to_poly(self, error: float = 0.005) -> 'PolygonSet':
        """Convert gr_text_box to a PolygonSet (border rectangle only for now)."""
        from .kicad_pcb_polygon_ops import PolygonSet

        if self.border and self.stroke and self.stroke.width > 0:
            points = [
                (self.start_x, self.start_y),
                (self.end_x, self.start_y),
                (self.end_x, self.end_y),
                (self.start_x, self.end_y),
            ]
            return PolygonSet(outlines=[points])
        return PolygonSet()

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of this text box.."""
        from .kicad_geometry import BoundingBox

        width = self.stroke.width if self.stroke else 0.12
        hw = width / 2

        return BoundingBox(
            min_x=min(self.start_x, self.end_x) - hw,
            min_y=min(self.start_y, self.end_y) - hw,
            max_x=max(self.start_x, self.end_x) + hw,
            max_y=max(self.start_y, self.end_y) + hw
        )

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> List[str]:
        """Render this text box to SVG elements.."""
        from .kicad_geometry import SvgRenderContext

        if ctx is None:
            ctx = SvgRenderContext()

        if not ctx.layer_visible(self.layer):
            return []

        elements = []

        if self.border:
            x1 = min(self.start_x, self.end_x) + ctx.offset_x
            y1 = min(self.start_y, self.end_y) + ctx.offset_y
            x2 = max(self.start_x, self.end_x) + ctx.offset_x
            y2 = max(self.start_y, self.end_y) + ctx.offset_y
            width = self.stroke.width if self.stroke else 0.12

            elements.append(
                f'<path d="M{ctx.fmt(x1)} {ctx.fmt(y1)} '
                f'L{ctx.fmt(x2)} {ctx.fmt(y1)} L{ctx.fmt(x2)} {ctx.fmt(y2)} '
                f'L{ctx.fmt(x1)} {ctx.fmt(y2)} Z" '
                f'style="fill:none; stroke:{ctx.stroke}; stroke-width:{ctx.fmt(width)}; '
                f'stroke-linecap:round; stroke-linejoin:round;" />'
            )

        return elements


__all__ = [
    'GrText',
    'GrLine',
    'GrRect',
    'GrArc',
    'GrCircle',
    'GrPoly',
    'GrCurve',
    'GrEllipse',
    'GrEllipseArc',
    'GrTextBox',
]
