"""
KiCad Schematic Symbol Instance

Placed symbol instances in schematic documents.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Dict, Iterator, List, Optional

from ._api_markers import public_api
from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import (
    find_all_elements,
    unquote_string,
)
from .kicad_sch_enums import (
    PropertyId,
    StandardPropertyKey,
    standard_property_id_for_key,
)


@dataclass
class SchSymbolPin:
    """Pin UUID reference in a placed symbol instance.

    Each placed symbol tracks which pin alternate is selected (if any).

    S-expression format:
        (pin "PIN_NUMBER"
            (uuid "...")
            (alternate "AlternateName")
        )
    """
    number: str = ""
    uuid: str = ""
    alternate: Optional[str] = None
    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchSymbolPin':
        """Parse from (pin "NUMBER" (uuid "...") (alternate "..."))."""
        number = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        reader = SexpReader(sexp, start_index=2)
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        alternate_elem = reader.take_last('alternate')
        alternate = unquote_string(alternate_elem[1]) if alternate_elem and len(alternate_elem) > 1 else None

        return cls(
            number=number, uuid=uuid, alternate=alternate,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['pin', QuotedString(self.number)]
        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])
        if self.alternate:
            result.append(['alternate', QuotedString(self.alternate)])
        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchSymbolInstanceVariant:
    """Per-variant override on a symbol instance path.

    KiCad emits these inside ``(path ...)`` per
    ``sch_io_kicad_sexpr.cpp:953`` (saveSymbol). Each scalar bool is
    elided when the variant value matches the parent symbol's default,
    so ``Optional[bool]`` round-trips an absent token as ``None``.
    """
    name: str = ""
    dnp: Optional[bool] = None
    exclude_from_sim: Optional[bool] = None
    in_bom: Optional[bool] = None
    on_board: Optional[bool] = None
    in_pos_files: Optional[bool] = None
    # Ordered list of (field-name, field-value) overrides.
    fields: List[tuple] = field(default_factory=list)
    symbol_override: Optional[str] = field(default=None, kw_only=True)
    pin_map_override: Any = field(default=None, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchSymbolInstanceVariant':
        from .kicad_pin_maps import PinMapOverride

        reader = SexpReader(sexp, start_index=1)
        name_elem = reader.take_last('name')
        name = unquote_string(name_elem[1]) if name_elem and len(name_elem) > 1 else ""

        def _opt_bool(tag: str) -> Optional[bool]:
            elem = reader.take_last(tag)
            if elem is None or len(elem) <= 1:
                return None
            return elem[1] == 'yes'

        fields: List[tuple] = []
        for f_elem in reader.take_all('field'):
            fr = SexpReader(f_elem, start_index=1)
            fname_elem = fr.take_last('name')
            fvalue_elem = fr.take_last('value')
            fname = unquote_string(fname_elem[1]) if fname_elem and len(fname_elem) > 1 else ""
            fvalue = unquote_string(fvalue_elem[1]) if fvalue_elem and len(fvalue_elem) > 1 else ""
            fields.append((fname, fvalue))

        sym_ovr_elem = reader.take_last('symbol_override')
        symbol_override = (
            unquote_string(sym_ovr_elem[1]) if sym_ovr_elem and len(sym_ovr_elem) > 1 else None
        )
        pmo_elem = reader.take_last('pin_map_override')
        pin_map_override = PinMapOverride.from_sexp(pmo_elem) if pmo_elem is not None else None

        return cls(
            name=name,
            dnp=_opt_bool('dnp'),
            exclude_from_sim=_opt_bool('exclude_from_sim'),
            in_bom=_opt_bool('in_bom'),
            on_board=_opt_bool('on_board'),
            in_pos_files=_opt_bool('in_pos_files'),
            fields=fields,
            symbol_override=symbol_override,
            pin_map_override=pin_map_override,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        result: list = ['variant', ['name', QuotedString(self.name)]]
        for tag, value in (
            ('dnp', self.dnp),
            ('exclude_from_sim', self.exclude_from_sim),
            ('in_bom', self.in_bom),
            ('on_board', self.on_board),
            ('in_pos_files', self.in_pos_files),
        ):
            if value is not None:
                result.append([tag, 'yes' if value else 'no'])
        for fname, fvalue in self.fields:
            result.append(['field',
                           ['name', QuotedString(fname)],
                           ['value', QuotedString(fvalue)]])
        if self.pin_map_override is not None:
            result.append(self.pin_map_override.to_sexp())
        if self.symbol_override is not None:
            result.append(['symbol_override', QuotedString(self.symbol_override)])
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchSymbolInstance:
    """Instance path data for a symbol (project/path specific reference/value)."""
    project: str = ""
    path: str = ""
    reference: str = ""
    unit: int = 1
    variants: List[SchSymbolInstanceVariant] = field(default_factory=list)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, project_name: str, path_elem: list) -> 'SchSymbolInstance':
        """Parse from path element inside instances/project."""
        path = unquote_string(path_elem[1]) if len(path_elem) > 1 else ""
        reader = SexpReader(path_elem, start_index=2)
        reference = unquote_string(reader.take_value('reference', ''))
        unit = int(reader.take_value('unit', 1))
        variants = [SchSymbolInstanceVariant.from_sexp(v)
                    for v in reader.take_all('variant')]

        return cls(
            project=project_name, path=path, reference=reference,
            unit=unit, variants=variants,
            _unknown_sexp=reader.remaining(),
        )


@public_api
@dataclass
class SchSymbol:
    """Placed symbol instance in a schematic.

    This is NOT the symbol definition - it's a placed instance that references
    a symbol from lib_symbols via lib_id.
    """
    lib_id: str = ""  # e.g., "Device:R" or "vendor_parts:ERJ-2RKF1002X"
    lib_name: str = ""  # Explicit library name (optional, KiCad 9)

    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    mirror: Optional[str] = None  # "x", "y", or None

    unit: int = 1
    convert: int = 1  # Effective body style (1=normal, 2=De Morgan, 0=common/unfiltered)
    body_style: Optional[int] = field(default=None, kw_only=True)  # KiCad 10
    _body_style_tokens: Optional[List[tuple[str, int]]] = field(
        default=None, repr=False, compare=False, kw_only=True
    )
    _parsed_convert: Optional[int] = field(
        default=None, repr=False, compare=False, kw_only=True
    )
    _parsed_body_style: Optional[int] = field(
        default=None, repr=False, compare=False, kw_only=True
    )

    # Flags
    exclude_from_sim: bool = False
    in_bom: bool = True
    on_board: bool = True
    in_pos_files: bool = True
    dnp: bool = False  # Do Not Populate
    fields_autoplaced: bool = False

    # Properties (overrides from symbol definition)
    properties: list = field(default_factory=list)

    # Pin mappings (UUID per pin)
    pins: List[SchSymbolPin] = field(default_factory=list)

    # Instance data (populated from instances section)
    instances: List[SchSymbolInstance] = field(default_factory=list)
    pin_map_override: Any = field(default=None, kw_only=True)

    uuid: str = ""

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _has_instances: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _instances_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    def __post_init__(self) -> None:
        if self._body_style_tokens is None:
            if self.body_style is not None and self.convert == 1:
                self.convert = self.body_style
        elif (
            self.body_style is not None
            and self.body_style != self._parsed_body_style
            and self.convert == self._parsed_convert
        ):
            self.convert = self.body_style

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchSymbol':
        """Parse from (symbol (lib_id "...") (at X Y A) ...)."""
        from .kicad_sym_property import SymProperty

        reader = SexpReader(sexp, start_index=1)
        lib_id = unquote_string(reader.take_value('lib_id', ''))
        lib_name = unquote_string(reader.take_value('lib_name', ''))

        # Position
        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0
        at_angle = float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0

        # Mirror
        mirror_elem = reader.take_last('mirror')
        mirror = mirror_elem[1] if mirror_elem and len(mirror_elem) > 1 else None

        unit = int(reader.take_value('unit', 1))
        # Match KiCad's SCH_IO_KICAD_SEXPR_PARSER::parseSchematicSymbol
        # (sch_io_kicad_sexpr_parser.cpp:3757-3761): both `convert` and
        # `body_style` call SetBodyStyle in authored order (default 1, last
        # declaration wins, preserving 0 verbatim).
        convert = 1
        body_style: Optional[int] = None
        body_style_tokens: List[tuple[str, int]] = []
        for child in sexp[1:]:
            if isinstance(child, list) and len(child) >= 2:
                tag = child[0]
                if tag == 'convert':
                    val = int(child[1])
                    convert = val
                    body_style_tokens.append(('convert', val))
                elif tag == 'body_style':
                    val = int(child[1])
                    body_style = val
                    convert = val
                    body_style_tokens.append(('body_style', val))
        reader.take_all('convert')
        reader.take_all('body_style')

        # Flags
        efs_val = reader.take_value('exclude_from_sim', 'no')
        exclude_from_sim = efs_val == 'yes' if efs_val else False

        in_bom_val = reader.take_value('in_bom', 'yes')
        in_bom = in_bom_val == 'yes' if in_bom_val else True

        on_board_val = reader.take_value('on_board', 'yes')
        on_board = on_board_val == 'yes' if on_board_val else True

        in_pos_files_val = reader.take_value('in_pos_files', 'yes')
        in_pos_files = in_pos_files_val == 'yes' if in_pos_files_val else True

        dnp_val = reader.take_value('dnp', 'no')
        dnp = dnp_val == 'yes' if dnp_val else False

        fa_present, fa_val, _ = reader.take_flag('fields_autoplaced')
        fields_autoplaced = bool(fa_val) if fa_present else False

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        # Properties
        properties = [SymProperty.from_sexp(prop_elem) for prop_elem in reader.take_all('property')]

        # Pins
        pins = [SchSymbolPin.from_sexp(pin_elem) for pin_elem in reader.take_all('pin')]

        # KiCad v11 (20260629) pin_map_override
        from .kicad_pin_maps import PinMapOverride

        pmo_elem = reader.take_last('pin_map_override')
        pin_map_override = PinMapOverride.from_sexp(pmo_elem) if pmo_elem is not None else None

        # Instances
        instances = []
        instances_elem = reader.take_last('instances')
        has_instances = instances_elem is not None
        instances_unknown: List[Any] = []
        if instances_elem:
            ir = SexpReader(instances_elem, start_index=1)
            for project_elem in ir.take_all('project'):
                project_name = unquote_string(project_elem[1]) if len(project_elem) > 1 else ""
                for path_elem in find_all_elements(project_elem, 'path'):
                    instances.append(SchSymbolInstance.from_sexp(project_name, path_elem))
            instances_unknown = ir.remaining()

        return cls(
            lib_id=lib_id, lib_name=lib_name,
            at_x=at_x, at_y=at_y, at_angle=at_angle, mirror=mirror,
            unit=unit, convert=convert, body_style=body_style,
            _body_style_tokens=body_style_tokens,
            _parsed_convert=convert,
            _parsed_body_style=body_style,
            exclude_from_sim=exclude_from_sim,
            in_bom=in_bom, on_board=on_board, in_pos_files=in_pos_files, dnp=dnp,
            fields_autoplaced=fields_autoplaced,
            properties=properties, pins=pins, instances=instances,
            pin_map_override=pin_map_override,
            uuid=uuid,
            _has_empty_uuid=has_empty_uuid,
            _has_instances=has_instances,
            _instances_unknown=instances_unknown,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['symbol', ['lib_id', QuotedString(self.lib_id)]]

        if self.lib_name:
            result.append(['lib_name', QuotedString(self.lib_name)])

        # KiCad's reader requires the angle slot even when zero (drift inventory #1).
        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.mirror:
            result.append(['mirror', self.mirror])

        result.append(['unit', self.unit])

        if (
            self._body_style_tokens is not None
            and self.convert == self._parsed_convert
            and self.body_style == self._parsed_body_style
        ):
            if self._body_style_tokens != [('convert', 1)]:
                for tag, val in self._body_style_tokens:
                    result.append([tag, val])
        elif self._body_style_tokens is not None:
            # Post-parse mutation: emit updated fields without letting a stale
            # sibling alias override them on re-parse.
            body_style_changed = self.body_style != self._parsed_body_style
            convert_changed = self.convert != self._parsed_convert
            if body_style_changed and convert_changed:
                if self.body_style is not None:
                    result.append(['body_style', self.body_style])
                    if self.convert != self.body_style:
                        result.append(['convert', self.convert])
                elif self.convert != 1:
                    result.append(['convert', self.convert])
            elif body_style_changed:
                if self.body_style is not None:
                    result.append(['body_style', self.body_style])
                elif self.convert != 1:
                    result.append(['convert', self.convert])
            elif self.body_style is not None:
                result.append(['body_style', self.convert])
            elif self.convert != 1:
                result.append(['convert', self.convert])
        else:
            if self.body_style is not None:
                result.append(['body_style', self.body_style])
                if self.convert != self.body_style:
                    result.append(['convert', self.convert])
            elif self.convert != 1:
                result.append(['convert', self.convert])

        result.append(['exclude_from_sim', 'yes' if self.exclude_from_sim else 'no'])
        result.append(['in_bom', 'yes' if self.in_bom else 'no'])
        result.append(['on_board', 'yes' if self.on_board else 'no'])
        result.append(['in_pos_files', 'yes' if self.in_pos_files else 'no'])
        result.append(['dnp', 'yes' if self.dnp else 'no'])

        if self.fields_autoplaced:
            result.append(['fields_autoplaced', 'yes'])

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        for prop in self.properties:
            result.append(prop.to_sexp())

        for pin in self.pins:
            result.append(pin.to_sexp())

        if self.pin_map_override is not None:
            result.append(self.pin_map_override.to_sexp())

        # Instances
        if self.instances or self._has_instances or self._instances_unknown:
            instances_elem: list = ['instances']
            by_project: Dict[str, list] = {}
            for inst in self.instances:
                if inst.project not in by_project:
                    by_project[inst.project] = []
                by_project[inst.project].append(inst)

            for project_name, project_instances in by_project.items():
                project_elem: list = ['project', QuotedString(project_name)]
                for inst in project_instances:
                    path_elem: list = ['path', QuotedString(inst.path)]
                    path_elem.append(['reference', QuotedString(inst.reference)])
                    path_elem.append(['unit', inst.unit])
                    for variant in inst.variants:
                        path_elem.append(variant.to_sexp())
                    append_unclaimed(path_elem, inst._unknown_sexp)
                    project_elem.append(path_elem)
                instances_elem.append(project_elem)

            append_unclaimed(instances_elem, self._instances_unknown)
            result.append(instances_elem)

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    # Convenience properties
    @property
    def reference(self) -> str:
        """Get reference designator from properties."""
        return self.get_property_value(StandardPropertyKey.REFERENCE)

    @property
    def value(self) -> str:
        """Get value from properties."""
        return self.get_property_value(StandardPropertyKey.VALUE)

    @property
    def footprint(self) -> str:
        """Get footprint from properties."""
        return self.get_property_value(StandardPropertyKey.FOOTPRINT)

    @public_api
    def get_property_object(self, key: str | StandardPropertyKey):
        """Get a property object by key."""
        key_text = str(key)
        for prop in self.properties:
            if prop.key == key_text:
                return prop
        return None

    @public_api
    def get_property(self, key: str | StandardPropertyKey) -> Optional[str]:
        """Get property value by key."""
        prop = self.get_property_object(key)
        return prop.value if prop is not None else None

    @public_api
    def get_property_value(
        self,
        key: str | StandardPropertyKey,
        default: str = "",
    ) -> str:
        """Get property value by key, returning default when absent."""
        value = self.get_property(key)
        return value if value is not None else default

    @public_api
    def set_property_value(
        self,
        key: str | StandardPropertyKey,
        value: str,
        *,
        create: bool = False,
    ) -> bool:
        """Set property value. Returns True if a property was updated or created."""
        prop = self.get_property_object(key)
        if prop is not None:
            prop.value = value
            return True
        if create:
            self.upsert_property(key, value)
            return True
        return False

    @public_api
    def upsert_property(
        self,
        key: str | StandardPropertyKey,
        value: str,
        *,
        property_id: int | PropertyId | None = None,
    ):
        """Create or update a property and return the property object."""
        from .kicad_sym_property import SymProperty

        prop = self.get_property_object(key)
        if prop is not None:
            prop.value = value
            return prop
        key_text = str(key)
        if property_id is None:
            property_id = standard_property_id_for_key(key_text)
        if property_id is None:
            property_id = _next_user_property_id(self.properties)
        prop = SymProperty(key_text, value, id=int(property_id))
        self.properties.append(prop)
        return prop

    @public_api
    def remove_property(self, key: str | StandardPropertyKey) -> bool:
        """Remove a property by key name."""
        key_text = str(key)
        for index, prop in enumerate(self.properties):
            if prop.key == key_text:
                del self.properties[index]
                return True
        return False

    @public_api
    def iter_properties(self) -> Iterator[object]:
        """Iterate over symbol instance properties."""
        return iter(self.properties)

    # ------------------------------------------------------------------
    # Variant override write API
    # ------------------------------------------------------------------

    def _find_instance(
        self,
        instance_path: Optional[str] = None,
        project: Optional[str] = None,
    ) -> SchSymbolInstance:
        """Locate the SchSymbolInstance to mutate.

        - If ``instance_path`` is given, match it exactly (and narrow by
          ``project`` if supplied).
        - Otherwise, if exactly one instance matches the (optional)
          project filter, use it.
        - Otherwise, raise ValueError so the caller can disambiguate.
        """
        candidates = [
            inst for inst in self.instances
            if (project is None or inst.project == project)
            and (instance_path is None or inst.path == instance_path)
        ]
        if not candidates:
            raise ValueError(
                f"no symbol instance matches project={project!r}, "
                f"instance_path={instance_path!r} on lib_id={self.lib_id!r}"
            )
        if len(candidates) > 1:
            paths = [(c.project, c.path) for c in candidates]
            raise ValueError(
                f"multiple symbol instances matched ({len(candidates)}); "
                f"pass instance_path= and/or project= to disambiguate. "
                f"Candidates: {paths}"
            )
        return candidates[0]

    def set_variant_override(
        self,
        name: str,
        *,
        dnp: Optional[bool] = None,
        exclude_from_sim: Optional[bool] = None,
        in_bom: Optional[bool] = None,
        on_board: Optional[bool] = None,
        in_pos_files: Optional[bool] = None,
        fields: Optional[Dict[str, str]] = None,
        instance_path: Optional[str] = None,
        project: Optional[str] = None,
        replace_fields: bool = False,
    ) -> SchSymbolInstanceVariant:
        """Add or update a per-variant override on a symbol instance.

        Each ``Optional[bool]`` parameter mirrors the variant block's
        elidable scalar tokens (``dnp``, ``exclude_from_sim``, ``in_bom``,
        ``on_board``, ``in_pos_files``); leave at ``None`` to preserve
        the existing override (or omit the token entirely on a new one).
        Pass ``True``/``False`` to set explicitly.

        ``fields`` is merged into the variant's field list by default
        (existing keys updated in place, new keys appended). Pass
        ``replace_fields=True`` together with ``fields`` to replace the
        entire field list. Pass ``fields={}`` with ``replace_fields=True``
        to clear all field overrides.

        Returns the affected ``SchSymbolInstanceVariant``.
        """
        inst = self._find_instance(instance_path=instance_path, project=project)
        existing = next((v for v in inst.variants if v.name == name), None)
        if existing is None:
            existing = SchSymbolInstanceVariant(name=name)
            inst.variants.append(existing)

        if dnp is not None:
            existing.dnp = dnp
        if exclude_from_sim is not None:
            existing.exclude_from_sim = exclude_from_sim
        if in_bom is not None:
            existing.in_bom = in_bom
        if on_board is not None:
            existing.on_board = on_board
        if in_pos_files is not None:
            existing.in_pos_files = in_pos_files

        if fields is not None or replace_fields:
            incoming = dict(fields) if fields else {}
            if replace_fields:
                existing.fields = [(k, v) for k, v in incoming.items()]
            else:
                # Merge: update in-place where keys match, append the rest.
                seen: set = set()
                merged: List[tuple] = []
                for fname, fvalue in existing.fields:
                    if fname in incoming:
                        merged.append((fname, incoming[fname]))
                        seen.add(fname)
                    else:
                        merged.append((fname, fvalue))
                for fname, fvalue in incoming.items():
                    if fname not in seen:
                        merged.append((fname, fvalue))
                existing.fields = merged

        return existing

    def remove_variant_override(
        self,
        name: str,
        *,
        instance_path: Optional[str] = None,
        project: Optional[str] = None,
    ) -> bool:
        """Drop the variant override named ``name`` from the matching
        instance. Returns ``True`` if a block was removed."""
        inst = self._find_instance(instance_path=instance_path, project=project)
        before = len(inst.variants)
        inst.variants = [v for v in inst.variants if v.name != name]
        return len(inst.variants) != before


def _next_user_property_id(properties: list) -> int:
    max_id = max((int(prop.id) for prop in properties), default=int(PropertyId.USER_START) - 1)
    return max(max_id + 1, int(PropertyId.USER_START))
