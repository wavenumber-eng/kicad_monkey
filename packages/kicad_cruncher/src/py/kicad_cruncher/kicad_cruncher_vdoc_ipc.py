"""Plan and apply the vdoc Fab layer bake in an open KiCad PCB editor."""

from __future__ import annotations

import re
from collections.abc import Mapping
from dataclasses import dataclass, field
from hashlib import sha256
from pathlib import Path
from typing import TYPE_CHECKING
from uuid import uuid4

from kicad_monkey import KiCadPcb, parse_sexp
from kicad_monkey.fab.virtual import (
    BakeVirtualLayersOptions,
    bake_virtual_layers_to_pcb,
    resolve_vdoc_preset_layer_map,
)
from kicad_monkey.fab.virtual._bake import (
    BakedUserLayerSpec,
    _parse_user_layer_index,
    _user_layer_ordinal,
    virtual_group_names_for_footprint_side,
)
from kicad_monkey.kicad_base import find_all_elements, find_element, get_value
from kicad_monkey.kicad_pcb_gr_arc import GrArc
from kicad_monkey.kicad_pcb_gr_circle import FillType, GrCircle
from kicad_monkey.kicad_pcb_gr_line import GrLine
from kicad_monkey.kicad_pcb_gr_poly import GrPoly
from kicad_monkey.kicad_pcb_other import Group as PcbGroup
from kicad_monkey.kicad_sexpr import QuotedString, SexpWriter

from kicad_cruncher.kicad_cruncher_live_ipc import live_board_path

if TYPE_CHECKING:
    from kipy.board import Board
    from kipy.board_types import BoardShape
    from kipy.proto.board.board_types_pb2 import BoardLayer

FAB_OUTLINE_LAYERS = {
    "ASSEMBLY_OUTLINES_TOP": "F.Fab",
    "ASSEMBLY_OUTLINES_BOTTOM": "B.Fab",
}

LIVE_VDOC_KEYS = (
    frozenset(FAB_OUTLINE_LAYERS)
    | {"CUTOUTS"}
    | {
        f"{category}_{side}"
        for category in (
            "PIN1",
            "DIODES",
            "RESISTORS",
            "CAPACITORS",
            "INDUCTORS",
            "ASSEMBLY_DESIGNATORS",
            "PAD_LABELS",
        )
        for side in ("TOP", "BOTTOM")
    }
)

_LIVE_NAMED_DOC_LAYERS = frozenset(
    {
        "F.Fab",
        "B.Fab",
        "Eco1.User",
        "Eco2.User",
        "Dwgs.User",
        "Cmts.User",
        "User.Drawings",
        "User.Comments",
        "User.Eco1",
        "User.Eco2",
    }
)

VdocGraphic = GrLine | GrArc | GrCircle | GrPoly


@dataclass(frozen=True)
class LiveVdocGroup:
    name: str
    layer: str
    graphics: tuple[VdocGraphic, ...]
    owners: Mapping[str, str] = field(default_factory=dict)


@dataclass(frozen=True)
class LiveVdocPlan:
    board_path: Path
    snapshot_sha256: str
    groups: tuple[LiveVdocGroup, ...]
    layer_names: Mapping[str, str] = field(default_factory=dict)
    layer_specs: Mapping[str, BakedUserLayerSpec] = field(default_factory=dict)
    added_layers: frozenset[str] = field(default_factory=frozenset)


@dataclass(frozen=True)
class LiveVdocIpcResult:
    """Outcome of a pure live-IPC virtual layer refresh (single Ctrl+Z commit, no reload)."""

    graphics_written: int
    removed_groups: int = 0
    removed_graphics: int = 0
    enabled_layers: tuple[str, ...] = ()
    stamped_footprints: int = 0
    stamped_properties: int = 0
    params_note: str | None = None


def _digest(source: str) -> str:
    return sha256(source.encode("utf-8")).hexdigest()


def plan_live_vdoc(
    source: str,
    *,
    board_path: Path,
    options: BakeVirtualLayersOptions,
    variant: str | None = None,
) -> LiveVdocPlan:
    """Bake on a model of the live snapshot and collect only the generated groups."""
    layer_map = options.layer_map or resolve_vdoc_preset_layer_map()
    if not options.layers:
        raise ValueError("Select at least one live vdoc layer")
    for key in options.layers:
        if key not in LIVE_VDOC_KEYS:
            raise ValueError(f"Live vdoc does not support {key}")
        layer = layer_map.get(key)
        if layer not in _LIVE_NAMED_DOC_LAYERS and not re.fullmatch(
            r"User\.(?:[1-9]|[1-3][0-9]|4[0-5])", layer or ""
        ):
            raise ValueError(f"Live vdoc requires a canonical Fab or User layer for {key}")
    raw = parse_sexp(source)
    selected_groups = {f"Virtual_{key}" for key in options.layers}
    target_layers = {layer_map[key] for key in options.layers}
    stale_groups = set(selected_groups)
    for container in (raw, *find_all_elements(raw, "footprint")):
        gfx_layers = {
            str(uid): str(get_value(node, "layer") or "")
            for node in container
            if isinstance(node, list)
            and node
            and isinstance(node[0], str)
            and node[0].startswith(("fp_", "gr_"))
            and (uid := get_value(node, "uuid"))
        }
        for grp in find_all_elements(container, "group"):
            gname = str(grp[1])
            if not gname.startswith("Virtual_"):
                continue
            members = find_element(grp, "members") or ["members"]
            if any(gfx_layers.get(str(uid)) in target_layers for uid in members[1:]):
                stale_groups.add(gname)
    _remove_footprint_vdoc(raw, stale_groups)
    pcb = KiCadPcb.from_sexp(raw)
    enabled = {layer.canonical_name for layer in pcb.layers}
    pcb.source_path = board_path
    view = pcb.fab(variant=variant).view()
    report = bake_virtual_layers_to_pcb(
        pcb,
        view,
        BakeVirtualLayersOptions(
            layers=options.layers,
            layer_map=layer_map,
            virtual_options=options.virtual_options,
            clear_existing=True,
            # Live vdoc adds its own groups alongside existing hand-drawn artwork.
            force=True,
            rename_user_layers=options.rename_user_layers,
        ),
    )
    graphics = {
        shape.uuid: shape
        for shape in (
            *pcb.gr_lines,
            *pcb.gr_arcs,
            *pcb.gr_circles,
            *pcb.gr_polys,
        )
    }
    groups = {group.name: group for group in pcb.groups}
    layer_specs = dict(report.layer_specs)
    added_layers = frozenset(key for key in layer_specs if key not in enabled)
    return LiveVdocPlan(
        board_path.resolve(),
        _digest(source),
        tuple(
            LiveVdocGroup(
                layer.group_name,
                layer.kicad_layer,
                tuple(graphics[key] for key in groups[layer.group_name].members)
                if layer.group_name in groups
                else (),
                layer.owners,
            )
            for layer in report.layers
        ),
        dict(report.layer_names),
        layer_specs,
        added_layers,
    )


_GRAPHIC_TYPES = {"line", "arc", "circle", "poly", "rect"}


def _remove_footprint_vdoc(board: list, names: set[str]) -> None:
    """Remove selected generated groups in a scratch tree, including legacy root groups."""
    for container in (board, *find_all_elements(board, "footprint")):
        target_names = (
            names
            if container is board
            else virtual_group_names_for_footprint_side(
                names, str(get_value(container, "layer") or "F.Cu")
            )
        )
        managed = [
            group
            for group in find_all_elements(container, "group")
            if str(group[1]) in target_names
        ]
        children = {
            str(uid): node
            for node in container
            if isinstance(node, list)
            and node
            and isinstance(node[0], str)
            and node[0].startswith(("fp_", "gr_"))
            and node[0].partition("_")[2] in _GRAPHIC_TYPES
            and (uid := get_value(node, "uuid"))
        }
        all_item_uuids = {
            str(uid)
            for node in container
            if isinstance(node, list) and node and (uid := get_value(node, "uuid"))
        }
        remove = {id(group) for group in managed}
        for group in managed:
            for member in find_all_elements(group, "members"):
                for uid in member[1:]:
                    uid_str = str(uid)
                    if uid_str in children:
                        remove.add(id(children[uid_str]))
                    elif uid_str in all_item_uuids:
                        raise ValueError(f"Generated group {group[1]} has an unexpected member")
        container[:] = [node for node in container if id(node) not in remove]


def _layer_entries(board: list) -> dict[str, list]:
    layers = find_element(board, "layers") or []
    return {str(entry[1]): entry for entry in layers[1:] if isinstance(entry, list)}


def _set_layer_display_name(entry: list, name: str) -> None:
    """Set or insert a layer's optional display name without clobbering a trailing ``hide`` token."""
    quoted = QuotedString(name)
    if len(entry) > 3 and str(entry[3]) != "hide":
        entry[3] = quoted
    else:
        entry.insert(3, quoted)


def _clear_layer_display_name(entry: list) -> None:
    """Remove a layer's optional display name while preserving any trailing ``hide`` token."""
    if len(entry) > 3 and str(entry[3]) != "hide":
        del entry[3]


def _apply_layer_specs_to_sexp(
    root: list,
    pcb: KiCadPcb,
    plan: LiveVdocPlan,
) -> set[str]:
    """Update existing ``User.<N>`` entries and enable any newly paired ``User.<N>`` layers."""
    layers_elem = find_element(root, "layers")
    if layers_elem is None:
        layers_elem = ["layers"]
        root.append(layers_elem)
    entries = _layer_entries(root)

    # Apply typed layer specs (including enabling both sides of a front/back User pair).
    for key, spec in plan.layer_specs.items():
        entry = entries.get(key)
        if entry is not None:
            if len(entry) > 2:
                entry[2] = spec.layer_type.value
            if key in plan.layer_names:
                _set_layer_display_name(entry, plan.layer_names[key])
        else:
            user_idx = _parse_user_layer_index(key)
            if user_idx is None:
                continue
            ordinal = _user_layer_ordinal(pcb, user_idx)
            new_entry: list[object] = [ordinal, QuotedString(key), spec.layer_type.value]
            if spec.user_name:
                new_entry.append(QuotedString(spec.user_name))
            # Insert in canonical User.N order among existing User.N layers (after copper/fixed layers).
            insert_at = len(layers_elem)
            for idx in range(1, len(layers_elem)):
                cand = layers_elem[idx]
                if not isinstance(cand, list) or len(cand) < 2:
                    continue
                cand_user_idx = _parse_user_layer_index(str(cand[1]))
                if cand_user_idx is not None and cand_user_idx > user_idx:
                    insert_at = idx
                    break
            layers_elem.insert(insert_at, new_entry)
            entries[key] = new_entry
            # Keep pcb.layers aware of the allocated ordinal so subsequent newly added layers stay unique.
            from kicad_monkey.kicad_pcb_other import Layer

            pcb.layers.append(
                Layer(
                    ordinal=ordinal,
                    canonical_name=key,
                    layer_type=spec.layer_type,
                    user_name=spec.user_name or None,
                )
            )

    # Fallback for any direct plan.layer_names not present in layer_specs.
    for key, name in plan.layer_names.items():
        if key in plan.layer_specs:
            continue
        entry = entries.get(key)
        if entry is not None:
            _set_layer_display_name(entry, name)

    return set(entries)


def _board_graphic_to_footprint_sexp(graphic: VdocGraphic, transform: Any) -> list:
    """Convert a board-space vdoc graphic into a footprint-owned ``fp_*`` S-expr."""
    import math

    non_uniform = not transform.is_uniform_scale
    lin_scale = transform.linear_scale

    def _unscale_stroke(node: list) -> None:
        if transform.is_unit_scale or lin_scale <= 0.0:
            return
        for leaf in node[1:]:
            if isinstance(leaf, list) and leaf and leaf[0] == "stroke":
                for sub in leaf[1:]:
                    if isinstance(sub, list) and len(sub) >= 2 and sub[0] == "width":
                        sub[1] = round(float(sub[1]) / lin_scale, 6)

    if non_uniform and isinstance(graphic, GrCircle):
        cx, cy = float(graphic.center_x), float(graphic.center_y)
        r = math.hypot(float(graphic.end_x) - cx, float(graphic.end_y) - cy)
        pts = [
            transform.unmap_point(
                cx + r * math.cos(2.0 * math.pi * i / 36.0),
                cy + r * math.sin(2.0 * math.pi * i / 36.0),
            )
            for i in range(36)
        ]
        poly = GrPoly(
            points=pts,
            layer=graphic.layer,
            stroke=graphic.stroke,
            fill=graphic.fill,
            uuid=graphic.uuid,
        ).to_sexp()
        poly[0] = "fp_poly"
        for leaf in poly[1:]:
            if isinstance(leaf, list) and leaf and leaf[0] == "pts":
                for pt in leaf[1:]:
                    pt[1:] = [round(axis, 6) for axis in pt[1:]]
        _unscale_stroke(poly)
        return poly

    if non_uniform and isinstance(graphic, GrArc):
        # Sample the circular board-space arc and unmap into footprint-local polyline.
        ax, ay = float(graphic.start_x), float(graphic.start_y)
        bx, by = float(graphic.mid_x), float(graphic.mid_y)
        cx, cy = float(graphic.end_x), float(graphic.end_y)
        d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by))
        pts_board: list[tuple[float, float]] = [(ax, ay), (bx, by), (cx, cy)]
        if abs(d) > 1e-9:
            a2 = ax * ax + ay * ay
            b2 = bx * bx + by * by
            c2 = cx * cx + cy * cy
            ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d
            uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d
            rad = math.hypot(ax - ux, ay - uy)
            a0 = math.atan2(ay - uy, ax - ux)
            am = math.atan2(by - uy, bx - ux)
            a1 = math.atan2(cy - uy, cx - ux)
            ccw_m = (am - a0) % (2.0 * math.pi)
            ccw_1 = (a1 - a0) % (2.0 * math.pi)
            sweep = ccw_1 if ccw_m <= ccw_1 else ccw_1 - 2.0 * math.pi
            segs = max(8, min(36, int(math.ceil(abs(sweep) / (2.0 * math.pi) * 36.0))))
            pts_board = [
                (
                    ux + rad * math.cos(a0 + sweep * i / segs),
                    uy + rad * math.sin(a0 + sweep * i / segs),
                )
                for i in range(segs + 1)
            ]
        pts_local = [transform.unmap_point(px, py) for px, py in pts_board]
        poly = GrPoly(
            points=pts_local,
            layer=graphic.layer,
            stroke=graphic.stroke,
            fill="none",
            uuid=graphic.uuid,
        ).to_sexp()
        poly[0] = "fp_poly"
        for leaf in poly[1:]:
            if isinstance(leaf, list) and leaf and leaf[0] == "pts":
                for pt in leaf[1:]:
                    pt[1:] = [round(axis, 6) for axis in pt[1:]]
        _unscale_stroke(poly)
        return poly

    native = graphic.to_sexp()
    native[0] = "fp_" + native[0].split("_", 1)[1]
    for leaf in native[1:]:
        if not isinstance(leaf, list):
            continue
        if leaf[0] in {"start", "mid", "end", "center"}:
            points = (leaf,)
        elif leaf[0] == "pts":
            points = leaf[1:]
        else:
            continue
        for pt in points:
            pt[1:] = [round(axis, 6) for axis in transform.unmap_point(*pt[1:])]
    _unscale_stroke(native)
    return native


def render_footprint_vdoc(source: str, plan: LiveVdocPlan) -> str:
    """Materialize the selected Fab graphics as native graphics owned by placed footprints."""
    if _digest(source) != plan.snapshot_sha256:
        raise ValueError("The board changed after the vdoc plan was captured")
    root = parse_sexp(source)
    _remove_footprint_vdoc(root, {group.name for group in plan.groups})
    nodes: dict[str, list] = {}
    for node in find_all_elements(root, "footprint"):
        uid = get_value(node, "uuid")
        if not uid:
            raise ValueError("Footprint is missing a UUID; cannot attach footprint-owned vdoc")
        uid_str = str(uid)
        if uid_str in nodes:
            raise ValueError(f"Duplicate footprint UUID {uid_str}; cannot attach footprint-owned vdoc")
        nodes[uid_str] = node
    pcb = KiCadPcb.from_sexp(root)
    footprints = {fp.uuid: fp for fp in pcb.footprints}
    enabled = _apply_layer_specs_to_sexp(root, pcb, plan)

    for group in plan.groups:
        if group.graphics and group.layer not in enabled:
            raise ValueError(f"Enable {group.layer} on the PCB before writing vdoc")
        members: dict[str | None, list[str]] = {}
        for graphic in group.graphics:
            uid = graphic.uuid
            if not uid:
                raise ValueError(f"Missing graphic identifier in {group.name}")
            owner = group.owners.get(uid)
            native = graphic.to_sexp()
            if group.name == "Virtual_CUTOUTS":
                destination = root
                owner = None
            else:
                if owner is None or owner not in nodes:
                    raise ValueError(f"Missing footprint owner in {group.name}")
                destination = nodes[owner]
                transform = footprints[owner].transform
                native = _board_graphic_to_footprint_sexp(graphic, transform)
            destination.append(native)
            members.setdefault(owner, []).append(uid)
        for owner, ids in members.items():
            destination = root if owner is None else nodes[owner]
            destination.append(PcbGroup(name=group.name, uuid=str(uuid4()), members=ids).to_sexp())

    return SexpWriter().write(root)


def _ipc_shape(graphic: VdocGraphic, layer: BoardLayer.ValueType) -> BoardShape:
    from kipy.board_types import BoardArc, BoardCircle, BoardPolygon, BoardSegment
    from kipy.geometry import PolygonWithHoles, PolyLineNode, Vector2
    from kipy.proto.common.types import StrokeLineStyle

    point = Vector2.from_xy_mm
    shape: BoardShape
    if isinstance(graphic, GrLine):
        line = BoardSegment()
        line.start = point(graphic.start_x, graphic.start_y)
        line.end = point(graphic.end_x, graphic.end_y)
        shape = line
    elif isinstance(graphic, GrArc):
        arc = BoardArc()
        arc.start = point(graphic.start_x, graphic.start_y)
        arc.mid = point(graphic.mid_x, graphic.mid_y)
        arc.end = point(graphic.end_x, graphic.end_y)
        shape = arc
    elif isinstance(graphic, GrCircle):
        circle = BoardCircle()
        circle.center = point(graphic.center_x, graphic.center_y)
        circle.radius_point = point(graphic.end_x, graphic.end_y)
        shape = circle
    else:
        polygon = BoardPolygon()
        contour = PolygonWithHoles()
        contour.outline.closed = True
        for x, y in graphic.points:
            contour.outline.append(PolyLineNode.from_point(point(x, y)))
        polygon.polygons.append(contour)
        shape = polygon
    shape.layer = layer
    shape.attributes.stroke.width = round(graphic.stroke.width * 1_000_000)
    shape.attributes.stroke.style = StrokeLineStyle.SLS_SOLID
    if isinstance(graphic, (GrCircle, GrPoly)):
        shape.attributes.fill.filled = graphic.fill in {FillType.YES, FillType.SOLID}
    return shape


def _collect_existing_vdoc_ids(
    source: str,
    group_names: set[str],
) -> tuple[set[str], set[str]]:
    """Collect UUIDs of existing ``Virtual_*`` groups and their graphic members."""
    root = parse_sexp(source)
    group_ids: set[str] = set()
    graphic_ids: set[str] = set()
    for container in (root, *find_all_elements(root, "footprint")):
        target_names = (
            group_names
            if container is root
            else virtual_group_names_for_footprint_side(
                group_names, str(get_value(container, "layer") or "F.Cu")
            )
        )
        container_graphics = {
            str(uid)
            for node in container
            if isinstance(node, list)
            and node
            and isinstance(node[0], str)
            and node[0].startswith(("fp_", "gr_"))
            and node[0].partition("_")[2] in _GRAPHIC_TYPES
            and (uid := get_value(node, "uuid"))
        }
        for group in find_all_elements(container, "group"):
            if str(group[1]) not in target_names:
                continue
            gid = get_value(group, "uuid")
            if gid:
                group_ids.add(str(gid))
            for members in find_all_elements(group, "members"):
                for uid in members[1:]:
                    uid_str = str(uid)
                    if uid_str in container_graphics:
                        graphic_ids.add(uid_str)
    return group_ids, graphic_ids


def _delete_ipc_items_by_uuid(board: Board, ids: set[str]) -> None:
    """Delete board or footprint items by UUID over KiCad IPC."""
    from kipy.proto.common.commands import editor_commands_pb2 as commands
    from kipy.proto.common.types import KIID

    if not ids:
        return
    if hasattr(board, "remove_items_by_id"):
        board.remove_items_by_id([KIID(value=uid) for uid in sorted(ids)])
        return
    command = commands.DeleteItems()
    command.header.document.CopyFrom(board.document)
    command.item_ids.extend(KIID(value=uid) for uid in sorted(ids))
    board._kicad.send(command, commands.DeleteItemsResponse)


def _stamp_missing_fields_live_ipc(
    board: Board,
    detected_by_ref: Mapping[str, Mapping[str, str]],
) -> tuple[int, int, str | None]:
    """Add missing hidden virtual-layer ``Field`` properties to live footprints via IPC.

    Uses ``fp.definition.add_item(field)`` + ``board.update_items(modified_fps)``
    inside the active commit so stamped properties persist live in KiCad 10+ with
    ``Ctrl+Z`` undo, zero disk writes, and zero board reload.
    """
    if not detected_by_ref:
        return 0, 0, None

    lookup = {ref.strip().upper(): params for ref, params in detected_by_ref.items() if ref.strip()}
    if not lookup:
        return 0, 0, None

    try:
        from kipy.board_types import Field
        from kipy.geometry import Vector2
        from kipy.proto.board.board_types_pb2 import BoardLayer
    except Exception as exc:
        return 0, 0, f"IPC Field API unavailable ({exc})"

    modified_fps = []
    properties_added = 0
    for fp in board.get_footprints():
        ref = str(getattr(getattr(fp, "reference_field", None), "text", None).value or "").strip()
        wanted = lookup.get(ref.upper())
        if not wanted:
            continue
        existing_keys = {
            str(item.name).strip().casefold()
            for item in fp.texts_and_fields
            if isinstance(item, Field)
        }
        is_bottom = fp.layer == BoardLayer.BL_B_Cu
        added_here = 0
        for key, val in wanted.items():
            if not val or key.strip().casefold() in existing_keys:
                continue
            fld = Field()
            fld.name = key
            fld.layer = BoardLayer.BL_B_Fab if is_bottom else BoardLayer.BL_F_Fab
            fld.visible = False
            fld.text.value = val
            fld.text.position = fp.position
            fld.text.attributes.size = Vector2.from_xy_mm(1.0, 1.0)
            fld.text.attributes.stroke_width = 150_000
            fld.text.attributes.visible = False
            if is_bottom:
                fld.text.attributes.mirrored = True
            fp.definition.add_item(fld)
            existing_keys.add(key.strip().casefold())
            added_here += 1
        if added_here:
            modified_fps.append(fp)
            properties_added += added_here

    if not modified_fps:
        return 0, 0, None

    try:
        updated = board.update_items(modified_fps)
    except Exception as exc:
        return (
            0,
            0,
            f"KiCad IPC could not update footprint fields live ({exc}); "
            "save and run `kcr vdoc --live --reload --stamp-params` to stamp properties",
        )
    if not updated:
        return (
            0,
            0,
            "KiCad IPC did not persist footprint field updates live; "
            "save and run `kcr vdoc --live --reload --stamp-params` to stamp properties",
        )
    return len(modified_fps), properties_added, None


def apply_live_vdoc_detailed(
    board: Board,
    plan: LiveVdocPlan,
    *,
    source: str | None = None,
    detected_params: Mapping[str, Mapping[str, str]] | None = None,
) -> LiveVdocIpcResult:
    """Replace a plan's generated virtual-layer groups live over KiCad IPC.

    Automatically enables any missing target ``User.*`` layers in KiCad's Layers
    panel via ``set_enabled_layers`` and makes active target layers visible.
    Never saves to disk and never calls ``board.revert()`` — works safely on
    unsaved boards and reverts cleanly with ``Ctrl+Z`` in KiCad.
    """
    from kipy.board_types import Group
    from kipy.util.board_layer import (
        canonical_name,
        is_copper_layer,
        layer_from_canonical_name,
    )

    if live_board_path(board) != plan.board_path:
        raise ValueError("The open PCB does not match the vdoc target")

    live_source = source if source is not None else str(board.get_as_string())
    if _digest(live_source) != plan.snapshot_sha256:
        raise ValueError("The open PCB changed during the bake. Run vdoc again.")
    if str(board.get_as_string()) != live_source:
        raise ValueError("The open PCB changed during the bake. Run vdoc again.")

    enabled_layers = list(board.get_enabled_layers())
    enabled_by_canonical = {canonical_name(layer): layer for layer in enabled_layers}

    # Enable any target User.* layers not yet enabled on the open board so they
    # appear in KiCad's Layers panel immediately without requiring a disk reload.
    needed_canonical = {group.layer for group in plan.groups if group.graphics} | set(
        plan.added_layers
    )
    missing_canonical = sorted(
        name for name in needed_canonical if name not in enabled_by_canonical
    )
    newly_enabled: list[str] = []
    if (
        missing_canonical
        and hasattr(board, "set_enabled_layers")
        and hasattr(board, "get_copper_layer_count")
    ):
        non_copper = [layer for layer in enabled_layers if not is_copper_layer(layer)]
        non_copper_set = set(non_copper)
        for name in missing_canonical:
            try:
                layer_id = layer_from_canonical_name(name)
            except Exception:
                continue
            if not is_copper_layer(layer_id) and layer_id not in non_copper_set:
                non_copper.append(layer_id)
                non_copper_set.add(layer_id)
                newly_enabled.append(name)
        if newly_enabled:
            copper_count = int(board.get_copper_layer_count())
            enabled_layers = list(board.set_enabled_layers(copper_count, non_copper))
            enabled_by_canonical = {canonical_name(layer): layer for layer in enabled_layers}

    pending_groups: list[tuple[LiveVdocGroup, list[BoardShape]]] = []
    active_layer_ids: set[BoardLayer.ValueType] = set()
    for group in plan.groups:
        if not group.graphics:
            continue
        layer = enabled_by_canonical.get(group.layer)
        if layer is None:
            raise ValueError(f"Enable {group.layer} on the open PCB before applying vdoc")
        active_layer_ids.add(layer)
        generated = [_ipc_shape(graphic, layer) for graphic in group.graphics]
        pending_groups.append((group, generated))

    stale_group_ids, stale_graphic_ids = _collect_existing_vdoc_ids(
        live_source, {group.name for group in plan.groups}
    )

    if not pending_groups and not stale_group_ids and not stale_graphic_ids and not detected_params:
        return LiveVdocIpcResult(
            graphics_written=0,
            enabled_layers=tuple(newly_enabled),
        )

    created_by_group: list[tuple[str, list[object]]] = []
    stamped_fps = 0
    stamped_props = 0
    params_note: str | None = None

    commit = board.begin_commit()
    try:
        if stale_group_ids:
            _delete_ipc_items_by_uuid(board, stale_group_ids)
        if stale_graphic_ids:
            _delete_ipc_items_by_uuid(board, stale_graphic_ids)
        for group, generated in pending_groups:
            created = board.create_items(generated)
            if len(created) != len(generated):
                raise RuntimeError(f"KiCad created an incomplete group {group.name}")
            created_by_group.append((group.name, list(created)))
        if detected_params:
            stamped_fps, stamped_props, params_note = _stamp_missing_fields_live_ipc(
                board, detected_params
            )
    except Exception:
        board.drop_commit(commit)
        raise
    board.push_commit(commit, "KiCad Cruncher Refresh Virtual Layers")

    # KiCad 10 validates a new PCB_GROUP's member layers against items already
    # committed to the board, so create the Virtual_* groups right after the
    # graphics commit pushes.
    if created_by_group:
        grp_commit = board.begin_commit()
        try:
            groups_to_create = []
            for group_name, created_items in created_by_group:
                new_group = Group()
                new_group.proto.name = group_name
                new_group.items = created_items  # type: ignore[assignment]
                groups_to_create.append(new_group)
            created_groups = board.create_items(groups_to_create)
            if len(created_groups) != len(groups_to_create):
                raise RuntimeError(
                    f"KiCad created only {len(created_groups)}/{len(groups_to_create)} Virtual_* groups"
                )
        except Exception:
            board.drop_commit(grp_commit)
            raise
        board.push_commit(grp_commit, "KiCad Cruncher Group Virtual Layers")

    if (
        active_layer_ids
        and hasattr(board, "get_visible_layers")
        and hasattr(board, "set_visible_layers")
    ):
        try:
            visible = list(board.get_visible_layers())
            visible_set = set(visible)
            added_vis = [lyr for lyr in active_layer_ids if lyr not in visible_set]
            if added_vis:
                board.set_visible_layers([*visible, *added_vis])
        except Exception:
            pass

    return LiveVdocIpcResult(
        graphics_written=sum(len(generated) for _, generated in pending_groups),
        removed_groups=len(stale_group_ids),
        removed_graphics=len(stale_graphic_ids),
        enabled_layers=tuple(newly_enabled),
        stamped_footprints=stamped_fps,
        stamped_properties=stamped_props,
        params_note=params_note,
    )


def apply_live_vdoc(board: Board, plan: LiveVdocPlan) -> int:
    """Replace a plan's generated groups in one KiCad transaction."""
    return apply_live_vdoc_detailed(board, plan).graphics_written
