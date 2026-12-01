"""Label paint inheritance shared by Toon configuration and composition."""

from __future__ import annotations

import math
import re

LABEL_PAINT_FIELDS = frozenset(
    {"color", "opacity", "stroke_color", "stroke_width_mm", "stroke_width_pct"}
)


def validate_label_style(style: object, path: str) -> None:
    if not isinstance(style, dict):
        raise ValueError(f"{path} must be an object")
    for key in ("color", "stroke_color"):
        if key in style and (
            not isinstance(style[key], str)
            or re.fullmatch(r"#[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?", style[key]) is None
        ):
            raise ValueError(f"{path}.{key} must be #RRGGBB or #RRGGBBAA")
    for key in ("opacity", "stroke_width_mm", "stroke_width_pct"):
        if key not in style:
            continue
        value = style[key]
        try:
            number = float(value) if type(value) in (int, float) else float("nan")
        except OverflowError:
            number = float("nan")
        if not math.isfinite(number) or number < 0 or (key == "opacity" and number > 1):
            raise ValueError(
                f"{path}.{key} must be finite and non-negative"
                + (" and at most 1" if key == "opacity" else "")
            )


def merge_label_style(base: dict, override: dict) -> dict:
    """Nearest explicit width mode wins; percentage wins within one scope."""
    result = {**base, **override}
    if "stroke_width_mm" in override and "stroke_width_pct" not in override:
        result.pop("stroke_width_pct", None)
    return result


def label_stroke_width(style: dict, font_size: float) -> float:
    width = (
        font_size * (float(style["stroke_width_pct"]) / 100)
        if "stroke_width_pct" in style
        else float(style.get("stroke_width_mm", 0))
    )
    if not math.isfinite(width):
        raise ValueError("assembly_designators stroke width overflow")
    return width
