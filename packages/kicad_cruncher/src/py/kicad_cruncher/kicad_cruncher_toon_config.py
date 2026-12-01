"""Toon is a built-in pcb-svg config: the preset, its themes, view sides and ``--assembly``.

As acr's ``pcb_illustration_config.py``. ``resources/toon.config.json`` is the
preset, shared by both languages; a user's ``toon.config`` overlays it. Toon
draws through the pcb-svg session (``kicad_cruncher_pcb_svg_compositor``), so
these rules only choose the config, the views and their tokens.
"""

from __future__ import annotations

import copy
import importlib.resources
import json
import re
from pathlib import Path
from typing import Any

from .config_json import load_json_config
from .kicad_cruncher_label_style import merge_label_style, validate_label_style
from .kicad_cruncher_pcb_svg_config import _PcbSvgConfig, drop_removed_designator_keys

THEMES = {
    "saved": ("auto", "#F5F5F5"),
    "white": ("#EEEEEE", "#000000"),
    "black": ("#000000", "#F5F5F5"),
    "blue": ("#1D4F91", "#F5F5F5"),
    "red": ("#A62A2A", "#F5F5F5"),
    "purple": ("#6F3C8A", "#F5F5F5"),
    "yellow": ("#D6A600", "#F5F5F5"),
    "green": ("#176B3A", "#F5F5F5"),
}
# Tokens that need a qualified board profile, and those a one-footprint view drops.
_BOARD_TOKENS = {
    "BOARD_SUBSTRATE",
    "SOLDERMASK_FILM_TOP",
    "SOLDERMASK_FILM_BOTTOM",
    "BOARD_CUTOUTS",
}
_FOOTPRINT_DROPPED = {*_BOARD_TOKENS, "BOARD_OUTLINE"}


def default_config() -> dict:
    return json.loads(
        importlib.resources.files("kicad_cruncher")
        .joinpath("resources/toon.config.json")
        .read_text("utf-8")
    )


def overlay(base: dict, value: dict) -> dict:
    result = copy.deepcopy(base)
    for key, item in value.items():
        result[key] = (
            overlay(result[key], item)
            if isinstance(item, dict) and isinstance(result.get(key), dict)
            else copy.deepcopy(item)
        )
    return result


def resolve_config(args: Any, path: Path | None) -> dict:
    config = default_config()
    if path is not None and path.exists():
        value = load_json_config(path)
        if not isinstance(value, dict):
            raise ValueError("Toon config must be an object")
        config = overlay(config, value)
    if args.theme is not None or args.soldermask_color is not None:
        mask, silk = THEMES[args.theme or "saved"]
        if args.soldermask_color is not None:
            mask = args.soldermask_color
            if mask != "auto" and not re.fullmatch(r"#[0-9a-fA-F]{6}", mask):
                raise ValueError("soldermask color must be auto or #RRGGBB")
            silk = "contrast"

        def colors(styles: dict) -> None:
            styles.setdefault("soldermask_film", {})["color"] = mask
            for key in [
                "silkscreen_component_graphics",
                "silkscreen_designators",
                "silkscreen_board_graphics",
            ]:
                styles.setdefault(key, {})["color"] = silk

        colors(config.setdefault("global", {}).setdefault("styles", {}))
        for view in config.get("views", []):
            if "styles" in view:
                colors(view["styles"])

    def booleans(value):
        if isinstance(value, dict):
            for key, item in value.items():
                if key in {"enabled", "mirror", "mirror_bottom_view"} and type(item) is not bool:
                    raise ValueError(f"{key} must be a boolean")
                booleans(item)
        elif isinstance(value, list):
            for item in value:
                booleans(item)

    booleans(config)
    drop_removed_designator_keys(config)
    _PcbSvgConfig.from_dict(config)
    validate_label_style(
        config["global"]["styles"].get("assembly_designators", {}),
        "global.styles.assembly_designators",
    )
    for ref, component in config.get("components", {}).items():
        validate_label_style(
            component.get("assembly_designators", {}), f"components.{ref}.assembly_designators"
        )
    return config


def views(config: dict, requested: list[str]) -> list[tuple[str, dict]]:
    """The enabled view for each requested side, by name or by its side's layers."""
    enabled = [view for view in config.get("views", []) if view.get("enabled", True)]
    result = []
    for side in requested:
        names = [
            v
            for v in enabled
            if str(v.get("name", "")).lower() in {side, f"toon_{side}", f"toon-{side}"}
        ]
        matches = names or [
            v
            for v in enabled
            if any(
                t in v.get("layers", [])
                for t in (
                    ["F.Cu", "F.SilkS", "TOP", "ILLUSTRATION_TOP"]
                    if side == "top"
                    else ["B.Cu", "B.SilkS", "BOTTOM", "ILLUSTRATION_BOTTOM"]
                )
            )
        ]
        if len(matches) > 1:
            raise ValueError(f"more than one enabled {side} Toon view")
        if matches:
            validate_label_style(
                matches[0].get("styles", {}).get("assembly_designators", {}),
                f"views.{matches[0].get('name')}.styles.assembly_designators",
            )
            result.append((side, matches[0]))
    if not result:
        raise ValueError("No requested Toon view is enabled")
    return result


def view_styles(config: dict, view: dict) -> dict:
    """A view's styles: the global styles under the view's, labels merged by key."""
    styles = overlay(config["global"]["styles"], view.get("styles", {}))
    styles["assembly_designators"] = merge_label_style(
        config["global"]["styles"].get("assembly_designators", {}),
        view.get("styles", {}).get("assembly_designators", {}),
    )
    return styles


def view_tokens(
    view: dict, side: str, *, assembly: bool, qualified: bool, footprint: bool
) -> list[str]:
    """A view's pcb-svg tokens for Toon.

    A board without a qualified profile draws no substrate, film or cutouts;
    a one-footprint view draws no board shapes either. ``--assembly`` adds the
    side's designators right after its illustration.
    """
    tokens = list(view["layers"])
    if not qualified:
        tokens = [t for t in tokens if t not in _BOARD_TOKENS]
    if footprint:
        tokens = [t for t in tokens if t not in _FOOTPRINT_DROPPED]
    illustration = f"ILLUSTRATION_{side.upper()}"
    labels = f"ASSEMBLY_DESIGNATORS_{side.upper()}"
    if assembly and labels not in tokens:
        at = tokens.index(illustration) + 1 if illustration in tokens else len(tokens)
        tokens.insert(at, labels)
    return tokens


__all__ = [
    "THEMES",
    "default_config",
    "overlay",
    "resolve_config",
    "view_styles",
    "view_tokens",
    "views",
]
