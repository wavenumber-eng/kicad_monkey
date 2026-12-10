"""Board-derived virtual FabView layers available to Gerber, SVG, IPC-2581, and vdoc.

Supported canonical keys (17 layers, plus aliases ``POLARITY_TOP``/``BOTTOM``,
``PIN_1_TOP``/``BOTTOM``):
- ``CUTOUTS``: interior (or all) board cutouts with outline, vector hatching,
  and fitted ``"CUTOUT"`` label (also available as a profile overlay)
- ``PIN1_TOP``, ``PIN1_BOTTOM``: Pin 1 and polarity markers (dot, square, full
  pad, or fitted pin label with optional pure geometric knockout; diode A/K and
  polarized capacitor +/- pad labels)
- ``DIODES_TOP``, ``DIODES_BOTTOM``: graphical-only diode polarity glyphs
  (normal, LED, Schottky, Zener, TVS) with monochrome and shaded SVG modes
- ``CAPACITORS_TOP``, ``CAPACITORS_BOTTOM``: polarized and optional
  non-polarized capacitor symbols scaled into the clear inter-pad gap
- ``INDUCTORS_TOP``, ``INDUCTORS_BOTTOM``: 4-hump inductor coil symbols with
  polarity dot on polarized inductors
- ``RESISTORS_TOP``, ``RESISTORS_BOTTOM``: IEEE zig-zag and IEC box resistor
  symbols scaled into the clear inter-pad gap
- ``ASSEMBLY_OUTLINES_TOP``, ``ASSEMBLY_OUTLINES_BOTTOM``: Geometer STEP HLR +
  extruded body + single-pad shape / multi-pad bounding-box outlines + DNP crossout
- ``ASSEMBLY_DESIGNATORS_TOP``, ``ASSEMBLY_DESIGNATORS_BOTTOM``: fitted
  component designators inside component outlines
- ``PAD_LABELS_TOP``, ``PAD_LABELS_BOTTOM``: fitted pad designator labels
  (stroke or TrueType, with optional geometric knockout) inside pads
"""

from __future__ import annotations

from typing import TYPE_CHECKING

from ._bake import (
    DEFAULT_KICAD_VIRTUAL_LAYER_MAP,
    DEFAULT_VDOC_LAYER_PRESET,
    VDOC_LAYER_PRESETS,
    BakeLayerReport,
    BakeVirtualLayersOptions,
    BakeVirtualLayersReport,
    UserLayerCollision,
    bake_virtual_layers_to_pcb,
    clear_baked_virtual_layers,
    detect_user_layer_collisions,
    normalize_vdoc_preset,
    resolve_kicad_layer_map,
    resolve_vdoc_preset_layer_map,
)
from ._bake_footprint import (
    DEFAULT_FOOTPRINT_VIRTUAL_LAYERS,
    FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS,
    BakeFootprintVirtualLayersOptions,
    BakeFootprintVirtualLayersReport,
    bake_virtual_layers_to_footprint,
    canonical_footprint_virtual_layer_key,
    detect_footprint_layer_collisions,
)
from ._capacitors import (
    ResolvedCapacitor,
    build_capacitors_layer,
    resolve_capacitor_component,
)
from ._cutouts import (
    build_cutouts_layer,
    build_profile_with_cutout_callouts,
    fit_cutout_label_polygon,
    interior_cutouts,
)
from ._diodes import ResolvedDiode, build_diodes_layer, resolve_diode_component
from ._inductors import (
    ResolvedInductor,
    build_inductors_layer,
    resolve_inductor_component,
)
from ._pad_labels import build_pad_labels_layer
from ._params import detect_virtual_parameters
from ._pin1 import (
    build_pin1_layer,
    choose_pin1_pad_designator,
    emit_pad_label,
    fit_pad_label_geometry,
    grid_row_index,
    is_grid_pad_designator,
)
from ._resistors import (
    ResolvedResistor,
    build_resistors_layer,
    resolve_resistor_component,
)
from ._types import (
    DEFAULT_VIRTUAL_EXTENSIONS,
    VIRTUAL_LAYER_ALIASES,
    VIRTUAL_LAYER_KEYS,
    VIRTUAL_LAYER_SPECS,
    AssemblyDesignatorLayerOptions,
    AssemblyHlrCache,
    AssemblyOutlineDetail,
    AssemblyOutlineLayerOptions,
    AssemblyOutlineOverride,
    CapacitorLayerOptions,
    CapacitorOverride,
    CutoutLayerOptions,
    CutoutScope,
    DiodeColorMode,
    DiodeLayerOptions,
    DiodeOverride,
    DiodeType,
    GeometerProgressCallback,
    HlrProjectedArc,
    HlrProjectedGeometry,
    InductorLayerOptions,
    InductorOverride,
    PadLabelLayerOptions,
    PadLabelOrientation,
    Pin1LayerOptions,
    Pin1Override,
    Pin1Style,
    ResistorLayerOptions,
    ResistorOverride,
    ResistorStyle,
    VirtualBasicVisibilityMode,
    VirtualColorMode,
    VirtualDnpMode,
    VirtualFontMode,
    VirtualItemStyle,
    VirtualLayerOptions,
    VirtualLayerResult,
    VirtualLayerSpec,
    VirtualPolarityVisibilityMode,
    VirtualStrokeFont,
    VirtualVisibilityMode,
    canonical_virtual_layer_key,
    is_virtual_layer_key,
    virtual_layer_spec,
)
from ._visibility import (
    DEFAULT_EXCLUDED_COMPONENT_KINDS,
    ComponentVisibilityOverride,
    ComponentVisibilityPolicy,
    VisibilityFeature,
    designator_prefix,
    lookup_designator_override,
    parse_assembly_outline_detail,
    resolve_assembly_outline_detail,
    resolve_component_visibility,
)

if TYPE_CHECKING:
    from kicad_monkey.fab.view.queries import FabView


def build_virtual_layer(
    view: FabView,
    key: str,
    options: VirtualLayerOptions | None = None,
) -> VirtualLayerResult:
    """Compute one on-demand virtual layer for ``view`` (resolving aliases)."""
    spec = virtual_layer_spec(key)
    opts = options if options is not None else VirtualLayerOptions()
    if spec.key == "CUTOUTS":
        return build_cutouts_layer(view, opts)
    if spec.key == "PIN1_TOP":
        return build_pin1_layer(view, "top", opts)
    if spec.key == "PIN1_BOTTOM":
        return build_pin1_layer(view, "bottom", opts)
    if spec.key == "DIODES_TOP":
        return build_diodes_layer(view, "top", opts)
    if spec.key == "DIODES_BOTTOM":
        return build_diodes_layer(view, "bottom", opts)
    if spec.key == "CAPACITORS_TOP":
        return build_capacitors_layer(view, "top", opts)
    if spec.key == "CAPACITORS_BOTTOM":
        return build_capacitors_layer(view, "bottom", opts)
    if spec.key == "INDUCTORS_TOP":
        return build_inductors_layer(view, "top", opts)
    if spec.key == "INDUCTORS_BOTTOM":
        return build_inductors_layer(view, "bottom", opts)
    if spec.key == "RESISTORS_TOP":
        return build_resistors_layer(view, "top", opts)
    if spec.key == "RESISTORS_BOTTOM":
        return build_resistors_layer(view, "bottom", opts)
    if spec.key == "PAD_LABELS_TOP":
        return build_pad_labels_layer(view, "top", opts)
    if spec.key == "PAD_LABELS_BOTTOM":
        return build_pad_labels_layer(view, "bottom", opts)
    if spec.key in (
        "ASSEMBLY_OUTLINES_TOP",
        "ASSEMBLY_OUTLINES_BOTTOM",
        "ASSEMBLY_DESIGNATORS_TOP",
        "ASSEMBLY_DESIGNATORS_BOTTOM",
    ):
        from ._assembly import build_assembly_virtual_layer

        return build_assembly_virtual_layer(view, spec.key, opts)
    raise ValueError(f"unsupported virtual layer key {key!r}")


__all__ = (
    "DEFAULT_EXCLUDED_COMPONENT_KINDS",
    "DEFAULT_FOOTPRINT_VIRTUAL_LAYERS",
    "DEFAULT_KICAD_VIRTUAL_LAYER_MAP",
    "DEFAULT_VDOC_LAYER_PRESET",
    "DEFAULT_VIRTUAL_EXTENSIONS",
    "FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS",
    "VDOC_LAYER_PRESETS",
    "VIRTUAL_LAYER_ALIASES",
    "VIRTUAL_LAYER_KEYS",
    "VIRTUAL_LAYER_SPECS",
    "AssemblyDesignatorLayerOptions",
    "AssemblyHlrCache",
    "AssemblyOutlineDetail",
    "AssemblyOutlineLayerOptions",
    "AssemblyOutlineOverride",
    "BakeFootprintVirtualLayersOptions",
    "BakeFootprintVirtualLayersReport",
    "BakeLayerReport",
    "BakeVirtualLayersOptions",
    "BakeVirtualLayersReport",
    "CapacitorLayerOptions",
    "CapacitorOverride",
    "ComponentVisibilityOverride",
    "ComponentVisibilityPolicy",
    "CutoutLayerOptions",
    "CutoutScope",
    "DiodeColorMode",
    "DiodeLayerOptions",
    "DiodeOverride",
    "DiodeType",
    "GeometerProgressCallback",
    "HlrProjectedArc",
    "HlrProjectedGeometry",
    "InductorLayerOptions",
    "InductorOverride",
    "PadLabelLayerOptions",
    "PadLabelOrientation",
    "Pin1LayerOptions",
    "Pin1Override",
    "Pin1Style",
    "ResistorLayerOptions",
    "ResistorOverride",
    "ResistorStyle",
    "ResolvedCapacitor",
    "ResolvedDiode",
    "ResolvedInductor",
    "ResolvedResistor",
    "UserLayerCollision",
    "VirtualBasicVisibilityMode",
    "VirtualColorMode",
    "VirtualDnpMode",
    "VirtualFontMode",
    "VirtualItemStyle",
    "VirtualLayerOptions",
    "VirtualLayerResult",
    "VirtualLayerSpec",
    "VirtualPolarityVisibilityMode",
    "VirtualStrokeFont",
    "VirtualVisibilityMode",
    "VisibilityFeature",
    "bake_virtual_layers_to_footprint",
    "bake_virtual_layers_to_pcb",
    "build_capacitors_layer",
    "build_cutouts_layer",
    "build_diodes_layer",
    "build_inductors_layer",
    "build_pad_labels_layer",
    "detect_virtual_parameters",
    "build_pin1_layer",
    "build_profile_with_cutout_callouts",
    "build_resistors_layer",
    "build_virtual_layer",
    "canonical_footprint_virtual_layer_key",
    "canonical_virtual_layer_key",
    "choose_pin1_pad_designator",
    "clear_baked_virtual_layers",
    "designator_prefix",
    "detect_footprint_layer_collisions",
    "detect_user_layer_collisions",
    "emit_pad_label",
    "fit_cutout_label_polygon",
    "fit_pad_label_geometry",
    "grid_row_index",
    "interior_cutouts",
    "is_grid_pad_designator",
    "is_virtual_layer_key",
    "lookup_designator_override",
    "normalize_vdoc_preset",
    "parse_assembly_outline_detail",
    "resolve_assembly_outline_detail",
    "resolve_capacitor_component",
    "resolve_component_visibility",
    "resolve_diode_component",
    "resolve_inductor_component",
    "resolve_kicad_layer_map",
    "resolve_resistor_component",
    "resolve_vdoc_preset_layer_map",
    "virtual_layer_spec",
)
