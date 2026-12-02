"""
GrText - Graphical text element (gr_text)

Represents text on PCB layers with full support for:
- Multiple fonts (outline fonts via FreeType)
- Bold, italic, mirrored text
- Knockout text (text with background cutout)
- Rotation and alignment
- Integration with kicad_text.py renderer for accurate polygon conversion
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple, TYPE_CHECKING

from .kicad_base import (
    FRONT_SILKSCREEN_LAYER,
    ToPolyMixin,
    QuotedString,
    find_element,
    get_value,
    has_flag,
    unquote_string,
)
from .kicad_primitives import Effects, Font, RenderCache
from .kicad_sexp_preserve import SexpReader, append_unclaimed, preserve_uuid, append_custom_properties, take_custom_properties
from .kicad_pcb_polygon_ops import PolygonSet, DEFAULT_ERROR_MM
from .kicad_sexpr import SexpList

# Import from geometry module for TextParams
if TYPE_CHECKING:
    from .kicad_geometry import TextParams, RenderedGeometry
    from .kicad_text import KiCadTextRenderer


# =============================================================================
# GrText Element
# =============================================================================

def _get_at(sexp: list) -> Tuple[float, float, float]:
    """Extract (x, y, angle) from 'at' element."""
    at_elem = find_element(sexp, 'at')
    if at_elem:
        x = float(at_elem[1]) if len(at_elem) > 1 else 0.0
        y = float(at_elem[2]) if len(at_elem) > 2 else 0.0
        angle = float(at_elem[3]) if len(at_elem) > 3 else 0.0
        return (x, y, angle)
    return (0.0, 0.0, 0.0)


@dataclass
class GrText(ToPolyMixin):
    """
    Graphical text element (gr_text).

    Supports full KiCad text rendering including:
    - Custom fonts (via font face name)
    - Bold, italic, mirrored text
    - Knockout text (text with background cutout)
    - Pre-computed render_cache for complex fonts

    Polygon conversion uses the kicad_text.py renderer for accurate results.
    """
    text: str
    at_x: float
    at_y: float
    at_angle: float = 0.0
    layer: str = FRONT_SILKSCREEN_LAYER
    knockout: bool = False
    uuid: Optional[str] = None
    effects: Effects = field(default_factory=Effects)
    render_cache: Optional[RenderCache] = None
    locked: bool = field(default=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    # Class-level renderer instance (lazy initialized)
    _renderer: Optional['KiCadTextRenderer'] = None

    @classmethod
    def from_sexp(cls, sexp: list) -> 'GrText':
        """Parse from s-expression."""
        from .kicad_graphic_source import _board_text_source_value, _graphic_locked

        text = unquote_string(_board_text_source_value(sexp))
        locked = _graphic_locked(sexp)
        # Optional leading bare `locked` sits at index 1 before the positional text at index 2
        text_index = 2 if (len(sexp) > 2 and type(sexp[1]) is str and sexp[1] == 'locked') else 1
        reader = SexpReader(sexp, start_index=1)
        reader.claim(text_index)
        reader.take_flag('locked')

        at_elem = reader.take_last('at')
        if at_elem:
            x = float(at_elem[1]) if len(at_elem) > 1 else 0.0
            y = float(at_elem[2]) if len(at_elem) > 2 else 0.0
            angle = float(at_elem[3]) if len(at_elem) > 3 else 0.0
        else:
            x, y, angle = 0.0, 0.0, 0.0

        layer_elem = reader.take_last('layer')
        layer = unquote_string(layer_elem[1]) if layer_elem else FRONT_SILKSCREEN_LAYER
        knockout = has_flag(layer_elem, 'knockout') if layer_elem else False

        uuid = preserve_uuid(reader.take_value('uuid'))
        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['gr_text', effects_elem]) if effects_elem is not None else Effects()
        rc_elem = reader.take_last('render_cache')
        render_cache = RenderCache.from_sexp(['gr_text', rc_elem]) if rc_elem is not None else None

        return cls(
            text=text,
            at_x=x, at_y=y, at_angle=angle,
            layer=layer,
            knockout=knockout,
            uuid=uuid,
            effects=effects,
            render_cache=render_cache,
            locked=locked,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to s-expression."""
        result = ['gr_text', QuotedString(self.text)]

        # KiCad's reader requires the angle slot even when zero (drift inventory #1).
        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.locked:
            result.append(['locked', 'yes'])

        layer_elem = ['layer', QuotedString(self.layer)]
        if self.knockout:
            layer_elem.append('knockout')
        result.append(layer_elem)

        if self.uuid is not None:
            result.append(['uuid', QuotedString(self.uuid)])

        result.append(self.effects.to_sexp())

        if self.render_cache:
            result.append(self.render_cache.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    @property
    def position(self) -> Tuple[float, float]:
        """Get text position as tuple."""
        return (self.at_x, self.at_y)

    @property
    def font(self) -> Font:
        """Get font from effects."""
        return self.effects.font

    @property
    def is_bold(self) -> bool:
        """Check if text is bold."""
        return self.effects.font.bold

    @property
    def is_italic(self) -> bool:
        """Check if text is italic."""
        return self.effects.font.italic

    @property
    def is_mirrored(self) -> bool:
        """Check if text is mirrored (from justify)."""
        if self.effects.justify:
            return 'mirror' in self.effects.justify
        return False

    @property
    def h_align(self) -> str:
        """Get horizontal alignment."""
        if self.effects.justify:
            if 'left' in self.effects.justify:
                return 'left'
            elif 'right' in self.effects.justify:
                return 'right'
        return 'center'

    @property
    def v_align(self) -> str:
        """Get vertical alignment."""
        if self.effects.justify:
            if 'top' in self.effects.justify:
                return 'top'
            elif 'bottom' in self.effects.justify:
                return 'bottom'
        return 'center'

    def to_text_params(self) -> 'TextParams':
        """
        Convert to TextParams for use with KiCadTextRenderer.

        Returns:
            TextParams object suitable for rendering
        """
        # Import here to avoid circular imports
        from .kicad_geometry import TextParams, HAlign, VAlign

        # Map alignments
        h_align_map = {'left': HAlign.LEFT, 'center': HAlign.CENTER, 'right': HAlign.RIGHT}
        v_align_map = {'top': VAlign.TOP, 'center': VAlign.CENTER, 'bottom': VAlign.BOTTOM}

        # Convert render_cache if present
        render_cache_points: List[List[Tuple[float, float]]] = []
        if self.render_cache:
            for poly in self.render_cache.polygons:
                points = [(p[0], p[1]) for p in poly.points]
                render_cache_points.append(points)

        return TextParams(
            text=self.text,
            font_name=self.font.face or "Arial",
            size_x=self.font.size_x,
            size_y=self.font.size_y,
            position_x=self.at_x,
            position_y=self.at_y,
            angle=self.at_angle,
            bold=self.is_bold,
            italic=self.is_italic,
            mirrored=self.is_mirrored,
            h_align=h_align_map.get(self.h_align, HAlign.CENTER),
            v_align=v_align_map.get(self.v_align, VAlign.CENTER),
            stroke_width=self.font.effective_thickness,
            line_spacing=self.font.line_spacing or 1.0,
            knockout=self.knockout,
            layer=self.layer,
            render_cache=render_cache_points,
        )

    @classmethod
    def _get_renderer(cls) -> 'KiCadTextRenderer':
        """Get or create the text renderer instance."""
        if cls._renderer is None:
            from .kicad_text import KiCadTextRenderer
            cls._renderer = KiCadTextRenderer()
        return cls._renderer

    def _to_poly(self, error: float = DEFAULT_ERROR_MM) -> PolygonSet:
        """
        Convert text to polygon using the KiCad text renderer.

        If render_cache is present in the PCB file, uses that directly.
        Otherwise, renders text using FreeType + HarfBuzz.

        Args:
            error: Not used for text (text renderer has its own tolerance)

        Returns:
            PolygonSet with text polygon contours
        """
        # If we have render_cache, use it directly
        if self.render_cache and self.render_cache.polygons:
            contours = [list(poly.points) for poly in self.render_cache.polygons]
            return PolygonSet(outlines=contours)

        # Otherwise, use the text renderer
        try:
            renderer = self._get_renderer()
            params = self.to_text_params()
            geometry = renderer.render(params)

            # Convert RenderedGeometry contours to PolygonSet
            contours = []
            for contour in geometry.contours:
                # Handle both Point objects and tuple points
                points = []
                for p in contour.points:
                    px = getattr(p, "x", None)
                    py = getattr(p, "y", None)
                    if px is not None and py is not None:
                        points.append((px, py))
                    else:
                        points.append((p[0], p[1]))
                contours.append(points)

            return PolygonSet(outlines=contours)

        except Exception as e:
            # If rendering fails, return empty polygon
            import warnings
            warnings.warn(f"Text rendering failed for '{self.text}': {e}")
            return PolygonSet()

    def render(self) -> 'RenderedGeometry':
        """
        Render text to RenderedGeometry using the KiCad text renderer.

        This is a higher-level method that returns the full RenderedGeometry
        object with bounding box and metadata.

        Returns:
            RenderedGeometry object
        """
        renderer = self._get_renderer()
        params = self.to_text_params()
        return renderer.render(params)

    def get_knockout_margin(self) -> float:
        """
        Calculate knockout text margin using KiCad's formula.

        KiCad 10.0.8's ``GetKnockoutTextMargin`` (include/gr_text.h:95-98)
        with its integer rounding: the larger of half the clamped pen and a
        ninth of the text height; see ``kicad_pcb_to_ir._knockout_margin_nm``.

        Returns:
            Margin in mm to expand bounding box for knockout background
        """
        from .kicad_pcb_to_ir import _knockout_margin_nm

        return _knockout_margin_nm(self.font) / 1_000_000
