"""Sparse authored padstack rows and bounded effective source copper facts.

Equivalent to the native Monkey source resolver. No downstream CAD carriers,
land membership, geometry realization or board-side reflection lives here.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, TYPE_CHECKING

from .kicad_base import find_element, find_all_elements, get_value, unquote_string
from .kicad_sexp_preserve import SexpReader, append_unclaimed
from .kicad_sexpr import QuotedString

if TYPE_CHECKING:
    from .kicad_pad import Pad, PadCustomOptions, PadCustomPrimitive


def _optional_float(source, name):
    value = get_value(source, name)
    return None if value is None else float(value)


def _optional_point(source, name):
    value = find_element(source, name)
    if value is None:
        return None
    if len(value) != 3:
        raise ValueError(f"padstack {name} must have two coordinates")
    return float(value[1]), float(value[2])


@dataclass
class PadstackLayer:
    layer: str
    shape: str | None = None
    size: tuple[float, float] | None = None
    offset: tuple[float, float] | None = None
    rect_delta: tuple[float, float] | None = None
    roundrect_rratio: float | None = None
    chamfer_ratio: float | None = None
    chamfer_corners: list[str] = field(default_factory=list)
    clearance: float | None = None
    thermal_bridge_width: float | None = None
    thermal_bridge_angle: float | None = None
    thermal_gap: float | None = None
    zone_connect: int | None = None
    custom_options: PadCustomOptions | None = None
    custom_primitives: list[PadCustomPrimitive] = field(default_factory=list)
    _unknown_sexp: list[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, source):
        from .kicad_pad import _parse_pad_custom_fields

        reader = SexpReader(source, start_index=2)
        for tag in (
            "shape", "size", "offset", "rect_delta", "roundrect_rratio", "chamfer_ratio",
            "chamfer", "clearance", "thermal_bridge_width", "thermal_bridge_angle",
            "thermal_gap", "zone_connect", "options", "primitives",
        ):
            reader.take_all(tag)
        chamfer = find_element(source, "chamfer")
        zone = get_value(source, "zone_connect")
        custom = _parse_pad_custom_fields(source)
        return cls(
            layer=unquote_string(source[1]),
            shape=unquote_string(get_value(source, "shape")) or None,
            **{name: _optional_point(source, name) for name in ("size", "offset", "rect_delta")},
            **{name: _optional_float(source, name) for name in (
                "roundrect_rratio", "chamfer_ratio", "clearance", "thermal_bridge_width",
                "thermal_bridge_angle", "thermal_gap")},
            chamfer_corners=[str(value) for value in chamfer[1:]] if chamfer else [],
            zone_connect=int(zone) if zone is not None else None,
            custom_options=custom["custom_options"],
            custom_primitives=custom["custom_primitives"],
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self):
        result = ["layer", QuotedString(self.layer)]
        if self.shape is not None:
            result.append(["shape", self.shape])
        for name in ("size", "offset", "rect_delta"):
            value = getattr(self, name)
            if value is not None:
                result.append([name, *value])
        for name in ("roundrect_rratio", "chamfer_ratio", "clearance", "thermal_bridge_width",
                     "thermal_bridge_angle", "thermal_gap", "zone_connect"):
            value = getattr(self, name)
            if value is not None:
                result.append([name, value])
        if self.chamfer_corners:
            result.append(["chamfer", *self.chamfer_corners])
        if self.custom_options is not None:
            result.append(self.custom_options.to_sexp())
        if self.custom_primitives:
            result.append(["primitives", *[primitive.to_sexp() for primitive in self.custom_primitives]])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class Padstack:
    mode: str | None = None
    layers: list[PadstackLayer] = field(default_factory=list)
    _unknown_sexp: list[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, source):
        reader = SexpReader(source)
        mode_raw = reader.take_value("mode")
        layer_elems = reader.take_all("layer")
        return cls(
            mode=unquote_string(mode_raw) if mode_raw is not None else None,
            layers=[PadstackLayer.from_sexp(row) for row in layer_elems],
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self):
        result: list[Any] = ["padstack"]
        if self.mode is not None:
            result.append(["mode", self.mode])
        for row in self.layers:
            result.append(row.to_sexp())
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass(frozen=True)
class ResolvedPadCopperLayer:
    shape: str
    size: tuple[float, float]
    offset: tuple[float, float]
    rect_delta: tuple[float, float]
    roundrect_rratio: float
    chamfer_ratio: float
    chamfer_corners: list[str]
    anchor: str
    custom_options: PadCustomOptions | None
    custom_primitives: list[PadCustomPrimitive]
    clearance: float | None
    thermal_bridge_width: float | None
    thermal_bridge_angle: float
    thermal_gap: float | None
    zone_connect: int | None


def _copper_selector(layer):
    if layer in {"F.Cu", "B.Cu", "Inner"}:
        return True
    if layer.startswith("In") and layer.endswith(".Cu"):
        number = layer[2:-3]
        return number.isascii() and number.isdigit() and 1 <= int(number) <= 62
    return False


def resolve_pad_copper_layer(pad: Pad, layer: str) -> ResolvedPadCopperLayer:
    """Follow modern conventional KiCad lookup without inventing membership.

    Explicit front/duplicate rows and unsupported selectors need ordered source
    interpretation, as in native Monkey, and are refused rather than guessed.
    Row declarations remain sparse; an explicit non-front row starts empty,
    not as a copy of the root. Explicit zero stays distinct from absence.
    """
    if not _copper_selector(layer):
        raise ValueError("expected a concrete copper layer or Inner selector")
    stack = pad.padstack
    selected = None
    if stack is not None:
        if stack.mode not in {"custom", "front_inner_back"}:
            raise ValueError("unsupported or absent padstack mode")
        seen = set()
        for row in stack.layers:
            if row.layer in seen:
                raise ValueError("duplicate padstack rows require ordered source interpretation")
            seen.add(row.layer)
            if row.layer == "F.Cu":
                raise ValueError("explicit F.Cu padstack rows require ordered source interpretation")
            if not (row.layer in {"Inner", "B.Cu"} if stack.mode == "front_inner_back"
                    else row.layer != "Inner" and _copper_selector(row.layer)):
                raise ValueError("unsupported padstack row selector for this mode")
        if layer != "F.Cu":
            if stack.mode == "custom" and layer == "Inner":
                raise ValueError("custom padstacks require a concrete inner layer")
            selector = "Inner" if stack.mode == "front_inner_back" and layer != "B.Cu" else layer
            selected = next((row for row in stack.layers if row.layer == selector), None)
            if selected is None and stack.mode == "front_inner_back":
                selected = next((row for row in stack.layers if row.layer == "Inner"), None)
    if selected is None:
        anchor = getattr(pad.custom_options, "anchor", None) or "circle"
        shape = pad.shape.value
        return ResolvedPadCopperLayer(
            shape, (pad.size_x, pad.size_y), (pad.drill_offset_x or 0, pad.drill_offset_y or 0),
            (pad.rect_delta_x or 0, pad.rect_delta_y or 0),
            pad.roundrect_rratio if pad.roundrect_rratio is not None else 0.25,
            pad.chamfer_ratio if pad.chamfer_ratio is not None else 0.2,
            pad.chamfer_corners, anchor, pad.custom_options, pad.custom_primitives,
            pad.clearance, pad.thermal_bridge_width,
            pad.thermal_bridge_angle if pad.thermal_bridge_angle is not None else (
                45.0 if shape == "circle" or (shape == "custom" and anchor == "circle") else 90.0),
            pad.thermal_gap, pad.zone_connect if pad.zone_connect is not None else -1,
        )
    row = selected
    shape = row.shape or "circle"
    # Native/released reader semantics: row thermal angle tokens temporarily
    # write the front, then root parsing overwrites it. Non-front shape defaults
    # remain effective; the authored token is still retained above.
    angle = 90.0 if shape in {"oval", "rect", "roundrect"} or (row.chamfer_ratio or 0) > 0 or row.chamfer_corners else 45.0
    return ResolvedPadCopperLayer(
        shape, row.size if row.size is not None else (0, 0),
        row.offset if row.offset is not None else (0, 0),
        row.rect_delta if row.rect_delta is not None else (0, 0),
        row.roundrect_rratio if row.roundrect_rratio is not None else 0,
        row.chamfer_ratio if row.chamfer_ratio is not None else 0,
        row.chamfer_corners, getattr(row.custom_options, "anchor", None) or "rect",
        row.custom_options, row.custom_primitives, row.clearance, row.thermal_bridge_width,
        angle, row.thermal_gap, row.zone_connect,
    )
