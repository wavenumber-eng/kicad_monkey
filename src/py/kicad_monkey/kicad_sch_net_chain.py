"""KiCad v11 (20260512) schematic root-sheet ``(net_chain ...)`` object model."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple

from .kicad_base import unquote_string
from .kicad_sexp_preserve import SexpReader, append_unclaimed
from .kicad_sexpr import QuotedString


@dataclass
class SchNetChain:
    """KiCad v11 (20260512) schematic root-sheet ``(net_chain ...)`` entry.

    Format:
        (net_chain "ChainName"
            (from "U1" "1")
            (to "U2" "4")
            (net_class "HighSpeed")
            (color 255 0 0 1)
            (nets "NET_A" "NET_B")
        )
    """

    name: str
    from_ref: str = ""
    from_pin: str = ""
    to_ref: str = ""
    to_pin: str = ""
    net_class: str = ""
    color: Optional[Tuple[int, int, int, float]] = None
    nets: List[str] = field(default_factory=list)
    _unknown_sexp: List[Any] = field(
        default_factory=list, repr=False, compare=False, kw_only=True
    )
    _raw_sexp: Optional[list] = field(
        default=None, repr=False, compare=False, kw_only=True
    )

    @classmethod
    def from_sexp(cls, sexp: list) -> "SchNetChain":
        name = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        from_ref = ""
        from_pin = ""
        from_elem = reader.take_last("from")
        if from_elem is not None and len(from_elem) >= 3:
            from_ref = unquote_string(from_elem[1])
            from_pin = unquote_string(from_elem[2])

        to_ref = ""
        to_pin = ""
        to_elem = reader.take_last("to")
        if to_elem is not None and len(to_elem) >= 3:
            to_ref = unquote_string(to_elem[1])
            to_pin = unquote_string(to_elem[2])

        net_class = unquote_string(reader.take_value("net_class", ""))

        color: Optional[Tuple[int, int, int, float]] = None
        color_elem = reader.take_last("color")
        if color_elem is not None and len(color_elem) >= 5:
            color = (
                int(color_elem[1]),
                int(color_elem[2]),
                int(color_elem[3]),
                float(color_elem[4]),
            )

        nets: List[str] = []
        nets_elem = reader.take_last("nets")
        if nets_elem is not None:
            nets = [unquote_string(item) for item in nets_elem[1:]]

        return cls(
            name=name,
            from_ref=from_ref,
            from_pin=from_pin,
            to_ref=to_ref,
            to_pin=to_pin,
            net_class=net_class,
            color=color,
            nets=nets,
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        result: list = ["net_chain", QuotedString(self.name)]
        if self.from_ref or self.from_pin:
            result.append(["from", QuotedString(self.from_ref), QuotedString(self.from_pin)])
        if self.to_ref or self.to_pin:
            result.append(["to", QuotedString(self.to_ref), QuotedString(self.to_pin)])
        if self.net_class:
            result.append(["net_class", QuotedString(self.net_class)])
        if self.color is not None:
            r, g, b, a = self.color
            alpha_val: Any = int(a) if a == int(a) else a
            result.append(["color", r, g, b, alpha_val])
        if self.nets:
            result.append(["nets"] + [QuotedString(net) for net in self.nets])
        append_unclaimed(result, self._unknown_sexp)
        return result
