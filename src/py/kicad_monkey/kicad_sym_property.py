"""
Symbol property with ID ordinal support.

Properties in KiCad symbols have ordinal IDs that determine their type:
- 0: Reference (e.g., "U1")
- 1: Value (e.g., "LM358")
- 2: Footprint
- 3: Datasheet
- 4: Description
- 5+: User-defined properties
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, List, Optional

from ._api_markers import public_api
from .kicad_defaults import KICAD_DEFAULT_TEXT_SIZE_MM
from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, append_custom_properties, take_custom_properties
from .kicad_base import unquote_string
from .kicad_primitives import Effects
from .kicad_sch_enums import PropertyId

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox


@dataclass
class SymProperty:
    """Symbol property definition.

    Properties have an ID ordinal that determines their type:
    - 0: Reference (e.g., "U1")
    - 1: Value (e.g., "LM358")
    - 2: Footprint
    - 3: Datasheet
    - 4: Description
    - 5+: User-defined properties

    See PropertyId class in kicad_sch_enums for constants.
    """
    key: str
    value: str
    id: int = 0  # Property ordinal (0=Reference, 1=Value, etc.)
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    effects: Optional[Effects] = None
    show_name: bool = False  # KiCad 9: show property name
    do_not_autoplace: bool = False  # KiCad 9: exclude from autoplace
    hide: bool = False  # KiCad 10: property-level (hide yes) sibling of effects

    _show_name_explicit_no: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _do_not_autoplace_explicit_no: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _hide_on_self: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _hide_explicit_no: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    @public_api
    def from_sexp(cls, sexp: list) -> 'SymProperty':
        """Parse from (property "key" "value" (id N) (at X Y A) ...)."""
        key = unquote_string(sexp[1])
        value = unquote_string(sexp[2])
        reader = SexpReader(sexp, start_index=3)

        # Property ID (ordinal)
        prop_id = reader.take_value('id', 0)

        # Position
        at_elem = reader.take_last('at')
        if at_elem:
            x = float(at_elem[1]) if len(at_elem) > 1 else 0.0
            y = float(at_elem[2]) if len(at_elem) > 2 else 0.0
            angle = float(at_elem[3]) if len(at_elem) > 3 else 0.0
        else:
            x, y, angle = 0.0, 0.0, 0.0

        # Effects
        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['property', effects_elem]) if effects_elem is not None else None

        # Flags — KiCad has used three forms across versions:
        #   - bare token  `show_name`
        #   - empty list  `(show_name)`            (intermediate format)
        #   - sub-list    `(show_name yes/no)`    (KiCad 10 canonical)
        sn_present, sn_val, _ = reader.take_flag('show_name')
        show_name = bool(sn_val) if sn_present else False
        show_name_explicit_no = bool(sn_present and sn_val is False)

        dna_present, dna_val, _ = reader.take_flag('do_not_autoplace')
        do_not_autoplace = bool(dna_val) if dna_present else False
        do_not_autoplace_explicit_no = bool(dna_present and dna_val is False)

        hide_present, hide_val, _ = reader.take_flag('hide')
        hide_on_self = bool(hide_present and hide_val)
        hide_explicit_no = bool(hide_present and hide_val is False)

        # KiCad 10 emits (hide yes) at property level; KiCad 9 nested it inside
        # (effects ...). Accept either form.
        hide = hide_on_self or (effects is not None and effects.hide)

        return cls(
            key=key, value=value, id=int(prop_id),
            at_x=x, at_y=y, at_angle=angle,
            effects=effects,
            show_name=show_name,
            do_not_autoplace=do_not_autoplace,
            hide=hide,
            _show_name_explicit_no=show_name_explicit_no,
            _do_not_autoplace_explicit_no=do_not_autoplace_explicit_no,
            _hide_on_self=hide_on_self,
            _hide_explicit_no=hide_explicit_no,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    @public_api
    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['property', QuotedString(self.key), QuotedString(self.value)]

        result.append(['id', self.id])

        # KiCad's reader requires the angle slot even when zero (drift inventory #1).
        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.show_name:
            result.append(['show_name', 'yes'])
        elif self._show_name_explicit_no:
            result.append(['show_name', 'no'])

        if self.do_not_autoplace:
            result.append(['do_not_autoplace', 'yes'])
        elif self._do_not_autoplace_explicit_no:
            result.append(['do_not_autoplace', 'no'])

        # Preserve parsed placement of hide (property-level vs nested inside effects).
        # Newly constructed SymProperty(..., hide=True) emits at property level (KiCad 10).
        nested_hide = self.effects is not None and self.effects.hide and not self._hide_on_self
        if self.hide and not nested_hide:
            result.append(['hide', 'yes'])
        elif not self.hide and self._hide_explicit_no:
            result.append(['hide', 'no'])

        if self.effects:
            if self.effects.hide and not nested_hide:
                effects_emit = Effects(
                    font=self.effects.font,
                    justify=self.effects.justify,
                    hide=False,
                    href=self.effects.href,
                    _hide_style=self.effects._hide_style,
                    _hide_explicit_no=self.effects._hide_explicit_no,
                    _unknown_sexp=self.effects._unknown_sexp,
                ).to_sexp()
            elif not self.hide and self.effects.hide:
                effects_emit = Effects(
                    font=self.effects.font,
                    justify=self.effects.justify,
                    hide=False,
                    href=self.effects.href,
                    _hide_style=self.effects._hide_style,
                    _hide_explicit_no=self.effects._hide_explicit_no,
                    _unknown_sexp=self.effects._unknown_sexp,
                ).to_sexp()
            else:
                effects_emit = self.effects.to_sexp()
            result.append(effects_emit)

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of this property text."""
        from .kicad_geometry import BoundingBox
        # Estimate based on text length and font size
        font_size = KICAD_DEFAULT_TEXT_SIZE_MM
        if self.effects and self.effects.font:
            font_size = self.effects.font.size_y
        text_width = len(self.value or 'X') * font_size * 0.7
        half_w, half_h = text_width / 2, font_size / 2
        bbox = BoundingBox()
        bbox.expand((self.at_x - half_w, self.at_y - half_h))
        bbox.expand((self.at_x + half_w, self.at_y + half_h))
        return bbox

    @property
    def is_reference(self) -> bool:
        """Check if this is the Reference property."""
        return self.id == PropertyId.REFERENCE

    @property
    def is_value(self) -> bool:
        """Check if this is the Value property."""
        return self.id == PropertyId.VALUE

    @property
    def is_footprint(self) -> bool:
        """Check if this is the Footprint property."""
        return self.id == PropertyId.FOOTPRINT


__all__ = ['SymProperty']
