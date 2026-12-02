"""
KiCad Schematic Hierarchical Sheet

Hierarchical sheet symbols and pins for multi-sheet designs.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Iterator, List, Optional, Tuple

from ._api_markers import public_api
from .kicad_defaults import (
    KICAD_DEFAULT_SHEET_HEIGHT_MM,
    KICAD_DEFAULT_SHEET_WIDTH_MM,
)
from .kicad_sexpr import QuotedString
from .kicad_sexp_preserve import SexpReader, append_unclaimed, parse_uuid_field, append_custom_properties, take_custom_properties
from .kicad_base import (
    find_all_elements,
    unquote_string,
)
from .kicad_primitives import Stroke, Effects
from .kicad_sch_enums import LabelShape, StandardSheetPropertyKey
from .kicad_sch_symbol import SchSymbolInstanceVariant


@dataclass
class SchSheetPin:
    """Pin on a hierarchical sheet symbol."""
    name: str = ""
    shape: LabelShape = LabelShape.INPUT
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    effects: Optional[Effects] = None
    uuid: str = ""

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchSheetPin':
        """Parse from (pin "name" TYPE (at X Y A) ...)."""
        name = unquote_string(sexp[1]) if len(sexp) > 1 else ""

        shape_str = sexp[2] if len(sexp) > 2 and isinstance(sexp[2], str) else "input"
        try:
            shape = LabelShape(shape_str)
        except ValueError:
            shape = LabelShape.INPUT

        start_idx = 3 if len(sexp) > 2 and isinstance(sexp[2], str) else 2
        reader = SexpReader(sexp, start_index=start_idx)

        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0
        at_angle = float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['pin', effects_elem]) if effects_elem is not None else Effects()
        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        return cls(
            name=name, shape=shape,
            at_x=at_x, at_y=at_y, at_angle=at_angle,
            effects=effects, uuid=uuid,
            _has_empty_uuid=has_empty_uuid,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['pin', QuotedString(self.name), self.shape.value]

        result.append(['at', self.at_x, self.at_y, self.at_angle])

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        if self.effects:
            result.append(self.effects.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchSheetProperty:
    """Property on a hierarchical sheet (like Sheetname, Sheetfile)."""
    key: str = ""
    value: str = ""
    at_x: float = 0.0
    at_y: float = 0.0
    at_angle: float = 0.0
    show_name: bool = False
    do_not_autoplace: bool = False
    hide: bool = False
    effects: Optional[Effects] = None

    id: Optional[int] = field(default=None, kw_only=True)
    _show_name_explicit_no: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _do_not_autoplace_explicit_no: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _hide_on_self: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _hide_explicit_no: bool = field(default=False, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchSheetProperty':
        """Parse from (property "key" "value" (at X Y A) ...)."""
        key = unquote_string(sexp[1]) if len(sexp) > 1 else ""
        value = unquote_string(sexp[2]) if len(sexp) > 2 else ""
        reader = SexpReader(sexp, start_index=3)

        id_val = reader.take_value('id')
        prop_id = int(id_val) if id_val is not None else None

        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0
        at_angle = float(at_elem[3]) if at_elem and len(at_elem) > 3 else 0.0

        sn_present, sn_val, _ = reader.take_flag('show_name')
        show_name = bool(sn_val) if sn_present else False
        show_name_explicit_no = bool(sn_present and sn_val is False)

        dna_present, dna_val, _ = reader.take_flag('do_not_autoplace')
        do_not_autoplace = bool(dna_val) if dna_present else False
        do_not_autoplace_explicit_no = bool(dna_present and dna_val is False)

        effects_elem = reader.take_last('effects')
        effects = Effects.from_sexp(['property', effects_elem]) if effects_elem is not None else Effects()

        hide_present, hide_val, _ = reader.take_flag('hide')
        hide_on_self = bool(hide_present and hide_val)
        hide_explicit_no = bool(hide_present and hide_val is False)
        hide = hide_on_self or (effects is not None and effects.hide)

        return cls(
            key=key, value=value,
            at_x=at_x, at_y=at_y, at_angle=at_angle,
            show_name=show_name,
            do_not_autoplace=do_not_autoplace,
            hide=hide,
            effects=effects,
            id=prop_id,
            _show_name_explicit_no=show_name_explicit_no,
            _do_not_autoplace_explicit_no=do_not_autoplace_explicit_no,
            _hide_on_self=hide_on_self,
            _hide_explicit_no=hide_explicit_no,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result = ['property', QuotedString(self.key), QuotedString(self.value)]

        if self.id is not None:
            result.append(['id', self.id])

        result.append(['at', self.at_x, self.at_y, self.at_angle])

        nested_hide = self.effects is not None and self.effects.hide and not self._hide_on_self
        if self.hide and not nested_hide:
            result.append(['hide', 'yes'])
        elif not self.hide and self._hide_explicit_no:
            result.append(['hide', 'no'])

        if self.show_name:
            result.append(['show_name', 'yes'])
        elif self._show_name_explicit_no:
            result.append(['show_name', 'no'])

        if self.do_not_autoplace:
            result.append(['do_not_autoplace', 'yes'])
        elif self._do_not_autoplace_explicit_no:
            result.append(['do_not_autoplace', 'no'])

        if self.effects:
            if not self.hide and self.effects.hide:
                result.append(Effects(
                    font=self.effects.font,
                    justify=self.effects.justify,
                    hide=False,
                    href=self.effects.href,
                    _hide_style=self.effects._hide_style,
                    _hide_explicit_no=self.effects._hide_explicit_no,
                    _unknown_sexp=self.effects._unknown_sexp,
                ).to_sexp())
            else:
                result.append(self.effects.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class SchSheetInstance:
    """Per-project sheet instance path emitted inside (sheet (instances ...))."""
    project: str = ""
    path: str = ""
    page: str = ""
    variants: List[SchSymbolInstanceVariant] = field(default_factory=list)
    _has_empty_page: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, project_name: str, path_elem: list) -> 'SchSheetInstance':
        path = unquote_string(path_elem[1]) if len(path_elem) > 1 else ""
        reader = SexpReader(path_elem, start_index=2)
        page_raw = reader.take_value('page')
        page = unquote_string(page_raw) if page_raw is not None else ""
        has_empty_page = page_raw is not None and page == ""
        variants = [SchSymbolInstanceVariant.from_sexp(v)
                    for v in reader.take_all('variant')]
        return cls(
            project=project_name, path=path, page=page, variants=variants,
            _has_empty_page=has_empty_page,
            _unknown_sexp=reader.remaining(),
        )


@public_api
@dataclass
class SchSheet:
    """Hierarchical sheet symbol in a schematic."""
    at_x: float = 0.0
    at_y: float = 0.0
    size_x: float = KICAD_DEFAULT_SHEET_WIDTH_MM
    size_y: float = KICAD_DEFAULT_SHEET_HEIGHT_MM

    # Flags
    exclude_from_sim: bool = False
    in_bom: bool = True
    on_board: bool = True
    dnp: bool = False
    fields_autoplaced: bool = False

    stroke: Stroke = field(default_factory=Stroke)
    fill_color: Optional[Tuple[int, int, int, float]] = None

    uuid: str = ""

    # Properties (Sheetname, Sheetfile, custom)
    properties: List[SchSheetProperty] = field(default_factory=list)

    # Pins connecting to child sheet
    pins: List[SchSheetPin] = field(default_factory=list)

    # Per-project instance paths (with optional variant overrides)
    instances: List[SchSheetInstance] = field(default_factory=list)

    _has_empty_uuid: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _fill_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _has_instances: bool = field(default=False, repr=False, compare=False, kw_only=True)
    _instances_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'SchSheet':
        """Parse from (sheet (at X Y) (size W H) ...)."""
        reader = SexpReader(sexp, start_index=1)
        at_elem = reader.take_last('at')
        at_x = float(at_elem[1]) if at_elem and len(at_elem) > 1 else 0.0
        at_y = float(at_elem[2]) if at_elem and len(at_elem) > 2 else 0.0

        size_elem = reader.take_last('size')
        size_x = (
            float(size_elem[1])
            if size_elem and len(size_elem) > 1
            else KICAD_DEFAULT_SHEET_WIDTH_MM
        )
        size_y = (
            float(size_elem[2])
            if size_elem and len(size_elem) > 2
            else KICAD_DEFAULT_SHEET_HEIGHT_MM
        )

        # Flags
        efs_val = reader.take_value('exclude_from_sim', 'no')
        exclude_from_sim = efs_val == 'yes' if efs_val else False

        in_bom_val = reader.take_value('in_bom', 'yes')
        in_bom = in_bom_val == 'yes' if in_bom_val else True

        on_board_val = reader.take_value('on_board', 'yes')
        on_board = on_board_val == 'yes' if on_board_val else True

        dnp_val = reader.take_value('dnp', 'no')
        dnp = dnp_val == 'yes' if dnp_val else False

        fa_present, fa_val, _ = reader.take_flag('fields_autoplaced')
        fields_autoplaced = bool(fa_val) if fa_present else False

        stroke_elem = reader.take_last('stroke')
        stroke = Stroke.from_sexp(['sheet', stroke_elem]) if stroke_elem is not None else Stroke()

        # Fill color
        fill_color = None
        fill_unknown: List[Any] = []
        fill_elem = reader.take_last('fill')
        if fill_elem:
            fr = SexpReader(fill_elem, start_index=1)
            color_elem = fr.take_last('color')
            if color_elem and len(color_elem) >= 5:
                fill_color = (
                    int(color_elem[1]),
                    int(color_elem[2]),
                    int(color_elem[3]),
                    float(color_elem[4])
                )
            fill_unknown = fr.remaining()

        uuid, has_empty_uuid = parse_uuid_field(reader.take_value('uuid'))

        properties = [SchSheetProperty.from_sexp(prop_elem) for prop_elem in reader.take_all('property')]
        pins = [SchSheetPin.from_sexp(pin_elem) for pin_elem in reader.take_all('pin')]

        instances = []
        instances_elem = reader.take_last('instances')
        has_instances = instances_elem is not None
        instances_unknown: List[Any] = []
        if instances_elem:
            ir = SexpReader(instances_elem, start_index=1)
            for project_elem in ir.take_all('project'):
                project_name = unquote_string(project_elem[1]) if len(project_elem) > 1 else ""
                for path_elem in find_all_elements(project_elem, 'path'):
                    instances.append(SchSheetInstance.from_sexp(project_name, path_elem))
            instances_unknown = ir.remaining()

        return cls(
            at_x=at_x, at_y=at_y,
            size_x=size_x, size_y=size_y,
            exclude_from_sim=exclude_from_sim,
            in_bom=in_bom, on_board=on_board, dnp=dnp,
            fields_autoplaced=fields_autoplaced,
            stroke=stroke, fill_color=fill_color,
            uuid=uuid, properties=properties, pins=pins,
            instances=instances,
            _has_empty_uuid=has_empty_uuid,
            _fill_unknown=fill_unknown,
            _has_instances=has_instances,
            _instances_unknown=instances_unknown,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )

    def to_sexp(self) -> list:
        """Serialize to S-expression list."""
        result: list = ['sheet']
        result.append(['at', self.at_x, self.at_y])
        result.append(['size', self.size_x, self.size_y])

        result.append(['exclude_from_sim', 'yes' if self.exclude_from_sim else 'no'])
        result.append(['in_bom', 'yes' if self.in_bom else 'no'])
        result.append(['on_board', 'yes' if self.on_board else 'no'])
        result.append(['dnp', 'yes' if self.dnp else 'no'])

        if self.fields_autoplaced:
            result.append(['fields_autoplaced', 'yes'])

        result.append(self.stroke.to_sexp())

        if self.fill_color or self._fill_unknown:
            fill_elem: list = ['fill']
            if self.fill_color:
                fill_elem.append(['color', self.fill_color[0], self.fill_color[1],
                                  self.fill_color[2], self.fill_color[3]])
            append_unclaimed(fill_elem, self._fill_unknown)
            result.append(fill_elem)

        if self.uuid or self._has_empty_uuid:
            result.append(['uuid', QuotedString(self.uuid)])

        for prop in self.properties:
            result.append(prop.to_sexp())

        for pin in self.pins:
            result.append(pin.to_sexp())

        # Instance paths
        if self.instances or self._has_instances or self._instances_unknown:
            instances_elem: list = ['instances']
            by_project: dict = {}
            for inst in self.instances:
                by_project.setdefault(inst.project, []).append(inst)
            for project_name, project_instances in by_project.items():
                project_elem: list = ['project', QuotedString(project_name)]
                for inst in project_instances:
                    path_elem: list = ['path', QuotedString(inst.path)]
                    if inst.page or inst._has_empty_page:
                        path_elem.append(['page', QuotedString(inst.page)])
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
    def sheet_name(self) -> str:
        """Get sheet name from properties.

        Pre-9.0 schematics (file format ``20200828`` and older) used
        the spaced keys ``"Sheet name"`` / ``"Sheet file"``; the
        modern format (``20210126`` onward) collapsed them to
        ``"Sheetname"`` / ``"Sheetfile"``. Accept both so the upstream
        QA netlist fixtures (and any older user files) still resolve
        their sub-sheets.
        """
        return self.get_property_value(
            StandardSheetPropertyKey.SHEET_NAME,
            legacy_key=StandardSheetPropertyKey.LEGACY_SHEET_NAME,
        )

    @property
    def sheet_file(self) -> str:
        """Get sheet file from properties (accepts pre-9.0 ``Sheet file``)."""
        return self.get_property_value(
            StandardSheetPropertyKey.SHEET_FILE,
            legacy_key=StandardSheetPropertyKey.LEGACY_SHEET_FILE,
        )

    @public_api
    def get_property_object(
        self,
        key: str | StandardSheetPropertyKey,
        *,
        legacy_key: str | StandardSheetPropertyKey | None = None,
    ) -> SchSheetProperty | None:
        """Get a sheet property object by key."""
        key_text = str(key)
        legacy_key_text = str(legacy_key) if legacy_key is not None else None
        for prop in self.properties:
            if prop.key == key_text or prop.key == legacy_key_text:
                return prop
        return None

    @public_api
    def get_property(self, key: str | StandardSheetPropertyKey) -> Optional[str]:
        """Get property value by key."""
        prop = self.get_property_object(key)
        return prop.value if prop is not None else None

    @public_api
    def get_property_value(
        self,
        key: str | StandardSheetPropertyKey,
        default: str = "",
        *,
        legacy_key: str | StandardSheetPropertyKey | None = None,
    ) -> str:
        """Get property value by key, returning default when absent."""
        prop = self.get_property_object(key, legacy_key=legacy_key)
        return prop.value if prop is not None else default

    @public_api
    def set_property_value(
        self,
        key: str | StandardSheetPropertyKey,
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
        key: str | StandardSheetPropertyKey,
        value: str,
    ) -> SchSheetProperty:
        """Create or update a sheet property and return the property object."""
        prop = self.get_property_object(key)
        if prop is not None:
            prop.value = value
            return prop
        prop = SchSheetProperty(key=str(key), value=value)
        self.properties.append(prop)
        return prop

    @public_api
    def remove_property(self, key: str | StandardSheetPropertyKey) -> bool:
        """Remove a sheet property by key."""
        key_text = str(key)
        for index, prop in enumerate(self.properties):
            if prop.key == key_text:
                del self.properties[index]
                return True
        return False

    @public_api
    def iter_properties(self) -> Iterator[SchSheetProperty]:
        """Iterate over hierarchical sheet properties."""
        return iter(self.properties)
