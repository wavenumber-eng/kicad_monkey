"""
Variant model layer — bridges KiCad's three legacy variant carriers
(``.kicad_pro`` ``schematic.variants`` / PCB top-level ``(variants ...)`` /
per-symbol & per-footprint override blocks) into one queryable model.

This module is purely additive on top of the existing low-level
dataclasses. It does not mutate them; the resolver layer consumes
``VariantOverride`` produced here.
"""

from __future__ import annotations

from dataclasses import dataclass, field, replace
import math
from typing import TYPE_CHECKING, Any, Iterable, Iterator, Optional
import warnings

from .kicad_project import ProjectVariant
from .kicad_schematic_occurrence import walk_schematic_occurrences

if TYPE_CHECKING:  # pragma: no cover — typing-only
    from .kicad_project import KiCadProject
    from .kicad_pcb import KiCadPcb
    from .kicad_schematic import KiCadSchematic


# ---------------------------------------------------------------------------
# Normalized override (resolver-friendly)
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class VariantOverride:
    """One resolved variant override for one component (symbol or footprint).

    Each ``Optional[bool]`` is ``None`` when the source carrier did not
    set that field — meaning "fall back to the base property". Field
    overrides are a name → value map (KiCad's override list is
    authoritative for which fields differ; missing keys mean "no
    override on that field").

    The same shape is used regardless of source carrier, so the
    resolver can treat per-symbol-instance, per-sheet, and
    per-footprint overrides uniformly.
    """

    reference: str
    variant_name: str
    dnp: Optional[bool] = None
    exclude_from_bom: Optional[bool] = None
    exclude_from_pos_files: Optional[bool] = None
    exclude_from_sim: Optional[bool] = None
    in_bom: Optional[bool] = None
    on_board: Optional[bool] = None
    in_pos_files: Optional[bool] = None
    fields: dict = field(default_factory=dict)
    symbol_override: Optional[str] = None
    pin_map_override: Any = None


# ---------------------------------------------------------------------------
# Catalog: the SET of variants a project knows about
# ---------------------------------------------------------------------------

@dataclass
class VariantCatalog:
    """Set of variants known to a project.

    Sources, in priority order:

    1. ``.kicad_pro`` ``schematic.variants`` (canonical — KiCad's UI
       is the only thing that adds/removes entries here).
    2. PCB top-level ``(variants ...)`` block (mirror of #1).
    3. Names mentioned in any per-symbol / per-footprint override
       block (defensive — surfaces inconsistency if an override
       references a variant that's not in the canonical catalog).

    The catalog is read-only; mutation belongs to project read/write helpers.
    """

    variants: list[ProjectVariant] = field(default_factory=list)

    def __contains__(self, name: str) -> bool:
        return any(v.name == name for v in self.variants)

    def __iter__(self) -> Iterator[ProjectVariant]:
        return iter(self.variants)

    def __len__(self) -> int:
        return len(self.variants)

    @property
    def names(self) -> list[str]:
        return [v.name for v in self.variants]

    def get(self, name: str) -> Optional[ProjectVariant]:
        for v in self.variants:
            if v.name == name:
                return v
        return None

    # -- Source-specific factories -----------------------------------------

    @classmethod
    def from_project(cls, project: "KiCadProject") -> "VariantCatalog":
        """Catalog derived from the canonical ``schematic.variants`` block."""
        return cls(variants=list(project.variants))

    @classmethod
    def from_pcb(cls, pcb: "KiCadPcb") -> "VariantCatalog":
        """Catalog derived from the PCB top-level ``(variants ...)`` block."""
        return cls(variants=[
            ProjectVariant(name=bv.name, description=bv.description)
            for bv in getattr(pcb, "variants", []) or []
        ])

    @classmethod
    def from_overrides(
        cls,
        *,
        schematic: "KiCadSchematic | None" = None,
        pcb: "KiCadPcb | None" = None,
    ) -> "VariantCatalog":
        """Catalog reverse-engineered from override-block names.

        Useful as a defensive cross-check: if an override mentions a
        variant that the project catalog does not, something's wrong.
        Descriptions are unknown here so are left ``None``.
        """
        names: list[str] = []
        seen: set[str] = set()

        def _push(name: str) -> None:
            if name and name not in seen:
                names.append(name)
                seen.add(name)

        if schematic is not None:
            for sym in getattr(schematic, "symbols", []) or []:
                for inst in getattr(sym, "instances", []) or []:
                    for v in getattr(inst, "variants", []) or []:
                        _push(v.name)
            for sheet in getattr(schematic, "sheets", []) or []:
                for inst in getattr(sheet, "instances", []) or []:
                    for v in getattr(inst, "variants", []) or []:
                        _push(v.name)
            for area in getattr(schematic, "rule_areas", []) or []:
                for inst in getattr(area, "instances", []) or []:
                    for v in getattr(inst, "variants", []) or []:
                        _push(v.name)

        if pcb is not None:
            for fp in getattr(pcb, "footprints", []) or []:
                for v in getattr(fp, "variants", []) or []:
                    _push(v.name)

        return cls(variants=[ProjectVariant(name=n, description=None) for n in names])

    # -- Discovery: union all sources, warn on inconsistency ---------------

    @classmethod
    def discover(
        cls,
        project: "KiCadProject | None" = None,
        schematic: "KiCadSchematic | None" = None,
        pcb: "KiCadPcb | None" = None,
        *,
        warn_on_inconsistency: bool = True,
    ) -> "VariantCatalog":
        """Union all available sources into a single catalog.

        The canonical ``.kicad_pro`` catalog wins for descriptions and
        ordering; PCB-side and override-side names that aren't in the
        canonical catalog are appended at the end, and a warning is
        emitted (one per source class).
        """
        canonical = cls.from_project(project) if project is not None else cls()
        canonical_names = set(canonical.names)
        merged: list[ProjectVariant] = list(canonical.variants)
        seen: set[str] = set(canonical_names)

        def _merge(other: "VariantCatalog", source_label: str) -> None:
            extra: list[str] = []
            for v in other.variants:
                if v.name in seen:
                    continue
                merged.append(v)
                seen.add(v.name)
                extra.append(v.name)
            if extra and warn_on_inconsistency and project is not None:
                warnings.warn(
                    f"variant catalog: {source_label} mentions variants "
                    f"missing from the canonical .kicad_pro catalog: "
                    f"{extra}",
                    stacklevel=3,
                )

        if pcb is not None:
            _merge(cls.from_pcb(pcb), "PCB top-level (variants ...) block")

        if schematic is not None or pcb is not None:
            _merge(
                cls.from_overrides(schematic=schematic, pcb=pcb),
                "per-symbol/per-footprint override blocks",
            )

        return cls(variants=merged)


# ---------------------------------------------------------------------------
# Lowering helpers (carriers → VariantOverride)
# ---------------------------------------------------------------------------

def _override_from_sch_instance_variant(
    reference: str, sv: Any
) -> VariantOverride:
    """Lower a ``SchSymbolInstanceVariant`` to a ``VariantOverride``."""
    return VariantOverride(
        reference=reference,
        variant_name=sv.name,
        dnp=sv.dnp,
        exclude_from_sim=sv.exclude_from_sim,
        in_bom=sv.in_bom,
        on_board=sv.on_board,
        in_pos_files=sv.in_pos_files,
        fields={fname: fvalue for fname, fvalue in (sv.fields or [])},
        symbol_override=getattr(sv, "symbol_override", None),
        pin_map_override=getattr(sv, "pin_map_override", None),
    )


def _override_from_footprint_variant(
    reference: str, fv: Any
) -> VariantOverride:
    """Lower a ``FootprintVariant`` to a ``VariantOverride``."""
    return VariantOverride(
        reference=reference,
        variant_name=fv.name,
        dnp=fv.dnp,
        exclude_from_bom=fv.exclude_from_bom,
        exclude_from_pos_files=fv.exclude_from_pos_files,
        exclude_from_sim=getattr(fv, "exclude_from_sim", None),
        fields={f.name: f.value for f in (fv.fields or [])},
    )


def collect_symbol_overrides(
    schematic: "KiCadSchematic", *, variant_name: str | None = None,
) -> Iterable[VariantOverride]:
    """Yield ``VariantOverride`` for every symbol-instance variant block.

    If *variant_name* is given, only yield overrides matching that name.
    """
    for sym in getattr(schematic, "symbols", []) or []:
        ref = getattr(sym, "reference", "") or ""
        for inst in getattr(sym, "instances", []) or []:
            for sv in getattr(inst, "variants", []) or []:
                if variant_name is not None and sv.name != variant_name:
                    continue
                yield _override_from_sch_instance_variant(ref, sv)


def collect_footprint_overrides(
    pcb: "KiCadPcb", *, variant_name: str | None = None,
) -> Iterable[VariantOverride]:
    """Yield ``VariantOverride`` for every footprint variant block."""
    for fp in getattr(pcb, "footprints", []) or []:
        ref = getattr(fp, "reference", "") or ""
        for fv in getattr(fp, "variants", []) or []:
            if variant_name is not None and fv.name != variant_name:
                continue
            yield _override_from_footprint_variant(ref, fv)


# ---------------------------------------------------------------------------
# Effective-properties resolver
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class EffectiveSymbolProperties:
    """Per-symbol effective properties under one variant."""

    reference: str
    lib_id: str
    value: str
    dnp: bool
    exclude_from_sim: bool
    in_bom: bool
    on_board: bool
    in_pos_files: bool
    fields: dict = field(default_factory=dict)
    symbol_override: Optional[str] = None
    pin_map_override: Any = None


@dataclass(frozen=True)
class EffectiveFootprintProperties:
    """Per-footprint effective properties under one variant."""

    reference: str
    footprint_lib: str
    dnp: bool
    exclude_from_bom: bool
    exclude_from_pos_files: bool
    fields: dict = field(default_factory=dict)
    exclude_from_sim: bool = False


def _select_symbol_instance_variant(
    sym: Any, variant_name: str, sheet_path: Optional[str] = None,
) -> Any | None:
    """Return the matching ``SchSymbolInstanceVariant`` for *sym* under
    *variant_name*, or ``None`` if no instance has that variant.

    When *sheet_path* is given (the hierarchical UUID prefix from
    :meth:`KiCadSchematic.walk_symbols`), the lookup is restricted to
    the instance whose ``path`` matches that prefix — this is how KiCad
    resolves per-instance overrides in multi-sheet designs (each sheet
    instantiation can carry independent variant data). With
    ``sheet_path=None`` the legacy first-match behavior applies, which
    is correct for flat schematics where there's exactly one instance.
    """
    instances = getattr(sym, "instances", []) or []
    if sheet_path is not None:
        for inst in instances:
            if inst.path == sheet_path:
                for v in getattr(inst, "variants", []) or []:
                    if v.name == variant_name:
                        return v
                return None
        return None
    for inst in instances:
        for v in getattr(inst, "variants", []) or []:
            if v.name == variant_name:
                return v
    return None


def _instance_reference(sym: Any, sheet_path: Optional[str] = None) -> str:
    """Return the symbol's effective reference for the given sheet path.

    KiCad annotates references per-instance: ``(instances (project ...
    (path "/..." (reference "C7"))))``. The ``(property "Reference"
    "...")`` block on the symbol itself is the *default* shown in the
    canvas and may be a stub (``"C"``, ``"#PWR"``) on sub-sheet symbols
    until they're annotated.

    With *sheet_path*, return the reference from the matching instance.
    Without, fall back to the first instance, or finally to the
    property's Reference value (legacy / flat schematic behavior).
    """
    instances = getattr(sym, "instances", []) or []
    if sheet_path is not None:
        for inst in instances:
            inst_path = getattr(inst, "path", "")
            inst_ref = getattr(inst, "reference", "")
            if inst_path == sheet_path and inst_ref:
                return inst_ref
    if instances:
        first_ref = getattr(instances[0], "reference", "")
        if first_ref:
            return first_ref
    # Fall back to the property — used by flat schematics that don't
    # carry instance blocks (or by tests that build symbols directly).
    for prop in getattr(sym, "properties", []) or []:
        key = getattr(prop, "key", None) or getattr(prop, "name", "")
        if key == "Reference":
            return getattr(prop, "value", "") or ""
    return getattr(sym, "reference", "") or ""


def _is_virtual_ref(ref: str) -> bool:
    """True for KiCad's "virtual" references that BOM emit excludes.

    KiCad's BOM exporter (``eeschema/sch_io/...`` and the BOM iterator
    in ``sch_screen.cpp``) drops symbols whose reference starts with
    ``#`` — this is the classic power-symbol convention (``#PWR01``,
    ``#FLG02``, etc.) used for net-ties and global power flags. They
    carry ``in_bom yes`` in the file format but are filtered at emit
    time, so we have to mirror that filter to match kicad-cli output.
    """
    return bool(ref) and ref.startswith("#")


def _symbol_base_fields(sym: Any) -> dict:
    """Lift SymProperty list → ``{key: value}`` dict for resolution."""
    out: dict = {}
    for prop in getattr(sym, "properties", []) or []:
        # SchSymbol uses SymProperty(key, value)
        key = getattr(prop, "key", None) or getattr(prop, "name", "")
        if key:
            out[key] = getattr(prop, "value", "")
    return out


def _footprint_base_fields(fp: Any) -> dict:
    """Lift Property list → ``{name: value}`` dict for resolution."""
    out: dict = {}
    for prop in getattr(fp, "properties", []) or []:
        # PCB Property uses Property(name, value)
        key = getattr(prop, "name", None) or getattr(prop, "key", "")
        if key:
            out[key] = getattr(prop, "value", "")
    return out


def _footprint_reference(fp: Any) -> str:
    """Extract the Reference value from a footprint's properties list."""
    for prop in getattr(fp, "properties", []) or []:
        if getattr(prop, "name", None) == "Reference":
            return getattr(prop, "value", "") or ""
    return ""


def _footprint_select_variant(fp: Any, variant_name: str) -> Any | None:
    for v in getattr(fp, "variants", []) or []:
        if v.name == variant_name:
            return v
    return None


def _point_on_segment(
    px: float, py: float, ax: float, ay: float, bx: float, by: float, eps: float = 1e-6
) -> bool:
    cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax)
    if abs(cross) > eps * (abs(bx - ax) + abs(by - ay) + 1.0):
        return False
    return (
        min(ax, bx) - eps <= px <= max(ax, bx) + eps
        and min(ay, by) - eps <= py <= max(ay, by) + eps
    )


def _point_in_polygon(px: float, py: float, poly: list[tuple[float, float]]) -> bool:
    n = len(poly)
    if n < 3:
        return False
    inside = False
    j = n - 1
    for i in range(n):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if _point_on_segment(px, py, xi, yi, xj, yj):
            return True
        if (yi > py) != (yj > py):
            x_int = (xj - xi) * (py - yi) / (yj - yi) + xi
            if px <= x_int:
                inside = not inside
        j = i
    return inside


def _segments_intersect(
    ax: float, ay: float, bx: float, by: float,
    cx: float, cy: float, dx: float, dy: float,
) -> bool:
    def _orient(px: float, py: float, qx: float, qy: float, rx: float, ry: float) -> float:
        return (qx - px) * (ry - py) - (qy - py) * (rx - px)

    o1 = _orient(ax, ay, bx, by, cx, cy)
    o2 = _orient(ax, ay, bx, by, dx, dy)
    o3 = _orient(cx, cy, dx, dy, ax, ay)
    o4 = _orient(cx, cy, dx, dy, bx, by)
    if (o1 > 0) != (o2 > 0) and (o3 > 0) != (o4 > 0):
        return True
    return (
        _point_on_segment(cx, cy, ax, ay, bx, by)
        or _point_on_segment(dx, dy, ax, ay, bx, by)
        or _point_on_segment(ax, ay, cx, cy, dx, dy)
        or _point_on_segment(bx, by, cx, cy, dx, dy)
    )


def _poly_collides_box(
    poly: list[tuple[float, float]],
    box: tuple[float, float, float, float],
) -> bool:
    """Return True when closed 2D polygon *poly* intersects axis-aligned *box*."""
    if len(poly) < 3:
        return False
    min_x, min_y, max_x, max_y = box
    pxs = [p[0] for p in poly]
    pys = [p[1] for p in poly]
    if max(pxs) < min_x - 1e-6 or min(pxs) > max_x + 1e-6 or max(pys) < min_y - 1e-6 or min(pys) > max_y + 1e-6:
        return False
    corners = [(min_x, min_y), (max_x, min_y), (max_x, max_y), (min_x, max_y)]
    for cx, cy in corners:
        if _point_in_polygon(cx, cy, poly):
            return True
    for vx, vy in poly:
        if min_x - 1e-6 <= vx <= max_x + 1e-6 and min_y - 1e-6 <= vy <= max_y + 1e-6:
            return True
    box_edges = [
        (corners[0], corners[1]),
        (corners[1], corners[2]),
        (corners[2], corners[3]),
        (corners[3], corners[0]),
    ]
    n = len(poly)
    for i in range(n):
        p1 = poly[i]
        p2 = poly[(i + 1) % n]
        for q1, q2 in box_edges:
            if _segments_intersect(p1[0], p1[1], p2[0], p2[1], q1[0], q1[1], q2[0], q2[1]):
                return True
    return False


def _symbol_placed_bbox(sym: Any, schematic: Any | None) -> tuple[float, float, float, float]:
    """Compute schematic-space bbox ``(min_x, min_y, max_x, max_y)`` in mm for *sym*."""
    at_x = float(getattr(sym, "at_x", 0.0) or 0.0)
    at_y = float(getattr(sym, "at_y", 0.0) or 0.0)
    angle = float(getattr(sym, "at_angle", 0.0) or 0.0)
    mirror = getattr(sym, "mirror", None)
    rad = math.radians(-angle)
    cos_a = math.cos(rad)
    sin_a = math.sin(rad)

    def _xform(lx: float, ly_up: float) -> tuple[float, float]:
        sy = -ly_up
        rx = lx * cos_a - sy * sin_a
        ry = lx * sin_a + sy * cos_a
        if mirror == "x":
            ry = -ry
        elif mirror == "y":
            rx = -rx
        return (at_x + rx, at_y + ry)

    pts: list[tuple[float, float]] = [(at_x, at_y)]
    lib_sym = None
    if schematic is not None and hasattr(schematic, "get_lib_symbol"):
        lib_sym = schematic.get_lib_symbol(getattr(sym, "lib_id", "") or "")
    if lib_sym is not None:
        unit = int(getattr(sym, "unit", 1) or 1)
        sub_symbols = list(getattr(lib_sym, "sub_symbols", None) or getattr(lib_sym, "units", None) or ())
        containers = [lib_sym, *sub_symbols]
        for sub in containers:
            sub_unit = getattr(sub, "unit_number", None)
            if sub_unit is not None and sub_unit not in (0, unit):
                continue
            for rect in getattr(sub, "rectangles", ()) or ():
                pts.append(_xform(float(rect.start_x), float(rect.start_y)))
                pts.append(_xform(float(rect.end_x), float(rect.end_y)))
            for poly in getattr(sub, "polylines", ()) or ():
                for pt in getattr(poly, "points", None) or getattr(poly, "pts", ()) or ():
                    if hasattr(pt, "x") and hasattr(pt, "y"):
                        pts.append(_xform(float(pt.x), float(pt.y)))
                    elif isinstance(pt, (list, tuple)) and len(pt) >= 2:
                        pts.append(_xform(float(pt[0]), float(pt[1])))
            for circ in getattr(sub, "circles", ()) or ():
                cx, cy, r = float(circ.center_x), float(circ.center_y), abs(float(circ.radius))
                pts.append(_xform(cx - r, cy - r))
                pts.append(_xform(cx + r, cy + r))
            for pin in getattr(sub, "pins", ()) or ():
                px, py = float(pin.at_x), float(pin.at_y)
                plen = float(getattr(pin, "length", 0.0) or 0.0)
                pang = math.radians(float(getattr(pin, "at_angle", 0.0) or 0.0))
                pts.append(_xform(px, py))
                pts.append(_xform(px + plen * math.cos(pang), py + plen * math.sin(pang)))
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    return (min(xs), min(ys), max(xs), max(ys))


def _fold_rule_area_flags(
    rule_areas: Iterable[Any],
    box: tuple[float, float, float, float],
    variant_name: Optional[str],
    *,
    sheet_path: Optional[str] = None,
    dnp: bool,
    exclude_from_sim: bool,
    in_bom: bool,
    on_board: bool,
) -> tuple[bool, bool, bool, bool]:
    for area in rule_areas:
        poly = area.polygon_points() if hasattr(area, "polygon_points") else []
        if not poly or not _poly_collides_box(poly, box):
            continue
        a_dnp, a_sim, a_bom, a_board = area.resolve_flags(
            variant_name, sheet_path=sheet_path
        )
        dnp = dnp or a_dnp
        exclude_from_sim = exclude_from_sim or a_sim
        in_bom = in_bom and a_bom
        on_board = on_board and a_board
    return (dnp, exclude_from_sim, in_bom, on_board)


def resolve_symbol(
    sym: Any, variant_name: Optional[str],
    sheet_path: Optional[str] = None,
    *,
    schematic: Any | None = None,
) -> EffectiveSymbolProperties:
    """Compute effective properties for *sym* under *variant_name*.

    With ``variant_name=None`` the base properties are returned
    untouched. Otherwise the matching per-instance variant override
    is folded over the base values:

    - Each scalar bool override falls back to the base value when the
      override is ``None`` (KiCad elides the token for "same as base"
      so ``None`` round-trips that absence).
    - Field overrides **replace by name** — the base property dict is
      the starting set; override entries overwrite matching keys; new
      keys in the override are added.
    - When *schematic* is supplied, any enclosing ``(rule_area ...)`` on
      that sheet propagates its resolved ``dnp``, ``exclude_from_sim``,
      ``in_bom``, and base ``on_board`` flags via OR-union of exclusions
      (KiCad ``SCH_ITEM::Resolve*`` / v11 ``20261113``).

    *sheet_path*, when given, is the hierarchical UUID prefix
    identifying which instance the resolution applies to. This selects
    both the correct reference (sub-sheet symbols get their annotated
    ref from ``instances[*].reference`` rather than the property stub)
    and the correct per-instance variant override in multi-sheet
    designs. With ``sheet_path=None`` the resolver uses the first
    instance / property fallback, which is correct for flat schematics.
    """
    base_fields = _symbol_base_fields(sym)
    base_value = base_fields.get("Value", "") or getattr(sym, "value", "") or ""
    # Reference comes from the path-matched instance when known —
    # the property's Reference may be an unannotated stub on subsheets.
    base_ref = _instance_reference(sym, sheet_path) or base_fields.get(
        "Reference", ""
    ) or getattr(sym, "reference", "") or ""

    base = EffectiveSymbolProperties(
        reference=base_ref,
        lib_id=getattr(sym, "lib_id", "") or "",
        value=base_value,
        dnp=bool(getattr(sym, "dnp", False)),
        exclude_from_sim=bool(getattr(sym, "exclude_from_sim", False)),
        in_bom=bool(getattr(sym, "in_bom", True)),
        on_board=bool(getattr(sym, "on_board", True)),
        in_pos_files=bool(getattr(sym, "in_pos_files", True)),
        fields=dict(base_fields),
    )

    resolved = base
    if variant_name is not None:
        sv = _select_symbol_instance_variant(sym, variant_name, sheet_path=sheet_path)
        if sv is not None:
            merged_fields = dict(base.fields)
            for fname, fvalue in sv.fields or []:
                merged_fields[fname] = fvalue

            eff_symbol_override = getattr(sv, "symbol_override", None)
            eff_pin_map_override = getattr(sv, "pin_map_override", None)
            resolved = EffectiveSymbolProperties(
                reference=base.reference,
                lib_id=eff_symbol_override or base.lib_id,
                value=merged_fields.get("Value", base.value),
                dnp=base.dnp if sv.dnp is None else sv.dnp,
                exclude_from_sim=(
                    base.exclude_from_sim if sv.exclude_from_sim is None else sv.exclude_from_sim
                ),
                in_bom=base.in_bom if sv.in_bom is None else sv.in_bom,
                on_board=base.on_board if sv.on_board is None else sv.on_board,
                in_pos_files=(
                    base.in_pos_files if sv.in_pos_files is None else sv.in_pos_files
                ),
                fields=merged_fields,
                symbol_override=eff_symbol_override,
                pin_map_override=eff_pin_map_override,
            )

    if schematic is not None:
        rule_areas = getattr(schematic, "rule_areas", None) or ()
        if rule_areas:
            box = _symbol_placed_bbox(sym, schematic)
            eff_dnp, eff_sim, eff_bom, eff_board = _fold_rule_area_flags(
                rule_areas,
                box,
                variant_name,
                sheet_path=sheet_path,
                dnp=resolved.dnp,
                exclude_from_sim=resolved.exclude_from_sim,
                in_bom=resolved.in_bom,
                on_board=resolved.on_board,
            )
            resolved = replace(
                resolved,
                dnp=eff_dnp,
                exclude_from_sim=eff_sim,
                in_bom=eff_bom,
                on_board=eff_board,
            )

    return resolved


def resolve_footprint(
    fp: Any, variant_name: Optional[str]
) -> EffectiveFootprintProperties:
    """Compute effective properties for footprint *fp* under *variant_name*."""
    base_fields = _footprint_base_fields(fp)
    base_ref = _footprint_reference(fp)

    base = EffectiveFootprintProperties(
        reference=base_ref,
        footprint_lib=getattr(fp, "library_link", "") or "",
        dnp=bool(getattr(fp, "is_dnp", False)),
        exclude_from_bom=bool(getattr(fp, "is_excluded_from_bom", False)),
        exclude_from_pos_files=bool(getattr(fp, "is_excluded_from_pos_files", False)),
        fields=dict(base_fields),
        exclude_from_sim=bool(getattr(fp, "is_excluded_from_sim", False)),
    )

    if variant_name is None:
        return base

    fv = _footprint_select_variant(fp, variant_name)
    if fv is None:
        return base

    merged_fields = dict(base.fields)
    for f in fv.fields or []:
        merged_fields[f.name] = f.value

    fv_sim = getattr(fv, "exclude_from_sim", None)
    return EffectiveFootprintProperties(
        reference=base.reference,
        footprint_lib=base.footprint_lib,
        dnp=base.dnp if fv.dnp is None else fv.dnp,
        exclude_from_bom=(
            base.exclude_from_bom if fv.exclude_from_bom is None else fv.exclude_from_bom
        ),
        exclude_from_pos_files=(
            base.exclude_from_pos_files
            if fv.exclude_from_pos_files is None
            else fv.exclude_from_pos_files
        ),
        fields=merged_fields,
        exclude_from_sim=base.exclude_from_sim if fv_sim is None else fv_sim,
    )


# ---------------------------------------------------------------------------
# Cross-domain assembly view
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class AssemblyComponent:
    """Per-component view joining the symbol and footprint sides.

    Components are keyed by reference designator. Either side can be
    ``None`` (e.g. a schematic-only "do not place" component, or a PCB
    placeholder without a schematic symbol). The convenience flags
    collapse the two-sided override semantics into a single boolean
    suitable for BOM / pick-and-place output.

    ``effective_in_pos_files`` mirrors KiCad's pos-export filter: a
    component appears in ``kicad-cli pcb export pos`` output iff its
    footprint does not have ``exclude_from_pos_files`` set (PCB-side
    authoritative — the schematic ``in_pos_files`` flag is only used
    when no footprint exists on the PCB side). Virtual refs (``#``
    prefix) are filtered defensively.
    """

    reference: str
    symbol: Optional[EffectiveSymbolProperties]
    footprint: Optional[EffectiveFootprintProperties]
    effective_dnp: bool
    effective_in_bom: bool
    effective_on_board: bool
    effective_in_pos_files: bool


def _symbol_dnp(sym: Optional[EffectiveSymbolProperties]) -> bool:
    return bool(sym.dnp) if sym is not None else False


def _footprint_dnp(fp: Optional[EffectiveFootprintProperties]) -> bool:
    return bool(fp.dnp) if fp is not None else False


def assemble(
    schematic: Optional["KiCadSchematic"],
    pcb: Optional["KiCadPcb"] = None,
    variant_name: Optional[str] = None,
) -> list[AssemblyComponent]:
    """Join schematic + PCB by reference designator under *variant_name*.

    Returns one :class:`AssemblyComponent` per unique reference. The
    iteration order preserves schematic order first (the "designed"
    side), with PCB-only references appended at the end (defensive —
    surfaces components that exist on the board without a schematic
    counterpart).

    When *schematic* has been loaded via :meth:`KiCadSchematic.from_file`
    (or constructed via the path constructor), sub-sheet symbols are
    walked too — each is resolved with its hierarchical sheet path so
    multi-sheet variant overrides resolve correctly and sub-sheet refs
    use ``instances[*].reference`` instead of the property stub.

    ``effective_in_bom`` excludes virtual refs (anything starting with
    ``#`` — power symbols, flags) to match KiCad's BOM emit filter.
    """
    sym_by_ref: dict[str, EffectiveSymbolProperties] = {}
    if schematic is not None:
        # The shared occurrence walker supplies the exact instance path and
        # policy inherited through every placed-sheet ancestor.
        # Track inherited rule-area flags per sheet path so rule areas enclosing a
        # sub-sheet box propagate into every symbol inside that sub-sheet hierarchy.
        inherited_rule_flags: dict[str, tuple[bool, bool, bool, bool]] = {}
        for occurrence in walk_schematic_occurrences(
            schematic, include_off_board=False
        ):
            occ_path = (occurrence.sheet_instance_path or "").rstrip("/")
            parent_flags = inherited_rule_flags.get(occ_path, (False, False, True, True))
            occ_rule_areas = getattr(occurrence.schematic, "rule_areas", None) or ()
            if occ_rule_areas:
                for sheet in getattr(occurrence.schematic, "sheets", ()) or ():
                    sheet_uuid = getattr(sheet, "uuid", "") or ""
                    if not sheet_uuid:
                        continue
                    sx = float(getattr(sheet, "at_x", 0.0) or 0.0)
                    sy = float(getattr(sheet, "at_y", 0.0) or 0.0)
                    sw = float(getattr(sheet, "size_x", 0.0) or 0.0)
                    sh = float(getattr(sheet, "size_y", 0.0) or 0.0)
                    sheet_box = (min(sx, sx + sw), min(sy, sy + sh), max(sx, sx + sw), max(sy, sy + sh))
                    child_flags = _fold_rule_area_flags(
                        occ_rule_areas,
                        sheet_box,
                        variant_name,
                        sheet_path=occurrence.sheet_instance_path,
                        dnp=parent_flags[0],
                        exclude_from_sim=parent_flags[1],
                        in_bom=parent_flags[2],
                        on_board=parent_flags[3],
                    )
                    child_path = f"{occ_path}/{sheet_uuid}" if occ_path else f"/{sheet_uuid}"
                    inherited_rule_flags[child_path] = child_flags
            elif parent_flags != (False, False, True, True):
                for sheet in getattr(occurrence.schematic, "sheets", ()) or ():
                    sheet_uuid = getattr(sheet, "uuid", "") or ""
                    if sheet_uuid:
                        child_path = f"{occ_path}/{sheet_uuid}" if occ_path else f"/{sheet_uuid}"
                        inherited_rule_flags[child_path] = parent_flags

            for sym in getattr(occurrence.schematic, "symbols", []) or []:
                eff = resolve_symbol(
                    sym,
                    variant_name,
                    sheet_path=occurrence.sheet_instance_path,
                    schematic=occurrence.schematic,
                )
                eff = replace(
                    eff,
                    dnp=eff.dnp or occurrence.effective_dnp or parent_flags[0],
                    exclude_from_sim=(
                        eff.exclude_from_sim
                        or occurrence.effective_exclude_from_sim
                        or parent_flags[1]
                    ),
                    in_bom=eff.in_bom and occurrence.effective_in_bom and parent_flags[2],
                    on_board=eff.on_board and occurrence.effective_on_board and parent_flags[3],
                )
                if eff.reference:
                    # Last writer wins on duplicate refs (multi-unit symbols
                    # share a reference; the final unit's resolution is
                    # canonical for assembly purposes).
                    sym_by_ref[eff.reference] = eff

    fp_by_ref: dict[str, EffectiveFootprintProperties] = {}
    if pcb is not None:
        for fp in getattr(pcb, "footprints", []) or []:
            eff = resolve_footprint(fp, variant_name)
            if eff.reference:
                fp_by_ref[eff.reference] = eff

    out: list[AssemblyComponent] = []
    seen: set[str] = set()

    for ref, sym in sym_by_ref.items():
        fp = fp_by_ref.get(ref)
        # KiCad 10 treats either side flagging dnp as authoritative;
        # likewise for in_bom / on_board (effective AND).
        eff_dnp = _symbol_dnp(sym) or _footprint_dnp(fp)
        eff_in_bom = (
            bool(sym.in_bom)
            and not _is_virtual_ref(ref)
            and ((not fp.exclude_from_bom) if fp is not None else True)
        )
        eff_on_board = bool(sym.on_board)
        # Pos eligibility: PCB side is authoritative when present
        # (kicad-cli pcb export pos walks the .kicad_pcb only). For
        # symbol-only components there's no pos row anyway, but we
        # surface the schematic intent for consumers that do their
        # own joins.
        eff_in_pos = (not _is_virtual_ref(ref)) and (
            (not fp.exclude_from_pos_files) if fp is not None
            else bool(sym.in_pos_files)
        )
        out.append(AssemblyComponent(
            reference=ref, symbol=sym, footprint=fp,
            effective_dnp=eff_dnp,
            effective_in_bom=eff_in_bom,
            effective_on_board=eff_on_board,
            effective_in_pos_files=eff_in_pos,
        ))
        seen.add(ref)

    # PCB-only refs (no matching schematic symbol)
    for ref, fp in fp_by_ref.items():
        if ref in seen:
            continue
        out.append(AssemblyComponent(
            reference=ref, symbol=None, footprint=fp,
            effective_dnp=_footprint_dnp(fp),
            effective_in_bom=(not _is_virtual_ref(ref)) and (not fp.exclude_from_bom),
            effective_on_board=True,
            effective_in_pos_files=(not _is_virtual_ref(ref))
                and (not fp.exclude_from_pos_files),
        ))

    return out


__all__ = [
    "AssemblyComponent",
    "EffectiveFootprintProperties",
    "EffectiveSymbolProperties",
    "VariantOverride",
    "VariantCatalog",
    "assemble",
    "collect_footprint_overrides",
    "collect_symbol_overrides",
    "resolve_footprint",
    "resolve_symbol",
]
