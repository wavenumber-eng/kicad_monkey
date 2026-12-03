"""A0 config model for KiCad PCB SVG layer/view rendering."""

from __future__ import annotations

import copy
import importlib.resources
import json
import logging
import math
from collections.abc import Mapping
from dataclasses import dataclass, field
from functools import cache
from pathlib import Path

from kicad_cruncher.config_json import _strip_jsonc_comments

log = logging.getLogger(__name__)

PCB_SVG_CONFIG_FILENAME = "pcb.svg.config"
PCB_SVG_CONFIG_SCHEMA = "kicad_cruncher.pcb_svg.config.a0"
PCB_DEFAULT_SVG_SCALE = 10.0
# The one source of pcb-svg's defaults and of the config it writes, comments
# included; Rust reads the same file. The written config swaps in its components.
PCB_SVG_DEFAULT_CONFIG_RESOURCE = "pcb.svg.default.jsonc"


@cache
def pcb_svg_default_config_text() -> str:
    """The default pcb-svg config's text, as written for a new config."""
    resource = importlib.resources.files("kicad_cruncher") / "resources"
    return (resource / PCB_SVG_DEFAULT_CONFIG_RESOURCE).read_text(encoding="utf-8")


@cache
def _default_pcb_svg_config_json() -> str:
    data = json.loads(_strip_jsonc_comments(pcb_svg_default_config_text()))
    return json.dumps(data)


def default_pcb_svg_config_data() -> dict[str, object]:
    """The default pcb-svg config, parsed; a fresh copy each call."""
    return json.loads(_default_pcb_svg_config_json())


def overlay_pcb_svg_config(base: dict[str, object], authored: Mapping[str, object]) -> None:
    """Merge ``authored`` over ``base`` as Rust's ``config::overlay``.

    Objects merge key by key, anything else replaces; setting ``stroke_width_mm``
    without ``stroke_width_pct`` drops the base's percentage.
    """
    for key, value in authored.items():
        if key == "stroke_width_mm" and "stroke_width_pct" not in authored:
            base.pop("stroke_width_pct", None)
        target = base.get(key)
        if isinstance(target, dict) and isinstance(value, Mapping):
            overlay_pcb_svg_config(target, value)
        else:
            base[key] = copy.deepcopy(value)


PCB_SVG_CANVAS_BOUNDS_MODES = frozenset({"board_outline", "all_geometry"})
PCB_SVG_COMPONENT_PROJECTION_MODES = frozenset(
    {"detail", "outline", "bounding_box", "model_bounds", "pad_bounds", "pad_shape", "none"}
)
PCB_SVG_COMPONENT_SIDES = frozenset({"top", "bottom"})
PCB_SVG_ASSEMBLY_VIRTUAL_LAYERS = frozenset(
    {
        "ASSEMBLY_HLR_TOP",
        "ASSEMBLY_HLR_BOTTOM",
        "ASSEMBLY_HLR_TOP_OUTLINE",
        "ASSEMBLY_HLR_TOP_DETAIL",
        "ASSEMBLY_HLR_BOTTOM_OUTLINE",
        "ASSEMBLY_HLR_BOTTOM_DETAIL",
        "ASSEMBLY_BOUNDS_TOP_MODEL",
        "ASSEMBLY_BOUNDS_BOTTOM_MODEL",
        "ASSEMBLY_BOUNDS_TOP_PADS",
        "ASSEMBLY_BOUNDS_BOTTOM_PADS",
    }
)
PCB_SVG_SPECIAL_LAYERS = frozenset(
    {
        "BOARD_OUTLINE",
        "BOARD_CUTOUTS",
        "VIRTUAL_CUTOUTS",
        "DRILLS",
        "SLOTS",
        *PCB_SVG_ASSEMBLY_VIRTUAL_LAYERS,
        "ASSEMBLY_OUTLINES_TOP",
        "ASSEMBLY_OUTLINES_BOTTOM",
        "ASSEMBLY_DESIGNATORS_TOP",
        "ASSEMBLY_DESIGNATORS_BOTTOM",
        "PIN1_TOP",
        "PIN1_BOTTOM",
        "DIODES_TOP",
        "DIODES_BOTTOM",
        "CAPACITORS_TOP",
        "CAPACITORS_BOTTOM",
        "INDUCTORS_TOP",
        "INDUCTORS_BOTTOM",
        "RESISTORS_TOP",
        "RESISTORS_BOTTOM",
        "PAD_LABELS_TOP",
        "PAD_LABELS_BOTTOM",
    }
)
_STYLE_ORDER = (
    "board_substrate",
    "board_outline",
    "board_cutouts",
    "drills",
    "slots",
    "soldermask_film",
    "copper_traces",
    "vias",
    "copper_polygons",
    "smd_pads",
    "through_hole_pads",
    "silkscreen_component_graphics",
    "silkscreen_designators",
    "silkscreen_board_graphics",
    "pin1_marker",
    "assembly_designators",
    "keepout",
    "assembly_hlr",
    "illustration",
)

_KICAD_PHYSICAL_LAYER_ALIASES = {
    "TOP": "F.Cu",
    "BOTTOM": "B.Cu",
    "TOP_COPPER": "F.Cu",
    "BOTTOM_COPPER": "B.Cu",
    "TOPOVERLAY": "F.SilkS",
    "BOTTOMOVERLAY": "B.SilkS",
    "TOP_SILK": "F.SilkS",
    "BOTTOM_SILK": "B.SilkS",
    "TOP_SILKSCREEN": "F.SilkS",
    "BOTTOM_SILKSCREEN": "B.SilkS",
    "TOPPASTE": "F.Paste",
    "BOTTOMPASTE": "B.Paste",
    "TOP_PASTE": "F.Paste",
    "BOTTOM_PASTE": "B.Paste",
    "TOPSOLDER": "F.Mask",
    "BOTTOMSOLDER": "B.Mask",
    "TOP_MASK": "F.Mask",
    "BOTTOM_MASK": "B.Mask",
    "BOARD_OUTLINE": "Edge.Cuts",
    "OUTLINE": "Edge.Cuts",
    "BOARD_PROFILE": "Edge.Cuts",
    "COMMENTS": "Cmts.User",
    "DRAWINGS": "Dwgs.User",
    "USER_COMMENTS": "Cmts.User",
    "USER_DRAWINGS": "Dwgs.User",
    "USER_ECO1": "Eco1.User",
    "USER_ECO2": "Eco2.User",
    "ECO1_USER": "Eco1.User",
    "ECO2_USER": "Eco2.User",
}

_KICAD_CANONICAL_LAYER_BY_UPPER = {
    "F.CU": "F.Cu",
    "B.CU": "B.Cu",
    "F.SILKS": "F.SilkS",
    "B.SILKS": "B.SilkS",
    "F.FAB": "F.Fab",
    "B.FAB": "B.Fab",
    "F.PASTE": "F.Paste",
    "B.PASTE": "B.Paste",
    "F.MASK": "F.Mask",
    "B.MASK": "B.Mask",
    "EDGE.CUTS": "Edge.Cuts",
    "CMTS.USER": "Cmts.User",
    "DWGS.USER": "Dwgs.User",
    "ECO1.USER": "Eco1.User",
    "ECO2.USER": "Eco2.User",
}


def _coerce_bool(value: object, default: bool) -> bool:
    if value is None:
        return default
    if isinstance(value, bool):
        return value
    if isinstance(value, int | float):
        return bool(value)
    if isinstance(value, str):
        normalized = value.strip().lower()
        if normalized in {"1", "true", "yes", "on"}:
            return True
        if normalized in {"0", "false", "no", "off"}:
            return False
    raise ValueError(f"Invalid boolean value in pcb-svg config: {value!r}")


def _coerce_float(value: object, default: float) -> float:
    if value is None:
        return float(default)
    if not isinstance(value, int | float | str):
        raise ValueError(f"Invalid numeric value in pcb-svg config: {value!r}")
    try:
        return float(value)
    except (TypeError, ValueError) as exc:
        raise ValueError(f"Invalid numeric value in pcb-svg config: {value!r}") from exc


def _coerce_nonnegative_float(value: object, default: float, *, field_name: str) -> float:
    result = _coerce_float(value, default)
    if result < 0.0:
        raise ValueError(f"pcb-svg config field '{field_name}' must be non-negative")
    return result


def _coerce_optional_str(value: object) -> str | None:
    if value is None:
        return None
    text = str(value).strip()
    return text or None


def _coerce_object_mapping(value: object, *, field_name: str) -> dict[str, object] | None:
    if value is None:
        return None
    if not isinstance(value, Mapping):
        raise ValueError(f"pcb-svg config field '{field_name}' must be an object")
    return {str(key): item for key, item in value.items()}


def _coerce_str_list(value: object, *, field_name: str) -> list[str]:
    if value is None:
        return []
    if not isinstance(value, list):
        raise ValueError(f"pcb-svg config field '{field_name}' must be an array")
    result: list[str] = []
    for item in value:
        text = str(item).strip()
        if text:
            result.append(normalize_layer_token(text))
    return result


def _coerce_raw_str_list(
    value: object,
    default: list[str],
    *,
    field_name: str,
) -> list[str]:
    if value is None:
        return list(default)
    if not isinstance(value, list):
        raise ValueError(f"pcb-svg config field '{field_name}' must be an array")
    return [str(item).strip() for item in value if str(item).strip()]


def _coerce_selector_list(
    value: object,
    default: list[str],
    *,
    field_name: str,
) -> list[str]:
    if value is None:
        return list(default)
    raw_items: list[object]
    if isinstance(value, str):
        raw_items = [value]
    elif isinstance(value, list):
        raw_items = value
    else:
        raise ValueError(f"pcb-svg config field '{field_name}' must be a string or an array")
    selectors: list[str] = []
    for item in raw_items:
        for token in str(item).split(","):
            text = token.strip()
            if text:
                selectors.append(text.upper())
    return selectors


def _coerce_projection_mode(value: object, default: str, *, field_name: str) -> str:
    raw = str(value or default).strip().lower().replace("-", "_")
    aliases = {
        "bbox": "bounding_box",
        "box": "bounding_box",
        "bounds": "bounding_box",
        "model-bounds": "model_bounds",
        "model_bbox": "model_bounds",
        "model-bbox": "model_bounds",
        "pad_bounds": "pad_bounds",
        "pad-bounds": "pad_bounds",
        "pad-bbox": "pad_bounds",
        "off": "none",
        "disabled": "none",
    }
    mode = aliases.get(raw, raw)
    if mode not in PCB_SVG_COMPONENT_PROJECTION_MODES:
        raise ValueError(
            f"pcb-svg config field '{field_name}' must be one of: "
            + ", ".join(sorted(PCB_SVG_COMPONENT_PROJECTION_MODES))
        )
    return mode


def _coerce_component_side(value: object, *, field_name: str) -> str | None:
    raw = str(value or "").strip().lower()
    if not raw:
        return None
    aliases = {"toplayer": "top", "bottomlayer": "bottom"}
    side = aliases.get(raw.replace("_", "").replace("-", ""), raw)
    if side not in PCB_SVG_COMPONENT_SIDES:
        raise ValueError(f"pcb-svg config field '{field_name}' must be 'top' or 'bottom'")
    return side


def normalize_layer_token(value: str) -> str:
    """Normalize a config layer token while preserving KiCad layer spelling."""
    token = value.strip()
    if not token:
        raise ValueError("Empty layer token in pcb-svg config")
    upper = token.upper().replace(" ", "_").replace("-", "_")
    synthetic_aliases = {
        "CUTOUTS": "BOARD_CUTOUTS",
        "CUTOUT": "BOARD_CUTOUTS",
        "HLR_TOP": "ASSEMBLY_HLR_TOP",
        "HLR_BOTTOM": "ASSEMBLY_HLR_BOTTOM",
        "HLR_TOP_OUTLINE": "ASSEMBLY_HLR_TOP_OUTLINE",
        "HLR_TOP_DETAIL": "ASSEMBLY_HLR_TOP_DETAIL",
        "HLR_BOTTOM_OUTLINE": "ASSEMBLY_HLR_BOTTOM_OUTLINE",
        "HLR_BOTTOM_DETAIL": "ASSEMBLY_HLR_BOTTOM_DETAIL",
        "MODEL_BOUNDS_TOP": "ASSEMBLY_BOUNDS_TOP_MODEL",
        "MODEL_BOUNDS_BOTTOM": "ASSEMBLY_BOUNDS_BOTTOM_MODEL",
        "PAD_BOUNDS_TOP": "ASSEMBLY_BOUNDS_TOP_PADS",
        "PAD_BOUNDS_BOTTOM": "ASSEMBLY_BOUNDS_BOTTOM_PADS",
        "DESIGNATORS_TOP": "ASSEMBLY_DESIGNATORS_TOP",
        "DESIGNATORS_BOTTOM": "ASSEMBLY_DESIGNATORS_BOTTOM",
        "PIN_1_TOP": "PIN1_TOP",
        "PIN_1_BOTTOM": "PIN1_BOTTOM",
        "POLARITY_TOP": "PIN1_TOP",
        "POLARITY_BOTTOM": "PIN1_BOTTOM",
        "DIODE_TOP": "DIODES_TOP",
        "DIODE_BOTTOM": "DIODES_BOTTOM",
        "CAPACITOR_TOP": "CAPACITORS_TOP",
        "CAPACITOR_BOTTOM": "CAPACITORS_BOTTOM",
        "INDUCTOR_TOP": "INDUCTORS_TOP",
        "INDUCTOR_BOTTOM": "INDUCTORS_BOTTOM",
        "RESISTOR_TOP": "RESISTORS_TOP",
        "RESISTOR_BOTTOM": "RESISTORS_BOTTOM",
        "ASSEMBLY_OUTLINE_TOP": "ASSEMBLY_OUTLINES_TOP",
        "ASSEMBLY_OUTLINE_BOTTOM": "ASSEMBLY_OUTLINES_BOTTOM",
        "PAD_LABEL_TOP": "PAD_LABELS_TOP",
        "PAD_LABEL_BOTTOM": "PAD_LABELS_BOTTOM",
    }
    if upper in synthetic_aliases:
        return synthetic_aliases[upper]
    if upper in PCB_SVG_SPECIAL_LAYERS:
        return upper
    if upper in _KICAD_PHYSICAL_LAYER_ALIASES:
        return _KICAD_PHYSICAL_LAYER_ALIASES[upper]
    dotted_upper = token.upper()
    if dotted_upper in _KICAD_CANONICAL_LAYER_BY_UPPER:
        return _KICAD_CANONICAL_LAYER_BY_UPPER[dotted_upper]
    if upper.startswith("IN") and upper.endswith("_CU"):
        inner = upper[2:-3]
        if inner.isdigit():
            return f"In{inner}.Cu"
    return token


def is_synthetic_layer_token(token: str) -> bool:
    """Return whether a normalized layer token is synthetic."""
    return normalize_layer_token(token) in PCB_SVG_SPECIAL_LAYERS


def physical_layer_from_token(token: str) -> str | None:
    """Return a KiCad physical layer name, or None for synthetic-only layers."""
    normalized = normalize_layer_token(token)
    if normalized == "BOARD_OUTLINE":
        return "Edge.Cuts"
    if normalized in PCB_SVG_SPECIAL_LAYERS:
        return None
    return normalized


def parse_pcb_layer_selector(raw_layers: str | None) -> list[str] | None:
    """Parse comma-separated CLI layer selectors into normalized tokens."""
    if raw_layers is None:
        return None
    tokens = [token.strip() for token in raw_layers.split(",") if token.strip()]
    if not tokens:
        raise ValueError("--layers was provided but no valid layer tokens were found")
    resolved: list[str] = []
    for token in tokens:
        normalized = normalize_layer_token(token)
        if normalized not in resolved:
            resolved.append(normalized)
    return resolved


def default_pcb_svg_styles() -> dict[str, dict[str, object]]:
    """The default A0 style table: ``global.styles`` of ``pcb.svg.default.jsonc``."""
    global_options = default_pcb_svg_config_data()["global"]
    assert isinstance(global_options, dict)
    styles = global_options["styles"]
    assert isinstance(styles, dict)
    return styles


def drop_removed_designator_keys(config: object) -> None:
    """Drop the designator keys the one designator path no longer reads, warning once each.

    ``min_font_size_mm``, ``rotation_aspect_threshold`` and ``rotation_direction``
    go from global and view ``styles.assembly_designators``, their
    ``selector_overrides`` and ``components.<ref>.assembly_designators``; a config
    that sets them still loads.
    """
    from .kicad_cruncher_pcb_designator_layout import REMOVED_KEYS

    if not isinstance(config, dict):
        return
    styles = []
    for owner in [config.get("global"), *(config.get("views") or [])]:
        if isinstance(owner, dict) and isinstance(owner.get("styles"), dict):
            styles.append(owner["styles"].get("assembly_designators"))
    components = config.get("components")
    if isinstance(components, dict):
        styles.extend(
            component.get("assembly_designators")
            for component in components.values()
            if isinstance(component, dict)
        )
    for style in list(styles):
        if isinstance(style, dict) and isinstance(style.get("selector_overrides"), dict):
            styles.extend(style["selector_overrides"].values())
    met = []
    clamped: list[str] = []
    for style in styles:
        if not isinstance(style, dict):
            continue
        for key in REMOVED_KEYS:
            if key in style:
                del style[key]
                if key not in met:
                    met.append(key)
        ratio = style.get("box_fill_ratio")
        if type(ratio) in (int, float) and math.isfinite(ratio) and not 0.05 <= ratio <= 1:
            text = str(int(ratio)) if float(ratio).is_integer() else repr(float(ratio))
            if text not in clamped:
                clamped.append(text)
    for key in met:
        log.warning("assembly_designators.%s is no longer used; ignored", key)
    # Labels clamp box_fill_ratio to 0.05..1 (fill_ratio); each value outside warns once, as Rust.
    for text in clamped:
        log.warning("assembly_designators.box_fill_ratio %s is outside 0.05 to 1; clamped", text)


def _validate_curve_style_fields(style: Mapping[str, object], *, prefix: str) -> None:
    if "line_mode" in style and style["line_mode"] is not None:
        raw_mode = style["line_mode"]
        if not isinstance(raw_mode, str) or raw_mode.strip().lower() not in {
            "lines",
            "arcs",
            "curves",
        }:
            raise ValueError(
                f"{prefix}.line_mode must be one of ['arcs', 'curves', 'lines'], got {raw_mode!r}"
            )
    if "arc_tolerance_mm" in style and style["arc_tolerance_mm"] is not None:
        raw_tol = style["arc_tolerance_mm"]
        if isinstance(raw_tol, bool) or not isinstance(raw_tol, int | float):
            raise ValueError(
                f"{prefix}.arc_tolerance_mm must be a positive number, got {raw_tol!r}"
            )
        tol = float(raw_tol)
        if not math.isfinite(tol) or tol < 1e-6 or tol > 1.0:
            raise ValueError(
                f"{prefix}.arc_tolerance_mm must be finite in [1e-6, 1.0], got {raw_tol!r}"
            )


def merge_pcb_svg_styles(
    base: dict[str, dict[str, object]],
    override: Mapping[str, object] | None,
) -> dict[str, dict[str, object]]:
    """Merge an A0 style table while preserving default and extra style keys."""
    merged = {name: dict(base.get(name, {})) for name in _STYLE_ORDER}
    for name, raw_base in base.items():
        if name not in merged and isinstance(raw_base, Mapping):
            merged[str(name)] = dict(raw_base)
    if override:
        for name, raw_style in override.items():
            if not isinstance(raw_style, dict):
                raise ValueError(f"pcb-svg style '{name}' must be an object")
            target = merged.setdefault(str(name), {})
            if name == "assembly_designators":
                from .kicad_cruncher_label_style import merge_label_style

                merged[str(name)] = merge_label_style(target, raw_style)
            else:
                target.update(raw_style)
    for style_name in ("illustration", "assembly_hlr"):
        if style_name in merged:
            _validate_curve_style_fields(merged[style_name], prefix=f"styles.{style_name}")
    return merged


@dataclass(slots=True)
class _PcbSvgCanvasConfig:
    bounds: str = "board_outline"
    margin_mm: float = 1.0

    @classmethod
    def from_dict(cls, data: dict[str, object] | None) -> _PcbSvgCanvasConfig:
        if data is None:
            return cls()
        bounds = str(data.get("bounds", "board_outline") or "board_outline").strip().lower()
        aliases = {
            "board": "board_outline",
            "outline": "board_outline",
            "board_profile": "board_outline",
            "all": "all_geometry",
            "rendered_view": "all_geometry",
            "rendered_geometry": "all_geometry",
        }
        bounds = aliases.get(bounds, bounds)
        if bounds not in PCB_SVG_CANVAS_BOUNDS_MODES:
            raise ValueError(
                "pcb-svg config field 'global.canvas.bounds' must be "
                "'board_outline' or 'all_geometry'"
            )
        return cls(
            bounds=bounds,
            margin_mm=_coerce_nonnegative_float(
                data.get("margin_mm"),
                1.0,
                field_name="global.canvas.margin_mm",
            ),
        )

    def to_dict(self) -> dict[str, object]:
        return {"bounds": self.bounds, "margin_mm": self.margin_mm}


@dataclass(slots=True)
class _PcbSvgGlobalConfig:
    pcbdoc: str | None = None
    canvas: _PcbSvgCanvasConfig = field(default_factory=_PcbSvgCanvasConfig)
    include_metadata: bool = True
    show_empty_layers: bool = False
    clip_to_outline: bool = True
    clip_holes_from_copper: bool = True
    mirror_bottom_view: bool = True
    svg_scale: float = PCB_DEFAULT_SVG_SCALE
    svg_size_unit: str = ""
    clean_output: bool = False
    styles: dict[str, dict[str, object]] = field(default_factory=default_pcb_svg_styles)

    @classmethod
    def from_dict(cls, data: dict[str, object] | None) -> _PcbSvgGlobalConfig:
        if data is None:
            return cls()
        default = cls()
        return cls(
            pcbdoc=_coerce_optional_str(data.get("pcbdoc")),
            canvas=_PcbSvgCanvasConfig.from_dict(
                _coerce_object_mapping(data.get("canvas"), field_name="global.canvas")
            ),
            include_metadata=_coerce_bool(data.get("include_metadata"), True),
            show_empty_layers=_coerce_bool(data.get("show_empty_layers"), False),
            clip_to_outline=_coerce_bool(data.get("clip_to_outline"), True),
            clip_holes_from_copper=_coerce_bool(data.get("clip_holes_from_copper"), True),
            mirror_bottom_view=_coerce_bool(data.get("mirror_bottom_view"), True),
            svg_scale=_coerce_float(data.get("svg_scale"), default.svg_scale),
            svg_size_unit=str(data.get("svg_size_unit", default.svg_size_unit) or ""),
            clean_output=_coerce_bool(data.get("clean_output"), False),
            styles=merge_pcb_svg_styles(
                default.styles,
                _coerce_object_mapping(data.get("styles"), field_name="global.styles"),
            ),
        )

    def to_dict(self) -> dict[str, object]:
        result: dict[str, object] = {
            "canvas": self.canvas.to_dict(),
            "include_metadata": self.include_metadata,
            "show_empty_layers": self.show_empty_layers,
            "clip_to_outline": self.clip_to_outline,
            "clip_holes_from_copper": self.clip_holes_from_copper,
            "mirror_bottom_view": self.mirror_bottom_view,
            "svg_scale": self.svg_scale,
            "svg_size_unit": self.svg_size_unit,
            "clean_output": self.clean_output,
            "styles": self.styles,
        }
        if self.pcbdoc is not None:
            result["pcbdoc"] = self.pcbdoc
        return result


@dataclass(slots=True)
class _PcbSvgViewConfig:
    name: str
    enabled: bool = True
    group_id: str | None = None
    output_svg: str | None = None
    layers: list[str] = field(default_factory=list)
    mirror: bool | None = None
    assembly_hlr_mode: str = "detail"
    styles: dict[str, dict[str, object]] = field(default_factory=dict)
    pin1: _PcbSvgPin1Config | None = None
    virtual_layers: dict[str, object] = field(default_factory=dict)
    description: str | None = None

    @classmethod
    def from_dict(cls, data: dict[str, object]) -> _PcbSvgViewConfig:
        if not isinstance(data, dict):
            raise ValueError("Each item in pcb-svg config 'views' must be an object")
        name = _coerce_optional_str(data.get("name"))
        if not name:
            raise ValueError("Each pcb-svg view must include a non-empty 'name'")
        mode = str(data.get("assembly_hlr_mode", "detail") or "detail").lower()
        aliases = {
            "bounding-box": "bounding_box",
            "bbox": "bounding_box",
            "box": "bounding_box",
            "model-bounds": "model_bounds",
            "model-bbox": "model_bounds",
            "pad-bounds": "pad_bounds",
            "pad-bbox": "pad_bounds",
            "off": "none",
        }
        mode = aliases.get(mode, mode)
        if mode not in PCB_SVG_COMPONENT_PROJECTION_MODES:
            raise ValueError(f"Unsupported assembly_hlr_mode {mode!r} for pcb-svg view {name!r}")
        styles = (
            _coerce_object_mapping(
                data.get("styles"),
                field_name=f"views.{name}.styles",
            )
            or {}
        )
        pin1_config = (
            _PcbSvgPin1Config.from_dict(
                _coerce_object_mapping(data.get("pin1"), field_name=f"views.{name}.pin1")
            )
            if data.get("pin1") is not None
            else None
        )
        return cls(
            name=name,
            enabled=_coerce_bool(data.get("enabled"), True),
            group_id=_coerce_optional_str(data.get("group_id")),
            output_svg=_coerce_optional_str(data.get("output_svg")),
            layers=_coerce_str_list(data.get("layers"), field_name=f"views.{name}.layers"),
            mirror=None if data.get("mirror") is None else _coerce_bool(data.get("mirror"), False),
            assembly_hlr_mode=mode,
            styles=merge_pcb_svg_styles({}, styles),
            pin1=pin1_config,
            virtual_layers=(
                _coerce_object_mapping(
                    data.get("virtual_layers"), field_name=f"views.{name}.virtual_layers"
                )
                or {}
            ),
            description=_coerce_optional_str(data.get("description")),
        )

    def resolved_group_id(self) -> str:
        return self.group_id or f"pcb-svg-view-{self.name.replace('_', '-')}"

    def resolved_output_svg(self) -> str:
        return self.output_svg or f"views/{{board}}__{self.name}.svg"

    def to_dict(self) -> dict[str, object]:
        result: dict[str, object] = {
            "name": self.name,
            "enabled": self.enabled,
            "group_id": self.resolved_group_id(),
            "output_svg": self.resolved_output_svg(),
            "layers": list(self.layers),
            "assembly_hlr_mode": self.assembly_hlr_mode,
        }
        if self.mirror is not None:
            result["mirror"] = self.mirror
        if self.styles:
            result["styles"] = self.styles
        if self.pin1 is not None:
            result["pin1"] = self.pin1.to_dict()
        if self.description:
            result["description"] = self.description
        return result


@dataclass(slots=True)
class _PcbSvgAssemblyConfig:
    default_projection: str = "pad_bounds"
    dnp_projection: str = "bounding_box"
    designator_color: str = "#111111"
    dnp_designator_color: str = "#FF0000"

    @classmethod
    def from_dict(cls, data: dict[str, object] | None) -> _PcbSvgAssemblyConfig:
        if data is None:
            return cls()
        return cls(
            default_projection=_coerce_projection_mode(
                data.get("default_projection"),
                "detail",
                field_name="assembly.default_projection",
            ),
            dnp_projection=_coerce_projection_mode(
                data.get("dnp_projection"),
                "bounding_box",
                field_name="assembly.dnp_projection",
            ),
            designator_color=str(data.get("designator_color", "#111111") or "#111111"),
            dnp_designator_color=str(data.get("dnp_designator_color", "#FF0000") or "#FF0000"),
        )

    def to_dict(self) -> dict[str, object]:
        return {
            "default_projection": self.default_projection,
            "dnp_projection": self.dnp_projection,
            "designator_color": self.designator_color,
            "dnp_designator_color": self.dnp_designator_color,
        }


@dataclass(slots=True)
class _PcbSvgDnpConfig:
    color: str = "#FF0000"
    hatch: bool = True
    hatch_spacing_mm: float = 1.5
    hatch_angle_deg: float = 45.0
    hatch_line_width_mm: float = 0.08

    @classmethod
    def from_dict(cls, data: dict[str, object] | None) -> _PcbSvgDnpConfig:
        if data is None:
            return cls()
        return cls(
            color=str(data.get("color", "#FF0000") or "#FF0000"),
            hatch=_coerce_bool(data.get("hatch"), True),
            hatch_spacing_mm=_coerce_float(data.get("hatch_spacing_mm"), 1.5),
            hatch_angle_deg=_coerce_float(data.get("hatch_angle_deg"), 45.0),
            hatch_line_width_mm=_coerce_float(data.get("hatch_line_width_mm"), 0.08),
        )

    def to_dict(self) -> dict[str, object]:
        return {
            "color": self.color,
            "hatch": self.hatch,
            "hatch_spacing_mm": self.hatch_spacing_mm,
            "hatch_angle_deg": self.hatch_angle_deg,
            "hatch_line_width_mm": self.hatch_line_width_mm,
        }


@dataclass(slots=True)
class _PcbSvgDiodeConfig:
    enabled: bool = True
    line_art: bool = True
    marker_color: str = "#FF0000"
    numeric_cathode_pad: str = "2"
    cathode_pad_names: list[str] = field(default_factory=lambda: ["K", "C"])
    designator_prefixes: list[str] = field(default_factory=lambda: ["D", "LED"])
    parameter_terms: list[str] = field(
        default_factory=lambda: ["diode", "schottky", "zener", "tvs", "led"]
    )

    @classmethod
    def from_dict(cls, data: dict[str, object] | None) -> _PcbSvgDiodeConfig:
        default = cls()
        if data is None:
            return default
        return cls(
            enabled=_coerce_bool(data.get("enabled"), default.enabled),
            line_art=_coerce_bool(data.get("line_art"), default.line_art),
            marker_color=str(
                data.get("marker_color", default.marker_color) or default.marker_color
            ),
            numeric_cathode_pad=str(
                data.get("numeric_cathode_pad", default.numeric_cathode_pad)
                or default.numeric_cathode_pad
            ),
            cathode_pad_names=_coerce_raw_str_list(
                data.get("cathode_pad_names"),
                default.cathode_pad_names,
                field_name="diodes.cathode_pad_names",
            ),
            designator_prefixes=_coerce_raw_str_list(
                data.get("designator_prefixes"),
                default.designator_prefixes,
                field_name="diodes.designator_prefixes",
            ),
            parameter_terms=_coerce_raw_str_list(
                data.get("parameter_terms"),
                default.parameter_terms,
                field_name="diodes.parameter_terms",
            ),
        )

    def to_dict(self) -> dict[str, object]:
        return {
            "enabled": self.enabled,
            "line_art": self.line_art,
            "marker_color": self.marker_color,
            "numeric_cathode_pad": self.numeric_cathode_pad,
            "cathode_pad_names": list(self.cathode_pad_names),
            "designator_prefixes": list(self.designator_prefixes),
            "parameter_terms": list(self.parameter_terms),
        }


@dataclass(slots=True)
class _PcbSvgPin1Config:
    exclude_designators: list[str] = field(
        default_factory=lambda: ["R", "C", "L", "F", "FB", "FU", "SW"]
    )
    exclude_designator_prefixes: list[str] = field(default_factory=list)
    exclude_single_pin: bool = True
    label_orientation: str | None = None

    @classmethod
    def from_dict(
        cls,
        data: dict[str, object] | None,
        default: _PcbSvgPin1Config | None = None,
    ) -> _PcbSvgPin1Config:
        default = default or cls()
        if data is None:
            return default
        selectors = _coerce_selector_list(
            data.get("exclude_designators"),
            default.exclude_designators,
            field_name="pin1.exclude_designators",
        )
        prefixes = _coerce_selector_list(
            data.get("exclude_designator_prefixes"),
            default.exclude_designator_prefixes,
            field_name="pin1.exclude_designator_prefixes",
        )
        raw_orient = data.get("label_orientation")
        label_orientation = default.label_orientation
        if raw_orient is not None:
            orient = str(raw_orient).strip().lower()
            if orient not in {"pad", "orthogonal", "upright"}:
                raise ValueError(
                    f"Unsupported pin1.label_orientation {raw_orient!r}; expected pad, orthogonal, or upright."
                )
            label_orientation = orient
        return cls(
            exclude_designators=selectors,
            exclude_designator_prefixes=prefixes,
            exclude_single_pin=_coerce_bool(
                data.get("exclude_single_pin"),
                default.exclude_single_pin,
            ),
            label_orientation=label_orientation,
        )

    def to_dict(self) -> dict[str, object]:
        result: dict[str, object] = {
            "exclude_designators": list(self.exclude_designators),
            "exclude_single_pin": self.exclude_single_pin,
        }
        if self.exclude_designator_prefixes:
            result["exclude_designator_prefixes"] = list(self.exclude_designator_prefixes)
        if self.label_orientation is not None:
            result["label_orientation"] = self.label_orientation
        return result


@dataclass(slots=True)
class _PcbSvgComponentOverride:
    side: str | None = None
    projection: str | None = None
    assembly_hlr: dict[str, object] = field(default_factory=dict)
    assembly_designators: dict[str, object] = field(default_factory=dict)
    illustration: dict[str, object] = field(default_factory=dict)
    pin1_enabled: bool | None = None
    pin1_pad: str | None = None
    cathode_pad: str | None = None
    diode: bool | None = None
    diode_line_art: bool | None = None
    show_designator: bool | None = None

    @classmethod
    def from_dict(cls, designator: str, data: dict[str, object]) -> _PcbSvgComponentOverride:
        illustration = data.get("illustration", {})
        if not isinstance(illustration, dict) or set(illustration) - {"opacity"}:
            raise ValueError(f"components.{designator}.illustration must contain only opacity")
        if "opacity" in illustration:
            opacity = illustration["opacity"]
            if type(opacity) not in (int, float) or not 0 <= opacity <= 1:
                raise ValueError(
                    f"components.{designator}.illustration.opacity must be from 0 to 1"
                )
        assembly_hlr = (
            _coerce_object_mapping(
                data.get("assembly_hlr"),
                field_name=f"components.{designator}.assembly_hlr",
            )
            or {}
        )
        _validate_curve_style_fields(
            assembly_hlr, prefix=f"components.{designator}.assembly_hlr"
        )
        return cls(
            illustration=dict(illustration),
            side=_coerce_component_side(
                data.get("side"),
                field_name=f"components.{designator}.side",
            ),
            projection=(
                None
                if data.get("projection") is None
                else _coerce_projection_mode(
                    data.get("projection"),
                    "detail",
                    field_name=f"components.{designator}.projection",
                )
            ),
            assembly_hlr=assembly_hlr,
            assembly_designators=_coerce_object_mapping(
                data.get("assembly_designators"),
                field_name=f"components.{designator}.assembly_designators",
            )
            or {},
            pin1_enabled=(
                None
                if data.get("pin1_enabled") is None
                else _coerce_bool(data.get("pin1_enabled"), False)
            ),
            pin1_pad=_coerce_optional_str(data.get("pin1_pad")),
            cathode_pad=_coerce_optional_str(data.get("cathode_pad")),
            diode=None if data.get("diode") is None else _coerce_bool(data.get("diode"), False),
            diode_line_art=(
                None
                if data.get("diode_line_art") is None
                else _coerce_bool(data.get("diode_line_art"), False)
            ),
            show_designator=(
                None
                if data.get("show_designator") is None
                else _coerce_bool(data.get("show_designator"), False)
            ),
        )

    def merged(self, over: _PcbSvgComponentOverride) -> _PcbSvgComponentOverride:
        """This override with ``over``'s set fields over it, style keys merged."""
        from .kicad_cruncher_label_style import merge_label_style

        values = {}
        for name in self.__slots__:  # type: ignore[attr-defined]
            mine, theirs = getattr(self, name), getattr(over, name)
            if isinstance(mine, dict):
                if name == "assembly_designators":
                    values[name] = merge_label_style(mine, theirs)
                else:
                    values[name] = {**mine, **theirs}
            else:
                values[name] = mine if theirs is None else theirs
        return _PcbSvgComponentOverride(**values)

    def to_dict(self) -> dict[str, object]:
        result: dict[str, object] = {}
        for key in (
            "side",
            "projection",
            "pin1_enabled",
            "pin1_pad",
            "cathode_pad",
            "diode",
            "diode_line_art",
            "show_designator",
        ):
            value = getattr(self, key)
            if value is not None:
                result[key] = value
        if self.assembly_hlr:
            result["assembly_hlr"] = dict(self.assembly_hlr)
        if self.assembly_designators:
            result["assembly_designators"] = dict(self.assembly_designators)
        if self.illustration:
            result["illustration"] = dict(self.illustration)
        return result


def _coerce_layer_outputs_config(data: dict[str, object]) -> dict[str, object]:
    raw_layer_outputs = data.get("layer_outputs", {})
    if not isinstance(raw_layer_outputs, dict):
        raise ValueError("pcb-svg config field 'layer_outputs' must be an object")
    layer_outputs = dict(raw_layer_outputs)
    if "layers" in layer_outputs and isinstance(layer_outputs["layers"], list):
        layer_outputs["layers"] = [
            normalize_layer_token(str(token)) for token in layer_outputs["layers"]
        ]
    if "include_special_layers" in layer_outputs:
        layer_outputs["include_special_layers"] = _coerce_str_list(
            layer_outputs.get("include_special_layers"),
            field_name="layer_outputs.include_special_layers",
        )
    _coerce_layer_output_booleans(layer_outputs)
    return layer_outputs


def _coerce_layer_output_booleans(layer_outputs: dict[str, object]) -> None:
    for key in (
        "add_edge_cuts_to_physical_layers",
        "add_drills_to_physical_layers",
        "add_slots_to_physical_layers",
        "write_virtual_layers",
    ):
        if key in layer_outputs:
            layer_outputs[key] = _coerce_bool(layer_outputs.get(key), True)


def _coerce_view_configs(data: dict[str, object]) -> list[_PcbSvgViewConfig]:
    raw_views = data.get("views", [])
    if not isinstance(raw_views, list):
        raise ValueError("pcb-svg config field 'views' must be an array")
    return [_PcbSvgViewConfig.from_dict(view) for view in raw_views]


def _coerce_component_overrides(
    data: dict[str, object],
) -> dict[str, _PcbSvgComponentOverride]:
    raw_components = data.get("components", {})
    if raw_components is None:
        raw_components = {}
    if not isinstance(raw_components, dict):
        raise ValueError("pcb-svg config field 'components' must be an object")
    return {
        str(designator): _PcbSvgComponentOverride.from_dict(str(designator), raw)
        for designator, raw in raw_components.items()
        if isinstance(raw, dict)
    }


@dataclass(slots=True)
class _PcbSvgConfig:
    global_options: _PcbSvgGlobalConfig = field(default_factory=_PcbSvgGlobalConfig)
    assembly: _PcbSvgAssemblyConfig = field(default_factory=_PcbSvgAssemblyConfig)
    dnp: _PcbSvgDnpConfig = field(default_factory=_PcbSvgDnpConfig)
    diodes: _PcbSvgDiodeConfig = field(default_factory=_PcbSvgDiodeConfig)
    pin1: _PcbSvgPin1Config = field(default_factory=_PcbSvgPin1Config)
    components: dict[str, _PcbSvgComponentOverride] = field(default_factory=dict)
    layer_outputs: dict[str, object] = field(default_factory=dict)
    views: list[_PcbSvgViewConfig] = field(default_factory=list)
    virtual_layers: dict[str, object] = field(default_factory=dict)
    # The assembly part rules' entries applied in memory beneath ``components``
    # (Toon, which writes none); never written out.
    generated_components: dict[str, _PcbSvgComponentOverride] = field(default_factory=dict)
    _resolved: dict[str, _PcbSvgComponentOverride | None] = field(
        default_factory=dict, repr=False, compare=False
    )
    # The bound board's designators (``set_board_designators``) and the
    # ``components`` keys that are selectors on it.
    _board_designators: frozenset[str] | None = field(default=None, repr=False, compare=False)
    _selectors: list[tuple[str, _PcbSvgComponentOverride]] | None = field(
        default=None, repr=False, compare=False
    )

    def set_generated_components(self, entries: dict[str, _PcbSvgComponentOverride]) -> None:
        self.generated_components = dict(entries)
        self._resolved.clear()

    def set_board_designators(self, designators: frozenset[str]) -> None:
        """Bind the board whose parts the keys resolve for (``board_designators``)."""
        self._board_designators = frozenset(designators)
        self._selectors = None
        self._resolved.clear()

    def is_exact_key(self, key: str) -> bool:
        """A ``components`` key that is a designator on the bound board: it matches
        only that part. Without a bound board no key is known to be one."""
        return self._board_designators is not None and key in self._board_designators

    def key_matches(self, key: str, designator: str) -> bool:
        """A ``components`` or ``selector_overrides`` key for ``designator``: the
        part's own designator, case-sensitively, or a selector that is no
        designator on the board (``selector_matches``)."""
        from .kicad_cruncher_pcb_designator_layout import selector_matches

        if key == designator:
            return True
        return not self.is_exact_key(key) and selector_matches(designator, key)

    def component(self, designator: str) -> _PcbSvgComponentOverride | None:
        """``designator``'s override: its generated entry, then the selector keys
        that match it in file order, then its exact key, each over the last.

        A key that is a designator on the board matches only that part, so a
        generated ``"H"`` never catches HS1 nor ``"J1-2"`` a range; any other
        key is a selector (owner, 2026-11-25).
        """
        if designator in self._resolved:
            return self._resolved[designator]
        from .kicad_cruncher_pcb_designator_layout import selector_matches

        if self._selectors is None:
            self._selectors = [
                (key, override)
                for key, override in self.components.items()
                if not self.is_exact_key(key)
            ]
        layers = [self.generated_components.get(designator)]
        layers.extend(
            override
            for key, override in self._selectors
            if key != designator and selector_matches(designator, key)
        )
        layers.append(self.components.get(designator))
        resolved: _PcbSvgComponentOverride | None = None
        for layer in layers:
            if layer is not None:
                resolved = layer if resolved is None else resolved.merged(layer)
        self._resolved[designator] = resolved
        return resolved

    @classmethod
    def default(cls) -> _PcbSvgConfig:
        """The config ``pcb.svg.default.jsonc`` holds."""
        return cls._build(default_pcb_svg_config_data())

    @classmethod
    def from_dict(cls, data: dict[str, object]) -> _PcbSvgConfig:
        """An authored config over the defaults, as Rust: objects merge key by key,
        and authored views replace the default views."""
        schema = data.get("schema")
        if schema != PCB_SVG_CONFIG_SCHEMA:
            raise ValueError(
                f"pcb-svg config schema must be {PCB_SVG_CONFIG_SCHEMA!r}; got {schema!r}"
            )
        merged = default_pcb_svg_config_data()
        overlay_pcb_svg_config(merged, data)
        if "views" in data:
            merged["views"] = copy.deepcopy(data["views"])
        return cls._build(merged)

    @classmethod
    def _build(cls, data: dict[str, object]) -> _PcbSvgConfig:
        return cls(
            global_options=_PcbSvgGlobalConfig.from_dict(
                _coerce_object_mapping(data.get("global"), field_name="global")
            ),
            assembly=_PcbSvgAssemblyConfig.from_dict(
                _coerce_object_mapping(data.get("assembly"), field_name="assembly")
            ),
            dnp=_PcbSvgDnpConfig.from_dict(
                _coerce_object_mapping(data.get("dnp"), field_name="dnp")
            ),
            diodes=_PcbSvgDiodeConfig.from_dict(
                _coerce_object_mapping(data.get("diodes"), field_name="diodes")
            ),
            pin1=_PcbSvgPin1Config.from_dict(
                _coerce_object_mapping(data.get("pin1"), field_name="pin1")
            ),
            components=_coerce_component_overrides(data),
            layer_outputs=_coerce_layer_outputs_config(data),
            views=_coerce_view_configs(data),
            virtual_layers=(
                _coerce_object_mapping(data.get("virtual_layers"), field_name="virtual_layers")
                or {}
            ),
        )

    def enabled_views(self) -> list[_PcbSvgViewConfig]:
        return [view for view in self.views if view.enabled]

    def resolved_styles_for_view(self, view: _PcbSvgViewConfig) -> dict[str, dict[str, object]]:
        return merge_pcb_svg_styles(self.global_options.styles, view.styles)

    def resolved_pin1_for_view(self, view: _PcbSvgViewConfig) -> _PcbSvgPin1Config:
        return view.pin1 or self.pin1

    def to_dict(self) -> dict[str, object]:
        return {
            "schema": PCB_SVG_CONFIG_SCHEMA,
            "global": self.global_options.to_dict(),
            "assembly": self.assembly.to_dict(),
            "dnp": self.dnp.to_dict(),
            "diodes": self.diodes.to_dict(),
            "pin1": self.pin1.to_dict(),
            "components": {
                designator: override.to_dict()
                for designator, override in sorted(self.components.items())
            },
            "layer_outputs": self.layer_outputs,
            "views": [view.to_dict() for view in self.views],
        }


def resolve_config_output_path(
    output_dir: Path,
    template: str,
    *,
    board: str,
    view: str,
) -> Path:
    """Resolve an output path template under an output directory."""
    rendered = template.format(board=board, view=view)
    path = Path(rendered)
    if path.is_absolute():
        return path
    return output_dir / path


__all__ = [
    "PCB_DEFAULT_SVG_SCALE",
    "PCB_SVG_CONFIG_FILENAME",
    "PCB_SVG_CONFIG_SCHEMA",
    "PCB_SVG_SPECIAL_LAYERS",
    "_PcbSvgConfig",
    "_PcbSvgViewConfig",
    "is_synthetic_layer_token",
    "normalize_layer_token",
    "parse_pcb_layer_selector",
    "physical_layer_from_token",
    "pcb_svg_default_config_text",
    "resolve_config_output_path",
]
