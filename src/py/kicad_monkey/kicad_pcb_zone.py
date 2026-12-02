"""
KiCad PCB Zone - Zone (copper pour) elements with keepout and placement settings

Zone elements including copper pours, keepout areas, and placement rule areas.
"""

from __future__ import annotations

import math

from dataclasses import dataclass, field
from typing import Any, List, Optional, Tuple, TYPE_CHECKING

if TYPE_CHECKING:
    from .kicad_geometry import BoundingBox, SvgRenderContext

from .kicad_sexpr import QuotedString, SexpList
from .kicad_sexp_preserve import SexpReader, _clone_item, append_unclaimed, preserve_uuid, append_custom_properties, take_custom_properties
from .kicad_base import (
    PlacementSourceType,
    find_element,
    find_all_elements,
    get_value,
    unquote_string,
)
from .kicad_pcb_other import NetRef


@dataclass
class ZonePlacementLink:
    """KiCad v11 (20261018) linked placement rule-area settings: ``(link "<uuid>" ...)``."""

    uuid: str
    placement: Optional[bool] = None
    routing: Optional[bool] = None
    connected_routing: Optional[bool] = None
    other_items: Optional[bool] = None
    group_items: Optional[bool] = None
    locked_items: Optional[bool] = None
    anchor: Optional[str] = None
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'ZonePlacementLink':
        if not isinstance(sexp, list) or len(sexp) < 2 or sexp[0] != 'link':
            raise ValueError("Expected '(link \"<uuid>\" ...)'")
        if not isinstance(sexp[1], str):
            raise ValueError("zone placement link requires a UUID string")
        link_uuid = unquote_string(sexp[1])
        bool_keys = {
            'placement', 'routing', 'connected_routing',
            'other_items', 'group_items', 'locked_items',
        }
        flags: dict[str, Optional[bool]] = {k: None for k in bool_keys}
        anchor: Optional[str] = None
        unknown: List[Any] = []
        for row in sexp[2:]:
            if not isinstance(row, list) or len(row) != 2:
                unknown.append(row)
                continue
            key, val = row
            if not isinstance(key, str) or isinstance(key, QuotedString):
                unknown.append(row)
                continue
            if key in bool_keys:
                if not isinstance(val, str) or isinstance(val, QuotedString) or val not in {'yes', 'no'}:
                    raise ValueError(f"zone placement link {key} requires unquoted yes or no")
                flags[key] = val == 'yes'
            elif key == 'anchor':
                if not isinstance(val, str):
                    raise ValueError("zone placement link anchor requires a string")
                anchor = unquote_string(val)
            else:
                unknown.append(row)
        return cls(
            uuid=link_uuid,
            placement=flags['placement'],
            routing=flags['routing'],
            connected_routing=flags['connected_routing'],
            other_items=flags['other_items'],
            group_items=flags['group_items'],
            locked_items=flags['locked_items'],
            anchor=anchor,
            _unknown_sexp=unknown,
        )

    def to_sexp(self) -> list:
        result: list = ['link', QuotedString(self.uuid)]
        for key in (
            'placement', 'routing', 'connected_routing',
            'other_items', 'group_items', 'locked_items',
        ):
            val = getattr(self, key)
            if val is not None:
                result.append([key, 'yes' if val else 'no'])
        if self.anchor is not None:
            result.append(['anchor', QuotedString(self.anchor)])
        for extra in self._unknown_sexp:
            result.append(extra)
        return result


@dataclass
class ZonePlacement:
    """
    Placement Rule Area settings for multi-channel design.

    Placement Rule Areas are special zones that define regions for automatic
    footprint placement based on schematic hierarchy (sheet names), component
    classes, or groups. Used for replicating multi-channel designs.

    Reference: zone_settings.h lines 152-155
    """
    enabled: bool = False
    source_type: PlacementSourceType = PlacementSourceType.SHEETNAME
    source: str = ""
    # Constructed records are resolved authored inputs. Parsed absence is kept
    # separately so consumers cannot mistake the effective false for a declaration.
    has_enabled: bool = field(default=True, kw_only=True)
    link: Optional[ZonePlacementLink] = field(default=None, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> Optional['ZonePlacement']:
        """
        Parse placement element from zone s-expression.

        Format: (placement (enabled yes/no) (sheetname "value") [(link "<uuid>" ...)])
        """
        declarations = find_all_elements(sexp, 'placement')
        if len(declarations) > 1:
            raise ValueError('zone placement repeated stanzas require qualified ordered interpretation')
        placement_elem = declarations[0] if declarations else None
        if not placement_elem:
            return None

        enabled = False
        has_enabled = False
        source_type = PlacementSourceType.SHEETNAME
        source = ""
        link: Optional[ZonePlacementLink] = None
        source_types = {'sheetname': PlacementSourceType.SHEETNAME,
                        'component_class': PlacementSourceType.COMPONENT_CLASS,
                        'group': PlacementSourceType.GROUP_PLACEMENT}
        # Pinned parseZONE validates each declaration and updates in source order.
        for row in placement_elem[1:]:
            if not isinstance(row, list) or not row:
                raise ValueError("zone placement declaration requires one value")
            key = row[0]
            if not isinstance(key, str) or isinstance(key, QuotedString):
                raise ValueError("zone placement declaration requires a Source keyword")
            if key == 'link':
                link = ZonePlacementLink.from_sexp(row)
                continue
            if len(row) != 2:
                raise ValueError("zone placement declaration requires one value")
            value = row[1]
            if key == 'enabled':
                if not isinstance(value, str) or isinstance(value, QuotedString) or value not in {'yes', 'no'}:
                    raise ValueError("zone placement enabled requires unquoted yes or no")
                enabled, has_enabled = value == 'yes', True
            elif key in source_types:
                if not isinstance(value, str):
                    raise ValueError("zone placement selector requires a Source string")
                source_type, source = source_types[key], unquote_string(value)
            else:
                raise ValueError("unknown zone placement declaration")
        return cls(
            enabled=enabled,
            has_enabled=has_enabled,
            source_type=source_type,
            source=source,
            link=link,
        )

    def to_sexp(self) -> list:
        """Serialize to KiCad s-expression format."""
        result: SexpList = ['placement']
        if self.has_enabled:
            result.append(['enabled', 'yes' if self.enabled else 'no'])

        # Output appropriate source type element
        if self.source_type == PlacementSourceType.SHEETNAME:
            result.append(['sheetname', QuotedString(self.source)])
        elif self.source_type == PlacementSourceType.COMPONENT_CLASS:
            result.append(['component_class', QuotedString(self.source)])
        elif self.source_type == PlacementSourceType.GROUP_PLACEMENT:
            result.append(['group', QuotedString(self.source)])

        if self.link is not None:
            result.append(self.link.to_sexp())

        return result


@dataclass
class Keepout:
    """Keepout zone settings."""
    tracks: str = "not_allowed"
    vias: str = "not_allowed"
    pads: str = "not_allowed"
    copperpour: str = "not_allowed"
    footprints: str = "not_allowed"

    @classmethod
    def from_sexp(cls, sexp: list) -> Optional['Keepout']:
        declarations = find_all_elements(sexp, 'keepout')
        if not declarations:
            return None
        values = dict(tracks='not_allowed', vias='not_allowed', pads='allowed',
                      copperpour='not_allowed', footprints='allowed')
        # Pinned parseZONE resets the two newer defaults at each keepout
        # stanza, then updates every authored restriction in source order.
        for declaration in declarations:
            values.update(pads='allowed', footprints='allowed')
            for row in declaration[1:]:
                if (not isinstance(row, list) or len(row) != 2
                    or not isinstance(row[0], str) or isinstance(row[0], QuotedString)
                    or row[0] not in values or not isinstance(row[1], str)
                    or isinstance(row[1], QuotedString)
                    or row[1] not in {'allowed', 'not_allowed'}):
                    raise ValueError('keepout requires known restriction and allowed/not_allowed atom')
                values[row[0]] = row[1]
        return cls(**values)

    def to_sexp(self) -> list:
        return ['keepout',
                ['tracks', self.tracks],
                ['vias', self.vias],
                ['pads', self.pads],
                ['copperpour', self.copperpour],
                ['footprints', self.footprints]]


def _parse_zone_pts(pts_elem: Optional[list]) -> Tuple[List[Tuple[float, float]], List[list]]:
    """Parse ``(pts ...)`` returning ``(xy_points, pts_segments)``.

    When the polygon contains only ``(xy x y)`` children, ``pts_segments`` is
    left empty for zero overhead. When ``(arc ...)`` or other non-``xy``
    children appear, ``pts_segments`` retains the exact ordered child list so
    round-trip preserves curved edges verbatim.
    """
    points: List[Tuple[float, float]] = []
    if not pts_elem:
        return points, []
    pts_segments: List[list] = []
    has_non_xy = False
    for child in pts_elem[1:]:
        if not isinstance(child, list) or not child:
            has_non_xy = True
            pts_segments.append(_clone_item(child))
            continue
        if child[0] == 'xy' and len(child) >= 3:
            points.append((float(child[1]), float(child[2])))
        else:
            has_non_xy = True
        pts_segments.append(_clone_item(child))
    return points, (pts_segments if has_non_xy else [])


@dataclass
class ZonePolygon:
    """A polygon within a zone."""
    points: List[Tuple[float, float]] = field(default_factory=list)
    pts_segments: List[list] = field(default_factory=list, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'ZonePolygon':
        reader = SexpReader(sexp)
        pts_elem = reader.take_last('pts')
        points, pts_segments = _parse_zone_pts(pts_elem)
        return cls(points=points, pts_segments=pts_segments, _unknown_sexp=reader.remaining())

    def to_sexp(self) -> list:
        if self.pts_segments:
            pts = ['pts'] + [_clone_item(seg) for seg in self.pts_segments]
        else:
            pts = ['pts'] + [['xy', p[0], p[1]] for p in self.points]
        result: SexpList = ['polygon', pts]
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class FilledPolygon:
    """A filled polygon within a zone."""
    layer: str
    island: bool = False
    points: List[Tuple[float, float]] = field(default_factory=list)
    pts_segments: List[list] = field(default_factory=list, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)

    @classmethod
    def from_sexp(cls, sexp: list) -> 'FilledPolygon':
        reader = SexpReader(sexp)
        layer = unquote_string(reader.take_value('layer', ''))
        declarations = reader.take_all('island')
        if len(declarations) > 1:
            raise ValueError('filled polygon repeated island forms are not qualified Source grammar')
        island = False
        if declarations:
            declaration = declarations[0]
            if len(declaration) == 1:
                island = True
            elif (len(declaration) == 2 and isinstance(declaration[1], str)
                and not isinstance(declaration[1], QuotedString)
                and declaration[1] in {'yes', 'no', 'true', 'false'}):
                island = declaration[1] in {'yes', 'true'}
            else:
                raise ValueError('filled polygon island requires one known boolean atom or bare form')
        pts_elem = reader.take_last('pts')
        points, pts_segments = _parse_zone_pts(pts_elem)
        return cls(
            layer=layer,
            island=island,
            points=points,
            pts_segments=pts_segments,
            _unknown_sexp=reader.remaining(),
        )

    def to_sexp(self) -> list:
        if self.pts_segments:
            pts = ['pts'] + [_clone_item(seg) for seg in self.pts_segments]
        else:
            pts = ['pts'] + [['xy', p[0], p[1]] for p in self.points]
        result: SexpList = ['filled_polygon', ['layer', QuotedString(self.layer)]]
        if self.island:
            # KiCad emits `(island)` as a single-element sub-list, NOT
            # a bare `island` token (the latter would confuse the parser).
            result.append(['island'])
        result.append(pts)
        append_unclaimed(result, self._unknown_sexp)
        return result


@dataclass
class Zone:
    """Zone (copper pour) element.

    KiCad zones may carry their layer assignment as either ``(layer "X")``
    (single layer) or ``(layers "A" "B" ...)`` (multi-layer / wildcard
    form, e.g. ``"*.Cu"``). The plural form is REQUIRED for multi-layer
    or wildcard zones — kicad-cli SEGFAULTs (rc 0xC0000005) on parse if
    a multi-layer source is round-tripped to a singular ``(layer "")``
    that drops the layer assignment.

    We preserve the source form via ``layers_plural``: when True (parsed
    from ``(layers ...)``), emit plural; else emit singular ``(layer ...)``.
    The ``layer`` attribute stays as a single-string back-compat shim
    returning the first layer.
    """
    net: NetRef = field(default_factory=NetRef)
    has_explicit_net_name: bool = False
    layers: List[str] = field(default_factory=list)
    layers_plural: bool = False
    locked: bool = False
    uuid: Optional[str] = None
    name: Optional[str] = None
    hatch_style: str = "edge"
    hatch_pitch: float = 0.5
    # KiCad emits `(priority N)` only when N > 0
    # (pcb_io_kicad_sexpr.cpp:2954). Default 0.
    priority: int = 0
    connect_pads_clearance: float = 0.5
    min_thickness: float = 0.25
    filled_areas_thickness: bool = False
    fill_enabled: bool = False
    thermal_gap: float = 0.5
    thermal_bridge_width: float = 0.5
    island_removal_mode: Optional[int] = None
    island_area_min: Optional[float] = None
    keepout: Optional[Keepout] = None
    placement: Optional[ZonePlacement] = None  # Placement Rule Area settings
    # Per-layer (property ...) blocks emitted by KiCad after the fill
    # block when ZONE_LAYER_PROPERTIES::hatching_offset has a value.
    # See PCB_IO_KICAD_SEXPR::format(ZONE_LAYER_PROPERTIES&) at
    # pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr.cpp:3139. Each entry
    # is (layer_name, (offset_x, offset_y)).
    layer_properties: List[Tuple[str, Tuple[float, float]]] = field(default_factory=list)
    polygons: List[ZonePolygon] = field(default_factory=list)
    filled_polygons: List[FilledPolygon] = field(default_factory=list)
    connect_pads_mode: Optional[str] = field(default=None, kw_only=True)
    # KiCad 9/10 zone fill options (Issue #95: corner smoothing + hatch fill)
    fill_mode: Optional[str] = field(default=None, kw_only=True)
    fill_smoothing: Optional[str] = field(default=None, kw_only=True)
    fill_smoothing_radius: Optional[float] = field(default=None, kw_only=True)
    hatch_thickness: Optional[float] = field(default=None, kw_only=True)
    hatch_gap: Optional[float] = field(default=None, kw_only=True)
    hatch_orientation: Optional[float] = field(default=None, kw_only=True)
    hatch_smoothing_level: Optional[int] = field(default=None, kw_only=True)
    hatch_smoothing_value: Optional[float] = field(default=None, kw_only=True)
    hatch_border_algorithm: Optional[str] = field(default=None, kw_only=True)
    hatch_min_hole_area: Optional[float] = field(default=None, kw_only=True)
    # Teardrop zone attribute: (attr (teardrop (type padvia|track_end)))
    attr_teardrop_type: Optional[str] = field(default=None, kw_only=True)
    _has_net: bool = field(default=True, repr=False, compare=False, kw_only=True)
    _has_filled_areas_thickness: bool = field(default=True, repr=False, compare=False, kw_only=True)
    _fill_unknown: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    custom_properties: dict[str, str] = field(default_factory=dict, kw_only=True)
    _unknown_sexp: List[Any] = field(default_factory=list, repr=False, compare=False, kw_only=True)
    _raw_sexp: Optional[list] = field(default=None, repr=False)

    @property
    def layer(self) -> str:
        """First layer name, or empty string. Back-compat shim for callers
        that treated zones as single-layer."""
        return self.layers[0] if self.layers else ""

    @layer.setter
    def layer(self, value: str) -> None:
        self.layers = [value] if value else []
        self.layers_plural = False

    @classmethod
    def from_sexp(cls, sexp: list) -> 'Zone':
        reader = SexpReader(sexp)
        hatch = reader.take_last('hatch')
        connect_pads_mode = None
        connect_pads_clearance = 0.5
        for declaration in reader.take_all('connect_pads'):
            for value in declaration[1:]:
                if isinstance(value, str) and not isinstance(value, QuotedString):
                    if value not in {'yes', 'no', 'thru_hole_only'}:
                        raise ValueError('zone connect_pads requires a known mode atom')
                    connect_pads_mode = value
                elif (isinstance(value, list) and len(value) == 2
                    and value[0] == 'clearance' and not isinstance(value[0], QuotedString)
                    and isinstance(value[1], (int, float)) and not isinstance(value[1], bool)
                    and math.isfinite(value[1])):
                    connect_pads_clearance = float(value[1])
                else:
                    raise ValueError('zone connect_pads requires a finite numeric clearance child')

        net_elem = reader.take_last('net')
        has_net = net_elem is not None
        raw_net = net_elem[1] if net_elem and len(net_elem) > 1 else 0

        explicit_net_name_raw = reader.take_last('net_name')
        explicit_net_name = unquote_string(explicit_net_name_raw[1]) if explicit_net_name_raw and len(explicit_net_name_raw) > 1 else ''
        has_net_name = explicit_net_name_raw is not None
        net = NetRef.from_raw_token(raw_net, explicit_name=explicit_net_name)

        # Layer assignment: try plural `(layers "A" "B" ...)` first, then
        # fall back to singular `(layer "X")`. Multi-layer / wildcard zones
        # use the plural form; round-tripping requires preserving it.
        layers_elem = reader.take_last('layers')
        single_layer_elem = reader.take_last('layer')
        if layers_elem and len(layers_elem) > 1:
            layers_list = [unquote_string(tok) for tok in layers_elem[1:]]
            layers_plural = True
        else:
            single = unquote_string(single_layer_elem[1]) if single_layer_elem and len(single_layer_elem) > 1 else ''
            layers_list = [single] if single else []
            layers_plural = False

        polygons = [ZonePolygon.from_sexp(p) for p in reader.take_all('polygon')]
        filled_polygons = [FilledPolygon.from_sexp(p) for p in reader.take_all('filled_polygon')]

        # Parse keepout settings (strict validation preserved)
        keepout = Keepout.from_sexp(sexp)
        reader.take_all('keepout')

        # Parse placement rule area settings (strict validation preserved)
        placement = ZonePlacement.from_sexp(sexp)
        reader.take_all('placement')

        # Parse (fill ...) via nested SexpReader so corner smoothing, hatch
        # parameters, and any future KiCad 11 fill children survive round-trip.
        fill_r = reader.take_reader('fill')
        fill_enabled = False
        thermal_gap = 0.5
        thermal_bridge_width = 0.5
        island_removal_mode: Optional[int] = None
        island_area_min: Optional[float] = None
        fill_mode: Optional[str] = None
        fill_smoothing: Optional[str] = None
        fill_smoothing_radius: Optional[float] = None
        hatch_thickness: Optional[float] = None
        hatch_gap: Optional[float] = None
        hatch_orientation: Optional[float] = None
        hatch_smoothing_level: Optional[int] = None
        hatch_smoothing_value: Optional[float] = None
        hatch_border_algorithm: Optional[str] = None
        hatch_min_hole_area: Optional[float] = None
        fill_unknown: List[Any] = []
        if fill_r is not None:
            fill_enabled = fill_r.take_bare_atom('yes')
            # Legacy invalid `(fill no ...)` must normalize away `'no'`
            # (pcb_io_kicad_sexpr_parser.cpp rejects bare `no`).
            fill_r.take_bare_atom('no')
            mode_raw = fill_r.take_value('mode')
            if mode_raw is not None:
                fill_mode = unquote_string(mode_raw)
            thermal_gap = float(fill_r.take_value('thermal_gap', 0.5))
            thermal_bridge_width = float(fill_r.take_value('thermal_bridge_width', 0.5))
            island_mode_raw = fill_r.take_value('island_removal_mode')
            if island_mode_raw is not None:
                island_removal_mode = int(island_mode_raw)
            island_min_raw = fill_r.take_value('island_area_min')
            if island_min_raw is not None:
                island_area_min = float(island_min_raw)
            smoothing_raw = fill_r.take_value('smoothing')
            if smoothing_raw is not None:
                fill_smoothing = unquote_string(smoothing_raw)
            radius_raw = fill_r.take_value('radius')
            if radius_raw is not None:
                fill_smoothing_radius = float(radius_raw)
            ht_raw = fill_r.take_value('hatch_thickness')
            if ht_raw is not None:
                hatch_thickness = float(ht_raw)
            hg_raw = fill_r.take_value('hatch_gap')
            if hg_raw is not None:
                hatch_gap = float(hg_raw)
            ho_raw = fill_r.take_value('hatch_orientation')
            if ho_raw is not None:
                hatch_orientation = float(ho_raw)
            hsl_raw = fill_r.take_value('hatch_smoothing_level')
            if hsl_raw is not None:
                hatch_smoothing_level = int(hsl_raw)
            hsv_raw = fill_r.take_value('hatch_smoothing_value')
            if hsv_raw is not None:
                hatch_smoothing_value = float(hsv_raw)
            hba_raw = fill_r.take_value('hatch_border_algorithm')
            if hba_raw is not None:
                hatch_border_algorithm = unquote_string(hba_raw)
            hmha_raw = fill_r.take_value('hatch_min_hole_area')
            if hmha_raw is not None:
                hatch_min_hole_area = float(hmha_raw)
            fill_unknown = fill_r.remaining()

        # Parse (attr (teardrop (type padvia|track_end))) when present; leave
        # any unrecognized (attr ...) forms unclaimed for lossless round-trip.
        attr_teardrop_type: Optional[str] = None
        for idx in range(1, len(sexp)):
            elem = sexp[idx]
            if (
                not reader.is_claimed(idx)
                and isinstance(elem, list)
                and len(elem) == 2
                and elem[0] == 'attr'
                and isinstance(elem[1], list)
                and len(elem[1]) == 2
                and elem[1][0] == 'teardrop'
                and isinstance(elem[1][1], list)
                and len(elem[1][1]) == 2
                and elem[1][1][0] == 'type'
            ):
                attr_teardrop_type = unquote_string(elem[1][1][1])
                reader.claim(idx)

        # Per-layer (property ...) blocks with (hatch_position (xy ...)).
        # Only claim property elements we actually model; other property forms
        # remain in `_unknown_sexp`.
        layer_properties: List[Tuple[str, Tuple[float, float]]] = []
        for idx in range(1, len(sexp)):
            if reader.is_claimed(idx):
                continue
            prop_elem = sexp[idx]
            if isinstance(prop_elem, list) and prop_elem and prop_elem[0] == 'property':
                hp_elem = find_element(prop_elem, 'hatch_position')
                if hp_elem:
                    xy_elem = find_element(hp_elem, 'xy')
                    if xy_elem and len(xy_elem) >= 3:
                        layer_name = unquote_string(get_value(prop_elem, 'layer', ''))
                        layer_properties.append(
                            (layer_name, (float(xy_elem[1]), float(xy_elem[2])))
                        )
                        reader.claim(idx)

        locked_present, locked_val, _ = reader.take_flag('locked')
        locked = bool(locked_val) if locked_present else False

        zone_name_raw = reader.take_value('name')
        zone_name = unquote_string(zone_name_raw) if zone_name_raw is not None else None
        if zone_name == '':
            zone_name = None

        fat_elem = reader.take_last('filled_areas_thickness')
        has_fat = fat_elem is not None
        filled_areas_thickness = (
            unquote_string(fat_elem[1]).lower() == 'yes'
            if fat_elem and len(fat_elem) > 1
            else False
        )

        priority = int(reader.take_value('priority', 0))
        min_thickness = float(reader.take_value('min_thickness', 0.25))
        uuid = preserve_uuid(reader.take_value('uuid'))

        instance = cls(
            net=net,
            has_explicit_net_name=has_net_name,
            layers=layers_list,
            layers_plural=layers_plural,
            locked=locked,
            uuid=uuid,
            name=zone_name,
            hatch_style=hatch[1] if hatch and len(hatch) > 1 else 'edge',
            hatch_pitch=float(hatch[2]) if hatch and len(hatch) > 2 else 0.5,
            priority=priority,
            connect_pads_clearance=connect_pads_clearance,
            connect_pads_mode=connect_pads_mode,
            min_thickness=min_thickness,
            filled_areas_thickness=filled_areas_thickness,
            fill_enabled=fill_enabled,
            thermal_gap=thermal_gap,
            thermal_bridge_width=thermal_bridge_width,
            island_removal_mode=island_removal_mode,
            island_area_min=island_area_min,
            keepout=keepout,
            placement=placement,
            layer_properties=layer_properties,
            polygons=polygons,
            filled_polygons=filled_polygons,
            fill_mode=fill_mode,
            fill_smoothing=fill_smoothing,
            fill_smoothing_radius=fill_smoothing_radius,
            hatch_thickness=hatch_thickness,
            hatch_gap=hatch_gap,
            hatch_orientation=hatch_orientation,
            hatch_smoothing_level=hatch_smoothing_level,
            hatch_smoothing_value=hatch_smoothing_value,
            hatch_border_algorithm=hatch_border_algorithm,
            hatch_min_hole_area=hatch_min_hole_area,
            attr_teardrop_type=attr_teardrop_type,
            _has_net=has_net,
            _has_filled_areas_thickness=has_fat,
            _fill_unknown=fill_unknown,
            custom_properties=take_custom_properties(reader),
            _unknown_sexp=reader.remaining(),
            _raw_sexp=sexp
        )
        return instance

    def to_sexp(self) -> list:
        result: SexpList = ['zone']
        if self._has_net or (self.net.ordinal is not None and self.net.ordinal != 0) or self.net.name:
            net_elem = self.net.to_inline_net_sexp()
            if net_elem:
                result.append(net_elem)
        # Preserve `(net_name "")` even when the name is empty — KiCad
        # emits the empty form when the source had it.
        if self.has_explicit_net_name:
            result.append(['net_name', QuotedString(self.net.name)])
        # Per pcb_io_kicad_sexpr.cpp:2917, (locked yes) is emitted before
        # the layers block.
        if self.locked:
            result.append(['locked', 'yes'])
        # Emit plural `(layers ...)` when the source used plural form OR
        # when more than one layer is present. Otherwise emit singular.
        if self.layers_plural or len(self.layers) > 1:
            result.append(['layers'] + [QuotedString(layer) for layer in self.layers])
        else:
            result.append(['layer', QuotedString(self.layer)])
        if self.uuid is not None:
            result.append(['uuid', QuotedString(self.uuid)])
        # Per pcb_io_kicad_sexpr.cpp:2935-2936, (name "...") sits between
        # uuid and hatch (zone names are typically used by keepout areas).
        if self.name:
            result.append(['name', QuotedString(self.name)])
        result.append(['hatch', self.hatch_style, self.hatch_pitch])

        if self.priority > 0:
            result.append(['priority', self.priority])

        # Teardrop zone attribute
        if self.attr_teardrop_type is not None:
            result.append(['attr', ['teardrop', ['type', self.attr_teardrop_type]]])

        # Add keepout settings if present
        if self.keepout:
            result.append(self.keepout.to_sexp())

        # Add placement rule area settings if present
        if self.placement:
            result.append(self.placement.to_sexp())

        connect_pads: SexpList = ['connect_pads']
        if self.connect_pads_mode is not None:
            if self.connect_pads_mode not in {'yes', 'no', 'thru_hole_only'}:
                raise ValueError('zone connect_pads requires a known mode atom')
            connect_pads.append(self.connect_pads_mode)
        connect_pads.append(['clearance', self.connect_pads_clearance])
        result.append(connect_pads)
        result.append(['min_thickness', self.min_thickness])
        if self._has_filled_areas_thickness or self.filled_areas_thickness:
            result.append(['filled_areas_thickness', 'yes' if self.filled_areas_thickness else 'no'])

        # Per pcb_io_kicad_sexpr.cpp:3247-3251, KiCad prints "(fill" and
        # appends a bare "yes" token only when the zone is filled. The parser
        # (pcb_io_kicad_sexpr_parser.cpp, case T_fill) has no "no" case, so
        # emitting `(fill no ...)` produces a board KiCad refuses to load.
        fill_elem: SexpList = ['fill']
        if not self.keepout and self.fill_enabled:
            fill_elem.append('yes')
        if self.fill_mode is not None:
            fill_elem.append(['mode', self.fill_mode])
        if self.island_removal_mode is not None:
            fill_elem.append(['island_removal_mode', self.island_removal_mode])
        if self.island_area_min is not None:
            fill_elem.append(['island_area_min', self.island_area_min])
        fill_elem.append(['thermal_gap', self.thermal_gap])
        fill_elem.append(['thermal_bridge_width', self.thermal_bridge_width])
        if self.fill_smoothing is not None:
            fill_elem.append(['smoothing', self.fill_smoothing])
        if self.fill_smoothing_radius is not None:
            fill_elem.append(['radius', self.fill_smoothing_radius])
        if self.hatch_thickness is not None:
            fill_elem.append(['hatch_thickness', self.hatch_thickness])
        if self.hatch_gap is not None:
            fill_elem.append(['hatch_gap', self.hatch_gap])
        if self.hatch_orientation is not None:
            fill_elem.append(['hatch_orientation', self.hatch_orientation])
        if self.hatch_smoothing_level is not None:
            fill_elem.append(['hatch_smoothing_level', self.hatch_smoothing_level])
        if self.hatch_smoothing_value is not None:
            fill_elem.append(['hatch_smoothing_value', self.hatch_smoothing_value])
        if self.hatch_border_algorithm is not None:
            fill_elem.append(['hatch_border_algorithm', self.hatch_border_algorithm])
        if self.hatch_min_hole_area is not None:
            fill_elem.append(['hatch_min_hole_area', self.hatch_min_hole_area])
        append_unclaimed(fill_elem, self._fill_unknown)
        result.append(fill_elem)

        # Per-layer (property (layer "X") (hatch_position (xy A B))) blocks.
        # Mirrors PCB_IO_KICAD_SEXPR::format(ZONE_LAYER_PROPERTIES&) at
        # pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr.cpp:3139.
        for layer_name, (ox, oy) in self.layer_properties:
            result.append([
                'property',
                ['layer', QuotedString(layer_name)],
                ['hatch_position', ['xy', ox, oy]],
            ])

        for poly in self.polygons:
            result.append(poly.to_sexp())
        for fpoly in self.filled_polygons:
            result.append(fpoly.to_sexp())

        append_custom_properties(result, self.custom_properties)
        append_unclaimed(result, self._unknown_sexp)
        return result

    def get_bounds(self) -> 'BoundingBox':
        """Get bounding box of this zone.."""
        from .kicad_geometry import BoundingBox

        bbox = BoundingBox()

        # Include all polygon outline points
        for poly in self.polygons:
            for x, y in poly.points:
                bbox.expand((x, y))

        # Include all filled polygon points
        for filled in self.filled_polygons:
            for x, y in filled.points:
                bbox.expand((x, y))

        return bbox

    def to_svg(self, ctx: 'SvgRenderContext | None' = None) -> List[str]:
        """Render this zone to SVG elements.."""
        from .kicad_geometry import SvgRenderContext

        if ctx is None:
            ctx = SvgRenderContext()

        if not ctx.layer_visible(self.layer):
            return []

        elements = []

        # Render filled polygons
        for filled in self.filled_polygons:
            if ctx.layers is not None and filled.layer not in ctx.layers:
                continue

            if not filled.points:
                continue

            # Build path data
            path_data = f"M{ctx.fmt(filled.points[0][0] + ctx.offset_x)} {ctx.fmt(filled.points[0][1] + ctx.offset_y)}"
            for x, y in filled.points[1:]:
                path_data += f" L{ctx.fmt(x + ctx.offset_x)} {ctx.fmt(y + ctx.offset_y)}"
            path_data += " Z"

            elements.append(
                f'<path d="{path_data}" style="fill:{ctx.fill}; stroke:none;" />'
            )

        return elements


__all__ = [
    'ZonePlacement',
    'Keepout',
    'ZonePolygon',
    'FilledPolygon',
    'Zone',
]
