"""pcb-svg's component layers: ``ILLUSTRATION_*`` and ``ASSEMBLY_DESIGNATORS_*``.

Shared component-illustration layer renderer. Every copy of a model
is drawn from its key's art (``kicad_cruncher_model_art``) and classed by the
key's Geometer bounds against the visible board surface (+t/2 for top, -t/2
for bottom, tolerance 1e-6 mm):

- above: one bare ``<use>`` of the uncut art (``board-surface``);
- crosses: the uncut art through the ``open-space`` mask (``aperture``) and the
  art clipped at the surface through the ``board-occlusion`` mask
  (``board-surface``); when material covers the uncut art's box, only the
  clipped art, bare;
- below: the uncut art through the ``open-space`` mask only, and nothing when
  material covers its envelope.

On a board without a qualified profile or thickness, authored-side copies are
bare ``<use>`` elements (``authored-side-fallback``) and opposite-side copies
are omitted. The two masks are written into the layer's ``<defs>`` only when
some copy has an aperture; they cover the canvas and every drawn copy's art,
padded 0.1 mm. Ids carry the side, so one view may draw both sides.

The one designator path serves toon and pcb-svg (design log 5). A component
whose projection (its own, else the view's ``assembly_hlr_mode``, as its HLR)
is ``pad_bounds`` or ``none`` is labelled on its pads
(``kicad_cruncher_pcb_designator_pads``); any other on the area enclosed by
the outline lines of each drawing's board-surface art (``LocalArt.region``).
A footprint whose models give no drawing falls back to its pads and warns; a
drawing with no outline lines is omitted with a warning. Labels are written
readable for the view's reflection and carry ``data-geometry-source``.
"""

from __future__ import annotations

import logging
import math
import time
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any
from xml.etree import ElementTree as ET

from shapely import affinity
from shapely.geometry import box
from shapely.ops import unary_union
from shapely.prepared import prep

from .kicad_cruncher_label_style import label_stroke_width, validate_label_style
from .kicad_cruncher_model_art import ArtDefs, LocalArt, svg_element, svg_number
from .kicad_cruncher_pcb_board_occlusion import mount_side, reference, reference_value
from .kicad_cruncher_pcb_designator_layout import (
    PAD_PROJECTIONS,
    component_projection,
    designator_style,
    fit_label,
)
from .kicad_cruncher_pcb_designator_pads import footprint_pad_region
from .kicad_cruncher_pcb_illustration import embedded_models
from .logging_utils import log_component_progress, log_preparing_step_models, log_step_model_done

if TYPE_CHECKING:
    from .kicad_cruncher_pcb_svg_compositor import PcbSvgSession

log = logging.getLogger(__name__)
SURFACE_TOLERANCE_MM = 1e-6
MASK_PADDING_MM = 0.1

element = svg_element


def _step_progress(
    batch: str, labels: dict[str, tuple[str, str]]
) -> Callable[[str | None, int, int, bool], None]:
    """Log a Geometer batch as acr does; labels map job keys to (model, owner)."""

    def report(key: str | None, done: int, total: int, failed: bool) -> None:
        if key is None:
            log_preparing_step_models(log, batch, total)
            return
        name, owner = labels.get(key, ("?", "?"))
        log_step_model_done(log, batch, done, total, name, owner, failed=failed)

    return report


class PlacedRegion:
    """A key's label region placed by a copy's offset, tested in the key's local frame."""

    def __init__(self, entries: list[tuple[str, LocalArt]], offset: tuple[float, float]) -> None:
        self.entries = entries
        self.offset = offset
        boxes = [art.region.bounds for _key, art in entries if not art.region.is_empty]
        dx, dy = offset
        self.bounds = (
            (
                min(b[0] for b in boxes) + dx,
                min(b[1] for b in boxes) + dy,
                max(b[2] for b in boxes) + dx,
                max(b[3] for b in boxes) + dy,
            )
            if boxes
            else None
        )

    @property
    def is_empty(self) -> bool:
        return self.bounds is None

    @property
    def keys(self) -> tuple[str, ...]:
        return tuple(key for key, _art in self.entries)

    def local(self) -> Any:
        return unary_union([art.region for _key, art in self.entries])

    def intersects(self, geometry: Any) -> bool:
        if self.bounds is None:
            return False
        x0, y0, x1, y1 = geometry.bounds
        if x1 < self.bounds[0] or x0 > self.bounds[2] or y1 < self.bounds[1] or y0 > self.bounds[3]:
            return False
        moved = affinity.translate(geometry, xoff=-self.offset[0], yoff=-self.offset[1])
        return any(art.region.intersects(moved) for _key, art in self.entries)


def _intersects(region: Any, halo: Any) -> bool:
    bounds = region.bounds
    if bounds is None or len(bounds) != 4:
        return False
    x0, y0, x1, y1 = halo.bounds
    if x1 < bounds[0] or x0 > bounds[2] or y1 < bounds[1] or y0 > bounds[3]:
        return False
    return bool(region.intersects(halo))


def _label_visibility_mask(
    defs: ET.Element,
    covers: list,
    ref: str,
    area: Any,
    ident: str,
    surface_depth: float,
    padding: float = 2,
) -> str | None:
    """Transmit labels through later artwork, retaining its holes and exact alpha.

    ``covers`` holds ``(ref, depth, region, group)``; a region has ``bounds``
    and ``intersects``, as a placed key region or a shapely geometry does.
    """
    x0, y0, x1, y1 = area.bounds
    halo_bounds = box(x0 - padding, y0 - padding, x1 + padding, y1 + padding)
    own_rank = max((i for i, cover in enumerate(covers) if cover[0] == ref), default=-1)
    nearer = [
        group
        for rank, (other, depth, region, group) in enumerate(covers)
        if other != ref
        and (rank > own_rank if own_rank >= 0 else depth > surface_depth)
        and float(group.get("opacity", "1")) > 0
        and _intersects(region, halo_bounds)
    ]
    if not nearer:
        return None
    bounds = {
        "x": x0 - padding,
        "y": y0 - padding,
        "width": x1 - x0 + 2 * padding,
        "height": y1 - y0 + 2 * padding,
    }
    filter_id = ident + "-ink"
    ink = element(
        "filter",
        {
            "id": filter_id,
            "filterUnits": "userSpaceOnUse",
            "color-interpolation-filters": "sRGB",
            **bounds,
        },
    )
    ink.append(
        element(
            "feColorMatrix",
            {
                "type": "matrix",
                "values": "0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0",
            },
        )
    )
    defs.append(ink)
    mask = element(
        "mask",
        {
            "id": ident,
            "maskUnits": "userSpaceOnUse",
            "maskContentUnits": "userSpaceOnUse",
            "style": "mask-type:luminance",
            **bounds,
        },
    )
    mask.append(element("rect", {**bounds, "fill": "white"}))
    for group in nearer:
        mask.append(element("use", {"href": "#" + group.get("id"), "filter": f"url(#{filter_id})"}))
    defs.append(mask)
    return f"url(#{ident})"


@dataclass
class _Copy:
    depth: float
    ordinal: int
    footprint: Any
    model: Any
    job: Any
    offset: tuple[float, float]
    art: LocalArt
    mode: str  # "above", "crosses", "below" or "fallback"
    clip: Any | None = None
    clipped: LocalArt | None = None


@dataclass
class _Drawing:
    """One non-empty Geometer drawing of a footprint's model, and its copy if drawn."""

    key: str
    art: LocalArt
    copy: _Copy | None

    def surface(self) -> tuple[str, LocalArt]:
        """The board-surface art: clipped for a part that crosses the surface."""
        copy = self.copy
        if copy is not None and copy.clip is not None and copy.clipped is not None:
            return copy.clip.key, copy.clipped
        return self.key, self.art


@dataclass
class _Side:
    """One side's copies and drawings, prepared once per view for its layers."""

    copies: list[_Copy]
    drawings: dict[int, list[_Drawing]]
    covered: Any | None
    total: int
    full: bool


@dataclass
class ComponentLayers:
    """One view's component layers: model illustrations and assembly designators.

    Both use the side's prepared drawings, so a view that labels models without
    drawing them still asks Geometer for them (cached and shared with Toon).
    """

    session: PcbSvgSession
    styles: dict
    canvas: tuple[float, float, float, float]
    tokens: list[str]
    config: Any
    mirrored: bool = False
    excluded: frozenset[str] = frozenset()
    # The view's assembly_hlr_mode: a component's projection when it sets none.
    projection: str = "detail"
    models: int = 0
    warnings: list[str] = field(default_factory=list)
    # Designator fallbacks and omissions, which pcb-svg also logs.
    label_warnings: list[str] = field(default_factory=list)
    accepted: list[tuple[float, float, float, float]] = field(default_factory=list)
    milliseconds: float = 0.0
    _sides: dict[str, _Side] = field(default_factory=dict)
    _covers: list = field(default_factory=list)

    def _selected(self, footprint: Any) -> bool:
        ref = reference(footprint)
        scope = self.session.footprint_ref
        return ref not in self.excluded and (scope is None or ref == scope)

    def _prepare(self, side: str, footprints: list[Any] | None = None) -> _Side:
        """The side's drawings for ``footprints`` (every selected one when ``None``)."""
        prepared = self._sides.get(side)
        if prepared is not None and (prepared.full or footprints is not None):
            return prepared
        session = self.session
        pcb = session.pcb
        workers = session.workers
        style = self.styles.get("illustration", {})
        warnings = self.warnings
        visibility = session.visibility
        thickness = float(pcb.thickness)
        qualified = visibility.qualified and math.isfinite(thickness) and thickness > 0
        outline_width = float(style.get("outline_width_mm", 0.025))
        origin = session.origin
        illustrate = footprints is None
        chosen = (
            [f for f in pcb.footprints if self._selected(f)] if footprints is None else footprints
        )
        records = []
        labels: dict[str, tuple[str, str]] = {}
        for f in chosen:
            for model, step in embedded_models(
                pcb,
                f,
                warnings,
                embedded_only=session.embedded_only,
            ):
                job = session.model_jobs.job(pcb, f, model, step, side, style)
                records.append((f, model, job))
                labels.setdefault(
                    job.key, (str(model.path).removeprefix("kicad-embed://"), reference(f))
                )
        completed = (
            workers.complete([job for _f, _m, job in records], _step_progress(side, labels))
            if workers is not None
            else {}
        )
        total = len({id(f) for f, _model, _job in records})
        if illustrate:
            log.info("Rendering %s component illustrations: %d components", side, total)
        covered = prep(visibility.material) if qualified else None
        surface = thickness / 2 - SURFACE_TOLERANCE_MM
        copies: list[_Copy] = []
        drawings: dict[int, list[_Drawing]] = {}
        clip_jobs = []
        previous = None
        index = 0
        for f, model, job in records:
            if f is not previous:
                previous, index = f, index + 1
                if illustrate:
                    log_component_progress(log, "Illustrating", side, index, total, reference(f))
            ref = reference(f)
            result = completed.get(job.key)
            if result is None:
                continue
            if isinstance(result, Exception):
                warnings.append(f"{ref}: Geometer illustration omitted: {result}")
                continue
            warnings.extend(f"{ref}: {w}" for w in result.geometry.warnings)
            if result.metadata.empty:
                continue
            if result.metadata.bounds_mm is None:
                raise ValueError("nonempty model lacks actual bounds")
            bounds = result.metadata.bounds_mm
            art = session.arts.get(job.key, result, side, thickness, outline_width)
            drawing = _Drawing(job.key, art, None)
            drawings.setdefault(id(f), []).append(drawing)
            offset = (f.at_x - origin[0], f.at_y - origin[1])
            if covered is not None and art.hidden(offset, covered):
                continue
            if art.empty:
                continue
            depth = bounds[5] if side == "top" else -bounds[2]
            if covered is None:
                if mount_side(f) != side:
                    warnings.append(f"{ref}: unqualified opposite-side artwork omitted")
                    continue
                mode = "fallback"
            elif (bounds[2] >= surface) if side == "top" else (bounds[5] <= -surface):
                mode = "above"
            elif (bounds[5] < surface) if side == "top" else (bounds[2] > -surface):
                mode = "below"
            else:
                mode = "crosses"
            copy = _Copy(depth, len(copies), f, model, job, offset, art, mode)
            drawing.copy = copy
            if mode == "crosses":
                copy.clip = session.model_jobs.job(
                    pcb, f, model, job.step, side, style, clipped=True
                )
                clip_jobs.append(copy.clip)
                labels.setdefault(copy.clip.key, labels.get(job.key, ("?", ref)))
            copies.append(copy)
        clipped = (
            workers.complete(clip_jobs, _step_progress(f"{side} clipped", labels))
            if workers is not None
            else {}
        )
        for copy in copies:
            if copy.clip is None:
                continue
            ref = reference(copy.footprint)
            result = clipped.get(copy.clip.key)
            if result is None:
                continue
            if isinstance(result, Exception):
                warnings.append(f"{ref}: clipped illustration omitted: {result}")
                continue
            warnings.extend(f"{ref}: {w}" for w in result.geometry.warnings)
            if result.metadata.empty:
                continue
            art = session.arts.get(copy.clip.key, result, side, thickness, outline_width)
            if not art.empty:
                copy.clipped = art
        prepared = _Side(copies, drawings, covered, total, illustrate)
        self._sides[side] = prepared
        return prepared

    def illustration(self, side: str) -> ET.Element:
        started = time.perf_counter()
        try:
            return self._illustration(side)
        finally:
            self.milliseconds += (time.perf_counter() - started) * 1000

    def _illustration(self, side: str) -> ET.Element:
        token = f"ILLUSTRATION_{side.upper()}"
        layer = element("g", {"id": f"illustration-{side}", "data-layer-token": token})
        style = self.styles.get("illustration", {})
        if not style.get("enabled", True) or self.session.workers is None:
            return layer
        prepared = self._prepare(side)
        covered = prepared.covered
        # Ids carry the side, so one view may draw both illustration layers.
        defs = element("defs")
        art_defs = ArtDefs(defs, prefix=f"toon-art-{side}")
        open_space = f"url(#illustration-{side}-open-space)"
        board = f"url(#illustration-{side}-board-occlusion)"
        apertures = False
        drawn: set[int] = set()
        for copy in sorted(prepared.copies, key=lambda c: (c.depth, c.ordinal)):
            f, offset = copy.footprint, copy.offset
            branches: list[ET.Element] = []
            arts: list[LocalArt] = []
            if copy.mode in {"above", "fallback"}:
                domain = "board-surface" if copy.mode == "above" else "authored-side-fallback"
                branches.append(
                    art_defs.use(
                        copy.job.key, copy.art, offset, **{"data-visibility-domain": domain}
                    )
                )
                arts.append(copy.art)
            elif (
                copy.mode == "crosses" and covered is not None and copy.art.inside(offset, covered)
            ):
                # Material covers the uncut box: nothing shows through an opening.
                if copy.clip is None or copy.clipped is None:
                    continue
                branches.append(
                    art_defs.use(
                        copy.clip.key,
                        copy.clipped,
                        offset,
                        **{"data-visibility-domain": "board-surface"},
                    )
                )
                arts.append(copy.clipped)
            else:
                aperture = element("g", {"mask": open_space, "data-visibility-domain": "aperture"})
                aperture.append(art_defs.use(copy.job.key, copy.art, offset))
                branches.append(aperture)
                arts.append(copy.art)
                apertures = True
                if copy.clip is not None and copy.clipped is not None:
                    branch = element(
                        "g", {"mask": board, "data-visibility-domain": "board-surface"}
                    )
                    branch.append(art_defs.use(copy.clip.key, copy.clipped, offset))
                    branches.append(branch)
                    arts.append(copy.clipped)
            ref = reference(f)
            group = element(
                "g",
                {
                    "id": f"toon-model-{side}-{copy.ordinal}",
                    "data-component": ref,
                    "data-model-sha256": copy.job.sha256,
                    "opacity": float(style.get("opacity", 1))
                    * (copy.model.opacity if copy.model.opacity is not None else 1)
                    * self._illustration_opacity(ref),
                },
            )
            for branch in branches:
                group.append(branch)
            layer.append(group)
            self.models += 1
            drawn.add(id(f))
            self.accepted.extend(art.placed_bounds(offset) for art in arts)
            surface_key, surface_art = _Drawing(copy.job.key, copy.art, copy).surface()
            self._covers.append(
                (ref, copy.depth, PlacedRegion([(surface_key, surface_art)], offset), group)
            )
        log.info("Completed %s component illustrations: %d/%d", side, len(drawn), prepared.total)
        if apertures:
            vx, vy, width, height = self.canvas
            x0, y0, x1, y1 = vx, vy, vx + width, vy + height
            for a, b, c, d in self.accepted:
                x0, y0, x1, y1 = min(x0, a), min(y0, b), max(x1, c), max(y1, d)
            extent = (
                x0 - MASK_PADDING_MM,
                y0 - MASK_PADDING_MM,
                x1 - x0 + 2 * MASK_PADDING_MM,
                y1 - y0 + 2 * MASK_PADDING_MM,
            )
            for index, mask in enumerate(self.session.visibility.masks(side, extent)):
                defs.insert(index, mask)
        if len(defs):
            layer.insert(0, defs)
        return layer

    def _illustration_opacity(self, ref: str) -> float:
        override = self.config.component(ref)
        return float(override.illustration.get("opacity", 1)) if override else 1.0

    def designators(self, side: str) -> ET.Element | None:
        """The side's assembly designators; ``None`` when the view's style disables them."""
        started = time.perf_counter()
        try:
            return self._designators(side)
        finally:
            self.milliseconds += (time.perf_counter() - started) * 1000

    def _warn_label(self, message: str) -> None:
        if message not in self.label_warnings:
            self.label_warnings.append(message)
            self.warnings.append(message)

    def _designators(self, side: str) -> ET.Element | None:
        session = self.session
        config = self.config
        pcb = session.pcb
        if not self.styles.get("assembly_designators", {}).get("enabled", True):
            return None
        illustration = f"ILLUSTRATION_{side.upper()}"
        token = f"ASSEMBLY_DESIGNATORS_{side.upper()}"
        labels = element(
            "g",
            {
                "id": f"assembly-designators-{side}",
                "data-layer-token": token,
                "data-feature": "assembly-designators",
            },
        )
        defs = element("defs")
        masked = (
            illustration in self.tokens
            and token in self.tokens
            and self.tokens.index(illustration) < self.tokens.index(token)
        )
        candidates = [f for f in pcb.footprints if mount_side(f) == side and self._selected(f)]

        def on_model(f: Any) -> bool:
            projection = component_projection(config, reference(f), self.projection)
            return bool(f.models) and projection not in PAD_PROJECTIONS

        modelled = [f for f in candidates if on_model(f)]
        prepared = (
            self._prepare(side, modelled) if modelled and session.workers is not None else None
        )
        origin = session.origin
        thickness = float(pcb.thickness)
        width = self.canvas[2]
        count = 0
        for index, f in enumerate(candidates, start=1):
            ref = reference(f)
            log_component_progress(log, "Labelling", side, index, len(candidates), ref)
            # A footprint with no Reference value gets no label, as Rust and PCBE.
            if not reference_value(f):
                continue
            override = config.component(ref)
            if override and override.show_designator is False:
                continue
            style = designator_style(self.styles, config, ref)
            if not style.get("enabled", True):
                continue
            validate_label_style(style, f"assembly_designators ({ref})")
            base_rotation = -float(f.at_angle or 0)
            offset = (f.at_x - origin[0], f.at_y - origin[1])
            source = "pads"
            area: Any = None
            fit = None
            by_model = on_model(f)
            if by_model:
                drawings = prepared.drawings.get(id(f), []) if prepared is not None else []
                if drawings:
                    placed = PlacedRegion([drawing.surface() for drawing in drawings], offset)
                    if placed.is_empty:
                        self._warn_label(f"{ref}: no model outline for designator; omitted")
                        continue
                    source, area = "model", placed
                    fit = session.fits.fit(
                        placed.keys, placed.local, placed.offset, ref, style, base_rotation
                    )
            if area is None:
                hull = footprint_pad_region(f, side, origin)
                if by_model:
                    fate = "fitted to its pads" if hull is not None else "omitted (no pads)"
                    self._warn_label(
                        f"{ref}: its 3D model gives no illustration; designator {fate}"
                    )
                if hull is None:
                    continue
                area = hull
                fit = fit_label(ref, hull, style, base_rotation)
            if fit is None or fit[2] <= 0:
                continue
            x, y, size, rotation = fit
            stroke = label_stroke_width(style, size)
            group = element("g", {"data-component": ref, "data-geometry-source": source})
            if masked:
                coverage = _label_visibility_mask(
                    defs,
                    self._covers,
                    ref,
                    area,
                    f"label-visibility-{side}-{count}",
                    thickness / 2,
                    padding=max(2, stroke / 2 + 0.1),
                )
                if coverage:
                    group.set("mask", coverage)
            text_group = group
            if self.mirrored:
                # Written readable for the view's reflection about the canvas width.
                text_group = element(
                    "g", {"transform": f"translate({svg_number(width)} 0) scale(-1 1)"}
                )
                group.append(text_group)
                x = width - x
                rotation = ((180 - rotation + 90) % 180) - 90
            attrs = {
                "x": svg_number(x),
                "y": svg_number(y),
                "transform": f"rotate({svg_number(rotation)} {svg_number(x)} {svg_number(y)})",
                "font-size": svg_number(size),
                "font-family": style.get("font_family") or "Arial, sans-serif",
            }
            if style.get("font_weight"):
                attrs["font-weight"] = style["font_weight"]
            attrs.update(
                {
                    "text-anchor": "middle",
                    "dominant-baseline": "central",
                    "fill": style.get("color", "#2563EB"),
                    "opacity": svg_number(float(style.get("opacity", 1))),
                }
            )
            if stroke:
                attrs.update(
                    {
                        "stroke": style.get("stroke_color", "#FFFFFF"),
                        "stroke-width": svg_number(stroke),
                        "paint-order": "stroke fill",
                        "stroke-linejoin": "round",
                    }
                )
            attrs.update({"data-primitive": "assembly-designator", "data-component": ref})
            text = element("text", attrs)
            text.text = ref
            text_group.append(text)
            labels.append(group)
            count += 1
        if len(defs):
            labels.insert(0, defs)
        return labels


__all__ = ["ComponentLayers", "PlacedRegion"]
