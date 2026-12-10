"""Configuration contract and JSONC loader for KiCad ``step`` and ``glb`` commands."""

from __future__ import annotations

import re
from dataclasses import dataclass
from pathlib import Path
from typing import Literal

from kicad_cruncher.config_json import load_json_config

BOARD_3D_CONFIG_FILENAME = "board-3d.jsonc"
_HEX_COLOUR_RE = re.compile(r"^#[0-9A-Fa-f]{6}$")

DrillMode = Literal["cut", "none"]
StepSchema = Literal["ap214", "ap242"]
GlbCompression = Literal["plain", "draco"]
SurfaceMode = Literal["texture", "geometry"]
MetadataLevel = Literal["minimal", "component"]

_ALLOWED_KEYS = frozenset(
    {
        "$schema",
        "schema",
        "outer_copper",
        "inner_copper",
        "component_copper",
        "board_copper",
        "copper_polygons",
        "via_barrels",
        "drills",
        "silkscreen",
        "designators",
        "footprint_graphics",
        "board_graphics",
        "component_models",
        "exclude_component_models",
        "board_models",
        "embedded_only",
        "mask_color",
        "mask_opacity",
        "step_schema",
        "compression",
        "surface_mode",
        "texture_pixels_per_mm",
        "texture_ppi",
        "texture_max_size",
        "metadata",
        "html_viewer",
    }
)


@dataclass(frozen=True)
class Board3DConfig:
    """Resolved whole-board 3D export settings (shared by ``kcr step`` and ``kcr glb``)."""

    outer_copper: bool = True
    inner_copper: bool | None = None
    component_copper: bool = True
    board_copper: bool = True
    copper_polygons: bool = True
    via_barrels: bool = False
    drills: DrillMode = "cut"
    silkscreen: bool = True
    designators: bool | None = None
    footprint_graphics: bool = True
    board_graphics: bool = True
    component_models: bool = True
    exclude_component_models: tuple[str, ...] = ()
    board_models: bool = True
    embedded_only: bool = False
    mask_color: str | None = None
    mask_opacity: float | None = None
    step_schema: StepSchema = "ap242"
    compression: GlbCompression = "plain"
    surface_mode: SurfaceMode = "texture"
    texture_pixels_per_mm: float | None = None
    texture_ppi: float | None = None
    texture_max_size: int = 4096
    metadata: MetadataLevel = "component"
    html_viewer: bool = False

    def effective_inner_copper(self, *, default: bool = False) -> bool:
        """Resolve ``inner_copper`` with command-specific default (False in both STEP and GLB)."""
        return default if self.inner_copper is None else self.inner_copper

    def effective_designators(self, *, default: bool) -> bool:
        """Resolve ``designators`` with command-specific default (False in STEP, True in GLB)."""
        return default if self.designators is None else self.designators

    def effective_texture_pixels_per_mm(self) -> float:
        """Resolve baked GLB face texture density in pixels per mm (default 40.0)."""
        if self.texture_pixels_per_mm is not None:
            return self.texture_pixels_per_mm
        if self.texture_ppi is not None:
            return self.texture_ppi / 25.4
        return 40.0


def _require_bool(payload: dict[str, object], key: str, default: bool) -> bool:
    if key not in payload:
        return default
    val = payload[key]
    if not isinstance(val, bool):
        raise ValueError(f"{key} must be a boolean")
    return val


def _require_choice(
    payload: dict[str, object],
    key: str,
    choices: tuple[str, ...],
    default: str,
) -> str:
    if key not in payload:
        return default
    val = payload[key]
    if not isinstance(val, str) or val not in choices:
        raise ValueError(f"{key} must be one of {', '.join(choices)}")
    return val


def parse_hex_colour(value: str, *, field_name: str = "mask_color") -> str:
    """Validate and normalize a ``#RRGGBB`` hex colour string."""
    text = value.strip()
    if not _HEX_COLOUR_RE.match(text):
        raise ValueError(f"{field_name} must be in #RRGGBB format, got {value!r}")
    return text.upper()


def parse_opacity(value: object, *, field_name: str = "mask_opacity") -> float:
    """Validate a solder mask opacity in ``[0.0, 1.0]``."""
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{field_name} must be a number between 0 and 1")
    num = float(value)
    if not (0.0 <= num <= 1.0):
        raise ValueError(f"{field_name} must be between 0 and 1, got {num}")
    return num


def load_board_3d_config(
    *,
    explicit_path: Path | None,
    input_path: Path,
) -> tuple[Board3DConfig, Path | None]:
    """Load ``board-3d.jsonc`` from ``explicit_path`` or beside ``input_path``."""
    path = (
        explicit_path
        if explicit_path is not None
        else input_path.with_name(BOARD_3D_CONFIG_FILENAME)
    )
    if not path.exists():
        if explicit_path is not None:
            raise ValueError(f"config file not found: {path}")
        return Board3DConfig(), None

    payload = load_json_config(path)
    unknown = sorted(set(payload.keys()) - _ALLOWED_KEYS)
    if unknown:
        raise ValueError(f"{path}: unknown board-3d setting(s): {', '.join(unknown)}")

    if "schema" in payload and payload["schema"] != "kicad_cruncher.board_3d.config.a0":
        raise ValueError(
            f"{path}: schema must be 'kicad_cruncher.board_3d.config.a0', got {payload['schema']!r}"
        )

    inner_copper: bool | None = None
    if "inner_copper" in payload:
        raw_inner = payload["inner_copper"]
        if not isinstance(raw_inner, bool):
            raise ValueError(f"{path}: inner_copper must be a boolean")
        inner_copper = raw_inner

    designators: bool | None = None
    if "designators" in payload:
        raw_designators = payload["designators"]
        if not isinstance(raw_designators, bool):
            raise ValueError(f"{path}: designators must be a boolean")
        designators = raw_designators

    mask_color: str | None = None
    if "mask_color" in payload:
        raw_color = payload["mask_color"]
        if not isinstance(raw_color, str):
            raise ValueError(f"{path}: mask_color must be a #RRGGBB string")
        mask_color = parse_hex_colour(raw_color, field_name=f"{path}: mask_color")

    mask_opacity: float | None = None
    if "mask_opacity" in payload:
        mask_opacity = parse_opacity(payload["mask_opacity"], field_name=f"{path}: mask_opacity")

    exclude_component_models: tuple[str, ...] = ()
    if "exclude_component_models" in payload:
        raw_ex = payload["exclude_component_models"]
        if not isinstance(raw_ex, list) or not all(
            isinstance(item, str) and item.strip() for item in raw_ex
        ):
            raise ValueError(
                f"{path}: exclude_component_models must be a list of non-empty strings"
            )
        exclude_component_models = tuple(item.strip() for item in raw_ex)

    drills = _require_choice(payload, "drills", ("cut", "none"), "cut")
    step_schema = _require_choice(payload, "step_schema", ("ap214", "ap242"), "ap242")
    compression = _require_choice(payload, "compression", ("plain", "draco"), "plain")
    surface_mode = _require_choice(payload, "surface_mode", ("texture", "geometry"), "texture")
    metadata = _require_choice(payload, "metadata", ("minimal", "component"), "component")

    texture_pixels_per_mm: float | None = None
    if "texture_pixels_per_mm" in payload:
        raw_ppm = payload["texture_pixels_per_mm"]
        if isinstance(raw_ppm, bool) or not isinstance(raw_ppm, (int, float)):
            raise ValueError(f"{path}: texture_pixels_per_mm must be a number in [1, 500]")
        ppm_val = float(raw_ppm)
        if not (1.0 <= ppm_val <= 500.0):
            raise ValueError(
                f"{path}: texture_pixels_per_mm must be between 1 and 500, got {ppm_val}"
            )
        texture_pixels_per_mm = ppm_val

    texture_ppi: float | None = None
    if "texture_ppi" in payload:
        raw_ppi = payload["texture_ppi"]
        if isinstance(raw_ppi, bool) or not isinstance(raw_ppi, (int, float)):
            raise ValueError(f"{path}: texture_ppi must be a number in [25, 12700]")
        ppi_val = float(raw_ppi)
        if not (25.0 <= ppi_val <= 12700.0):
            raise ValueError(f"{path}: texture_ppi must be between 25 and 12700, got {ppi_val}")
        texture_ppi = ppi_val

    if texture_pixels_per_mm is not None and texture_ppi is not None:
        raise ValueError(f"{path}: specify at most one of texture_pixels_per_mm or texture_ppi")

    texture_max_size = 4096
    if "texture_max_size" in payload:
        raw_max = payload["texture_max_size"]
        if isinstance(raw_max, bool) or not isinstance(raw_max, int):
            raise ValueError(f"{path}: texture_max_size must be an integer in [16, 8192]")
        if not (16 <= raw_max <= 8192):
            raise ValueError(f"{path}: texture_max_size must be between 16 and 8192, got {raw_max}")
        texture_max_size = raw_max

    cfg = Board3DConfig(
        outer_copper=_require_bool(payload, "outer_copper", True),
        inner_copper=inner_copper,
        component_copper=_require_bool(payload, "component_copper", True),
        board_copper=_require_bool(payload, "board_copper", True),
        copper_polygons=_require_bool(payload, "copper_polygons", True),
        via_barrels=_require_bool(payload, "via_barrels", False),
        drills=drills,  # type: ignore[arg-type]
        silkscreen=_require_bool(payload, "silkscreen", True),
        designators=designators,
        footprint_graphics=_require_bool(payload, "footprint_graphics", True),
        board_graphics=_require_bool(payload, "board_graphics", True),
        component_models=_require_bool(payload, "component_models", True),
        exclude_component_models=exclude_component_models,
        board_models=_require_bool(payload, "board_models", True),
        embedded_only=_require_bool(payload, "embedded_only", False),
        mask_color=mask_color,
        mask_opacity=mask_opacity,
        step_schema=step_schema,  # type: ignore[arg-type]
        compression=compression,  # type: ignore[arg-type]
        surface_mode=surface_mode,  # type: ignore[arg-type]
        texture_pixels_per_mm=texture_pixels_per_mm,
        texture_ppi=texture_ppi,
        texture_max_size=texture_max_size,
        metadata=metadata,  # type: ignore[arg-type]
        html_viewer=_require_bool(payload, "html_viewer", False),
    )
    return cfg, path


def write_default_board_3d_config(destination: Path) -> None:
    """Write a commented starter ``board-3d.jsonc`` template."""
    destination.parent.mkdir(parents=True, exist_ok=True)
    template = """{
  "schema": "kicad_cruncher.board_3d.config.a0",
  // KiCad Cruncher whole-board 3D export settings (shared by `kcr step` and `kcr glb`).

  // Copper layers and ownership filters (inner_copper defaults to false in both STEP and GLB)
  "outer_copper": true,
  "inner_copper": false,
  "component_copper": true,
  "board_copper": true,
  "copper_polygons": true,

  // Drilled holes ("cut" | "none") and plated cylindrical via barrels
  "drills": "cut",
  "via_barrels": false,

  // Silkscreen visibility (designators defaults to false in STEP and true in GLB)
  "silkscreen": true,
  // "designators": false,
  "footprint_graphics": true,
  "board_graphics": true,

  // 3D component models (set embedded_only to skip external KiCad libraries)
  "component_models": true,
  "exclude_component_models": [],
  "embedded_only": false,

  // Optional solder mask appearance overrides (omit to use the board stackup)
  // "mask_color": "#176B3A",
  // "mask_opacity": 0.85,

  // STEP application protocol: "ap242" (default) or "ap214"
  "step_schema": "ap242",

  // GLB options: compression ("plain" | "draco"), surface_mode ("texture" | "geometry"),
  // texture density (set at most one of texture_pixels_per_mm or texture_ppi) + texture_max_size,
  // metadata ("component" | "minimal"), html_viewer (minimal standalone reference HTML viewer)
  "compression": "plain",
  "surface_mode": "texture",
  // "texture_pixels_per_mm": 40,
  // "texture_ppi": 1016,
  "texture_max_size": 4096,
  "metadata": "component",
  "html_viewer": false
}
"""
    destination.write_text(template, encoding="utf-8")
