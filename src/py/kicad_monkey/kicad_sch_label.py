"""
KiCad Schematic Labels

Label, global label, and hierarchical label elements for net naming.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional

from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import unquote_string
from .kicad_primitives import Effects
from .kicad_sch_enums import LabelShape


@dataclass
class SchLabel:
    """Local net label."""
    text: str = ""
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    effects: Optional[Effects] = None
    fields_autoplaced: bool = False
    uuid: str = ""
    properties: list = field(default_factory=list)

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchLabel':
        """Parse from (label "text" (at X Y A) (effects ...) (uuid "..."))."""
        from .kicad_sym_property import SymProperty

        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0
        at_angle = float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['label', effects_elem]) if effects_elem is not None else Effects()
        fa_present, fa_val, _ = reader.take_flag('fields_autoplaced')
        fields_autoplaced = bool(fa_val) if fa_present else False
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        properties = [SymProperty.from_sexp(e) for e in reader.take_all('property')]

        return cls(
            text=text,
            at_x=at_x, at_y=at_y, at_angle=at_angle,
            effects=effects, fields_autoplaced=fields_autoplaced,
            uuid=uuid, properties=properties,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['label', QuotedString(self.text)]

        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.fields_autoplaced:
            result.append(['fields_autoplaced', 'yes'])

        if self.effects:
            result.append(self.effects.to_sexp())

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        for prop in self.properties:
            result.append(prop.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchGlobalLabel:
    """Global net label."""
    text: str = ""
    shape: LabelShape = LabelShape.INPUT
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    effects: Optional[Effects] = None
    fields_autoplaced: bool = False
    uuid: str = ""
    properties: list = field(default_factory=list)

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchGlobalLabel':
        """Parse from (global_label "text" (shape X) (at X Y A) ...)."""
        from .kicad_sym_property import SymProperty

        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        shape_str = reader.take_value('shape', 'input')
        try:
            shape = LabelShape(shape_str)
        except ValueError:
            shape = LabelShape.INPUT

        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0
        at_angle = float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['global_label', effects_elem]) if effects_elem is not None else Effects()
        fa_present, fa_val, _ = reader.take_flag('fields_autoplaced')
        fields_autoplaced = bool(fa_val) if fa_present else False
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        properties = [SymProperty.from_sexp(e) for e in reader.take_all('property')]

        return cls(
            text=text, shape=shape,
            at_x=at_x, at_y=at_y, at_angle=at_angle,
            effects=effects, fields_autoplaced=fields_autoplaced,
            uuid=uuid, properties=properties,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['global_label', QuotedString(self.text)]
        result.append(['shape', self.shape.value])

        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.fields_autoplaced:
            result.append(['fields_autoplaced', 'yes'])

        if self.effects:
            result.append(self.effects.to_sexp())

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        for prop in self.properties:
            result.append(prop.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchHierarchicalLabel:
    """Hierarchical sheet label."""
    text: str = ""
    shape: LabelShape = LabelShape.INPUT
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    effects: Optional[Effects] = None
    fields_autoplaced: bool = False
    uuid: str = ""
    properties: list = field(default_factory=list)

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchHierarchicalLabel':
        """Parse from (hierarchical_label "text" (shape X) (at X Y A) ...)."""
        from .kicad_sym_property import SymProperty

        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        shape_str = reader.take_value('shape', 'input')
        try:
            shape = LabelShape(shape_str)
        except ValueError:
            shape = LabelShape.INPUT

        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0
        at_angle = float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['hierarchical_label', effects_elem]) if effects_elem is not None else Effects()
        fa_present, fa_val, _ = reader.take_flag('fields_autoplaced')
        fields_autoplaced = bool(fa_val) if fa_present else False
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))
        properties = [SymProperty.from_sexp(e) for e in reader.take_all('property')]

        return cls(
            text=text, shape=shape,
            at_x=at_x, at_y=at_y, at_angle=at_angle,
            effects=effects, fields_autoplaced=fields_autoplaced,
            uuid=uuid, properties=properties,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['hierarchical_label', QuotedString(self.text)]
        result.append(['shape', self.shape.value])

        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.fields_autoplaced:
            result.append(['fields_autoplaced', 'yes'])

        if self.effects:
            result.append(self.effects.to_sexp())

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        for prop in self.properties:
            result.append(prop.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchNetclassFlag:
    """Net class flag annotation (SCH_DIRECTIVE_LABEL_T with shape token)."""
    text: str = ""
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    length: float = 2.54
    shape: str = "round"  # round, rectangle, diamond, dot
    effects: Optional[Effects] = None
    fields_autoplaced: bool = False
    uuid: str = ""
    locked: bool = False
    properties: list = field(default_factory=list)

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchNetclassFlag':
        """Parse from (netclass_flag "text" ...)."""
        from .kicad_sym_property import SymProperty

        text = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)

        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0
        at_angle = float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0

        length = float(reader.take_value('length', 2.54))
        shape = reader.take_value('shape', 'round')

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['netclass_flag', effects_elem]) if effects_elem is not None else Effects()
        fa_present, fa_val, _ = reader.take_flag('fields_autoplaced')
        fields_autoplaced = bool(fa_val) if fa_present else False
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        properties = [SymProperty.from_sexp(e) for e in reader.take_all('property')]

        return cls(
            text=text,
            at_x=at_x, at_y=at_y, at_angle=at_angle,
            length=length, shape=shape,
            effects=effects, fields_autoplaced=fields_autoplaced,
            uuid=uuid, locked=locked, properties=properties,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp,
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list.

        Mirrors saveText emit order for SCH_DIRECTIVE_LABEL_T:
        text, length, shape, at, fields_autoplaced, effects, uuid,
        locked, properties.
        """
        result = ['netclass_flag', QuotedString(self.text)]
        result.append(['length', self.length])
        result.append(['shape', self.shape])
        # KiCad's reader requires the angle slot even when zero (drift inventory #1).
        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.fields_autoplaced:
            result.append(['fields_autoplaced', 'yes'])

        if self.effects:
            result.append(self.effects.to_sexp())

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        if self.locked:
            result.append(['locked', 'yes'])

        for prop in self.properties:
            result.append(prop.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result
