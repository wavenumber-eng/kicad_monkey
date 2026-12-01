"""Shared ``fab.jsonc`` configuration loader and commented template for ``kcr fab``.

Schema id: ``kicad_cruncher.fab_config.a0``.
Shares the unified ``virtual_layers`` block with ``kcr vdoc``, ``kcr pcb-svg``,
and ``kcr toon``.
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import Literal

from kicad_cruncher.config_json import load_json_config
from kicad_cruncher.kicad_cruncher_virtual_layers_config import (
    VirtualLayerSettings,
    resolve_virtual_layer_settings,
)

FAB_CONFIG_FILENAME = "fab.jsonc"
FAB_CONFIG_SCHEMA = "kicad_cruncher.fab_config.a0"


@dataclass(frozen=True, slots=True)
class GerberSettings:
    """Gerber output settings inside ``fab.jsonc``."""

    enabled: bool = True
    x2_attributes: bool = True
    datum: Literal["user", "absolute"] = "user"
    decimal_digits: int = 6
    pad_masters: bool = False
    drill_guide: bool = False
    drill_drawing: bool = False
    keepout: bool = False
    profile: bool = True
    profile_cutouts: bool = True
    mechanical_layers: tuple[str, ...] | None = None
    extensions: dict[str, str] = field(default_factory=dict)
    virtual_layers: tuple[str, ...] | None = None


@dataclass(frozen=True, slots=True)
class NcDrillSettings:
    """Excellon NC drill output settings inside ``fab.jsonc``."""

    enabled: bool = True
    datum: Literal["user", "absolute"] = "user"
    decimal_digits: int = 4
    board_edge_rout: bool = False


@dataclass(frozen=True, slots=True)
class Ipc2581Settings:
    """IPC-2581 Rev B output settings inside ``fab.jsonc``."""

    enabled: bool = False
    negative_standoffs: Literal["zero", "as_saved"] = "zero"
    document_layers: tuple[str, ...] | None = None
    virtual_layers: tuple[str, ...] | None = None


@dataclass(frozen=True, slots=True)
class PnpSettings:
    """Pick-and-Place CSV settings inside ``fab.jsonc``."""

    enabled: bool = False
    units: Literal["mm", "mil"] = "mm"


@dataclass(frozen=True, slots=True)
class BomSettings:
    """BOM CSV settings inside ``fab.jsonc``."""

    enabled: bool = False


@dataclass(frozen=True, slots=True)
class MicroStepSettings:
    """Pure-Python Micro-STEP output settings inside ``fab.jsonc``."""

    enabled: bool = False
    layers: tuple[str, ...] | None = None
    include_board_outline: bool = True
    include_cutouts: bool = True
    include_drills: bool = True


@dataclass(frozen=True, slots=True)
class BakeToPcbSettings:
    """Optional ``vdoc`` bake settings invoked via ``kcr fab --bake``."""

    enabled: bool = False
    layers: dict[str, str] = field(default_factory=dict)
    backup: bool = True
    clear_existing: bool = True


@dataclass(frozen=True, slots=True)
class FabSettings:
    """Resolved fabrication settings for ``kcr fab``."""

    gerbers: GerberSettings = field(default_factory=GerberSettings)
    nc_drill: NcDrillSettings = field(default_factory=NcDrillSettings)
    ipc2581: Ipc2581Settings = field(default_factory=Ipc2581Settings)
    pnp: PnpSettings = field(default_factory=PnpSettings)
    bom: BomSettings = field(default_factory=BomSettings)
    micro_step: MicroStepSettings = field(default_factory=MicroStepSettings)
    bake_to_pcb: BakeToPcbSettings = field(default_factory=BakeToPcbSettings)
    virtual_layers: VirtualLayerSettings = field(default_factory=VirtualLayerSettings)


def _as_bool(value: object, default: bool) -> bool:
    if value is None:
        return default
    if isinstance(value, bool):
        return value
    raise ValueError(f"Expected boolean in {FAB_CONFIG_FILENAME}, got {value!r}")


def _as_int(value: object, default: int) -> int:
    if value is None:
        return default
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError(f"Expected integer in {FAB_CONFIG_FILENAME}, got {value!r}")
    return value


def _as_str_tuple(value: object) -> tuple[str, ...] | None:
    if value is None:
        return None
    if isinstance(value, list):
        return tuple(str(v).strip() for v in value if str(v).strip())
    raise ValueError(f"Expected array of strings in {FAB_CONFIG_FILENAME}, got {value!r}")


def _as_str_map(value: object) -> dict[str, str]:
    if value is None:
        return {}
    if not isinstance(value, Mapping):
        raise ValueError(f"Expected object mapping in {FAB_CONFIG_FILENAME}, got {value!r}")
    return {str(k).strip(): str(v).strip() for k, v in value.items() if str(k).strip()}


def load_fab_config(path: Path) -> dict[str, object]:
    """Load and validate a ``fab.jsonc`` file into a raw dict."""
    raw = load_json_config(path)
    if not isinstance(raw, Mapping):
        raise ValueError(f"{path}: root must be a JSON object")
    schema = raw.get("schema")
    if schema is not None and schema != FAB_CONFIG_SCHEMA:
        raise ValueError(
            f"{path}: unsupported schema {schema!r} (expected {FAB_CONFIG_SCHEMA!r})"
        )
    return dict(raw)


def resolve_fab_settings(raw: Mapping[str, object] | None) -> FabSettings:
    """Resolve typed :class:`FabSettings` from a raw JSON/JSONC dict."""
    if not raw:
        return FabSettings()

    raw_gerb = raw.get("gerbers")
    g_map = raw_gerb if isinstance(raw_gerb, Mapping) else {}
    datum_g = str(g_map.get("datum", "user") or "user").strip().lower()
    if datum_g not in ("user", "absolute"):
        raise ValueError(f"gerbers.datum must be 'user' or 'absolute', got {datum_g!r}")
    gerbers = GerberSettings(
        enabled=_as_bool(g_map.get("enabled"), True),
        x2_attributes=_as_bool(g_map.get("x2_attributes"), True),
        datum="absolute" if datum_g == "absolute" else "user",
        decimal_digits=_as_int(g_map.get("decimal_digits"), 6),
        pad_masters=_as_bool(g_map.get("pad_masters"), False),
        drill_guide=_as_bool(g_map.get("drill_guide"), False),
        drill_drawing=_as_bool(g_map.get("drill_drawing"), False),
        keepout=_as_bool(g_map.get("keepout"), False),
        profile=_as_bool(g_map.get("profile"), True),
        profile_cutouts=_as_bool(g_map.get("profile_cutouts"), True),
        mechanical_layers=_as_str_tuple(g_map.get("mechanical_layers")),
        extensions=_as_str_map(g_map.get("extensions")),
        virtual_layers=_as_str_tuple(g_map.get("virtual_layers")),
    )

    raw_drill = raw.get("nc_drill")
    d_map = raw_drill if isinstance(raw_drill, Mapping) else {}
    datum_d = str(d_map.get("datum", "user") or "user").strip().lower()
    if datum_d not in ("user", "absolute"):
        raise ValueError(f"nc_drill.datum must be 'user' or 'absolute', got {datum_d!r}")
    nc_drill = NcDrillSettings(
        enabled=_as_bool(d_map.get("enabled"), True),
        datum="absolute" if datum_d == "absolute" else "user",
        decimal_digits=_as_int(d_map.get("decimal_digits"), 4),
        board_edge_rout=_as_bool(d_map.get("board_edge_rout"), False),
    )

    raw_ipc = raw.get("ipc2581")
    i_map = raw_ipc if isinstance(raw_ipc, Mapping) else {}
    neg_standoffs = str(i_map.get("negative_standoffs", "zero") or "zero").strip().lower()
    if neg_standoffs not in ("zero", "as_saved"):
        raise ValueError(
            f"ipc2581.negative_standoffs must be 'zero' or 'as_saved', got {neg_standoffs!r}"
        )
    ipc2581 = Ipc2581Settings(
        enabled=_as_bool(i_map.get("enabled"), False),
        negative_standoffs="as_saved" if neg_standoffs == "as_saved" else "zero",
        document_layers=_as_str_tuple(i_map.get("document_layers")),
        virtual_layers=_as_str_tuple(i_map.get("virtual_layers")),
    )

    raw_pnp = raw.get("pnp")
    p_map = raw_pnp if isinstance(raw_pnp, Mapping) else {}
    units = str(p_map.get("units", "mm") or "mm").strip().lower()
    if units not in ("mm", "mil"):
        raise ValueError(f"pnp.units must be 'mm' or 'mil', got {units!r}")
    pnp = PnpSettings(
        enabled=_as_bool(p_map.get("enabled"), False),
        units="mil" if units == "mil" else "mm",
    )

    raw_bom = raw.get("bom")
    b_map = raw_bom if isinstance(raw_bom, Mapping) else {}
    bom = BomSettings(enabled=_as_bool(b_map.get("enabled"), False))

    raw_ms = raw.get("micro_step")
    ms_map = raw_ms if isinstance(raw_ms, Mapping) else {}
    micro_step = MicroStepSettings(
        enabled=_as_bool(ms_map.get("enabled"), False),
        layers=_as_str_tuple(ms_map.get("layers")),
        include_board_outline=_as_bool(ms_map.get("include_board_outline"), True),
        include_cutouts=_as_bool(ms_map.get("include_cutouts"), True),
        include_drills=_as_bool(ms_map.get("include_drills"), True),
    )

    raw_bake = raw.get("bake_to_pcb")
    bk_map = raw_bake if isinstance(raw_bake, Mapping) else {}
    bake = BakeToPcbSettings(
        enabled=_as_bool(bk_map.get("enabled"), False),
        layers=_as_str_map(bk_map.get("layers")),
        backup=_as_bool(bk_map.get("backup"), True),
        clear_existing=_as_bool(bk_map.get("clear_existing"), True),
    )

    raw_vl = raw.get("virtual_layers")
    vl_settings = resolve_virtual_layer_settings(
        raw_vl if isinstance(raw_vl, Mapping) else None
    )

    return FabSettings(
        gerbers=gerbers,
        nc_drill=nc_drill,
        ipc2581=ipc2581,
        pnp=pnp,
        bom=bom,
        micro_step=micro_step,
        bake_to_pcb=bake,
        virtual_layers=vl_settings,
    )


def default_virtual_layer_keys(settings: VirtualLayerSettings) -> tuple[str, ...]:
    """Return the canonical virtual layer keys enabled by ``settings``."""
    keys: list[str] = []
    if settings.cutouts.enabled:
        keys.append("CUTOUTS")
    if settings.pin1.enabled:
        keys.extend(("PIN1_TOP", "PIN1_BOTTOM"))
    if settings.diodes.enabled:
        keys.extend(("DIODES_TOP", "DIODES_BOTTOM"))
    if settings.capacitors.enabled:
        keys.extend(("CAPACITORS_TOP", "CAPACITORS_BOTTOM"))
    if settings.inductors.enabled:
        keys.extend(("INDUCTORS_TOP", "INDUCTORS_BOTTOM"))
    if settings.resistors.enabled:
        keys.extend(("RESISTORS_TOP", "RESISTORS_BOTTOM"))
    if settings.assembly_outlines.enabled:
        keys.extend(("ASSEMBLY_OUTLINES_TOP", "ASSEMBLY_OUTLINES_BOTTOM"))
    if settings.assembly_designators.enabled:
        keys.extend(("ASSEMBLY_DESIGNATORS_TOP", "ASSEMBLY_DESIGNATORS_BOTTOM"))
    if settings.pad_labels.enabled:
        keys.extend(("PAD_LABELS_TOP", "PAD_LABELS_BOTTOM"))
    return tuple(keys)


def default_fab_config_text() -> str:
    """Return the commented default ``fab.jsonc`` template for KiCad boards."""
    return """// KiCad Cruncher fabrication output configuration (kcr fab / gerbz / ipc2581).
// Virtual layer settings here are also inherited by sibling `kcr vdoc`, `kcr pcb-svg`, and `kcr toon`.
{
  "schema": "kicad_cruncher.fab_config.a0",

  "gerbers": {
    "enabled": true,
    "x2_attributes": true,
    "datum": "user",
    "decimal_digits": 6,
    "profile": true,
    // Draw cutout hatching and "CUTOUT" callouts on the board profile film (.GM)
    "profile_cutouts": true
    // "extensions": { "PROFILE": "GKO" },
    // "virtual_layers": ["CUTOUTS", "PIN1_TOP", "PIN1_BOTTOM", "DIODES_TOP", "DIODES_BOTTOM"]
  },

  "nc_drill": {
    "enabled": true,
    "datum": "user",
    "decimal_digits": 4,
    "board_edge_rout": false
  },

  "ipc2581": {
    "enabled": false,
    "negative_standoffs": "zero"
  },

  "pnp": {
    "enabled": false,
    "units": "mm"
  },

  "bom": {
    "enabled": false
  },

  "micro_step": {
    "enabled": false,
    "include_board_outline": true,
    "include_cutouts": true,
    "include_drills": true
  },

  // Shared virtual fab layers (17 canonical layers).
  // Component overrides and KiCad footprint properties (PIN1_PAD, CATHODE_PAD,
  // DIODE_TYPE, POSITIVE_PAD, INDUCTOR_POLARITY_PAD, RESISTOR_STYLE, etc.)
  // are resolved uniformly across Gerber, IPC-2581, vdoc, pcb-svg, and toon.
  "virtual_layers": {
    "font_mode": "stroke",
    "stroke_font": "default",
    "dnp_mode": "omit",
    "cutouts": {
      "enabled": true,
      "on_profile": true,
      "scope": "interior",
      "hatch": true,
      "hatch_angle_deg": 45.0,
      "hatch_pitch_mm": 1.0,
      "label": "CUTOUT"
    },
    "pin1": {
      "enabled": true,
      "style": "dot",
      "diode_ak_labels": true,
      "cap_polarity_labels": true,
      "inductor_polarity_markers": true
    },
    "diodes": {
      "enabled": true,
      "color_mode": "shaded"
    },
    "capacitors": {
      "enabled": false,
      "visibility_mode": "polarized_only"
    },
    "inductors": {
      "enabled": false,
      "visibility_mode": "polarized_only"
    },
    "resistors": {
      "enabled": false,
      "style": "zigzag"
    },
    "assembly_outlines": {
      "enabled": true,
      "detail": "simple"
      // Exclude mating/clearance STEP models from HLR outlines while keeping them in 3D:
      // "exclude_models": ["*clearance*", "*mating*"],
      // "overrides": { "J3": { "exclude_models": ["*mating*"] } }
    },
    "assembly_designators": {
      "enabled": true,
      // Minimum aspect ratio (long/short) before oblique parts (e.g. 45°) rotate off horizontal
      "oblique_min_aspect_ratio": 1.2
    },
    "pad_labels": {
      "enabled": false
    }
  }
}
"""


def write_fab_config_template(path: Path, *, force: bool = False) -> Path:
    """Write the commented default ``fab.jsonc`` template."""
    target = path.resolve()
    if target.exists() and not force:
        return target
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(default_fab_config_text(), encoding="utf-8", newline="\n")
    return target


__all__ = [
    "FAB_CONFIG_FILENAME",
    "FAB_CONFIG_SCHEMA",
    "BakeToPcbSettings",
    "BomSettings",
    "FabSettings",
    "GerberSettings",
    "Ipc2581Settings",
    "MicroStepSettings",
    "NcDrillSettings",
    "PnpSettings",
    "default_fab_config_text",
    "default_virtual_layer_keys",
    "load_fab_config",
    "resolve_fab_settings",
    "write_fab_config_template",
]
