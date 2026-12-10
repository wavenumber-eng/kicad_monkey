"""
KiCad PCB Other - Miscellaneous PCB elements

Layer, Net, Dimension, Image, Table, Group, TitleBlock, Stackup, etc.
"""

from __future__ import annotations

from dataclasses import dataclass, field
import math
from types import MappingProxyType
from typing import TYPE_CHECKING, Any, Dict, List, Mapping, Optional, Tuple

if TYPE_CHECKING:
    from .kicad_footprint import KiCadFootprint
    from .kicad_geometry import TextParams

from .kicad_sexpr import QuotedString, SexpList, _RoundTripFloat
from .kicad_sexp_preserve import (
    SexpReader,
    append_custom_properties,
    append_unclaimed,
    parse_uuid_field,
    take_custom_properties,
)
from .kicad_base import (
    FRONT_COPPER_LAYER,
    FRONT_SILKSCREEN_LAYER,
    LayerType,
    StackupItemType,
    EdgeConnectorConstraint,
    MIME_BASE64_LENGTH,
    find_element,
    find_all_elements,
    get_value,
    has_flag,
    unquote_string,
)
from .kicad_primitives import Stroke, Effects, RenderCache
from .kicad_pcb_gr_text import GrText
from .kicad_pcb_graphics import GrTextBox


def _parse_yes_no_bool(sexp: Optional[list], default: bool = False) -> bool:
    """Parse a KiCad yes/no bool element, tolerating absent values."""
    if not sexp:
        return default
    if len(sexp) == 1:
        return True
    return unquote_string(sexp[1]).lower() in ("yes", "true", "1")


@dataclass
class Layer:
    """Layer definition."""
    ordinal: int
    canonical_name: str
    layer_type: LayerType
    user_name: Optional[str] = None
    hidden: bool = False

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Layer':
        ordinal = int(sexp[0])
        canonical_name = unquote_string(sexp[1])
        layer_type = LayerType(sexp[2]) if len(sexp) > 2 else LayerType.USER
        extras = sexp[3:]
        hidden = False
        if extras and not isinstance(extras[-1], QuotedString) and str(extras[-1]) == "hide":
            hidden = True
            extras = extras[:-1]
        user_name = unquote_string(extras[0]) if extras else None
        return cls(
            ordinal=ordinal,
            canonical_name=canonical_name,
            layer_type=layer_type,
            user_name=user_name,
            hidden=hidden,
        )

    def to_sexp(self) -> list:
        result: SexpList = [self.ordinal, QuotedString(self.canonical_name), self.layer_type.value]
        if self.user_name:
            result.append(QuotedString(self.user_name))
        if self.hidden:
            result.append("hide")
        return result


@dataclass
class Net:
    """Net definition."""
    ordinal: int
    name: str

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Net':
        return cls(ordinal=int(sexp[1]), name=unquote_string(sexp[2]))

    def to_sexp(self) -> list:
        return ['net', self.ordinal, QuotedString(self.name)]


@dataclass(frozen=True)
class NetTable:
    """Immutable snapshot of a board net table for repeated lookup.

    Board models are mutable, so callers choose the snapshot lifetime and
    rebuild it after changing ``KiCadPcb.nets``. This keeps bulk resolution
    linear without hiding a potentially stale cache on the board.
    """

    name_by_ordinal: Mapping[int, str]
    ordinal_by_name: Mapping[str, int] = field(init=False)

    def __post_init__(self) -> None:
        """Detach, normalize, and freeze both lookup directions."""
        names = {
            int(ordinal): str(name or '')
            for ordinal, name in self.name_by_ordinal.items()
        }
        ordinals = {name: ordinal for ordinal, name in names.items() if name}
        object.__setattr__(self, 'name_by_ordinal', MappingProxyType(names))
        object.__setattr__(self, 'ordinal_by_name', MappingProxyType(ordinals))

    @classmethod
    def from_name_by_ordinal(cls, name_by_ordinal: Mapping[int, str]) -> 'NetTable':
        return cls(name_by_ordinal)

    def resolve(self, net_ref: Optional['NetRef']) -> 'NetRef':
        """Resolve a reference through this snapshot."""
        if net_ref is None:
            return NetRef()
        return net_ref.resolve_name(self.name_by_ordinal).resolve_ordinal(self.ordinal_by_name)

    def name_of(self, net_ref: Optional['NetRef']) -> str:
        """Return the resolved net name, or an empty string."""
        return str(self.resolve(net_ref).name or '')


@dataclass(frozen=True)
class NetRef:
    """Reference to a net as carried on KiCad board elements."""

    ordinal: Optional[int] = None
    name: str = ""

    @classmethod
    def from_pad_sexp(cls, net_elem: Optional[list]) -> 'NetRef':
        if not net_elem or len(net_elem) <= 1:
            return cls()
        if len(net_elem) > 2:
            return cls(ordinal=int(net_elem[1]), name=unquote_string(net_elem[2]))
        raw_value = net_elem[1]
        try:
            return cls(ordinal=int(raw_value))
        except (TypeError, ValueError):
            return cls(name=unquote_string(raw_value))

    @classmethod
    def from_raw_token(cls, raw_token: Any, explicit_name: str = "") -> 'NetRef':
        try:
            return cls(ordinal=int(raw_token), name=str(explicit_name or ""))
        except (TypeError, ValueError):
            name = str(explicit_name or "") or unquote_string(raw_token)
            return cls(name=name)

    def __bool__(self) -> bool:
        return self.ordinal is not None or bool(str(self.name or "").strip())

    def with_ordinal(self, ordinal: Optional[int]) -> 'NetRef':
        return NetRef(ordinal=ordinal, name=self.name)

    def with_name(self, name: str) -> 'NetRef':
        return NetRef(ordinal=self.ordinal, name=str(name or ""))

    def resolve_ordinal(self, ordinal_by_name: Mapping[str, int]) -> 'NetRef':
        if self.ordinal is not None or not self.name:
            return self
        ordinal = ordinal_by_name.get(self.name)
        if ordinal is None:
            return self
        return self.with_ordinal(int(ordinal))

    def resolve_name(self, name_by_ordinal: Mapping[int, str]) -> 'NetRef':
        if self.name or self.ordinal is None:
            return self
        name = name_by_ordinal.get(int(self.ordinal), "")
        if not name:
            return self
        return self.with_name(str(name))

    def to_pad_sexp(self) -> Optional[list]:
        if not self:
            return None
        if self.ordinal is not None and self.name:
            return ['net', int(self.ordinal), QuotedString(self.name)]
        if self.ordinal is not None:
            return ['net', int(self.ordinal)]
        return ['net', QuotedString(self.name)]

    def to_inline_net_sexp(self) -> Optional[list]:
        if not self:
            return None
        if self.ordinal is not None:
            return ['net', int(self.ordinal)]
        return ['net', QuotedString(self.name)]


@dataclass
class OutlineCarrier:
    """Board-outline carrier item exposed by the KiCad OOP model."""

    owner_kind: str
    owner_ref: str
    item: Any


@dataclass(frozen=True)
class DrillLayerSpan:
    """Layer span attached to backdrill / tertiary drill definitions."""

    start: str = ""
    end: str = ""

    @classmethod
    def from_layers_sexp(cls, layers_elem: Optional[list]) -> "DrillLayerSpan":
        if not layers_elem or len(layers_elem) < 3:
            return cls()
        return cls(
            start=unquote_string(layers_elem[1]),
            end=unquote_string(layers_elem[2]),
        )

    def __bool__(self) -> bool:
        return bool(self.start or self.end)

    def to_layers_sexp(self) -> Optional[list]:
        if not self:
            return None
        return ["layers", QuotedString(self.start), QuotedString(self.end)]


@dataclass(frozen=True)
class DrillProps:
    """Typed KiCad pad/via drill modifier."""

    size: Optional[float] = None
    layers: DrillLayerSpan = field(default_factory=DrillLayerSpan)
    _unknown_sexp: Tuple[Any, ...] = field(default=(), repr=False, compare=False, hash=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: Optional[list]) -> "DrillProps":
        if not sexp:
            return cls()

        reader = SexpReader(sexp, start_index=1)
        size_val = reader.take_value("size")
        size = float(size_val) if size_val is not None else None
        layers_elem = reader.take_last("layers")
        layers = DrillLayerSpan.from_layers_sexp(layers_elem) if layers_elem is not None else DrillLayerSpan()
        return cls(size=size, layers=layers, _unknown_sexp=reader.remaining_tuple())

    def __bool__(self) -> bool:
        return self.size is not None or bool(self.layers) or bool(self._unknown_sexp)

    def to_sexp(self, tag_name: str) -> Optional[list]:
        if not self:
            return None
        result: SexpList = [tag_name]
        if self.size is not None:
            result.append(["size", self.size])
        layers_elem = self.layers.to_layers_sexp()
        if layers_elem:
            result.append(layers_elem)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass(frozen=True)
class PostMachiningProps:
    """Typed KiCad pad/via post-machining definition."""

    mode: str = ""
    size: Optional[float] = None
    depth: Optional[float] = None
    angle: Optional[float] = None
    _unknown_sexp: Tuple[Any, ...] = field(default=(), repr=False, compare=False, hash=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: Optional[list]) -> "PostMachiningProps":
        if not sexp or len(sexp) < 2:
            return cls()

        mode = unquote_string(sexp[1])
        reader = SexpReader(sexp, start_index=2)
        size_val = reader.take_value("size")
        depth_val = reader.take_value("depth")
        angle_val = reader.take_value("angle")

        return cls(
            mode=mode,
            size=float(size_val) if size_val is not None else None,
            depth=float(depth_val) if depth_val is not None else None,
            angle=float(angle_val) if angle_val is not None else None,
            _unknown_sexp=reader.remaining_tuple(),
        )

    def __bool__(self) -> bool:
        return bool(self.mode) or bool(self._unknown_sexp)

    def to_sexp(self, tag_name: str) -> Optional[list]:
        if not self:
            return None
        result: SexpList = [tag_name, self.mode]
        if self.size is not None:
            result.append(["size", self.size])
        if self.depth is not None:
            result.append(["depth", self.depth])
        if self.angle is not None:
            result.append(["angle", self.angle])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass(frozen=True)
class ZoneLayerConnections:
    """Explicit flashed-layer override set for PTH pads / vias."""

    forced_layers: Tuple[str, ...] = ()

    @classmethod
    def from_sexp(cls, sexp: Optional[list]) -> "ZoneLayerConnections":
        if not sexp:
            return cls()
        return cls(
            forced_layers=tuple(unquote_string(token) for token in sexp[1:]),
        )

    def to_sexp(self) -> list:
        return ["zone_layer_connections"] + [QuotedString(layer) for layer in self.forced_layers]


@dataclass(frozen=True)
class PadNameGroup:
    """Typed footprint pad-group carrier used for KiCad net-tie/jumper metadata.

    ``raw_token`` preserves the original ``net_tie_pad_groups`` string verbatim
    (KiCad upstream stores the user-entered string as a single ``wxString`` and
    re-emits it without rejoining; see ``pcb_io_kicad_sexpr.cpp:1391-1396``).
    Different fixtures use different separators (``","`` vs ``", "``); we keep
    the original on round-trip.
    """

    pad_names: Tuple[str, ...] = ()
    raw_token: Optional[str] = None

    @classmethod
    def from_net_tie_token(cls, token: Any) -> "PadNameGroup":
        raw = unquote_string(token)
        pad_names = tuple(part.strip() for part in raw.split(",") if part.strip())
        if pad_names:
            return cls(pad_names=pad_names, raw_token=raw)
        raw = raw.strip()
        return cls(pad_names=(raw,), raw_token=raw) if raw else cls()

    @classmethod
    def from_jumper_group_sexp(cls, sexp: list) -> "PadNameGroup":
        return cls(
            pad_names=tuple(unquote_string(token) for token in sexp if token is not None),
        )

    def __bool__(self) -> bool:
        return bool(self.pad_names)

    def to_net_tie_token(self) -> QuotedString:
        if self.raw_token is not None:
            return QuotedString(self.raw_token)
        return QuotedString(", ".join(self.pad_names))

    def to_jumper_group_sexp(self) -> list:
        return [QuotedString(pad_name) for pad_name in self.pad_names]


@dataclass(frozen=True)
class BarcodeMargins:
    """Explicit barcode knockout margins."""

    x: float = 0.0
    y: float = 0.0

    @classmethod
    def from_sexp(cls, sexp: Optional[list]) -> "BarcodeMargins":
        if not sexp or len(sexp) < 3:
            return cls()
        return cls(x=float(sexp[1]), y=float(sexp[2]))

    def __bool__(self) -> bool:
        return not (self.x == 0.0 and self.y == 0.0)

    def to_sexp(self) -> Optional[list]:
        if not self:
            return None
        return ["margins", self.x, self.y]


@dataclass
class Barcode:
    """KiCad PCB or footprint barcode element."""

    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    layer: str = FRONT_SILKSCREEN_LAYER
    width: float = 0.0
    height: float = 0.0
    text: str = ""
    text_height: float = 1.0
    barcode_type: str = "code39"
    ecc_level: Optional[str] = None
    locked: bool = False
    show_text: bool = True
    knockout: bool = False
    margins: BarcodeMargins = field(default_factory=BarcodeMargins)
    uuid: Optional[str] = None
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> "Barcode":
        reader = SexpReader(sexp, start_index=1)
        at_elem = reader.take_last("at")
        size_elem = reader.take_last("size")
        locked_elem = reader.take_last("locked")
        hide_elem = reader.take_last("hide")
        knockout_elem = reader.take_last("knockout")
        margins_elem = reader.take_last("margins")
        layer = unquote_string(reader.take_value("layer", FRONT_SILKSCREEN_LAYER))
        text = unquote_string(reader.take_value("text", ""))
        text_height = float(reader.take_value("text_height", 1.0))
        barcode_type = str(reader.take_value("type", "code39"))
        ecc_raw = reader.take_value("ecc_level")
        ecc_level = unquote_string(ecc_raw) or None if ecc_raw is not None else None
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value("uuid"))
        custom_properties = take_custom_properties(reader)
        return cls(
            at_x=float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0,
            at_y=float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0,
            at_angle=float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0,
            layer=layer,
            width=float(size_elem[1]) if size_elem and len(size_elem) > 1 else 0.0,
            height=float(size_elem[2]) if size_elem and len(size_elem) > 2 else 0.0,
            text=text,
            text_height=text_height,
            barcode_type=barcode_type,
            ecc_level=ecc_level,
            locked=_parse_yes_no_bool(locked_elem, False),
            show_text=not _parse_yes_no_bool(hide_elem, False),
            knockout=_parse_yes_no_bool(knockout_elem, False),
            margins=BarcodeMargins.from_sexp(margins_elem),
            uuid=uuid or None,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result = [
            "barcode",
            ["locked", "yes" if self.locked else "no"],
            ["at", self.at_x, self.at_y, self.at_angle],
            ["layer", QuotedString(self.layer)],
            ["size", self.width, self.height],
            ["text", QuotedString(self.text)],
            ["text_height", self.text_height],
            ["type", self.barcode_type],
            ["hide", "yes" if not self.show_text else "no"],
            ["knockout", "yes" if self.knockout else "no"],
        ]
        if self.ecc_level:
            result.append(["ecc_level", self.ecc_level])
        margins_elem = self.margins.to_sexp()
        if margins_elem:
            result.append(margins_elem)
        if self.uuid or self._has_empty_uuid:
            result.append(["uuid", QuotedString(self.uuid or "")])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class BoardProperty:
    """
    Board-level custom property (key-value pair).

    These are user-defined metadata fields for the PCB.
    """
    key: str
    value: str

    @classmethod
    def from_sexp(cls, sexp: list) -> 'BoardProperty':
        key = unquote_string(sexp[1])
        value = unquote_string(sexp[2]) if len(sexp) > 2 else ""
        return cls(key=key, value=value)

    def to_sexp(self) -> list:
        return ['property', QuotedString(self.key), QuotedString(self.value)]


@dataclass(frozen=True)
class BoardVariant:
    """Board-level PCB variant registry entry."""

    name: str
    description: Optional[str] = None
    _unknown_sexp: Tuple[Any, ...] = field(default=(), repr=False, compare=False, hash=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> "BoardVariant":
        reader = SexpReader(sexp, start_index=1)
        name = unquote_string(reader.take_value("name", ""))
        desc_raw = reader.take_value("description")
        description = unquote_string(desc_raw) or None if desc_raw is not None else None
        return cls(
            name=name,
            description=description,
            _unknown_sexp=reader.remaining_tuple(),
        )

    def to_sexp(self) -> list:
        result = ["variant", ["name", QuotedString(self.name)]]
        if self.description:
            result.append(["description", QuotedString(self.description)])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass(frozen=True)
class FootprintVariantField:
    """Per-variant footprint field override."""

    name: str
    value: str
    _unknown_sexp: Tuple[Any, ...] = field(default=(), repr=False, compare=False, hash=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> "FootprintVariantField":
        reader = SexpReader(sexp, start_index=1)
        return cls(
            name=unquote_string(reader.take_value("name", "")),
            value=unquote_string(reader.take_value("value", "")),
            _unknown_sexp=reader.remaining_tuple(),
        )

    def to_sexp(self) -> list:
        result = [
            "field",
            ["name", QuotedString(self.name)],
            ["value", QuotedString(self.value)],
        ]
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class FootprintVariant:
    """Per-footprint variant override block introduced in KiCad 10."""

    name: str
    dnp: Optional[bool] = None
    exclude_from_bom: Optional[bool] = None
    exclude_from_pos_files: Optional[bool] = None
    fields: List[FootprintVariantField] = field(default_factory=list)
    exclude_from_sim: Optional[bool] = field(default=None, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> "FootprintVariant":
        reader = SexpReader(sexp, start_index=1)
        name = unquote_string(reader.take_value("name", ""))
        dnp_elem = reader.take_last("dnp")
        bom_elem = reader.take_last("exclude_from_bom")
        pos_elem = reader.take_last("exclude_from_pos_files")
        sim_elem = reader.take_last("exclude_from_sim")
        fields = [
            FootprintVariantField.from_sexp(field_elem)
            for field_elem in reader.take_all("field")
        ]
        return cls(
            name=name,
            dnp=_parse_yes_no_bool(dnp_elem, False) if dnp_elem is not None else None,
            exclude_from_bom=_parse_yes_no_bool(bom_elem, False) if bom_elem is not None else None,
            exclude_from_pos_files=_parse_yes_no_bool(pos_elem, False) if pos_elem is not None else None,
            exclude_from_sim=_parse_yes_no_bool(sim_elem, False) if sim_elem is not None else None,
            fields=fields,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result = ["variant", ["name", QuotedString(self.name)]]
        if self.dnp is not None:
            result.append(["dnp", "yes" if self.dnp else "no"])
        if self.exclude_from_bom is not None:
            result.append(
                ["exclude_from_bom", "yes" if self.exclude_from_bom else "no"]
            )
        if self.exclude_from_pos_files is not None:
            result.append(
                [
                    "exclude_from_pos_files",
                    "yes" if self.exclude_from_pos_files else "no",
                ]
            )
        if self.exclude_from_sim is not None:
            result.append(
                ["exclude_from_sim", "yes" if self.exclude_from_sim else "no"]
            )
        for field_override in self.fields:
            result.append(field_override.to_sexp())
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class NetChain:
    """KiCad v11 (20260512) board-level ``(net_chain ...)`` entry under ``(net_chains ...)``."""

    name: str
    members: List[str] = field(default_factory=list)
    terminal_pads: List[str] = field(default_factory=list)
    _member_ordinals: List[Optional[int]] = field(
        default_factory=list, repr=False, compare=False, kw_only=True
    )
    _unknown_sexp: List[Any] = field(
        default_factory=list, repr=False, compare=False, kw_only=True
    )
    _raw_sexp: Optional[list] = field(
        default=None, repr=False, compare=False, kw_only=True
    )

    @classmethod
    def _parse_net_entry(cls, elem: list) -> Optional[tuple[str, Optional[int]]]:
        if len(elem) < 2:
            return None
        first = elem[1]
        if isinstance(first, int):
            if len(elem) >= 3:
                return (unquote_string(elem[2]), first)
            return (str(first), first)
        if isinstance(first, str) and not isinstance(first, QuotedString):
            try:
                ordinal = int(first)
            except ValueError:
                return (first, None)
            if len(elem) >= 3:
                return (unquote_string(elem[2]), ordinal)
            return (first, ordinal)
        return (unquote_string(first), None)

    @classmethod
    def from_sexp(cls, sexp: list) -> "NetChain":
        reader = SexpReader(sexp, start_index=1)
        name = unquote_string(reader.take_value("name", ""))
        members: List[str] = []
        member_ordinals: List[Optional[int]] = []
        for members_elem in reader.take_all("members"):
            for entry in members_elem[1:]:
                if not isinstance(entry, list) or not entry:
                    continue
                if entry[0] == "net":
                    parsed = cls._parse_net_entry(entry)
                    if parsed is not None:
                        members.append(parsed[0])
                        member_ordinals.append(parsed[1])
                elif entry[0] == "member":
                    for sub in entry[1:]:
                        if isinstance(sub, list) and sub and sub[0] == "net":
                            parsed = cls._parse_net_entry(sub)
                            if parsed is not None:
                                members.append(parsed[0])
                                member_ordinals.append(parsed[1])
        terminal_pads: List[str] = []
        for tp in reader.take_all("terminal_pad"):
            if len(tp) >= 2:
                terminal_pads.append(unquote_string(tp[1]))
        return cls(
            name=name,
            members=members,
            terminal_pads=terminal_pads,
            _member_ordinals=member_ordinals,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def resolve_member_ordinals(self, net_name_by_id: dict[int, str]) -> None:
        if not self._member_ordinals:
            return
        for idx, ordinal in enumerate(self._member_ordinals):
            if ordinal is not None and idx < len(self.members):
                resolved = net_name_by_id.get(ordinal)
                if resolved:
                    self.members[idx] = resolved

    def to_sexp(self) -> list:
        result: list = ["net_chain", ["name", QuotedString(self.name)]]
        if self.members:
            members_elem: list = ["members"]
            for member in self.members:
                members_elem.append(["net", QuotedString(member)])
            result.append(members_elem)
        for pad_uuid in self.terminal_pads:
            result.append(["terminal_pad", QuotedString(pad_uuid)])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass(frozen=True)
class FootprintPlacement:
    """Schematic-placement metadata attached to a board footprint."""

    path: str = ""
    sheetname: str = ""
    sheetfile: str = ""

    @classmethod
    def from_footprint_sexp(cls, sexp: list) -> "FootprintPlacement":
        return cls(
            path=unquote_string(get_value(sexp, "path")),
            sheetname=unquote_string(get_value(sexp, "sheetname")),
            sheetfile=unquote_string(get_value(sexp, "sheetfile")),
        )

    def __bool__(self) -> bool:
        return bool(self.path or self.sheetname or self.sheetfile)

    def to_sexp_elements(self) -> List[list]:
        result: List[list] = []
        if self.path:
            result.append(["path", QuotedString(self.path)])
        if self.sheetname:
            result.append(["sheetname", QuotedString(self.sheetname)])
        if self.sheetfile:
            result.append(["sheetfile", QuotedString(self.sheetfile)])
        return result


@dataclass(frozen=True)
class ComponentClassRef:
    """Static component-class membership carried on a footprint."""

    name: str = ""

    @classmethod
    def from_sexp(cls, sexp: list) -> "ComponentClassRef":
        if len(sexp) < 2:
            return cls()
        return cls(name=unquote_string(sexp[1]))

    def __bool__(self) -> bool:
        return bool(self.name)

    def to_sexp(self) -> list:
        return ["class", QuotedString(self.name)]


@dataclass
class GeneratedProperty:
    """Opaque generated-item property preserved as a typed child record."""

    name: str = ""
    raw_sexp: list = field(default_factory=list)

    @classmethod
    def from_sexp(cls, sexp: list) -> "GeneratedProperty":
        return cls(name=str(sexp[0]) if sexp else "", raw_sexp=sexp)

    def to_sexp(self) -> list:
        return self.raw_sexp


@dataclass
class GeneratedObject:
    """Board-level generated object such as a tuning pattern."""

    uuid: Optional[str] = None
    generator_type: str = ""
    name: str = ""
    layer: str = ""
    locked: bool = False
    properties: List[GeneratedProperty] = field(default_factory=list)
    members: List[str] = field(default_factory=list)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_members: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_atoms: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> "GeneratedObject":
        reader = SexpReader(sexp, start_index=1)
        # KiCad 7.x used `(id <bare-uuid>)`, whereas KiCad 8/9/10+ uses
        # `(uuid "<quoted-uuid>")` as the first child of `(generated ...)`.
        # Accept both on parse and always emit canonical `(uuid "...")` first.
        uuid_raw = reader.take_value("uuid")
        id_raw = reader.take_value("id")
        uuid, has_empty_uuid = parse_uuid_field(
            uuid_raw if uuid_raw is not None else id_raw
        )
        generator_type = unquote_string(reader.take_value("type", ""))
        name = unquote_string(reader.take_value("name", ""))
        layer = unquote_string(reader.take_value("layer", ""))
        locked_present, locked_val, _ = reader.take_flag("locked")
        locked = bool(locked_val) if locked_present else False

        members_elem = reader.take_last("members")
        has_members = members_elem is not None
        members = [unquote_string(token) for token in members_elem[1:]] if members_elem else []
        custom_properties = take_custom_properties(reader)

        remaining = reader.remaining()
        properties = [
            GeneratedProperty.from_sexp(elem)
            for elem in remaining
            if isinstance(elem, list) and elem
        ]
        unknown_atoms = [elem for elem in remaining if type(elem) is str]

        return cls(
            uuid=uuid,
            generator_type=generator_type,
            name=name,
            layer=layer,
            locked=locked,
            properties=properties,
            members=members,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _has_members=has_members,
            _unknown_atoms=unknown_atoms,
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: SexpList = ["generated"]
        # KiCad's parser requires `(uuid ...)` to be the FIRST child of
        # `(generated ...)`. Always emit canonical KiCad 8/9/10+ quoted
        # `(uuid "...")` and quoted `(members "..." ...)` forms (matching Group).
        if self.uuid or self._has_empty_uuid:
            result.append(["uuid", QuotedString(self.uuid or "")])
        if self.generator_type:
            result.append(["type", self.generator_type])
        if self.name:
            result.append(["name", QuotedString(self.name)])
        if self.layer:
            result.append(["layer", QuotedString(self.layer)])
        if self.locked:
            result.append(["locked", "yes"])
        for prop in self.properties:
            result.append(prop.to_sexp())
        if self.members or self._has_members:
            result.append(["members"] + [QuotedString(m) for m in self.members])
        append_custom_properties(result, self.custom_properties)
        for atom in self._unknown_atoms:
            result.append(atom)
        return result


# -----------------------------------------------------------------------------
# Board Stackup Classes (KiCad 9.0)
# -----------------------------------------------------------------------------

@dataclass
class StackupLayerSubLayer:
    """Dielectric sublayer parameters for complex stackups."""
    thickness: float = 0.0
    thickness_locked: bool = False
    material: Optional[str] = None
    epsilon_r: Optional[float] = None
    loss_tangent: Optional[float] = None
    color: Optional[str] = None


@dataclass
class StackupLayer:
    """A single layer in the board stackup."""
    name: str = ""
    type_name: str = ""
    thickness: float = 0.0
    thickness_locked: bool = False
    material: Optional[str] = None
    epsilon_r: Optional[float] = None
    loss_tangent: Optional[float] = None
    color: Optional[str] = None
    sublayers: List[StackupLayerSubLayer] = field(default_factory=list)
    # Source declaration presence; preserve positional constructor compatibility.
    has_thickness: bool = False
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'StackupLayer':
        name = unquote_string(sexp[1])
        # KiCad splits multi-ply dielectrics with bare `addsublayer` tokens
        # inside `(layer ...)`; parse each group independently so sublayer
        # thicknesses do not clobber the primary ply and total thickness is preserved.
        groups: list[list] = [[]]
        for item in sexp[2:]:
            if isinstance(item, str) and not isinstance(item, QuotedString) and item == 'addsublayer':
                groups.append([])
            else:
                groups[-1].append(item)

        def _parse_group(items: list) -> tuple[str, Optional[str], Optional[str], Optional[float], Optional[float], float, bool, bool, list]:
            r = SexpReader(['layer', *items], start_index=1)
            tn = unquote_string(r.take_value('type', ''))
            col_raw = r.take_value('color')
            col = unquote_string(col_raw) if col_raw is not None else None
            mat_raw = r.take_value('material')
            mat = unquote_string(mat_raw) if mat_raw is not None else None
            eps = r.take_value('epsilon_r')
            lt = r.take_value('loss_tangent')
            th = 0.0
            th_locked = False
            th_elem = r.take_last('thickness')
            if th_elem is not None:
                if len(th_elem) < 2:
                    raise ValueError("Stackup thickness requires a finite numeric value")
                th = float(th_elem[1])
                if not math.isfinite(th):
                    raise ValueError("Stackup thickness requires a finite numeric value")
                th_locked = 'locked' in th_elem
            return (
                tn,
                col,
                mat,
                float(eps) if eps is not None else None,
                float(lt) if lt is not None else None,
                th,
                th_locked,
                th_elem is not None,
                r.remaining(),
            )

        type_name, color, material, epsilon_r, loss_tangent, thickness, thickness_locked, has_thickness, unknown = _parse_group(groups[0])
        sublayers: list[StackupLayerSubLayer] = []
        for sub_items in groups[1:]:
            _, s_col, s_mat, s_eps, s_lt, s_th, s_locked, _, _ = _parse_group(sub_items)
            sublayers.append(
                StackupLayerSubLayer(
                    thickness=s_th,
                    thickness_locked=s_locked,
                    material=s_mat,
                    epsilon_r=s_eps,
                    loss_tangent=s_lt,
                    color=s_col,
                )
            )

        return cls(
            name=name,
            type_name=type_name,
            thickness=thickness,
            thickness_locked=thickness_locked,
            material=material,
            epsilon_r=epsilon_r,
            loss_tangent=loss_tangent,
            color=color,
            sublayers=sublayers,
            has_thickness=has_thickness,
            _unknown_sexp=unknown,
        )

    def to_sexp(self) -> list:
        if not math.isfinite(self.thickness) or self.thickness < 0:
            raise ValueError("Stackup thickness must be finite and nonnegative")
        result: list = ['layer', QuotedString(self.name), ['type', QuotedString(self.type_name)]]

        if self.color:
            result.append(['color', QuotedString(self.color)])

        if self.has_thickness or self.thickness > 0:
            thickness_elem = ['thickness', self.thickness]
            if self.thickness_locked:
                thickness_elem.append('locked')
            result.append(thickness_elem)

        if self.material:
            result.append(['material', QuotedString(self.material)])

        if self.epsilon_r is not None:
            result.append(['epsilon_r', _RoundTripFloat(self.epsilon_r)])

        if self.loss_tangent is not None:
            result.append(['loss_tangent', _RoundTripFloat(self.loss_tangent)])

        for sub in self.sublayers:
            result.append('addsublayer')
            if sub.color:
                result.append(['color', QuotedString(sub.color)])
            if sub.thickness > 0:
                sub_th: list = ['thickness', sub.thickness]
                if sub.thickness_locked:
                    sub_th.append('locked')
                result.append(sub_th)
            if sub.material:
                result.append(['material', QuotedString(sub.material)])
            if sub.epsilon_r is not None:
                result.append(['epsilon_r', _RoundTripFloat(sub.epsilon_r)])
            if sub.loss_tangent is not None:
                result.append(['loss_tangent', _RoundTripFloat(sub.loss_tangent)])

        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_item_type(self) -> StackupItemType:
        tn = self.type_name.lower()
        if tn == 'copper':
            return StackupItemType.COPPER
        elif tn in ('core', 'prepreg'):
            return StackupItemType.DIELECTRIC
        elif 'solder mask' in tn or tn == 'soldermask':
            return StackupItemType.SOLDERMASK
        elif 'silk' in tn or tn == 'silkscreen':
            return StackupItemType.SILKSCREEN
        elif 'paste' in tn or tn == 'solderpaste':
            return StackupItemType.SOLDERPASTE
        return StackupItemType.UNDEFINED


@dataclass
class Stackup:
    """Complete board stackup definition."""
    layers: List[StackupLayer] = field(default_factory=list)
    copper_finish: Optional[str] = None
    dielectric_constraints: bool = False
    edge_connector: EdgeConnectorConstraint = EdgeConnectorConstraint.NONE
    edge_plating: bool = False
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Stackup':
        reader = SexpReader(sexp, start_index=1)
        layers = [StackupLayer.from_sexp(elem) for elem in reader.take_all('layer')]

        cf_raw = reader.take_value('copper_finish')
        copper_finish = unquote_string(cf_raw) if cf_raw is not None else None

        dielectric_constraints = False
        dc_elem = reader.take_last('dielectric_constraints')
        if dc_elem and len(dc_elem) > 1:
            dielectric_constraints = dc_elem[1] in ('yes', True)

        edge_connector = EdgeConnectorConstraint.NONE
        ec_elem = reader.take_last('edge_connector')
        if ec_elem and len(ec_elem) > 1:
            ec_val = unquote_string(ec_elem[1])
            if ec_val == 'bevelled':
                edge_connector = EdgeConnectorConstraint.BEVELLED
            elif ec_val == 'yes':
                edge_connector = EdgeConnectorConstraint.IN_USE

        edge_plating = False
        ep_elem = reader.take_last('edge_plating')
        if ep_elem and len(ep_elem) > 1:
            edge_plating = ep_elem[1] in ('yes', True)

        return cls(
            layers=layers,
            copper_finish=copper_finish,
            dielectric_constraints=dielectric_constraints,
            edge_connector=edge_connector,
            edge_plating=edge_plating,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result: SexpList = ['stackup']

        for layer in self.layers:
            result.append(layer.to_sexp())

        if self.copper_finish:
            result.append(['copper_finish', QuotedString(self.copper_finish)])

        result.append(['dielectric_constraints', 'yes' if self.dielectric_constraints else 'no'])

        if self.edge_connector != EdgeConnectorConstraint.NONE:
            result.append(['edge_connector', self.edge_connector.value])

        if self.edge_plating:
            result.append(['edge_plating', 'yes'])

        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_board_thickness(self) -> float:
        total = 0.0
        for layer in self.layers:
            item_type = layer.get_item_type()
            if item_type in (StackupItemType.COPPER, StackupItemType.DIELECTRIC,
                           StackupItemType.SOLDERMASK):
                total += layer.thickness
                for sub in layer.sublayers:
                    total += sub.thickness
        return total

    def get_copper_layers(self) -> List[StackupLayer]:
        return [layer for layer in self.layers if layer.get_item_type() == StackupItemType.COPPER]

    def get_dielectric_layers(self) -> List[StackupLayer]:
        return [layer for layer in self.layers if layer.get_item_type() == StackupItemType.DIELECTRIC]


# -----------------------------------------------------------------------------
# Dimension
# -----------------------------------------------------------------------------

def _dimension_flag(sexp: list, name: str) -> bool:
    """A dimension format or style flag, as KiCad 10.0.8 reads it.

    KiCad 8 writes a bare token and KiCad 10 writes ``(name yes)``; both go
    through ``parseMaybeAbsentBool( true )`` (pcbnew/pcb_io/kicad_sexpr/
    pcb_io_kicad_sexpr_parser.cpp:4843-4844 for ``suppress_zeroes``,
    :4918-4919 for ``keep_text_aligned``). Matches the Rust reader.
    """
    return has_flag(sexp, name) or _parse_yes_no_bool(find_element(sexp, name), False)


@dataclass
class DimensionFormat:
    """Format settings for dimension annotations."""
    prefix: str = ""
    suffix: str = ""
    units: int = 2
    units_format: int = 1
    precision: int = 4
    override_value: Optional[str] = None
    suppress_zeroes: bool = False
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'DimensionFormat':
        format_elem = find_element(sexp, 'format')
        if not format_elem:
            return cls()

        override_value = None
        for stanza in find_all_elements(sexp, 'format'):
            for declaration in find_all_elements(stanza, 'override_value'):
                if len(declaration) != 2 or isinstance(declaration[1], list):
                    raise ValueError("dimension override_value requires one scalar")
                override_value = unquote_string(declaration[1])

        reader = SexpReader(format_elem, start_index=1)
        prefix = unquote_string(reader.take_value('prefix', ''))
        suffix = unquote_string(reader.take_value('suffix', ''))
        units = int(reader.take_value('units', 2))
        units_format = int(reader.take_value('units_format', 1))
        precision = int(reader.take_value('precision', 4))
        reader.take_all('override_value')
        suppress_present, suppress_val, _ = reader.take_flag('suppress_zeroes')
        suppress_zeroes = bool(suppress_val) if suppress_present else False

        return cls(
            prefix=prefix,
            suffix=suffix,
            units=units,
            units_format=units_format,
            precision=precision,
            override_value=override_value,
            suppress_zeroes=suppress_zeroes,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result = ['format',
                  ['prefix', QuotedString(self.prefix)],
                  ['suffix', QuotedString(self.suffix)],
                  ['units', self.units],
                  ['units_format', self.units_format],
                  ['precision', self.precision]]
        if self.override_value is not None:
            result.append(['override_value', QuotedString(self.override_value)])
        if self.suppress_zeroes:
            result.append(['suppress_zeroes', 'yes'])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class DimensionStyle:
    """Style settings for dimension annotations."""
    thickness: float = 0.2
    arrow_length: float = 1.27
    text_position_mode: int = 0
    arrow_direction: str = "outward"
    extension_height: float = 0.58642
    extension_offset: float = 0.0
    keep_text_aligned: bool = True
    text_frame: Optional[int] = None
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'DimensionStyle':
        style_elem = find_element(sexp, 'style')
        if not style_elem:
            return cls()

        reader = SexpReader(style_elem, start_index=1)
        thickness = float(reader.take_value('thickness', 0.2))
        arrow_length = float(reader.take_value('arrow_length', 1.27))
        text_position_mode = int(reader.take_value('text_position_mode', 0))
        arrow_direction = str(reader.take_value('arrow_direction', 'outward'))
        extension_height = float(reader.take_value('extension_height', 0.58642))
        extension_offset = float(reader.take_value('extension_offset', 0.0))
        keep_present, keep_val, _ = reader.take_flag('keep_text_aligned')
        keep_text_aligned = bool(keep_val) if keep_present else False
        tf_val = reader.take_value('text_frame')
        text_frame = int(tf_val) if tf_val is not None else None

        return cls(
            thickness=thickness,
            arrow_length=arrow_length,
            text_position_mode=text_position_mode,
            arrow_direction=arrow_direction,
            extension_height=extension_height,
            extension_offset=extension_offset,
            keep_text_aligned=keep_text_aligned,
            text_frame=text_frame,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self, dimension_type: str = 'aligned') -> list:
        """Serialize style. Per ``PCB_IO_KICAD_SEXPR::format`` (pcbnew/pcb_io/
        kicad_sexpr/pcb_io_kicad_sexpr.cpp:947-981), the emitted child tokens
        depend on the dimension type:

        * ``arrow_direction`` — only for ``aligned``/``orthogonal``
          (parser asserts otherwise via ``case T_arrow_direction`` /
          dimension type checks).
        * ``extension_height`` — only for ``aligned``/``orthogonal``
          (``T_extension_height`` parser does ``dynamic_cast<PCB_DIM_ALIGNED*>``
          and ``wxCHECK_MSG(aligned, ...)`` — emitting it on a leader/radial/
          center dimension causes kicad-cli to refuse the file).
        * ``text_frame`` — only for ``leader``.
        * ``extension_offset`` — always emitted.
        """
        result: list = ['style',
                        ['thickness', self.thickness],
                        ['arrow_length', self.arrow_length],
                        ['text_position_mode', self.text_position_mode]]
        if dimension_type in ('aligned', 'orthogonal'):
            result.append(['arrow_direction', self.arrow_direction])
            result.append(['extension_height', self.extension_height])
        if dimension_type == 'leader' and self.text_frame is not None:
            result.append(['text_frame', self.text_frame])
        result.append(['extension_offset', self.extension_offset])
        if self.keep_text_aligned:
            result.append(['keep_text_aligned', 'yes'])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class Dimension:
    """Dimension annotation element."""
    dimension_type: str = "aligned"
    layer: str = "Cmts.User"
    uuid: Optional[str] = None
    locked: bool = False
    points: List[Tuple[float, float]] = field(default_factory=list)
    height: float = 0.0
    leader_length: Optional[float] = None
    orientation: Optional[int] = None
    format: DimensionFormat = field(default_factory=DimensionFormat)
    style: DimensionStyle = field(default_factory=DimensionStyle)
    gr_text: Optional[GrText] = None
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @staticmethod
    def _resize_vector(vector: Tuple[float, float], length: float) -> Tuple[float, float]:
        x, y = vector
        norm = math.hypot(x, y)
        if norm == 0.0:
            return (0.0, 0.0)
        scale = length / norm
        return (x * scale, y * scale)

    @staticmethod
    def _rotate_vector(vector: Tuple[float, float], angle: float) -> Tuple[float, float]:
        x, y = vector
        rad = math.radians(angle)
        sin_a = math.sin(rad)
        cos_a = math.cos(rad)
        return (y * sin_a + x * cos_a, y * cos_a - x * sin_a)

    @staticmethod
    def _vector_angle(vector: Tuple[float, float]) -> float:
        x, y = vector
        if x == 0.0 and y == 0.0:
            return 0.0
        return math.degrees(math.atan2(y, x))

    @staticmethod
    def _normalize_angle(angle: float) -> float:
        angle = angle % 360.0
        if math.isclose(angle, 360.0, abs_tol=1e-9):
            return 0.0
        return angle

    @staticmethod
    def _format_dimension_value(value_mm: float, fmt: DimensionFormat) -> str:
        units = fmt.units
        value = value_mm
        if units == 0:
            value = value_mm / 25.4
        elif units == 1:
            value = value_mm / 0.0254

        precision = int(fmt.precision)
        if precision >= 6:
            if units == 1:
                precision = max(0, precision - 7)
            elif units == 2:
                precision -= 5
            else:
                precision -= 4

        text = f"{value:.{max(0, precision)}f}"
        if fmt.suppress_zeroes:
            text = text.rstrip("0").rstrip(".")

        if fmt.override_value is not None:
            text = fmt.override_value

        unit_text = {0: " in", 1: " mils", 2: " mm", 3: " mm"}.get(units, " mm")
        if fmt.units_format == 1:
            text += unit_text
        elif fmt.units_format == 2:
            text += f" ({unit_text.lstrip()})"

        return f"{fmt.prefix}{text}{fmt.suffix}"

    def _aligned_crossbar(self) -> Optional[Tuple[Tuple[float, float], Tuple[float, float]]]:
        if self.dimension_type != "aligned" or len(self.points) < 2:
            return None

        start = self.points[0]
        end = self.points[1]
        dimension = (end[0] - start[0], end[1] - start[1])
        if self.height > 0.0:
            extension = (-dimension[1], dimension[0])
        else:
            extension = (dimension[1], -dimension[0])

        crossbar_distance = self._resize_vector(extension, abs(self.height))
        crossbar_start = (
            start[0] + crossbar_distance[0],
            start[1] + crossbar_distance[1],
        )
        crossbar_end = (
            end[0] + crossbar_distance[0],
            end[1] + crossbar_distance[1],
        )
        return crossbar_start, crossbar_end

    def _orthogonal_crossbar(self) -> Optional[Tuple[Tuple[float, float], Tuple[float, float]]]:
        if self.dimension_type != "orthogonal" or len(self.points) < 2:
            return None

        start = self.points[0]
        end = self.points[1]
        if self.effective_orientation() == 1:
            crossbar_start = (start[0] + self.height, start[1])
            crossbar_end = (crossbar_start[0], end[1])
        else:
            crossbar_start = (start[0], start[1] + self.height)
            crossbar_end = (end[0], crossbar_start[1])
        return crossbar_start, crossbar_end

    def _dimension_crossbar(self) -> Optional[Tuple[Tuple[float, float], Tuple[float, float]]]:
        if self.dimension_type == "orthogonal":
            return self._orthogonal_crossbar()
        return self._aligned_crossbar()

    def _radial_knee(self) -> Optional[Tuple[float, float]]:
        if self.dimension_type != "radial" or len(self.points) < 2:
            return None
        if self.leader_length is None:
            return None

        start = self.points[0]
        end = self.points[1]
        radial = (end[0] - start[0], end[1] - start[1])
        leader = self._resize_vector(radial, self.leader_length)
        return (end[0] + leader[0], end[1] + leader[1])

    def _radial_text_angle(self, text_object: GrText) -> Optional[float]:
        if not self.style.keep_text_aligned:
            return None

        knee = self._radial_knee()
        if knee is None:
            return None

        text_line = (text_object.at_x - knee[0], text_object.at_y - knee[1])
        angle = self._normalize_angle(360.0 - self._vector_angle(text_line))
        if angle > 90.0 and angle <= 270.0:
            angle -= 180.0
        return float(math.floor(angle + 0.5))

    def resolved_gr_text(self) -> Optional[GrText]:
        """Return a KiCad-updated dimension text object for cache generation."""

        if self.gr_text is None:
            return None

        text_object = self.gr_text
        text = self._format_dimension_value(self.measured_value_mm(), self.format)
        at_x = text_object.at_x
        at_y = text_object.at_y
        at_angle = text_object.at_angle

        crossbar = self._dimension_crossbar()
        if crossbar is not None:
            crossbar_start, crossbar_end = crossbar
            crossbar_center = (
                (crossbar_end[0] - crossbar_start[0]) / 2.0,
                (crossbar_end[1] - crossbar_start[1]) / 2.0,
            )

            if self.style.text_position_mode == 0:
                text_offset_distance = (
                    text_object.font.effective_thickness + text_object.font.size_y
                )
                if math.isclose(crossbar_center[0], 0.0, abs_tol=1e-12):
                    rotation = 90.0 * (-1.0 if crossbar_center[1] > 0.0 else 1.0)
                elif crossbar_center[0] < 0.0:
                    rotation = -90.0
                else:
                    rotation = 90.0

                offset = self._rotate_vector(crossbar_center, rotation)
                offset = self._resize_vector(offset, text_offset_distance)
                text_offset = (
                    crossbar_center[0] + offset[0],
                    crossbar_center[1] + offset[1],
                )
                at_x = crossbar_start[0] + text_offset[0]
                at_y = crossbar_start[1] + text_offset[1]
            elif self.style.text_position_mode == 1:
                at_x = crossbar_start[0] + crossbar_center[0]
                at_y = crossbar_start[1] + crossbar_center[1]

            if self.style.keep_text_aligned:
                at_angle = self._normalize_angle(360.0 - self._vector_angle(crossbar_center))
                if at_angle > 90.0 and at_angle <= 270.0:
                    at_angle -= 180.0
        elif self.dimension_type == "radial":
            radial_angle = self._radial_text_angle(text_object)
            if radial_angle is not None:
                at_angle = radial_angle

        return GrText(
            text=text,
            at_x=at_x,
            at_y=at_y,
            at_angle=at_angle,
            layer=text_object.layer or self.layer,
            knockout=text_object.knockout,
            uuid=text_object.uuid or self.uuid,
            effects=text_object.effects,
            render_cache=text_object.render_cache,
        )

    def measured_value_mm(self) -> float:
        if len(self.points) < 2:
            return 0.0
        start = self.points[0]
        end = self.points[1]
        if self.dimension_type in {"aligned", "orthogonal"}:
            measurement = self.resolved_measurement_mm()
            assert measurement is not None
            return measurement
        return math.hypot(end[0] - start[0], end[1] - start[1])

    def resolved_measurement_mm(self) -> float | None:
        """Return the source-owned portable measurement, absent for drawing marks."""
        from .kicad_dimension_source import resolved_dimension_measurement_mm

        return resolved_dimension_measurement_mm(self)

    def effective_orientation(self) -> int:
        """KiCad clamps the authored integer orientation to horizontal/vertical."""
        if self.orientation is not None and (
            isinstance(self.orientation, bool) or not isinstance(self.orientation, int)
        ):
            raise ValueError("source orthogonal dimension orientation must be an integer")
        return max(0, min(1, self.orientation or 0))

    def resolved_points_iu(self) -> tuple[tuple[int, int], ...]:
        """Resolve original witness points to the source's bounded integer grid."""
        from .kicad_dimension_source import resolved_dimension_points_iu

        return resolved_dimension_points_iu(self)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Dimension':
        reader = SexpReader(sexp, start_index=1)
        dimension_type = str(reader.take_value('type', 'aligned'))
        layer = unquote_string(reader.take_value('layer', 'Cmts.User'))
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        height = float(reader.take_value('height', 0.0))
        leader_length = reader.take_value('leader_length')
        orientation = None
        for declaration in reader.take_all('orientation'):
            if len(declaration) != 2 or isinstance(declaration[1], bool) or not isinstance(declaration[1], int):
                raise ValueError("dimension orientation requires one unquoted integer")
            orientation = declaration[1]

        points = []
        for pts_elem in reader.take_all('pts'):
            current_points = []
            for xy in find_all_elements(pts_elem, 'xy'):
                if len(xy) != 3 or any(
                    isinstance(value, bool) or not isinstance(value, (int, float))
                    or not math.isfinite(value) for value in xy[1:]
                ):
                    raise ValueError("dimension witness points require two finite unquoted numbers")
                current_points.append((float(xy[1]), float(xy[2])))
            if len(current_points) != 2 or len(pts_elem) != 3:
                raise ValueError("dimension requires two witness point rows")
            points = current_points

        reader.take_all('format')
        format_obj = DimensionFormat.from_sexp(sexp)
        reader.take_all('style')
        style_obj = DimensionStyle.from_sexp(sexp)

        # Parse the gr_text inside the dimension
        gr_text_elem = reader.take_last('gr_text')
        gr_text = GrText.from_sexp(gr_text_elem) if gr_text_elem else None
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False
        custom_properties = take_custom_properties(reader)

        return cls(
            dimension_type=dimension_type,
            layer=layer,
            uuid=uuid,
            locked=locked,
            points=points,
            height=height,
            leader_length=float(leader_length) if leader_length is not None else None,
            orientation=int(orientation) if orientation is not None else None,
            format=format_obj,
            style=style_obj,
            gr_text=gr_text,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        result = ['dimension', ['type', self.dimension_type]]
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['layer', QuotedString(self.layer)])
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])

        if self.points:
            pts = ['pts'] + [['xy', p[0], p[1]] for p in self.points]
            result.append(pts)

        if self.dimension_type in ('aligned', 'orthogonal'):
            result.append(['height', self.height])
        if self.leader_length is not None:
            result.append(['leader_length', self.leader_length])
        if self.orientation is not None:
            result.append(['orientation', self.orientation])
        if self.dimension_type != 'center':
            result.append(self.format.to_sexp())
        result.append(self.style.to_sexp(self.dimension_type))

        if self.gr_text:
            result.append(self.gr_text.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


# -----------------------------------------------------------------------------
# Image
# -----------------------------------------------------------------------------

@dataclass
class Image:
    """Embedded image element.

    Mirrors PCB_IO_KICAD_SEXPR::format(PCB_REFERENCE_IMAGE*) at
    pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr.cpp:1116. Emit order is
    (at), layer, [scale], [locked yes], data, uuid.
    """
    at_x: float = 0.0
    at_y: float = 0.0
    rotate: Optional[float] = None
    scale: float = 1.0
    opacity: Optional[float] = None
    layer: str = FRONT_SILKSCREEN_LAYER
    locked: bool = False
    data: str = ""  # Base64 encoded image data
    uuid: Optional[str] = None
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Image':
        reader = SexpReader(sexp, start_index=1)
        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0

        rot_val = reader.take_value('rotate', None)
        rotate = None if rot_val is None else float(rot_val)
        scale = float(reader.take_value('scale', 1.0))
        op_val = reader.take_value('opacity', None)
        opacity = None if op_val is None else float(op_val)
        layer = unquote_string(reader.take_value('layer', FRONT_SILKSCREEN_LAYER))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        # Data is stored as multiple quoted strings
        data_elem = reader.take_last('data')
        data = ""
        if data_elem:
            data = "".join(unquote_string(s) for s in data_elem[1:])

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        custom_properties = take_custom_properties(reader)

        return cls(
            at_x=at_x, at_y=at_y,
            rotate=rotate,
            scale=scale,
            opacity=opacity,
            layer=layer,
            locked=locked,
            data=data,
            uuid=uuid,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        result = ['image', ['at', self.at_x, self.at_y]]
        result.append(['layer', QuotedString(self.layer)])
        if self.rotate is not None and self.rotate != 0.0:
            result.append(['rotate', self.rotate])
        if self.scale != 1.0:
            result.append(['scale', self.scale])
        if self.opacity is not None and self.opacity < 1.0:
            result.append(['opacity', self.opacity])
        if self.locked:
            result.append(['locked', 'yes'])
        # Split data into lines for proper formatting
        if self.data:
            data_lines = [self.data[i:i+MIME_BASE64_LENGTH]
                         for i in range(0, len(self.data), MIME_BASE64_LENGTH)]
            data_elem = ['data'] + [QuotedString(line) for line in data_lines]
            result.append(data_elem)
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


# -----------------------------------------------------------------------------
# TitleBlock
# -----------------------------------------------------------------------------

@dataclass
class TitleBlock:
    """Title block for drawing sheet."""
    title: str = ""
    date: str = ""
    rev: str = ""
    company: str = ""
    comments: Dict[int, str] = field(default_factory=dict)  # comment number -> text
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'TitleBlock':
        reader = SexpReader(sexp, start_index=1)
        title = unquote_string(reader.take_value('title', ''))
        date = unquote_string(reader.take_value('date', ''))
        rev = unquote_string(reader.take_value('rev', ''))
        company = unquote_string(reader.take_value('company', ''))

        comments = {}
        for comment_elem in reader.take_all('comment'):
            if len(comment_elem) >= 3:
                num = int(comment_elem[1])
                text = unquote_string(comment_elem[2])
                comments[num] = text

        return cls(
            title=title, date=date, rev=rev, company=company,
            comments=comments,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        result: SexpList = ['title_block']
        if self.title:
            result.append(['title', QuotedString(self.title)])
        if self.date:
            result.append(['date', QuotedString(self.date)])
        if self.rev:
            result.append(['rev', QuotedString(self.rev)])
        if self.company:
            result.append(['company', QuotedString(self.company)])
        for num in sorted(self.comments.keys()):
            result.append(['comment', num, QuotedString(self.comments[num])])
        append_unclaimed(result, self._unknown_sexp)
        return result


# -----------------------------------------------------------------------------
# Table
# -----------------------------------------------------------------------------

@dataclass
class TableCell:
    """Cell within a table element."""
    text: str = ""
    start_x: float = 0.0
    start_y: float = 0.0
    end_x: float = 0.0
    end_y: float = 0.0
    margins: Tuple[float, float, float, float] = (0.0, 0.0, 0.0, 0.0)
    span: Tuple[int, int] = (1, 1)  # col_span, row_span
    angle: float = 0.0
    layer: str = FRONT_COPPER_LAYER
    locked: bool = False
    knockout: bool = False
    effects: Optional[Effects] = None
    render_cache: Optional[RenderCache] = None
    uuid: Optional[str] = None
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'TableCell':
        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        start = reader.take_last('start')
        end = reader.take_last('end')
        start_x = float(start[1]) if start else 0.0
        start_y = float(start[2]) if start else 0.0
        end_x = float(end[1]) if end else 0.0
        end_y = float(end[2]) if end else 0.0

        margins_elem = reader.take_last('margins')
        margins = (0.0, 0.0, 0.0, 0.0)
        if margins_elem and len(margins_elem) >= 5:
            margins = (float(margins_elem[1]), float(margins_elem[2]),
                      float(margins_elem[3]), float(margins_elem[4]))

        span_elem = reader.take_last('span')
        span = (1, 1)
        if span_elem and len(span_elem) >= 3:
            span = (int(span_elem[1]), int(span_elem[2]))

        effects = None
        effects_elem = reader.take_last('effects')
        if effects_elem is not None:
            effects = Effects.from_sexp(['table_cell', effects_elem])

        rc_elem = reader.take_last('render_cache')
        render_cache = RenderCache.from_sexp(['table_cell', rc_elem]) if rc_elem is not None else None
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False
        ko_present, ko_val, _ = reader.take_flag('knockout')
        knockout = bool(ko_val) if ko_present else False
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        custom_properties = take_custom_properties(reader)

        return cls(
            text=text,
            start_x=start_x, start_y=start_y,
            end_x=end_x, end_y=end_y,
            margins=margins,
            span=span,
            angle=float(reader.take_value('angle', 0.0)),
            layer=unquote_string(reader.take_value('layer', FRONT_COPPER_LAYER)),
            locked=locked,
            knockout=knockout,
            effects=effects,
            render_cache=render_cache,
            uuid=uuid,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        result = ['table_cell', QuotedString(self.text)]
        if self.locked:
            result.append(['locked', 'yes'])
        if self.knockout:
            result.append(['knockout', 'yes'])
        result.extend([
            ['start', self.start_x, self.start_y],
            ['end', self.end_x, self.end_y],
        ])
        if any(m != 0.0 for m in self.margins):
            result.append(['margins', self.margins[0], self.margins[1],
                          self.margins[2], self.margins[3]])
        result.append(['span', self.span[0], self.span[1]])
        if self.angle != 0.0:
            result.append(['angle', self.angle])
        result.append(['layer', QuotedString(self.layer)])
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        if self.effects:
            result.append(self.effects.to_sexp())
        if self.render_cache:
            result.append(self.render_cache.to_sexp())
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    @staticmethod
    def _rotate_point(x: float, y: float, angle: float) -> Tuple[float, float]:
        radians = math.radians(angle)
        cos_a = math.cos(radians)
        sin_a = math.sin(radians)
        return (x * cos_a + y * sin_a, y * cos_a - x * sin_a)

    def _as_board_text_box(self, footprint: Optional[KiCadFootprint] = None) -> GrTextBox:
        fp_angle = float(getattr(footprint, "at_angle", 0.0) or 0.0)
        fp_x = float(getattr(footprint, "at_x", 0.0) or 0.0)
        fp_y = float(getattr(footprint, "at_y", 0.0) or 0.0)
        start_x, start_y = self._rotate_point(self.start_x, self.start_y, fp_angle)
        end_x, end_y = self._rotate_point(self.end_x, self.end_y, fp_angle)
        local_corners = [
            (self.start_x, self.start_y),
            (self.end_x, self.start_y),
            (self.end_x, self.end_y),
            (self.start_x, self.end_y),
        ]
        polygon_points = []
        for x, y in local_corners:
            point_x, point_y = self._rotate_point(x, y, fp_angle)
            polygon_points.append((point_x + fp_x, point_y + fp_y))

        return GrTextBox(
            text=self.text,
            start_x=start_x + fp_x,
            start_y=start_y + fp_y,
            end_x=end_x + fp_x,
            end_y=end_y + fp_y,
            margins=self.margins,
            angle=(self.angle + fp_angle) % 360.0,
            polygon_points=polygon_points if fp_angle % 360.0 else None,
            layer=self.layer,
            locked=self.locked,
            effects=self.effects,
            render_cache=self.render_cache,
            uuid=self.uuid,
        )

    def render_cache_text(self, text: Optional[str] = None, footprint: Optional[KiCadFootprint] = None) -> str:
        """Return resolved table-cell text after KiCad text-box wrapping."""

        return self._as_board_text_box(footprint).render_cache_text(text)

    def to_text_params(self, text: Optional[str] = None, footprint: Optional[KiCadFootprint] = None) -> TextParams:
        """Convert a table cell to text params through the text-box layout path."""

        return self._as_board_text_box(footprint).to_text_params(text)


@dataclass
class Table:
    """Table element containing cells."""
    column_count: int = 1
    layer: str = FRONT_COPPER_LAYER
    border_external: bool = True
    border_header: bool = False
    border_stroke: Optional[Stroke] = None
    separators_rows: bool = True
    separators_cols: bool = True
    separators_stroke: Optional[Stroke] = None
    column_widths: List[float] = field(default_factory=list)
    row_heights: List[float] = field(default_factory=list)
    cells: List[TableCell] = field(default_factory=list)
    uuid: Optional[str] = None
    locked: bool = False
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _border_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _separators_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Table':
        reader = SexpReader(sexp, start_index=1)
        column_count = int(reader.take_value('column_count', 1))
        layer = unquote_string(reader.take_value('layer', FRONT_COPPER_LAYER))

        # Border settings
        border_elem = reader.take_last('border')
        border_external = True
        border_header = False
        border_stroke = None
        border_unknown: List[Any] = []
        if border_elem:
            br = SexpReader(border_elem, start_index=1)
            border_external = br.take_value('external') == 'yes'
            border_header = br.take_value('header') == 'yes'
            stroke_elem = br.take_last('stroke')
            if stroke_elem is not None:
                border_stroke = Stroke.from_sexp(['border', stroke_elem])
            border_unknown = br.remaining()

        # Separator settings
        sep_elem = reader.take_last('separators')
        separators_rows = True
        separators_cols = True
        separators_stroke = None
        separators_unknown: List[Any] = []
        if sep_elem:
            sr = SexpReader(sep_elem, start_index=1)
            separators_rows = sr.take_value('rows') == 'yes'
            separators_cols = sr.take_value('cols') == 'yes'
            stroke_elem = sr.take_last('stroke')
            if stroke_elem is not None:
                separators_stroke = Stroke.from_sexp(['separators', stroke_elem])
            separators_unknown = sr.remaining()

        # Column widths and row heights
        col_widths_elem = reader.take_last('column_widths')
        column_widths = []
        if col_widths_elem:
            column_widths = [float(v) for v in col_widths_elem[1:]]

        row_heights_elem = reader.take_last('row_heights')
        row_heights = []
        if row_heights_elem:
            row_heights = [float(v) for v in row_heights_elem[1:]]

        # Cells
        cells = []
        cells_elem = reader.take_last('cells')
        if cells_elem:
            for cell_elem in find_all_elements(cells_elem, 'table_cell'):
                cells.append(TableCell.from_sexp(cell_elem))

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False
        custom_properties = take_custom_properties(reader)

        return cls(
            column_count=column_count,
            layer=layer,
            border_external=border_external,
            border_header=border_header,
            border_stroke=border_stroke,
            separators_rows=separators_rows,
            separators_cols=separators_cols,
            separators_stroke=separators_stroke,
            column_widths=column_widths,
            row_heights=row_heights,
            cells=cells,
            uuid=uuid,
            locked=locked,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _border_unknown=border_unknown,
            _separators_unknown=separators_unknown,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def _append_table_body_sexp(self, result: SexpList) -> None:
        result.append(['column_count', self.column_count])
        border: SexpList = ['border']
        border.append(['external', 'yes' if self.border_external else 'no'])
        border.append(['header', 'yes' if self.border_header else 'no'])
        if self.border_stroke:
            border.append(self.border_stroke.to_sexp())
        append_unclaimed(border, self._border_unknown)
        result.append(border)

        sep: SexpList = ['separators']
        sep.append(['rows', 'yes' if self.separators_rows else 'no'])
        sep.append(['cols', 'yes' if self.separators_cols else 'no'])
        if self.separators_stroke:
            sep.append(self.separators_stroke.to_sexp())
        append_unclaimed(sep, self._separators_unknown)
        result.append(sep)

        if self.column_widths:
            result.append(['column_widths'] + self.column_widths)
        if self.row_heights:
            result.append(['row_heights'] + self.row_heights)

        if self.cells:
            cells_elem: SexpList = ['cells']
            for cell in self.cells:
                cells_elem.append(cell.to_sexp())
            result.append(cells_elem)

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)

    def to_sexp(self) -> list:
        result: SexpList = ['table']
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['layer', QuotedString(self.layer)])
        self._append_table_body_sexp(result)
        return result


# -----------------------------------------------------------------------------
# KiCad v11 Live Tables, Drill Symbol Profile, and Drill Map (20260901 / 20261030)
# -----------------------------------------------------------------------------


@dataclass
class DrillSymbolAssignment:
    """One ``(assignment (key "...") (mark shape <idx>|letter "<c>"|none) [(descr "...")])`` entry."""

    key: str = ""
    mark_mode: str = "shape"  # shape | letter | none
    shape_index: Optional[int] = None
    letter: Optional[str] = None
    descr: Optional[str] = None
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'DrillSymbolAssignment':
        reader = SexpReader(sexp, start_index=1)
        key = unquote_string(reader.take_value('key', ''))
        mark_mode = 'shape'
        shape_index: Optional[int] = None
        letter: Optional[str] = None
        mark_elem = reader.take_last('mark')
        if mark_elem and len(mark_elem) > 1:
            mark_mode = unquote_string(mark_elem[1])
            if len(mark_elem) > 2:
                if mark_mode == 'shape':
                    shape_index = int(mark_elem[2])
                elif mark_mode == 'letter':
                    letter = unquote_string(mark_elem[2])
        descr_val = reader.take_value('descr', None)
        descr = unquote_string(descr_val) if descr_val is not None else None
        return cls(
            key=key,
            mark_mode=mark_mode,
            shape_index=shape_index,
            letter=letter,
            descr=descr,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        mark: SexpList = ['mark', self.mark_mode]
        if self.mark_mode == 'shape' and self.shape_index is not None:
            mark.append(int(self.shape_index))
        elif self.mark_mode == 'letter' and self.letter is not None:
            mark.append(QuotedString(self.letter))
        result: SexpList = ['assignment', ['key', QuotedString(self.key)], mark]
        if self.descr:
            result.append(['descr', QuotedString(self.descr)])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class DrillSymbolProfile:
    """Board setup ``(drill_symbol_profile ...)`` configuration (KiCad v11 ``20260901``)."""

    name: str = ""
    group_by: List[str] = field(
        default_factory=lambda: [
            "size", "slot", "plating", "span", "operation", "post_machining",
        ]
    )
    default_marks: str = "shapes_then_letters"
    size: float = 1.5
    width: float = 0.15
    freeze_assignments: bool = True
    assignments: List[DrillSymbolAssignment] = field(default_factory=list)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'DrillSymbolProfile':
        reader = SexpReader(sexp, start_index=1)
        name_val = reader.take_value('name', None)
        name = unquote_string(name_val) if name_val is not None else ''
        group_elem = reader.take_last('group_by')
        group_by = [unquote_string(v) for v in group_elem[1:]] if group_elem else []
        default_marks = unquote_string(reader.take_value('default_marks', 'shapes_then_letters'))
        size = float(reader.take_value('size', 1.5))
        width = float(reader.take_value('width', 0.15))
        freeze_present, freeze_val, _ = reader.take_flag('freeze_assignments')
        freeze_assignments = bool(freeze_val) if freeze_present else True
        assignments = [
            DrillSymbolAssignment.from_sexp(a) for a in reader.take_all('assignment')
        ]
        return cls(
            name=name,
            group_by=group_by,
            default_marks=default_marks,
            size=size,
            width=width,
            freeze_assignments=freeze_assignments,
            assignments=assignments,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: SexpList = ['drill_symbol_profile']
        if self.name:
            result.append(['name', QuotedString(self.name)])
        result.append(['group_by', *self.group_by])
        result.append(['default_marks', self.default_marks])
        result.append(['size', self.size])
        result.append(['width', self.width])
        result.append(['freeze_assignments', 'yes' if self.freeze_assignments else 'no'])
        for assignment in self.assignments:
            result.append(assignment.to_sexp())
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class GeneratedTableColumn:
    """One ``(column (id ...) [(name "...")] [(justify ...)] [(width ...)] [(hide yes)])`` spec."""

    id: str = ""
    name: Optional[str] = None
    justify: Optional[str] = None
    width: Optional[float] = None
    hide: bool = False
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'GeneratedTableColumn':
        reader = SexpReader(sexp, start_index=1)
        col_id = unquote_string(reader.take_value('id', ''))
        name_val = reader.take_value('name', None)
        name = unquote_string(name_val) if name_val is not None else None
        justify_val = reader.take_value('justify', None)
        justify = unquote_string(justify_val) if justify_val is not None else None
        width_val = reader.take_value('width', None)
        width = float(width_val) if width_val is not None else None
        hide_present, hide_val, _ = reader.take_flag('hide')
        hide = bool(hide_val) if hide_present else False
        return cls(
            id=col_id,
            name=name,
            justify=justify,
            width=width,
            hide=hide,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result: SexpList = ['column', ['id', self.id]]
        if self.name is not None:
            result.append(['name', QuotedString(self.name)])
        if self.justify is not None:
            result.append(['justify', self.justify])
        if self.width is not None:
            result.append(['width', self.width])
        if self.hide:
            result.append(['hide', 'yes'])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class DrillChartFilter:
    """``(filter (plated ...) (npth ...) (vias ...) (slots ...) (backdrill ...) (castellated ...))``."""

    plated: bool = True
    npth: bool = True
    vias: bool = True
    slots: bool = True
    backdrill: bool = True
    castellated: bool = True
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'DrillChartFilter':
        reader = SexpReader(sexp, start_index=1)

        def _flag(name: str, default: bool = True) -> bool:
            present, val, _ = reader.take_flag(name)
            return bool(val) if present else default

        return cls(
            plated=_flag('plated', True),
            npth=_flag('npth', True),
            vias=_flag('vias', True),
            slots=_flag('slots', True),
            backdrill=_flag('backdrill', True),
            castellated=_flag('castellated', True),
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result: SexpList = [
            'filter',
            ['plated', 'yes' if self.plated else 'no'],
            ['npth', 'yes' if self.npth else 'no'],
            ['vias', 'yes' if self.vias else 'no'],
            ['slots', 'yes' if self.slots else 'no'],
            ['backdrill', 'yes' if self.backdrill else 'no'],
            ['castellated', 'yes' if self.castellated else 'no'],
        ]
        append_unclaimed(result, self._unknown_sexp)
        return result


def _parse_generated_table_fields(reader: SexpReader) -> tuple[
    Optional[str], Optional[int], List[GeneratedTableColumn], List[Tuple[int, str]]
]:
    units_val = reader.take_value('units', None)
    units = unquote_string(units_val) if units_val is not None else None
    prec_val = reader.take_value('precision', None)
    precision = int(prec_val) if prec_val is not None else None
    columns = [GeneratedTableColumn.from_sexp(c) for c in reader.take_all('column')]
    row_keys: List[Tuple[int, str]] = []
    rk_elem = reader.take_last('row_keys')
    if rk_elem:
        for key_elem in find_all_elements(rk_elem, 'key'):
            if len(key_elem) >= 3:
                row_keys.append((int(key_elem[1]), unquote_string(key_elem[2])))
    return units, precision, columns, row_keys


@dataclass
class StackupTable(Table):
    """KiCad v11 live ``(stackup_table ...)`` board item (``20261030``)."""

    units: Optional[str] = None
    precision: Optional[int] = None
    columns: List[GeneratedTableColumn] = field(default_factory=list)
    row_keys: List[Tuple[int, str]] = field(default_factory=list)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'StackupTable':
        base = Table.from_sexp(sexp)
        # Re-read unclaimed generated-table metadata cleanly from base._unknown_sexp
        reader = SexpReader(['_'] + list(base._unknown_sexp), start_index=1)
        units, precision, columns, row_keys = _parse_generated_table_fields(reader)
        return cls(
            column_count=base.column_count,
            layer=base.layer,
            border_external=base.border_external,
            border_header=base.border_header,
            border_stroke=base.border_stroke,
            separators_rows=base.separators_rows,
            separators_cols=base.separators_cols,
            separators_stroke=base.separators_stroke,
            column_widths=base.column_widths,
            row_heights=base.row_heights,
            cells=base.cells,
            uuid=base.uuid,
            locked=base.locked,
            units=units,
            precision=precision,
            columns=columns,
            row_keys=row_keys,
            custom_properties=base.custom_properties,
            _has_empty_uuid=base._has_empty_uuid,
            _border_unknown=base._border_unknown,
            _separators_unknown=base._separators_unknown,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def _append_generated_header_sexp(self, result: SexpList) -> None:
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['layer', QuotedString(self.layer)])
        if self.units is not None:
            result.append(['units', self.units])
        if self.precision is not None:
            result.append(['precision', int(self.precision)])
        for col in self.columns:
            result.append(col.to_sexp())
        if self.row_keys:
            rk: SexpList = ['row_keys']
            for row_idx, key in self.row_keys:
                rk.append(['key', int(row_idx), QuotedString(key)])
            result.append(rk)

    def to_sexp(self) -> list:
        result: SexpList = ['stackup_table']
        self._append_generated_header_sexp(result)
        self._append_table_body_sexp(result)
        return result


@dataclass
class DrillChart(StackupTable):
    """KiCad v11 live ``(drill_chart ...)`` board item (``20260901``)."""

    filter: Optional[DrillChartFilter] = None
    totals: Optional[bool] = None
    symbol_column: Optional[int] = None
    row_shapes: List[Tuple[int, int]] = field(default_factory=list)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'DrillChart':
        base = StackupTable.from_sexp(sexp)
        reader = SexpReader(['_'] + list(base._unknown_sexp), start_index=1)
        filter_elem = reader.take_last('filter')
        chart_filter = DrillChartFilter.from_sexp(filter_elem) if filter_elem is not None else None
        totals_present, totals_val, _ = reader.take_flag('totals')
        totals = bool(totals_val) if totals_present else None
        symbol_column: Optional[int] = None
        row_shapes: List[Tuple[int, int]] = []
        rs_elem = reader.take_last('row_shapes')
        if rs_elem:
            rs_reader = SexpReader(rs_elem, start_index=1)
            col_val = rs_reader.take_value('column', None)
            if col_val is not None:
                symbol_column = int(col_val)
            for shape_elem in rs_reader.take_all('shape'):
                if len(shape_elem) >= 3:
                    row_shapes.append((int(shape_elem[1]), int(shape_elem[2])))
        return cls(
            column_count=base.column_count,
            layer=base.layer,
            border_external=base.border_external,
            border_header=base.border_header,
            border_stroke=base.border_stroke,
            separators_rows=base.separators_rows,
            separators_cols=base.separators_cols,
            separators_stroke=base.separators_stroke,
            column_widths=base.column_widths,
            row_heights=base.row_heights,
            cells=base.cells,
            uuid=base.uuid,
            locked=base.locked,
            units=base.units,
            precision=base.precision,
            columns=base.columns,
            row_keys=base.row_keys,
            filter=chart_filter,
            totals=totals,
            symbol_column=symbol_column,
            row_shapes=row_shapes,
            custom_properties=base.custom_properties,
            _has_empty_uuid=base._has_empty_uuid,
            _border_unknown=base._border_unknown,
            _separators_unknown=base._separators_unknown,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: SexpList = ['drill_chart']
        self._append_generated_header_sexp(result)
        if self.filter is not None:
            result.append(self.filter.to_sexp())
        if self.totals is not None:
            result.append(['totals', 'yes' if self.totals else 'no'])
        if self.symbol_column is not None and self.symbol_column >= 0 and self.row_shapes:
            rs: SexpList = ['row_shapes', ['column', int(self.symbol_column)]]
            for row_idx, shape_idx in self.row_shapes:
                rs.append(['shape', int(row_idx), int(shape_idx)])
            result.append(rs)
        self._append_table_body_sexp(result)
        return result


@dataclass
class DrillMap:
    """KiCad v11 ``(drill_map ...)`` board item (``20260901``; typed object model only)."""

    uuid: Optional[str] = None
    locked: bool = False
    layer: str = "F.Fab"
    offset_x: float = 0.0
    offset_y: float = 0.0
    size: float = 1.5
    span_all: bool = True
    span_start: Optional[str] = None
    span_end: Optional[str] = None
    span_backdrill: bool = False
    span_npth: bool = False
    outline_slots: bool = True
    guide_cross: bool = False
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'DrillMap':
        reader = SexpReader(sexp, start_index=1)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False
        layer = unquote_string(reader.take_value('layer', 'F.Fab'))
        offset_elem = reader.take_last('offset')
        offset_x = float(offset_elem[1]) if offset_elem and len(offset_elem) > 1 else 0.0
        offset_y = float(offset_elem[2]) if offset_elem and len(offset_elem) > 2 else 0.0
        size = float(reader.take_value('size', 1.5))

        span_all = True
        span_start: Optional[str] = None
        span_end: Optional[str] = None
        span_backdrill = False
        span_npth = False
        span_elem = reader.take_last('span')
        if span_elem and len(span_elem) > 1:
            tokens = [unquote_string(t) for t in span_elem[1:]]
            if tokens == ['all']:
                span_all = True
            else:
                span_all = False
                layer_tokens = [t for t in tokens if t not in ('backdrill', 'npth')]
                if len(layer_tokens) >= 1:
                    span_start = layer_tokens[0]
                if len(layer_tokens) >= 2:
                    span_end = layer_tokens[1]
                span_backdrill = 'backdrill' in tokens
                span_npth = 'npth' in tokens

        os_present, os_val, _ = reader.take_flag('outline_slots')
        outline_slots = bool(os_val) if os_present else True
        gc_present, gc_val, _ = reader.take_flag('guide_cross')
        guide_cross = bool(gc_val) if gc_present else False
        custom_properties = take_custom_properties(reader)

        return cls(
            uuid=uuid,
            locked=locked,
            layer=layer,
            offset_x=offset_x,
            offset_y=offset_y,
            size=size,
            span_all=span_all,
            span_start=span_start,
            span_end=span_end,
            span_backdrill=span_backdrill,
            span_npth=span_npth,
            outline_slots=outline_slots,
            guide_cross=guide_cross,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: SexpList = ['drill_map']
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        if self.locked:
            result.append(['locked', 'yes'])
        result.append(['layer', QuotedString(self.layer)])
        result.append(['offset', self.offset_x, self.offset_y])
        result.append(['size', self.size])
        if self.span_all:
            result.append(['span', 'all'])
        else:
            span: SexpList = ['span']
            if self.span_start is not None:
                span.append(QuotedString(self.span_start))
            if self.span_end is not None:
                span.append(QuotedString(self.span_end))
            if self.span_backdrill:
                span.append('backdrill')
            if self.span_npth:
                span.append('npth')
            result.append(span)
        result.append(['outline_slots', 'yes' if self.outline_slots else 'no'])
        result.append(['guide_cross', 'yes' if self.guide_cross else 'no'])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


# -----------------------------------------------------------------------------
# Group
# -----------------------------------------------------------------------------

@dataclass
class Group:
    """Group of PCB items."""
    name: str
    uuid: Optional[str] = None
    locked: bool = False
    members: List[str] = field(default_factory=list)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_members: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Group':
        name = unquote_string(sexp[1])
        reader = SexpReader(sexp, start_index=2)
        # parseGROUP at pcb_io_kicad_sexpr_parser.cpp:7155 accepts both
        # `(id ...)` (formats [20200811, 20231215)) and `(uuid ...)`.
        # We always emit the canonical (uuid ...) form on the way out.
        uuid_raw = reader.take_value('uuid')
        id_raw = reader.take_value('id')
        uuid, has_empty_uuid = parse_uuid_field(uuid_raw if uuid_raw is not None else id_raw)
        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        members_elem = reader.take_last('members')
        has_members = members_elem is not None
        members = [unquote_string(m) for m in members_elem[1:]] if members_elem else []
        custom_properties = take_custom_properties(reader)

        return cls(
            name=name,
            uuid=uuid,
            locked=locked,
            members=members,
            custom_properties=custom_properties,
            _has_empty_uuid=has_empty_uuid,
            _has_members=has_members,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result = ['group', QuotedString(self.name)]
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid or '')])
        if self.locked:
            result.append(['locked', 'yes'])
        if self.members or self._has_members:
            result.append(['members'] + [QuotedString(m) for m in self.members])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


# -----------------------------------------------------------------------------
# Unknown Element
# -----------------------------------------------------------------------------

@dataclass
class ConstraintMember:
    """One participant inside a KiCad 11 (20260624) ``(constraint ...)`` block."""

    item_uuid: str
    anchor: str = "whole"
    index: Optional[int] = None
    _unknown_sexp: List[Any] = field(
        default_factory=list, repr=False, compare=False, kw_only=True
    )

    @classmethod
    def from_sexp(cls, sexp: list) -> "ConstraintMember":
        item_uuid = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        anchor = unquote_string(sexp[2]) if len(sexp) > 2 else "whole"
        index: Optional[int] = None
        extras: List[Any] = []
        if len(sexp) > 3:
            raw_idx = sexp[3]
            if isinstance(raw_idx, int) and not isinstance(raw_idx, bool):
                index = raw_idx
            elif isinstance(raw_idx, str) and not isinstance(raw_idx, QuotedString):
                try:
                    index = int(raw_idx)
                except ValueError:
                    extras.append(raw_idx)
            else:
                extras.append(raw_idx)
            if len(sexp) > 4:
                extras.extend(sexp[4:])
        return cls(
            item_uuid=item_uuid,
            anchor=anchor,
            index=index,
            _unknown_sexp=extras,
        )

    def to_sexp(self) -> list:
        result: SexpList = ["member", QuotedString(self.item_uuid), self.anchor]
        if self.index is not None:
            result.append(self.index)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class Constraint:
    """KiCad 11 (20260624) geometric ``(constraint ...)`` on a board or footprint."""

    constraint_type: str = "undefined"
    uuid: Optional[str] = None
    members: List[ConstraintMember] = field(default_factory=list)
    value: Optional[float] = None
    driving: bool = True
    custom_properties: Dict[str, str] = field(default_factory=dict)
    _unknown_sexp: List[Any] = field(
        default_factory=list, repr=False, compare=False, kw_only=True
    )
    _raw_sexp: Optional[list] = field(
        default=None, repr=False, compare=False, kw_only=True
    )

    @classmethod
    def from_sexp(cls, sexp: list) -> "Constraint":
        reader = SexpReader(sexp, start_index=1)
        constraint_type = unquote_string(reader.take_value("type", "undefined"))
        raw_uuid = reader.take_value("uuid", None)
        uuid = unquote_string(raw_uuid) if raw_uuid is not None else None
        members: List[ConstraintMember] = []
        unknown_members: List[Any] = []
        for members_elem in reader.take_all("members"):
            for child in members_elem[1:]:
                if isinstance(child, list) and child and child[0] == "member":
                    members.append(ConstraintMember.from_sexp(child))
                else:
                    unknown_members.append(child)
        val_raw = reader.take_value("value", None)
        value = float(val_raw) if val_raw is not None else None
        driving_elem = reader.take_last("driving")
        driving = _parse_yes_no_bool(driving_elem, default=True) if driving_elem else True
        custom_properties = take_custom_properties(reader)
        remaining = reader.remaining()
        if unknown_members:
            remaining = [*remaining, ["members", *unknown_members]]
        return cls(
            constraint_type=constraint_type,
            uuid=uuid,
            members=members,
            value=value,
            driving=driving,
            custom_properties=custom_properties,
            _unknown_sexp=remaining,
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: SexpList = ["constraint", ["type", self.constraint_type]]
        if self.uuid:
            result.append(["uuid", QuotedString(self.uuid)])
        if self.members:
            result.append(["members", *[member.to_sexp() for member in self.members]])
        if self.value is not None:
            result.append(["value", _RoundTripFloat(self.value)])
        if not self.driving:
            result.append(["driving", "no"])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class UnknownElement:
    """
    Raw S-expression for elements we don't parse.

    This provides forward/backward compatibility by preserving unknown
    elements verbatim during round-trip parsing.
    """
    name: str = ""
    raw_sexp: list = field(default_factory=list)

    def to_sexp(self) -> list:
        return self.raw_sexp


__all__ = [
    'Layer',
    'Net',
    'NetRef',
    'NetTable',
    'NetChain',
    'OutlineCarrier',
    'BarcodeMargins',
    'Barcode',
    'BoardProperty',
    'BoardVariant',
    'FootprintVariantField',
    'FootprintVariant',
    'FootprintPlacement',
    'ComponentClassRef',
    'GeneratedProperty',
    'GeneratedObject',
    'StackupLayerSubLayer',
    'StackupLayer',
    'Stackup',
    'DimensionFormat',
    'DimensionStyle',
    'Dimension',
    'Image',
    'TitleBlock',
    'TableCell',
    'Table',
    'DrillSymbolAssignment',
    'DrillSymbolProfile',
    'GeneratedTableColumn',
    'DrillChartFilter',
    'StackupTable',
    'DrillChart',
    'DrillMap',
    'Group',
    'ConstraintMember',
    'Constraint',
    'UnknownElement',
]
