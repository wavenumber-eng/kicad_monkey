"""FabView-backed physical & board-domain SVG layer lowering for ``kcr pcb-svg`` and ``kcr toon``.

Mirrors ``acr``'s ``pcb_svg_view_artwork.py`` / ``pcb_svg_view_holes.py`` /
``pcb_svg_view_profile.py``: every physical layer (copper, silkscreen, soldermask,
paste, fab, courtyard, user), board substrate, soldermask film, board outline,
board cutouts, drills, and slots lowers directly from ``KiCadFabView`` through
``kicad_monkey.fab.svg`` so Gerbers, IPC-2581, ``vdoc``, ``toon``, and ``pcb-svg``
share one canonical whole-nanometre geometry source with zero drift.
"""

from __future__ import annotations

import html
from collections.abc import Mapping
from typing import TYPE_CHECKING
from xml.etree import ElementTree as ET

from kicad_monkey.fab.svg import (
    SvgWriterOptions,
    svg_hole_paths,
    svg_profile_paths,
    svg_view_item_elements,
)
from kicad_monkey.fab_view_contracts.generated import FabArea, FabLand, FabStroke
from kicad_monkey.geom.generated import GeomDisk2D
from msgspec import UnsetType

if TYPE_CHECKING:
    from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView

_SVG_NS = "http://www.w3.org/2000/svg"

_DEFAULT_LAYER_COLORS: dict[str, str] = {
    "F.Cu": "#C83434",
    "B.Cu": "#4D7FC4",
    "F.Mask": "#804080",
    "B.Mask": "#804080",
    "F.Paste": "#B4A09A",
    "B.Paste": "#B4A09A",
    "F.SilkS": "#F2EDA1",
    "B.SilkS": "#E8B2A7",
    "F.Fab": "#AFAFAF",
    "B.Fab": "#585D84",
    "F.CrtYd": "#FF26E2",
    "B.CrtYd": "#26E9FF",
    "Edge.Cuts": "#D0D2CD",
}


def _svg_tag(name: str) -> str:
    return f"{{{_SVG_NS}}}{name}"


def _fmt(value: float) -> str:
    text = f"{float(value):.6f}".rstrip("0").rstrip(".")
    return "0" if text in {"", "-0"} else text


def _page_opts(origin: tuple[float, float], color: str = "#000000") -> SvgWriterOptions:
    return SvgWriterOptions(
        origin_nm=(origin[0] * 1_000_000.0, -origin[1] * 1_000_000.0),
        unit_nm=1_000_000.0,
        scale=1.0,
        color=color,
    )


def _style_sec(styles: Mapping[str, Mapping[str, object]], key: str) -> Mapping[str, object]:
    sec = styles.get(key)
    return sec if isinstance(sec, Mapping) else {}


def _style_enabled(styles: Mapping[str, Mapping[str, object]], key: str) -> bool:
    return _style_sec(styles, key).get("enabled") is not False


def _style_color(styles: Mapping[str, Mapping[str, object]], key: str, default: str) -> str:
    raw = _style_sec(styles, key).get("color")
    return str(raw) if isinstance(raw, str) and raw.strip() else default


def _style_float(styles: Mapping[str, Mapping[str, object]], key: str, field: str, default: float) -> float:
    raw = _style_sec(styles, key).get(field)
    if isinstance(raw, bool) or not isinstance(raw, (int, float)):
        return default
    return float(raw)


def _style_bool(styles: Mapping[str, Mapping[str, object]], key: str, field: str, default: bool) -> bool:
    raw = _style_sec(styles, key).get(field)
    return raw if isinstance(raw, bool) else default


def _style_opacity(styles: Mapping[str, Mapping[str, object]], key: str) -> float:
    return max(0.0, min(1.0, _style_float(styles, key, "opacity", 1.0)))


def _parse_svg_fragments(fragments: list[str]) -> list[ET.Element]:
    if not fragments:
        return []
    wrapper = f'<svg xmlns="{_SVG_NS}">' + "".join(fragments) + "</svg>"
    return list(ET.fromstring(wrapper))


def _is_copper_layer(layer: str) -> bool:
    return layer.endswith(".Cu")


def _is_silk_layer(layer: str) -> bool:
    return layer in {"F.SilkS", "B.SilkS", "F.Silkscreen", "B.Silkscreen"}


def _item_style_and_meta(
    fv: KiCadFabView,
    layer: str,
    item: FabLand | FabStroke | FabArea,
    comp_ref_by_id: Mapping[str, str],
) -> tuple[str | None, int, dict[str, str]]:
    """Classify one ``FabView`` item into ``(style_key, draw_order_rank, data_attrs)``.

    Draw order matches KiCad's plot order: tracks (0) -> zones (1) -> vias (2) ->
    other/graphics/text (3) -> pads (4).
    """
    comp_id = item.component if isinstance(item.component, str) and item.component else None
    comp_ref = comp_ref_by_id.get(comp_id, comp_id) if comp_id else None
    net_name = item.net if isinstance(item.net, str) and item.net else None
    src_uid = item.source if isinstance(item.source, str) and item.source else None
    attrs: dict[str, str] = {"data-layer-name": layer}
    if src_uid:
        attrs["data-uuid"] = src_uid
    if comp_ref:
        attrs["data-component"] = comp_ref
    if net_name:
        attrs["data-net"] = net_name

    if isinstance(item, FabLand):
        if item.role == "via":
            attrs["data-primitive"] = "via"
            attrs["data-ref"] = "via"
            return ("vias" if _is_copper_layer(layer) else None), 2, attrs
        attrs["data-primitive"] = "pad"
        attrs["data-ref"] = "footprint" if comp_ref else "pad"
        if item.pin and isinstance(item.pin, str):
            attrs["data-pad-number"] = item.pin
        if item.role == "smd_pad":
            attrs["data-pad-type"] = "smd"
            style_k = "smd_pads" if _is_copper_layer(layer) else None
        else:
            attrs["data-pad-type"] = "np_thru_hole" if item.role == "non_plated_pad" else "thru_hole"
            style_k = "through_hole_pads" if _is_copper_layer(layer) else None
        return style_k, 4, attrs

    custom_role = fv.custom_pad_role(item.source) if src_uid else None
    if custom_role is not None and _is_copper_layer(layer):
        attrs["data-primitive"] = "pad"
        attrs["data-ref"] = "footprint" if comp_ref else "pad"
        if custom_role == "smd_pad":
            attrs["data-pad-type"] = "smd"
            return "smd_pads", 4, attrs
        attrs["data-pad-type"] = "np_thru_hole" if custom_role == "non_plated_pad" else "thru_hole"
        return "through_hole_pads", 4, attrs

    if isinstance(item, FabArea):
        if _is_copper_layer(layer) and item.kind == "polygon_copper":
            attrs["data-primitive"] = "zone"
            attrs["data-ref"] = "zone_fill"
            return "copper_polygons", 1, attrs
        if item.kind in {"text_outline", "solder_mask_text", "paste_text"} and not comp_ref:
            attrs["data-primitive"] = "board-text"
            attrs["data-ref"] = "gr_text"
            if _is_silk_layer(layer):
                return "silkscreen_board_graphics", 3, attrs
            if _is_copper_layer(layer):
                return "copper_traces", 3, attrs
            return None, 3, attrs
        if _is_silk_layer(layer):
            if fv.is_designator_source(item.source):
                attrs["data-primitive"] = "footprint-text"
                attrs["data-footprint-text-role"] = "designator"
                attrs["data-ref"] = "footprint"
                return "silkscreen_designators", 3, attrs
            if comp_ref:
                attrs["data-primitive"] = "footprint-graphic"
                attrs["data-ref"] = "footprint"
                return "silkscreen_component_graphics", 3, attrs
            attrs["data-primitive"] = "board-graphic"
            return "silkscreen_board_graphics", 3, attrs
        if _is_copper_layer(layer):
            attrs["data-primitive"] = "footprint-text" if item.kind == "text_outline" else "graphic"
            if comp_ref:
                attrs["data-ref"] = "footprint"
            return "copper_traces", 3, attrs
        attrs["data-primitive"] = "zone" if item.kind == "polygon_copper" else "graphic"
        if comp_ref:
            attrs["data-ref"] = "footprint"
        return None, 1 if item.kind == "polygon_copper" else 3, attrs

    # FabStroke
    if _is_copper_layer(layer) and item.kind == "route":
        attrs["data-primitive"] = "track"
        attrs["data-ref"] = "segment"
        return "copper_traces", 0, attrs
    if item.kind in {"text_stroke", "solder_mask_text", "paste_text"} and not comp_ref:
        attrs["data-primitive"] = "board-text"
        attrs["data-ref"] = "gr_text"
        if _is_silk_layer(layer):
            return "silkscreen_board_graphics", 3, attrs
        if _is_copper_layer(layer):
            return "copper_traces", 3, attrs
        return None, 3, attrs
    if _is_silk_layer(layer):
        if fv.is_designator_source(item.source):
            attrs["data-primitive"] = "footprint-text"
            attrs["data-footprint-text-role"] = "designator"
            attrs["data-ref"] = "footprint"
            return "silkscreen_designators", 3, attrs
        if comp_ref:
            attrs["data-primitive"] = "footprint-graphic"
            attrs["data-ref"] = "footprint"
            return "silkscreen_component_graphics", 3, attrs
        attrs["data-primitive"] = "board-graphic"
        return "silkscreen_board_graphics", 3, attrs
    if _is_copper_layer(layer):
        attrs["data-primitive"] = "footprint-text" if item.kind == "text_stroke" else "graphic"
        if comp_ref:
            attrs["data-ref"] = "footprint"
        return "copper_traces", 3, attrs
    attrs["data-primitive"] = "footprint-graphic" if comp_ref else "board-graphic"
    if comp_ref:
        attrs["data-ref"] = "footprint"
    return None, 3, attrs


def render_fabview_physical_layer_group(
    fv: KiCadFabView,
    layer: str,
    *,
    origin: tuple[float, float],
    styles: Mapping[str, Mapping[str, object]],
) -> ET.Element | None:
    """Render one physical KiCad PCB layer directly from ``KiCadFabView`` via ``fab.svg``."""
    fab_key = fv.layer_key_for_kicad(layer)
    if fab_key is None:
        return None
    layer_data = fv.layer(fab_key)
    strokes = () if isinstance(layer_data.strokes, UnsetType) else layer_data.strokes
    areas = () if isinstance(layer_data.areas, UnsetType) else layer_data.areas
    lands = () if isinstance(layer_data.lands, UnsetType) else layer_data.lands
    all_items: list[FabLand | FabStroke | FabArea] = [*strokes, *areas, *lands]
    if not all_items:
        return None

    comp_ref_by_id = {c.id: c.designator for c in fv.placements()}
    default_color = _DEFAULT_LAYER_COLORS.get(layer, "#808080")
    base_opts = _page_opts(origin, default_color)

    buckets: list[list[str]] = [[], [], [], [], []]
    for item in all_items:
        style_key, rank, attrs = _item_style_and_meta(fv, layer, item, comp_ref_by_id)
        if style_key is not None and not _style_enabled(styles, style_key):
            continue
        color = _style_color(styles, style_key, default_color) if style_key else default_color
        opacity = _style_opacity(styles, style_key) if style_key else 1.0
        extra_parts = [f'{k}="{html.escape(v, quote=True)}"' for k, v in attrs.items()]
        if isinstance(item, FabArea) and item.kind in {"text_outline", "solder_mask_text", "paste_text"}:
            extra_parts.append(f'style="fill:{html.escape(color, quote=True)};stroke:none"')
        if opacity < 1.0:
            op_s = _fmt(opacity)
            if isinstance(item, FabStroke):
                extra_parts.append(f'stroke-opacity="{op_s}"')
            else:
                extra_parts.append(f'fill-opacity="{op_s}"')
        extra_str = " ".join(extra_parts)
        elems = svg_view_item_elements(
            fv,
            fab_key,
            item,
            base_opts,
            color=color,
            attributes=extra_str,
        )
        if elems:
            buckets[rank].extend(elems)

    ordered: list[str] = []
    for bucket in buckets:
        ordered.extend(bucket)
    if not ordered:
        return None

    group = ET.Element(
        _svg_tag("g"),
        {
            "id": f"pcb-svg-layer-{layer.lower().replace('.', '-')}",
            "data-layer-name": layer,
            "data-layer-key": fab_key,
            "data-fabview-renderer": "kicad_fab_view",
        },
    )
    for child in _parse_svg_fragments(ordered):
        group.append(child)
    return group if len(group) else None


def render_fabview_holes_group(
    fv: KiCadFabView,
    token: str,
    *,
    origin: tuple[float, float],
    styles: Mapping[str, Mapping[str, object]],
    hidden_via_owners: frozenset[str] = frozenset(),
) -> ET.Element | None:
    """Render ``DRILLS`` or ``SLOTS`` directly from ``KiCadFabView.holes()`` + ``svg_hole_paths``."""
    is_slots = token == "SLOTS"
    style_name = "slots" if is_slots else "drills"
    if not _style_enabled(styles, style_name):
        return None

    hole_paths = svg_hole_paths(fv, _page_opts(origin))
    if not hole_paths:
        return None

    plated_color = _style_color(styles, style_name, "#90EE90")
    sec = _style_sec(styles, style_name)
    raw_plated = sec.get("plated_color")
    if isinstance(raw_plated, str) and raw_plated.strip():
        plated_color = raw_plated
    raw_non_plated = sec.get("non_plated_color")
    non_plated_color = (
        raw_non_plated
        if isinstance(raw_non_plated, str) and raw_non_plated.strip()
        else _style_color(styles, style_name, "#ADD8E6")
    )
    opacity = _style_opacity(styles, style_name)
    outline = _style_bool(styles, style_name, "outline", False)
    outline_width = _style_float(styles, style_name, "outline_width_mm", 0.1)

    group = ET.Element(
        _svg_tag("g"),
        {
            "id": f"pcb-svg-{token.lower()}",
            "data-layer-token": token,
            "data-ref": "hole-overlay",
            "data-fabview-renderer": "kicad_fab_view",
        },
    )

    for hole, path_d in hole_paths:
        hole_is_slot = not isinstance(hole.shape, GeomDisk2D)
        if hole_is_slot != is_slots:
            continue
        src = hole.source if isinstance(hole.source, str) else ""
        if src and src in hidden_via_owners:
            continue
        color = plated_color if hole.plated else non_plated_color
        hole_role = hole.role if isinstance(hole.role, str) else ""
        prim_name = "via-hole" if hole_role == "via" else "pad-hole"
        attrs: dict[str, str] = {
            "d": path_d,
            "data-primitive": prim_name,
            "data-hole-kind": "slot" if hole_is_slot else "round",
            "data-hole-plating": "plated" if hole.plated else "non_plated",
            "data-layer-token": token,
        }
        if src:
            attrs["data-source-uuid"] = src
            attrs["data-hole-owner"] = src
        if outline:
            attrs["fill"] = "none"
            attrs["stroke"] = color
            attrs["stroke-width"] = _fmt(outline_width)
            if opacity < 1.0:
                attrs["stroke-opacity"] = _fmt(opacity)
        else:
            attrs["fill"] = color
            attrs["stroke"] = "none"
            if opacity < 1.0:
                attrs["fill-opacity"] = _fmt(opacity)
        ET.SubElement(group, _svg_tag("path"), attrs)

    return group if len(group) else None


def render_fabview_board_outline_group(
    fv: KiCadFabView,
    *,
    origin: tuple[float, float],
    styles: Mapping[str, Mapping[str, object]],
) -> ET.Element | None:
    """Render ``BOARD_OUTLINE`` from ``KiCadFabView.profile()`` + ``svg_profile_paths``."""
    if not _style_enabled(styles, "board_outline"):
        return None
    paths = svg_profile_paths(fv, _page_opts(origin))
    if paths is None:
        return None
    color = _style_color(styles, "board_outline", "#000000")
    width = _style_float(styles, "board_outline", "line_width_mm", 0.10)
    group = ET.Element(
        _svg_tag("g"),
        {
            "id": "pcb-svg-board-outline",
            "data-layer-token": "BOARD_OUTLINE",
            "data-feature": "board-outline",
            "data-fabview-renderer": "kicad_fab_view",
        },
    )
    ET.SubElement(
        group,
        _svg_tag("path"),
        {
            "d": paths[0],
            "fill": "none",
            "stroke": color,
            "stroke-width": _fmt(width),
            "stroke-linejoin": "round",
            "stroke-linecap": "round",
            "data-feature": "board-outline",
        },
    )
    return group


def render_fabview_board_cutouts_group(
    fv: KiCadFabView,
    *,
    origin: tuple[float, float],
    styles: Mapping[str, Mapping[str, object]],
    use_hatch: bool,
) -> ET.Element | None:
    """Render ``BOARD_CUTOUTS`` from ``KiCadFabView.profile()`` + ``svg_profile_paths``."""
    if not _style_enabled(styles, "board_cutouts"):
        return None
    paths = svg_profile_paths(fv, _page_opts(origin))
    if paths is None or not paths[1]:
        return None
    color = _style_color(styles, "board_cutouts", "#FF0000")
    width = _style_float(styles, "board_cutouts", "outline_width_mm", 0.15)
    outline_opacity = _style_float(styles, "board_cutouts", "outline_opacity", 1.0)
    outline_style = str(_style_sec(styles, "board_cutouts").get("outline_style", "solid")).strip().lower()
    outline_dash = _style_float(styles, "board_cutouts", "outline_dash_mm", 1.5)
    fill = "url(#board-cutout-hatch)" if use_hatch else "none"
    dash_attrs: dict[str, str] = {}
    if outline_style == "dashed" and outline_dash > 0.0:
        dt = _fmt(outline_dash)
        dash_attrs["stroke-dasharray"] = f"{dt} {dt}"

    group = ET.Element(
        _svg_tag("g"),
        {
            "id": "pcb-svg-board-cutouts",
            "data-layer-token": "BOARD_CUTOUTS",
            "data-layer-key": "BOARD_CUTOUTS",
            "data-feature": "board-cutouts",
            "data-cutout-count": str(len(paths[1])),
            "data-fabview-renderer": "kicad_fab_view",
        },
    )
    cutout_meta = fv.cutout_source_metadata()
    for index, cutout_d in enumerate(paths[1], start=1):
        cut_attrs: dict[str, str] = {
            "d": cutout_d,
            "fill": fill,
            "stroke": color,
            "stroke-width": _fmt(width),
            "stroke-opacity": _fmt(outline_opacity),
            "stroke-linejoin": "round",
            "stroke-linecap": "round",
            **dash_attrs,
            "data-layer-key": "BOARD_CUTOUTS",
            "data-feature": "board-cutout",
            "data-cutout-index": str(index),
        }
        if index - 1 < len(cutout_meta):
            kinds, uuids = cutout_meta[index - 1]
            if kinds:
                cut_attrs["data-source-kinds"] = "+".join(kinds)
            if uuids:
                cut_attrs["data-source-uuids"] = ",".join(uuids)
        ET.SubElement(group, _svg_tag("path"), cut_attrs)
    return group


def render_fabview_board_substrate_group(
    fv: KiCadFabView,
    *,
    origin: tuple[float, float],
    styles: Mapping[str, Mapping[str, object]],
    canvas: tuple[float, float, float, float] | None = None,
    defs: ET.Element | None = None,
) -> ET.Element | None:
    """Render ``BOARD_SUBSTRATE`` from ``KiCadFabView.profile()`` + ``svg_profile_paths``.

    When ``defs`` is supplied and cutouts or through-holes exist, each cutout and
    bore is painted black inside an SVG luminance mask over the white outer
    profile (matching Altium Monkey's ``_clipped_to_board``) so overlapping
    interior cutouts (e.g. crossing slots) subtract their union rather than
    flipping back to filled substrate under ``fill-rule="evenodd"``.
    """
    if not _style_enabled(styles, "board_substrate"):
        return None
    opts = _page_opts(origin)
    paths = svg_profile_paths(fv, opts)
    if paths is None:
        return None
    color = _style_color(styles, "board_substrate", "#B6A26B")
    opacity = _style_opacity(styles, "board_substrate")
    hole_subpaths = [hole_d for _hole, hole_d in svg_hole_paths(fv, opts) if hole_d]
    group = ET.Element(
        _svg_tag("g"),
        {
            "id": "pcb-svg-board-substrate",
            "data-layer-token": "BOARD_SUBSTRATE",
            "data-feature": "board-substrate",
            "data-fabview-renderer": "kicad_fab_view",
        },
    )
    if defs is not None and (paths[1] or hole_subpaths):
        mask_id = "board-substrate-cutouts"
        if not any(child.get("id") == mask_id for child in defs):
            mask_attrs: dict[str, str] = {
                "id": mask_id,
                "maskUnits": "userSpaceOnUse",
                "maskContentUnits": "userSpaceOnUse",
                "style": "mask-type:luminance",
            }
            if canvas is not None:
                x, y, w, h = canvas
                mask_attrs.update(
                    {"x": _fmt(x), "y": _fmt(y), "width": _fmt(w), "height": _fmt(h)}
                )
            mask_el = ET.SubElement(defs, _svg_tag("mask"), mask_attrs)
            ET.SubElement(
                mask_el,
                _svg_tag("path"),
                {"d": paths[0], "fill": "white", "stroke": "none"},
            )
            for cutout_d in paths[1]:
                ET.SubElement(
                    mask_el,
                    _svg_tag("path"),
                    {"d": cutout_d, "fill": "black", "stroke": "none"},
                )
            for hole_d in hole_subpaths:
                ET.SubElement(
                    mask_el,
                    _svg_tag("path"),
                    {"d": hole_d, "fill": "black", "stroke": "none"},
                )
        attrs: dict[str, str] = {
            "d": paths[0],
            "fill": color,
            "stroke": "none",
            "mask": f"url(#{mask_id})",
            "data-feature": "board-substrate",
        }
    else:
        combined_d = " ".join((paths[0], *paths[1], *hole_subpaths))
        attrs = {
            "d": combined_d,
            "fill": color,
            "fill-rule": "evenodd",
            "stroke": "none",
            "data-feature": "board-substrate",
        }
    if opacity < 1.0:
        attrs["fill-opacity"] = _fmt(opacity)
    ET.SubElement(group, _svg_tag("path"), attrs)
    return group


def render_fabview_soldermask_film_group(
    fv: KiCadFabView,
    token: str,
    *,
    origin: tuple[float, float],
    canvas: tuple[float, float, float, float],
    styles: Mapping[str, Mapping[str, object]],
    color: str,
    defs: ET.Element,
) -> ET.Element | None:
    """Render ``SOLDERMASK_FILM_TOP`` or ``SOLDERMASK_FILM_BOTTOM`` from ``KiCadFabView``."""
    if not _style_enabled(styles, "soldermask_film"):
        return None
    paths = svg_profile_paths(fv, _page_opts(origin))
    if paths is None:
        return None
    side = "bottom" if token == "SOLDERMASK_FILM_BOTTOM" else "top"
    mask_key = "BOTTOMSOLDER" if side == "bottom" else "TOPSOLDER"
    opacity = _style_float(styles, "soldermask_film", "opacity", 0.75)

    mask_id = f"soldermask-{side}"
    if not any(child.get("id") == mask_id for child in defs):
        x, y, w, h = canvas
        mask_el = ET.SubElement(
            defs,
            _svg_tag("mask"),
            {
                "id": mask_id,
                "maskUnits": "userSpaceOnUse",
                "maskContentUnits": "userSpaceOnUse",
                "style": "mask-type:luminance",
                "x": _fmt(x),
                "y": _fmt(y),
                "width": _fmt(w),
                "height": _fmt(h),
            },
        )
        ET.SubElement(
            mask_el,
            _svg_tag("rect"),
            {
                "x": _fmt(x),
                "y": _fmt(y),
                "width": _fmt(w),
                "height": _fmt(h),
                "fill": "white",
            },
        )
        mask_layer_name = "B.Mask" if side == "bottom" else "F.Mask"
        mask_layer = fv.layer(mask_key)
        m_strokes = () if isinstance(mask_layer.strokes, UnsetType) else mask_layer.strokes
        m_areas = () if isinstance(mask_layer.areas, UnsetType) else mask_layer.areas
        m_lands = () if isinstance(mask_layer.lands, UnsetType) else mask_layer.lands
        opening_opts = _page_opts(origin, "black")
        openings: list[str] = []
        for m_item in (*m_strokes, *m_areas, *m_lands):
            m_parts: list[str] = [f'data-layer-name="{mask_layer_name}"']
            m_uid = m_item.source if isinstance(m_item.source, str) and m_item.source else ""
            if m_uid:
                m_parts.append(f'data-uuid="{html.escape(m_uid, quote=True)}"')
            m_comp = m_item.component if isinstance(m_item.component, str) and m_item.component else None
            if (
                isinstance(m_item, FabArea)
                and m_item.kind in {"text_outline", "solder_mask_text", "paste_text"}
                and not m_comp
            ):
                m_parts.append('data-ref="gr_text"')
                m_parts.append('style="fill:black;stroke:none"')
            m_attr = " ".join(m_parts)
            openings.extend(
                svg_view_item_elements(fv, mask_key, m_item, opening_opts, color="black", attributes=m_attr)
            )
        for el in _parse_svg_fragments(openings):
            mask_el.append(el)
        # Paint each board cutout black inside the luminance mask so overlapping
        # cutouts subtract their union instead of toggling back to filled film.
        for cutout_d in paths[1]:
            ET.SubElement(
                mask_el,
                _svg_tag("path"),
                {"d": cutout_d, "fill": "black", "stroke": "none"},
            )

    group = ET.Element(
        _svg_tag("g"),
        {
            "id": f"pcb-svg-soldermask-film-{side}",
            "data-layer-token": token,
            "data-feature": "soldermask-film",
            "data-fabview-renderer": "kicad_fab_view",
        },
    )
    attrs: dict[str, str] = {
        "d": paths[0],
        "fill": color,
        "stroke": "none",
        "mask": f"url(#{mask_id})",
    }
    if opacity < 1.0:
        attrs["fill-opacity"] = _fmt(opacity)
    ET.SubElement(group, _svg_tag("path"), attrs)
    return group


__all__ = [
    "render_fabview_board_cutouts_group",
    "render_fabview_board_outline_group",
    "render_fabview_board_substrate_group",
    "render_fabview_holes_group",
    "render_fabview_physical_layer_group",
    "render_fabview_soldermask_film_group",
]
