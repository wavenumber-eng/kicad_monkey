"""
KiCad Pad Element

One class per file.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

from .kicad_sexpr import QuotedString, SexpList
from .kicad_sexp_preserve import SexpReader, append_unclaimed, preserve_uuid, append_custom_properties, take_custom_properties
from .kicad_padstack import Padstack
from typing import TYPE_CHECKING

from .kicad_base import (
    FillType,
    PadType,
    PadShape,
    find_element,
    find_all_elements,
    get_value,
    get_at,
    unquote_string,
)
from .kicad_pcb_other import (
    DrillProps,
    NetRef,
    PostMachiningProps,
    ZoneLayerConnections,
)

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext
    from .kicad_pcb_routing import FrontBackOptBool


@dataclass
class PadCustomOptions:
    """Custom pad options block: (options (clearance ...) (anchor ...))."""

    clearance: Optional[str] = None
    anchor: Optional[str] = None
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> "PadCustomOptions":
        reader = SexpReader(sexp)
        clearance = reader.take_value("clearance")
        anchor = reader.take_value("anchor")
        return cls(
            clearance=unquote_string(clearance) if clearance is not None else None,
            anchor=unquote_string(anchor) if anchor is not None else None,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result: SexpList = ["options"]
        if self.clearance:
            result.append(["clearance", self.clearance])
        if self.anchor:
            result.append(["anchor", self.anchor])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class PadCustomPrimitive:
    """Custom pad primitive (currently modeled for gr_poly)."""

    primitive_type: str
    points: List[Tuple[float, float]] = field(default_factory=list)
    width: Optional[float] = None
    fill: Optional[FillType] = None
    _raw_sexp: Optional[list] = field(default=None, repr=False)
    # Source acquisition must not claim a complete polygon after dropping arcs
    # or unknown point records. Consumers use this public bounded source fact.
    unsupported_point_kinds: Tuple[str, ...] = ()
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> "PadCustomPrimitive":
        primitive_type = str(sexp[0]) if sexp else ""
        reader = SexpReader(sexp)
        points: List[Tuple[float, float]] = []
        width: Optional[float] = None
        fill: Optional[FillType] = None
        unsupported_point_kinds = []

        pts_elem = reader.take_last("pts")
        if pts_elem:
            for child in pts_elem[1:]:
                if isinstance(child, list) and len(child) == 3 and str(child[0]) == "xy":
                    points.append((float(child[1]), float(child[2])))
                else:
                    unsupported_point_kinds.append(str(child[0]) if isinstance(child, list) and child else "unknown")

        width_val = reader.take_value("width")
        if width_val is not None:
            width = float(width_val)

        fill_val = reader.take_value("fill")
        if fill_val is not None:
            fill_s = unquote_string(fill_val)
            if fill_s == "yes":
                fill = FillType.YES
            elif fill_s == "solid":
                fill = FillType.SOLID
            elif fill_s == "no":
                fill = FillType.NO

        return cls(
            primitive_type=primitive_type,
            points=points,
            width=width,
            fill=fill,
            _raw_sexp=sexp,
            unsupported_point_kinds=tuple(unsupported_point_kinds),
            _unknown_sexp=reader.remaining(),
        )

    @property
    def is_filled(self) -> bool:
        """Return True when primitive should be rendered as filled geometry."""
        return self.fill in (FillType.YES, FillType.SOLID)

    def to_sexp(self) -> list:
        # Keep unsupported primitive types verbatim for round-trip stability.
        if self.primitive_type != "gr_poly" or self.unsupported_point_kinds:
            return self._raw_sexp if self._raw_sexp is not None else [self.primitive_type]

        result: SexpList = [self.primitive_type]
        if self.points:
            result.append(["pts"] + [["xy", x, y] for x, y in self.points])
        if self.width is not None:
            result.append(["width", self.width])
        if self.fill is not None:
            result.append(["fill", self.fill.value])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class TeardropParameters:
    """Per-pad/per-via teardrop parameters block.

    Mirrors ``TEARDROP_PARAMETERS`` and ``PCB_IO_KICAD_SEXPR::formatTeardropParameters``
    (pcb_io_kicad_sexpr.cpp:781-799). Order of children on emit:
    best_length_ratio, max_length, best_width_ratio, max_width, curved_edges,
    filter_ratio, enabled, allow_two_segments, prefer_zone_connections, curve_points.
    """

    best_length_ratio: Optional[float] = None
    max_length: Optional[float] = None
    best_width_ratio: Optional[float] = None
    max_width: Optional[float] = None
    curved_edges: Optional[bool] = None
    filter_ratio: Optional[float] = None
    enabled: Optional[bool] = None
    allow_two_segments: Optional[bool] = None
    prefer_zone_connections: Optional[bool] = None
    curve_points: Optional[int] = field(default=None, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: Optional[list]) -> Optional["TeardropParameters"]:
        if sexp is None:
            return None

        reader = SexpReader(sexp)

        def _f(name: str) -> Optional[float]:
            v = reader.take_value(name)
            return float(v) if v is not None else None

        def _i(name: str) -> Optional[int]:
            v = reader.take_value(name)
            return int(v) if v is not None else None

        def _b(name: str) -> Optional[bool]:
            v = reader.take_value(name)
            if v is None:
                return None
            return unquote_string(v).lower() in ("yes", "true", "1")

        return cls(
            best_length_ratio=_f("best_length_ratio"),
            max_length=_f("max_length"),
            best_width_ratio=_f("best_width_ratio"),
            max_width=_f("max_width"),
            curved_edges=_b("curved_edges"),
            filter_ratio=_f("filter_ratio"),
            enabled=_b("enabled"),
            allow_two_segments=_b("allow_two_segments"),
            prefer_zone_connections=_b("prefer_zone_connections"),
            curve_points=_i("curve_points"),
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result: list = ["teardrops"]
        if self.best_length_ratio is not None:
            result.append(["best_length_ratio", self.best_length_ratio])
        if self.max_length is not None:
            result.append(["max_length", self.max_length])
        if self.best_width_ratio is not None:
            result.append(["best_width_ratio", self.best_width_ratio])
        if self.max_width is not None:
            result.append(["max_width", self.max_width])
        if self.curved_edges is not None:
            result.append(["curved_edges", "yes" if self.curved_edges else "no"])
        if self.curve_points is not None:
            result.append(["curve_points", self.curve_points])
        if self.filter_ratio is not None:
            result.append(["filter_ratio", self.filter_ratio])
        if self.enabled is not None:
            result.append(["enabled", "yes" if self.enabled else "no"])
        if self.allow_two_segments is not None:
            result.append(["allow_two_segments", "yes" if self.allow_two_segments else "no"])
        if self.prefer_zone_connections is not None:
            result.append(["prefer_zone_connections", "yes" if self.prefer_zone_connections else "no"])
        append_unclaimed(result, self._unknown_sexp)
        return result


def _optional_float_value(sexp: list, key: str, *, tolerant: bool = False) -> Optional[float]:
    elem = find_element(sexp, key)
    if not elem or len(elem) <= 1:
        return None
    try:
        return float(elem[1])
    except (TypeError, ValueError):
        if tolerant:
            return None
        raise


def _optional_int_value(sexp: list, key: str) -> Optional[int]:
    elem = find_element(sexp, key)
    return int(elem[1]) if elem and len(elem) > 1 else None


def _optional_presence_bool(sexp: list, key: str) -> Optional[bool]:
    elem = find_element(sexp, key)
    if elem is None:
        return None
    if len(elem) <= 1:
        return True
    return str(elem[1]).lower() in ("yes", "true", "1")


def _parse_pad_size(sexp: list) -> tuple[float, float]:
    size = find_element(sexp, 'size')
    return (
        float(size[1]) if size else 0.0,
        float(size[2]) if size else 0.0,
    )


def _parse_pad_drill_fields(drill_elem: Optional[list]) -> dict[str, Any]:
    fields: dict[str, Any] = {
        "drill": None,
        "drill_oval": False,
        "drill_width": None,
        "drill_height": None,
        "drill_offset_x": None,
        "drill_offset_y": None,
        "_drill_unknown": [],
    }
    if not drill_elem or len(drill_elem) <= 1:
        return fields

    if drill_elem[1] == 'oval':
        numeric_values: list[float] = []
        drill_unknown: list[Any] = []
        for item in drill_elem[2:]:
            if isinstance(item, list):
                if len(item) >= 3 and item[0] == "offset":
                    fields["drill_offset_x"] = float(item[1])
                    fields["drill_offset_y"] = float(item[2])
                else:
                    drill_unknown.append(item)
                continue
            try:
                numeric_values.append(float(item))
            except (ValueError, TypeError):
                drill_unknown.append(item)
        fields["drill_oval"] = True
        fields["drill_width"] = numeric_values[0] if numeric_values else None
        fields["drill_height"] = numeric_values[1] if len(numeric_values) > 1 else None
        fields["drill"] = fields["drill_width"]
        fields["_drill_unknown"] = drill_unknown
        return fields

    drill_unknown = []
    start_idx = 1
    try:
        if not isinstance(drill_elem[1], list):
            fields["drill"] = float(drill_elem[1])
            start_idx = 2
    except (ValueError, TypeError):
        pass
    # pcbnew reads the offset with or without a size: an SMD pad saved as
    # (drill (offset x y)) moves its copper by it (JumperlessV5r7 TP18/TP28).
    for item in drill_elem[start_idx:]:
        if isinstance(item, list) and len(item) >= 3 and item[0] == "offset":
            fields["drill_offset_x"] = float(item[1])
            fields["drill_offset_y"] = float(item[2])
        else:
            drill_unknown.append(item)
    fields["_drill_unknown"] = drill_unknown
    return fields


def _parse_pad_geometry_fields(sexp: list) -> dict[str, Any]:
    rect_delta_elem = find_element(sexp, "rect_delta")
    chamfer_elem = find_element(sexp, "chamfer")
    return {
        "die_length": _optional_float_value(sexp, "die_length"),
        "rect_delta_x": float(rect_delta_elem[1]) if rect_delta_elem and len(rect_delta_elem) > 2 else None,
        "rect_delta_y": float(rect_delta_elem[2]) if rect_delta_elem and len(rect_delta_elem) > 2 else None,
        "roundrect_rratio": _optional_float_value(sexp, "roundrect_rratio"),
        "chamfer_ratio": _optional_float_value(sexp, "chamfer_ratio"),
        "chamfer_corners": [unquote_string(corner) for corner in chamfer_elem[1:]]
        if chamfer_elem and len(chamfer_elem) > 1
        else [],
    }


def _parse_pad_clearance_fields(sexp: list) -> dict[str, Optional[float]]:
    return {
        "solder_mask_margin": _optional_float_value(sexp, "solder_mask_margin"),
        "solder_paste_margin": _optional_float_value(sexp, "solder_paste_margin"),
        "solder_paste_margin_ratio": _optional_float_value(sexp, "solder_paste_margin_ratio"),
        "clearance": _optional_float_value(sexp, "clearance", tolerant=True),
        "thermal_bridge_width": _optional_float_value(sexp, "thermal_bridge_width"),
        "thermal_bridge_angle": _optional_float_value(sexp, "thermal_bridge_angle"),
        "thermal_gap": _optional_float_value(sexp, "thermal_gap"),
    }


def _parse_pad_connection_fields(sexp: list) -> dict[str, Any]:
    return {
        "zone_connect": _optional_int_value(sexp, "zone_connect"),
        "remove_unused_layers": _optional_presence_bool(sexp, "remove_unused_layers"),
        "keep_end_layers": _optional_presence_bool(sexp, "keep_end_layers"),
    }


def _parse_pad_postprocessing_fields(sexp: list) -> dict[str, Any]:
    return {
        "backdrill": DrillProps.from_sexp(find_element(sexp, "backdrill")) or None,
        "tertiary_drill": DrillProps.from_sexp(find_element(sexp, "tertiary_drill")) or None,
        "front_post_machining": PostMachiningProps.from_sexp(
            find_element(sexp, "front_post_machining")
        ) or None,
        "back_post_machining": PostMachiningProps.from_sexp(
            find_element(sexp, "back_post_machining")
        ) or None,
    }


def _parse_pad_custom_fields(sexp: list) -> dict[str, Any]:
    custom_primitives: List[PadCustomPrimitive] = []
    primitives_elem = find_element(sexp, "primitives")
    if primitives_elem:
        for primitive_elem in primitives_elem[1:]:
            if isinstance(primitive_elem, list) and len(primitive_elem) > 0:
                custom_primitives.append(PadCustomPrimitive.from_sexp(primitive_elem))

    options_elem = find_element(sexp, "options")
    zone_layer_connections_elem = find_element(sexp, "zone_layer_connections")
    return {
        "zone_layer_connections": ZoneLayerConnections.from_sexp(zone_layer_connections_elem)
        if zone_layer_connections_elem is not None
        else None,
        "custom_options": PadCustomOptions.from_sexp(options_elem) if options_elem else None,
        "custom_primitives": custom_primitives,
    }


def _pad_drill_to_sexp(pad: "Pad") -> list | None:
    if pad.drill_oval and pad.drill_width is not None:
        drill_elem: list = ['drill', 'oval', pad.drill_width]
        if pad.drill_height is not None:
            drill_elem.append(pad.drill_height)
        if pad.drill_offset_x is not None and pad.drill_offset_y is not None:
            drill_elem.append(['offset', pad.drill_offset_x, pad.drill_offset_y])
        append_unclaimed(drill_elem, pad._drill_unknown)
        return drill_elem

    has_offset = pad.drill_offset_x is not None and pad.drill_offset_y is not None
    if pad.drill is None and not has_offset and not pad._drill_unknown:
        return None
    drill_elem = ['drill']
    if pad.drill is not None:
        drill_elem.append(pad.drill)
    if has_offset:
        drill_elem.append(['offset', pad.drill_offset_x, pad.drill_offset_y])
    append_unclaimed(drill_elem, pad._drill_unknown)
    return drill_elem


def _append_pad_optional_fields(result: list, pad: "Pad") -> None:
    for key, value in (
        ("pinfunction", QuotedString(pad.pinfunction) if pad.pinfunction is not None else None),
        ("pintype", QuotedString(pad.pintype) if pad.pintype is not None else None),
        ("die_length", pad.die_length),
        ("solder_mask_margin", pad.solder_mask_margin),
        ("solder_paste_margin", pad.solder_paste_margin),
        ("solder_paste_margin_ratio", pad.solder_paste_margin_ratio),
        ("clearance", pad.clearance),
        ("zone_connect", pad.zone_connect),
        ("thermal_bridge_width", pad.thermal_bridge_width),
        ("thermal_bridge_angle", pad.thermal_bridge_angle),
        ("thermal_gap", pad.thermal_gap),
    ):
        if value is not None:
            result.append([key, value])


def _append_pad_presence_bool(result: list, key: str, value: Optional[bool]) -> None:
    if value is None:
        return
    result.append([key] if value else [key, "no"])


def _append_pad_postprocessing(result: list, pad: "Pad") -> None:
    for obj, element_name in (
        (pad.backdrill, "backdrill"),
        (pad.tertiary_drill, "tertiary_drill"),
        (pad.front_post_machining, "front_post_machining"),
        (pad.back_post_machining, "back_post_machining"),
    ):
        if obj:
            result.append(obj.to_sexp(element_name))
    if pad.zone_layer_connections is not None:
        result.append(pad.zone_layer_connections.to_sexp())


def _append_pad_custom_shape(result: list, pad: "Pad") -> None:
    if pad.custom_options:
        result.append(pad.custom_options.to_sexp())

    if pad.custom_primitives:
        primitives_elem: SexpList = ["primitives"]
        for primitive in pad.custom_primitives:
            primitives_elem.append(primitive.to_sexp())
        result.append(primitives_elem)


@dataclass
class Pad:
    """Footprint pad."""
    number: str
    pad_type: PadType
    shape: PadShape
    at_x: float
    at_y: float
    at_angle: float = 0.0
    size_x: float = 0.0
    size_y: float = 0.0
    drill: Optional[float] = None
    drill_oval: bool = False
    drill_width: Optional[float] = None
    drill_height: Optional[float] = None
    drill_offset_x: Optional[float] = None
    drill_offset_y: Optional[float] = None
    layers: List[str] = field(default_factory=list)
    net: NetRef = field(default_factory=NetRef)
    uuid: Optional[str] = None
    pinfunction: Optional[str] = None
    pintype: Optional[str] = None
    die_length: Optional[float] = None
    rect_delta_x: Optional[float] = None
    rect_delta_y: Optional[float] = None
    roundrect_rratio: Optional[float] = None
    chamfer_ratio: Optional[float] = None
    chamfer_corners: List[str] = field(default_factory=list)
    solder_mask_margin: Optional[float] = None
    solder_paste_margin: Optional[float] = None
    solder_paste_margin_ratio: Optional[float] = None
    clearance: Optional[float] = None
    thermal_bridge_width: Optional[float] = None
    thermal_bridge_angle: Optional[float] = None
    thermal_gap: Optional[float] = None
    teardrops: Optional[TeardropParameters] = None
    zone_connect: Optional[int] = None
    remove_unused_layers: Optional[bool] = None
    keep_end_layers: Optional[bool] = None
    backdrill: Optional[DrillProps] = None
    tertiary_drill: Optional[DrillProps] = None
    front_post_machining: Optional[PostMachiningProps] = None
    back_post_machining: Optional[PostMachiningProps] = None
    zone_layer_connections: Optional[ZoneLayerConnections] = None
    custom_options: Optional[PadCustomOptions] = None
    custom_primitives: List[PadCustomPrimitive] = field(default_factory=list)
    padstack: Padstack | None = None
    pad_property: Optional[str] = field(default=None, kw_only=True)
    tenting: Optional["FrontBackOptBool"] = field(default=None, kw_only=True)
    _drill_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Pad':
        from .kicad_pcb_routing import FrontBackOptBool

        number = unquote_string(sexp[1])
        pad_type = PadType(sexp[2])
        shape = PadShape(sexp[3])
        reader = SexpReader(sexp, start_index=4)

        at_elem = reader.take_last('at')
        if at_elem:
            x = float(at_elem[1]) if len(at_elem) > 1 else 0.0
            y = float(at_elem[2]) if len(at_elem) > 2 else 0.0
            angle = float(at_elem[3]) if len(at_elem) > 3 else 0.0
        else:
            x, y, angle = 0.0, 0.0, 0.0

        size_elem = reader.take_last('size')
        size_x = float(size_elem[1]) if size_elem else 0.0
        size_y = float(size_elem[2]) if size_elem else 0.0

        layers_elem = reader.take_last('layers')
        layers = [unquote_string(layer) for layer in layers_elem[1:]] if layers_elem else []

        net_elem = reader.take_last('net')
        net = NetRef.from_pad_sexp(net_elem)

        uuid = preserve_uuid(reader.take_value('uuid'))
        raw_pinfunction = reader.take_value("pinfunction")
        raw_pintype = reader.take_value("pintype")
        pinfunction = unquote_string(raw_pinfunction) if raw_pinfunction is not None else None
        pintype = unquote_string(raw_pintype) if raw_pintype is not None else None

        raw_prop = reader.take_value("property")
        pad_property = unquote_string(raw_prop) if raw_prop is not None else None

        tenting_elem = reader.take_last("tenting")
        tenting = FrontBackOptBool.from_sexp(tenting_elem, preserve_none=True) if tenting_elem is not None else None

        teardrops_elem = reader.take_last("teardrops")
        teardrops = TeardropParameters.from_sexp(teardrops_elem)

        drill_elem = reader.take_last("drill")
        drill_fields = _parse_pad_drill_fields(drill_elem)

        # Claim all known helper-parsed tags on reader so only genuinely unknown
        # children (e.g., future KiCad 11 tokens) flow into `_unknown_sexp`.
        for tag in (
            "die_length", "rect_delta", "roundrect_rratio", "chamfer_ratio", "chamfer",
            "solder_mask_margin", "solder_paste_margin", "solder_paste_margin_ratio",
            "clearance", "thermal_bridge_width", "thermal_bridge_angle", "thermal_gap",
            "zone_connect", "remove_unused_layers", "keep_end_layers",
            "backdrill", "tertiary_drill", "front_post_machining", "back_post_machining",
            "zone_layer_connections", "options", "primitives",
        ):
            reader.take_all(tag)

        padstack_elem = reader.take_last("padstack")

        return cls(
            number=number, pad_type=pad_type, shape=shape,
            at_x=x, at_y=y, at_angle=angle,
            size_x=size_x, size_y=size_y,
            **drill_fields,
            layers=layers, net=net, uuid=uuid,
            pinfunction=pinfunction,
            pintype=pintype,
            pad_property=pad_property,
            tenting=tenting,
            **_parse_pad_geometry_fields(sexp),
            **_parse_pad_clearance_fields(sexp),
            teardrops=teardrops,
            **_parse_pad_connection_fields(sexp),
            **_parse_pad_postprocessing_fields(sexp),
            **_parse_pad_custom_fields(sexp),
            padstack=Padstack.from_sexp(padstack_elem) if padstack_elem is not None else None,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of this pad.."""
        from .kicad_geometry import BoundingBox, rotate_point

        half_w = self.size_x / 2
        half_h = self.size_y / 2

        if self.shape == PadShape.CIRCLE:
            # Circle uses width as diameter
            r = half_w
            return BoundingBox(
                min_x=self.at_x - r,
                min_y=self.at_y - r,
                max_x=self.at_x + r,
                max_y=self.at_y + r
            )
        elif self.shape == PadShape.OVAL:
            # For oval, use larger dimension as radius (conservative)
            r = max(half_w, half_h)
            return BoundingBox(
                min_x=self.at_x - r,
                min_y=self.at_y - r,
                max_x=self.at_x + r,
                max_y=self.at_y + r
            )
        elif self.shape == PadShape.CUSTOM and self.custom_primitives:
            bbox = BoundingBox()
            for primitive in self.custom_primitives:
                if primitive.primitive_type != "gr_poly" or not primitive.points:
                    continue
                hw = (primitive.width or 0.0) / 2.0
                for px, py in primitive.points:
                    if self.at_angle != 0:
                        px, py = rotate_point(px, py, -self.at_angle)
                    gx = px + self.at_x
                    gy = py + self.at_y
                    bbox.expand((gx - hw, gy - hw))
                    bbox.expand((gx + hw, gy + hw))
            if bbox.is_valid():
                return bbox
            return BoundingBox(
                min_x=self.at_x - half_w,
                min_y=self.at_y - half_h,
                max_x=self.at_x + half_w,
                max_y=self.at_y + half_h,
            )

        elif self.shape == PadShape.TRAPEZOID:
            bbox = BoundingBox()
            for x, y in self._to_trapezoid_polygon(self.at_x, self.at_y):
                bbox.expand((x, y))
            return bbox

        else:
            # Rectangle, RoundRect - compute rotated corners
            corners = [
                (-half_w, -half_h),
                (half_w, -half_h),
                (half_w, half_h),
                (-half_w, half_h),
            ]
            if self.at_angle != 0:
                corners = [rotate_point(x, y, -self.at_angle) for x, y in corners]

            bbox = BoundingBox()
            for x, y in corners:
                bbox.expand((x + self.at_x, y + self.at_y))
            return bbox

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> List[str]:
        """Render this pad to SVG elements.."""
        from .kicad_geometry import SvgRenderContext, rotate_point

        if ctx is None:
            ctx = SvgRenderContext()

        # Check layer visibility
        if ctx.layers is not None:
            visible = False
            for layer in ctx.layers:
                if self._on_layer(layer):
                    visible = True
                    break
            if not visible:
                return []

        # Apply context offset
        pad_x = self.at_x + ctx.offset_x
        pad_y = self.at_y + ctx.offset_y

        elements = []

        if self.shape == PadShape.CIRCLE:
            # Native SVG circle
            r = self.size_x / 2
            elements.append(
                f'<circle cx="{ctx.fmt(pad_x)}" cy="{ctx.fmt(pad_y)}" r="{ctx.fmt(r)}" '
                f'style="fill:{ctx.fill}; fill-opacity:1.0; stroke:none;" />'
            )

        elif self.shape == PadShape.OVAL:
            # Oval is rendered as thick stroked line
            start, end, width = self._to_oval_segment(pad_x, pad_y)
            elements.append(
                f'<path d="M{ctx.fmt(start[0])} {ctx.fmt(start[1])} '
                f'L{ctx.fmt(end[0])} {ctx.fmt(end[1])}" '
                f'style="fill:none; stroke:{ctx.stroke}; stroke-width:{ctx.fmt(width)}; '
                f'stroke-linecap:round; stroke-linejoin:round;" />'
            )

        elif self.shape == PadShape.CUSTOM and self.custom_primitives:
            for primitive in self.custom_primitives:
                if primitive.primitive_type != "gr_poly" or not primitive.points:
                    continue

                poly_points = []
                for x, y in primitive.points:
                    if self.at_angle != 0:
                        x, y = rotate_point(x, y, -self.at_angle)
                    poly_points.append((x + pad_x, y + pad_y))

                if not poly_points:
                    continue

                path_d = self._points_to_path(poly_points, ctx)
                if primitive.is_filled:
                    elements.append(
                        f'<path d="{path_d}" '
                        f'style="fill:{ctx.fill}; fill-opacity:1.0; stroke:none; fill-rule:evenodd;" />'
                    )
                else:
                    width = primitive.width if primitive.width and primitive.width > 0 else 0.01
                    elements.append(
                        f'<path d="{path_d}" '
                        f'style="fill:none; stroke:{ctx.stroke}; stroke-width:{ctx.fmt(width)}; '
                        f'stroke-linecap:round; stroke-linejoin:round;" />'
                    )

        elif self.shape == PadShape.ROUNDRECT:
            # Polygon with rounded corners
            points = self._to_roundrect_polygon(pad_x, pad_y, ctx.arc_error_mm)
            path_d = self._points_to_path(points, ctx)
            elements.append(
                f'<path d="{path_d}" '
                f'style="fill:{ctx.fill}; fill-opacity:1.0; stroke:none; fill-rule:evenodd;" />'
            )

        elif self.shape == PadShape.TRAPEZOID:
            points = self._to_trapezoid_polygon(pad_x, pad_y)
            path_d = self._points_to_path(points, ctx)
            elements.append(
                f'<path d="{path_d}" '
                f'style="fill:{ctx.fill}; fill-opacity:1.0; stroke:none; fill-rule:evenodd;" />'
            )

        else:
            # Default: rectangle
            points = self._to_rect_polygon(pad_x, pad_y)
            path_d = self._points_to_path(points, ctx)
            elements.append(
                f'<path d="{path_d}" '
                f'style="fill:{ctx.fill}; fill-opacity:1.0; stroke:none; fill-rule:evenodd;" />'
            )

        return elements

    def _on_layer(self, layer: str) -> bool:
        """Check if pad is on specified layer."""
        if layer in self.layers:
            return True
        if layer.endswith(".Cu") and "*.Cu" in self.layers:
            return True
        if layer.endswith(".Mask") and "*.Mask" in self.layers:
            return True
        if layer.endswith(".Paste") and "*.Paste" in self.layers:
            return True
        return False

    def _to_rect_polygon(self, cx: float, cy: float) -> List[Tuple[float, float]]:
        """Convert rectangle pad to polygon corners."""
        from .kicad_geometry import rotate_point

        half_w = self.size_x / 2
        half_h = self.size_y / 2

        # KiCad order: bottom-left, top-left, top-right, bottom-right (CCW)
        corners = [
            (-half_w, half_h),
            (-half_w, -half_h),
            (half_w, -half_h),
            (half_w, half_h),
        ]

        if self.at_angle != 0:
            corners = [rotate_point(x, y, -self.at_angle) for x, y in corners]

        return [(x + cx, y + cy) for x, y in corners]

    def _to_trapezoid_polygon(self, cx: float, cy: float) -> List[Tuple[float, float]]:
        """Convert trapezoid pad to polygon corners using KiCad's rect_delta math."""
        from .kicad_geometry import rotate_point

        half_w = self.size_x / 2
        half_h = self.size_y / 2
        delta_x = (self.rect_delta_x or 0.0) / 2
        delta_y = (self.rect_delta_y or 0.0) / 2

        corners = [
            (-half_w - delta_y, half_h + delta_x),
            (half_w + delta_y, half_h - delta_x),
            (half_w - delta_y, -half_h + delta_x),
            (-half_w + delta_y, -half_h - delta_x),
        ]

        if self.at_angle != 0:
            corners = [rotate_point(x, y, -self.at_angle) for x, y in corners]

        return [(x + cx, y + cy) for x, y in corners]

    def _to_oval_segment(self, cx: float, cy: float) -> Tuple[Tuple[float, float], Tuple[float, float], float]:
        """Convert oval pad to thick segment (start, end, width)."""
        from .kicad_geometry import rotate_point

        w = self.size_x
        h = self.size_y
        angle = self.at_angle

        if w > h:
            w, h = h, w
            angle = angle + 90

        delta = h - w
        a = (0, -delta / 2)
        b = (0, delta / 2)

        if angle != 0:
            a = rotate_point(a[0], a[1], -angle)
            b = rotate_point(b[0], b[1], -angle)

        return ((a[0] + cx, a[1] + cy), (b[0] + cx, b[1] + cy), w)

    def _to_roundrect_polygon(self, cx: float, cy: float, error_mm: float = 0.005) -> List[Tuple[float, float]]:
        """Convert roundrect pad to polygon with rounded corners."""
        from .kicad_geometry import rotate_point, get_arc_to_segment_count
        import math

        half_w = self.size_x / 2
        half_h = self.size_y / 2

        rratio = self.roundrect_rratio if self.roundrect_rratio is not None else 0.25
        r = min(self.size_x, self.size_y) * rratio

        # KiCad chamfered roundrects are commonly modeled as roundrect_rratio=0
        # plus chamfer_* fields. Render those as explicit chamfer polygons.
        chamfer_points = self._to_chamfered_rect_polygon(cx, cy)
        if chamfer_points is not None and r < 0.001:
            return chamfer_points

        if r < 0.001:
            return self._to_rect_polygon(cx, cy)

        # KiCad CornerListToPolygon enforces at least 16 segments for full-circle
        # arc approximation when building rounded corners.
        num_segs = max(16, get_arc_to_segment_count(r, error_mm, 360.0))
        ang_delta = 360.0 / num_segs
        end_angle = 90.0

        last_seg = end_angle
        while last_seg > ang_delta:
            last_seg -= ang_delta

        ang_pos_start = (ang_delta + last_seg) / 2 if abs(last_seg) >= 0.001 else ang_delta

        corners = []
        corner_centers = [
            (-half_w + r, -half_h + r),
            (half_w - r, -half_h + r),
            (half_w - r, half_h - r),
            (-half_w + r, half_h - r),
        ]
        arc_start_angles = [180, 270, 0, 90]

        for corner_idx in range(4):
            ccx, ccy = corner_centers[corner_idx]
            arc_start = arc_start_angles[corner_idx]

            angle_rad = math.radians(arc_start)
            corners.append((ccx + r * math.cos(angle_rad), ccy + r * math.sin(angle_rad)))

            ang_pos = ang_pos_start
            while ang_pos < end_angle - 0.001:
                angle_deg = arc_start + ang_pos
                angle_rad = math.radians(angle_deg)
                corners.append((ccx + r * math.cos(angle_rad), ccy + r * math.sin(angle_rad)))
                ang_pos += ang_delta

            angle_rad = math.radians(arc_start + end_angle)
            corners.append((ccx + r * math.cos(angle_rad), ccy + r * math.sin(angle_rad)))

        if self.at_angle != 0:
            corners = [rotate_point(x, y, -self.at_angle) for x, y in corners]

        return [(x + cx, y + cy) for x, y in corners]

    def _to_chamfered_rect_polygon(self, cx: float, cy: float) -> Optional[List[Tuple[float, float]]]:
        """Convert chamfered roundrect pad to polygon for rratio=0 shapes."""
        from .kicad_geometry import rotate_point

        if not self.chamfer_corners:
            return None

        chamfer_ratio = self.chamfer_ratio if self.chamfer_ratio is not None else 0.0
        if chamfer_ratio <= 0:
            return None

        half_w = self.size_x / 2
        half_h = self.size_y / 2
        shorter_side = min(self.size_x, self.size_y)
        chamfer = max(0.0, chamfer_ratio * shorter_side)

        corners = [
            {"x": -half_w, "y": -half_h},  # top-left
            {"x": half_w, "y": -half_h},   # top-right
            {"x": half_w, "y": half_h},    # bottom-right
            {"x": -half_w, "y": half_h},   # bottom-left
        ]

        chamfer_set = set(self.chamfer_corners)
        corner_names = ["top_left", "top_right", "bottom_right", "bottom_left"]
        sign = [0, 1, -1, 0, 0, -1, 1, 0]

        chamfer_count = sum(1 for name in corner_names if name in chamfer_set)
        pos = 0
        for cc, name in enumerate(corner_names):
            if name not in chamfer_set:
                pos += 1
                continue

            if chamfer == 0:
                pos += 1
                continue

            corners.insert(pos + 1, dict(corners[pos]))
            corners[pos]["x"] += sign[(2 * cc) & 7] * chamfer
            corners[pos]["y"] += sign[(2 * cc - 2) & 7] * chamfer
            corners[pos + 1]["x"] += sign[(2 * cc + 1) & 7] * chamfer
            corners[pos + 1]["y"] += sign[(2 * cc - 1) & 7] * chamfer
            pos += 2

        if chamfer_count > 1 and 2 * chamfer >= shorter_side:
            dedup: List[dict[str, float]] = []
            for pt in corners:
                if not dedup:
                    dedup.append(pt)
                    continue
                if abs(pt["x"] - dedup[-1]["x"]) > 1e-9 or abs(pt["y"] - dedup[-1]["y"]) > 1e-9:
                    dedup.append(pt)
            if len(dedup) > 1 and abs(dedup[0]["x"] - dedup[-1]["x"]) < 1e-9 and abs(dedup[0]["y"] - dedup[-1]["y"]) < 1e-9:
                dedup.pop()
            corners = dedup

        points = [(pt["x"], pt["y"]) for pt in corners]
        if self.at_angle != 0:
            points = [rotate_point(x, y, -self.at_angle) for x, y in points]
        return [(x + cx, y + cy) for x, y in points]

    def _points_to_path(self, points: List[Tuple[float, float]], ctx: 'SvgRenderContext') -> str:
        """Convert points to SVG path d attribute."""
        if not points:
            return ""
        path_d = f"M {ctx.fmt(points[0][0])},{ctx.fmt(points[0][1])}\n"
        for x, y in points[1:]:
            path_d += f"{ctx.fmt(x)},{ctx.fmt(y)}\n"
        path_d += "Z"
        return path_d

    def to_sexp(self) -> list:
        result = ['pad', QuotedString(self.number), self.pad_type.value, self.shape.value]

        at = ['at', self.at_x, self.at_y]
        if abs(float(self.at_angle or 0.0)) > 1e-9:
            at.append(self.at_angle)
        result.append(at)

        result.append(['size', self.size_x, self.size_y])

        if self.rect_delta_x is not None and self.rect_delta_y is not None:
            result.append(["rect_delta", self.rect_delta_x, self.rect_delta_y])
        if self.roundrect_rratio is not None:
            result.append(['roundrect_rratio', self.roundrect_rratio])
        if self.chamfer_ratio is not None:
            result.append(["chamfer_ratio", self.chamfer_ratio])
        if self.chamfer_corners:
            result.append(["chamfer"] + self.chamfer_corners)

        drill_elem = _pad_drill_to_sexp(self)
        if drill_elem is not None:
            result.append(drill_elem)

        result.append(['layers'] + [QuotedString(layer) for layer in self.layers])

        net_elem = self.net.to_pad_sexp()
        if net_elem:
            result.append(net_elem)

        if self.pad_property is not None:
            result.append(['property', self.pad_property])
        if self.tenting is not None:
            result.append(self.tenting.to_sexp('tenting'))

        # Order matches pcb_io_kicad_sexpr.cpp:1936-1973: clearance, zone_connect,
        # thermal_bridge_width, thermal_bridge_angle, thermal_gap.
        _append_pad_optional_fields(result, self)
        _append_pad_presence_bool(result, "remove_unused_layers", self.remove_unused_layers)
        _append_pad_presence_bool(result, "keep_end_layers", self.keep_end_layers)
        _append_pad_postprocessing(result, self)
        _append_pad_custom_shape(result, self)
        if self.padstack is not None:
            result.append(self.padstack.to_sexp())

        # Per pcb_io_kicad_sexpr.cpp:2104, (teardrops ...) is emitted after the
        # custom-shape primitives block (only when non-default).
        if self.teardrops is not None:
            result.append(self.teardrops.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        if self.uuid is not None:
            result.append(['uuid', QuotedString(self.uuid)])

        return result
