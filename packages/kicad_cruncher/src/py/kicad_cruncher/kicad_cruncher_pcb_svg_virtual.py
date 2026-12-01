"""FabView virtual-layer bridge for ``kcr pcb-svg`` and ``kcr toon``.

Renders canonical FabView virtual layers (``DIODES_TOP/BOTTOM``,
``CAPACITORS_TOP/BOTTOM``, ``INDUCTORS_TOP/BOTTOM``, ``RESISTORS_TOP/BOTTOM``,
``ASSEMBLY_OUTLINES_TOP/BOTTOM``, ``PAD_LABELS_TOP/BOTTOM``, plus
``VIRTUAL_CUTOUTS`` and optional ``virtual_layers``-driven ``PIN1_*`` /
``ASSEMBLY_DESIGNATORS_*``) directly through ``KiCadFabView`` and
``kicad_monkey.fab.svg.svg_virtual_layer_elements`` in the exact compositor
millimetre coordinate space.
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import replace
import html
import re
from typing import TYPE_CHECKING
from xml.etree import ElementTree as ET

from kicad_monkey.fab.svg import SvgWriterOptions, svg_virtual_layer_elements
from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView
from kicad_monkey.fab.virtual import (
    VIRTUAL_LAYER_SPECS,
    Pin1Override,
    VirtualItemStyle,
    VirtualLayerOptions,
    canonical_virtual_layer_key,
    is_grid_pad_designator,
)

from kicad_cruncher.kicad_cruncher_pcb_designator_layout import selector_matches
from kicad_cruncher.kicad_cruncher_virtual_layers_config import (
    VirtualLayerSettings,
    build_virtual_layer_options,
    deep_merge_mappings,
    load_sibling_fab_virtual_layers,
    normalize_virtual_layer_raw,
    resolve_virtual_layer_settings,
)

if TYPE_CHECKING:
    from pathlib import Path

    from kicad_monkey.kicad_pcb import KiCadPcb

    from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig, _PcbSvgPin1Config

_SVG_NS = "http://www.w3.org/2000/svg"

# Canonical FabView virtual layer tokens directly rendered by this bridge in pcb-svg / toon.
FABVIEW_VIRTUAL_TOKENS: frozenset[str] = frozenset(
    {
        "VIRTUAL_CUTOUTS",
        "DIODES_TOP",
        "DIODES_BOTTOM",
        "CAPACITORS_TOP",
        "CAPACITORS_BOTTOM",
        "INDUCTORS_TOP",
        "INDUCTORS_BOTTOM",
        "RESISTORS_TOP",
        "RESISTORS_BOTTOM",
        "ASSEMBLY_OUTLINES_TOP",
        "ASSEMBLY_OUTLINES_BOTTOM",
        "PAD_LABELS_TOP",
        "PAD_LABELS_BOTTOM",
    }
)

_TOKEN_TO_FABVIEW_KEY: dict[str, str] = {
    "VIRTUAL_CUTOUTS": "CUTOUTS",
    "DIODES_TOP": "DIODES_TOP",
    "DIODES_BOTTOM": "DIODES_BOTTOM",
    "CAPACITORS_TOP": "CAPACITORS_TOP",
    "CAPACITORS_BOTTOM": "CAPACITORS_BOTTOM",
    "INDUCTORS_TOP": "INDUCTORS_TOP",
    "INDUCTORS_BOTTOM": "INDUCTORS_BOTTOM",
    "RESISTORS_TOP": "RESISTORS_TOP",
    "RESISTORS_BOTTOM": "RESISTORS_BOTTOM",
    "ASSEMBLY_OUTLINES_TOP": "ASSEMBLY_OUTLINES_TOP",
    "ASSEMBLY_OUTLINES_BOTTOM": "ASSEMBLY_OUTLINES_BOTTOM",
    "PAD_LABELS_TOP": "PAD_LABELS_TOP",
    "PAD_LABELS_BOTTOM": "PAD_LABELS_BOTTOM",
    "PIN1_TOP": "PIN1_TOP",
    "PIN1_BOTTOM": "PIN1_BOTTOM",
    "ASSEMBLY_DESIGNATORS_TOP": "ASSEMBLY_DESIGNATORS_TOP",
    "ASSEMBLY_DESIGNATORS_BOTTOM": "ASSEMBLY_DESIGNATORS_BOTTOM",
}

_TOKEN_META: dict[str, tuple[str, str, tuple[str, ...]]] = {
    "VIRTUAL_CUTOUTS": ("virtual-cutouts", "Board Cutouts", ("cutouts", "board_cutouts")),
    "DIODES_TOP": ("diode-orientation-top", "Diodes Top", ("diodes",)),
    "DIODES_BOTTOM": ("diode-orientation-bottom", "Diodes Bottom", ("diodes",)),
    "CAPACITORS_TOP": ("capacitor-orientation-top", "Capacitors Top", ("capacitors",)),
    "CAPACITORS_BOTTOM": ("capacitor-orientation-bottom", "Capacitors Bottom", ("capacitors",)),
    "INDUCTORS_TOP": ("inductor-orientation-top", "Inductors Top", ("inductors",)),
    "INDUCTORS_BOTTOM": ("inductor-orientation-bottom", "Inductors Bottom", ("inductors",)),
    "RESISTORS_TOP": ("resistor-orientation-top", "Resistors Top", ("resistors",)),
    "RESISTORS_BOTTOM": ("resistor-orientation-bottom", "Resistors Bottom", ("resistors",)),
    "ASSEMBLY_OUTLINES_TOP": (
        "assembly-outlines-top",
        "Assembly Outlines Top",
        ("assembly_outlines", "assembly_hlr"),
    ),
    "ASSEMBLY_OUTLINES_BOTTOM": (
        "assembly-outlines-bottom",
        "Assembly Outlines Bottom",
        ("assembly_outlines", "assembly_hlr"),
    ),
    "PAD_LABELS_TOP": ("pad-labels-top", "Pad Labels Top", ("pad_labels",)),
    "PAD_LABELS_BOTTOM": ("pad-labels-bottom", "Pad Labels Bottom", ("pad_labels",)),
    "PIN1_TOP": ("pin1-markers-top", "Pin 1 Top", ("pin1", "pin1_marker")),
    "PIN1_BOTTOM": ("pin1-markers-bottom", "Pin 1 Bottom", ("pin1", "pin1_marker")),
    "ASSEMBLY_DESIGNATORS_TOP": (
        "assembly-designators-top",
        "Assembly Designators Top",
        ("assembly_designators",),
    ),
    "ASSEMBLY_DESIGNATORS_BOTTOM": (
        "assembly-designators-bottom",
        "Assembly Designators Bottom",
        ("assembly_designators",),
    ),
}


def resolve_pcb_svg_virtual_settings(
    config: _PcbSvgConfig,
    *,
    pcb_path: Path | None = None,
    view_virtual_layers: Mapping[str, object] | None = None,
) -> VirtualLayerSettings:
    """Resolve effective :class:`VirtualLayerSettings` for a ``pcb-svg`` / ``toon`` view.

    Merge precedence (later wins):
    1. Defaults
    2. Sibling ``fab.jsonc`` ``virtual_layers`` (when ``pcb_path`` is known)
    3. ``pcb.svg.config`` top-level ``virtual_layers``
    4. View-level ``virtual_layers``
    """
    merged: dict[str, object] = {}
    if pcb_path is not None:
        sibling_raw, _ = load_sibling_fab_virtual_layers(pcb_path)
        if sibling_raw:
            merged = deep_merge_mappings(merged, normalize_virtual_layer_raw(sibling_raw))

    cfg_raw = getattr(config, "virtual_layers", None)
    if isinstance(cfg_raw, Mapping) and cfg_raw:
        merged = deep_merge_mappings(merged, normalize_virtual_layer_raw(cfg_raw))

    if view_virtual_layers:
        merged = deep_merge_mappings(merged, normalize_virtual_layer_raw(view_virtual_layers))

    return resolve_virtual_layer_settings(merged)


def build_pcb_svg_virtual_options(
    config: _PcbSvgConfig,
    *,
    pcb_path: Path | None = None,
    view_virtual_layers: Mapping[str, object] | None = None,
    excluded_designators: frozenset[str] = frozenset(),
) -> VirtualLayerOptions:
    """Build :class:`VirtualLayerOptions` for ``pcb-svg`` / ``toon``."""
    settings = resolve_pcb_svg_virtual_settings(
        config,
        pcb_path=pcb_path,
        view_virtual_layers=view_virtual_layers,
    )
    return build_virtual_layer_options(
        settings,
        excluded_designators=excluded_designators,
    )


def render_fabview_virtual_layer_group(
    pcb: KiCadPcb,
    token: str,
    *,
    origin: tuple[float, float],
    styles: Mapping[str, Mapping[str, object]],
    config: _PcbSvgConfig,
    fab_view: KiCadFabView | None = None,
    excluded_designators: frozenset[str] = frozenset(),
    view_virtual_layers: Mapping[str, object] | None = None,
) -> ET.Element | None:
    """Render one canonical FabView virtual layer into an SVG ``<g>`` in compositor mm space.

    Coordinate alignment:
    - ``KiCadFabView`` maps KiCad ``(x_mm, y_mm)`` to ``(round(x_mm * 1e6), round(-y_mm * 1e6))``.
    - ``SvgPageOptions`` maps FabView ``(x_nm, y_nm)`` to
      ``((x_nm - min_x_nm) * scale / 1e6, (max_y_nm - y_nm) * scale / 1e6)``.
    - Setting ``min_x_nm = round(origin[0] * 1e6)``, ``max_y_nm = round(-origin[1] * 1e6)``,
      and ``scale = 1.0`` produces exact compositor coordinates
      ``(x_mm - origin[0], y_mm - origin[1])`` with zero extra transform wrapper.
    """
    fab_key = _TOKEN_TO_FABVIEW_KEY.get(token) or canonical_virtual_layer_key(token)
    if fab_key is None or fab_key not in VIRTUAL_LAYER_SPECS:
        return None

    spec = VIRTUAL_LAYER_SPECS[fab_key]
    group_id, display_name, style_keys = _TOKEN_META.get(
        token, (f"virtual-{fab_key.lower().replace('_', '-')}", spec.name, ())
    )

    style_sec: dict[str, object] = {}
    for skey in reversed(style_keys):
        sec = styles.get(skey)
        if isinstance(sec, Mapping):
            style_sec.update(sec)
    if style_sec.get("enabled") is False:
        return None

    raw_color = style_sec.get("color") or style_sec.get("stroke") or spec.default_colour
    paint = (
        str(raw_color)
        if isinstance(raw_color, str) and raw_color.strip()
        else spec.default_colour
    )

    src_path = getattr(pcb, "source_path", None)
    vopts = build_pcb_svg_virtual_options(
        config,
        pcb_path=src_path,
        view_virtual_layers=view_virtual_layers,
        excluded_designators=excluded_designators,
    )
    style_overrides: dict[str, VirtualItemStyle] = {}
    if isinstance(style_sec.get("color"), str) and str(style_sec["color"]).strip():
        style_overrides["*"] = VirtualItemStyle(
            fill=paint,
            stroke=paint,
        )

    view = fab_view if fab_view is not None else KiCadFabView(pcb)
    page_opts = SvgWriterOptions(
        origin_nm=(origin[0] * 1_000_000.0, -origin[1] * 1_000_000.0),
        unit_nm=1_000_000.0,
        scale=1.0,
        color=paint,
        virtual_options=vopts,
        virtual_style_overrides=style_overrides,
    )
    elements = svg_virtual_layer_elements(view, fab_key, page_opts)
    if not elements:
        return None

    attrs: dict[str, str] = {
        "id": group_id,
        "data-layer-token": token,
        "data-layer-key": fab_key,
        "data-layer-name": display_name,
        "data-virtual-renderer": "kicad_fab_view",
    }
    raw_opacity = style_sec.get("opacity")
    if isinstance(raw_opacity, (int, float)) and 0.0 <= float(raw_opacity) < 1.0:
        attrs["opacity"] = f"{float(raw_opacity):g}"

    wrapper_svg = (
        f'<svg xmlns="{_SVG_NS}"><g>'
        + "".join(elements)
        + "</g></svg>"
    )
    parsed = ET.fromstring(wrapper_svg)
    group = parsed[0]
    for k, v in attrs.items():
        group.set(k, v)
    return group


_PIN1_KNOWN_TAGS = frozenset({"diode_A", "diode_K", "cap_pos", "cap_neg", "pol_pos", "pol_neg", "sym"})
_PIN1_STROKE_SUFFIX_RE = re.compile(r"^(?:[a-z]{1,2})?\d+$")
_PIN1_TAG_PREFIX_RE = re.compile(r"^pin1\.([^.]+)\.([^.]+)\.(.+?)(?:\.\d+)?$")
_PIN1_DIRECT_ID_RE = re.compile(r"^pin1\.([^.]+)\.(.+?)(?:\.\d+)?$")
_SAFE_ID_RE = re.compile(r"[^A-Za-z0-9_.-]+")


def _safe_svg_id(raw: str) -> str:
    cleaned = _SAFE_ID_RE.sub("-", raw.strip()).strip("-")
    return cleaned or "item"


def _strip_pin1_stroke_suffix(tail: str) -> str:
    if "." in tail:
        base, suffix = tail.rsplit(".", 1)
        if base and _PIN1_STROKE_SUFFIX_RE.fullmatch(suffix):
            return base
    return tail


def _parse_pin1_item_id(
    item_id: str,
    comp_ids: set[str],
) -> tuple[str, str | None, str] | None:
    if not item_id.startswith("pin1."):
        return None
    rest = item_id[5:]
    matched_comp: str | None = None
    for cid in comp_ids:
        if rest.startswith(cid + ".") and (matched_comp is None or len(cid) > len(matched_comp)):
            matched_comp = cid
    if matched_comp is None:
        m = _PIN1_TAG_PREFIX_RE.match(item_id)
        if m and m.group(2) in _PIN1_KNOWN_TAGS:
            return m.group(1), m.group(2), _strip_pin1_stroke_suffix(m.group(3))
        m2 = _PIN1_DIRECT_ID_RE.match(item_id)
        return (m2.group(1), None, _strip_pin1_stroke_suffix(m2.group(2))) if m2 else None
    tail = rest[len(matched_comp) + 1 :]
    if "." in tail:
        head, after = tail.split(".", 1)
        if head in _PIN1_KNOWN_TAGS:
            return matched_comp, head, _strip_pin1_stroke_suffix(after)
    return matched_comp, None, _strip_pin1_stroke_suffix(tail)


def _merge_pin1_pcb_svg_options(
    vopts: VirtualLayerOptions,
    view: KiCadFabView,
    *,
    styles: Mapping[str, Mapping[str, object]],
    config: _PcbSvgConfig,
    pin1_config: _PcbSvgPin1Config | None,
) -> VirtualLayerOptions:
    """Fold ``pcb-svg`` ``pin1`` selectors, component overrides, and style sizes into ``FabView``."""
    pin1 = vopts.pin1
    overrides: dict[str, Pin1Override] = dict(pin1.overrides)
    prefixes = list(pin1.exclude_designator_prefixes)
    selector_excludes: list[str] = []
    exclude_single_pin = pin1.exclude_single_pin

    label_orientation = pin1.label_orientation
    if pin1_config is not None:
        exclude_single_pin = bool(getattr(pin1_config, "exclude_single_pin", True))
        cfg_orient = getattr(pin1_config, "label_orientation", None)
        if cfg_orient in ("pad", "orthogonal", "upright"):
            label_orientation = cfg_orient
        # When pcb-svg pin1_config is explicitly provided, honor its exclude_designators /
        # exclude_designator_prefixes instead of forcing default passive exclusions back on.
        prefixes = []
        for raw_prefix in pin1_config.exclude_designator_prefixes:
            p = str(raw_prefix).strip().upper()
            if p and p not in prefixes:
                prefixes.append(p)
        # Bare alphabetic tokens (like default ["R", "C"]) act as passive prefix exclusions
        # evaluated after polarized cap/inductor/diode detection; ranges/wildcards/exact refs
        # exclude matching components directly.
        default_bare = {"R", "C", "L", "F", "FB", "FU", "SW"}
        for raw_sel in pin1_config.exclude_designators:
            sel = str(raw_sel).strip()
            if not sel:
                continue
            if sel.isalpha() and sel.upper() in default_bare:
                if sel.upper() not in prefixes:
                    prefixes.append(sel.upper())
            else:
                selector_excludes.append(sel)

    for comp in view.placements():
        ref = comp.designator.strip()
        if not ref:
            continue
        comp_ov = config.component(ref)
        existing = overrides.get(ref) or overrides.get(ref.upper())
        if comp_ov is not None and getattr(comp_ov, "pin1_enabled", None) is False:
            overrides[ref] = replace(existing, enabled=False) if existing else Pin1Override(enabled=False)
            continue
        if comp_ov is not None and (
            getattr(comp_ov, "pin1_enabled", None) is True or getattr(comp_ov, "pin1_pad", None)
        ):
            pad_ov = getattr(comp_ov, "pin1_pad", None)
            overrides[ref] = (
                replace(existing, enabled=True, pad=pad_ov or existing.pad)
                if existing
                else Pin1Override(enabled=True, pad=pad_ov)
            )
            continue
        if any(
            ref.upper() == sel.strip().upper() or selector_matches(ref, sel)
            for sel in selector_excludes
        ):
            overrides[ref] = replace(existing, enabled=False) if existing else Pin1Override(enabled=False)

    sec = styles.get("pin1") or styles.get("pin1_marker") or {}
    min_d = pin1.min_dot_diameter_mm
    max_d = pin1.max_dot_diameter_mm
    fixed_d = pin1.dot_diameter_mm
    if isinstance(sec, Mapping):
        raw_min = sec.get("min_dot_diameter_mm")
        if isinstance(raw_min, (int, float)) and float(raw_min) > 0.0:
            min_d = float(raw_min)
        raw_max = sec.get("max_dot_diameter_mm")
        if isinstance(raw_max, (int, float)) and float(raw_max) > 0.0:
            max_d = float(raw_max)
        raw_ratio = sec.get("pad_diameter_ratio")
        raw_fixed = sec.get("dot_diameter_mm")
        if (
            isinstance(raw_fixed, (int, float))
            and float(raw_fixed) > 0.0
            and (
                raw_ratio is None
                or (isinstance(raw_ratio, (int, float)) and float(raw_ratio) <= 0.0)
            )
        ):
            fixed_d = float(raw_fixed)

    updated_pin1 = replace(
        pin1,
        exclude_designator_prefixes=tuple(prefixes),
        exclude_single_pin=exclude_single_pin,
        label_orientation=label_orientation,
        overrides=overrides,
        dot_diameter_mm=fixed_d,
        min_dot_diameter_mm=min_d,
        max_dot_diameter_mm=max_d,
    )
    return replace(vopts, pin1=updated_pin1)


def render_fabview_pin1_layer_group(
    pcb: KiCadPcb,
    token: str,
    *,
    origin: tuple[float, float],
    styles: Mapping[str, Mapping[str, object]],
    config: _PcbSvgConfig,
    pin1_config: _PcbSvgPin1Config | None = None,
    fab_view: KiCadFabView | None = None,
    excluded_designators: frozenset[str] = frozenset(),
    view_virtual_layers: Mapping[str, object] | None = None,
) -> ET.Element | None:
    """Render ``PIN1_TOP`` / ``PIN1_BOTTOM`` through ``KiCadFabView`` + ``svg_virtual_layer_elements``.

    Matches ``acr``'s ``pcb_svg_overlay_pin1.py``: diodes emit pad-bounded ``A`` / ``K`` labels,
    polarized capacitors emit ``+`` / ``-``, polarized inductors emit winding-start markers, and
    ICs/connectors emit Pin 1 dots/pads while preserving ``pcb-svg`` DOM attributes.
    """
    fab_key = "PIN1_BOTTOM" if token == "PIN1_BOTTOM" else "PIN1_TOP"
    style_sec: dict[str, object] = {}
    for skey in ("pin1_marker", "pin1"):
        sec = styles.get(skey)
        if isinstance(sec, Mapping):
            style_sec.update(sec)
    if style_sec.get("enabled") is False:
        return None

    spec = VIRTUAL_LAYER_SPECS[fab_key]
    raw_color = style_sec.get("color") or style_sec.get("stroke") or spec.default_colour
    paint = (
        str(raw_color)
        if isinstance(raw_color, str) and raw_color.strip()
        else spec.default_colour
    )

    view = fab_view if fab_view is not None else KiCadFabView(pcb)
    src_path = getattr(pcb, "source_path", None)
    vopts = build_pcb_svg_virtual_options(
        config,
        pcb_path=src_path,
        view_virtual_layers=view_virtual_layers,
        excluded_designators=excluded_designators,
    )
    vopts = _merge_pin1_pcb_svg_options(
        vopts,
        view,
        styles=styles,
        config=config,
        pin1_config=pin1_config,
    )

    style_overrides: dict[str, VirtualItemStyle] = {}
    if isinstance(style_sec.get("color"), str) and str(style_sec["color"]).strip():
        style_overrides["*"] = VirtualItemStyle(fill=paint, stroke=paint, halo_width_nm=0.0)

    page_opts = SvgWriterOptions(
        origin_nm=(origin[0] * 1_000_000.0, -origin[1] * 1_000_000.0),
        unit_nm=1_000_000.0,
        scale=1.0,
        color=paint,
        annotate=True,
        virtual_options=vopts,
        virtual_style_overrides=style_overrides,
    )
    elements = svg_virtual_layer_elements(view, fab_key, page_opts)
    if not elements:
        return None

    placements = view.placements()
    comp_by_id = {c.id: c for c in placements}
    comp_ids = set(comp_by_id)

    wrapper_svg = f'<svg xmlns="{_SVG_NS}">' + "".join(elements) + "</svg>"
    parsed_root = ET.fromstring(wrapper_svg)

    groups: list[tuple[tuple[str, str | None, str] | None, str, list[ET.Element]]] = []
    group_index: dict[tuple[str, str | None, str], int] = {}
    for elem in list(parsed_root):
        raw_id = elem.get("data-id") or ""
        kind = elem.get("data-kind") or "pin1_marker"
        parsed = _parse_pin1_item_id(html.unescape(raw_id), comp_ids) if raw_id else None
        if parsed is None:
            groups.append((None, kind, [elem]))
            continue
        idx = group_index.get(parsed)
        if idx is None:
            group_index[parsed] = len(groups)
            groups.append((parsed, kind, [elem]))
        else:
            groups[idx][2].append(elem)

    group = ET.Element(
        f"{{{_SVG_NS}}}g",
        {
            "id": f"pcb-svg-{token.lower()}",
            "data-layer-token": token,
            "data-layer-key": fab_key,
            "data-feature": "pin1-markers",
            "data-virtual-renderer": "kicad_fab_view",
        },
    )
    raw_opacity = style_sec.get("opacity")
    if isinstance(raw_opacity, (int, float)) and 0.0 <= float(raw_opacity) < 1.0:
        group.set("opacity", f"{float(raw_opacity):g}")

    used_ids: set[str] = set()
    for key, kind, group_elems in groups:
        if key is None:
            group.extend(group_elems)
            continue
        comp_id, tag, pin_name = key
        comp = comp_by_id.get(comp_id)
        designator = comp.designator.strip() if comp is not None else comp_id
        if tag == "diode_A":
            pin_token = f"A-{pin_name}"
            feature = "pin1-diode-label"
            role_attr = ("data-diode-terminal", "A")
        elif tag == "diode_K":
            pin_token = f"K-{pin_name}"
            feature = "pin1-diode-label"
            role_attr = ("data-diode-terminal", "K")
        elif tag in {"cap_pos", "pol_pos"}:
            pin_token = f"pos-{pin_name}"
            feature = "pin1-polarity-label"
            role_attr = ("data-polarity", "+")
        elif tag in {"cap_neg", "pol_neg"}:
            pin_token = f"neg-{pin_name}"
            feature = "pin1-polarity-label"
            role_attr = ("data-polarity", "-")
        else:
            pin_token = pin_name
            feature = "pin1-marker"
            role_attr = None

        base_id = f"pin1-{_safe_svg_id(designator)}-{_safe_svg_id(pin_token)}"
        dom_id = base_id
        suffix = 1
        while dom_id in used_ids:
            suffix += 1
            dom_id = f"{base_id}-{suffix}"
        used_ids.add(dom_id)

        meta: dict[str, str] = {
            "id": dom_id,
            "data-primitive": "pin1-marker",
            "data-feature": feature,
            "data-component": designator,
            "data-component-designator": designator,
            "data-pad-designator": pin_name,
        }
        if role_attr is not None:
            meta[role_attr[0]] = role_attr[1]

        first_tag = group_elems[0].tag.rsplit("}", 1)[-1]
        is_simple_dot = (
            len(group_elems) == 1
            and first_tag == "circle"
            and kind == "pin1_marker"
            and tag is None
            and not is_grid_pad_designator(pin_name)
        )
        if is_simple_dot:
            circle = group_elems[0]
            for k, v in meta.items():
                circle.set(k, v)
            raw_r = circle.get("r")
            if raw_r is not None:
                try:
                    circle.set("data-dot-diameter-mm", f"{2.0 * float(raw_r):.4f}".rstrip("0").rstrip("."))
                except ValueError:
                    pass
            group.append(circle)
        else:
            sub = ET.Element(f"{{{_SVG_NS}}}g", meta)
            for child in group_elems:
                if child.tag.rsplit("}", 1)[-1] == "circle":
                    raw_r = child.get("r")
                    if raw_r is not None:
                        try:
                            sub.set(
                                "data-dot-diameter-mm",
                                f"{2.0 * float(raw_r):.4f}".rstrip("0").rstrip("."),
                            )
                        except ValueError:
                            pass
                sub.append(child)
            group.append(sub)

    return group if len(group) else None


__all__ = [
    "FABVIEW_VIRTUAL_TOKENS",
    "build_pcb_svg_virtual_options",
    "render_fabview_pin1_layer_group",
    "render_fabview_virtual_layer_group",
    "resolve_pcb_svg_virtual_settings",
]
