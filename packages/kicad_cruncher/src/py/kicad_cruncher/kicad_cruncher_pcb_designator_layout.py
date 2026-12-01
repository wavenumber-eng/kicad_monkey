"""Assembly designators: style, geometry source and the largest label inside a region.

One path for toon and pcb-svg:

- **Style:** the view's ``styles.assembly_designators``, then the matching
  ``selector_overrides``, then ``components.<ref>.assembly_designators``, all keys.
- **Geometry source:** the projection the view's HLR uses for the component,
  its ``components.<ref>.projection`` else the view's ``assembly_hlr_mode``
  (``detail`` when unset), matching the native Rust implementation. ``pad_bounds``, ``pad_shape`` or
  ``none`` label the pads (``PAD_PROJECTIONS``); any other the model.
- **Fit:** a rotated-box search on the part's turn and on +90 degrees, preferring
  the horizontal on a tie, with ``box_fill_ratio`` (0.05 to 1) and
  ``max_font_size_mm``. There is no minimum size: every positive fit is drawn.
  ``FitSession`` caches the fit of a region given in a drawing's local frame,
  so copies of one drawing at one rotation fit once and are moved by their
  offset (shared relative-fit session).
"""

from __future__ import annotations

import math
import re
from collections.abc import Callable, Hashable, Mapping
from typing import Any

from shapely.geometry import Point, Polygon
from shapely.prepared import prep

Fit = tuple[float, float, float, float]
# Keys pcb-svg's earlier box-centre labels read; a config that sets them still loads.
REMOVED_KEYS = ("min_font_size_mm", "rotation_aspect_threshold", "rotation_direction")
PAD_PROJECTIONS = frozenset({"pad_bounds", "pad_shape", "none"})
_RANGE = re.compile(r"^([^0-9]+)([0-9]+)-([^0-9]*)([0-9]+)$")
_DIGITS = re.compile(r"[0-9]+")


def fill_ratio(style: Mapping[str, object]) -> float:
    return min(1.0, max(0.05, float(style.get("box_fill_ratio", 0.8))))  # type: ignore[arg-type]


def component_projection(config: Any, designator: str, view_mode: str = "detail") -> str:
    """The component's projection: its override, else the view's ``assembly_hlr_mode``."""
    override = config.component(designator)
    if override and override.projection:
        return str(override.projection)
    return view_mode


def selector_matches(designator: str, selector: str) -> bool:
    """A selector key, matched case-insensitively (``str.upper``).

    A prefix ends in ``*`` or is letters only (``TP*``, ``TP``). A range is
    ``<P><n>-<P2><m>``: P is any run of non-digits and P2 is empty or P
    (``U5-U15``, ``U$1-U$9``); it takes, inclusively, a designator that is
    exactly P and digits. Any other selector matches nothing. A key that is a
    designator on the board is exact, never a selector (``key_matches`` on the
    config); one matcher serves ``components`` and ``selector_overrides``
    (owner, 2026-11-25).
    """
    upper = designator.strip().upper()
    key = selector.strip().upper()
    if key.endswith("*"):
        return upper.startswith(key[:-1])
    if key.isalpha():
        return upper.startswith(key)
    ranged = _RANGE.match(key)
    if ranged is None:
        return False
    prefix, start, other, end = ranged.groups()
    if other not in ("", prefix) or not upper.startswith(prefix):
        return False
    number = upper[len(prefix) :]
    if not _DIGITS.fullmatch(number):
        return False
    low, high = sorted((int(start), int(end)))
    return low <= int(number) <= high


def designator_style(styles: Mapping[str, Any], config: Any, designator: str) -> dict:
    """One component's resolved ``assembly_designators`` style, all keys."""
    from .kicad_cruncher_label_style import merge_label_style

    style = dict(styles.get("assembly_designators", {}))
    selectors = style.get("selector_overrides")
    if isinstance(selectors, Mapping):
        for selector, override in selectors.items():
            if isinstance(override, Mapping) and config.key_matches(str(selector), designator):
                style = merge_label_style(style, dict(override))
    component = config.component(designator)
    if component and component.assembly_designators:
        style = merge_label_style(style, component.assembly_designators)
    return style


DEFAULT_OBLIQUE_MIN_ASPECT_RATIO = 1.2


def _region_axis_aspect_ratio(region: Any, axis_deg: float) -> float:
    parts = (
        [region]
        if region.geom_type == "Polygon"
        else [p for p in region.geoms if p.geom_type == "Polygon" and not p.is_empty]
    )
    rad = math.radians(-axis_deg)
    cosine, sine = math.cos(rad), math.sin(rad)
    min_x = math.inf
    max_x = -math.inf
    min_y = math.inf
    max_y = -math.inf
    for part in parts:
        for x, y in part.exterior.coords:
            lx = float(x) * cosine - float(y) * sine
            ly = float(x) * sine + float(y) * cosine
            if lx < min_x:
                min_x = lx
            if lx > max_x:
                max_x = lx
            if ly < min_y:
                min_y = ly
            if ly > max_y:
                max_y = ly
    if not math.isfinite(min_x):
        return 1.0
    w = max_x - min_x
    h = max_y - min_y
    short_side = min(w, h)
    if short_side <= 1e-9:
        return math.inf
    return max(w, h) / short_side


def oblique_min_aspect_ratio(style: Mapping[str, object]) -> float:
    raw = style.get("oblique_min_aspect_ratio", DEFAULT_OBLIQUE_MIN_ASPECT_RATIO)
    return max(1.0, float(raw))  # type: ignore[arg-type]


def fit_label(text: str, region: Any, style: dict, base_rotation: float) -> Fit | None:
    """Match the native polygon candidate/rectangle-fit rule, preserving voids."""
    if region.is_empty:
        return None
    covered = prep(region)
    parts = (
        [region]
        if region.geom_type == "Polygon"
        else [p for p in region.geoms if p.geom_type == "Polygon"]
    )
    x0, y0, x1, y1 = region.bounds
    candidates = []

    def add(p: Any) -> None:
        xy = (p.x, p.y)
        if covered.covers(p) and xy not in candidates:
            candidates.append(xy)

    for p in [region.centroid, region.representative_point(), Point((x0 + x1) / 2, (y0 + y1) / 2)]:
        add(p)
    for part in sorted(parts, key=lambda p: (*p.bounds, p.area)):
        for p in [
            part.centroid,
            part.representative_point(),
            Point((part.bounds[0] + part.bounds[2]) / 2, (part.bounds[1] + part.bounds[3]) / 2),
        ]:
            add(p)
    for ix in range(1, 4):
        for iy in range(1, 4):
            add(Point(x0 + (x1 - x0) * ix / 4, y0 + (y1 - y0) * iy / 4))
    aspect = max(1, len(text) * 0.62)
    primary = ((base_rotation + 90) % 180) - 90
    secondary = ((base_rotation + 180) % 180) - 90
    min_oblique_ar = oblique_min_aspect_ratio(style)
    is_oblique = abs(primary) > 1e-3 and abs(abs(primary) - 90.0) > 1e-3
    if (
        is_oblique
        and min_oblique_ar > 1.0
        and _region_axis_aspect_ratio(region, primary) < min_oblique_ar
    ):
        rotations = [0.0, -90.0]
    else:
        rotations = [primary, secondary]
    best = None
    for rotation in rotations:
        radians = rotation * math.pi / 180.0
        cosine, sine = math.cos(radians), math.sin(radians)
        # Snap right angles as affinity.rotate does, and build each fit
        # rectangle directly instead of two transformed geometries.
        cosine = 0.0 if abs(cosine) < 2.5e-16 else cosine
        sine = 0.0 if abs(sine) < 2.5e-16 else sine
        raw = 0.0
        center = None
        for x, y in candidates:
            low, high = 0.0, max(x1 - x0, y1 - y0)
            for _ in range(12):
                size = (low + high) / 2
                half_width, half_height = aspect * size / 2, size / 2
                rect = Polygon(
                    [
                        (px * cosine - py * sine + x, px * sine + py * cosine + y)
                        for px, py in [
                            (half_width, -half_height),
                            (half_width, half_height),
                            (-half_width, half_height),
                            (-half_width, -half_height),
                        ]
                    ]
                )
                if covered.covers(rect):
                    low = size
                else:
                    high = size
            if low > raw + 1e-9:
                raw, center = low, (x, y)
        if center is None:
            continue
        size = min(max(0.0, float(style.get("max_font_size_mm", 2.5))), raw * fill_ratio(style))
        candidate = (center[0], center[1], size, rotation)
        if size > 0 and (
            best is None
            or size > best[2] + 1e-6
            or (abs(size - best[2]) <= 1e-6 and abs(rotation) < abs(best[3]))
        ):
            best = candidate
    return best


class FitSession:
    """Fits of regions in a drawing's local frame, each found once per command."""

    def __init__(self) -> None:
        self._fits: dict[Hashable, Fit | None] = {}

    def fit(
        self,
        key: Hashable,
        local_region: Callable[[], Any],
        offset: tuple[float, float],
        text: str,
        style: dict,
        base_rotation: float,
    ) -> Fit | None:
        """The fit of ``local_region()`` moved by ``offset``; the region is built on a miss."""
        cache_key = (
            key,
            text,
            base_rotation,
            float(style.get("max_font_size_mm", 2.5)),
            fill_ratio(style),
            oblique_min_aspect_ratio(style),
        )
        if cache_key not in self._fits:
            self._fits[cache_key] = fit_label(text, local_region(), style, base_rotation)
        fit = self._fits[cache_key]
        if fit is None:
            return None
        x, y, size, rotation = fit
        return x + offset[0], y + offset[1], size, rotation


__all__ = [
    "PAD_PROJECTIONS",
    "REMOVED_KEYS",
    "Fit",
    "FitSession",
    "component_projection",
    "designator_style",
    "fill_ratio",
    "fit_label",
    "selector_matches",
]
