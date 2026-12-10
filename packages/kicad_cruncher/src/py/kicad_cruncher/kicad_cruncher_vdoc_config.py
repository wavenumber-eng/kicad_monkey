"""Configuration model and commented template for ``kcr vdoc`` (virtual layer baking).

Schema id: ``kicad_cruncher.vdoc_config.a0``.
Maps canonical FabView virtual layers onto KiCad ``F.Fab`` / ``B.Fab`` /
``User.1``..``User.9`` / ``Eco1.User``..``Eco2.User`` documentation layers via
three built-in presets (``fab``, ``fab_outlines``, ``user_only``) or explicit
per-layer overrides, while sharing the PCB documentation cleanup engine with
``kcr pcb clean`` and inheriting ``virtual_layers`` settings from a sibling
``fab.jsonc`` when present.
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path

from kicad_monkey.fab.virtual import (
    DEFAULT_KICAD_VIRTUAL_LAYER_MAP,
    DEFAULT_VDOC_LAYER_PRESET,
    canonical_virtual_layer_key,
    normalize_vdoc_preset,
    resolve_vdoc_preset_layer_map,
)

from kicad_cruncher.config_json import load_json_config

VDOC_CONFIG_FILENAME = "vdoc.jsonc"
VDOC_CONFIG_SCHEMA = "kicad_cruncher.vdoc_config.a0"

DEFAULT_VDOC_LAYER_MAP: dict[str, str] = dict(DEFAULT_KICAD_VIRTUAL_LAYER_MAP)
DEFAULT_VDOC_PCB_LAYERS: tuple[str, ...] = (
    "CUTOUTS",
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
    "ASSEMBLY_OUTLINES_TOP",
    "ASSEMBLY_OUTLINES_BOTTOM",
    "ASSEMBLY_DESIGNATORS_TOP",
    "ASSEMBLY_DESIGNATORS_BOTTOM",
)

DEFAULT_VDOC_CLEAN_LAYERS: tuple[str, ...] = ("target", "F.Fab", "B.Fab", "User.*")
DEFAULT_VDOC_CLEAN_EXCLUDE_LAYERS: tuple[str, ...] = (
    "F.Cu",
    "B.Cu",
    "In*.Cu",
    "Edge.Cuts",
    "*.SilkS",
    "*.Mask",
    "*.Paste",
    "*.CrtYd",
)


def default_vdoc_layers_for_preset(preset: str | None = None) -> dict[str, str]:
    """Return the default 15-layer map for ``preset`` (``user_only``, ``fab_outlines``, ``fab``)."""
    full = resolve_vdoc_preset_layer_map(preset)
    return {k: full[k] for k in DEFAULT_VDOC_PCB_LAYERS}


@dataclass(frozen=True, slots=True)
class VdocCleanConfig:
    """Cleanup policy run by ``kcr vdoc`` through the shared ``pcb clean`` engine."""

    enabled: bool = True
    layers: tuple[str, ...] = DEFAULT_VDOC_CLEAN_LAYERS
    exclude_layers: tuple[str, ...] = DEFAULT_VDOC_CLEAN_EXCLUDE_LAYERS
    footprint_graphics: bool = True
    board_graphics: bool = True
    generated_graphics: bool = True
    hide_reference_fields: bool = True
    hide_value_fields: bool = True
    reset_user_layer_names: bool = True


@dataclass(frozen=True, slots=True)
class VdocConfig:
    """Resolved configuration for ``kcr vdoc``."""

    layer_preset: str = DEFAULT_VDOC_LAYER_PRESET
    layers: dict[str, str] = field(default_factory=lambda: default_vdoc_layers_for_preset())
    backup: bool = True
    clear_existing: bool = True
    rename_user_layers: bool = True
    clean: VdocCleanConfig = field(default_factory=VdocCleanConfig)
    virtual_layers: dict[str, object] = field(default_factory=dict)


def _coerce_str_tuple(raw: object, fallback: tuple[str, ...], *, label: str) -> tuple[str, ...]:
    if raw is None:
        return fallback
    if isinstance(raw, str):
        tok = raw.strip()
        return (tok,) if tok else ()
    if isinstance(raw, Sequence):
        return tuple(str(item).strip() for item in raw if str(item).strip())
    raise ValueError(f"{label} must be a list of layer patterns")


def _parse_clean_config(raw_clean: object, path: Path) -> VdocCleanConfig:
    if raw_clean is None:
        return VdocCleanConfig()
    if isinstance(raw_clean, bool):
        return VdocCleanConfig(enabled=raw_clean)
    if not isinstance(raw_clean, Mapping):
        raise ValueError(f"{path}: 'clean' must be a boolean or object")
    defaults = VdocCleanConfig()
    return VdocCleanConfig(
        enabled=bool(raw_clean.get("enabled", defaults.enabled)),
        layers=_coerce_str_tuple(
            raw_clean.get("layers"), defaults.layers, label=f"{path}: clean.layers"
        ),
        exclude_layers=_coerce_str_tuple(
            raw_clean.get("exclude_layers"),
            defaults.exclude_layers,
            label=f"{path}: clean.exclude_layers",
        ),
        footprint_graphics=bool(raw_clean.get("footprint_graphics", defaults.footprint_graphics)),
        board_graphics=bool(raw_clean.get("board_graphics", defaults.board_graphics)),
        generated_graphics=bool(raw_clean.get("generated_graphics", defaults.generated_graphics)),
        hide_reference_fields=bool(
            raw_clean.get("hide_reference_fields", defaults.hide_reference_fields)
        ),
        hide_value_fields=bool(raw_clean.get("hide_value_fields", defaults.hide_value_fields)),
        reset_user_layer_names=bool(
            raw_clean.get("reset_user_layer_names", defaults.reset_user_layer_names)
        ),
    )


def load_vdoc_config(path: Path) -> VdocConfig:
    """Load and validate a ``vdoc.jsonc`` file."""
    raw = load_json_config(path)
    if not isinstance(raw, Mapping):
        raise ValueError(f"{path}: root must be a JSON object")
    schema = raw.get("schema")
    if schema is not None and schema != VDOC_CONFIG_SCHEMA:
        raise ValueError(
            f"{path}: unsupported schema {schema!r} (expected {VDOC_CONFIG_SCHEMA!r})"
        )

    raw_preset = raw.get("layer_preset")
    preset = normalize_vdoc_preset(str(raw_preset) if raw_preset is not None else None)

    raw_layers = raw.get("layers")
    layers: dict[str, str]
    if raw_layers is None:
        layers = default_vdoc_layers_for_preset(preset)
    elif isinstance(raw_layers, Mapping):
        layers = {}
        for raw_key, target in raw_layers.items():
            canonical = canonical_virtual_layer_key(str(raw_key))
            if canonical is None:
                raise ValueError(f"{path}: unknown virtual layer key {raw_key!r}")
            target_name = str(target).strip()
            if not target_name:
                raise ValueError(f"{path}: empty KiCad layer name for {raw_key!r}")
            layers[canonical] = target_name
    else:
        raise ValueError(f"{path}: 'layers' must be an object mapping virtual key -> KiCad layer")

    backup = bool(raw.get("backup", True))
    clear_existing = bool(raw.get("clear_existing", True))
    rename_user_layers = bool(raw.get("rename_user_layers", True))
    clean = _parse_clean_config(raw.get("clean"), path)

    raw_vl = raw.get("virtual_layers")
    if raw_vl is not None and not isinstance(raw_vl, Mapping):
        raise ValueError(f"{path}: 'virtual_layers' must be an object")

    return VdocConfig(
        layer_preset=preset,
        layers=layers,
        backup=backup,
        clear_existing=clear_existing,
        rename_user_layers=rename_user_layers,
        clean=clean,
        virtual_layers=dict(raw_vl) if isinstance(raw_vl, Mapping) else {},
    )


def default_vdoc_config_text() -> str:
    """Return the commented default ``vdoc.jsonc`` template."""
    return """// KiCad Cruncher virtual documentation layer baking configuration (kcr vdoc).
// Inherits shared `virtual_layers` overrides from a sibling `fab.jsonc` when present.
{
  "schema": "kicad_cruncher.vdoc_config.a0",
  "backup": true,
  "clear_existing": true,
  "rename_user_layers": true,

  // Built-in layer layout preset (used when "layers" is omitted, or via CLI --preset):
  //   "user_only"    (default): all virtual layers get dedicated User.1..User.9 layers
  //                             (HLR outlines on User.6/7, designators on User.8/9; F.Fab/B.Fab stay clean).
  //   "fab_outlines"          : F.Fab / B.Fab carry outlines only; designators move to User.6/User.7.
  //   "fab"                   : F.Fab / B.Fab carry BOTH assembly outlines + designators.
  "layer_preset": "user_only",

  // Shared PCB cleanup run before baking (same safe engine as `kcr pcb clean`).
  // Removes legacy footprint/board doc graphics and hides visible Reference/Value fields
  // on cleaned layers without ever deleting mandatory fields, pads, 3D models, copper,
  // Edge.Cuts, silkscreen, mask, paste, or courtyards.
  // Token "target" expands to every KiCad layer targeted by "layers" below.
  "clean": {
    "enabled": true,
    "layers": ["target", "F.Fab", "B.Fab", "User.*"],
    "exclude_layers": ["F.Cu", "B.Cu", "In*.Cu", "Edge.Cuts", "*.SilkS", "*.Mask", "*.Paste", "*.CrtYd"],
    "footprint_graphics": true,
    "board_graphics": true,
    "generated_graphics": true,
    "hide_reference_fields": true,
    "hide_value_fields": true,
    "reset_user_layer_names": true
  },

  // Explicit virtual-to-KiCad layer map (matches the "user_only" preset by default).
  // Delete "layers" to inherit directly from "layer_preset", or customize any target layer.
  "layers": {
    "CUTOUTS": "User.1",
    "PIN1_TOP": "User.2",
    "PIN1_BOTTOM": "User.3",
    "DIODES_TOP": "User.4",
    "DIODES_BOTTOM": "User.5",
    "CAPACITORS_TOP": "User.4",
    "CAPACITORS_BOTTOM": "User.5",
    "INDUCTORS_TOP": "User.4",
    "INDUCTORS_BOTTOM": "User.5",
    "RESISTORS_TOP": "User.4",
    "RESISTORS_BOTTOM": "User.5",
    "ASSEMBLY_OUTLINES_TOP": "User.6",
    "ASSEMBLY_OUTLINES_BOTTOM": "User.7",
    "ASSEMBLY_DESIGNATORS_TOP": "User.8",
    "ASSEMBLY_DESIGNATORS_BOTTOM": "User.9"
    // Additional optional layers:
    // "PAD_LABELS_TOP": "Eco1.User",
    // "PAD_LABELS_BOTTOM": "Eco2.User"
  }
}
"""


def write_default_vdoc_config(path: Path, *, force: bool = False) -> Path:
    """Write the commented default ``vdoc.jsonc`` template."""
    target = path.resolve()
    if target.exists() and not force:
        return target
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(default_vdoc_config_text(), encoding="utf-8", newline="\n")
    return target


__all__ = [
    "DEFAULT_VDOC_CLEAN_EXCLUDE_LAYERS",
    "DEFAULT_VDOC_CLEAN_LAYERS",
    "DEFAULT_VDOC_LAYER_MAP",
    "DEFAULT_VDOC_PCB_LAYERS",
    "VDOC_CONFIG_FILENAME",
    "VDOC_CONFIG_SCHEMA",
    "VdocCleanConfig",
    "VdocConfig",
    "default_vdoc_config_text",
    "default_vdoc_layers_for_preset",
    "load_vdoc_config",
    "write_default_vdoc_config",
]
