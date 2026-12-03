"""pcb-svg command for explicit A0 KiCad PCB SVG views."""

from __future__ import annotations

import argparse
import hashlib
import html
import json
import logging
import math
import os
import tempfile
import time
import xml.etree.ElementTree as ET
from collections.abc import Callable, Iterable, Mapping
from pathlib import Path
from typing import TYPE_CHECKING, cast

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.config_json import load_json_config
from kicad_cruncher.kicad_cruncher_cache import KcrCache, add_cache_arguments, command_cache
from kicad_cruncher.kicad_cruncher_geometer_workers import GeometerWorkers
from kicad_cruncher.kicad_cruncher_model_art import svg_path_d
from kicad_cruncher.kicad_cruncher_pcb_board_occlusion import board_designators
from kicad_cruncher.kicad_cruncher_pcb_designator_pads import (
    footprint_pad_box,
    footprint_pad_shapes,
)
from kicad_cruncher.kicad_cruncher_pcb_illustration import IllustrationSegmentBezier
from kicad_cruncher.kicad_cruncher_pcb_model_pose import (
    Matrix4,
    board_world_to_svg,
    kicad_model_local_pose,
    model_local_bounds_to_svg_rect,
    transform_model_local_world_to_board_world,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import (
    PcbSvgCanvas,
    PcbSvgComposition,
    PcbSvgCompositionRenderCache,
    PcbSvgSession,
    board_source_document_id,
    render_pcb_svg_composition,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_config import (
    PCB_DEFAULT_SVG_SCALE,
    PCB_SVG_ASSEMBLY_VIRTUAL_LAYERS,
    PCB_SVG_CONFIG_FILENAME,
    PCB_SVG_CONFIG_SCHEMA,
    _PcbSvgConfig,
    _PcbSvgViewConfig,
    drop_removed_designator_keys,
    is_synthetic_layer_token,
    normalize_layer_token,
    parse_pcb_layer_selector,
    pcb_svg_default_config_text,
    resolve_config_output_path,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_projection import (
    _AssemblyProjectedArc,
    _AssemblyProjectedGeometry,
    _AssemblyProjectedPath,
    _AssemblyProjectionOptions,
    _get_assembly_projection_cache,
    _ProjectionRequest,
)
from kicad_cruncher.logging_utils import (
    log_cache_summary,
    log_component_progress,
    log_preparing_step_models,
    stage_done_text,
    stage_progress_text,
    stage_start_text,
)

from .kicad_cruncher_transaction import (
    publish_staged_tree as _publish_staged_pcb_svg_tree,
)

log = logging.getLogger(__name__)

if TYPE_CHECKING:
    from kicad_monkey.kicad_geometry import BoundingBox
    from kicad_monkey.kicad_model import EmbeddedFile, Model
    from kicad_monkey.kicad_pcb import KiCadPcb
    from kicad_monkey.kicad_pcb_footprint import Footprint

_VIEW_ALIASES = {
    "top": "top_view",
    "top-view": "top_view",
    "bottom": "bottom_view",
    "bottom-view": "bottom_view",
    "cutout": "board_cutouts",
    "cutouts": "board_cutouts",
    "board-cutouts": "board_cutouts",
    "board_cutouts": "board_cutouts",
    "top-pin1": "top_pin1_view",
    "top-pin-1": "top_pin1_view",
    "pin1-top": "top_pin1_view",
    "pin-1-top": "top_pin1_view",
    "bottom-pin1": "bottom_pin1_view",
    "bottom-pin-1": "bottom_pin1_view",
    "pin1-bottom": "bottom_pin1_view",
    "pin-1-bottom": "bottom_pin1_view",
    "top-hlr-bounds": "top_hlr_bounding_boxes",
    "top-hlr-bounding-boxes": "top_hlr_bounding_boxes",
    "hlr-bounds-top": "top_hlr_bounding_boxes",
    "bottom-hlr-bounds": "bottom_hlr_bounding_boxes",
    "bottom-hlr-bounding-boxes": "bottom_hlr_bounding_boxes",
    "hlr-bounds-bottom": "bottom_hlr_bounding_boxes",
    "assembly-top": "assembly_top_view",
    "assembly-bottom": "assembly_bottom_view",
    "top-assy": "top_assy_view",
    "assy-top": "top_assy_view",
    "top-assy-view": "top_assy_view",
    "bottom-assy": "bottom_assy_view",
    "assy-bottom": "bottom_assy_view",
    "bottom-assy-view": "bottom_assy_view",
    "assy": "assy",
    "assembly": "assy",
    "top-diode": "top_diode_view",
    "top-diodes": "top_diode_view",
    "diode-top": "top_diode_view",
    "diodes-top": "top_diode_view",
    "top-diode-view": "top_diode_view",
    "bottom-diode": "bottom_diode_view",
    "bottom-diodes": "bottom_diode_view",
    "diode-bottom": "bottom_diode_view",
    "diodes-bottom": "bottom_diode_view",
    "bottom-diode-view": "bottom_diode_view",
    "diode": "diodes",
    "diodes": "diodes",
}
_MERGED_DEFAULT_VIEW_ALIASES = {
    "top_view": ("top_assy_view",),
    "bottom_view": ("bottom_assy_view",),
    "assembly_top_view": ("top_assy_view",),
    "assembly_bottom_view": ("bottom_assy_view",),
    "top_pin1_view": ("top_assy_view",),
    "bottom_pin1_view": ("bottom_assy_view",),
    "board_cutouts": ("top_assy_view", "bottom_assy_view"),
    "assy": ("top_assy_view", "bottom_assy_view"),
    "diodes": ("top_diode_view", "bottom_diode_view"),
}

_HLR_TOKENS = set(PCB_SVG_ASSEMBLY_VIRTUAL_LAYERS)
_DESIGNATOR_TOKENS = {"ASSEMBLY_DESIGNATORS_TOP", "ASSEMBLY_DESIGNATORS_BOTTOM"}
_ASSEMBLY_TOKEN_MODE_BY_TOKEN = {
    "ASSEMBLY_HLR_TOP_OUTLINE": ("top", "outline"),
    "ASSEMBLY_HLR_TOP_DETAIL": ("top", "detail"),
    "ASSEMBLY_HLR_BOTTOM_OUTLINE": ("bottom", "outline"),
    "ASSEMBLY_HLR_BOTTOM_DETAIL": ("bottom", "detail"),
    "ASSEMBLY_BOUNDS_TOP_MODEL": ("top", "model_bounds"),
    "ASSEMBLY_BOUNDS_BOTTOM_MODEL": ("bottom", "model_bounds"),
    "ASSEMBLY_BOUNDS_TOP_PADS": ("top", "pad_bounds"),
    "ASSEMBLY_BOUNDS_BOTTOM_PADS": ("bottom", "pad_bounds"),
}
_ASSEMBLY_HLR_EDGE_FLAG_KEYS = {
    "edge_v_sharp",
    "edge_v_outline",
    "edge_v_smooth",
    "edge_v_sewn",
    "edge_v_iso",
    "edge_h_sharp",
    "edge_h_outline",
    "edge_h_smooth",
    "edge_h_sewn",
    "edge_h_iso",
}
_PCB_SVG_ASSEMBLY_HLR_TOP_LAYER_ID = 9004
_PCB_SVG_ASSEMBLY_HLR_BOTTOM_LAYER_ID = 9005
_MODEL_BOUNDS_CACHE: dict[tuple[str, tuple[float, ...]], dict[str, object]] = {}
_STEP_BYTES_CACHE: dict[tuple[str, str], bytes] = {}


def _safe_svg_id(value: str) -> str:
    return "".join(ch if ch.isalnum() or ch in "._-" else "-" for ch in value).strip("-")


def _fmt(value: float) -> str:
    text = f"{float(value):.4f}".rstrip("0").rstrip(".")
    return text or "0"


def _comment_safe(value: object) -> str:
    return " ".join(str(value).replace("\r", " ").replace("\n", " ").split())


def _default_pcb_svg_config_text() -> str:
    """Return the JSONC text used for auto-created PCB SVG configs."""
    return pcb_svg_default_config_text()


def _write_default_pcb_svg_config(
    config_path: Path, input_file: Path | None = None, pcbdoc: str | None = None
) -> None:
    """Write an editable A0 pcb-svg config template.

    With ``input_file`` the ``components`` section holds the assembly part
    rules' entries for its board (``components_jsonc``): for a project, the
    board ``pcbdoc`` (``--doc``) selects. A board that cannot be read gets the
    empty section, and its load fails later as before.
    """
    from .kicad_cruncher_assembly_part_rules import components_jsonc

    text = _default_pcb_svg_config_text()
    if input_file is not None:
        selection = _PcbSvgConfig.default()
        if pcbdoc:
            selection.global_options.pcbdoc = str(pcbdoc)
        try:
            pcb, _ = _load_kicad_pcb(input_file, selection)
        except Exception as exc:  # noqa: BLE001 - the render reports the board's own error
            log.debug("No generated components for %s: %s", input_file, exc)
        else:
            empty = '  "components": {},\n'
            if text.count(empty) != 1:
                raise RuntimeError("the default pcb-svg config lost its components member")
            text = text.replace(empty, components_jsonc(pcb) + ",\n")
    config_path.parent.mkdir(parents=True, exist_ok=True)
    # LF on every platform, as Rust writes it.
    config_path.write_text(text, encoding="utf-8", newline="\n")


def _load_pcb_svg_config(config_path: Path) -> _PcbSvgConfig:
    try:
        raw_data = load_json_config(config_path)
    except Exception as exc:
        raise ValueError(f"Failed to parse pcb-svg config '{config_path}': {exc}") from exc
    drop_removed_designator_keys(raw_data)
    return _PcbSvgConfig.from_dict(raw_data)


def _parse_pcb_views(raw_views: str | None) -> set[str] | None:
    if raw_views is None:
        return None
    values = [token.strip().lower() for token in raw_views.split(",") if token.strip()]
    if not values:
        return None
    selected: set[str] = set()
    for value in values:
        normalized = value.replace("_", "-")
        if normalized == "all":
            return {"all"}
        if normalized == "none":
            selected.add("none")
            continue
        if normalized in {"layers", "layer", "layer-outputs"}:
            selected.add("layers")
            continue
        selected.add(_VIEW_ALIASES.get(normalized, value.replace("-", "_")))
    return selected


def _apply_pcb_view_selection(config: _PcbSvgConfig, raw_views: str | None) -> None:
    """Apply CLI view filtering to an A0 config."""
    selected = _parse_pcb_views(raw_views)
    if selected is None or "all" in selected:
        return
    if "none" in selected and len(selected) == 1:
        config.layer_outputs["enabled"] = False
        for view in config.views:
            view.enabled = False
        return

    config.layer_outputs["enabled"] = "layers" in selected
    known_names = {view.name for view in config.views}
    requested_views: set[str] = set()
    for view_name in selected - {"layers", "none"}:
        if view_name in known_names:
            requested_views.add(view_name)
        else:
            requested_views.update(_MERGED_DEFAULT_VIEW_ALIASES.get(view_name, (view_name,)))
    unknown = requested_views - known_names
    if unknown:
        raise ValueError(
            "Unknown --views token(s): "
            + ", ".join(sorted(unknown))
            + ". Use a configured view name, layers, all, or none."
        )
    for view in config.views:
        view.enabled = view.name in requested_views


def _apply_pcb_layer_selection(config: _PcbSvgConfig, raw_layers: str | None) -> None:
    selected_layers = parse_pcb_layer_selector(raw_layers)
    if selected_layers is not None:
        config.layer_outputs["layers"] = selected_layers


def _apply_cli_overrides(config: _PcbSvgConfig, args: object) -> None:
    pcbdoc = getattr(args, "pcbdoc", None)
    if pcbdoc:
        config.global_options.pcbdoc = str(pcbdoc)
    _apply_pcb_view_selection(config, getattr(args, "pcb_views", None))
    _apply_pcb_layer_selection(config, getattr(args, "pcb_layers", None))
    svg_scale = getattr(args, "pcb_svg_scale", None)
    if svg_scale is not None:
        config.global_options.svg_scale = float(svg_scale)
    svg_size_unit = getattr(args, "pcb_svg_size_unit", None)
    if svg_size_unit is not None:
        config.global_options.svg_size_unit = str(svg_size_unit)
    if getattr(args, "pcb_clean_output", False):
        config.global_options.clean_output = True


def pcb_svg_config_path(input_file: Path) -> Path:
    """The config beside ``input_file`` that kcr reads, or the one it writes.

    ``<stem>.pcb.svg.config``, else the folder's ``pcb.svg.config``, else
    ``<stem>.pcb.svg.config`` to write. The stem is the ``.kicad_pro``'s; a
    ``.kicad_pcb`` given alone uses its own, which KiCad shares with its project,
    so two boards in one folder keep their own configs (owner, 2026-11-25).
    """
    own = input_file.with_name(f"{input_file.stem}.{PCB_SVG_CONFIG_FILENAME}")
    if own.exists():
        return own
    folder = input_file.parent / PCB_SVG_CONFIG_FILENAME
    return folder if folder.exists() else own


def _resolve_pcb_svg_configs(
    args: object,
    input_files: list[Path],
) -> tuple[dict[Path, _PcbSvgConfig], list[Path]]:
    """Resolve one A0 pcb-svg config per input file: ``--config``, else
    ``pcb_svg_config_path``, written with the board's components when missing."""
    resolved_input_files = [path.resolve() for path in input_files]
    created_paths: list[Path] = []
    config_by_input: dict[Path, _PcbSvgConfig] = {}
    config_cache: dict[Path, _PcbSvgConfig] = {}
    pcbdoc = getattr(args, "pcbdoc", None)

    raw_config = getattr(args, "config", None)
    if raw_config:
        explicit_config_path = Path(raw_config).resolve()
        if not explicit_config_path.exists():
            _write_default_pcb_svg_config(
                explicit_config_path,
                resolved_input_files[0] if resolved_input_files else None,
                pcbdoc,
            )
            created_paths.append(explicit_config_path)
        loaded_config = _load_pcb_svg_config(explicit_config_path)
        _apply_cli_overrides(loaded_config, args)
        for input_file in resolved_input_files:
            config_by_input[input_file] = loaded_config
        return config_by_input, created_paths

    for input_file in resolved_input_files:
        auto_config_path = pcb_svg_config_path(input_file)
        if not auto_config_path.exists():
            _write_default_pcb_svg_config(auto_config_path, input_file, pcbdoc)
            created_paths.append(auto_config_path)

    for input_file in resolved_input_files:
        auto_config_path = pcb_svg_config_path(input_file)
        loaded = config_cache.get(auto_config_path)
        if loaded is None:
            loaded = _load_pcb_svg_config(auto_config_path)
            _apply_cli_overrides(loaded, args)
            config_cache[auto_config_path] = loaded
        config_by_input[input_file] = loaded

    return config_by_input, sorted(set(created_paths))


def _resolve_pcb_svg_output_dir(output: Path | None) -> Path:
    """Resolve the artifact destination without creating it before publication."""

    return output if output is not None else Path("output") / "pcb-svg"


def _resolve_explicit_input(raw_file: str | None) -> list[Path] | None:
    """Resolve explicit input or auto-detect one KiCad project/PCB in CWD."""
    if raw_file:
        input_file = Path(raw_file).resolve()
        if input_file.exists():
            return [input_file]
        log.error("File not found: %s", input_file)
        return None

    projects = sorted(path for path in Path.cwd().glob("*.kicad_pro") if path.is_file())
    pcbs = sorted(path for path in Path.cwd().glob("*.kicad_pcb") if path.is_file())
    candidates = projects or pcbs
    if len(candidates) != 1:
        log.error(
            "No file specified and no single .kicad_pro/.kicad_pcb found in current directory"
        )
        log.info("Usage: kicad-cruncher pcb-svg [project.kicad_pro | board.kicad_pcb]")
        return None
    log.info("Auto-detected PCB SVG input: %s", candidates[0].name)
    return [candidates[0].resolve()]


def _validate_input_file(input_file: Path) -> bool:
    suffix = input_file.suffix.lower()
    if suffix in {".kicad_pcb", ".kicad_pro"}:
        return True
    log.error("Unsupported file type: %s", suffix)
    log.info("Supported PCB SVG types: .kicad_pcb, .kicad_pro")
    return False


def _resolve_project_pcb(project_path: Path, selector: str | None) -> Path:
    if selector:
        selector_path = Path(selector)
        candidates = []
        if selector_path.is_absolute():
            candidates.append(selector_path)
        else:
            candidates.append(project_path.parent / selector_path)
            candidates.append(project_path.parent / f"{selector}.kicad_pcb")
        for candidate in candidates:
            if candidate.exists() and candidate.suffix.lower() == ".kicad_pcb":
                return candidate.resolve()
        raise FileNotFoundError(f"Could not resolve PCB selector {selector!r} for {project_path}")

    same_stem = project_path.with_suffix(".kicad_pcb")
    if same_stem.exists():
        return same_stem.resolve()
    pcbs = sorted(path for path in project_path.parent.glob("*.kicad_pcb") if path.is_file())
    if len(pcbs) == 1:
        return pcbs[0].resolve()
    raise FileNotFoundError(f"Could not find a single .kicad_pcb next to {project_path.name}")


def _load_kicad_pcb(input_file: Path, config: _PcbSvgConfig) -> tuple[KiCadPcb, Path]:
    from kicad_monkey.kicad_pcb import KiCadPcb

    pcb_path = (
        _resolve_project_pcb(input_file, config.global_options.pcbdoc)
        if input_file.suffix.lower() == ".kicad_pro"
        else input_file
    )
    return KiCadPcb.from_file(pcb_path), pcb_path.resolve()


def _style_enabled(styles: dict[str, dict[str, object]], name: str) -> bool:
    return bool(styles.get(name, {}).get("enabled", True))


def _style_color(styles: dict[str, dict[str, object]], name: str, default: str) -> str:
    return str(styles.get(name, {}).get("color") or default)


def _style_float(
    styles: dict[str, dict[str, object]],
    name: str,
    key: str,
    default: float,
) -> float:
    value = styles.get(name, {}).get(key, default)
    if not isinstance(value, int | float | str):
        raise ValueError(f"Invalid pcb-svg style value {name}.{key}")
    try:
        return float(value)
    except (TypeError, ValueError) as exc:
        raise ValueError(f"Invalid pcb-svg style value {name}.{key}") from exc


def _style_int(
    styles: dict[str, dict[str, object]],
    name: str,
    key: str,
    default: int,
) -> int:
    value = styles.get(name, {}).get(key, default)
    if not isinstance(value, int | float | str):
        raise ValueError(f"Invalid pcb-svg style value {name}.{key}")
    try:
        return int(value)
    except (TypeError, ValueError) as exc:
        raise ValueError(f"Invalid pcb-svg style value {name}.{key}") from exc


def _style_bool(
    styles: dict[str, dict[str, object]],
    name: str,
    key: str,
    default: bool,
) -> bool:
    value = styles.get(name, {}).get(key, default)
    if isinstance(value, bool):
        return value
    if isinstance(value, str):
        normalized = value.lower().strip()
        if normalized in {"1", "true", "yes", "on"}:
            return True
        if normalized in {"0", "false", "no", "off"}:
            return False
    return bool(value)


def _layer_output_tokens(config: _PcbSvgConfig, pcb: KiCadPcb) -> list[str]:
    configured = config.layer_outputs.get("layers", "auto")
    if configured == "auto":
        layers = [_pcb_layer_name(layer) for layer in getattr(pcb, "layers", [])]
        tokens = [layer for layer in layers if layer]
        if bool(config.global_options.show_empty_layers):
            return tokens
        active_layers = _active_pcb_layers(pcb)
        return [layer for layer in tokens if layer in active_layers]
    if not isinstance(configured, list):
        return []
    return [normalize_layer_token(str(token)) for token in configured]


def _active_pcb_layers(pcb: KiCadPcb) -> set[str]:
    """Return physical layers with direct board geometry for auto layer outputs."""
    active: set[str] = set()
    known_layers = _known_pcb_layers(pcb)
    _add_board_geometry_layers(active, pcb, known_layers=known_layers)
    _add_via_layers(active, pcb, known_layers=known_layers)
    _add_zone_layers(active, getattr(pcb, "zones", []) or [], known_layers=known_layers)
    _add_footprint_geometry_layers(active, pcb, known_layers=known_layers)
    return active


def _known_pcb_layers(pcb: KiCadPcb) -> set[str]:
    return {
        name
        for layer in getattr(pcb, "layers", []) or []
        if (name := _pcb_layer_name(layer))
    }


def _add_board_geometry_layers(
    active: set[str],
    pcb: KiCadPcb,
    *,
    known_layers: set[str],
) -> None:
    for attr in (
        "gr_lines",
        "gr_arcs",
        "gr_rects",
        "gr_circles",
        "gr_polys",
        "gr_curves",
        "segments",
        "arcs",
        "track_arcs",
    ):
        for item in getattr(pcb, attr, []) or []:
            _add_layer_name(active, getattr(item, "layer", None), known_layers=known_layers)


def _add_via_layers(
    active: set[str],
    pcb: KiCadPcb,
    *,
    known_layers: set[str],
) -> None:
    copper_layers = {layer for layer in known_layers if layer.endswith(".Cu")}
    if getattr(pcb, "vias", []) or []:
        active.update(copper_layers)
    for via in getattr(pcb, "vias", []) or []:
        _add_layer_names(active, getattr(via, "layers", None), known_layers=known_layers)


def _add_zone_layers(
    active: set[str],
    zones: Iterable[object],
    *,
    known_layers: set[str],
) -> None:
    for zone in zones:
        _add_layer_names(active, getattr(zone, "layers", None), known_layers=known_layers)
        _add_layer_name(active, getattr(zone, "layer", None), known_layers=known_layers)


def _add_footprint_geometry_layers(
    active: set[str],
    pcb: KiCadPcb,
    *,
    known_layers: set[str],
) -> None:
    for footprint in getattr(pcb, "footprints", []) or []:
        for pad in getattr(footprint, "pads", []) or []:
            _add_layer_names(active, getattr(pad, "layers", None), known_layers=known_layers)
        _add_zone_layers(active, getattr(footprint, "zones", []) or [], known_layers=known_layers)
        for attr in (
            "fp_lines",
            "fp_arcs",
            "fp_circles",
            "fp_rects",
            "fp_polys",
            "fp_texts",
            "fp_text_boxes",
            "images",
            "dimensions",
        ):
            for item in getattr(footprint, attr, []) or []:
                _add_layer_name(active, getattr(item, "layer", None), known_layers=known_layers)
                _add_layer_names(active, getattr(item, "layers", None), known_layers=known_layers)


def _add_layer_name(
    layers: set[str],
    raw: object,
    *,
    known_layers: set[str] | None = None,
) -> None:
    if raw is None:
        return
    text = str(raw).strip()
    if not text:
        return
    if "*" not in text:
        layers.add(text)
        return
    if known_layers is None or not text.startswith("*."):
        return
    suffix = text[1:]
    layers.update(layer for layer in known_layers if layer.endswith(suffix))


def _add_layer_names(
    layers: set[str],
    raw: object,
    *,
    known_layers: set[str] | None = None,
) -> None:
    if raw is None:
        return
    if isinstance(raw, str):
        _add_layer_name(layers, raw, known_layers=known_layers)
        return
    try:
        values = list(raw)  # type: ignore[arg-type]
    except TypeError:
        _add_layer_name(layers, raw, known_layers=known_layers)
        return
    for value in values:
        _add_layer_name(layers, value, known_layers=known_layers)


def _pcb_layer_name(layer: object) -> str:
    return str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "")


def _layer_output_bool(config: _PcbSvgConfig, key: str, default: bool) -> bool:
    value = config.layer_outputs.get(key, default)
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
    raise ValueError(f"Invalid pcb-svg layer_outputs.{key} boolean value: {value!r}")


def _layer_output_special_tokens(config: _PcbSvgConfig) -> list[str]:
    if not _layer_output_bool(config, "write_virtual_layers", True):
        return []
    raw_include_special = config.layer_outputs.get("include_special_layers", [])
    if not isinstance(raw_include_special, list):
        return []
    return [normalize_layer_token(str(token)) for token in raw_include_special]


def _physical_layer_context_tokens(config: _PcbSvgConfig, layer_token: str) -> list[str]:
    if layer_token == "Edge.Cuts":
        return []
    tokens: list[str] = []
    if _layer_output_bool(config, "add_edge_cuts_to_physical_layers", True):
        tokens.append("Edge.Cuts")
    if _layer_output_bool(config, "add_drills_to_physical_layers", True):
        tokens.append("DRILLS")
    if _layer_output_bool(config, "add_slots_to_physical_layers", True):
        tokens.append("SLOTS")
    return tokens


def _append_unique_token(tokens: list[str], token: str) -> None:
    if token not in tokens:
        tokens.append(token)


def _view_mirror(config: _PcbSvgConfig, view: _PcbSvgViewConfig) -> bool:
    if view.mirror is not None:
        return bool(view.mirror)
    normalized_layers = [normalize_layer_token(token) for token in view.layers]
    return bool(
        config.global_options.mirror_bottom_view
        and any("BOTTOM" in token or token.startswith("B.") for token in normalized_layers)
    )


def _render_a0_layer_outputs(
    config: _PcbSvgConfig,
    pcb: KiCadPcb,
    pcb_path: Path,
    *,
    output_dir: Path,
    board_name: str,
    layer_manifest: dict[str, object],
    render_cache: PcbSvgCompositionRenderCache | None = None,
    session: PcbSvgSession | None = None,
    ui: CruncherUI | None = None,
    name_width: int = 18,
) -> int:
    if not bool(config.layer_outputs.get("enabled", True)):
        return 0
    layer_dir = output_dir / str(config.layer_outputs.get("output_dir") or "layers")
    physical_tokens, virtual_tokens = _layer_output_token_groups(config, pcb)

    started_at = time.perf_counter()
    log.info(
        "%s",
        stage_start_text(
            "PCB SVG: writing "
            f"{len(physical_tokens)} physical and {len(virtual_tokens)} virtual layer outputs"
        ),
    )
    written = 0
    for index, layer_token in enumerate(physical_tokens, start=1):
        log.info(
            "%s",
            stage_progress_text(
                f"PCB SVG: physical layer {index}/{len(physical_tokens)} {layer_token}"
            ),
        )
        layer_started_at = time.perf_counter()
        if ui is not None:
            with ui.spinner(f"Rendering layer {layer_token}...", log_when_plain=False):
                added = _write_physical_layer_output(
                    pcb,
                    config=config,
                    layer_token=layer_token,
                    layer_dir=layer_dir,
                    output_dir=output_dir,
                    board_name=board_name,
                    layer_manifest=layer_manifest,
                    render_cache=render_cache,
                )
        else:
            added = _write_physical_layer_output(
                pcb,
                config=config,
                layer_token=layer_token,
                layer_dir=layer_dir,
                output_dir=output_dir,
                board_name=board_name,
                layer_manifest=layer_manifest,
                render_cache=render_cache,
            )
        written += added
        elapsed = time.perf_counter() - layer_started_at
        if ui is not None and added:
            entry = layer_manifest.get(layer_token)
            rel = str(entry.get("file", "")) if isinstance(entry, Mapping) else ""
            ui.step_ok(
                f"layer {layer_token}".ljust(name_width),
                target=rel,
                elapsed_s=elapsed,
            )
        log.debug("PCB SVG timing %s: %.3fs", layer_token, elapsed)
    for index, layer_token in enumerate(virtual_tokens, start=1):
        log.info(
            "%s",
            stage_progress_text(
                f"PCB SVG: virtual layer {index}/{len(virtual_tokens)} {layer_token}"
            ),
        )
        layer_started_at = time.perf_counter()
        if ui is not None:
            with ui.spinner(f"Rendering layer {layer_token}...", log_when_plain=False):
                added = _write_virtual_layer_output(
                    pcb,
                    pcb_path,
                    config=config,
                    layer_token=layer_token,
                    layer_dir=layer_dir,
                    output_dir=output_dir,
                    board_name=board_name,
                    layer_manifest=layer_manifest,
                    render_cache=render_cache,
                    session=session,
                )
        else:
            added = _write_virtual_layer_output(
                pcb,
                pcb_path,
                config=config,
                layer_token=layer_token,
                layer_dir=layer_dir,
                output_dir=output_dir,
                board_name=board_name,
                layer_manifest=layer_manifest,
                render_cache=render_cache,
                session=session,
            )
        written += added
        elapsed = time.perf_counter() - layer_started_at
        if ui is not None and added:
            entry = layer_manifest.get(layer_token)
            rel = str(entry.get("file", "")) if isinstance(entry, Mapping) else ""
            ui.step_ok(
                f"layer {layer_token}".ljust(name_width),
                target=rel,
                elapsed_s=elapsed,
            )
        log.debug("PCB SVG timing %s: %.3fs", layer_token, elapsed)
    log.info(
        "%s",
        stage_done_text(
            f"PCB SVG: wrote {written} layer output file(s) in "
            f"{time.perf_counter() - started_at:.2f}s"
        ),
    )
    return written


def _layer_output_token_groups(config: _PcbSvgConfig, pcb: KiCadPcb) -> tuple[list[str], list[str]]:
    physical_tokens: list[str] = []
    virtual_tokens: list[str] = []
    write_virtual_layers = _layer_output_bool(config, "write_virtual_layers", True)
    for layer_token in _layer_output_tokens(config, pcb):
        if is_synthetic_layer_token(layer_token):
            if write_virtual_layers:
                _append_unique_token(virtual_tokens, layer_token)
            continue
        _append_unique_token(physical_tokens, layer_token)
    for layer_token in _layer_output_special_tokens(config):
        _append_unique_token(virtual_tokens, layer_token)
    return physical_tokens, virtual_tokens


def _write_physical_layer_output(
    pcb: KiCadPcb,
    *,
    config: _PcbSvgConfig,
    layer_token: str,
    layer_dir: Path,
    output_dir: Path,
    board_name: str,
    layer_manifest: dict[str, object],
    render_cache: PcbSvgCompositionRenderCache | None = None,
) -> int:
    group_id = f"pcb-svg-layer-{_safe_svg_id(layer_token.lower())}"
    view_layers = [layer_token, *_physical_layer_context_tokens(config, layer_token)]
    composition = render_pcb_svg_composition(
        pcb,
        view_layers,
        styles=config.global_options.styles,
        group_id=group_id,
        config=config,
        render_cache=render_cache,
    )
    if not composition.physical_layers and not bool(config.global_options.show_empty_layers):
        return 0
    layer_path = layer_dir / f"{board_name}__{_safe_svg_id(layer_token)}.svg"
    layer_path.parent.mkdir(parents=True, exist_ok=True)
    layer_path.write_text(composition.svg_text, encoding="utf-8")
    layer_manifest[layer_token] = {
        "file": str(layer_path.relative_to(output_dir)).replace("\\", "/"),
        "layers": view_layers,
        "context_layers": view_layers[1:],
        "physical_layers": composition.physical_layers,
        "group_id": group_id,
    }
    return 1


def _write_virtual_layer_output(
    pcb: KiCadPcb,
    pcb_path: Path,
    *,
    config: _PcbSvgConfig,
    layer_token: str,
    layer_dir: Path,
    output_dir: Path,
    board_name: str,
    layer_manifest: dict[str, object],
    render_cache: PcbSvgCompositionRenderCache | None = None,
    session: PcbSvgSession | None = None,
) -> int:
    group_id = f"pcb-svg-layer-virtual-{_safe_svg_id(layer_token.lower())}"
    view_layers = [layer_token]
    composition = _render_virtual_layer_composition(
        pcb,
        pcb_path,
        layer_token,
        group_id=group_id,
        config=config,
        render_cache=render_cache,
        session=session,
    )
    layer_path = layer_dir / f"{board_name}__virtual__{_safe_svg_id(layer_token.lower())}.svg"
    layer_path.parent.mkdir(parents=True, exist_ok=True)
    layer_path.write_text(composition.svg_text, encoding="utf-8")
    layer_manifest[layer_token] = {
        "file": str(layer_path.relative_to(output_dir)).replace("\\", "/"),
        "layers": view_layers,
        "physical_layers": composition.physical_layers,
        "group_id": group_id,
        "virtual": True,
    }
    return 1


def _render_virtual_layer_composition(
    pcb: KiCadPcb,
    pcb_path: Path,
    layer_token: str,
    *,
    group_id: str,
    config: _PcbSvgConfig,
    render_cache: PcbSvgCompositionRenderCache | None = None,
    session: PcbSvgSession | None = None,
) -> PcbSvgComposition:
    token = normalize_layer_token(layer_token)
    if token in _DESIGNATOR_TOKENS:
        return render_pcb_svg_composition(
            pcb,
            ["BOARD_OUTLINE", token],
            styles=config.global_options.styles,
            group_id=group_id,
            config=config,
            render_cache=render_cache,
            session=session,
            # With no view, as the standalone HLR output: the config's default.
            projection=config.assembly.default_projection,
        )
    if _is_assembly_virtual_layer_token(token):
        return _render_assembly_virtual_layer_output(
            pcb,
            pcb_path,
            token,
            group_id=group_id,
            styles=config.global_options.styles,
            config=config,
            render_cache=render_cache,
        )
    return render_pcb_svg_composition(
        pcb,
        [layer_token],
        styles=config.global_options.styles,
        group_id=group_id,
        config=config,
        render_cache=render_cache,
        session=session,
    )


def _is_assembly_virtual_layer_token(token: str) -> bool:
    return normalize_layer_token(token) in _HLR_TOKENS


def _render_assembly_virtual_layer_output(
    pcb: KiCadPcb,
    pcb_path: Path,
    layer_token: str,
    *,
    group_id: str,
    styles: dict[str, dict[str, object]],
    config: _PcbSvgConfig,
    render_cache: PcbSvgCompositionRenderCache | None = None,
) -> PcbSvgComposition:
    token = normalize_layer_token(layer_token)
    _, mode = _assembly_token_projection(token, config.assembly.default_projection)
    composition = render_pcb_svg_composition(
        pcb,
        ["BOARD_OUTLINE"],
        styles=styles,
        group_id=group_id,
        config=config,
        render_cache=render_cache,
    )
    view = _PcbSvgViewConfig(
        name=f"virtual_{token.lower()}",
        group_id=group_id,
        layers=[token],
        assembly_hlr_mode=mode,
    )
    overlay = _render_assembly_hlr_overlay(
        pcb,
        pcb_path,
        view,
        styles=styles,
        config=config,
        mirror=False,
        render_cache=render_cache,
    )
    svg_text = _insert_svg_overlay(composition.svg_text, overlay)
    return PcbSvgComposition(svg_text=svg_text, physical_layers=composition.physical_layers)


def _render_a0_configured_views(
    config: _PcbSvgConfig,
    pcb: KiCadPcb,
    pcb_path: Path,
    *,
    output_dir: Path,
    board_name: str,
    view_manifest: dict[str, object],
    render_cache: PcbSvgCompositionRenderCache | None = None,
    session: PcbSvgSession | None = None,
    ui: CruncherUI | None = None,
    name_width: int = 18,
) -> int:
    written = 0
    enabled_views = config.enabled_views()
    started_at = time.perf_counter()
    log.info("%s", stage_start_text(f"PCB SVG: writing {len(enabled_views)} configured views"))
    for index, view in enumerate(enabled_views, start=1):
        log.info(
            "%s",
            stage_progress_text(
                f"PCB SVG: configured view {index}/{len(enabled_views)} {view.name}"
            ),
        )
        view_started_at = time.perf_counter()
        styles = config.resolved_styles_for_view(view)
        mirror = _view_mirror(config, view)
        group_id = view.resolved_group_id()
        if ui is not None:
            with ui.spinner(f"Rendering view {view.name}...", log_when_plain=False):
                svg_text = _render_view_svg(
                    pcb,
                    pcb_path,
                    view,
                    group_id=group_id,
                    mirror=mirror,
                    styles=styles,
                    config=config,
                    render_cache=render_cache,
                    session=session,
                )
        else:
            svg_text = _render_view_svg(
                pcb,
                pcb_path,
                view,
                group_id=group_id,
                mirror=mirror,
                styles=styles,
                config=config,
                render_cache=render_cache,
                session=session,
            )
        view_path = resolve_config_output_path(
            output_dir,
            view.resolved_output_svg(),
            board=board_name,
            view=view.name,
        )
        view_path.parent.mkdir(parents=True, exist_ok=True)
        view_path.write_text(svg_text, encoding="utf-8")
        rel = str(view_path.relative_to(output_dir)).replace("\\", "/")
        view_manifest[view.name] = {
            "file": rel,
            "group_id": group_id,
            "layers": view.layers,
            "mirrored": mirror,
            "assembly_hlr_mode": view.assembly_hlr_mode,
        }
        written += 1
        elapsed = time.perf_counter() - view_started_at
        if ui is not None:
            ui.step_ok(
                f"view {view.name}".ljust(name_width),
                target=rel,
                elapsed_s=elapsed,
            )
        log.debug("PCB SVG timing %s: %.3fs", view.name, elapsed)
    log.info(
        "%s",
        stage_done_text(
            f"PCB SVG: wrote {written} configured view file(s) in "
            f"{time.perf_counter() - started_at:.2f}s"
        ),
    )
    return written


def _render_view_svg(
    pcb: KiCadPcb,
    pcb_path: Path,
    view: _PcbSvgViewConfig,
    *,
    group_id: str,
    mirror: bool,
    styles: dict[str, dict[str, object]],
    config: _PcbSvgConfig,
    render_cache: PcbSvgCompositionRenderCache | None = None,
    session: PcbSvgSession | None = None,
) -> str:
    composition = render_pcb_svg_composition(
        pcb,
        view.layers,
        styles=styles,
        group_id=group_id,
        config=config,
        pin1_config=config.resolved_pin1_for_view(view),
        render_cache=render_cache,
        session=session,
        mirrored=mirror,
        projection=view.assembly_hlr_mode,
        hlr=_assembly_hlr_elements(
            pcb, pcb_path, view, styles=styles, config=config, render_cache=render_cache
        ),
    )
    for warning in composition.report.label_warnings:
        log.warning("%s", warning)
    svg_text = composition.svg_text
    return _mirror_view_svg(svg_text) if mirror else svg_text


def _assembly_hlr_elements(
    pcb: KiCadPcb,
    pcb_path: Path,
    view: _PcbSvgViewConfig,
    *,
    styles: dict[str, dict[str, object]],
    config: _PcbSvgConfig,
    render_cache: PcbSvgCompositionRenderCache | None = None,
) -> Callable[[str], list[ET.Element]]:
    """Each assembly HLR or bounds token's group, drawn at its place in the view."""
    hlr_tokens = _hlr_tokens_for_view(view)

    def elements(token: str) -> list[ET.Element]:
        if token not in hlr_tokens or not _should_render_assembly_hlr(
            view, styles, hlr_tokens, config=config
        ):
            return []
        bbox = _compute_pcb_svg_bbox(pcb, render_cache)
        if bbox.is_empty:
            return []
        group = _render_assembly_hlr_token_group(
            pcb,
            pcb_path,
            token,
            view=view,
            styles=styles,
            config=config,
            bbox=bbox,
            color=_style_color(styles, "assembly_hlr", "#F59E0B"),
            line_width=_style_float(styles, "assembly_hlr", "line_width_mm", 0.12),
        )
        return list(ET.fromstring(f'<svg xmlns="http://www.w3.org/2000/svg">{group}</svg>'))

    return elements


def _mirror_view_svg(svg_text: str) -> str:
    """Reflect a completed view; its labels were written readable for this reflection."""
    root = ET.fromstring(svg_text)
    min_x, _min_y, width, _height = (float(value) for value in root.attrib["viewBox"].split())
    namespace = "http://www.w3.org/2000/svg"
    group = ET.Element(
        f"{{{namespace}}}g",
        {
            "data-feature": "view-mirror",
            "transform": f"translate({2 * min_x + width:.15g} 0) scale(-1 1)",
        },
    )
    for child in list(root):
        if child.tag.rsplit("}", 1)[-1] in {"metadata", "defs", "title", "desc", "style"}:
            continue
        root.remove(child)
        group.append(child)
    root.append(group)
    root.set("data-mirror-x", "true")
    return '<?xml version="1.0" encoding="UTF-8"?>\n' + ET.tostring(root, encoding="unicode")


def _render_assembly_hlr_overlay(
    pcb: KiCadPcb,
    pcb_path: Path,
    view: _PcbSvgViewConfig,
    *,
    styles: dict[str, dict[str, object]],
    config: _PcbSvgConfig,
    mirror: bool,
    render_cache: PcbSvgCompositionRenderCache | None = None,
) -> str:
    del mirror
    hlr_tokens = _hlr_tokens_for_view(view)
    if not _should_render_assembly_hlr(view, styles, hlr_tokens, config=config):
        return ""

    bbox = _compute_pcb_svg_bbox(pcb, render_cache)
    if bbox.is_empty:
        return ""
    color = _style_color(styles, "assembly_hlr", "#F59E0B")
    line_width = _style_float(styles, "assembly_hlr", "line_width_mm", 0.12)
    pieces = [
        _render_assembly_hlr_token_group(
            pcb,
            pcb_path,
            token,
            view=view,
            styles=styles,
            config=config,
            bbox=bbox,
            color=color,
            line_width=line_width,
        )
        for token in hlr_tokens
    ]
    return "\n" + "\n".join(pieces)


def _insert_svg_overlay(svg_text: str, overlay: str) -> str:
    if not overlay:
        return svg_text
    insert_at = svg_text.rfind("</svg>")
    if insert_at < 0:
        return svg_text + "\n" + overlay
    return svg_text[:insert_at] + overlay + "\n" + svg_text[insert_at:]


def _hlr_tokens_for_view(view: _PcbSvgViewConfig) -> list[str]:
    return [
        normalized
        for token in view.layers
        if (normalized := normalize_layer_token(token)) in _HLR_TOKENS
    ]


def _should_render_assembly_hlr(
    view: _PcbSvgViewConfig,
    styles: dict[str, dict[str, object]],
    hlr_tokens: list[str],
    *,
    config: _PcbSvgConfig,
) -> bool:
    if not hlr_tokens or not _style_enabled(styles, "assembly_hlr"):
        return False
    return any(
        _assembly_token_projection(token, view.assembly_hlr_mode)[1] != "none"
        for token in hlr_tokens
    ) or any(
        override.projection and override.projection != "none"
        for override in config.components.values()
    )


def _compute_pcb_svg_bbox(
    pcb: KiCadPcb, render_cache: PcbSvgCompositionRenderCache | None = None
) -> BoundingBox:
    """The board's SVG bounds; the command's render cache computes them once."""
    if render_cache is not None and render_cache.pcb is pcb:
        return render_cache.bbox()
    from kicad_monkey.kicad_pcb_bounds import compute_pcb_svg_bounding_box

    return compute_pcb_svg_bounding_box(pcb, None)


def _pcb_footprints(pcb: KiCadPcb) -> list[Footprint]:
    return cast("list[Footprint]", pcb.footprints)


def _assembly_hlr_layer_id(side: str) -> int:
    if side == "top":
        return _PCB_SVG_ASSEMBLY_HLR_TOP_LAYER_ID
    return _PCB_SVG_ASSEMBLY_HLR_BOTTOM_LAYER_ID


def _render_assembly_hlr_token_group(
    pcb: KiCadPcb,
    pcb_path: Path,
    token: str,
    *,
    view: _PcbSvgViewConfig,
    styles: dict[str, dict[str, object]],
    config: _PcbSvgConfig,
    bbox: BoundingBox,
    color: str,
    line_width: float,
) -> str:
    side, mode = _assembly_token_projection(token, view.assembly_hlr_mode)
    # A fixed-mode token (ASSEMBLY_HLR_*_OUTLINE/_DETAIL, ASSEMBLY_BOUNDS_*) draws
    # its own mode over components.<ref>.projection, as Rust (owner, 2026-11-25).
    fixed = normalize_layer_token(token) in _ASSEMBLY_TOKEN_MODE_BY_TOKEN
    group_lines = [
        (
            f'<g id="assembly-overlay" data-layer-id="{_assembly_hlr_layer_id(side)}" '
            f'data-layer-token="{html.escape(token)}" '
            f'data-assembly-symbol="{html.escape(mode)}" '
            f'stroke="{html.escape(color)}" stroke-width="{_fmt(line_width)}" '
            'fill="none" stroke-linecap="round" stroke-linejoin="round">'
        )
    ]
    footprints = [f for f in _pcb_footprints(pcb) if _footprint_side(f) == side]
    models = {str(m.path) for f in footprints if (m := _first_step_model(f)) is not None}
    if models:
        log_preparing_step_models(log, side, len(models))
    # First pass: every footprint's projection, hits loaded and misses run together.
    _get_assembly_projection_cache().prefetch(
        _footprint_projection_requests(
            pcb,
            pcb_path,
            footprints,
            side=side,
            mode=mode,
            fixed=fixed,
            styles=styles,
            config=config,
        )
    )
    for index, footprint in enumerate(footprints, start=1):
        designator = _footprint_designator(footprint)
        log_component_progress(log, "Projecting", side, index, len(footprints), designator)
        component_styles = _component_hlr_styles(styles, config=config, designator=designator)
        if not _style_enabled(component_styles, "assembly_hlr"):
            continue
        component_color = _style_color(component_styles, "assembly_hlr", color)
        component_line_width = _style_float(
            component_styles,
            "assembly_hlr",
            "line_width_mm",
            line_width,
        )
        component_opacity = _style_float(
            component_styles,
            "assembly_hlr",
            "opacity",
            0.75,
        )
        component_mode = mode
        if not fixed:
            component_mode = _component_projection_mode(mode, config=config, designator=designator)
        group_lines.extend(
            _render_footprint_hlr(
                pcb,
                pcb_path,
                footprint,
                designator=designator,
                side=side,
                mode=component_mode,
                styles=component_styles,
                color=component_color,
                line_width=component_line_width,
                opacity=component_opacity,
                bbox=bbox,
            )
        )
    group_lines.append("</g>")
    return "\n".join(group_lines)


def _footprint_projection_requests(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprints: list[Footprint],
    *,
    side: str,
    mode: str,
    styles: dict[str, dict[str, object]],
    config: _PcbSvgConfig,
    fixed: bool = False,
) -> list[_ProjectionRequest]:
    """The projection each footprint's second pass draws, in footprint order.

    ``fixed`` keeps a fixed-mode token's ``mode`` over a component's projection.
    """
    requests: list[_ProjectionRequest] = []
    for footprint in footprints:
        designator = _footprint_designator(footprint)
        component_styles = _component_hlr_styles(styles, config=config, designator=designator)
        if not _style_enabled(component_styles, "assembly_hlr"):
            continue
        component_mode = mode
        if not fixed:
            component_mode = _component_projection_mode(mode, config=config, designator=designator)
        if component_mode not in {"outline", "detail"}:
            continue
        request = _footprint_projection_request(
            pcb, pcb_path, footprint, side=side, styles=component_styles
        )
        if request is not None:
            requests.append(request)
    return requests


def _footprint_projection_request(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprint: Footprint,
    *,
    side: str,
    styles: dict[str, dict[str, object]],
) -> _ProjectionRequest | None:
    resolved_model = _first_resolved_step_model(pcb, footprint, pcb_path)
    if resolved_model is None:
        return None
    model, step_bytes = resolved_model
    pose = kicad_model_local_pose(pcb, footprint, model)
    return _ProjectionRequest(
        model_hash=hashlib.sha256(step_bytes).hexdigest(),
        step_bytes=step_bytes,
        pose_signature=pose.signature,
        transform_matrix=pose.matrix,
        options=_assembly_projection_options(side=side, styles=styles),
        model_label=str(getattr(model, "path", "")),
    )


def _assembly_token_projection(token: str, fallback_mode: str) -> tuple[str, str]:
    normalized = normalize_layer_token(token)
    if normalized == "ASSEMBLY_HLR_TOP":
        return "top", fallback_mode
    if normalized == "ASSEMBLY_HLR_BOTTOM":
        return "bottom", fallback_mode
    return _ASSEMBLY_TOKEN_MODE_BY_TOKEN.get(normalized, ("top", fallback_mode))


def _footprint_side(footprint: Footprint) -> str:
    layer = str(getattr(footprint, "layer", "") or "")
    return "bottom" if layer.startswith("B.") else "top"


def _footprint_designator(footprint: Footprint) -> str:
    getter = getattr(footprint, "get_property_value", None)
    if callable(getter):
        try:
            designator = str(getter("Reference", "") or "").strip()
            if designator:
                return designator
        except (TypeError, ValueError):
            pass
    return str(getattr(footprint, "library_link", "") or "component").strip() or "component"


def _component_projection_mode(
    default_mode: str,
    *,
    config: _PcbSvgConfig,
    designator: str,
) -> str:
    override = config.component(designator)
    return override.projection if override and override.projection else default_mode


def _component_hlr_styles(
    styles: dict[str, dict[str, object]],
    *,
    config: _PcbSvgConfig,
    designator: str,
) -> dict[str, dict[str, object]]:
    override = config.component(designator)
    if not override or not override.assembly_hlr:
        return styles
    merged = {name: dict(style) for name, style in styles.items()}
    assembly_hlr = dict(merged.get("assembly_hlr", {}))
    assembly_hlr.update(override.assembly_hlr)
    merged["assembly_hlr"] = assembly_hlr
    return merged


def _render_footprint_hlr(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprint: Footprint,
    *,
    designator: str,
    side: str,
    mode: str,
    styles: dict[str, dict[str, object]],
    color: str,
    line_width: float,
    opacity: float,
    bbox: BoundingBox,
) -> list[str]:
    projection_mode = mode
    if projection_mode == "none":
        return []
    if projection_mode == "pad_shape":
        return _render_footprint_pad_shape_group(
            footprint,
            designator=designator,
            side=side,
            color=color,
            line_width=line_width,
            opacity=opacity,
            bbox=bbox,
        )
    if projection_mode in {"outline", "detail"}:
        return _render_hlr_projection_group(
            pcb,
            pcb_path,
            footprint,
            designator=designator,
            side=side,
            mode=projection_mode,
            styles=styles,
            color=color,
            line_width=line_width,
            opacity=opacity,
            bbox=bbox,
        )
    return _render_footprint_bounds_group(
        pcb,
        pcb_path,
        footprint,
        designator=designator,
        projection_mode=projection_mode,
        color=color,
        line_width=line_width,
        opacity=opacity,
        bbox=bbox,
    )


def _render_hlr_projection_group(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprint: Footprint,
    *,
    designator: str,
    side: str,
    mode: str,
    styles: dict[str, dict[str, object]],
    color: str,
    line_width: float,
    opacity: float,
    bbox: BoundingBox,
) -> list[str]:
    rendered = _render_footprint_geometer_hlr(
        pcb,
        pcb_path,
        footprint,
        side=side,
        mode=mode,
        styles=styles,
        bbox=bbox,
    )
    if not rendered:
        # Match FabView & Rust: a no-model footprint with a single pad/hole
        # takes its exact pad shape; multi-pad footprints take the pad box.
        shapes = footprint_pad_shapes(footprint, side, (float(bbox.min_x), float(bbox.min_y)))
        if len(shapes) == 1:
            rendered = [
                f'<path d="{_polygon_path(shapes[0])}" fill="none" data-bounds-kind="pad_shape"/>'
            ]
        else:
            fallback = _render_footprint_pad_bounds_rect(footprint, bbox=bbox, color=color)
            if not fallback:
                return []
            rendered = [fallback]
    return _svg_component_projection_group(
        designator,
        mode,
        rendered,
        color=color,
        line_width=line_width,
        opacity=opacity,
    )


def _render_footprint_bounds_group(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprint: Footprint,
    *,
    designator: str,
    projection_mode: str,
    color: str,
    line_width: float,
    opacity: float,
    bbox: BoundingBox,
) -> list[str]:
    rect = _footprint_bounds_rect(
        pcb,
        pcb_path,
        footprint,
        projection_mode=projection_mode,
        color=color,
        bbox=bbox,
    )
    if not rect:
        return []
    group_mode = (
        projection_mode if projection_mode in {"model_bounds", "pad_bounds"} else "bounding_box"
    )
    return _svg_component_projection_group(
        designator,
        group_mode,
        [rect],
        color=color,
        line_width=line_width,
        opacity=opacity,
    )


def _footprint_bounds_rect(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprint: Footprint,
    *,
    projection_mode: str,
    color: str,
    bbox: BoundingBox,
) -> str | None:
    if projection_mode == "model_bounds":
        return _render_footprint_model_bounds_rect(
            pcb,
            pcb_path,
            footprint,
            bbox=bbox,
            color=color,
        )
    if projection_mode == "pad_bounds":
        return _render_footprint_pad_bounds_rect(footprint, bbox=bbox, color=color)
    return _render_footprint_model_bounds_rect(
        pcb,
        pcb_path,
        footprint,
        bbox=bbox,
        color=color,
    ) or _render_footprint_pad_bounds_rect(footprint, bbox=bbox, color=color)


def _svg_component_projection_group(
    designator: str,
    projection: str,
    lines: list[str],
    *,
    color: str,
    line_width: float,
    opacity: float,
) -> list[str]:
    opacity_attr = f' opacity="{_fmt(opacity)}"' if opacity < 1.0 else ""
    return [
        (
            f'<g data-component="{html.escape(designator)}" '
            f'data-projection="{html.escape(projection)}" '
            f'stroke="{html.escape(color)}" stroke-width="{_fmt(line_width)}"'
            f"{opacity_attr}>"
        ),
        *lines,
        "</g>",
    ]


def _render_footprint_geometer_hlr(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprint: Footprint,
    *,
    side: str,
    mode: str,
    styles: dict[str, dict[str, object]],
    bbox: BoundingBox,
) -> list[str]:
    request = _footprint_projection_request(pcb, pcb_path, footprint, side=side, styles=styles)
    if request is None:
        return []
    try:
        _, projected = _get_assembly_projection_cache().project(
            model_hash=request.model_hash,
            step_bytes=request.step_bytes,
            pose_signature=request.pose_signature,
            transform_matrix=request.transform_matrix,
            options=request.options,
            model_label=request.model_label,
        )
    except Exception as exc:
        log.warning("Geometer HLR failed for %s: %s", _footprint_designator(footprint), exc)
        return []
    return _projected_geometry_to_svg(
        _projected_geometry_to_footprint_board_world(projected, footprint),
        mode=mode,
        bbox=bbox,
    )


def _assembly_projection_options(
    *,
    side: str,
    styles: dict[str, dict[str, object]],
) -> _AssemblyProjectionOptions:
    style = styles.get("assembly_hlr", {})
    edge_flags = {key: bool(style[key]) for key in _ASSEMBLY_HLR_EDGE_FLAG_KEYS if key in style}
    return _AssemblyProjectionOptions(
        side="bottom" if side == "bottom" else "top",
        projection_algorithm=(
            None
            if style.get("projection_algorithm") is None
            else str(style.get("projection_algorithm"))
        ),
        outline_algorithm=(
            str(style["outline_algorithm"]) if style.get("outline_algorithm") else None
        ),
        fast=_fast_projection_controls(style),
        curves=_curve_projection_controls(style),
        round_digits=_style_int(styles, "assembly_hlr", "round_digits", 3),
        include_visible=_style_bool(styles, "assembly_hlr", "include_visible", True),
        include_outline=_style_bool(styles, "assembly_hlr", "include_outline", True),
        mesh_linear_deflection=_optional_style_float(style, "mesh_linear_deflection"),
        mesh_angular_deflection=_optional_style_float(style, "mesh_angular_deflection"),
        mesh_relative=_optional_style_bool(style, "mesh_relative"),
        edge_flags=edge_flags or None,
    )


def _fast_projection_controls(style: dict[str, object]) -> dict[str, object] | None:
    value = style.get("fast")
    if value is None:
        return None
    if not isinstance(value, dict):
        raise ValueError("assembly_hlr.fast must be an object")
    return value


def _curve_projection_controls(style: dict[str, object]) -> dict[str, object] | None:
    controls: dict[str, object] = {}
    if "line_mode" in style and style["line_mode"] is not None:
        controls["line_mode"] = style["line_mode"]
    if "arc_tolerance_mm" in style and style["arc_tolerance_mm"] is not None:
        controls["arc_tolerance_mm"] = style["arc_tolerance_mm"]
    return controls or None


def _optional_style_float(style: dict[str, object], key: str) -> float | None:
    value = style.get(key)
    if value is None:
        return None
    if not isinstance(value, int | float | str):
        raise ValueError(f"Invalid pcb-svg style value assembly_hlr.{key}")
    return float(value)


def _optional_style_bool(style: dict[str, object], key: str) -> bool | None:
    value = style.get(key)
    if value is None:
        return None
    if isinstance(value, bool):
        return value
    return str(value).strip().lower() in {"1", "true", "yes", "on"}


def _first_step_model(footprint: Footprint) -> Model | None:
    for model in getattr(footprint, "models", []) or []:
        if getattr(model, "hidden", False):
            continue
        path = str(getattr(model, "path", "") or "").lower()
        if path.endswith((".step", ".stp", ".wrl")):
            return model
    return None


def _first_resolved_step_model(
    pcb: KiCadPcb,
    footprint: Footprint,
    pcb_path: Path,
) -> tuple[Model, bytes] | None:
    """Return the first visible STEP/STP (or .wrl with STEP sibling) attachment that resolves."""
    for model in getattr(footprint, "models", []) or []:
        if getattr(model, "hidden", False):
            continue
        path = str(getattr(model, "path", "") or "").lower()
        if not path.endswith((".step", ".stp", ".wrl")):
            continue
        step_bytes = _resolve_model_step_bytes(pcb, footprint, model, pcb_path)
        if step_bytes is not None:
            return model, step_bytes
    return None


def _resolve_model_step_bytes(
    pcb: KiCadPcb,
    footprint: Footprint,
    model: Model,
    pcb_path: Path,
) -> bytes | None:
    raw_path = str(getattr(model, "path", "") or "").strip()
    if not raw_path:
        return None
    if raw_path.startswith("kicad-embed://"):
        ename = raw_path[len("kicad-embed://") :]
        if Path(ename).suffix.lower() not in {".step", ".stp"}:
            return None
        return _resolve_embedded_model_step_bytes(pcb, footprint, raw_path)
    from kicad_monkey.kicad_model_resolver import resolve_board_step_resolver

    resolver = resolve_board_step_resolver(pcb, project_root=pcb_path.parent)
    ref = footprint.get_property_value("Reference", "?") if hasattr(footprint, "get_property_value") else "?"
    resolved = resolver.resolve_model(footprint, model, reference=str(ref))
    return resolved.data if resolved is not None else None


def _resolve_embedded_model_step_bytes(
    pcb: KiCadPcb,
    footprint: Footprint,
    raw_path: str,
) -> bytes | None:
    embedded_name = raw_path[len("kicad-embed://") :]
    embedded = _find_embedded_file(pcb, footprint, embedded_name)
    if embedded is None:
        return None
    data = str(getattr(embedded, "data", "") or "")
    if not data:
        return None
    return _decode_embedded_file_data(pcb, embedded)


def _resolve_external_model_step_bytes(raw_path: str, base_dir: Path) -> bytes | None:
    model_path = _resolve_external_model_path(raw_path, base_dir)
    if model_path is None or not model_path.exists():
        return None
    cache_key = ("file", str(model_path.resolve()))
    cached = _STEP_BYTES_CACHE.get(cache_key)
    if cached is not None:
        return cached
    data = model_path.read_bytes()
    _STEP_BYTES_CACHE[cache_key] = data
    return data


def _find_embedded_file(pcb: KiCadPcb, footprint: Footprint, name: str) -> EmbeddedFile | None:
    wanted = name.lower()
    for owner in (footprint, pcb):
        for embedded in getattr(owner, "embedded_files", []) or []:
            if str(getattr(embedded, "name", "") or "").lower() == wanted and str(
                getattr(embedded, "data", "") or ""
            ):
                return embedded
    return None


def _decode_embedded_file_data(pcb: KiCadPcb, file: EmbeddedFile) -> bytes | None:
    # Monkey's per-board decoder checks every distinct declaration (name,
    # presence, checksum and data) once, shared with Toon; a decoded payload
    # never blesses another declaration's checksum.
    from kicad_monkey import embedded_file_decoder

    return embedded_file_decoder(pcb).decode(file)


def _resolve_external_model_path(raw_path: str, base_dir: Path) -> Path | None:
    if not raw_path:
        return None
    expanded = os.path.expandvars(raw_path)
    if expanded.startswith("${") and "}" in expanded:
        env_name, rest = expanded[2:].split("}", 1)
        expanded = os.environ.get(env_name, "") + rest
    path = Path(expanded)
    if path.is_absolute():
        return path
    return base_dir / path


def _projected_geometry_to_svg(
    projected: _AssemblyProjectedGeometry,
    *,
    mode: str,
    bbox: BoundingBox,
) -> list[str]:
    if mode == "detail":
        paths = projected.detail_paths or projected.outline_paths
        segments = projected.detail_line_segments or projected.outline_line_segments
        arcs = projected.detail_arcs or projected.outline_arcs
    else:
        paths = projected.outline_paths or projected.detail_paths
        segments = projected.outline_line_segments or projected.detail_line_segments
        arcs = projected.outline_arcs or projected.detail_arcs
    if paths:
        subpaths = [
            svg_path_d(
                path.points,
                path.segs,
                lambda p: board_world_to_svg(p, bbox=bbox),
                scale=1.0,
                det_positive=False,
            )
            for path in paths
        ]
        combined = "".join(d for d in subpaths if d)
        if combined:
            return [f'<path d="{combined}"/>']
    lines: list[str] = []
    for start, end in segments:
        x1, y1 = board_world_to_svg(start, bbox=bbox)
        x2, y2 = board_world_to_svg(end, bbox=bbox)
        lines.append(f'<line x1="{_fmt(x1)}" y1="{_fmt(y1)}" x2="{_fmt(x2)}" y2="{_fmt(y2)}"/>')
    for arc in arcs:
        rendered = _projected_arc_to_svg(arc, bbox)
        if rendered:
            lines.append(rendered)
    return lines


def _projected_arc_to_svg(
    arc: _AssemblyProjectedArc,
    bbox: BoundingBox,
) -> str:
    center = board_world_to_svg(arc.center, bbox=bbox)
    start = board_world_to_svg(arc.start, bbox=bbox)
    end = board_world_to_svg(arc.end, bbox=bbox)
    if arc.full_circle:
        return f'<circle cx="{_fmt(center[0])}" cy="{_fmt(center[1])}" r="{_fmt(arc.radius)}"/>'
    large_arc = 1 if abs(float(arc.extent_rad)) > math.pi else 0
    sweep = 0 if arc.ccw else 1
    return (
        f'<path d="M {_fmt(start[0])} {_fmt(start[1])} '
        f"A {_fmt(arc.radius)} {_fmt(arc.radius)} 0 {large_arc} {sweep} "
        f'{_fmt(end[0])} {_fmt(end[1])}"/>'
    )


def _projected_geometry_to_footprint_board_world(
    projected: _AssemblyProjectedGeometry,
    footprint: Footprint,
) -> _AssemblyProjectedGeometry:
    """Apply footprint placement to cached model-local projected geometry."""

    def point(value: tuple[float, float]) -> tuple[float, float]:
        return transform_model_local_world_to_board_world(footprint, value)

    def segment(
        value: tuple[tuple[float, float], tuple[float, float]],
    ) -> tuple[tuple[float, float], tuple[float, float]]:
        start, end = value
        return point(start), point(end)

    def arc(value: _AssemblyProjectedArc) -> _AssemblyProjectedArc:
        return _AssemblyProjectedArc(
            start=point(value.start),
            end=point(value.end),
            center=point(value.center),
            radius=value.radius,
            extent_rad=value.extent_rad,
            ccw=value.ccw,
            full_circle=value.full_circle,
        )

    def path(value: _AssemblyProjectedPath) -> _AssemblyProjectedPath:
        segs = tuple(
            IllustrationSegmentBezier(control_points=tuple(point(cp) for cp in seg.control_points))
            if isinstance(seg, IllustrationSegmentBezier)
            else seg
            for seg in value.segs
        )
        return _AssemblyProjectedPath(
            points=tuple(point(p) for p in value.points),
            segs=segs,
        )

    return _AssemblyProjectedGeometry(
        outline_line_segments=tuple(segment(item) for item in projected.outline_line_segments),
        outline_arcs=tuple(arc(item) for item in projected.outline_arcs),
        detail_line_segments=tuple(segment(item) for item in projected.detail_line_segments),
        detail_arcs=tuple(arc(item) for item in projected.detail_arcs),
        outline_paths=tuple(path(item) for item in projected.outline_paths),
        detail_paths=tuple(path(item) for item in projected.detail_paths),
    )


def _render_footprint_model_bounds_rect(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprint: Footprint,
    *,
    bbox: BoundingBox,
    color: str,
) -> str:
    rect = _footprint_model_bounds_rect_values(pcb, pcb_path, footprint, bbox=bbox)
    if rect is None:
        return ""
    model = _first_step_model(footprint)
    return _svg_rect_from_values(
        rect,
        color=color,
        data_attrs={
            "data-bounds-kind": "model",
            "data-model-path": str(getattr(model, "path", "") if model else ""),
        },
    )


def _footprint_model_bounds_rect_values(
    pcb: KiCadPcb,
    pcb_path: Path,
    footprint: Footprint,
    *,
    bbox: BoundingBox,
) -> tuple[float, float, float, float] | None:
    resolved_model = _first_resolved_step_model(pcb, footprint, pcb_path)
    if resolved_model is None:
        return None
    model, step_bytes = resolved_model
    pose = kicad_model_local_pose(pcb, footprint, model)
    model_hash = hashlib.sha256(step_bytes).hexdigest()
    try:
        bounds = _geometer_model_bounds(
            step_bytes,
            model_hash=model_hash,
            pose_signature=pose.signature,
            transform_matrix=pose.matrix,
            model_label=str(getattr(model, "path", "")),
        )
    except Exception as exc:
        log.warning(
            "Geometer model bounds failed for %s: %s",
            _footprint_designator(footprint),
            exc,
        )
        return None
    return model_local_bounds_to_svg_rect(bounds, footprint, bbox=bbox)


def _geometer_model_bounds(
    step_bytes: bytes,
    *,
    model_hash: str,
    pose_signature: tuple[float, ...],
    transform_matrix: Matrix4,
    model_label: str,
) -> dict[str, object]:
    cache_key = (model_hash, pose_signature)
    cached = _MODEL_BOUNDS_CACHE.get(cache_key)
    if cached is not None:
        return cached
    try:
        import geometer
    except Exception as exc:  # pragma: no cover - dependency failure path
        raise RuntimeError(
            "The geometer Python package is required for KiCad Cruncher model bounds."
        ) from exc
    label = model_label.strip() or f"hash:{model_hash[:12]}"
    log.info("Computing Geometer model bounds: %s (hash=%s)", label, model_hash[:12])
    result = geometer.model_bounds(step_bytes, model_transform=transform_matrix)
    bounds = dict(result.bounds)
    _MODEL_BOUNDS_CACHE[cache_key] = bounds
    return bounds


def _render_footprint_pad_shape_group(
    footprint: Footprint,
    *,
    designator: str,
    side: str,
    color: str,
    line_width: float,
    opacity: float,
    bbox: BoundingBox,
) -> list[str]:
    """``pad_shape``: each copper pad on the side in its own shape, and each
    non-plated hole (``footprint_pad_shapes``), unfilled in the assembly_hlr paint."""
    shapes = footprint_pad_shapes(footprint, side, (float(bbox.min_x), float(bbox.min_y)))
    paths = [
        f'<path d="{_polygon_path(polygon)}" fill="none" data-bounds-kind="pad_shape"/>'
        for polygon in shapes
    ]
    if not paths:
        return []
    return _svg_component_projection_group(
        designator, "pad_shape", paths, color=color, line_width=line_width, opacity=opacity
    )


def _polygon_path(polygon: object) -> str:
    """One polygon's rings as closed SVG path commands."""
    rings = [polygon.exterior, *polygon.interiors]  # type: ignore[attr-defined]
    return "".join(
        "M"
        + "L".join(f"{_fmt(x)} {_fmt(y)}" for x, y in list(ring.coords)[:-1])
        + "Z"
        for ring in rings
    )


def _render_footprint_pad_bounds_rect(
    footprint: Footprint,
    *,
    bbox: BoundingBox,
    color: str,
) -> str:
    rect = _footprint_pad_bounds_rect_values(footprint, bbox=bbox)
    if rect is None:
        return ""
    return _svg_rect_from_values(
        rect,
        color=color,
        data_attrs={"data-bounds-kind": "pads"},
    )


def _footprint_pad_bounds_rect_values(
    footprint: Footprint,
    *,
    bbox: BoundingBox,
) -> tuple[float, float, float, float] | None:
    """The box of the footprint's pad lands on its side's outer copper (``footprint_pad_box``)."""
    box = footprint_pad_box(
        footprint, _footprint_side(footprint), (float(bbox.min_x), float(bbox.min_y))
    )
    if box is None:
        return None
    x0, y0, x1, y1 = box
    return x0, y0, x1 - x0, y1 - y0


def _svg_rect_from_values(
    rect: tuple[float, float, float, float],
    *,
    color: str,
    data_attrs: Mapping[str, str],
) -> str:
    x, y, width, height = rect
    attrs = " ".join(
        f'{html.escape(str(key))}="{html.escape(str(value))}"'
        for key, value in sorted(data_attrs.items())
        if value
    )
    return (
        f'<rect x="{_fmt(x)}" y="{_fmt(y)}" width="{_fmt(width)}" height="{_fmt(height)}" '
        f'stroke="{html.escape(color)}" fill="none" {attrs}/>'
    )


def _render_a0_board_outputs(
    config: _PcbSvgConfig,
    input_file: Path,
    *,
    output_dir: Path,
    embedded_only: bool = False,
    ui: CruncherUI | None = None,
) -> int:
    from kicad_monkey.kicad_model_resolver import resolve_board_step_resolver

    load_started_at = time.perf_counter()
    log.info("%s", stage_start_text(f"PCB SVG: loading {input_file.name}"))
    if ui is not None:
        with ui.spinner(f"Loading {input_file.name}..."):
            pcb, pcb_path = _load_kicad_pcb(input_file, config)
    else:
        pcb, pcb_path = _load_kicad_pcb(input_file, config)
    pcb._kcr_embedded_models_only = bool(embedded_only)
    model_resolver = resolve_board_step_resolver(
        pcb,
        project_root=pcb_path.parent,
        embedded_only=embedded_only,
    )
    load_elapsed = time.perf_counter() - load_started_at
    log.info(
        "%s",
        stage_done_text(
            f"PCB SVG: loaded {pcb_path.name} in {load_elapsed:.2f}s"
        ),
    )
    if ui is not None:
        ui.step_ok("Loaded board", pcb_path.name, elapsed_s=load_elapsed)
    # A components key that is one of this board's designators is exact.
    config.set_board_designators(board_designators(pcb))
    canvas = config.global_options.canvas
    outline_width = config.global_options.styles.get("board_outline", {}).get("line_width_mm")
    # One canvas for every view and layer output: global.canvas, drawn outline width.
    render_cache = PcbSvgCompositionRenderCache(
        pcb,
        document_id=board_source_document_id(pcb),
        canvas=PcbSvgCanvas(
            canvas.bounds,
            canvas.margin_mm,
            float(outline_width) if isinstance(outline_width, int | float) else None,
        ),
    )
    # The command's Geometer pool, set on the projection cache for each board.
    session = PcbSvgSession(
        pcb,
        render_cache,
        workers=_get_assembly_projection_cache().workers,
        embedded_only=embedded_only,
    )
    board_name = pcb_path.stem
    layer_manifest: dict[str, object] = {}
    view_manifest: dict[str, object] = {}
    manifest: dict[str, object] = {
        "schema": "pcb.svg.manifest.a0",
        "board": board_name,
        "source_input": input_file.name,
        "source_pcb": pcb_path.name,
        "layer_outputs": layer_manifest,
        "views": view_manifest,
    }
    labels: list[str] = []
    if bool(config.layer_outputs.get("enabled", True)):
        phys_toks, virt_toks = _layer_output_token_groups(config, pcb)
        labels.extend(f"layer {tok}" for tok in (*phys_toks, *virt_toks))
    enabled_views = config.enabled_views()
    labels.extend(f"view {v.name}" for v in enabled_views)
    name_width = min(max((len(lbl) for lbl in labels), default=14), 34)
    if ui is not None and labels:
        ui.section("Outputs", f"{board_name} ({len(labels)})")
    written = _render_a0_layer_outputs(
        config,
        pcb,
        pcb_path,
        output_dir=output_dir,
        board_name=board_name,
        layer_manifest=layer_manifest,
        render_cache=render_cache,
        session=session,
        ui=ui,
        name_width=name_width,
    )
    written += _render_a0_configured_views(
        config,
        pcb,
        pcb_path,
        output_dir=output_dir,
        board_name=board_name,
        view_manifest=view_manifest,
        render_cache=render_cache,
        session=session,
        ui=ui,
        name_width=name_width,
    )
    for level, label, detail in model_resolver.summary.summary_messages():
        if level == "warn":
            log.warning("%s: %s", label, detail)
            if ui is not None:
                ui.step_warn(label, detail)
        else:
            log.info("%s: %s", label, detail)
            if ui is not None:
                ui.step_info(label, detail)
    output_dir.mkdir(parents=True, exist_ok=True)
    manifest_name = f"{board_name}__views.json"
    manifest_path = output_dir / manifest_name
    manifest_path.write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    if ui is not None:
        ui.step_info("Manifest", manifest_name)
    return written + 1


def _render_pcb_svg_to_output(
    input_files: list[Path],
    output_dir: Path,
    config_by_input: dict[Path, _PcbSvgConfig],
    *,
    cache_dir: Path | None = None,
    no_cache: bool = False,
    workers: int = 4,
    embedded_only: bool = False,
    ui: CruncherUI | None = None,
) -> int:
    started = time.perf_counter()
    output_parent = output_dir.resolve().parent
    output_parent.mkdir(parents=True, exist_ok=True)
    total_written = 0
    projections = _get_assembly_projection_cache()
    caches: list[KcrCache] = []
    # One Geometer pool for the command; workers start only for cache misses.
    with (
        GeometerWorkers(workers, None) as pool,
        tempfile.TemporaryDirectory(
            prefix=".kicad-cruncher-pcb-svg-",
            dir=output_parent,
        ) as temporary,
    ):
        staging_output = Path(temporary) / "output"
        for input_file in input_files:
            resolved_input = input_file.resolve()
            config = config_by_input.get(resolved_input)
            if config is None:
                log.error("No pcb-svg config resolved for input: %s", resolved_input)
                if ui is not None:
                    ui.step_err("No pcb-svg config resolved for input:", str(resolved_input))
                return 1
            cache, _mode = command_cache(cache_dir, no_cache, resolved_input)
            if cache is not None and cache.directory.is_relative_to(output_dir.resolve()):
                log.error("PCB SVG output must not contain the cache: %s", cache.directory)
                if ui is not None:
                    ui.step_err("PCB SVG output must not contain the cache:", str(cache.directory))
                return 1
            pool.cache = cache
            projections.workers = pool
            try:
                if ui is not None:
                    total_written += _render_a0_board_outputs(
                        config,
                        resolved_input,
                        output_dir=staging_output,
                        embedded_only=embedded_only,
                        ui=ui,
                    )
                else:
                    total_written += _render_a0_board_outputs(
                        config,
                        resolved_input,
                        output_dir=staging_output,
                        embedded_only=embedded_only,
                    )
            except Exception as exc:
                log.error("PCB SVG generation failed for %s: %s", input_file.name, exc)
                if ui is not None:
                    ui.step_err(f"PCB SVG generation failed for {input_file.name}:", str(exc))
                return 1
            finally:
                projections.workers = None
            caches.extend([cache] if cache is not None else [])
        written = sorted(
            p.relative_to(staging_output).as_posix() for p in staging_output.rglob("*.svg")
        )
        _publish_staged_pcb_svg_tree(staging_output, output_dir)
    for relative in written:
        log.info("Wrote SVG: %s", output_dir.resolve().joinpath(*relative.split("/")))
    for cache in caches:
        cache.finish()
        log_cache_summary(log, cache.hits, cache.writes, cache.directory)
        if ui is not None and (cache.hits or cache.writes):
            ui.step_info("Cache", f"{cache.hits} reused, {cache.writes} stored ({cache.directory})")
    log.info(
        "Successfully generated %s PCB SVG artifact file(s) into %s",
        total_written,
        output_dir.resolve(),
    )
    if ui is not None:
        ui.summary_banner(
            "PCB SVG",
            "complete",
            elapsed_s=time.perf_counter() - started,
            ok=True,
            kv_rows=(
                ("Output", str(output_dir.resolve())),
                ("Artifacts", f"{total_written} file(s) written"),
            ),
        )
    return 0


def cmd_pcb_svg(args: argparse.Namespace) -> int:
    """Handle pcb-svg subcommand."""
    from kicad_cruncher.kicad_cruncher_live_ipc import LiveIpcError, live_pcb_read_context

    ui = CruncherUI.from_args(args)
    try:
        with live_pcb_read_context(args, client_name="kcr-pcb-svg"):
            return _cmd_pcb_svg_body(args, ui)
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        log.error(str(exc))
        ui.step_err("PCB SVG live error:", str(exc))
        return 1


def _cmd_pcb_svg_body(args: argparse.Namespace, ui: CruncherUI) -> int:
    raw_file = str(args.file) if args.file else None
    input_files = _resolve_explicit_input(raw_file)
    if input_files is None:
        return 1
    if any(not _validate_input_file(input_file) for input_file in input_files):
        return 1
    output_dir = _resolve_pcb_svg_output_dir(args.output)
    raw_config = getattr(args, "config", None)
    if raw_config:
        config_display = str(Path(raw_config).resolve())
    elif len(input_files) == 1:
        config_display = str(pcb_svg_config_path(input_files[0]))
    else:
        config_display = f"{PCB_SVG_CONFIG_FILENAME} beside each input"
    auto_detected: str | None = None
    if not raw_file:
        auto_detected = (
            input_files[0].name
            if len(input_files) == 1
            else f"{len(input_files)} input file(s)"
        )
    subject = input_files[0].name if len(input_files) == 1 else f"{len(input_files)} input(s)"
    header_rows: list[tuple[str, str]] = []
    if not auto_detected:
        header_rows.append(
            (
                "Input" if len(input_files) == 1 else "Inputs",
                str(input_files[0]) if len(input_files) == 1 else f"{len(input_files)} file(s)",
            )
        )
    header_rows.extend([("Output", str(output_dir.resolve())), ("Config", config_display)])
    ui.header("PCB SVG", subject, rows=header_rows, auto_detected=auto_detected)
    try:
        config_by_input, created_configs = _resolve_pcb_svg_configs(args, input_files)
    except ValueError as exc:
        log.error(str(exc))
        ui.step_err("Configuration error:", str(exc))
        return 1
    if created_configs:
        for config_path in created_configs:
            log.info("Created pcb-svg config template: %s", config_path)
            ui.step_info("Created config template:", str(config_path))
        log.info("pcb-svg config template created and defaulted for this invocation.")
    return _render_pcb_svg_to_output(
        input_files,
        output_dir,
        config_by_input,
        cache_dir=getattr(args, "cache_dir", None),
        no_cache=bool(getattr(args, "no_cache", False)),
        workers=int(getattr(args, "workers", 4)),
        embedded_only=bool(getattr(args, "embedded_only", False)),
        ui=ui,
    )


def add_pcb_svg_option_arguments(parser: argparse.ArgumentParser) -> None:
    """Add shared PCB SVG flags to the pcb-svg command."""
    parser.add_argument(
        "--config",
        type=Path,
        help=(
            f"path to {PCB_SVG_CONFIG_SCHEMA} JSON/JSONC config. If omitted, pcb-svg "
            f"uses <stem>.{PCB_SVG_CONFIG_FILENAME} beside each input (the .kicad_pro's "
            f"stem, or a lone board's own), else the folder's {PCB_SVG_CONFIG_FILENAME}, "
            f"writing <stem>.{PCB_SVG_CONFIG_FILENAME} with the board's components when "
            "neither exists."
        ),
    )
    parser.add_argument(
        "--doc",
        "--pcbdoc",
        dest="pcbdoc",
        type=str,
        help="with .kicad_pro input, select a specific .kicad_pcb by filename, stem, or path",
    )
    parser.add_argument(
        "--views",
        "--pcb-views",
        dest="pcb_views",
        type=str,
        help="comma-separated view names plus layers, all, or none",
    )
    parser.add_argument(
        "--layers",
        "--pcb-layers",
        dest="pcb_layers",
        type=str,
        help="comma-separated physical PCB layers when layer outputs are enabled",
    )
    parser.add_argument(
        "--scale",
        "--pcb-svg-scale",
        dest="pcb_svg_scale",
        type=float,
        default=None,
        help=f"SVG display scale (default: config or {PCB_DEFAULT_SVG_SCALE})",
    )
    parser.add_argument(
        "--size-unit",
        "--pcb-svg-size-unit",
        dest="pcb_svg_size_unit",
        type=str,
        default=None,
        help="SVG width/height unit suffix",
    )
    parser.add_argument(
        "--clean-output",
        dest="pcb_clean_output",
        action="store_true",
        help="request clean output behavior in the resolved config",
    )
    parser.add_argument(
        "--embedded-only",
        action="store_true",
        help="resolve only kicad-embed:// STEP models; skip external KiCad library paths",
    )
    add_cache_arguments(parser)
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(parser, live_help="Render PCB SVGs from the open KiCad PCB snapshot over IPC")


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    """Register the pcb-svg command parser."""
    parser = subparsers.add_parser(
        "pcb-svg",
        help="generate PCB SVG design views and optional layer outputs",
        description=(
            "Generate configured KiCad PCB SVG design views and optional layer outputs "
            "from .kicad_pcb or .kicad_pro files. Uses <stem>.pcb.svg.config "
            "JSON/JSONC configs and supports Geometer-backed assembly HLR and 3D illustration layers."
        ),
        epilog=(
            "Examples:\n"
            "  kcr pcb-svg board.kicad_pcb\n"
            "  kcr pcb-svg project.kicad_pro --views top_assy_view\n"
            "  kcr pcb-svg board.kicad_pcb --config board.pcb.svg.config "
            "-o output/pcb-svg\n"
            "  kcr pcb-svg board.kicad_pcb --layers F.Cu,Edge.Cuts --views layers"
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "file",
        nargs="?",
        help="KiCad PCB or project file; optional when one .kicad_pro/.kicad_pcb is in CWD",
    )
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        help="output directory (default: ./output/pcb-svg)",
    )
    add_pcb_svg_option_arguments(parser)
    parser.add_argument(
        "--workers",
        type=_workers,
        default=4,
        help=(
            "Geometer worker processes for model HLR projections, 1 to 64 (default: 4); "
            "workers start only for projections missing from the cache"
        ),
    )
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=argparse.SUPPRESS,
        help="disable ANSI colors and animated spinners",
    )
    parser.set_defaults(handler=cmd_pcb_svg)
    return parser


def _workers(value: str) -> int:
    count = int(value)
    if not 1 <= count <= 64:
        raise argparse.ArgumentTypeError("workers must be between 1 and 64")
    return count


__all__ = [
    "add_pcb_svg_option_arguments",
    "cmd_pcb_svg",
    "register_parser",
]
