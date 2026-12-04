"""Composed A0 PCB SVG views for physical and virtual KiCad layers.

A view draws its tokens in the order it lists them, physical and virtual, as
Rust pcb-svg and acr do: each physical layer's items in KiCad's plot order
(tracks, zones, vias, other, pads), then the next token. Besides the board
outline, cutouts, drills, slots and pin 1 markers, any view can draw the board
substrate, the solder mask films and, given a session, the model
``ILLUSTRATION_*`` and ``ASSEMBLY_DESIGNATORS_*`` layers
(``kicad_cruncher_pcb_svg_component_layers``). The command draws the assembly
HLR and bounds tokens through a callback, at their place in the order.
``soldermask_film.color`` ``"auto"`` is the board's saved mask colour for the
view's side and silkscreen ``"contrast"`` follows it, in every view.
"""

from __future__ import annotations

import contextlib
import copy
import hashlib
import html
import logging
import math
import re
import xml.etree.ElementTree as ET
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field, replace
from types import SimpleNamespace
from typing import TYPE_CHECKING, Any, cast

from kicad_cruncher.kicad_cruncher_pcb_svg_config import (
    PCB_SVG_ASSEMBLY_VIRTUAL_LAYERS,
    _PcbSvgConfig,
    _PcbSvgPin1Config,
    normalize_layer_token,
    physical_layer_from_token,
)

from .kicad_cruncher_model_art import ArtBook
from .kicad_cruncher_pcb_designator_layout import FitSession, selector_matches
from .kicad_cruncher_pcb_illustration import ModelJobs

if TYPE_CHECKING:
    from kicad_monkey import PcbLayerFlashResolver
    from kicad_monkey.kicad_geometry import BoundingBox
    from kicad_monkey.kicad_pcb import KiCadPcb
    from kicad_monkey.kicad_plotter_ir import KiCadPlotterDocument
    from kicad_monkey.kicad_sch_svg_renderer import (
        KiCadSvgRenderContext,
        KiCadSvgRenderOptions,
    )

    from .kicad_cruncher_geometer_workers import GeometerWorkers
    from .kicad_cruncher_pcb_board_occlusion import BoardVisibility
    from .kicad_cruncher_pcb_svg_component_layers import ComponentLayers

log = logging.getLogger(__name__)

_SVG_NS = "http://www.w3.org/2000/svg"
_XLINK_NS = "http://www.w3.org/1999/xlink"
_EDGE_CUTS_LAYER = "Edge.Cuts"
_HLR_TOKENS = set(PCB_SVG_ASSEMBLY_VIRTUAL_LAYERS)
_HOLE_TOKENS = {"DRILLS", "SLOTS"}
_PIN1_TOKENS = {"PIN1_TOP", "PIN1_BOTTOM"}
_FILM_TOKENS = {"SOLDERMASK_FILM_TOP": "top", "SOLDERMASK_FILM_BOTTOM": "bottom"}
_ILLUSTRATION_TOKENS = {"ILLUSTRATION_TOP": "top", "ILLUSTRATION_BOTTOM": "bottom"}
_DESIGNATOR_TOKENS = {"ASSEMBLY_DESIGNATORS_TOP": "top", "ASSEMBLY_DESIGNATORS_BOTTOM": "bottom"}
from kicad_cruncher.kicad_cruncher_pcb_svg_fabview import (
    render_fabview_board_cutouts_group,
    render_fabview_board_outline_group,
    render_fabview_board_substrate_group,
    render_fabview_holes_group,
    render_fabview_physical_layer_group,
    render_fabview_soldermask_film_group,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_virtual import (
    FABVIEW_VIRTUAL_TOKENS,
    render_fabview_pin1_layer_group,
    render_fabview_virtual_layer_group,
)

_VIRTUAL_TOKENS = {
    "BOARD_OUTLINE",
    "BOARD_CUTOUTS",
    "BOARD_SUBSTRATE",
    "DRILLS",
    "SLOTS",
    *_HLR_TOKENS,
    *_FILM_TOKENS,
    *_ILLUSTRATION_TOKENS,
    *_DESIGNATOR_TOKENS,
    *FABVIEW_VIRTUAL_TOKENS,
    "PIN1_TOP",
    "PIN1_BOTTOM",
}
# An assembly HLR or bounds token's elements, from the command.
Hlr = Callable[[str], list[ET.Element]]
_SILK_STYLES = (
    "silkscreen_component_graphics",
    "silkscreen_designators",
    "silkscreen_board_graphics",
)
_SAVED_MASK_NAMES = {
    "green": "#008000",
    "red": "#FF0000",
    "blue": "#0000FF",
    "yellow": "#FFFF00",
    "black": "#000000",
    "white": "#FFFFFF",
    "purple": "#800080",
}
_DRAWABLE_TAGS = {"circle", "ellipse", "line", "path", "polygon", "polyline", "rect", "text"}
_GRID_PAD_RE = re.compile(r"^([A-Za-z]+)(\d+)$")
_POINT_PRECISION = 4
_POINT_KEY_EPSILON = 1.0e-6
_MIN_REGION_AREA_MM2 = 1.0e-4

ET.register_namespace("", _SVG_NS)
ET.register_namespace("xlink", _XLINK_NS)


def board_document_id(pcb: object) -> str:
    """Return a deterministic, current-state identity for a PCB document."""

    to_string = getattr(pcb, "to_string", None)
    if not callable(to_string):
        raise TypeError("PCB source does not provide to_string()")
    payload = str(to_string()).encode("utf-8")
    return f"pcb-sha256:{hashlib.sha256(payload).hexdigest()}"


def board_source_document_id(pcb: object) -> str:
    """Return the identity of the bytes a PCB was read from, as acr does.

    For command paths that never change the board: Monkey took the digest when
    it read the file, so nothing is serialized. A board read from no file is
    identified by its current state (``board_document_id``).
    """

    digest = getattr(pcb, "source_sha256", None)
    if isinstance(digest, str) and digest:
        return f"pcb-source-sha256:{digest}"
    return board_document_id(pcb)


@dataclass(slots=True)
class ViewReport:
    """What one composed view drew besides its SVG: counts, warnings and colours."""

    soldermask: str = ""
    silk: str = ""
    models: int = 0
    warnings: list[str] = field(default_factory=list)
    # Each drawn model copy's art box on the canvas, for frames.
    accepted: list[tuple[float, float, float, float]] = field(default_factory=list)
    # Designator fallbacks and omissions, which pcb-svg logs.
    label_warnings: list[str] = field(default_factory=list)
    model_milliseconds: float = 0.0


@dataclass(slots=True)
class PcbSvgComposition:
    """Rendered SVG text plus physical layer dependencies used to create it."""

    svg_text: str
    physical_layers: list[str]
    report: ViewReport = field(default_factory=ViewReport)


@dataclass(slots=True)
class ComposedPcbSvg:
    """A composed view's root before serialization, its canvas and its report."""

    root: ET.Element
    physical_layers: list[str]
    canvas: tuple[float, float, float, float]
    report: ViewReport


@dataclass
class PcbSvgSession:
    """One board's pcb-svg work, shared by every view and variant of a command.

    It holds the board, the render cache of the board it draws (the board, or
    one footprint's copy for Toon's ``--footprint``), the command's Geometer
    workers, the local art, jobs and label fits, and the occlusion domain.
    Without workers the illustration layers stay empty.
    """

    pcb: KiCadPcb
    render_cache: PcbSvgCompositionRenderCache
    workers: GeometerWorkers | None = None
    footprint_ref: str | None = None
    embedded_only: bool = False
    arts: ArtBook = field(default_factory=ArtBook)
    model_jobs: ModelJobs = field(default_factory=ModelJobs)
    fits: FitSession = field(default_factory=FitSession)
    _visibility: BoardVisibility | None = None

    @property
    def physical_pcb(self) -> KiCadPcb:
        return self.render_cache.pcb

    @property
    def origin(self) -> tuple[float, float]:
        return self.render_cache.root_origin(self.render_cache.pcb)

    @property
    def visibility(self) -> BoardVisibility:
        """The whole board's occlusion domain on the drawn board's canvas."""
        if self.physical_pcb is self.pcb:
            return self.render_cache.clip_domain()
        if self._visibility is None:
            from .kicad_cruncher_pcb_board_occlusion import BoardVisibility

            self._visibility = BoardVisibility.build(self.pcb, self.origin)
        return self._visibility


@dataclass(frozen=True, slots=True)
class PcbSvgCanvas:
    """pcb-svg's ``global.canvas``: the one canvas every view and layer output shares.

    ``board_outline`` is the Edge.Cuts outline as ``BOARD_OUTLINE`` draws it
    (``board_outline_extent``); a board with no outline takes ``all_geometry``,
    KiCad Monkey's all-layer bounds. Either grows by ``margin_mm`` on every
    side, as Rust's canvas (``configured.rs``, ``fit_viewport``).
    """

    bounds: str = "board_outline"
    margin_mm: float = 1.0
    # board_outline.line_width_mm; None keeps each Edge.Cuts shape's own stroke.
    outline_width_mm: float | None = None


@dataclass(slots=True)
class PcbSvgCompositionRenderCache:
    """Command-scoped caches for repeated PCB SVG composition work.

    Without a ``canvas`` the canvas is KiCad Monkey's all-layer bounds (Toon);
    with ``page`` it is KiCad Monkey's board SVG page, which ``pcb.to_svg``
    draws: the board outline without its stroke, else the all-layer bounds
    (``pcb_svg_page_bounding_box``). The design review sets ``page``; pcb-svg
    passes its own canvas.
    """

    pcb: KiCadPcb
    _bbox: object | None = None
    _base_doc: object | None = None
    _root_svg_text_by_layers: dict[tuple[str, ...], str] = field(default_factory=dict)
    _physical_fragments_by_key: dict[
        tuple[str, bool, tuple[object, ...]],
        tuple[ET.Element, ...],
    ] = field(default_factory=dict)
    _hole_fragments_by_key: dict[
        tuple[tuple[str, ...], str, tuple[object, ...], tuple[str, ...]],
        tuple[ET.Element, ...],
    ] = field(default_factory=dict)
    _board_regions_by_key: dict[tuple[object, ...], list[_BoardRegion]] = field(
        default_factory=dict
    )
    _origin: tuple[float, float] | None = None
    # None identifies the board by its current state, which serializes it;
    # never-mutating commands pass ``board_source_document_id(pcb)``.
    document_id: str | None = None
    _layer_flash_resolver: object | None = None
    _bounds_by_layers: dict[tuple[str, ...], BoundingBox] = field(default_factory=dict)
    _visibility: BoardVisibility | None = None
    _fab_view: Any | None = None
    canvas: PcbSvgCanvas | None = None
    # Set once a view of the board renamed repeated ids, so the warning is once per board.
    warned_repeated_ids: bool = False
    page: bool = False

    def fab_view(self, pcb: KiCadPcb) -> Any:
        """Return a cached ``KiCadFabView`` for ``self.pcb``."""
        from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView

        if pcb is not self.pcb:
            return KiCadFabView(pcb)
        if self._fab_view is None:
            self._fab_view = KiCadFabView(pcb)
        return self._fab_view

    def root_svg(self, pcb: KiCadPcb, layers: list[str] | None) -> ET.Element:
        """Return a fresh SVG root rendered from a cached board IR."""
        if pcb is not self.pcb:
            return PcbSvgCompositionRenderCache(pcb).root_svg(pcb, layers)
        key = _layers_cache_key(layers)
        svg_text = self._root_svg_text_by_layers.get(key)
        if svg_text is None:
            svg_text = self._render_root_svg_text(layers)
            self._root_svg_text_by_layers[key] = svg_text
        return ET.fromstring(svg_text)

    def root_shell(self, pcb: KiCadPcb, layers: list[str] | None) -> ET.Element:
        """Return ``root_svg``'s ``<svg>`` element and attributes, with no children.

        The canvas comes from the cached board bounds, so nothing is rendered
        or parsed for a caller that keeps only the frame.
        """
        bbox = self._computed_bbox() if pcb is self.pcb else None
        base_opts, opts = _pcb_root_svg_options(layers)
        ctx = None if bbox is None or bbox.is_empty else _pcb_root_svg_context(bbox, opts)
        if ctx is None or ctx.sheet_width_nm <= 0 or ctx.sheet_height_nm <= 0:
            # The renderer sizes these canvases itself; render as before.
            root = self.root_svg(pcb, layers)
            root[:] = []
            return root
        from kicad_monkey.kicad_sch_svg_renderer import svg_document

        root_attrs = metadata = None
        if _svg_profile_value(base_opts.profile) != _oracle_profile_value():
            from kicad_monkey.kicad_pcb_svg_enrichment import pcb_root_svg_attrs

            root_attrs = pcb_root_svg_attrs(
                self.pcb, layers=layers, profile=_svg_profile_value(base_opts.profile)
            )
            # Stands in for the enrichment metadata so the root's text matches.
            metadata = ["<metadata/>"]
        root = ET.fromstring(
            svg_document("", ctx=ctx, root_extra_attrs=root_attrs, metadata_elements=metadata)
        )
        root[:] = []
        return root

    def layer_flash_resolver(self) -> PcbLayerFlashResolver:
        """One copper-flash resolver for the board, which this cache never changes."""
        if self._layer_flash_resolver is None:
            from kicad_monkey import PcbLayerFlashResolver

            self._layer_flash_resolver = PcbLayerFlashResolver.from_board(self.pcb)
        return cast("PcbLayerFlashResolver", self._layer_flash_resolver)

    def bbox(self) -> BoundingBox:
        """The canvas: ``canvas_bounds``, or the all-layer bounds; computed once."""
        return self._computed_bbox()

    def layer_bounds(self, layers: list[str]) -> BoundingBox:
        """``compute_pcb_svg_bounding_box(pcb, layers)``, computed once per layer list."""
        key = tuple(layers)
        bounds = self._bounds_by_layers.get(key)
        if bounds is None:
            from kicad_monkey.kicad_pcb_bounds import compute_pcb_svg_bounding_box

            bounds = compute_pcb_svg_bounding_box(
                self.pcb, list(layers), layer_flash_resolver=self.layer_flash_resolver()
            )
            self._bounds_by_layers[key] = bounds
        return bounds

    def clip_domain(self) -> BoardVisibility:
        """The board's physical visibility domains, built once for the command."""
        if self._visibility is None:
            from .kicad_cruncher_pcb_board_occlusion import BoardVisibility

            self._visibility = BoardVisibility.build(self.pcb, self.root_origin(self.pcb))
        return self._visibility

    def has_plot_geometry(self) -> bool:
        """Return whether the cached board has anything to plot."""
        return bool(self._computed_bbox().is_valid())

    def root_origin(self, pcb: KiCadPcb) -> tuple[float, float]:
        if pcb is not self.pcb:
            return _root_origin_from_bbox_uncached(pcb)
        if self._origin is None:
            bbox = self._computed_bbox()
            is_valid = getattr(bbox, "is_valid", None)
            if callable(is_valid) and is_valid():
                self._origin = (float(bbox.min_x), float(bbox.min_y))
            else:
                self._origin = (0.0, 0.0)
        return self._origin

    def board_regions(
        self,
        pcb: KiCadPcb,
        *,
        styles: dict[str, dict[str, object]],
    ) -> list[_BoardRegion]:
        if pcb is not self.pcb:
            return _classify_edge_cut_regions(pcb, styles=styles)
        key = _styles_cache_key(styles)
        regions = self._board_regions_by_key.get(key)
        if regions is None:
            regions = _classify_edge_cut_regions(pcb, styles=styles)
            self._board_regions_by_key[key] = regions
        return regions

    def physical_layer_fragments(
        self,
        source_children: list[ET.Element],
        layer: str,
        *,
        prune_holes: bool,
        styles: dict[str, dict[str, object]],
        root_layers: list[str] | None = None,
    ) -> list[ET.Element]:
        key = (
            layer,
            prune_holes,
            tuple(root_layers or ()),
            _styles_cache_key(styles),
        )
        cached = self._physical_fragments_by_key.get(key)
        if cached is None:
            fragments: list[ET.Element] = []
            for child in source_children:
                if _svg_local_name(child.tag) in {"metadata", "defs"}:
                    continue
                candidate = copy.deepcopy(child)
                if _prune_for_layers(
                    candidate, {layer}, prune_holes=prune_holes
                ) and _apply_a0_theme(candidate, styles, set(), layer=layer):
                    fragments.append(candidate)
            cached = tuple(fragments)
            self._physical_fragments_by_key[key] = cached
        return [copy.deepcopy(fragment) for fragment in cached]

    def hole_fragments(
        self,
        root_layers: list[str],
        source_children: list[ET.Element],
        token: str,
        *,
        styles: dict[str, dict[str, object]],
        hidden_via_owners: frozenset[str] = frozenset(),
    ) -> list[ET.Element]:
        wanted_kind = "slot" if token == "SLOTS" else "round"
        key = (
            tuple(root_layers),
            wanted_kind,
            _styles_cache_key(styles),
            tuple(sorted(hidden_via_owners)),
        )
        cached = self._hole_fragments_by_key.get(key)
        if cached is None:
            fragments: list[ET.Element] = []
            for child in source_children:
                if _svg_local_name(child.tag) in {"metadata", "defs"}:
                    continue
                candidate = copy.deepcopy(child)
                if _prune_for_holes(
                    candidate, wanted_kind, hidden_via_owners=hidden_via_owners
                ) and _apply_a0_theme(candidate, styles, {token}):
                    fragments.append(candidate)
            cached = tuple(fragments)
            self._hole_fragments_by_key[key] = cached
        return [copy.deepcopy(fragment) for fragment in cached]

    def _computed_bbox(self) -> BoundingBox:
        if self._bbox is None:
            from kicad_monkey.kicad_pcb_bounds import (
                compute_pcb_svg_bounding_box,
                pcb_svg_page_bounding_box,
            )

            resolver = self.layer_flash_resolver()
            if self.page and self.canvas is None:
                bbox = pcb_svg_page_bounding_box(self.pcb, layer_flash_resolver=resolver)
            else:
                bbox = compute_pcb_svg_bounding_box(self.pcb, None, layer_flash_resolver=resolver)
            if self.canvas is not None:
                bbox = canvas_bounds(self.pcb, self.canvas, bbox)
            self._bbox = bbox
        return cast("BoundingBox", self._bbox)

    def _computed_base_doc(self) -> KiCadPlotterDocument:
        if self._base_doc is None:
            from kicad_monkey.kicad_pcb_to_ir import pcb_to_ir

            source_path = getattr(self.pcb, "source_path", None)
            self._base_doc = pcb_to_ir(
                self.pcb,
                source_path=str(source_path) if source_path else None,
                document_id=(
                    self.document_id
                    if self.document_id is not None
                    else board_document_id(self.pcb)
                ),
                layer_flash_resolver=self.layer_flash_resolver(),
            )
        return cast("KiCadPlotterDocument", self._base_doc)

    def _render_root_svg_text(self, layers: list[str] | None) -> str:
        from kicad_monkey.kicad_ir_to_svg import render_ir_to_svg
        from kicad_monkey.kicad_pcb_bounds import empty_pcb_svg

        bbox = self._computed_bbox()
        if getattr(bbox, "is_empty", False):
            return str(empty_pcb_svg())

        base_opts, opts = _pcb_root_svg_options(layers)
        ctx = _pcb_root_svg_context(bbox, opts)
        doc = _filtered_pcb_root_doc(
            self.pcb,
            self._computed_base_doc(),
            layers,
        )
        root_attrs, metadata_elements = _pcb_root_svg_metadata(
            self.pcb,
            bbox=bbox,
            layers=layers,
            profile=base_opts.profile,
        )
        return str(
            render_ir_to_svg(
                doc,
                ctx=ctx,
                root_extra_attrs=root_attrs,
                metadata_elements=metadata_elements,
            )
        )


def _pcb_root_svg_options(
    layers: list[str] | None,
) -> tuple[KiCadSvgRenderOptions, KiCadSvgRenderOptions]:
    from dataclasses import replace

    from kicad_monkey.kicad_sch_svg_renderer import KiCadSvgRenderOptions

    base_opts = KiCadSvgRenderOptions.enriched_default()
    opts = replace(
        base_opts,
        black_and_white=False,
        default_fill_color="#000000",
        default_stroke_color="#000000",
        visible_layers=tuple(layers) if layers is not None else None,
        profile=base_opts.profile,
    )
    return base_opts, opts


def _pcb_root_svg_context(
    bbox: BoundingBox,
    opts: KiCadSvgRenderOptions,
) -> KiCadSvgRenderContext:
    from kicad_monkey.kicad_lib_symbol_to_ir import mm_to_nm
    from kicad_monkey.kicad_sch_svg_renderer import KiCadSvgRenderContext

    return KiCadSvgRenderContext(
        sheet_width_nm=mm_to_nm(float(bbox.width)),
        sheet_height_nm=mm_to_nm(float(bbox.height)),
        offset_x_nm=-mm_to_nm(float(bbox.min_x)),
        offset_y_nm=-mm_to_nm(float(bbox.min_y)),
        options=opts,
    )


def _filtered_pcb_root_doc(
    pcb: KiCadPcb,
    doc: KiCadPlotterDocument,
    layers: list[str] | None,
) -> KiCadPlotterDocument:
    from kicad_monkey.kicad_pcb_ir_svg import (
        _filter_records_by_layer,
        _is_copper_layer,
        _is_mask_layer,
        _synthesize_pad_drill_outlines_for_layer,
    )

    if layers is None:
        return doc
    records = list(doc.records)
    drill_layer = _first_drill_outline_layer(layers, _is_copper_layer, _is_mask_layer)
    if drill_layer is not None:
        records.extend(_synthesize_pad_drill_outlines_for_layer(pcb, drill_layer))
    return replace(doc, records=_filter_records_by_layer(records, layers))


def _first_drill_outline_layer(
    layers: list[str],
    is_copper_layer: Callable[[str], bool],
    is_mask_layer: Callable[[str], bool],
) -> str | None:
    if any(layer and (is_copper_layer(layer) or is_mask_layer(layer)) for layer in layers):
        return None
    return next(
        (
            layer
            for layer in layers
            if layer and not is_copper_layer(layer) and not is_mask_layer(layer)
        ),
        None,
    )


def _pcb_root_svg_metadata(
    pcb: KiCadPcb,
    *,
    bbox: BoundingBox,
    layers: list[str] | None,
    profile: object,
) -> tuple[dict[str, object] | None, list[str] | None]:
    from kicad_monkey.kicad_pcb_svg_enrichment import (
        pcb_root_svg_attrs,
        pcb_svg_enrichment_metadata_element,
        pcb_svg_enrichment_payload,
    )
    from kicad_monkey.kicad_sch_svg_renderer import KiCadSvgRenderProfile

    profile_value = _svg_profile_value(profile)
    if profile_value == KiCadSvgRenderProfile.ORACLE.value:
        return None, None
    payload = pcb_svg_enrichment_payload(
        pcb,
        layers=layers,
        bbox=bbox,
        profile=profile_value,
    )
    root_attrs = pcb_root_svg_attrs(pcb, layers=layers, profile=profile_value)
    metadata_elements = [pcb_svg_enrichment_metadata_element(payload)]
    return root_attrs, metadata_elements


def _svg_profile_value(profile: object) -> str:
    value = getattr(profile, "value", None)
    return str(value if value is not None else profile)


def _oracle_profile_value() -> str:
    from kicad_monkey.kicad_sch_svg_renderer import KiCadSvgRenderProfile

    return KiCadSvgRenderProfile.ORACLE.value


def _layers_cache_key(layers: list[str] | None) -> tuple[str, ...]:
    return ("<all>",) if layers is None else tuple(layers)


def _styles_cache_key(value: object) -> tuple[object, ...]:
    normalized = _cache_key_value(value)
    return normalized if isinstance(normalized, tuple) else (normalized,)


def _cache_key_value(value: object) -> object:
    if isinstance(value, dict):
        return tuple(
            (str(key), _cache_key_value(item))
            for key, item in sorted(value.items(), key=lambda entry: str(entry[0]))
        )
    if isinstance(value, list | tuple):
        return tuple(_cache_key_value(item) for item in value)
    if isinstance(value, set | frozenset):
        return tuple(sorted((_cache_key_value(item) for item in value), key=repr))
    if isinstance(value, bool):
        return ("bool", value)
    if isinstance(value, str | int | float | type(None)):
        return value
    return repr(value)


@dataclass(slots=True)
class _BoardRegion:
    """Closed Edge.Cuts region sampled in board coordinates."""

    points: list[tuple[float, float]]
    source_kind: str
    source_ids: list[str] = field(default_factory=list)
    center: tuple[float, float] | None = None
    radius: float | None = None

    @property
    def area(self) -> float:
        return abs(_polygon_signed_area(self.points))

    @property
    def centroid(self) -> tuple[float, float]:
        return _polygon_centroid(self.points)

    @property
    def bounds(self) -> tuple[float, float, float, float]:
        xs = [point[0] for point in self.points]
        ys = [point[1] for point in self.points]
        return min(xs), min(ys), max(xs), max(ys)


@dataclass(slots=True)
class _EdgeSegment:
    """Open Edge.Cuts primitive prepared for loop assembly."""

    points: list[tuple[float, float]]
    source_kind: str
    source_id: str

    @property
    def start_key(self) -> tuple[int, int]:
        return _point_key(self.points[0])

    @property
    def end_key(self) -> tuple[int, int]:
        return _point_key(self.points[-1])


@dataclass(frozen=True, slots=True)
class _BoardGeometrySampling:
    """Sampling controls for derived Edge.Cuts virtual layers."""

    max_arc_segment_mm: float = 1.0
    max_curve_segment_mm: float = 0.5
    max_circle_segment_mm: float = 1.0
    min_arc_segments: int = 6
    min_curve_segments: int = 8
    min_circle_segments: int = 64
    max_arc_segments: int = 2048
    max_curve_segments: int = 2048
    max_circle_segments: int = 2048


def render_pcb_svg_composition(
    pcb: KiCadPcb,
    layer_tokens: list[str],
    *,
    styles: dict[str, dict[str, object]],
    group_id: str,
    config: _PcbSvgConfig,
    pin1_config: _PcbSvgPin1Config | None = None,
    render_cache: PcbSvgCompositionRenderCache | None = None,
    mask_side: str | None = None,
    session: PcbSvgSession | None = None,
    excluded: frozenset[str] = frozenset(),
    mirrored: bool = False,
    hlr: Hlr | None = None,
    projection: str = "detail",
) -> PcbSvgComposition:
    """Render an A0 composed SVG using KiCad Monkey plus virtual layer renderers.

    A view whose illustration drew model copies grows its frame to them.
    ``mirrored`` writes its labels readable for the command's later reflection;
    ``projection`` is the view's ``assembly_hlr_mode``.
    """
    composed = compose_pcb_svg(
        pcb,
        layer_tokens,
        styles=styles,
        group_id=group_id,
        config=config,
        pin1_config=pin1_config,
        render_cache=render_cache,
        mask_side=mask_side,
        session=session,
        excluded=excluded,
        mirrored=mirrored,
        hlr=hlr,
        projection=projection,
    )
    if composed.report.accepted:
        grow_frame(composed.root, composed.report.accepted)
    return PcbSvgComposition(
        svg_text=_svg_to_text(composed.root),
        physical_layers=composed.physical_layers,
        report=composed.report,
    )


def compose_pcb_svg(
    pcb: KiCadPcb,
    layer_tokens: list[str],
    *,
    styles: dict[str, dict[str, object]],
    group_id: str,
    config: _PcbSvgConfig,
    pin1_config: _PcbSvgPin1Config | None = None,
    render_cache: PcbSvgCompositionRenderCache | None = None,
    mask_side: str | None = None,
    session: PcbSvgSession | None = None,
    excluded: frozenset[str] = frozenset(),
    mirrored: bool = False,
    hlr: Hlr | None = None,
    projection: str = "detail",
) -> ComposedPcbSvg:
    """Compose a view's tokens in order on one board render.

    ``mask_side`` ("F" or "B") selects the side whose via tenting hides drills
    and whose saved mask colour ``"auto"`` names; without it the view's tokens
    choose, as native pcb-svg does. With a ``session`` the view draws model
    illustrations and assembly designators for the footprints not in
    ``excluded``; ``mirrored`` keeps those labels readable in a mirrored view.
    ``hlr(token)`` gives the elements of an assembly HLR or bounds token.
    ``projection`` is the view's ``assembly_hlr_mode``: a component that sets no
    ``projection`` takes it, so its label follows the view's HLR (pads for
    ``pad_bounds`` or ``none``, else its model), as Rust and acr.
    """
    if session is not None:
        pcb, render_cache = session.physical_pcb, session.render_cache
    tokens = [normalize_layer_token(token) for token in layer_tokens]
    mask_side = mask_side or _mask_side_for_tokens(tokens)
    side = "bottom" if mask_side == "B" else "top"
    styles, soldermask, silk = resolve_view_colors(pcb, styles, side)
    report = ViewReport(soldermask=soldermask, silk=silk)
    root_layers = _root_render_layers(tokens, pcb)
    root = _render_root_svg(pcb, root_layers, render_cache=render_cache)
    origin = _root_origin_from_bbox(pcb, root_layers, render_cache=render_cache)
    canvas = _view_box(root)
    root.set("id", group_id)
    root.set("data-compositor-schema", "kicad_cruncher.pcb_svg.compositor.a0")
    root.set("data-layer-tokens", ",".join(tokens))

    source_children = [copy.deepcopy(child) for child in list(root)]
    root[:] = [
        child
        for child in source_children
        if _svg_local_name(child.tag) in {"metadata", "defs"}
    ]

    physical_layers = _physical_layers_for_tokens(tokens)
    copied_physical = False
    board_regions = (
        render_cache.board_regions(pcb, styles=styles)
        if render_cache is not None
        else _classify_edge_cut_regions(pcb, styles=styles)
    )
    layers = None
    if session is not None:
        from .kicad_cruncher_pcb_svg_component_layers import ComponentLayers

        layers = ComponentLayers(
            session,
            styles,
            canvas,
            tokens,
            config,
            mirrored=mirrored,
            excluded=excluded,
            projection=projection,
        )

    seen: set[str] = set()
    fab_view_cache: list[Any] = []
    # One board render serves every token, so a footprint drawn on two listed
    # layers (or its holes) repeats its group's ids; later tokens are namespaced.
    ids = {node.get("id") for node in root.iter() if node.get("id")}
    for token in tokens:
        if token in seen:
            continue
        seen.add(token)
        mark = _drawn_mark(root)
        copied_physical = _append_composition_token(
            root,
            source_children,
            token,
            pcb=pcb,
            tokens=tokens,
            board_regions=board_regions,
            origin=origin,
            canvas=canvas,
            styles=styles,
            config=config,
            pin1_config=pin1_config or config.pin1,
            copied_physical=copied_physical,
            root_layers=root_layers,
            render_cache=render_cache,
            mask_side=mask_side,
            session=session,
            layers=layers,
            report=report,
            hlr=hlr,
            excluded=excluded,
            fab_view_cache=fab_view_cache,
        )
        _unique_ids(_sort_drawn_since(root, mark), ids, token)

    if not copied_physical and not any(token in _VIRTUAL_TOKENS for token in tokens):
        mark = _drawn_mark(root)
        _append_physical_layer(
            root,
            source_children,
            _EDGE_CUTS_LAYER,
            tokens=tokens,
            styles=styles,
            render_cache=render_cache,
        )
        _unique_ids(_sort_drawn_since(root, mark), ids, _EDGE_CUTS_LAYER)

    repeated = _suffix_repeated_ids(root)
    if repeated and not (render_cache is not None and render_cache.warned_repeated_ids):
        if render_cache is not None:
            render_cache.warned_repeated_ids = True
        log.warning(
            "The board repeats %d SVG id(s), such as %s; the later elements take -2, -3, ...",
            len(set(repeated)),
            repeated[0],
        )

    if layers is not None:
        report.models = layers.models
        report.warnings.extend(layers.warnings)
        report.label_warnings.extend(layers.label_warnings)
        report.accepted.extend(layers.accepted)
        report.model_milliseconds = layers.milliseconds
    return ComposedPcbSvg(root, physical_layers, canvas, report)


def _view_box(root: ET.Element) -> tuple[float, float, float, float]:
    vx, vy, width, height = (float(v) for v in root.get("viewBox", "0 0 1 1").split())
    return vx, vy, width, height


def _svg_path_bounds(d: str) -> tuple[float, float, float, float] | None:
    """Compute a conservative axis-aligned bounding box for SVG path data (M/L/H/V/A/Z)."""
    tokens = re.findall(r"[MmLlHhVvAaZz]|[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?", d)
    if not tokens:
        return None
    xs: list[float] = []
    ys: list[float] = []
    cx = 0.0
    cy = 0.0
    sx = 0.0
    sy = 0.0
    cmd = ""
    i = 0
    n = len(tokens)

    def _add(px: float, py: float) -> None:
        if math.isfinite(px) and math.isfinite(py):
            xs.append(px)
            ys.append(py)

    while i < n:
        tok = tokens[i]
        if tok.isalpha():
            cmd = tok
            i += 1
            if cmd in {"Z", "z"}:
                cx, cy = sx, sy
            continue
        if cmd in {"M", "m", "L", "l"}:
            if i + 1 >= n:
                break
            x = float(tokens[i])
            y = float(tokens[i + 1])
            i += 2
            if cmd in {"m", "l"}:
                cx += x
                cy += y
            else:
                cx, cy = x, y
            if cmd in {"M", "m"}:
                sx, sy = cx, cy
                cmd = "l" if cmd == "m" else "L"
            _add(cx, cy)
        elif cmd in {"H", "h"}:
            x = float(tokens[i])
            i += 1
            cx = cx + x if cmd == "h" else x
            _add(cx, cy)
        elif cmd in {"V", "v"}:
            y = float(tokens[i])
            i += 1
            cy = cy + y if cmd == "v" else y
            _add(cx, cy)
        elif cmd in {"A", "a"}:
            if i + 6 >= n:
                break
            rx = abs(float(tokens[i]))
            ry = abs(float(tokens[i + 1]))
            large_arc = int(float(tokens[i + 3])) != 0
            sweep = int(float(tokens[i + 4])) != 0
            x = float(tokens[i + 5])
            y = float(tokens[i + 6])
            i += 7
            x0, y0 = cx, cy
            if cmd == "a":
                cx += x
                cy += y
            else:
                cx, cy = x, y
            _add(cx, cy)
            # Exact circular-arc cardinal extrema (matches Rust projected_bounds).
            r = max(rx, ry)
            if r > 0.0 and abs(rx - ry) <= 1e-3 * r + 1e-6:
                dx = cx - x0
                dy = cy - y0
                chord = math.hypot(dx, dy)
                if 1e-9 < chord <= 2.0 * r + 1e-6:
                    h = math.sqrt(max(0.0, r * r - 0.25 * chord * chord))
                    mx = 0.5 * (x0 + cx)
                    my = 0.5 * (y0 + cy)
                    ux = -dy / chord
                    uy = dx / chord
                    # Pick the center consistent with SVG large_arc and sweep flags.
                    sign = 1.0 if (large_arc != sweep) else -1.0
                    acx = mx + sign * h * ux
                    acy = my + sign * h * uy
                    tau = 2.0 * math.pi
                    s = math.atan2(y0 - acy, x0 - acx) % tau
                    e = math.atan2(cy - acy, cx - acx) % tau
                    for cardinal, px, py in (
                        (0.0, acx + r, acy),
                        (0.5 * math.pi, acx, acy + r),
                        (math.pi, acx - r, acy),
                        (1.5 * math.pi, acx, acy - r),
                    ):
                        if sweep:
                            span = (e - s) % tau
                            delta = (cardinal - s) % tau
                        else:
                            span = (s - e) % tau
                            delta = (s - cardinal) % tau
                        if delta <= span + 1e-9:
                            _add(px, py)
        else:
            i += 1
    if not xs:
        return None
    return min(xs), min(ys), max(xs), max(ys)


def _svg_elements_bounds(
    elements: Iterable[ET.Element],
) -> tuple[float, float, float, float] | None:
    """Compute canvas bounding box across SVG elements produced by assembly HLR/bounds layers."""
    x0 = math.inf
    y0 = math.inf
    x1 = -math.inf
    y1 = -math.inf

    def _extend(ax: float, ay: float, bx: float, by: float) -> None:
        nonlocal x0, y0, x1, y1
        if math.isfinite(ax) and math.isfinite(ay) and math.isfinite(bx) and math.isfinite(by):
            x0 = min(x0, ax, bx)
            y0 = min(y0, ay, by)
            x1 = max(x1, ax, bx)
            y1 = max(y1, ay, by)

    for root in elements:
        for node in root.iter():
            tag = _svg_local_name(node.tag)
            if tag == "line":
                with contextlib.suppress(ValueError):
                    _extend(
                        float(node.get("x1", "nan")),
                        float(node.get("y1", "nan")),
                        float(node.get("x2", "nan")),
                        float(node.get("y2", "nan")),
                    )
            elif tag == "rect":
                with contextlib.suppress(ValueError):
                    rx = float(node.get("x", "0"))
                    ry = float(node.get("y", "0"))
                    rw = float(node.get("width", "0"))
                    rh = float(node.get("height", "0"))
                    _extend(rx, ry, rx + rw, ry + rh)
            elif tag == "circle":
                with contextlib.suppress(ValueError):
                    cx = float(node.get("cx", "nan"))
                    cy = float(node.get("cy", "nan"))
                    r = abs(float(node.get("r", "0")))
                    _extend(cx - r, cy - r, cx + r, cy + r)
            elif tag in {"polyline", "polygon"}:
                nums = [
                    float(v)
                    for v in re.findall(
                        r"[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?",
                        node.get("points", ""),
                    )
                ]
                for idx in range(0, len(nums) - 1, 2):
                    _extend(nums[idx], nums[idx + 1], nums[idx], nums[idx + 1])
            elif tag == "path":
                box = _svg_path_bounds(node.get("d", ""))
                if box is not None:
                    _extend(*box)
    if not math.isfinite(x0):
        return None
    return x0, y0, x1, y1


def grow_frame(
    root: ET.Element,
    accepted: list[tuple[float, float, float, float]],
    *,
    margin: float = 0.05,
) -> None:
    """Grow a view's viewBox (and its width and height alike) to drawn model copies."""
    vx, vy, width, height = _view_box(root)
    x0, y0, x1, y1 = vx, vy, vx + width, vy + height
    for a, b, c, d in accepted:
        x0, y0 = min(x0, a - margin), min(y0, b - margin)
        x1, y1 = max(x1, c + margin), max(y1, d + margin)
    if (x0, y0, x1, y1) == (vx, vy, vx + width, vy + height):
        return
    for name, old, new in (("width", width, x1 - x0), ("height", height, y1 - y0)):
        value = root.get(name)
        match = re.fullmatch(r"([0-9.eE+-]+)([a-z%]*)", value or "")
        if match and old > 0:
            root.set(name, f"{float(match[1]) * new / old:.15g}{match[2]}")
    root.set("viewBox", f"{x0:.15g} {y0:.15g} {x1 - x0:.15g} {y1 - y0:.15g}")


def saved_mask(pcb: KiCadPcb, side: str) -> str:
    """The board's saved solder mask colour for a side, ``#EEEEEE`` without one."""
    name = "F.Mask" if side == "top" else "B.Mask"
    layers = getattr(getattr(pcb, "stackup", None), "layers", [])
    raw = next((str(p.color) for p in layers if p.name == name), "")
    if raw.lower() in _SAVED_MASK_NAMES:
        return _SAVED_MASK_NAMES[raw.lower()]
    return raw[:7].upper() if raw.startswith("#") and len(raw) >= 7 else "#EEEEEE"


def resolve_view_colors(
    pcb: KiCadPcb, styles: dict[str, dict[str, object]], side: str
) -> tuple[dict[str, dict[str, object]], str, str]:
    """Resolve ``soldermask_film.color: "auto"`` and silkscreen ``"contrast"`` for a side.

    Returns the styles with ``"contrast"`` silkscreen colours replaced, the
    film colour and the board silkscreen colour.
    """
    mask_color = str(styles.get("soldermask_film", {}).get("color", "auto"))
    if mask_color == "auto":
        mask_color = saved_mask(pcb, side)
    needs_contrast = any(styles.get(key, {}).get("color") == "contrast" for key in _SILK_STYLES)
    contrast_color = "#F5F5F5"
    if needs_contrast:
        channels = [int(mask_color[n : n + 2], 16) for n in [1, 3, 5]]
        contrast_color = (
            "#000000"
            if sum(a * b for a, b in zip(channels, [0.2126, 0.7152, 0.0722], strict=True)) >= 160
            else "#F5F5F5"
        )
        styles = copy.deepcopy(styles)
        for key in _SILK_STYLES:
            if styles.get(key, {}).get("color") == "contrast":
                styles[key]["color"] = contrast_color
    silk_color = str(styles.get("silkscreen_board_graphics", {}).get("color", contrast_color))
    return styles, mask_color, silk_color


def _visibility(
    pcb: KiCadPcb,
    render_cache: PcbSvgCompositionRenderCache | None,
    session: PcbSvgSession | None,
    origin: tuple[float, float],
) -> BoardVisibility:
    if session is not None:
        return session.visibility
    if render_cache is not None and render_cache.pcb is pcb:
        return render_cache.clip_domain()
    from .kicad_cruncher_pcb_board_occlusion import BoardVisibility

    return BoardVisibility.build(pcb, origin)


def _mask_ink(root: ET.Element) -> None:
    """Recolor authored paint without changing the aperture's painted region."""
    for node in root.iter():
        _set_authored_svg_paint(node, "black")


def _namespace_ids(children: list[ET.Element], prefix: str) -> None:
    """Prefix every id in ``children`` and the references to them."""
    nodes = [node for child in children for node in child.iter()]
    ids = {node.get("id"): f"{prefix}{node.get('id')}" for node in nodes if node.get("id")}
    for node in nodes:
        for name, value in list(node.attrib.items()):
            if name == "id":
                node.set(name, ids[value])
            elif value.startswith("#") and value[1:] in ids:
                node.set(name, "#" + ids[value[1:]])
            elif "url(#" in value:
                node.set(
                    name,
                    re.sub(
                        r"url\(#([^)]*)\)",
                        lambda match: "url(#" + ids.get(match[1], match[1]) + ")",
                        value,
                    ),
                )


def _root_defs(root: ET.Element) -> ET.Element:
    defs = next((child for child in root if _svg_local_name(child.tag) == "defs"), None)
    if defs is None:
        defs = ET.Element(_svg_tag("defs"))
        root.insert(0, defs)
    return defs


def _append_board_substrate(
    root: ET.Element,
    visibility: BoardVisibility,
    styles: dict[str, dict[str, object]],
) -> None:
    style = styles.get("board_substrate", {})
    if not visibility.qualified or not style.get("enabled", True):
        return
    from .kicad_cruncher_pcb_board_occlusion import polygon_path

    root.append(
        ET.Element(
            _svg_tag("path"),
            {
                "data-layer-token": "BOARD_SUBSTRATE",
                "d": polygon_path(visibility.substrate),
                "fill": str(style.get("color", "#B6A26B")),
                "opacity": str(style.get("opacity", 1)),
                "fill-rule": "evenodd",
            },
        )
    )


def _append_soldermask_film(
    root: ET.Element,
    token: str,
    *,
    pcb: KiCadPcb,
    visibility: BoardVisibility,
    canvas: tuple[float, float, float, float],
    styles: dict[str, dict[str, object]],
    color: str,
    config: _PcbSvgConfig,
    render_cache: PcbSvgCompositionRenderCache | None,
) -> None:
    """The film over everything drawn before it, open where the side's mask layer is."""
    style = styles.get("soldermask_film", {})
    if not visibility.qualified or not style.get("enabled", True):
        return
    from .kicad_cruncher_pcb_board_occlusion import polygon_path

    side = _FILM_TOKENS[token]
    layer = "F.Mask" if side == "top" else "B.Mask"
    ident = f"soldermask-{side}"
    vx, vy, width, height = canvas
    mask = ET.Element(
        _svg_tag("mask"),
        {
            "id": ident,
            "maskUnits": "userSpaceOnUse",
            "maskContentUnits": "userSpaceOnUse",
            "style": "mask-type:luminance",
            "x": str(vx),
            "y": str(vy),
            "width": str(width),
            "height": str(height),
        },
    )
    domain = polygon_path(visibility.domain)
    mask.append(
        ET.Element(_svg_tag("path"), {"d": domain, "fill": "white", "fill-rule": "evenodd"})
    )
    openings = compose_pcb_svg(
        pcb,
        [layer],
        styles=styles,
        group_id=f"physical-{layer}",
        config=config,
        render_cache=render_cache,
        mask_side="B" if side == "bottom" else "F",
    ).root
    children = [child for child in openings if _svg_local_name(child.tag) != "metadata"]
    _namespace_ids(children, f"{ident}-")
    for child in children:
        _mask_ink(child)
        mask.append(child)
    _root_defs(root).append(mask)
    root.append(
        ET.Element(
            _svg_tag("path"),
            {
                "data-layer-token": token,
                "d": domain,
                "fill": color,
                "opacity": str(style.get("opacity", 0.75)),
                "fill-rule": "evenodd",
                "mask": f"url(#{ident})",
            },
        )
    )


def _cached_fab_view(
    pcb: KiCadPcb,
    fab_view_cache: list[Any] | None,
    render_cache: PcbSvgCompositionRenderCache | None = None,
) -> Any:
    if render_cache is not None and pcb is render_cache.pcb:
        return render_cache.fab_view(pcb)
    from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView

    if fab_view_cache is not None:
        if not fab_view_cache:
            fab_view_cache.append(KiCadFabView(pcb))
        return fab_view_cache[0]
    return KiCadFabView(pcb)


def _append_composition_token(
    root: ET.Element,
    source_children: list[ET.Element],
    token: str,
    *,
    pcb: KiCadPcb,
    tokens: list[str],
    board_regions: list[_BoardRegion],
    origin: tuple[float, float],
    canvas: tuple[float, float, float, float],
    styles: dict[str, dict[str, object]],
    config: _PcbSvgConfig,
    pin1_config: _PcbSvgPin1Config,
    copied_physical: bool,
    root_layers: list[str],
    render_cache: PcbSvgCompositionRenderCache | None,
    mask_side: str = "F",
    session: PcbSvgSession | None = None,
    layers: ComponentLayers | None = None,
    report: ViewReport | None = None,
    hlr: Hlr | None = None,
    excluded: frozenset[str] = frozenset(),
    fab_view_cache: list[Any] | None = None,
) -> bool:
    if token in FABVIEW_VIRTUAL_TOKENS:
        fv = _cached_fab_view(pcb, fab_view_cache, render_cache)
        group = render_fabview_virtual_layer_group(
            pcb,
            token,
            origin=origin,
            styles=styles,
            config=config,
            fab_view=fv,
            excluded_designators=excluded,
        )
        if group is not None:
            root.append(group)
        return copied_physical
    if token in _HLR_TOKENS:
        if hlr is not None:
            hlr_nodes = hlr(token)
            root.extend(hlr_nodes)
            if report is not None:
                hlr_box = _svg_elements_bounds(hlr_nodes)
                if hlr_box is not None:
                    report.accepted.append(hlr_box)
        return copied_physical
    if token == "BOARD_SUBSTRATE":
        if not _style_enabled(styles, "board_substrate"):
            return copied_physical
        fv = _cached_fab_view(pcb, fab_view_cache, render_cache)
        sub_group = render_fabview_board_substrate_group(
            fv,
            origin=origin,
            styles=styles,
            canvas=canvas,
            defs=_root_defs(root),
        )
        if sub_group is not None:
            root.append(sub_group)
        else:
            _append_board_substrate(root, _visibility(pcb, render_cache, session, origin), styles)
        return copied_physical
    if token in _FILM_TOKENS:
        if not _style_enabled(styles, "soldermask_film"):
            return copied_physical
        fv = _cached_fab_view(pcb, fab_view_cache, render_cache)
        film_color = report.soldermask if report is not None else saved_mask(pcb, _FILM_TOKENS[token])
        film_group = render_fabview_soldermask_film_group(
            fv,
            token,
            origin=origin,
            canvas=canvas,
            styles=styles,
            color=film_color,
            defs=_root_defs(root),
        )
        if film_group is not None:
            root.append(film_group)
        else:
            _append_soldermask_film(
                root,
                token,
                pcb=pcb,
                visibility=_visibility(pcb, render_cache, session, origin),
                canvas=canvas,
                styles=styles,
                color=film_color,
                config=config,
                render_cache=render_cache,
            )
        return copied_physical
    if token in _ILLUSTRATION_TOKENS:
        if layers is not None:
            root.append(layers.illustration(_ILLUSTRATION_TOKENS[token]))
        return copied_physical
    if token in _DESIGNATOR_TOKENS:
        if layers is not None:
            labels = layers.designators(_DESIGNATOR_TOKENS[token])
            if labels is not None:
                root.append(labels)
        return copied_physical
    if token == "BOARD_OUTLINE":
        if not _style_enabled(styles, "board_outline"):
            return copied_physical
        fv = _cached_fab_view(pcb, fab_view_cache, render_cache)
        outline_group = render_fabview_board_outline_group(fv, origin=origin, styles=styles)
        if outline_group is not None:
            root.append(outline_group)
        else:
            _append_board_outline(root, board_regions, origin=origin, styles=styles)
        return copied_physical
    if token == "BOARD_CUTOUTS":
        if not _style_enabled(styles, "board_cutouts"):
            return copied_physical
        fv = _cached_fab_view(pcb, fab_view_cache, render_cache)
        use_hatch = _style_bool(styles, "board_cutouts", "hatch", True)
        cutouts_group = render_fabview_board_cutouts_group(
            fv, origin=origin, styles=styles, use_hatch=use_hatch
        )
        if cutouts_group is not None:
            if use_hatch:
                _ensure_cutout_hatch_defs(root, styles)
            root.append(cutouts_group)
        else:
            _append_board_cutouts(root, board_regions, origin=origin, styles=styles)
        return copied_physical
    if token in _HOLE_TOKENS:
        fv = _cached_fab_view(pcb, fab_view_cache, render_cache)
        holes_group = render_fabview_holes_group(
            fv,
            token,
            origin=origin,
            styles=styles,
            hidden_via_owners=_hidden_via_hole_owners(pcb, token, styles, mask_side),
        )
        if holes_group is not None:
            root.append(holes_group)
        return True
    if token in _PIN1_TOKENS:
        fv = _cached_fab_view(pcb, fab_view_cache, render_cache)
        group = render_fabview_pin1_layer_group(
            pcb,
            token,
            origin=origin,
            styles=styles,
            config=config,
            pin1_config=pin1_config,
            fab_view=fv,
            excluded_designators=excluded,
        )
        if group is not None:
            root.append(group)
        return copied_physical
    physical = physical_layer_from_token(token)
    if physical is None:
        return copied_physical
    fv = _cached_fab_view(pcb, fab_view_cache, render_cache)
    if fv.layer_key_for_kicad(physical) is not None and physical != _EDGE_CUTS_LAYER:
        phys_group = render_fabview_physical_layer_group(
            fv,
            physical,
            origin=origin,
            styles=styles,
        )
        if phys_group is not None:
            root.append(phys_group)
        if phys_group is not None or not any(
            str(getattr(d, "layer", "") or "") == physical
            for d in (getattr(pcb, "dimensions", None) or ())
        ):
            return True
    _append_physical_layer(
        root,
        source_children,
        physical,
        tokens=tokens,
        styles=styles,
        root_layers=root_layers,
        render_cache=render_cache,
    )
    return True


def _root_render_layers(tokens: list[str], pcb: KiCadPcb) -> list[str]:
    layers = _physical_layers_for_tokens(tokens)
    if _EDGE_CUTS_LAYER not in layers:
        layers.append(_EDGE_CUTS_LAYER)
    if _HOLE_TOKENS & set(tokens) and not any(layer.endswith(".Cu") for layer in layers):
        layers.extend(layer for layer in _pcb_copper_layers(pcb) if layer not in layers)
    return layers


def _physical_layers_for_tokens(tokens: list[str]) -> list[str]:
    layers: list[str] = []
    for token in tokens:
        if token == "BOARD_OUTLINE":
            continue
        if token in _HLR_TOKENS or token in _VIRTUAL_TOKENS:
            continue
        physical = physical_layer_from_token(token)
        if physical is not None and physical not in layers:
            layers.append(physical)
    return layers


def _pcb_copper_layers(pcb: KiCadPcb) -> list[str]:
    layers = [
        str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "")
        for layer in getattr(pcb, "layers", [])
    ]
    return [layer for layer in layers if layer.endswith(".Cu")]


def _render_root_svg(
    pcb: KiCadPcb,
    layers: list[str],
    *,
    render_cache: PcbSvgCompositionRenderCache | None = None,
) -> ET.Element:
    if render_cache is not None:
        return render_cache.root_svg(pcb, layers or None)
    return _render_root_svg_uncached(pcb, layers or None)


def _render_root_svg_uncached(pcb: KiCadPcb, layers: list[str] | None) -> ET.Element:
    """A fresh render cache's root: the all-layer bounds' canvas, as
    ``_root_origin_from_bbox_uncached``; ``pcb.to_svg`` draws on the board's page."""
    return PcbSvgCompositionRenderCache(pcb).root_svg(pcb, layers)


def _root_origin_from_bbox(
    pcb: KiCadPcb,
    layers: list[str],
    *,
    render_cache: PcbSvgCompositionRenderCache | None = None,
) -> tuple[float, float]:
    del layers
    if render_cache is not None:
        return render_cache.root_origin(pcb)
    return _root_origin_from_bbox_uncached(pcb)


def _root_origin_from_bbox_uncached(pcb: KiCadPcb) -> tuple[float, float]:
    from kicad_monkey.kicad_pcb_bounds import compute_pcb_svg_bounding_box

    bbox = compute_pcb_svg_bounding_box(pcb, None)
    if not bbox.is_valid():
        return (0.0, 0.0)
    return (float(bbox.min_x), float(bbox.min_y))


def _append_physical_layer(
    root: ET.Element,
    source_children: list[ET.Element],
    layer: str,
    *,
    tokens: list[str],
    styles: dict[str, dict[str, object]],
    root_layers: list[str] | None = None,
    render_cache: PcbSvgCompositionRenderCache | None = None,
) -> None:
    prune_holes = bool(_HOLE_TOKENS & set(tokens))
    if render_cache is not None:
        for fragment in render_cache.physical_layer_fragments(
            source_children,
            layer,
            prune_holes=prune_holes,
            styles=styles,
            root_layers=root_layers,
        ):
            root.append(fragment)
        return
    for child in source_children:
        if _svg_local_name(child.tag) in {"metadata", "defs"}:
            continue
        candidate = copy.deepcopy(child)
        if _prune_for_layers(candidate, {layer}, prune_holes=prune_holes) and _apply_a0_theme(
            candidate, styles, set(tokens), layer=layer
        ):
            root.append(candidate)


def _append_holes(
    root: ET.Element,
    source_children: list[ET.Element],
    token: str,
    *,
    styles: dict[str, dict[str, object]],
    root_layers: list[str] | None = None,
    render_cache: PcbSvgCompositionRenderCache | None = None,
    hidden_via_owners: frozenset[str] = frozenset(),
) -> None:
    style_name = "slots" if token == "SLOTS" else "drills"
    if not _style_enabled(styles, style_name):
        return
    wanted_kind = "slot" if token == "SLOTS" else "round"
    group = ET.Element(
        _svg_tag("g"),
        {
            "id": f"pcb-svg-{token.lower()}",
            "data-layer-token": token,
            "data-ref": "hole-overlay",
        },
    )
    if render_cache is not None and root_layers is not None:
        for fragment in render_cache.hole_fragments(
            root_layers,
            source_children,
            token,
            styles=styles,
            hidden_via_owners=hidden_via_owners,
        ):
            group.append(fragment)
        if len(group):
            root.append(group)
        return
    for child in source_children:
        if _svg_local_name(child.tag) in {"metadata", "defs"}:
            continue
        candidate = copy.deepcopy(child)
        if _prune_for_holes(
            candidate, wanted_kind, hidden_via_owners=hidden_via_owners
        ) and _apply_a0_theme(candidate, styles, {token}):
            group.append(candidate)
    if len(group):
        root.append(group)


def _mask_side_for_tokens(tokens: list[str]) -> str:
    """Native pcb-svg's view side (pcb_svg/configured.rs render): any bottom token picks B."""
    return "B" if any(t.startswith("B.") or "BOTTOM" in t for t in tokens) else "F"


@dataclass(frozen=True, slots=True)
class _ViaSetupDefaults:
    """Board via defaults with native PcbSetup's effective values (pcb/setup.rs)."""

    tenting_front: bool
    tenting_back: bool
    filling: bool
    capping: bool


def _via_setup_defaults(pcb: KiCadPcb) -> _ViaSetupDefaults | None:
    """Return the board's via defaults, or None for a board with no (setup) form.

    KiCad 10 always writes ``(tenting (front ..) (back ..))``; a side it leaves
    out is untented. A board without the declaration keeps KiCad's default,
    tented on both sides.
    """
    if getattr(pcb, "setup_sexp", None) is None:
        return None
    from kicad_monkey import pcb_setup_policy, pcb_setup_tenting

    try:
        tenting = pcb_setup_tenting(pcb)
        front = True if tenting is None else tenting.front is True
        back = True if tenting is None else tenting.back is True
    except ValueError:
        front = back = False

    def policy(name: str) -> bool:
        try:
            return pcb_setup_policy(pcb, name) is True
        except ValueError:
            return False

    return _ViaSetupDefaults(front, back, policy("filling"), policy("capping"))


def _via_hole_visible_on_side(
    via: object,
    defaults: _ViaSetupDefaults | None,
    mask_side: str,
) -> bool:
    """Native Toon's per-via drill rule (pcb_svg/virtual_layers.rs via_hole_is_visible_on_side).

    The via's own tenting, filling and capping win; the board setup supplies
    what the via leaves unset. A board with no setup leaves every via open.
    """
    if mask_side == "F":
        outer, side = "F.Cu", "front"
    elif mask_side == "B":
        outer, side = "B.Cu", "back"
    else:
        return False
    layers = list(getattr(via, "layers", None) or [])
    reaches_surface = outer in layers or "*.Cu" in layers
    explicit = getattr(getattr(via, "tenting", None), side, None)
    if explicit is not None:
        tented = bool(explicit)
    else:
        tented = defaults is not None and getattr(defaults, f"tenting_{side}")
    filling = getattr(via, "filling", None)
    filled = bool(filling) if filling is not None else defaults is not None and defaults.filling
    capping = getattr(via, "capping", None)
    capped = bool(capping) if capping is not None else defaults is not None and defaults.capping
    return reaches_surface and not tented and not filled and not capped


def _hidden_via_hole_owners(
    pcb: KiCadPcb,
    token: str,
    styles: dict[str, dict[str, object]],
    mask_side: str,
) -> frozenset[str]:
    """Owners of the via holes native leaves undrawn when the style respects tenting."""
    style_name = "slots" if token == "SLOTS" else "drills"
    if not _style_bool(styles, style_name, "respect_tenting", False):
        return frozenset()
    defaults = _via_setup_defaults(pcb)
    return frozenset(
        str(via.uuid)
        for via in getattr(pcb, "vias", None) or []
        if getattr(via, "uuid", None) and not _via_hole_visible_on_side(via, defaults, mask_side)
    )


def _append_board_outline(
    root: ET.Element,
    regions: list[_BoardRegion],
    *,
    origin: tuple[float, float],
    styles: dict[str, dict[str, object]],
) -> None:
    outline = _outer_board_region(regions)
    if outline is None or not _style_enabled(styles, "board_outline"):
        return
    color = _style_color(styles, "board_outline", "#000000")
    width = _style_float(styles, "board_outline", "line_width_mm", 0.10)
    group = ET.Element(
        _svg_tag("g"),
        {
            "id": "pcb-svg-board-outline",
            "data-layer-token": "BOARD_OUTLINE",
            "data-feature": "board-outline",
            "data-source-kinds": outline.source_kind,
            "data-source-uuids": ",".join(outline.source_ids),
        },
    )
    group.append(
        _region_to_svg_element(
            outline,
            origin=origin,
            stroke=color,
            stroke_width=width,
            fill="none",
            extra_attrs={"data-feature": "board-outline"},
        )
    )
    root.append(group)


def _append_board_cutouts(
    root: ET.Element,
    regions: list[_BoardRegion],
    *,
    origin: tuple[float, float],
    styles: dict[str, dict[str, object]],
) -> None:
    cutouts = _interior_board_regions(regions)
    if not cutouts or not _style_enabled(styles, "board_cutouts"):
        return

    color = _style_color(styles, "board_cutouts", "#FF0000")
    width = _style_float(styles, "board_cutouts", "outline_width_mm", 0.15)
    outline_opacity = _style_float(styles, "board_cutouts", "outline_opacity", 1.0)
    outline_style = (
        str(styles.get("board_cutouts", {}).get("outline_style", "solid")).strip().lower()
    )
    outline_dash = _style_float(styles, "board_cutouts", "outline_dash_mm", 1.5)
    use_hatch = _style_bool(styles, "board_cutouts", "hatch", True)
    if use_hatch:
        _ensure_cutout_hatch_defs(root, styles)
    fill = "url(#board-cutout-hatch)" if use_hatch else "none"
    dash_attrs: dict[str, str] = {}
    if outline_style == "dashed" and outline_dash > 0.0:
        dash_text = _fmt(outline_dash)
        dash_attrs["stroke-dasharray"] = f"{dash_text} {dash_text}"
    group = ET.Element(
        _svg_tag("g"),
        {
            "id": "pcb-svg-board-cutouts",
            "data-layer-token": "BOARD_CUTOUTS",
            "data-layer-key": "BOARD_CUTOUTS",
            "data-feature": "board-cutouts",
            "data-cutout-count": str(len(cutouts)),
        },
    )
    for index, cutout in enumerate(cutouts, start=1):
        group.append(
            _region_to_svg_element(
                cutout,
                origin=origin,
                stroke=color,
                stroke_width=width,
                fill=fill,
                extra_attrs={
                    "stroke-opacity": _fmt(outline_opacity),
                    **dash_attrs,
                    "data-layer-key": "BOARD_CUTOUTS",
                    "data-feature": "board-cutout",
                    "data-cutout-index": str(index),
                    "data-source-kinds": cutout.source_kind,
                    "data-source-uuids": ",".join(cutout.source_ids),
                },
            )
        )
    root.append(group)


def _ensure_cutout_hatch_defs(
    root: ET.Element,
    styles: dict[str, dict[str, object]],
) -> None:
    defs = next((child for child in root if _svg_local_name(child.tag) == "defs"), None)
    if defs is None:
        defs = ET.Element(_svg_tag("defs"))
        root.insert(0, defs)
    if any(child.get("id") == "board-cutout-hatch" for child in defs):
        return
    outline = _style_color(styles, "board_cutouts", "#FF0000")
    color = str(styles.get("board_cutouts", {}).get("hatch_color") or outline)
    opacity = _style_float(styles, "board_cutouts", "hatch_opacity", 1.0)
    spacing = _style_float(styles, "board_cutouts", "hatch_spacing_mm", 0.5)
    angle = _style_float(styles, "board_cutouts", "hatch_angle_deg", 45.0)
    width = _style_float(styles, "board_cutouts", "hatch_line_width_mm", 0.08)
    pattern = ET.SubElement(
        defs,
        _svg_tag("pattern"),
        {
            "id": "board-cutout-hatch",
            "patternUnits": "userSpaceOnUse",
            "width": _fmt(spacing),
            "height": _fmt(spacing),
            "patternTransform": f"rotate({_fmt(angle)})",
        },
    )
    ET.SubElement(
        pattern,
        _svg_tag("line"),
        {
            "x1": "0",
            "y1": "0",
            "x2": "0",
            "y2": _fmt(spacing),
            "stroke": color,
            "stroke-width": _fmt(width),
            "stroke-opacity": _fmt(opacity),
        },
    )


def _append_pin1_markers(
    root: ET.Element,
    pcb: KiCadPcb,
    token: str,
    *,
    origin: tuple[float, float],
    styles: dict[str, dict[str, object]],
    config: _PcbSvgConfig,
    pin1_config: _PcbSvgPin1Config,
) -> None:
    if not _style_enabled(styles, "pin1_marker"):
        return
    side = "bottom" if token == "PIN1_BOTTOM" else "top"
    color = _style_color(styles, "pin1_marker", "#2563EB")
    group = ET.Element(
        _svg_tag("g"),
        {
            "id": f"pcb-svg-{token.lower()}",
            "data-layer-token": token,
            "data-feature": "pin1-markers",
        },
    )
    for footprint in getattr(pcb, "footprints", []) or []:
        marker = _pin1_marker_target(
            footprint,
            side=side,
            config=config,
            pin1_config=pin1_config,
        )
        if marker is None:
            continue
        designator, pad = marker
        diameter = _pin1_marker_diameter(pad, styles)
        ET.SubElement(group, _svg_tag("circle"), _pin1_marker_attrs(
            footprint,
            pad,
            designator=designator,
            token=token,
            origin=origin,
            diameter=diameter,
            color=color,
        ))
    if len(group):
        root.append(group)


def _pin1_marker_target(
    footprint: object,
    *,
    side: str,
    config: _PcbSvgConfig,
    pin1_config: _PcbSvgPin1Config,
) -> tuple[str, object] | None:
    if not _footprint_is_side(footprint, side, config=config):
        return None
    designator = _footprint_designator(footprint)
    override = config.component(designator)
    if _pin1_disabled(override):
        return None
    pads = list(getattr(footprint, "pads", []) or [])
    if _pin1_marker_excluded(designator, pads, pin1_config, override):
        return None
    pad = _select_pin1_pad(
        footprint,
        pads=pads,
        override_pin=_pin1_override_pad(override),
    )
    if pad is None:
        return None
    return designator, pad


def _pin1_disabled(override: object | None) -> bool:
    return bool(override and getattr(override, "pin1_enabled", None) is False)


def _pin1_forced_enabled(override: object | None) -> bool:
    return bool(override and getattr(override, "pin1_enabled", None) is True)


def _pin1_override_pad(override: object | None) -> str | None:
    if override is None:
        return None
    return getattr(override, "pin1_pad", None)


def _pin1_marker_excluded(
    designator: str,
    pads: list[object],
    pin1_config: _PcbSvgPin1Config,
    override: object | None,
) -> bool:
    if _pin1_forced_enabled(override):
        return False
    if pin1_config.exclude_single_pin and len(pads) <= 1:
        return True
    return _excluded_pin1_designator(designator, pin1_config)


def _pin1_marker_diameter(
    pad: object,
    styles: dict[str, dict[str, object]],
) -> float:
    absolute = _style_float(styles, "pin1_marker", "dot_diameter_mm", 0.55)
    ratio = _style_float(styles, "pin1_marker", "pad_diameter_ratio", 0.60)
    minimum = _style_float(styles, "pin1_marker", "min_dot_diameter_mm", 0.25)
    maximum = _style_float(styles, "pin1_marker", "max_dot_diameter_mm", 1.0)
    diameter = absolute
    if ratio > 0.0:
        diameter = _pad_marker_base_diameter(pad) * ratio
    diameter = max(diameter, minimum)
    if maximum > 0.0:
        diameter = min(diameter, maximum)
    return diameter


def _pad_marker_base_diameter(pad: object) -> float:
    size_x = abs(float(getattr(pad, "size_x", 0.0) or 0.0))
    size_y = abs(float(getattr(pad, "size_y", 0.0) or 0.0))
    positive = [value for value in (size_x, size_y) if value > 0.0]
    return min(positive) if positive else 1.0


def _pin1_marker_attrs(
    footprint: object,
    pad: object,
    *,
    designator: str,
    token: str,
    origin: tuple[float, float],
    diameter: float,
    color: str,
) -> dict[str, str]:
    board_x, board_y = _pad_board_position(footprint, pad)
    return {
        "cx": _fmt(board_x - origin[0]),
        "cy": _fmt(board_y - origin[1]),
        "r": _fmt(diameter / 2.0),
        "fill": color,
        "stroke": color,
        "stroke-width": "0",
        "data-layer-token": token,
        "data-primitive": "pin1-marker",
        "data-component": designator,
        "data-component-uuid": str(getattr(footprint, "uuid", "") or ""),
        "data-footprint": str(getattr(footprint, "library_link", "") or ""),
        "data-pad-number": str(getattr(pad, "number", "") or ""),
        "data-pad-uuid": str(getattr(pad, "uuid", "") or ""),
        "data-dot-diameter-mm": _fmt(diameter),
    }


def _classify_edge_cut_regions(
    pcb: KiCadPcb,
    *,
    styles: dict[str, dict[str, object]] | None = None,
) -> list[_BoardRegion]:
    """Closed Edge.Cuts regions of the board and of every footprint, in board coordinates.

    Footprint Edge.Cuts shapes join the board's, as KiCad and Rust pcb-svg take
    them: a board may draw its whole outline inside a footprint.
    """
    sampling = _board_geometry_sampling(styles)
    segments: list[_EdgeSegment] = []
    closed: tuple[list[_BoardRegion], list[_BoardRegion], list[_BoardRegion]] = ([], [], [])
    for source, transform in edge_cut_owners(pcb):
        owner_segments, *owner_closed = _owner_edge_cuts(source, transform, sampling=sampling)
        segments.extend(owner_segments)
        for regions, owned in zip(closed, owner_closed, strict=True):
            regions.extend(owned)
    regions = [*_assemble_closed_segment_regions(segments), *closed[0], *closed[1], *closed[2]]
    return [region for region in regions if region.area > _MIN_REGION_AREA_MM2]


_EDGE_CUT_KINDS = ("lines", "arcs", "curves", "rects", "circles", "polys", "ellipses", "ellipse_arcs")
Transform = Callable[[tuple[float, float]], tuple[float, float]]
_CANVAS_ALL = frozenset({"all_geometry", "all", "rendered_geometry", "rendered_view"})


def canvas_bounds(pcb: KiCadPcb, canvas: PcbSvgCanvas, all_geometry: BoundingBox) -> BoundingBox:
    """The canvas ``canvas`` selects, grown by its margin; ``all_geometry`` is the fallback."""
    bounds = all_geometry
    if canvas.bounds not in _CANVAS_ALL:
        outline = board_outline_extent(pcb, canvas.outline_width_mm)
        if outline.is_valid():
            bounds = outline
    if not bounds.is_valid():
        return bounds
    return bounds.expand_by(float(canvas.margin_mm))


def board_outline_extent(pcb: KiCadPcb, width: float | None) -> BoundingBox:
    """The Edge.Cuts outline's drawn extent, the board's and its footprints' shapes.

    Each shape's centreline (an arc's true extent, a curve's exact one) grows
    by half ``width``, the width ``BOARD_OUTLINE`` draws it with, or by half its
    own stroke when ``width`` is ``None``.
    """
    from kicad_monkey.kicad_geometry import BoundingBox
    from kicad_monkey.kicad_pcb_bounds import compute_cubic_bezier_bounds
    from kicad_monkey.kicad_pcb_shape_bounds import (
        arc_bounds,
        circle_bounds,
        poly_bounds,
        segment_bounds,
    )

    def stroke(item: object) -> float:
        if width is not None:
            return float(width)
        own = getattr(getattr(item, "stroke", None), "width", 0.0)
        return max(0.0, float(own or 0.0))

    bbox = BoundingBox()
    for source, transform in edge_cut_owners(pcb):
        place = transform or (lambda point: point)

        def edge(kind: str, source: object = source) -> list[Any]:
            return [
                item
                for item in getattr(source, "gr_" + kind)
                if str(getattr(item, "layer", "")) == _EDGE_CUTS_LAYER
            ]

        for line in edge("lines"):
            start, end = (line.start_x, line.start_y), (line.end_x, line.end_y)
            bbox.merge(segment_bounds(place(start), place(end), stroke(line)))
        for arc in edge("arcs"):
            start, mid = place((arc.start_x, arc.start_y)), place((arc.mid_x, arc.mid_y))
            bbox.merge(arc_bounds(start, mid, place((arc.end_x, arc.end_y)), stroke(arc)))
        for circle in edge("circles"):
            center, end = (circle.center_x, circle.center_y), (circle.end_x, circle.end_y)
            bbox.merge(circle_bounds(place(center), place(end), stroke(circle)))
        for rect in edge("rects"):
            corners = [
                (rect.start_x, rect.start_y),
                (rect.end_x, rect.start_y),
                (rect.end_x, rect.end_y),
                (rect.start_x, rect.end_y),
            ]
            bbox.merge(poly_bounds([place(point) for point in corners], stroke(rect)))
        for poly in edge("polys"):
            bbox.merge(poly_bounds([place(point) for point in poly.points], stroke(poly)))
        for curve in edge("curves"):
            if len(curve.points) >= 4:
                p0, p1, p2, p3 = (place(point) for point in curve.points[:4])
                x0, y0, x1, y1 = compute_cubic_bezier_bounds(p0, p1, p2, p3)
                radius = stroke(curve) / 2
                bbox.expand((x0 - radius, y0 - radius))
                bbox.expand((x1 + radius, y1 + radius))
    return bbox


def edge_cut_owners(pcb: KiCadPcb) -> list[tuple[object, Transform | None]]:
    """The board and each footprint as a board-shaped view of its graphics (``gr_*``).

    A footprint's graphics are in footprint coordinates; its transform takes a
    point to the board: turned by the footprint angle, then moved to its
    position. The board's transform is ``None``.
    """
    owners: list[tuple[object, Transform | None]] = []
    for owner in [pcb, *(getattr(pcb, "footprints", None) or [])]:
        prefix = "gr_" if owner is pcb else "fp_"
        source = SimpleNamespace(
            **{"gr_" + kind: getattr(owner, prefix + kind, None) or [] for kind in _EDGE_CUT_KINDS}
        )
        owners.append((source, None if owner is pcb else _footprint_transform(owner)))
    return owners


def _footprint_transform(footprint: object) -> Transform:
    fp_xform = getattr(footprint, "transform", None)
    angle = math.radians(float(getattr(footprint, "at_angle", 0.0) or 0.0))
    cosine, sine = math.cos(angle), math.sin(angle)
    x0 = float(getattr(footprint, "at_x", 0.0) or 0.0)
    y0 = float(getattr(footprint, "at_y", 0.0) or 0.0)

    def transform(point: tuple[float, float]) -> tuple[float, float]:
        x, y = point
        if fp_xform is not None and not getattr(fp_xform, "is_identity", True):
            x, y = fp_xform.map_point(x, y)
        return x0 + x * cosine + y * sine, y0 - x * sine + y * cosine

    return transform


def _owner_edge_cuts(
    source: object,
    transform: Transform | None,
    *,
    sampling: _BoardGeometrySampling,
) -> tuple[list[_EdgeSegment], list[_BoardRegion], list[_BoardRegion], list[_BoardRegion]]:
    """One owner's open Edge.Cuts segments and its rects, circles and polygons, on the board."""
    segments = [
        *_edge_cut_line_segments(source),
        *_edge_cut_arc_segments(source, sampling=sampling),
        *_edge_cut_curve_segments(source, sampling=sampling),
        *_edge_cut_ellipse_arc_segments(source),
    ]
    rects = _closed_regions_from_rects(source)
    circles = [
        *_closed_regions_from_circles(source, sampling=sampling),
        *_closed_regions_from_ellipses(source),
    ]
    polys = _closed_regions_from_polys(source)
    if transform is not None:
        for segment in segments:
            segment.points = [transform(point) for point in segment.points]
            segment.source_kind = "fp_" + segment.source_kind.removeprefix("gr_")
        for region in [*rects, *circles, *polys]:
            region.points = [transform(point) for point in region.points]
            region.source_kind = "fp_" + region.source_kind.removeprefix("gr_")
            if region.center is not None:
                region.center = transform(region.center)
    return segments, rects, circles, polys


def _edge_cut_line_segments(pcb: object) -> list[_EdgeSegment]:
    segments: list[_EdgeSegment] = []
    for line in getattr(pcb, "gr_lines", []) or []:
        if str(getattr(line, "layer", "")) != _EDGE_CUTS_LAYER:
            continue
        p0 = (float(getattr(line, "start_x", 0.0)), float(getattr(line, "start_y", 0.0)))
        p1 = (float(getattr(line, "end_x", 0.0)), float(getattr(line, "end_y", 0.0)))
        # Drop sub-1 um degenerate hair stubs on Edge.Cuts.
        if math.hypot(p1[0] - p0[0], p1[1] - p0[1]) < 1.0e-3:
            continue
        segments.append(
            _EdgeSegment(
                points=[p0, p1],
                source_kind="gr_line",
                source_id=str(getattr(line, "uuid", "") or ""),
            )
        )
    return segments


def _edge_cut_ellipse_arc_segments(pcb: object) -> list[_EdgeSegment]:
    from kicad_monkey.kicad_ellipse_math import sample_ellipse_points_mm

    segments: list[_EdgeSegment] = []
    for earc in getattr(pcb, "gr_ellipse_arcs", []) or []:
        if str(getattr(earc, "layer", "")) != _EDGE_CUTS_LAYER:
            continue
        pts = sample_ellipse_points_mm(
            float(earc.center_x),
            float(earc.center_y),
            float(earc.major_radius),
            float(earc.minor_radius),
            float(earc.rotation_angle),
            float(earc.start_angle),
            float(earc.end_angle),
            close=False,
        )
        if len(pts) >= 2:
            segments.append(
                _EdgeSegment(
                    points=[(float(px), float(py)) for px, py in pts],
                    source_kind="gr_ellipse_arc",
                    source_id=str(getattr(earc, "uuid", "") or ""),
                )
            )
    return segments


def _closed_regions_from_ellipses(pcb: object) -> list[_BoardRegion]:
    from kicad_monkey.kicad_ellipse_math import sample_ellipse_points_mm

    regions: list[_BoardRegion] = []
    for ell in getattr(pcb, "gr_ellipses", []) or []:
        if str(getattr(ell, "layer", "")) != _EDGE_CUTS_LAYER:
            continue
        pts = sample_ellipse_points_mm(
            float(ell.center_x),
            float(ell.center_y),
            float(ell.major_radius),
            float(ell.minor_radius),
            float(ell.rotation_angle),
            close=True,
        )
        if len(pts) >= 4:
            ring_pts = [(float(px), float(py)) for px, py in pts[:-1]]
            area = abs(_polygon_signed_area(ring_pts))
            if area > 0.0:
                regions.append(
                    _BoardRegion(
                        points=ring_pts,
                        area=area,
                        centroid=_polygon_centroid(ring_pts),
                        source_kind="gr_ellipse",
                        source_id=str(getattr(ell, "uuid", "") or ""),
                        center=(float(ell.center_x), float(ell.center_y)),
                    )
                )
    return regions


def _edge_cut_arc_segments(
    pcb: object,
    *,
    sampling: _BoardGeometrySampling,
) -> list[_EdgeSegment]:
    segments: list[_EdgeSegment] = []
    for arc in getattr(pcb, "gr_arcs", []) or []:
        if str(getattr(arc, "layer", "")) != _EDGE_CUTS_LAYER:
            continue
        segments.append(
            _EdgeSegment(
                points=_sample_arc_points(arc, sampling=sampling),
                source_kind="gr_arc",
                source_id=str(getattr(arc, "uuid", "") or ""),
            )
        )
    return segments


def _edge_cut_curve_segments(
    pcb: object,
    *,
    sampling: _BoardGeometrySampling,
) -> list[_EdgeSegment]:
    segments: list[_EdgeSegment] = []
    for curve in getattr(pcb, "gr_curves", []) or []:
        if str(getattr(curve, "layer", "")) != _EDGE_CUTS_LAYER:
            continue
        points = _sample_curve_points(curve, sampling=sampling)
        if len(points) < 2:
            continue
        segments.append(
            _EdgeSegment(
                points=points,
                source_kind="gr_curve",
                source_id=str(getattr(curve, "uuid", "") or ""),
            )
        )
    return segments


def _closed_regions_from_rects(pcb: object) -> list[_BoardRegion]:
    regions: list[_BoardRegion] = []
    for rect in getattr(pcb, "gr_rects", []) or []:
        if str(getattr(rect, "layer", "")) != _EDGE_CUTS_LAYER:
            continue
        x1 = float(min(getattr(rect, "start_x", 0.0), getattr(rect, "end_x", 0.0)))
        y1 = float(min(getattr(rect, "start_y", 0.0), getattr(rect, "end_y", 0.0)))
        x2 = float(max(getattr(rect, "start_x", 0.0), getattr(rect, "end_x", 0.0)))
        y2 = float(max(getattr(rect, "start_y", 0.0), getattr(rect, "end_y", 0.0)))
        regions.append(
            _BoardRegion(
                points=[(x1, y1), (x2, y1), (x2, y2), (x1, y2)],
                source_kind="gr_rect",
                source_ids=[str(getattr(rect, "uuid", "") or "")],
            )
        )
    return regions


def _closed_regions_from_circles(
    pcb: object,
    *,
    sampling: _BoardGeometrySampling,
) -> list[_BoardRegion]:
    regions: list[_BoardRegion] = []
    for circle in getattr(pcb, "gr_circles", []) or []:
        if str(getattr(circle, "layer", "")) != _EDGE_CUTS_LAYER:
            continue
        center = (
            float(getattr(circle, "center_x", 0.0)),
            float(getattr(circle, "center_y", 0.0)),
        )
        radius = math.hypot(
            float(getattr(circle, "end_x", 0.0)) - center[0],
            float(getattr(circle, "end_y", 0.0)) - center[1],
        )
        if radius <= 0.0:
            continue
        samples = _sample_count_for_length(
            2.0 * math.pi * radius,
            max_segment_mm=sampling.max_circle_segment_mm,
            min_samples=sampling.min_circle_segments,
            max_samples=sampling.max_circle_segments,
            closed=True,
        )
        points = [
            (
                center[0] + math.cos(2.0 * math.pi * index / samples) * radius,
                center[1] + math.sin(2.0 * math.pi * index / samples) * radius,
            )
            for index in range(samples)
        ]
        regions.append(
            _BoardRegion(
                points=points,
                source_kind="gr_circle",
                source_ids=[str(getattr(circle, "uuid", "") or "")],
                center=center,
                radius=radius,
            )
        )
    return regions


def _closed_regions_from_polys(pcb: object) -> list[_BoardRegion]:
    regions: list[_BoardRegion] = []
    for poly in getattr(pcb, "gr_polys", []) or []:
        if str(getattr(poly, "layer", "")) != _EDGE_CUTS_LAYER:
            continue
        points = [(float(x), float(y)) for x, y in getattr(poly, "points", []) or []]
        if len(points) >= 3:
            regions.append(
                _BoardRegion(
                    points=points,
                    source_kind="gr_poly",
                    source_ids=[str(getattr(poly, "uuid", "") or "")],
                )
            )
    return regions


def _assemble_closed_segment_regions(segments: list[_EdgeSegment]) -> list[_BoardRegion]:
    adjacency = _edge_segment_adjacency(segments)
    regions: list[_BoardRegion] = []
    visited: set[int] = set()
    for start_index, segment in enumerate(segments):
        if start_index in visited:
            continue
        region, local_seen = _closed_region_from_segment_loop(
            start_index,
            segment,
            segments,
            adjacency,
        )
        visited.update(local_seen)
        if region is not None:
            regions.append(region)
    return regions


def _edge_segment_adjacency(segments: list[_EdgeSegment]) -> dict[tuple[int, int], list[int]]:
    adjacency: dict[tuple[int, int], list[int]] = {}
    for index, segment in enumerate(segments):
        adjacency.setdefault(segment.start_key, []).append(index)
        adjacency.setdefault(segment.end_key, []).append(index)
    return adjacency


def _closed_region_from_segment_loop(
    start_index: int,
    segment: _EdgeSegment,
    segments: list[_EdgeSegment],
    adjacency: dict[tuple[int, int], list[int]],
) -> tuple[_BoardRegion | None, set[int]]:
    points, source_ids, source_kinds, current_key, local_seen = _walk_segment_loop(
        start_index,
        segment,
        segments,
        adjacency,
    )
    start_key = segment.start_key
    if current_key != start_key or len(points) < 3:
        return None, local_seen
    if _point_key(points[-1]) == start_key:
        points = points[:-1]
    if abs(_polygon_signed_area(points)) <= _MIN_REGION_AREA_MM2:
        return None, local_seen
    return (
        _BoardRegion(
            points=points,
            source_kind="+".join(sorted(source_kinds)),
            source_ids=source_ids,
        ),
        local_seen,
    )


def _walk_segment_loop(
    start_index: int,
    segment: _EdgeSegment,
    segments: list[_EdgeSegment],
    adjacency: dict[tuple[int, int], list[int]],
) -> tuple[list[tuple[float, float]], list[str], set[str], tuple[int, int], set[int]]:
    local_seen = {start_index}
    points = list(segment.points)
    source_ids = [segment.source_id] if segment.source_id else []
    source_kinds = {segment.source_kind}
    start_key = segment.start_key
    current_key = segment.end_key
    while current_key != start_key:
        next_index = _next_segment_index(adjacency, current_key, local_seen)
        if next_index is None:
            break
        next_segment = segments[next_index]
        local_seen.add(next_index)
        next_points, current_key = _oriented_segment_points(next_segment, current_key)
        points.extend(next_points[1:])
        if next_segment.source_id:
            source_ids.append(next_segment.source_id)
        source_kinds.add(next_segment.source_kind)
    return points, source_ids, source_kinds, current_key, local_seen


def _next_segment_index(
    adjacency: dict[tuple[int, int], list[int]],
    current_key: tuple[int, int],
    local_seen: set[int],
) -> int | None:
    return next(
        (
            candidate
            for candidate in adjacency.get(current_key, [])
            if candidate not in local_seen
        ),
        None,
    )


def _oriented_segment_points(
    segment: _EdgeSegment,
    current_key: tuple[int, int],
) -> tuple[list[tuple[float, float]], tuple[int, int]]:
    if segment.start_key == current_key:
        return segment.points, segment.end_key
    return list(reversed(segment.points)), segment.start_key


def _outer_board_region(regions: list[_BoardRegion]) -> _BoardRegion | None:
    if not regions:
        return None
    return max(regions, key=lambda region: region.area)


def _interior_board_regions(regions: list[_BoardRegion]) -> list[_BoardRegion]:
    outer = _outer_board_region(regions)
    if outer is None:
        return []
    result: list[_BoardRegion] = []
    for region in regions:
        if region is outer:
            continue
        if region.area >= outer.area * 0.95:
            continue
        if _region_inside_outer(region, outer):
            result.append(region)
    return sorted(result, key=lambda region: (region.centroid[1], region.centroid[0]))


def _region_inside_outer(region: _BoardRegion, outer: _BoardRegion) -> bool:
    min_x, min_y, max_x, max_y = region.bounds
    outer_min_x, outer_min_y, outer_max_x, outer_max_y = outer.bounds
    if min_x < outer_min_x or min_y < outer_min_y or max_x > outer_max_x or max_y > outer_max_y:
        return False
    return _point_in_polygon(region.centroid, outer.points)


def _sample_arc_points(
    arc: object,
    *,
    sampling: _BoardGeometrySampling,
) -> list[tuple[float, float]]:
    start = (float(getattr(arc, "start_x", 0.0)), float(getattr(arc, "start_y", 0.0)))
    mid = (float(getattr(arc, "mid_x", 0.0)), float(getattr(arc, "mid_y", 0.0)))
    end = (float(getattr(arc, "end_x", 0.0)), float(getattr(arc, "end_y", 0.0)))
    circle = _circle_from_three_points(start, mid, end)
    if circle is None:
        return [start, mid, end]
    center_x, center_y, radius = circle
    start_angle = math.atan2(start[1] - center_y, start[0] - center_x)
    mid_angle = math.atan2(mid[1] - center_y, mid[0] - center_x)
    end_angle = math.atan2(end[1] - center_y, end[0] - center_x)
    ccw_delta = _positive_angle_delta(start_angle, end_angle)
    mid_delta = _positive_angle_delta(start_angle, mid_angle)
    sweep = ccw_delta if mid_delta <= ccw_delta else -(2.0 * math.pi - ccw_delta)
    samples = _sample_count_for_length(
        abs(sweep) * radius,
        max_segment_mm=sampling.max_arc_segment_mm,
        min_samples=sampling.min_arc_segments + 1,
        max_samples=sampling.max_arc_segments + 1,
    )
    return [
        (
            center_x + math.cos(start_angle + sweep * index / (samples - 1)) * radius,
            center_y + math.sin(start_angle + sweep * index / (samples - 1)) * radius,
        )
        for index in range(samples)
    ]


def _sample_curve_points(
    curve: object,
    *,
    sampling: _BoardGeometrySampling,
) -> list[tuple[float, float]]:
    raw_points = getattr(curve, "points", []) or []
    points = [(float(x), float(y)) for x, y in raw_points[:4]]
    if len(points) != 4:
        return points

    p0, p1, p2, p3 = points
    control_length = (
        math.dist(p0, p1)
        + math.dist(p1, p2)
        + math.dist(p2, p3)
    )
    samples = _sample_count_for_length(
        control_length,
        max_segment_mm=sampling.max_curve_segment_mm,
        min_samples=sampling.min_curve_segments + 1,
        max_samples=sampling.max_curve_segments + 1,
    )
    result: list[tuple[float, float]] = []
    for index in range(samples):
        t = index / (samples - 1)
        omt = 1.0 - t
        x = (
            omt**3 * p0[0]
            + 3.0 * omt**2 * t * p1[0]
            + 3.0 * omt * t**2 * p2[0]
            + t**3 * p3[0]
        )
        y = (
            omt**3 * p0[1]
            + 3.0 * omt**2 * t * p1[1]
            + 3.0 * omt * t**2 * p2[1]
            + t**3 * p3[1]
        )
        result.append((x, y))
    return result


def _sample_count_for_length(
    length_mm: float,
    *,
    max_segment_mm: float,
    min_samples: int,
    max_samples: int,
    closed: bool = False,
) -> int:
    segment_count = int(math.ceil(length_mm / max(max_segment_mm, 1.0e-6)))
    if not closed:
        segment_count += 1
    return max(min_samples, min(max_samples, segment_count))


def _board_geometry_sampling(
    styles: dict[str, dict[str, object]] | None,
) -> _BoardGeometrySampling:
    if styles is None:
        return _BoardGeometrySampling()
    min_arc_segments = max(
        1,
        _style_int(styles, "board_outline", "min_arc_segments", 6),
    )
    min_curve_segments = max(
        1,
        _style_int(styles, "board_outline", "min_curve_segments", 8),
    )
    min_circle_segments = max(
        8,
        _style_int(styles, "board_outline", "min_circle_segments", 64),
    )
    return _BoardGeometrySampling(
        max_arc_segment_mm=max(
            0.01,
            _style_float(styles, "board_outline", "max_arc_segment_mm", 1.0),
        ),
        max_curve_segment_mm=max(
            0.01,
            _style_float(styles, "board_outline", "max_curve_segment_mm", 0.5),
        ),
        max_circle_segment_mm=max(
            0.01,
            _style_float(styles, "board_outline", "max_circle_segment_mm", 1.0),
        ),
        min_arc_segments=min_arc_segments,
        min_curve_segments=min_curve_segments,
        min_circle_segments=min_circle_segments,
        max_arc_segments=max(
            min_arc_segments,
            _style_int(styles, "board_outline", "max_arc_segments", 2048),
        ),
        max_curve_segments=max(
            min_curve_segments,
            _style_int(styles, "board_outline", "max_curve_segments", 2048),
        ),
        max_circle_segments=max(
            min_circle_segments,
            _style_int(styles, "board_outline", "max_circle_segments", 2048),
        ),
    )


def _circle_from_three_points(
    p1: tuple[float, float],
    p2: tuple[float, float],
    p3: tuple[float, float],
) -> tuple[float, float, float] | None:
    ax, ay = p1
    bx, by = p2
    cx, cy = p3
    determinant = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by))
    if abs(determinant) < 1.0e-9:
        return None
    ax2ay2 = ax * ax + ay * ay
    bx2by2 = bx * bx + by * by
    cx2cy2 = cx * cx + cy * cy
    center_x = (
        ax2ay2 * (by - cy) + bx2by2 * (cy - ay) + cx2cy2 * (ay - by)
    ) / determinant
    center_y = (
        ax2ay2 * (cx - bx) + bx2by2 * (ax - cx) + cx2cy2 * (bx - ax)
    ) / determinant
    return center_x, center_y, math.hypot(ax - center_x, ay - center_y)


def _positive_angle_delta(start: float, end: float) -> float:
    return (end - start) % (2.0 * math.pi)


def _region_to_svg_element(
    region: _BoardRegion,
    *,
    origin: tuple[float, float],
    stroke: str,
    stroke_width: float,
    fill: str,
    extra_attrs: dict[str, str],
) -> ET.Element:
    attrs = {
        "fill": fill,
        "stroke": stroke,
        "stroke-width": _fmt(stroke_width),
        "stroke-linecap": "round",
        "stroke-linejoin": "round",
        **extra_attrs,
    }
    if region.center is not None and region.radius is not None:
        return ET.Element(
            _svg_tag("circle"),
            {
                "cx": _fmt(region.center[0] - origin[0]),
                "cy": _fmt(region.center[1] - origin[1]),
                "r": _fmt(region.radius),
                **attrs,
            },
        )
    points = [(x - origin[0], y - origin[1]) for x, y in region.points]
    path_data = " ".join(
        [f"M {_fmt(points[0][0])} {_fmt(points[0][1])}"]
        + [f"L {_fmt(x)} {_fmt(y)}" for x, y in points[1:]]
        + ["Z"]
    )
    return ET.Element(_svg_tag("path"), {"d": path_data, **attrs})


def _prune_for_layers(
    element: ET.Element,
    layers: set[str],
    *,
    prune_holes: bool,
    inherited: dict[str, str] | None = None,
) -> bool:
    attrs = _merged_attrs(inherited, element)
    if prune_holes and _is_hole_category(attrs):
        return False
    keep_self = _attrs_match_layers(attrs, layers)
    child_kept = _prune_layer_children(
        element,
        layers,
        prune_holes=prune_holes,
        inherited=_next_inherited_attrs(inherited, element),
    )
    return _keep_pruned_layer_element(element, attrs, keep_self, child_kept)


def _prune_layer_children(
    element: ET.Element,
    layers: set[str],
    *,
    prune_holes: bool,
    inherited: dict[str, str],
) -> bool:
    child_kept = False
    for child in list(element):
        if _prune_for_layers(child, layers, prune_holes=prune_holes, inherited=inherited):
            child_kept = True
            continue
        element.remove(child)
    return child_kept


def _keep_pruned_layer_element(
    element: ET.Element,
    attrs: dict[str, str],
    keep_self: bool,
    child_kept: bool,
) -> bool:
    local_name = _svg_local_name(element.tag)
    if local_name in {"metadata", "defs"}:
        return False
    if local_name == "g":
        return keep_self or child_kept
    if local_name in _DRAWABLE_TAGS:
        return keep_self or (not _has_layer_attrs(attrs) and child_kept)
    return child_kept


def _prune_for_holes(
    element: ET.Element,
    wanted_kind: str,
    inherited: dict[str, str] | None = None,
    *,
    hidden_via_owners: frozenset[str] = frozenset(),
) -> bool:
    attrs = _merged_attrs(inherited, element)
    is_hole = _is_hole_category(attrs)
    keep_self = is_hole and attrs.get("data-hole-kind", "round") == wanted_kind
    if (
        attrs.get("data-primitive") == "via-hole"
        and attrs.get("data-hole-owner") in hidden_via_owners
    ):
        return False
    own_data = {key: value for key, value in element.attrib.items() if key.startswith("data-")}
    next_inherited = {**(inherited or {}), **own_data}
    child_kept = False
    for child in list(element):
        if not _prune_for_holes(
            child, wanted_kind, next_inherited, hidden_via_owners=hidden_via_owners
        ):
            element.remove(child)
        else:
            child_kept = True
    local_name = _svg_local_name(element.tag)
    if local_name in {"metadata", "defs"}:
        return False
    if local_name == "g":
        return keep_self or child_kept
    return keep_self


def _merged_attrs(inherited: dict[str, str] | None, element: ET.Element) -> dict[str, str]:
    attrs = dict(inherited or {})
    own = {key: value for key, value in element.attrib.items() if key.startswith("data-")}
    if "data-layer-name" in own:
        attrs.pop("data-layer-names", None)
    elif "data-layer-names" in own:
        attrs.pop("data-layer-name", None)
    attrs.update(own)
    return attrs


def _next_inherited_attrs(
    inherited: dict[str, str] | None,
    element: ET.Element,
) -> dict[str, str]:
    return _merged_attrs(inherited, element)


def _has_layer_attrs(attrs: dict[str, str]) -> bool:
    return any(
        key in attrs
        for key in (
            "data-layer-name",
            "data-layer-names",
            "data-layer-role",
        )
    )


def _attrs_match_layers(attrs: dict[str, str], layers: set[str]) -> bool:
    layer_values = _layer_values_from_attrs(attrs)
    if not layer_values:
        return False
    return any(_layer_value_matches(value, layers) for value in layer_values)


def _layer_values_from_attrs(attrs: dict[str, str]) -> list[str]:
    if layer_name := attrs.get("data-layer-name"):
        return [layer_name]
    values: list[str] = []
    if layer_names := attrs.get("data-layer-names"):
        values.extend(part.strip() for part in layer_names.split(",") if part.strip())
    if attrs.get("data-layer-role") == "board-outline":
        values.append(_EDGE_CUTS_LAYER)
    return values


def _layer_value_matches(value: str, layers: set[str]) -> bool:
    if value in layers:
        return True
    if value == "*.Cu":
        return any(layer.endswith(".Cu") for layer in layers)
    if value == "*.Mask":
        return any(layer.endswith(".Mask") for layer in layers)
    if value == "*.Paste":
        return any(layer.endswith(".Paste") for layer in layers)
    return False


def _is_footprint_container(element: ET.Element) -> bool:
    """Return whether ``element`` is a footprint wrapper ``<g>`` holding mixed child primitives."""
    if _svg_local_name(element.tag) != "g":
        return False
    return (
        element.get("data-primitive") == "footprint" or element.get("data-ref") == "footprint"
    )


def _is_mask_layer(attrs: dict[str, str], layer: str | None = None) -> bool:
    if layer is not None:
        return layer.endswith(".Mask")
    if attr_layer := attrs.get("data-layer-name"):
        return attr_layer.endswith(".Mask")
    return attrs.get("data-layer-role") == "soldermask"


def _is_footprint_owned(attrs: dict[str, str]) -> bool:
    return (
        attrs.get("data-primitive", "") in {"footprint-graphic", "footprint-text"}
        or bool(attrs.get("data-footprint-primitive"))
        or bool(attrs.get("data-component"))
        or bool(attrs.get("data-component-uid"))
        or bool(attrs.get("data-component-uuid"))
        or bool(attrs.get("data-footprint"))
    )


def _a0_theme_style_key(
    attrs: dict[str, str], category: str, *, layer: str | None = None
) -> str | None:
    if _is_mask_layer(attrs, layer):
        return None
    if category == "hole":
        return "slots" if attrs.get("data-hole-kind", "") == "slot" else "drills"
    color_style = _a0_theme_color_style(attrs, category, layer=layer)
    if color_style is not None:
        return color_style
    if _is_copper_artwork(attrs, layer=layer):
        return "copper_traces"
    return None


def _apply_a0_theme(
    element: ET.Element,
    styles: dict[str, dict[str, object]],
    tokens: set[str],
    inherited: dict[str, str] | None = None,
    *,
    layer: str | None = None,
) -> bool:
    local_name = _svg_local_name(element.tag)
    if local_name in {"metadata", "defs", "clipPath", "mask", "title", "desc"}:
        return True
    attrs = _merged_attrs(inherited, element)
    next_inherited = _next_inherited_attrs(inherited, element)
    if _is_footprint_container(element):
        for child in list(element):
            if not _apply_a0_theme(child, styles, tokens, next_inherited, layer=layer):
                element.remove(child)
        return len(element) > 0
    category = _svg_category(attrs)
    style_key = _a0_theme_style_key(attrs, category, layer=layer)
    if style_key is not None and not _style_enabled(styles, style_key):
        return False
    _apply_a0_theme_to_element(element, attrs, category, styles, layer=layer)
    had_children = len(element) > 0
    for child in list(element):
        if not _apply_a0_theme(child, styles, tokens, next_inherited, layer=layer):
            element.remove(child)
    return not (local_name == "g" and had_children and len(element) == 0)


def _apply_a0_theme_to_element(
    element: ET.Element,
    attrs: dict[str, str],
    category: str,
    styles: dict[str, dict[str, object]],
    *,
    layer: str | None = None,
) -> None:
    if _is_mask_layer(attrs, layer):
        return
    if category == "hole":
        _apply_hole_theme(element, attrs, styles)
        return
    color_style = _a0_theme_color_style(attrs, category, layer=layer)
    if color_style is not None:
        _set_svg_element_color(element, _style_color(styles, color_style, "#000000"))
        _apply_svg_element_opacity(element, styles, color_style)
    elif _is_copper_artwork(attrs, layer=layer):
        # Board text and graphics are copper too; keep their authored paint geometry.
        _set_authored_svg_paint(element, _style_color(styles, "copper_traces", "#000000"))
        _apply_svg_element_opacity(element, styles, "copper_traces")


def _multiply_opacity_attr(element: ET.Element, attr: str, factor: float) -> None:
    existing = element.get(attr)
    if existing is not None:
        with contextlib.suppress(ValueError):
            factor = max(0.0, min(1.0, float(existing) * factor))
    element.set(attr, _fmt(factor))


def _apply_inline_style_opacity(style: str, factor: float) -> tuple[str, bool, bool]:
    parts: list[str] = []
    saw_fill_op = False
    saw_stroke_op = False
    fill_is_none = False
    stroke_is_none = False
    for item in style.split(";"):
        stripped = item.strip()
        if not stripped:
            continue
        name, sep, value = stripped.partition(":")
        if not sep:
            parts.append(stripped)
            continue
        key = name.strip().lower()
        raw = value.strip()
        if key == "fill" and raw.lower() == "none":
            fill_is_none = True
            parts.append(f"{name.strip()}:{raw}")
        elif key == "stroke" and raw.lower() == "none":
            stroke_is_none = True
            parts.append(f"{name.strip()}:{raw}")
        elif key == "fill-opacity":
            saw_fill_op = True
            cur = factor
            with contextlib.suppress(ValueError):
                cur = max(0.0, min(1.0, float(raw) * factor))
            parts.append(f"{name.strip()}:{_fmt(cur)}")
        elif key == "stroke-opacity":
            saw_stroke_op = True
            cur = factor
            with contextlib.suppress(ValueError):
                cur = max(0.0, min(1.0, float(raw) * factor))
            parts.append(f"{name.strip()}:{_fmt(cur)}")
        else:
            parts.append(f"{name.strip()}:{raw}")
    if not saw_fill_op and not fill_is_none and "fill:" in style.lower():
        parts.append(f"fill-opacity:{_fmt(factor)}")
    if not saw_stroke_op and not stroke_is_none and "stroke:" in style.lower():
        parts.append(f"stroke-opacity:{_fmt(factor)}")
    return "; ".join(parts), fill_is_none, stroke_is_none


def _apply_svg_element_opacity(
    element: ET.Element,
    styles: dict[str, dict[str, object]],
    style_name: str,
) -> None:
    if _svg_local_name(element.tag) not in _DRAWABLE_TAGS:
        return
    raw_opacity = styles.get(style_name, {}).get("opacity")
    if isinstance(raw_opacity, bool) or not isinstance(raw_opacity, int | float):
        return
    opacity = max(0.0, min(1.0, float(raw_opacity)))
    if opacity >= 1.0:
        return
    fill_none = (element.get("fill") or "").lower() == "none"
    stroke_none = (element.get("stroke") or "").lower() == "none"
    if style := element.get("style"):
        updated, style_fill_none, style_stroke_none = _apply_inline_style_opacity(style, opacity)
        element.set("style", updated)
        fill_none = fill_none or style_fill_none
        stroke_none = stroke_none or style_stroke_none
    if not fill_none and element.get("fill") is not None:
        _multiply_opacity_attr(element, "fill-opacity", opacity)
    if not stroke_none and element.get("stroke") is not None:
        _multiply_opacity_attr(element, "stroke-opacity", opacity)


def _is_copper_artwork(attrs: dict[str, str], *, layer: str | None = None) -> bool:
    if layer is not None:
        return layer.endswith(".Cu")
    if attr_layer := attrs.get("data-layer-name"):
        return attr_layer.endswith(".Cu")
    if role := attrs.get("data-layer-role"):
        return role == "copper"
    return any(layer_name.endswith(".Cu") for layer_name in _layer_values_from_attrs(attrs))


def _apply_hole_theme(
    element: ET.Element,
    attrs: dict[str, str],
    styles: dict[str, dict[str, object]],
) -> None:
    color = _hole_color(attrs, styles)
    style_name = "slots" if attrs.get("data-hole-kind", "") == "slot" else "drills"
    opacity = _style_float(styles, style_name, "opacity", 1.0)
    outline = _style_bool(styles, style_name, "outline", False)
    if outline and _svg_local_name(element.tag) in _DRAWABLE_TAGS:
        outline_width = _style_float(styles, style_name, "outline_width_mm", 0.1)
        element.set("fill", "none")
        element.set("stroke", color)
        element.set("stroke-width", _fmt(outline_width))
        element.set("stroke-opacity", _fmt(opacity))
        element.attrib.pop("fill-opacity", None)
        return
    _set_svg_element_color(element, color)
    if _svg_local_name(element.tag) in _DRAWABLE_TAGS:
        element.set("fill-opacity", _fmt(opacity))
        element.set("stroke-opacity", _fmt(opacity))


def _a0_theme_color_style(
    attrs: dict[str, str], category: str, *, layer: str | None = None
) -> str | None:
    if _is_mask_layer(attrs, layer):
        return None
    is_edge = (layer == _EDGE_CUTS_LAYER) if layer is not None else (category == "edge")
    if is_edge:
        return "board_outline"
    is_silk = layer.endswith(".SilkS") if layer is not None else _is_silk_category(attrs)
    if is_silk:
        if attrs.get("data-footprint-text-role") == "designator":
            return "silkscreen_designators"
        if _is_footprint_owned(attrs):
            return "silkscreen_component_graphics"
        return "silkscreen_board_graphics"
    is_copper = layer.endswith(".Cu") if layer is not None else _is_copper_artwork(attrs)
    if not is_copper:
        return None
    if category == "zone":
        return "copper_polygons"
    if category == "via":
        return "vias"
    if category == "track":
        return "copper_traces"
    if category == "pad":
        return _pad_style_name(attrs)
    return None


def _svg_category(attrs: dict[str, str]) -> str:
    for category, predicate in _SVG_CATEGORY_RULES:
        if predicate(attrs):
            return category
    return "other"


def _is_edge_category(attrs: dict[str, str]) -> bool:
    if layer := attrs.get("data-layer-name"):
        return layer == _EDGE_CUTS_LAYER
    if attrs.get("data-layer-role", "") == "board-outline":
        return True
    return _EDGE_CUTS_LAYER in attrs.get("data-layer-names", "")


def _is_zone_category(attrs: dict[str, str]) -> bool:
    return attrs.get("data-ref", "") == "zone_fill" or attrs.get("data-primitive", "") == "zone"


def _is_track_category(attrs: dict[str, str]) -> bool:
    return attrs.get("data-ref", "") in {"segment", "track_arc"} or attrs.get(
        "data-primitive", ""
    ) in {"track", "arc"}


def _is_via_category(attrs: dict[str, str]) -> bool:
    return attrs.get("data-ref", "") == "via" or attrs.get("data-primitive", "") == "via"


def _is_pad_category(attrs: dict[str, str]) -> bool:
    if attrs.get("data-primitive", "") in {"footprint-graphic", "footprint-text"}:
        return False
    return attrs.get("data-ref", "") in {"pad", "footprint"} or attrs.get(
        "data-primitive", ""
    ) == "pad"


def _is_silk_category(attrs: dict[str, str]) -> bool:
    if layer := attrs.get("data-layer-name"):
        return "SilkS" in layer
    return "SilkS" in attrs.get("data-layer-names", "")


def _is_hole_category(attrs: dict[str, str]) -> bool:
    return (
        attrs.get("data-ref", "") in {"drill_overlay", "pad_hole"}
        or attrs.get("data-primitive", "") in {"pad-hole", "via-hole"}
        or attrs.get("data-hole-render", "") in {"drill", "slot"}
    )


_SVG_CATEGORY_RULES = (
    ("hole", _is_hole_category),
    ("edge", _is_edge_category),
    ("zone", _is_zone_category),
    ("via", _is_via_category),
    ("track", _is_track_category),
    ("pad", _is_pad_category),
    ("silk", _is_silk_category),
)


def _hole_color(attrs: dict[str, str], styles: dict[str, dict[str, object]]) -> str:
    style_name = "slots" if attrs.get("data-hole-kind", "") == "slot" else "drills"
    style = styles.get(style_name, {})
    plated = attrs.get("data-hole-plating", "") != "non_plated"
    key = "plated_color" if plated else "non_plated_color"
    return str(style.get(key) or ("#90EE90" if plated else "#ADD8E6"))


def _pad_style_name(attrs: dict[str, str]) -> str:
    return (
        "smd_pads"
        if attrs.get("data-pad-type", "") in {"smd", "connect"}
        else "through_hole_pads"
    )


def _has_defs(root: ET.Element) -> bool:
    return any(_svg_local_name(child.tag) == "defs" for child in root)


def _drawn_mark(root: ET.Element) -> tuple[int, bool]:
    return len(root), _has_defs(root)


def _sort_drawn_since(root: ET.Element, mark: tuple[int, bool]) -> list[ET.Element]:
    """Put a token's items, appended since ``mark``, in KiCad's plot order; return them.

    A token appends its items; it may also have added the root's ``<defs>``.
    """
    count, had_defs = mark
    added = len(root) - count - (0 if had_defs or not _has_defs(root) else 1)
    if added <= 0:
        return []
    tail = list(root)[len(root) - added :]
    if added > 1:
        tail = _plot_order(tail)
        root[len(root) - added :] = tail
    return tail


def _unique_ids(elements: list[ET.Element], ids: set[str | None], token: str) -> None:
    """Prefix a token's ids with ``<token>-`` when any repeats an id already in the view.

    References inside the token follow (``_namespace_ids``); a token with no
    repeat keeps its ids, so a single-layer output is unchanged.
    """
    own = [node.get("id") for element in elements for node in element.iter() if node.get("id")]
    if any(ident in ids for ident in own):
        prefix = f"{token}-"
        _namespace_ids(elements, prefix)
        own = [prefix + str(ident) for ident in own]
    ids.update(own)


def _suffix_repeated_ids(root: ET.Element) -> list[str]:
    """Rename each later element that repeats an id ``<id>-2``, ``<id>-3``, ... in document order.

    A suffix already used by another id is skipped. A reference (``#id`` or
    ``url(#id)``) takes the name of the last element with that id before it in
    document order; one before them all keeps the first. Returns the repeated
    ids, one entry per renamed element.
    """
    nodes = list(root.iter())
    idents = [ident for node in nodes if (ident := node.get("id"))]
    if len(idents) == len(set(idents)):
        return []
    taken = set(idents)
    current: dict[str, str] = {}
    suffix: dict[str, int] = {}
    repeated: list[str] = []

    def rename(match: re.Match[str]) -> str:
        return "url(#" + current.get(match[1], match[1]) + ")"

    for node in nodes:
        for name, value in list(node.attrib.items()):
            if name == "id":
                continue
            if value.startswith("#") and value[1:] in current:
                node.set(name, "#" + current[value[1:]])
            elif "url(#" in value:
                node.set(name, re.sub(r"url\(#([^)]*)\)", rename, value))
        ident = node.get("id")
        if not ident:
            continue
        if ident not in current:
            current[ident] = ident
            continue
        number = suffix.get(ident, 1) + 1
        while f"{ident}-{number}" in taken:
            number += 1
        suffix[ident] = number
        renamed = f"{ident}-{number}"
        taken.add(renamed)
        node.set("id", renamed)
        current[ident] = renamed
        repeated.append(ident)
    return repeated


def _plot_order(elements: list[ET.Element]) -> list[ET.Element]:
    """One token's items in KiCad's plot order (tracks, zones, vias, other, pads, holes)."""
    order = {
        "track": 10,
        "zone": 20,
        "via": 25,
        "other": 30,
        "edge": 30,
        "pad": 40,
        "hole": 50,
        "pin1": 60,
        "defs": 0,
        "metadata": 1,
    }

    def key(item: tuple[int, ET.Element]) -> tuple[int, int]:
        index, element = item
        local_name = _svg_local_name(element.tag)
        if local_name in {"defs", "metadata"}:
            return (order[local_name], index)
        if element.get("data-layer-token", "") in _HOLE_TOKENS:
            return (order["hole"], index)
        if element.get("data-layer-token", "") in _PIN1_TOKENS:
            return (order["pin1"], index)
        attrs = {name: value for name, value in element.attrib.items() if name.startswith("data-")}
        return (order.get(_svg_category(attrs), order["other"]), index)

    return [element for _index, element in sorted(enumerate(elements), key=key)]


def _footprint_designator(footprint: object) -> str:
    get_property = getattr(footprint, "get_property_value", None)
    return str(get_property("Reference", "") if callable(get_property) else "")


def _footprint_is_side(footprint: object, side: str, *, config: _PcbSvgConfig) -> bool:
    designator = _footprint_designator(footprint)
    override = config.component(designator)
    if override and override.side:
        return override.side == side
    layer = str(getattr(footprint, "layer", "") or "")
    return (side == "bottom" and layer.startswith("B.")) or (
        side == "top" and not layer.startswith("B.")
    )


def _excluded_pin1_designator(
    designator: str,
    pin1_config: _PcbSvgPin1Config,
) -> bool:
    selectors = [
        *pin1_config.exclude_designators,
        *pin1_config.exclude_designator_prefixes,
    ]
    # A listed designator also excludes exactly that part, in any case.
    return any(
        selector_matches(designator, selector)
        or designator.strip().upper() == selector.strip().upper()
        for selector in selectors
    )


def _select_pin1_pad(
    footprint: object,
    *,
    pads: list[object],
    override_pin: str | None,
) -> object | None:
    if not pads:
        return None
    if override_pin:
        selected = _pad_by_name(pads, override_pin)
        if selected is not None:
            return selected
    selected = _pad_by_candidates(pads, ("1", "A1"))
    if selected is not None:
        return selected
    grid_pad = _grid_pin1_pad(pads)
    if grid_pad is not None:
        return grid_pad
    return pads[0]


def _pad_by_candidates(pads: list[object], candidates: tuple[str, ...]) -> object | None:
    for candidate in candidates:
        selected = _pad_by_name(pads, candidate)
        if selected is not None:
            return selected
    return None


def _grid_pin1_pad(pads: list[object]) -> object | None:
    grid_pads = [
        (match.group(1).upper(), int(match.group(2)), pad)
        for pad in pads
        if (match := _GRID_PAD_RE.match(str(getattr(pad, "number", "") or "")))
    ]
    if not grid_pads:
        return None
    return sorted(grid_pads, key=lambda item: (item[1], item[0]))[0][2]


def _pad_by_name(pads: list[object], name: str) -> object | None:
    wanted = name.strip().upper()
    for pad in pads:
        if str(getattr(pad, "number", "") or "").strip().upper() == wanted:
            return pad
    return None


def _pad_board_position(footprint: object, pad: object) -> tuple[float, float]:
    x = float(getattr(pad, "at_x", 0.0) or 0.0)
    y = float(getattr(pad, "at_y", 0.0) or 0.0)
    angle = math.radians(-float(getattr(footprint, "at_angle", 0.0) or 0.0))
    cosine = math.cos(angle)
    sine = math.sin(angle)
    return (
        float(getattr(footprint, "at_x", 0.0) or 0.0) + x * cosine - y * sine,
        float(getattr(footprint, "at_y", 0.0) or 0.0) + x * sine + y * cosine,
    )


def _set_authored_svg_paint(element: ET.Element, color: str) -> None:
    """Recolor existing paint without adding a fill or stroke channel."""
    no_color = {"none", "transparent", "inherit", "initial", "unset", "revert", "revert-layer"}

    def recolor(value: str) -> str:
        paint, separator, priority = value.partition("!")
        if not paint.strip() or paint.strip().lower() in no_color:
            return value
        return color + (separator + priority if separator else "")

    for paint in ("fill", "stroke"):
        value = element.get(paint)
        if value is not None:
            element.set(paint, recolor(value))
    style = element.get("style")
    if style is not None:
        declarations = []
        for declaration in style.split(";"):
            name, separator, value = declaration.partition(":")
            if separator and name.strip().lower() in {"fill", "stroke"}:
                declaration = name + separator + recolor(value)
            declarations.append(declaration)
        element.set("style", ";".join(declarations))


def _set_svg_element_color(element: ET.Element, color: str) -> None:
    style = element.get("style")
    if style:
        element.set("style", _style_with_color(style, color))
    if _svg_local_name(element.tag) in _DRAWABLE_TAGS:
        fill = element.get("fill")
        if fill is not None and fill.lower() != "none":
            element.set("fill", color)
        stroke = element.get("stroke")
        if stroke is not None and stroke.lower() != "none":
            element.set("stroke", color)


def _style_with_color(style: str, color: str) -> str:
    parts: list[str] = []
    for item in style.split(";"):
        item = item.strip()
        if not item:
            continue
        name, sep, value = item.partition(":")
        if not sep:
            parts.append(item)
            continue
        key = name.strip().lower()
        raw_value = value.strip()
        if key in {"fill", "stroke"}:
            parts.append(f"{name.strip()}:{raw_value if raw_value.lower() == 'none' else color}")
        else:
            parts.append(f"{name.strip()}:{raw_value}")
    return "; ".join(parts)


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
    return float(value)


def _style_int(
    styles: dict[str, dict[str, object]],
    name: str,
    key: str,
    default: int,
) -> int:
    value = styles.get(name, {}).get(key, default)
    if not isinstance(value, int | float | str):
        raise ValueError(f"Invalid pcb-svg style value {name}.{key}")
    return int(value)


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


def _polygon_signed_area(points: list[tuple[float, float]]) -> float:
    if len(points) < 3:
        return 0.0
    return 0.5 * sum(
        points[index][0] * points[(index + 1) % len(points)][1]
        - points[(index + 1) % len(points)][0] * points[index][1]
        for index in range(len(points))
    )


def _polygon_centroid(points: list[tuple[float, float]]) -> tuple[float, float]:
    area = _polygon_signed_area(points)
    if abs(area) < 1.0e-12:
        x_values = [point[0] for point in points]
        y_values = [point[1] for point in points]
        return (sum(x_values) / len(x_values), sum(y_values) / len(y_values))
    factor = 1.0 / (6.0 * area)
    cx = 0.0
    cy = 0.0
    for index, point in enumerate(points):
        next_point = points[(index + 1) % len(points)]
        cross = point[0] * next_point[1] - next_point[0] * point[1]
        cx += (point[0] + next_point[0]) * cross
        cy += (point[1] + next_point[1]) * cross
    return (cx * factor, cy * factor)


def _point_in_polygon(point: tuple[float, float], polygon: list[tuple[float, float]]) -> bool:
    x, y = point
    inside = False
    j = len(polygon) - 1
    for i, pi in enumerate(polygon):
        pj = polygon[j]
        if ((pi[1] > y) != (pj[1] > y)) and (
            x < (pj[0] - pi[0]) * (y - pi[1]) / (pj[1] - pi[1]) + pi[0]
        ):
            inside = not inside
        j = i
    return inside


def _point_key(point: tuple[float, float]) -> tuple[int, int]:
    scale = 10**_POINT_PRECISION
    return (_quantize_point_coord(point[0], scale), _quantize_point_coord(point[1], scale))


def _quantize_point_coord(value: float, scale: int) -> int:
    scaled = value * scale
    if scaled >= 0.0:
        return math.floor(scaled + 0.5 + _POINT_KEY_EPSILON)
    return math.ceil(scaled - 0.5 - _POINT_KEY_EPSILON)


def _svg_tag(local_name: str) -> str:
    return f"{{{_SVG_NS}}}{local_name}"


def _svg_local_name(tag: str) -> str:
    return tag.rsplit("}", 1)[-1] if "}" in tag else tag


def _fmt(value: float) -> str:
    text = f"{float(value):.4f}".rstrip("0").rstrip(".")
    return text or "0"


def _svg_to_text(root: ET.Element) -> str:
    ET.indent(root, space="  ")
    return '<?xml version="1.0" encoding="UTF-8"?>\n' + ET.tostring(
        root,
        encoding="unicode",
        short_empty_elements=True,
    )


def _escaped(value: object) -> str:
    return html.escape(str(value), quote=True)
