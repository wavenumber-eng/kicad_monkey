"""PCB SVG viewBox helpers for the plotter-IR renderer.

Bounds take what the plotter IR draws, as KiCad Monkey Rust's SVG bounds do
(``kicad-monkey-svg/src/direct.rs``, ``add_operation_bounds``): an arc by its
true extent, its ends and every axis crossing its sweep passes; every stroked
line, arc, circle, rectangle, polygon, curve, track and text-box border grown
by half its plotted width; a zone by the fills it draws, never its outline.
The board SVG's page is the board outline without its stroke when the board
has a closed one (``board_outline_bounding_box``), as kicad-cli's.
"""

from __future__ import annotations

import base64
import math
import struct
from typing import TYPE_CHECKING

from .kicad_geometry import BoundingBox, HAlign, TextParams, VAlign, rotate_point
from .kicad_lib_symbol_to_ir import stroke_width_nm
from .kicad_pcb_layer_policy import (
    PcbLayerFlashResolver,
    _pad_geometry,
    _pad_hole_geometry,
    copper_span_layers,
)
from .kicad_pcb_pad_svg import pad_on_layer
from .kicad_pcb_shape_bounds import (
    arc_bounds,
    circle_bounds,
    poly_bounds,
    rect_bounds,
    segment_bounds,
)
from .kicad_pcb_to_ir import _pcb_stroke_width_nm
from .kicad_render_cache import (
    RenderCacheRequest,
    RenderCacheResolver,
    render_cache_request_for_dimension_text,
)
from .kicad_stroke_font import get_renderer as get_stroke_font_renderer
from .kicad_text import KiCadTextRenderer

if TYPE_CHECKING:
    from .kicad_pcb import KiCadPcb


_text_renderer = None
_NM_PER_MM = 1_000_000


def _board_stroke_width(stroke) -> float:
    """A board graphic's plotted stroke width in mm; zero or less draws none."""
    return _pcb_stroke_width_nm(stroke) / _NM_PER_MM


def _footprint_stroke_width(stroke) -> float:
    """A footprint graphic's plotted stroke width in mm, as ``kicad_footprint_to_ir``."""
    return stroke_width_nm(stroke) / _NM_PER_MM


def _expand_point(bbox: BoundingBox, point: tuple[float, float], radius: float) -> None:
    x, y = point
    bbox.expand((x - radius, y - radius))
    bbox.expand((x + radius, y + radius))


def _get_text_renderer() -> KiCadTextRenderer:
    global _text_renderer
    if _text_renderer is None:
        _text_renderer = KiCadTextRenderer()
    return _text_renderer


def _render_cache_polygons_for_request(
    request: RenderCacheRequest,
) -> list[list[tuple[float, float]]]:
    result = RenderCacheResolver().ensure_cache(request)
    if not result.usable or result.cache is None:
        return []

    polygons: list[list[tuple[float, float]]] = []
    for polygon in result.cache.polygons:
        if len(polygon.points) >= 3:
            polygons.append(list(polygon.points))
    return polygons


def _expand_bbox_with_polygons(
    bbox: BoundingBox,
    polygons: list[list[tuple[float, float]]],
) -> None:
    for polygon in polygons:
        for x, y in polygon:
            bbox.expand((x, y))


def _compute_property_text_bbox(
    prop,
    fp_x: float,
    fp_y: float,
    fp_angle: float,
) -> BoundingBox:
    bbox = BoundingBox()

    if prop.hide or prop.name.startswith("ki_"):
        return bbox

    try:
        effects = prop.effects
        font = effects.font if effects else None

        h_align_str = "center"
        v_align_str = "center"
        if effects and effects.justify:
            if "left" in effects.justify:
                h_align_str = "left"
            elif "right" in effects.justify:
                h_align_str = "right"
            if "top" in effects.justify:
                v_align_str = "top"
            elif "bottom" in effects.justify:
                v_align_str = "bottom"

        size_x = font.size_x if font else 1.27
        size_y = font.size_y if font else 1.27
        text_angle = prop.at_angle
        is_italic = font.italic if font else False
        is_mirrored = effects.justify and "mirror" in effects.justify if effects else False

        if font and font.face:
            h_align_map = {"left": HAlign.LEFT, "center": HAlign.CENTER, "right": HAlign.RIGHT}
            v_align_map = {"top": VAlign.TOP, "center": VAlign.CENTER, "bottom": VAlign.BOTTOM}

            params = TextParams(
                text=prop.value,
                font_name=font.face,
                size_x=size_x,
                size_y=size_y,
                position_x=prop.at_x,
                position_y=prop.at_y,
                angle=text_angle,
                bold=font.bold if font else False,
                italic=is_italic,
                stroke_width=font.effective_thickness if font else 0.127,
                h_align=h_align_map.get(h_align_str, HAlign.CENTER),
                v_align=v_align_map.get(v_align_str, VAlign.CENTER),
                mirrored=is_mirrored,
            )

            geometry = _get_text_renderer().render(params)
            text_bounds = geometry.get_bounds()

            if text_bounds.is_valid():
                corners = [
                    (text_bounds.min_x, text_bounds.min_y),
                    (text_bounds.max_x, text_bounds.min_y),
                    (text_bounds.max_x, text_bounds.max_y),
                    (text_bounds.min_x, text_bounds.max_y),
                ]
                for lx, ly in corners:
                    if fp_angle != 0:
                        lx, ly = rotate_point(lx, ly, -fp_angle)
                    bbox.expand((lx + fp_x, ly + fp_y))
        else:
            stroke_renderer = get_stroke_font_renderer()
            polylines = stroke_renderer.render_text_polylines(
                text=prop.value,
                pos_x=prop.at_x,
                pos_y=prop.at_y,
                size_x=size_x,
                size_y=size_y,
                angle=text_angle,
                h_align=h_align_str,
                v_align=v_align_str,
                mirror=is_mirrored,
                italic=is_italic,
            )

            pen = (font.effective_thickness if font else 0.127) / 2
            for polyline in polylines:
                for lx, ly in polyline:
                    if fp_angle != 0:
                        lx, ly = rotate_point(lx, ly, -fp_angle)
                    _expand_point(bbox, (lx + fp_x, ly + fp_y), pen)
    except Exception:
        pass

    return bbox


def _get_image_dimensions(data: str) -> tuple[int | None, int | None]:
    try:
        image_data = base64.b64decode(data)
    except Exception:
        return None, None

    if image_data[:2] == b"\xff\xd8":
        i = 2
        while i < len(image_data) - 10:
            if image_data[i] != 0xFF:
                i += 1
                continue
            marker = image_data[i + 1]
            if marker == 0xD8:
                i += 2
                continue
            if marker == 0xD9:
                break
            if marker in (0x00, 0xFF):
                i += 1
                continue
            if i + 4 > len(image_data):
                break
            length = struct.unpack(">H", image_data[i + 2 : i + 4])[0]
            if marker in (
                0xC0,
                0xC1,
                0xC2,
                0xC3,
                0xC5,
                0xC6,
                0xC7,
                0xC9,
                0xCA,
                0xCB,
                0xCD,
                0xCE,
                0xCF,
            ):
                if i + 9 <= len(image_data):
                    height = struct.unpack(">H", image_data[i + 5 : i + 7])[0]
                    width = struct.unpack(">H", image_data[i + 7 : i + 9])[0]
                    return width, height
            i += 2 + length
        return None, None

    if image_data[:8] == b"\x89PNG\r\n\x1a\n":
        if len(image_data) >= 24:
            width = struct.unpack(">I", image_data[16:20])[0]
            height = struct.unpack(">I", image_data[20:24])[0]
            return width, height
        return None, None

    return None, None


def compute_cubic_bezier_bounds(
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    p3: tuple[float, float],
) -> tuple[float, float, float, float]:
    min_x = min(p0[0], p3[0])
    max_x = max(p0[0], p3[0])
    min_y = min(p0[1], p3[1])
    max_y = max(p0[1], p3[1])

    for axis in [0, 1]:
        v0, v1, v2, v3 = p0[axis], p1[axis], p2[axis], p3[axis]
        a = 3 * (-v0 + 3 * v1 - 3 * v2 + v3)
        b = 6 * (v0 - 2 * v1 + v2)
        c = 3 * (v1 - v0)

        if abs(a) < 1e-10:
            if abs(b) > 1e-10:
                candidates = [-c / b]
            else:
                candidates = []
        else:
            discriminant = b * b - 4 * a * c
            if discriminant < 0:
                candidates = []
            else:
                sqrt_disc = math.sqrt(discriminant)
                candidates = [
                    (-b + sqrt_disc) / (2 * a),
                    (-b - sqrt_disc) / (2 * a),
                ]

        for t in candidates:
            if 0 < t < 1:
                val = (
                    (1 - t) ** 3 * v0
                    + 3 * (1 - t) ** 2 * t * v1
                    + 3 * (1 - t) * t**2 * v2
                    + t**3 * v3
                )
                if axis == 0:
                    min_x = min(min_x, val)
                    max_x = max(max_x, val)
                else:
                    min_y = min(min_y, val)
                    max_y = max(max_y, val)

    return (min_x, min_y, max_x, max_y)


def _is_copper_layer(layer: str) -> bool:
    return layer.endswith(".Cu") or layer in ("F.Cu", "B.Cu")


def compute_footprint_svg_bounding_box_on_layers(
    fp,
    layers: list[str] | None = None,
    layer_flash_resolver: PcbLayerFlashResolver | None = None,
) -> BoundingBox:
    bbox = BoundingBox()
    fp_x = fp.at_x
    fp_y = fp.at_y
    fp_angle = fp.at_angle

    for pad in fp.pads:
        effective_layers = (
            layer_flash_resolver.pad_item_layers(pad, fp)
            if layer_flash_resolver is not None
            else tuple(getattr(pad, "layers", ()) or ())
        )
        render_pad = bool(effective_layers) and (
            layers is None
            or any(
                pad_on_layer(pad, layer)
                and (
                    not layer.endswith(".Cu")
                    or layer in effective_layers
                    or "*.Cu" in effective_layers
                )
                for layer in layers
            )
        )
        if render_pad:
            geometry = _pad_geometry(fp, pad)
            if not geometry.is_empty:
                min_x, min_y, max_x, max_y = geometry.bounds
                bbox.expand((min_x, min_y))
                bbox.expand((max_x, max_y))

    def place(x: float, y: float) -> tuple[float, float]:
        if fp_angle != 0:
            x, y = rotate_point(x, y, -fp_angle)
        return x + fp_x, y + fp_y

    for line in fp.fp_lines:
        if layers is None or line.layer in layers:
            bbox.merge(
                segment_bounds(
                    place(line.start_x, line.start_y),
                    place(line.end_x, line.end_y),
                    _footprint_stroke_width(line.stroke),
                )
            )

    for arc in fp.fp_arcs:
        if layers is None or arc.layer in layers:
            bbox.merge(
                arc_bounds(
                    place(arc.start_x, arc.start_y),
                    place(arc.mid_x, arc.mid_y),
                    place(arc.end_x, arc.end_y),
                    _footprint_stroke_width(arc.stroke),
                )
            )

    for circle in fp.fp_circles:
        if layers is None or circle.layer in layers:
            bbox.merge(
                circle_bounds(
                    place(circle.center_x, circle.center_y),
                    place(circle.end_x, circle.end_y),
                    _footprint_stroke_width(circle.stroke),
                )
            )

    for rect in fp.fp_rects:
        if layers is None or rect.layer in layers:
            # All four corners: a turned footprint turns the rectangle.
            corners = [
                (rect.start_x, rect.start_y),
                (rect.end_x, rect.start_y),
                (rect.end_x, rect.end_y),
                (rect.start_x, rect.end_y),
            ]
            bbox.merge(
                poly_bounds(
                    [place(x, y) for x, y in corners], _footprint_stroke_width(rect.stroke)
                )
            )

    for poly in fp.fp_polys:
        if layers is None or poly.layer in layers:
            bbox.merge(
                poly_bounds(
                    [place(x, y) for x, y in poly.points], _footprint_stroke_width(poly.stroke)
                )
            )

    for prop in fp.properties:
        if layers is None or prop.layer in layers:
            bbox.merge(_compute_property_text_bbox(prop, fp_x, fp_y, fp_angle))

    return bbox


def _layer_visible(layer: str, layers: list[str] | None) -> bool:
    return layers is None or layer in layers


def _expand_routing_bbox(
    bbox: BoundingBox,
    pcb: "KiCadPcb",
    layers: list[str] | None,
    layer_flash_resolver: PcbLayerFlashResolver,
) -> None:
    for seg in pcb.segments:
        if _layer_visible(seg.layer, layers):
            bbox.merge(
                segment_bounds(
                    (seg.start_x, seg.start_y), (seg.end_x, seg.end_y), float(seg.width or 0)
                )
            )

    for arc in pcb.arcs:
        if _layer_visible(arc.layer, layers):
            bbox.merge(
                arc_bounds(
                    (arc.start_x, arc.start_y),
                    (arc.mid_x, arc.mid_y),
                    (arc.end_x, arc.end_y),
                    float(arc.width or 0),
                )
            )

    copper_layers = layers is None or any(_is_copper_layer(layer_name) for layer_name in layers)
    if not copper_layers:
        return
    for via in pcb.vias:
        flashed_layers = layer_flash_resolver.via_flash_layers(via)
        if flashed_layers and (
            layers is None or any(layer_name in flashed_layers for layer_name in layers)
        ):
            r = via.size / 2
            bbox.expand((via.at_x - r, via.at_y - r))
            bbox.expand((via.at_x + r, via.at_y + r))


def _expand_zone_bbox(bbox: BoundingBox, pcb: "KiCadPcb", layers: list[str] | None) -> None:
    """A zone counts by the fills it draws (unstroked); its outline is not plotted."""
    for zone in pcb.zones:
        for filled in zone.filled_polygons:
            if not _layer_visible(filled.layer, layers):
                continue
            for x, y in filled.points:
                bbox.expand((x, y))


def _expand_board_graphics_bbox(bbox: BoundingBox, pcb: "KiCadPcb", layers: list[str] | None) -> None:
    for line in pcb.gr_lines:
        if _layer_visible(line.layer, layers):
            bbox.merge(
                segment_bounds(
                    (line.start_x, line.start_y),
                    (line.end_x, line.end_y),
                    _board_stroke_width(line.stroke),
                )
            )

    for rect in pcb.gr_rects:
        if _layer_visible(rect.layer, layers):
            corners = [
                (rect.start_x, rect.start_y),
                (rect.end_x, rect.start_y),
                (rect.end_x, rect.end_y),
                (rect.start_x, rect.end_y),
            ]
            bbox.merge(poly_bounds(corners, _board_stroke_width(rect.stroke)))

    for circle in pcb.gr_circles:
        if _layer_visible(circle.layer, layers):
            bbox.merge(
                circle_bounds(
                    (circle.center_x, circle.center_y),
                    (circle.end_x, circle.end_y),
                    _board_stroke_width(circle.stroke),
                )
            )

    for arc in pcb.gr_arcs:
        if _layer_visible(arc.layer, layers):
            bbox.merge(
                arc_bounds(
                    (arc.start_x, arc.start_y),
                    (arc.mid_x, arc.mid_y),
                    (arc.end_x, arc.end_y),
                    _board_stroke_width(arc.stroke),
                )
            )

    for poly in pcb.gr_polys:
        if _layer_visible(poly.layer, layers):
            bbox.merge(poly_bounds(list(poly.points), _board_stroke_width(poly.stroke)))

    for curve in getattr(pcb, "gr_curves", []):
        if _layer_visible(curve.layer, layers) and len(curve.points) >= 4:
            p0, p1, p2, p3 = curve.points[:4]
            min_x, min_y, max_x, max_y = compute_cubic_bezier_bounds(p0, p1, p2, p3)
            radius = _board_stroke_width(curve.stroke) / 2
            bbox.expand((min_x - radius, min_y - radius))
            bbox.expand((max_x + radius, max_y + radius))


def _expand_board_text_box_bbox(bbox: BoundingBox, pcb: "KiCadPcb", layers: list[str] | None) -> None:
    for text_box in getattr(pcb, "gr_text_boxes", []):
        if _layer_visible(text_box.layer, layers):
            # A border is drawn with its stroke (0.2 mm by default), as the IR.
            border = (
                stroke_width_nm(text_box.stroke, default_width_nm=200_000) / _NM_PER_MM
                if getattr(text_box, "border", False)
                else 0.0
            )
            bbox.merge(
                poly_bounds(
                    [(text_box.start_x, text_box.start_y), (text_box.end_x, text_box.end_y)],
                    border,
                )
            )

    for table in getattr(pcb, "tables", []):
        # The external border is drawn with its stroke (0.2 mm by default), as the IR.
        border = (
            (float(table.border_stroke.width) if table.border_stroke else 0.2)
            if getattr(table, "border_external", False)
            else 0.0
        )
        for cell in table.cells:
            if layers is not None and table.layer not in layers and cell.layer not in layers:
                continue
            bbox.merge(
                poly_bounds([(cell.start_x, cell.start_y), (cell.end_x, cell.end_y)], border)
            )


def _expand_text_outline_bbox(bbox: BoundingBox, text_object) -> None:
    if not hasattr(text_object, "_to_poly"):
        return
    try:
        poly_set = text_object._to_poly()
    except Exception:
        return
    for outline in poly_set.outlines:
        for x, y in outline:
            bbox.expand((x, y))


def _expand_board_text_bbox(bbox: BoundingBox, pcb: "KiCadPcb", layers: list[str] | None) -> None:
    for text in getattr(pcb, "gr_texts", []):
        if _layer_visible(text.layer, layers):
            _expand_text_outline_bbox(bbox, text)


def _expand_dimension_text_bbox(bbox: BoundingBox, pcb: "KiCadPcb", layers: list[str] | None) -> None:
    for dimension_index, dimension in enumerate(getattr(pcb, "dimensions", [])):
        text_object = (
            dimension.resolved_gr_text()
            if hasattr(dimension, "resolved_gr_text")
            else getattr(dimension, "gr_text", None)
        )
        if text_object is None or not text_object.text:
            continue
        text_layer = text_object.layer or dimension.layer
        if not _layer_visible(text_layer, layers):
            continue

        font = text_object.effects.font if text_object.effects else None
        outline_polygons: list[list[tuple[float, float]]] = []
        if text_object.render_cache or (font and font.face):
            request = render_cache_request_for_dimension_text(
                dimension,
                pcb,
                object_path=f"dimension[{dimension_index}]/gr_text",
                include_text_params=bool(font and font.face),
            )
            outline_polygons = _render_cache_polygons_for_request(request)
        if outline_polygons:
            _expand_bbox_with_polygons(bbox, outline_polygons)
        else:
            _expand_text_outline_bbox(bbox, text_object)


def _expand_drill_bbox(
    bbox: BoundingBox,
    pcb: "KiCadPcb",
    layers: list[str] | None,
    layer_flash_resolver: PcbLayerFlashResolver,
) -> None:
    for fp in pcb.footprints:
        for pad in fp.pads:
            geometry = _pad_hole_geometry(fp, pad)
            if not geometry.is_empty:
                min_x, min_y, max_x, max_y = geometry.bounds
                bbox.expand((min_x, min_y))
                bbox.expand((max_x, max_y))

    for via in pcb.vias:
        if layers is not None:
            span = copper_span_layers(via.layers, layer_flash_resolver.copper_stack)
            requested_copper = [layer for layer in layers if layer.endswith(".Cu")]
            if requested_copper and not any(layer in span for layer in requested_copper):
                continue
        drill_size = via.drill if via.drill and via.drill > 0 else via.size * 0.5
        if drill_size > 0:
            r = drill_size / 2
            bbox.expand((via.at_x - r, via.at_y - r))
            bbox.expand((via.at_x + r, via.at_y + r))


def _expand_image_bbox(bbox: BoundingBox, pcb: "KiCadPcb", layers: list[str] | None) -> None:
    for img in getattr(pcb, "images", []):
        if not _layer_visible(img.layer, layers):
            continue
        img_width_px, img_height_px = _get_image_dimensions(img.data)
        if img_width_px and img_height_px:
            scale = img.scale if hasattr(img, "scale") and img.scale else 1.0
            img_width_mm = img_width_px * 0.1 * scale
            img_height_mm = img_height_px * 0.1 * scale
            bbox.expand((img.at_x - img_width_mm / 2, img.at_y - img_height_mm / 2))
            bbox.expand((img.at_x + img_width_mm / 2, img.at_y + img_height_mm / 2))


def compute_pcb_svg_bounding_box(
    pcb: "KiCadPcb",
    layers: list[str] | None = None,
    *,
    layer_flash_resolver: PcbLayerFlashResolver | None = None,
) -> BoundingBox:
    """Board SVG bounds; a caller may share one resolver for an unchanged board."""
    bbox = BoundingBox()
    if layer_flash_resolver is None:
        layer_flash_resolver = PcbLayerFlashResolver.from_board(pcb)

    for fp in pcb.footprints:
        bbox.merge(
            compute_footprint_svg_bounding_box_on_layers(
                fp,
                layers,
                layer_flash_resolver,
            )
        )

    _expand_routing_bbox(bbox, pcb, layers, layer_flash_resolver)
    _expand_zone_bbox(bbox, pcb, layers)
    _expand_board_graphics_bbox(bbox, pcb, layers)
    _expand_board_text_box_bbox(bbox, pcb, layers)
    _expand_board_text_bbox(bbox, pcb, layers)
    _expand_dimension_text_bbox(bbox, pcb, layers)
    _expand_drill_bbox(bbox, pcb, layers, layer_flash_resolver)
    _expand_image_bbox(bbox, pcb, layers)

    return bbox


# KiCad's DEFAULT_CHAINING_EPSILON_MM (board.h): the gap two outline ends may leave.
_OUTLINE_CHAINING_EPSILON_MM = 0.01


def board_outline_bounding_box(pcb: "KiCadPcb") -> BoundingBox:
    """The board outline's extent: its Edge.Cuts shapes' centrelines, stroke excluded.

    The board's and its footprints' lines, arcs, circles, rectangles, polygons
    and the board's curves count. The box is empty when they form no closed
    outline: no Edge.Cuts shape, or a line, arc or curve end that meets no other
    end within KiCad's chaining epsilon. kicad-cli's fit-to-board SVG page is
    this box, "so that origin is not influenced by Edge.Cuts line width", and
    else the board's bounding box (``pcb_plotter.cpp``).
    """
    edge = "Edge.Cuts"
    bbox = BoundingBox()
    ends: list[tuple[float, float]] = []

    def open_shape(start: tuple[float, float], end: tuple[float, float]) -> None:
        ends.extend((start, end))

    for line in pcb.gr_lines:
        if line.layer == edge:
            start, end = (line.start_x, line.start_y), (line.end_x, line.end_y)
            bbox.merge(segment_bounds(start, end))
            open_shape(start, end)
    for arc in pcb.gr_arcs:
        if arc.layer == edge:
            start, end = (arc.start_x, arc.start_y), (arc.end_x, arc.end_y)
            bbox.merge(arc_bounds(start, (arc.mid_x, arc.mid_y), end))
            open_shape(start, end)
    for circle in pcb.gr_circles:
        if circle.layer == edge:
            bbox.merge(circle_bounds((circle.center_x, circle.center_y), (circle.end_x, circle.end_y)))
    for rect in pcb.gr_rects:
        if rect.layer == edge:
            bbox.merge(rect_bounds((rect.start_x, rect.start_y), (rect.end_x, rect.end_y)))
    for poly in pcb.gr_polys:
        if poly.layer == edge and poly.points:
            bbox.merge(poly_bounds(list(poly.points)))
    for curve in getattr(pcb, "gr_curves", []):
        if curve.layer == edge and len(curve.points) >= 4:
            p0, p1, p2, p3 = curve.points[:4]
            min_x, min_y, max_x, max_y = compute_cubic_bezier_bounds(p0, p1, p2, p3)
            bbox.expand((min_x, min_y))
            bbox.expand((max_x, max_y))
            open_shape(tuple(p0), tuple(p3))

    for fp in pcb.footprints:

        def place(x: float, y: float, fp=fp) -> tuple[float, float]:
            if fp.at_angle != 0:
                x, y = rotate_point(x, y, -fp.at_angle)
            return x + fp.at_x, y + fp.at_y

        for line in fp.fp_lines:
            if line.layer == edge:
                start, end = place(line.start_x, line.start_y), place(line.end_x, line.end_y)
                bbox.merge(segment_bounds(start, end))
                open_shape(start, end)
        for arc in fp.fp_arcs:
            if arc.layer == edge:
                start, end = place(arc.start_x, arc.start_y), place(arc.end_x, arc.end_y)
                bbox.merge(arc_bounds(start, place(arc.mid_x, arc.mid_y), end))
                open_shape(start, end)
        for circle in fp.fp_circles:
            if circle.layer == edge:
                bbox.merge(
                    circle_bounds(
                        place(circle.center_x, circle.center_y), place(circle.end_x, circle.end_y)
                    )
                )
        for rect in fp.fp_rects:
            if rect.layer == edge:
                corners = [
                    (rect.start_x, rect.start_y),
                    (rect.end_x, rect.start_y),
                    (rect.end_x, rect.end_y),
                    (rect.start_x, rect.end_y),
                ]
                bbox.merge(poly_bounds([place(x, y) for x, y in corners]))
        for poly in fp.fp_polys:
            if poly.layer == edge and poly.points:
                bbox.merge(poly_bounds([place(x, y) for x, y in poly.points]))

    epsilon = _OUTLINE_CHAINING_EPSILON_MM
    for index, point in enumerate(ends):
        if not any(
            other != index and math.dist(point, ends[other]) <= epsilon
            for other in range(len(ends))
        ):
            return BoundingBox()
    return bbox


def pcb_svg_page_bounding_box(
    pcb: "KiCadPcb",
    *,
    layer_flash_resolver: PcbLayerFlashResolver | None = None,
) -> BoundingBox:
    """The board SVG's page, as kicad-cli's fit-to-board page: the board outline
    without its stroke (``board_outline_bounding_box``), else the all-layer bounds."""
    outline = board_outline_bounding_box(pcb)
    if not outline.is_empty:
        return outline
    return compute_pcb_svg_bounding_box(pcb, None, layer_flash_resolver=layer_flash_resolver)


def empty_pcb_svg() -> str:
    return """<?xml version="1.0" standalone="no"?>
 <!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN"
 "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg
  xmlns:svg="http://www.w3.org/2000/svg"
  xmlns="http://www.w3.org/2000/svg"
  xmlns:xlink="http://www.w3.org/1999/xlink"
  version="1.1"
  width="0mm" height="0mm" viewBox="0 0 0 0">
</svg>
"""


__all__ = [
    "board_outline_bounding_box",
    "compute_cubic_bezier_bounds",
    "compute_footprint_svg_bounding_box_on_layers",
    "compute_pcb_svg_bounding_box",
    "empty_pcb_svg",
    "pcb_svg_page_bounding_box",
]
