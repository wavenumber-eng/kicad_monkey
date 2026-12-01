"""Bake virtual FabView layers into native KiCad ``.kicad_pcb`` user/documentation layers.

Mirrors Altium Monkey's ``fab/virtual/_bake.py`` (`acr vdoc`) cleanly for KiCad:
- Maps each of the 17 canonical virtual layers to safe default KiCad layers
  (``User.1``..``User.9``, ``User.Drawings``, ``User.Comments``, ``User.Eco1``,
  ``User.Eco2``, or explicit user-provided layer overrides).
- Converts every ``PlacedStroke``, ``PlacedArea``, and ``PlacedLand`` from
  FabView whole nanometres (+Y up) back to KiCad board millimetres (+Y down)
  as native ``GrLine``, ``GrArc``, ``GrCircle``, and ``GrPoly`` items.
- Groups every baked virtual layer under a deterministic KiCad ``Group``
  (``Virtual_<LAYER_KEY>``) so re-baking or ``clear`` removes only baked
  virtual items without disturbing user artwork.
- Enforces an occupied-layer collision guard unless ``force=True``.
"""

from __future__ import annotations

import math
import uuid
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from typing import TYPE_CHECKING

from kicad_monkey.fab.geometry.placed import (
    PlacedArc,
    PlacedArea,
    PlacedCapsule,
    PlacedDisk,
    PlacedItem,
    PlacedLand,
    PlacedOutline,
    PlacedPoint,
    PlacedRect,
    PlacedStroke,
)
from kicad_monkey.kicad_base import LayerType, Stroke, StrokeType
from kicad_monkey.kicad_pcb_gr_arc import GrArc
from kicad_monkey.kicad_pcb_gr_circle import FillType, GrCircle
from kicad_monkey.kicad_pcb_gr_line import GrLine
from kicad_monkey.kicad_pcb_gr_poly import GrPoly
from kicad_monkey.kicad_pcb_other import Group, Layer

from ._types import VirtualLayerOptions, canonical_virtual_layer_key, virtual_layer_spec

if TYPE_CHECKING:
    from kicad_monkey.fab.view.queries import FabView
    from kicad_monkey.kicad_pcb import KiCadPcb

_NM_TO_MM = 1e-6
_VIRTUAL_GROUP_PREFIX = "Virtual_"

# Paired top/bottom virtual categories and their matching KiCad User-layer suffixes.
# KiCad pairs User.N layers marked `front` and `back` when their display names share
# the suffix after the first `.` (e.g. `F.Capacitors` and `B.Capacitors`), even when
# the layer numbers are nonadjacent (pcbnew/board.cpp: BOARD::recalcOpposites).
_PAIRED_VIRTUAL_CATEGORIES: tuple[tuple[str, str, str], ...] = (
    ("PIN1_TOP", "PIN1_BOTTOM", "Pin1"),
    ("DIODES_TOP", "DIODES_BOTTOM", "Diodes"),
    ("CAPACITORS_TOP", "CAPACITORS_BOTTOM", "Capacitors"),
    ("INDUCTORS_TOP", "INDUCTORS_BOTTOM", "Inductors"),
    ("RESISTORS_TOP", "RESISTORS_BOTTOM", "Resistors"),
    ("ASSEMBLY_OUTLINES_TOP", "ASSEMBLY_OUTLINES_BOTTOM", "Assembly Outlines"),
    ("ASSEMBLY_DESIGNATORS_TOP", "ASSEMBLY_DESIGNATORS_BOTTOM", "Assembly Designators"),
    ("PAD_LABELS_TOP", "PAD_LABELS_BOTTOM", "Pad Labels"),
)
_PAIRED_COUNTERPART: dict[str, str] = {}
_VIRTUAL_KEY_SIDE: dict[str, str] = {}
for _top_key, _bot_key, _suffix in _PAIRED_VIRTUAL_CATEGORIES:
    _PAIRED_COUNTERPART[_top_key] = _bot_key
    _PAIRED_COUNTERPART[_bot_key] = _top_key
    _VIRTUAL_KEY_SIDE[_top_key] = "top"
    _VIRTUAL_KEY_SIDE[_bot_key] = "bottom"


def paired_virtual_counterpart(key: str) -> str | None:
    """Return the opposite-side virtual key for a paired category, or ``None``."""
    canon = canonical_virtual_layer_key(key)
    return _PAIRED_COUNTERPART.get(canon) if canon is not None else None


def virtual_group_names_for_footprint_side(
    group_names: set[str],
    footprint_layer: str,
) -> set[str]:
    """Return generated group names to clear on a footprint given its current copper side.

    In addition to every explicitly targeted group in ``group_names``, includes any
    opposite-side group from the same paired category that no longer matches the
    footprint's current side (for example, a ``Virtual_CAPACITORS_TOP`` group left
    inside a footprint that was flipped to ``B.Cu``).
    """
    side = "bottom" if str(footprint_layer).strip() == "B.Cu" else "top"
    result = set(group_names)
    for gname in group_names:
        if not gname.startswith(_VIRTUAL_GROUP_PREFIX):
            continue
        vkey = gname[len(_VIRTUAL_GROUP_PREFIX) :]
        counterpart = _PAIRED_COUNTERPART.get(vkey)
        if counterpart is not None and _VIRTUAL_KEY_SIDE.get(counterpart) != side:
            result.add(f"{_VIRTUAL_GROUP_PREFIX}{counterpart}")
    return result

# Preset layer maps for all 17 canonical virtual layers:
# - "fab" (default): F.Fab / B.Fab carry BOTH assembly outlines + assembly designators;
#   other virtual documentation layers map onto User.1..User.5 / Eco1.User / Eco2.User.
# - "fab_outlines": F.Fab / B.Fab carry assembly outlines only; designators move to User.6/User.7.
# - "user_only": all virtual layers stay on User.1..User.9 / Eco1.User / Eco2.User (leaves F.Fab/B.Fab unmapped).
_BASE_NON_ASSEMBLY_LAYERS: dict[str, str] = {
    "CUTOUTS": "User.1",
    "PIN1_TOP": "User.2",
    "PIN1_BOTTOM": "User.3",
    "DIODES_TOP": "User.4",
    "DIODES_BOTTOM": "User.5",
    "CAPACITORS_TOP": "User.4",
    "CAPACITORS_BOTTOM": "User.5",
    "INDUCTORS_TOP": "User.4",
    "INDUCTORS_BOTTOM": "User.5",
    "RESISTORS_TOP": "User.4",
    "RESISTORS_BOTTOM": "User.5",
    "PAD_LABELS_TOP": "Eco1.User",
    "PAD_LABELS_BOTTOM": "Eco2.User",
}

VDOC_LAYER_PRESETS: dict[str, dict[str, str]] = {
    "fab": {
        **_BASE_NON_ASSEMBLY_LAYERS,
        "ASSEMBLY_OUTLINES_TOP": "F.Fab",
        "ASSEMBLY_OUTLINES_BOTTOM": "B.Fab",
        "ASSEMBLY_DESIGNATORS_TOP": "F.Fab",
        "ASSEMBLY_DESIGNATORS_BOTTOM": "B.Fab",
    },
    "fab_outlines": {
        **_BASE_NON_ASSEMBLY_LAYERS,
        "ASSEMBLY_OUTLINES_TOP": "F.Fab",
        "ASSEMBLY_OUTLINES_BOTTOM": "B.Fab",
        "ASSEMBLY_DESIGNATORS_TOP": "User.6",
        "ASSEMBLY_DESIGNATORS_BOTTOM": "User.7",
    },
    "user_only": {
        **_BASE_NON_ASSEMBLY_LAYERS,
        "ASSEMBLY_OUTLINES_TOP": "User.6",
        "ASSEMBLY_OUTLINES_BOTTOM": "User.7",
        "ASSEMBLY_DESIGNATORS_TOP": "User.8",
        "ASSEMBLY_DESIGNATORS_BOTTOM": "User.9",
    },
}

DEFAULT_VDOC_LAYER_PRESET = "fab"

# Default KiCad layer assignments (mirrors the "fab" preset).
DEFAULT_KICAD_VIRTUAL_LAYER_MAP: dict[str, str] = dict(VDOC_LAYER_PRESETS[DEFAULT_VDOC_LAYER_PRESET])


def normalize_vdoc_preset(name: str | None) -> str:
    """Normalize a preset token (``fab``, ``fab_outlines``/``fab-outlines``, ``user_only``/``user-only``)."""
    if name is None:
        return DEFAULT_VDOC_LAYER_PRESET
    token = name.strip().lower().replace("-", "_")
    if token in ("", "default", "fab", "fab_combined"):
        return "fab"
    if token in ("fab_outlines", "fab_outline", "outlines_on_fab"):
        return "fab_outlines"
    if token in ("user_only", "user", "users", "all_user", "all_users"):
        return "user_only"
    valid = ", ".join(sorted(VDOC_LAYER_PRESETS))
    raise ValueError(f"Unknown vdoc layer_preset {name!r}; expected one of: {valid}")


def resolve_vdoc_preset_layer_map(preset: str | None = None) -> dict[str, str]:
    """Return a copy of the full 17-layer map for ``preset``."""
    return dict(VDOC_LAYER_PRESETS[normalize_vdoc_preset(preset)])


def _to_kicad_mm(pt: PlacedPoint) -> tuple[float, float]:
    """Convert FabView whole nanometres (+Y up) to KiCad board mm (+Y down)."""
    return (round(pt[0] * _NM_TO_MM, 6), round(-pt[1] * _NM_TO_MM, 6))


@dataclass(frozen=True)
class UserLayerCollision:
    """One occupied KiCad layer that contains non-virtual user artwork."""

    virtual_key: str
    kicad_layer: str
    existing_count: int


@dataclass(frozen=True)
class BakeVirtualLayersOptions:
    """Options controlling ``bake_virtual_layers_to_pcb``."""

    layers: tuple[str, ...] = (
        "CUTOUTS",
        "PIN1_TOP",
        "PIN1_BOTTOM",
        "DIODES_TOP",
        "DIODES_BOTTOM",
        "CAPACITORS_TOP",
        "CAPACITORS_BOTTOM",
        "INDUCTORS_TOP",
        "INDUCTORS_BOTTOM",
        "RESISTORS_TOP",
        "RESISTORS_BOTTOM",
        "ASSEMBLY_OUTLINES_TOP",
        "ASSEMBLY_OUTLINES_BOTTOM",
        "ASSEMBLY_DESIGNATORS_TOP",
        "ASSEMBLY_DESIGNATORS_BOTTOM",
    )
    layer_map: Mapping[str, str] | None = None
    virtual_options: VirtualLayerOptions | None = None
    clear_existing: bool = True
    force: bool = False
    rename_user_layers: bool = True


@dataclass(frozen=True)
class BakeLayerReport:
    """Result summary for one baked virtual layer."""

    virtual_key: str
    kicad_layer: str
    group_name: str
    items_written: int
    removed_previous: int
    owners: Mapping[str, str] = field(default_factory=dict)


@dataclass(frozen=True)
class BakedUserLayerSpec:
    """Resolved KiCad ``User.<N>`` layer configuration (type + display name)."""

    canonical_name: str
    layer_type: LayerType
    user_name: str


@dataclass(frozen=True)
class BakeVirtualLayersReport:
    """Aggregate report for a KiCad virtual-layer bake run."""

    layers: tuple[BakeLayerReport, ...]
    collisions: tuple[UserLayerCollision, ...] = ()
    layer_names: Mapping[str, str] = field(default_factory=dict)
    layer_specs: Mapping[str, BakedUserLayerSpec] = field(default_factory=dict)


def resolve_kicad_layer_map(
    custom: Mapping[str, str] | None = None,
) -> dict[str, str]:
    mapping = dict(DEFAULT_KICAD_VIRTUAL_LAYER_MAP)
    if custom:
        for raw_key, klayer in custom.items():
            canonical = canonical_virtual_layer_key(raw_key)
            if canonical is None:
                raise ValueError(f"Unknown virtual layer key: {raw_key!r}")
            mapping[canonical] = str(klayer).strip()
    return mapping


def _virtual_group_member_uuids(pcb: KiCadPcb, group_names: set[str] | None = None) -> set[str]:
    uuids: set[str] = set()
    for grp in getattr(pcb, "groups", None) or ():
        name = str(getattr(grp, "name", "") or "")
        if not name.startswith(_VIRTUAL_GROUP_PREFIX):
            continue
        if group_names is not None and name not in group_names:
            continue
        for member in getattr(grp, "members", ()) or ():
            uuids.add(str(member))
    for fp in pcb.footprints or ():
        fp_targets = (
            virtual_group_names_for_footprint_side(group_names, str(getattr(fp, "layer", "") or ""))
            if group_names is not None
            else None
        )
        for grp in getattr(fp, "groups", None) or ():
            name = str(getattr(grp, "name", "") or "")
            if not name.startswith(_VIRTUAL_GROUP_PREFIX):
                continue
            if fp_targets is not None and name not in fp_targets:
                continue
            for member in getattr(grp, "members", ()) or ():
                uuids.add(str(member))
    return uuids


def clear_baked_virtual_layers(
    pcb: KiCadPcb,
    *,
    keys: Sequence[str] | None = None,
) -> int:
    """Remove previously baked virtual-layer items and groups from ``pcb``."""
    target_groups: set[str] | None = None
    if keys is not None:
        target_groups = {f"{_VIRTUAL_GROUP_PREFIX}{virtual_layer_spec(k).key}" for k in keys}
    member_uuids = _virtual_group_member_uuids(pcb, target_groups)
    removed = 0
    for attr in ("gr_lines", "gr_arcs", "gr_circles", "gr_polys", "gr_rects"):
        items = getattr(pcb, attr, None)
        if not items:
            continue
        kept = [it for it in items if str(getattr(it, "uuid", "") or "") not in member_uuids]
        removed += len(items) - len(kept)
        setattr(pcb, attr, kept)
    if pcb.groups:
        pcb.groups = [
            g
            for g in pcb.groups
            if not (
                str(getattr(g, "name", "") or "").startswith(_VIRTUAL_GROUP_PREFIX)
                and (target_groups is None or str(getattr(g, "name", "")) in target_groups)
            )
        ]
    for fp in pcb.footprints or ():
        fp_targets = (
            virtual_group_names_for_footprint_side(
                target_groups, str(getattr(fp, "layer", "") or "")
            )
            if target_groups is not None
            else None
        )
        for attr in ("fp_lines", "fp_arcs", "fp_circles", "fp_polys", "fp_rects"):
            items = getattr(fp, attr, None)
            if not items:
                continue
            kept = [it for it in items if str(getattr(it, "uuid", "") or "") not in member_uuids]
            removed += len(items) - len(kept)
            setattr(fp, attr, kept)
        if getattr(fp, "groups", None):
            fp.groups = [
                g
                for g in fp.groups
                if not (
                    str(getattr(g, "name", "") or "").startswith(_VIRTUAL_GROUP_PREFIX)
                    and (fp_targets is None or str(getattr(g, "name", "")) in fp_targets)
                )
            ]
    return removed


def detect_user_layer_collisions(
    pcb: KiCadPcb,
    layers: Sequence[str],
    layer_map: Mapping[str, str] | None = None,
) -> tuple[UserLayerCollision, ...]:
    """Detect non-virtual artwork already sitting on any target KiCad layer."""
    resolved = resolve_kicad_layer_map(layer_map)
    virtual_uuids = _virtual_group_member_uuids(pcb)
    counts_by_layer: dict[str, int] = {}
    for attr in ("gr_lines", "gr_arcs", "gr_circles", "gr_polys", "gr_rects", "gr_texts"):
        for it in getattr(pcb, attr, ()) or ():
            if str(getattr(it, "uuid", "") or "") in virtual_uuids:
                continue
            klayer = str(getattr(it, "layer", "") or "")
            if klayer:
                counts_by_layer[klayer] = counts_by_layer.get(klayer, 0) + 1

    collisions: list[UserLayerCollision] = []
    seen: set[tuple[str, str]] = set()
    for raw_key in layers:
        spec = virtual_layer_spec(raw_key)
        klayer = resolved[spec.key]
        cnt = counts_by_layer.get(klayer, 0)
        if cnt > 0 and (spec.key, klayer) not in seen:
            seen.add((spec.key, klayer))
            collisions.append(UserLayerCollision(spec.key, klayer, cnt))
    return tuple(collisions)


def _sample_outline_points(outline: PlacedOutline) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for piece in outline.pieces:
        if isinstance(piece, PlacedArc):
            steps = max(6, int(math.ceil(abs(piece.sweep) / (math.pi / 16.0))))
            for s in range(steps):
                pts.append(_to_kicad_mm(piece.point_at(s / steps)))
        else:
            pts.append(_to_kicad_mm(piece))
    return pts


def _shape_to_kicad_primitives(
    pcb: KiCadPcb,
    shape: object,
    klayer: str,
    *,
    filled: bool,
    stroke_width_mm: float = 0.08,
) -> list[str]:
    uuids: list[str] = []
    if isinstance(shape, PlacedDisk):
        cx, cy = _to_kicad_mm(shape.center)
        r_mm = round(shape.radius * _NM_TO_MM, 6)
        uid = str(uuid.uuid4())
        pcb.gr_circles.append(
            GrCircle(
                center_x=cx,
                center_y=cy,
                end_x=round(cx + r_mm, 6),
                end_y=cy,
                layer=klayer,
                stroke=Stroke(width=0.0 if filled else stroke_width_mm, type=StrokeType.SOLID),
                fill=FillType.SOLID if filled else FillType.NONE,
                uuid=uid,
            )
        )
        uuids.append(uid)
    elif isinstance(shape, PlacedRect):
        pts = [_to_kicad_mm(pt) for pt in shape.corners]
        uid = str(uuid.uuid4())
        pcb.gr_polys.append(
            GrPoly(
                points=pts,
                layer=klayer,
                stroke=Stroke(width=0.0 if filled else stroke_width_mm, type=StrokeType.SOLID),
                fill=FillType.SOLID if filled else FillType.NONE,
                uuid=uid,
            )
        )
        uuids.append(uid)
    elif isinstance(shape, PlacedCapsule):
        # Sample capsule boundary into a closed polygon
        ax, ay = shape.start
        bx, by = shape.end
        r = shape.radius
        dx, dy = bx - ax, by - ay
        length = math.hypot(dx, dy)
        ang = math.atan2(dy, dx) if length > 1e-6 else 0.0
        pts_nm: list[PlacedPoint] = []
        steps = 12
        for i in range(steps + 1):
            a = ang - math.pi / 2.0 + math.pi * (i / steps)
            pts_nm.append((bx + r * math.cos(a), by + r * math.sin(a)))
        for i in range(steps + 1):
            a = ang + math.pi / 2.0 + math.pi * (i / steps)
            pts_nm.append((ax + r * math.cos(a), ay + r * math.sin(a)))
        pts = [_to_kicad_mm(pt) for pt in pts_nm]
        uid = str(uuid.uuid4())
        pcb.gr_polys.append(
            GrPoly(
                points=pts,
                layer=klayer,
                stroke=Stroke(width=0.0 if filled else stroke_width_mm, type=StrokeType.SOLID),
                fill=FillType.SOLID if filled else FillType.NONE,
                uuid=uid,
            )
        )
        uuids.append(uid)
    elif isinstance(shape, PlacedOutline):
        pts = _sample_outline_points(shape)
        if len(pts) >= 3:
            uid = str(uuid.uuid4())
            pcb.gr_polys.append(
                GrPoly(
                    points=pts,
                    layer=klayer,
                    stroke=Stroke(width=0.0 if filled else stroke_width_mm, type=StrokeType.SOLID),
                    fill=FillType.SOLID if filled else FillType.NONE,
                    uuid=uid,
                )
            )
            uuids.append(uid)
    return uuids


def _emit_placed_item(pcb: KiCadPcb, item: PlacedItem, klayer: str) -> list[str]:
    if isinstance(item, PlacedStroke):
        w_mm = max(0.015, round(item.width * _NM_TO_MM, 6))
        uid = str(uuid.uuid4())
        if item.center is not None:
            cx, cy = item.center
            r = math.hypot(item.start[0] - cx, item.start[1] - cy)
            if math.dist(item.start, item.end) <= 10.0 and r > 1.0:
                c_mm = _to_kicad_mm(item.center)
                r_mm = round(r * _NM_TO_MM, 6)
                pcb.gr_circles.append(
                    GrCircle(
                        center_x=c_mm[0],
                        center_y=c_mm[1],
                        end_x=round(c_mm[0] + r_mm, 6),
                        end_y=c_mm[1],
                        layer=klayer,
                        stroke=Stroke(width=w_mm, type=StrokeType.SOLID),
                        fill=FillType.NONE,
                        uuid=uid,
                    )
                )
                return [uid]
            a0 = math.atan2(item.start[1] - cy, item.start[0] - cx)
            a1 = math.atan2(item.end[1] - cy, item.end[0] - cx)
            if item.clockwise:
                da = -((a0 - a1) % math.tau)
            else:
                da = (a1 - a0) % math.tau
            mid_ang = a0 + 0.5 * da
            mid_nm = (cx + r * math.cos(mid_ang), cy + r * math.sin(mid_ang))
            s_mm = _to_kicad_mm(item.start)
            m_mm = _to_kicad_mm(mid_nm)
            e_mm = _to_kicad_mm(item.end)
            pcb.gr_arcs.append(
                GrArc(
                    start_x=s_mm[0],
                    start_y=s_mm[1],
                    mid_x=m_mm[0],
                    mid_y=m_mm[1],
                    end_x=e_mm[0],
                    end_y=e_mm[1],
                    layer=klayer,
                    stroke=Stroke(width=w_mm, type=StrokeType.SOLID),
                    uuid=uid,
                )
            )
            return [uid]
        s_mm = _to_kicad_mm(item.start)
        e_mm = _to_kicad_mm(item.end)
        pcb.gr_lines.append(
            GrLine(
                start_x=s_mm[0],
                start_y=s_mm[1],
                end_x=e_mm[0],
                end_y=e_mm[1],
                layer=klayer,
                stroke=Stroke(width=w_mm, type=StrokeType.SOLID),
                uuid=uid,
            )
        )
        return [uid]
    if isinstance(item, (PlacedArea, PlacedLand)):
        return _shape_to_kicad_primitives(pcb, item.shape, klayer, filled=True)
    return []


def _parse_user_layer_index(layer_name: str) -> int | None:
    if not layer_name.startswith("User."):
        return None
    suffix = layer_name[5:]
    if suffix.isdigit():
        idx = int(suffix)
        return idx if 1 <= idx <= 45 else None
    return None


def _user_layer_ordinal(pcb: KiCadPcb, user_index: int) -> int:
    """Compute a KiCad-compatible layer ordinal for ``User.<user_index>``."""
    existing_by_idx: dict[int, int] = {}
    used_ordinals: set[int] = set()
    for layer in pcb.layers or ():
        used_ordinals.add(int(getattr(layer, "ordinal", -1)))
        idx = _parse_user_layer_index(str(getattr(layer, "canonical_name", "") or ""))
        if idx is not None:
            existing_by_idx[idx] = int(getattr(layer, "ordinal", -1))
    if user_index in existing_by_idx:
        return existing_by_idx[user_index]
    if 1 in existing_by_idx and 2 in existing_by_idx:
        step = existing_by_idx[2] - existing_by_idx[1]
        if step > 0:
            candidate = existing_by_idx[1] + step * (user_index - 1)
            if candidate not in used_ordinals:
                return candidate
    version = int(getattr(pcb, "version", 20241229) or 20241229)
    candidate = (39 + 2 * (user_index - 1)) if version >= 20240000 else (49 + user_index)
    while candidate in used_ordinals:
        candidate += 1
    return candidate


def _plan_user_layer_specs(
    active_keys: Sequence[str],
    resolved_map: Mapping[str, str],
    explicit_map: Mapping[str, str] | None,
) -> dict[str, BakedUserLayerSpec]:
    """Resolve ``User.<N>`` layer types and display names, pairing front/back categories."""
    explicit_canon: dict[str, str] | None = None
    if explicit_map is not None:
        explicit_canon = {}
        for raw_key, klayer in explicit_map.items():
            canon = canonical_virtual_layer_key(raw_key)
            if canon is not None:
                explicit_canon[canon] = str(klayer).strip()

    active_set = set(active_keys)
    pair_suffixes: dict[tuple[str, str], list[str]] = {}
    unpaired_labels: dict[str, list[str]] = {}
    handled_keys: set[str] = set()

    for top_key, bot_key, suffix in _PAIRED_VIRTUAL_CATEGORIES:
        if top_key not in active_set and bot_key not in active_set:
            continue
        if explicit_canon is None:
            has_both = True
        else:
            has_both = (
                (top_key in explicit_canon or top_key in active_set)
                and (bot_key in explicit_canon or bot_key in active_set)
            )
        top_layer = resolved_map[top_key]
        bot_layer = resolved_map[bot_key]
        if (
            has_both
            and _parse_user_layer_index(top_layer) is not None
            and _parse_user_layer_index(bot_layer) is not None
            and top_layer != bot_layer
        ):
            bucket = pair_suffixes.setdefault((top_layer, bot_layer), [])
            if suffix not in bucket:
                bucket.append(suffix)
            handled_keys.add(top_key)
            handled_keys.add(bot_key)

    for vkey in active_keys:
        if vkey in handled_keys:
            continue
        klayer = resolved_map[vkey]
        if _parse_user_layer_index(klayer) is None:
            continue
        bucket = unpaired_labels.setdefault(klayer, [])
        if vkey not in bucket:
            bucket.append(vkey)

    specs: dict[str, BakedUserLayerSpec] = {}
    paired_layers: dict[str, tuple[LayerType, str]] = {}
    for (front_layer, back_layer), suffixes in pair_suffixes.items():
        joined = " / ".join(suffixes)
        for klayer, ltype, partner, label in (
            (front_layer, LayerType.FRONT, back_layer, f"F.{joined}"),
            (back_layer, LayerType.BACK, front_layer, f"B.{joined}"),
        ):
            prior = paired_layers.get(klayer)
            if prior is not None:
                raise ValueError(
                    f"Conflicting KiCad layer-pair mapping for {klayer}: "
                    f"already paired as {prior[0].value} with {prior[1]}, "
                    f"cannot also pair as {ltype.value} with {partner}"
                )
            if klayer in unpaired_labels:
                raise ValueError(
                    f"Conflicting KiCad layer mapping for {klayer}: "
                    f"cannot mix paired {ltype.value} layer ({label}) with unpaired "
                    f"{', '.join(unpaired_labels[klayer])}"
                )
            paired_layers[klayer] = (ltype, partner)
            specs[klayer] = BakedUserLayerSpec(
                canonical_name=klayer,
                layer_type=ltype,
                user_name=label,
            )

    for klayer, keys in unpaired_labels.items():
        specs[klayer] = BakedUserLayerSpec(
            canonical_name=klayer,
            layer_type=LayerType.USER,
            user_name=" / ".join(keys),
        )

    return dict(
        sorted(specs.items(), key=lambda item: _parse_user_layer_index(item[0]) or 0)
    )


def _apply_user_layer_specs(
    pcb: KiCadPcb,
    specs: Mapping[str, BakedUserLayerSpec],
    *,
    rename_user_layers: bool,
) -> tuple[dict[str, str], dict[str, BakedUserLayerSpec]]:
    """Ensure ``User.<N>`` layers exist in ``pcb.layers`` with pair types and display names."""
    existing_by_name = {
        str(getattr(layer, "canonical_name", "") or ""): layer for layer in (pcb.layers or ())
    }
    applied_names: dict[str, str] = {}
    applied_specs: dict[str, BakedUserLayerSpec] = {}
    for klayer, spec in specs.items():
        existing = existing_by_name.get(klayer)
        if existing is not None:
            existing.layer_type = spec.layer_type
            if rename_user_layers:
                existing.user_name = spec.user_name
                effective_name = spec.user_name
            else:
                effective_name = existing.user_name or ""
        else:
            user_idx = _parse_user_layer_index(klayer)
            if user_idx is None:
                continue
            effective_name = spec.user_name if rename_user_layers else ""
            new_layer = Layer(
                ordinal=_user_layer_ordinal(pcb, user_idx),
                canonical_name=klayer,
                layer_type=spec.layer_type,
                user_name=effective_name or None,
            )
            pcb.layers.append(new_layer)
            existing_by_name[klayer] = new_layer
        if rename_user_layers:
            applied_names[klayer] = spec.user_name
        applied_specs[klayer] = BakedUserLayerSpec(
            canonical_name=klayer,
            layer_type=spec.layer_type,
            user_name=effective_name,
        )
    return applied_names, applied_specs


def bake_virtual_layers_to_pcb(
    pcb: KiCadPcb,
    view: FabView,
    options: BakeVirtualLayersOptions | None = None,
) -> BakeVirtualLayersReport:
    """Bake selected virtual fab layers into ``pcb`` in place."""
    from . import build_virtual_layer

    opts = options if options is not None else BakeVirtualLayersOptions()
    if any(fp.transform.scale_x != 1 or fp.transform.scale_y != 1 for fp in pcb.footprints):
        raise ValueError("Virtual documentation baking of scaled footprints is not supported yet")
    resolved = resolve_kicad_layer_map(opts.layer_map)

    collisions = detect_user_layer_collisions(pcb, opts.layers, resolved)
    if collisions and not opts.force:
        names = ", ".join(f"{c.kicad_layer} ({c.existing_count} items)" for c in collisions)
        raise ValueError(
            f"Refusing to bake virtual layers onto occupied KiCad layer(s): {names}. "
            "Remap target layers or pass force=True."
        )

    reports: list[BakeLayerReport] = []
    active_keys: list[str] = []
    seen_keys: set[str] = set()
    for raw_key in opts.layers:
        spec = virtual_layer_spec(raw_key)
        if spec.key in seen_keys:
            continue
        seen_keys.add(spec.key)
        active_keys.append(spec.key)
        klayer = resolved[spec.key]
        group_name = f"{_VIRTUAL_GROUP_PREFIX}{spec.key}"
        removed = 0
        if opts.clear_existing:
            removed = clear_baked_virtual_layers(pcb, keys=(spec.key,))

        result = build_virtual_layer(view, spec.key, opts.virtual_options)
        member_uuids: list[str] = []
        owners: dict[str, str] = {}
        for item in result.placed:
            emitted = _emit_placed_item(pcb, item, klayer)
            member_uuids.extend(emitted)
            if item.id in result.owners:
                owners.update((uid, result.owners[item.id]) for uid in emitted)
        if member_uuids:
            pcb.groups.append(
                Group(
                    name=group_name,
                    uuid=str(uuid.uuid4()),
                    members=member_uuids,
                )
            )
        reports.append(
            BakeLayerReport(
                virtual_key=spec.key,
                kicad_layer=klayer,
                group_name=group_name,
                items_written=len(member_uuids),
                removed_previous=removed,
                owners=owners,
            )
        )
    planned_specs = _plan_user_layer_specs(active_keys, resolved, opts.layer_map)
    names, applied_specs = _apply_user_layer_specs(
        pcb, planned_specs, rename_user_layers=opts.rename_user_layers
    )
    return BakeVirtualLayersReport(
        layers=tuple(reports),
        collisions=collisions,
        layer_names=names,
        layer_specs=applied_specs,
    )


__all__ = [
    "DEFAULT_KICAD_VIRTUAL_LAYER_MAP",
    "DEFAULT_VDOC_LAYER_PRESET",
    "VDOC_LAYER_PRESETS",
    "BakedUserLayerSpec",
    "BakeLayerReport",
    "BakeVirtualLayersOptions",
    "BakeVirtualLayersReport",
    "UserLayerCollision",
    "bake_virtual_layers_to_pcb",
    "clear_baked_virtual_layers",
    "detect_user_layer_collisions",
    "normalize_vdoc_preset",
    "paired_virtual_counterpart",
    "resolve_kicad_layer_map",
    "resolve_vdoc_preset_layer_map",
    "virtual_group_names_for_footprint_side",
]
