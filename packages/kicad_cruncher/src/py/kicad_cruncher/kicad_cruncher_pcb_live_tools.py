"""Co-design PCB subcommands: inspect, props, rules, focus, and place-silk.

Each subcommand supports deterministic headless operation where applicable and
live KiCad IPC / verified reload operation via ``kicad_cruncher_live_ipc``.
"""

from __future__ import annotations

import argparse
from collections.abc import Mapping, Sequence
import json
from pathlib import Path
from typing import Any

from kicad_monkey import KiCadPcb
from kicad_monkey.kicad_pcb_footprint import Property as PcbProperty

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_live_ipc import (
    LiveBoardSnapshot,
    LiveIpcError,
    SafeReloadTransaction,
    add_live_arguments,
    check_kicad_lock_files,
    connect_live_kicad,
    live_json_envelope,
    open_live_board,
)
from kicad_cruncher.kicad_cruncher_pcb_clean import _resolve_board_path


def _parse_refs_csv(raw_values: Sequence[str] | None) -> tuple[str, ...]:
    out: list[str] = []
    seen: set[str] = set()
    for raw in raw_values or ():
        for tok in str(raw).split(","):
            ref = tok.strip()
            if ref and ref not in seen:
                seen.add(ref)
                out.append(ref)
    return tuple(out)


def _parse_kv_pairs(raw_values: Sequence[str] | None, *, flag: str) -> dict[str, str]:
    out: dict[str, str] = {}
    for raw in raw_values or ():
        if "=" not in raw:
            raise ValueError(f"{flag} expects KEY=VALUE, got {raw!r}")
        key, val = raw.split("=", 1)
        key = key.strip()
        if not key:
            raise ValueError(f"{flag} key must not be empty in {raw!r}")
        out[key] = val
    return out


def _resolve_file_board(file_arg: str | None) -> Path:
    if file_arg:
        raw = Path(file_arg).resolve()
        if not raw.exists():
            raise FileNotFoundError(f"File not found: {raw}")
        resolved = _resolve_board_path(raw)
        if resolved is None:
            raise ValueError(f"Expected a .kicad_pcb or .kicad_pro file, got: {raw}")
        return resolved
    cwd = Path.cwd()
    candidates = sorted(cwd.glob("*.kicad_pcb"))
    if len(candidates) == 1:
        return candidates[0].resolve()
    pros = sorted(cwd.glob("*.kicad_pro"))
    if len(pros) == 1:
        resolved = _resolve_board_path(pros[0])
        if resolved is not None:
            return resolved.resolve()
    raise ValueError("Specify a .kicad_pcb / .kicad_pro path, or pass --live for the open KiCad board")


def _selection_refs_from_board(board: Any) -> tuple[str, ...]:
    """Query selected footprint reference designators from an open KiCad IPC board."""
    getter = getattr(board, "get_selection", None)
    if not callable(getter):
        raise LiveIpcError("This kicad-python version does not support board.get_selection()")
    refs: list[str] = []
    seen: set[str] = set()
    for item in getter() or ():
        ref_field = getattr(item, "reference_field", None)
        ref = ""
        if ref_field is not None:
            text_obj = getattr(ref_field, "text", None)
            ref = str(getattr(text_obj, "value", "") or "").strip()
        if not ref:
            ref = str(getattr(item, "reference", "") or "").strip()
        if ref and ref not in seen:
            seen.add(ref)
            refs.append(ref)
    return tuple(refs)


def inspect_pcb_data(
    pcb: KiCadPcb,
    *,
    board_path: Path,
    refs: Sequence[str] | None = None,
    selection_refs: Sequence[str] | None = None,
) -> dict[str, Any]:
    """Build a structured inspection payload for a board and optional ref filter."""
    ref_filter: set[str] | None = None
    if refs is not None:
        ref_filter = {r.upper() for r in refs}
    if selection_refs is not None:
        sel = {r.upper() for r in selection_refs}
        ref_filter = sel if ref_filter is None else (ref_filter & sel)

    footprints: list[dict[str, Any]] = []
    for fp in pcb.footprints:
        ref = str(fp.get_property_value("Reference", "") or "").strip()
        if ref_filter is not None and ref.upper() not in ref_filter:
            continue
        props = {
            str(p.name): {"value": str(p.value), "layer": str(p.layer), "hide": bool(p.hide)}
            for p in (getattr(fp, "properties", None) or ())
        }
        models = [
            {
                "path": str(getattr(m, "path", "") or ""),
                "opacity": float(getattr(m, "opacity", 1.0) if getattr(m, "opacity", None) is not None else 1.0),
                "hide": bool(getattr(m, "hide", False)),
            }
            for m in (getattr(fp, "models", None) or ())
        ]
        tf = fp.transform
        footprints.append(
            {
                "reference": ref,
                "value": str(fp.get_property_value("Value", "") or ""),
                "footprint": str(getattr(fp, "name", "") or ""),
                "uuid": str(getattr(fp, "uuid", "") or ""),
                "layer": str(getattr(fp, "layer", "") or ""),
                "side": "bottom" if str(getattr(fp, "layer", "") or "") == "B.Cu" else "top",
                "x_mm": tf.x_mm,
                "y_mm": tf.y_mm,
                "angle_deg": tf.rotation_deg,
                "scale_x": tf.scale_x,
                "scale_y": tf.scale_y,
                "dnp": "dnp" in (getattr(fp, "attr", None) or ()),
                "pad_count": len(getattr(fp, "pads", None) or ()),
                "models": models,
                "properties": props,
            }
        )
    layers = [
        {
            "ordinal": int(layer.ordinal),
            "canonical_name": str(layer.canonical_name),
            "layer_type": str(layer.layer_type.value),
            "user_name": layer.user_name,
        }
        for layer in pcb.layers
    ]
    return {
        "board": str(board_path),
        "version": int(getattr(pcb, "version", 0) or 0),
        "footprint_count": len(footprints),
        "selection_refs": list(selection_refs) if selection_refs is not None else None,
        "layers": layers,
        "footprints": footprints,
    }


def apply_footprint_props_to_pcb(
    pcb: KiCadPcb,
    *,
    refs: Sequence[str] | None,
    set_props: Mapping[str, str],
    delete_props: Sequence[str],
    show_props: Sequence[str],
    hide_props: Sequence[str],
) -> list[dict[str, Any]]:
    """Apply batch property mutations to matching footprints on ``pcb`` and return change records."""
    ref_filter = {r.upper() for r in refs} if refs else None
    delete_set = set(delete_props)
    show_set = set(show_props)
    hide_set = set(hide_props)
    changes: list[dict[str, Any]] = []

    for fp in pcb.footprints:
        ref = str(fp.get_property_value("Reference", "") or "").strip()
        if ref_filter is not None and ref.upper() not in ref_filter:
            continue
        fp_layer = "B.Fab" if str(getattr(fp, "layer", "") or "") == "B.Cu" else "F.Fab"

        for key, value in set_props.items():
            existing = fp.get_property_object(key)
            if existing is not None:
                old_val = existing.value
                if old_val != value:
                    existing.value = value
                    changes.append(
                        {
                            "op": "update_property",
                            "ref": ref,
                            "footprint_uuid": fp.uuid,
                            "property": key,
                            "item_uuid": getattr(existing, "uuid", None),
                            "old_value": old_val,
                            "new_value": value,
                        }
                    )
            else:
                new_prop = PcbProperty(name=key, value=value, layer=fp_layer, hide=True)
                fp.properties.append(new_prop)
                changes.append(
                    {
                        "op": "add_property",
                        "ref": ref,
                        "footprint_uuid": fp.uuid,
                        "property": key,
                        "item_uuid": getattr(new_prop, "uuid", None),
                        "old_value": None,
                        "new_value": value,
                    }
                )

        for key in delete_set:
            if key in {"Reference", "Value", "Footprint", "Datasheet"}:
                raise ValueError(f"Cannot delete mandatory footprint property {key!r}")
            existing = fp.get_property_object(key)
            if existing is not None:
                fp.properties.remove(existing)
                changes.append(
                    {
                        "op": "delete_property",
                        "ref": ref,
                        "footprint_uuid": fp.uuid,
                        "property": key,
                        "item_uuid": getattr(existing, "uuid", None),
                        "old_value": existing.value,
                        "new_value": None,
                    }
                )

        for key in show_set:
            existing = fp.get_property_object(key)
            if existing is not None and bool(existing.hide):
                existing.hide = False
                changes.append(
                    {
                        "op": "show_property",
                        "ref": ref,
                        "footprint_uuid": fp.uuid,
                        "property": key,
                        "item_uuid": getattr(existing, "uuid", None),
                    }
                )

        for key in hide_set:
            existing = fp.get_property_object(key)
            if existing is not None and not bool(existing.hide):
                existing.hide = True
                changes.append(
                    {
                        "op": "hide_property",
                        "ref": ref,
                        "footprint_uuid": fp.uuid,
                        "property": key,
                        "item_uuid": getattr(existing, "uuid", None),
                    }
                )

    return changes


def _apply_live_ipc_field_changes(
    snapshot: LiveBoardSnapshot,
    changes: Sequence[dict[str, Any]],
) -> None:
    """Apply existing-field value/visibility mutations in one undoable KiCad IPC commit."""
    from collections import defaultdict
    from kipy.proto.board.board_types_pb2 import Field
    from kipy.proto.common.commands import editor_commands_pb2 as commands
    from kipy.proto.common.types import KIID, base_types_pb2
    from kipy.util import pack_any

    unsupported = [c["op"] for c in changes if c["op"] in {"add_property", "delete_property"}]
    if unsupported:
        raise LiveIpcError(
            "Adding or deleting custom footprint properties requires `--live --reload` "
            "(direct IPC only updates existing fields)."
        )

    by_uid: dict[str, list[dict[str, Any]]] = defaultdict(list)
    owner_by_uid: dict[str, str] = {}
    for ch in changes:
        uid = ch.get("item_uuid")
        owner = ch.get("footprint_uuid")
        if not uid or not owner:
            raise LiveIpcError(
                f"Property {ch['property']!r} on {ch['ref']} has no UUID; use `--live --reload`."
            )
        by_uid[str(uid)].append(ch)
        owner_by_uid[str(uid)] = str(owner)

    if not by_uid:
        return

    board = snapshot.board
    get_cmd = commands.GetItemsById()
    get_cmd.header.document.CopyFrom(board.document)
    get_cmd.items.extend(KIID(value=uid) for uid in sorted(by_uid))
    resp = board._kicad.send(get_cmd, commands.GetItemsResponse)

    updates_by_owner: dict[str, list[Any]] = defaultdict(list)
    found: set[str] = set()
    for item in resp.items:
        field_pb = Field()
        if not item.Unpack(field_pb):
            raise LiveIpcError("KiCad returned a non-Field item during property update")
        uid = field_pb.text.id.value
        if uid not in by_uid:
            continue
        for ch in by_uid[uid]:
            if ch["op"] == "update_property":
                field_pb.text.text.value = str(ch["new_value"])
            elif ch["op"] == "show_property":
                field_pb.visible = True
            elif ch["op"] == "hide_property":
                field_pb.visible = False
        updates_by_owner[owner_by_uid[uid]].append(pack_any(field_pb))
        found.add(uid)

    if found != set(by_uid):
        raise LiveIpcError("KiCad could not resolve every selected footprint field")

    snapshot.assert_unchanged()
    commit = board.begin_commit()
    try:
        for owner, packed in updates_by_owner.items():
            upd = commands.UpdateItems()
            upd.header.document.CopyFrom(board.document)
            upd.header.container.value = owner
            upd.items.extend(packed)
            upd_resp = board._kicad.send(upd, commands.UpdateItemsResponse)
            if upd_resp.status != base_types_pb2.ItemRequestStatus.IRS_OK:
                raise LiveIpcError("KiCad rejected one or more footprint property updates")
    except Exception:
        board.drop_commit(commit)
        raise
    board.push_commit(commit, "KiCad Cruncher PCB Props")


def plan_silk_nudges(
    pcb: KiCadPcb,
    *,
    refs: Sequence[str] | None,
    dx_mm: float,
    dy_mm: float,
    angle_deg: float | None = None,
) -> list[dict[str, Any]]:
    """Compute silkscreen Reference field placement updates on matching footprints."""
    ref_filter = {r.upper() for r in refs} if refs else None
    nudges: list[dict[str, Any]] = []
    for fp in pcb.footprints:
        ref = str(fp.get_property_value("Reference", "") or "").strip()
        if ref_filter is not None and ref.upper() not in ref_filter:
            continue
        prop = fp.get_property_object("Reference")
        if prop is None:
            continue
        old_x = float(getattr(prop, "at_x", 0.0) or 0.0)
        old_y = float(getattr(prop, "at_y", 0.0) or 0.0)
        old_angle = float(getattr(prop, "at_angle", 0.0) or 0.0)
        new_x = round(old_x + dx_mm, 6)
        new_y = round(old_y + dy_mm, 6)
        new_angle = round(angle_deg, 6) if angle_deg is not None else old_angle
        nudges.append(
            {
                "ref": ref,
                "footprint_uuid": fp.uuid,
                "item_uuid": getattr(prop, "uuid", None),
                "layer": str(prop.layer),
                "old_xy_mm": [old_x, old_y],
                "new_xy_mm": [new_x, new_y],
                "old_angle_deg": old_angle,
                "new_angle_deg": new_angle,
            }
        )
    return nudges


def apply_silk_nudges_to_pcb(pcb: KiCadPcb, nudges: Sequence[dict[str, Any]]) -> int:
    by_ref = {str(n["ref"]): n for n in nudges}
    applied = 0
    for fp in pcb.footprints:
        ref = str(fp.get_property_value("Reference", "") or "").strip()
        nudge = by_ref.get(ref)
        if nudge is None:
            continue
        prop = fp.get_property_object("Reference")
        if prop is None:
            continue
        prop.at_x = float(nudge["new_xy_mm"][0])
        prop.at_y = float(nudge["new_xy_mm"][1])
        prop.at_angle = float(nudge["new_angle_deg"])
        applied += 1
    return applied


def cmd_pcb_inspect(args: argparse.Namespace) -> int:
    as_json = bool(getattr(args, "json", False))
    ui = CruncherUI.from_args(args)
    refs = _parse_refs_csv(getattr(args, "refs", None)) or None
    use_selection = bool(getattr(args, "selection", False))
    try:
        if getattr(args, "live", False):
            target = _resolve_file_board(args.file) if getattr(args, "file", None) else None
            with connect_live_kicad(
                socket_path=getattr(args, "ipc_socket", None),
                timeout_ms=getattr(args, "ipc_timeout", None),
                client_name="kcr-pcb-inspect",
            ) as session:
                snapshot = open_live_board(
                    session, expected_target=target, socket_path=getattr(args, "ipc_socket", None)
                )
                selection_refs = _selection_refs_from_board(snapshot.board) if use_selection else None
                data = inspect_pcb_data(
                    snapshot.to_pcb(),
                    board_path=snapshot.board_path,
                    refs=refs,
                    selection_refs=selection_refs,
                )
                data["live"] = True
                data["is_dirty"] = snapshot.is_dirty
        else:
            if use_selection:
                raise ValueError("--selection requires --live")
            board_path = _resolve_file_board(getattr(args, "file", None))
            data = inspect_pcb_data(KiCadPcb.from_file(board_path), board_path=board_path, refs=refs)
            data["live"] = False
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        if as_json:
            print(json.dumps(live_json_envelope("kicad_cruncher.pcb.inspect.a0", status="error", error=str(exc)), indent=2))
        else:
            ui.step_err("PCB Inspect", str(exc))
        return 1

    payload = live_json_envelope("kicad_cruncher.pcb.inspect.a0", status="ok", payload=data)
    if as_json:
        print(json.dumps(payload, indent=2))
        return 0
    ui.section("PCB Inspect", f"{data['footprint_count']} footprint(s)")
    for fp in data["footprints"][:50]:
        ui.step_info(
            fp["reference"] or "?",
            f"{fp['value']} ({fp['footprint']}, {fp['side']}, {len(fp['models'])} model(s))",
        )
    return 0


def cmd_pcb_props(args: argparse.Namespace) -> int:
    as_json = bool(getattr(args, "json", False))
    ui = CruncherUI.from_args(args)
    try:
        refs = _parse_refs_csv(getattr(args, "refs", None)) or None
        set_props = _parse_kv_pairs(getattr(args, "set_prop", None), flag="--set")
        delete_props = tuple(getattr(args, "delete_prop", None) or ())
        show_props = tuple(getattr(args, "show_prop", None) or ())
        hide_props = tuple(getattr(args, "hide_prop", None) or ())
        if not (set_props or delete_props or show_props or hide_props):
            raise ValueError("Specify at least one of --set, --delete, --show, or --hide")
        do_apply = bool(getattr(args, "apply", False))
        use_reload = bool(getattr(args, "reload", False))
        use_selection = bool(getattr(args, "selection", False))
        if use_reload and not getattr(args, "live", False):
            raise ValueError("--reload requires --live")

        if getattr(args, "live", False):
            target = _resolve_file_board(args.file) if getattr(args, "file", None) else None
            with connect_live_kicad(
                socket_path=getattr(args, "ipc_socket", None),
                timeout_ms=getattr(args, "ipc_timeout", None),
                client_name="kcr-pcb-props",
            ) as session:
                snapshot = open_live_board(
                    session, expected_target=target, socket_path=getattr(args, "ipc_socket", None)
                )
                if use_selection:
                    sel = _selection_refs_from_board(snapshot.board)
                    refs = tuple(r for r in sel if refs is None or r.upper() in {x.upper() for x in refs})
                pcb = snapshot.to_pcb()
                changes = apply_footprint_props_to_pcb(
                    pcb,
                    refs=refs,
                    set_props=set_props,
                    delete_props=delete_props,
                    show_props=show_props,
                    hide_props=hide_props,
                )
                backup_str: str | None = None
                status = "planned"
                if do_apply and changes:
                    if use_reload:
                        tx = SafeReloadTransaction(
                            snapshot,
                            tag="pcb-props",
                            kicad_cli=getattr(args, "reload_kicad_cli", None),
                            timeout_ms=getattr(args, "ipc_timeout", None),
                        )
                        res = tx.execute(pcb.to_string())
                        backup_str = str(res.backup_path)
                        status = "reloaded"
                    else:
                        _apply_live_ipc_field_changes(snapshot, changes)
                        status = "applied"
                elif do_apply:
                    status = "no_changes"
                result = live_json_envelope(
                    "kicad_cruncher.pcb.props.a0",
                    status=status,
                    payload={
                        "board": str(snapshot.board_path),
                        "mode": "reload" if use_reload else "ipc",
                        "change_count": len(changes),
                        "changes": changes,
                        "backup": backup_str,
                    },
                )
        else:
            if use_selection:
                raise ValueError("--selection requires --live")
            board_path = _resolve_file_board(getattr(args, "file", None))
            pcb = KiCadPcb.from_file(board_path)
            changes = apply_footprint_props_to_pcb(
                pcb,
                refs=refs,
                set_props=set_props,
                delete_props=delete_props,
                show_props=show_props,
                hide_props=hide_props,
            )
            status = "planned"
            if do_apply and changes:
                check_kicad_lock_files(board_path)
                pcb.save(board_path)
                status = "applied"
            elif do_apply:
                status = "no_changes"
            result = live_json_envelope(
                "kicad_cruncher.pcb.props.a0",
                status=status,
                payload={
                    "board": str(board_path),
                    "mode": "file",
                    "change_count": len(changes),
                    "changes": changes,
                },
            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        if as_json:
            print(json.dumps(live_json_envelope("kicad_cruncher.pcb.props.a0", status="error", error=str(exc)), indent=2))
        else:
            ui.step_err("PCB Props", str(exc))
        return 1

    if as_json:
        print(json.dumps(result, indent=2))
    else:
        ui.step_ok(f"PCB Props ({result['status']})", f"{result['change_count']} change(s)")
    return 0


def cmd_pcb_rules(args: argparse.Namespace) -> int:
    as_json = bool(getattr(args, "json", False))
    ui = CruncherUI.from_args(args)
    try:
        set_vars = _parse_kv_pairs(getattr(args, "set_var", None), flag="--set-var")
        refill_zones = bool(getattr(args, "refill_zones", False))
        run_drc = bool(getattr(args, "run_drc", False))

        if getattr(args, "live", False):
            target = _resolve_file_board(args.file) if getattr(args, "file", None) else None
            with connect_live_kicad(
                socket_path=getattr(args, "ipc_socket", None),
                timeout_ms=getattr(args, "ipc_timeout", None),
                client_name="kcr-pcb-rules",
            ) as session:
                snapshot = open_live_board(
                    session, expected_target=target, socket_path=getattr(args, "ipc_socket", None)
                )
                board = snapshot.board
                actions: list[str] = []
                if set_vars:
                    setter = getattr(board, "set_text_variables", None) or getattr(
                        session, "set_text_variables", None
                    )
                    if not callable(setter):
                        raise LiveIpcError("Connected kicad-python client does not expose set_text_variables")
                    setter(dict(set_vars))
                    actions.append(f"set_text_variables:{len(set_vars)}")
                if refill_zones:
                    refill = getattr(board, "refill_zones", None)
                    if not callable(refill):
                        raise LiveIpcError("Connected kicad-python client does not expose refill_zones")
                    refill()
                    actions.append("refill_zones")
                if run_drc:
                    drc_fn = getattr(board, "run_drc", None)
                    if not callable(drc_fn):
                        raise LiveIpcError("Connected kicad-python client does not expose run_drc")
                    drc_fn()
                    actions.append("run_drc")
                netclasses_fn = getattr(board, "get_net_classes", None)
                netclasses = [str(nc) for nc in (netclasses_fn() or ())] if callable(netclasses_fn) else []
                result = live_json_envelope(
                    "kicad_cruncher.pcb.rules.a0",
                    status="ok",
                    payload={
                        "board": str(snapshot.board_path),
                        "live": True,
                        "actions": actions,
                        "net_classes": netclasses,
                    },
                )
        else:
            if set_vars or refill_zones or run_drc:
                raise ValueError("--set-var, --refill-zones, and --run-drc require --live")
            board_path = _resolve_file_board(getattr(args, "file", None))
            pcb = KiCadPcb.from_file(board_path)
            result = live_json_envelope(
                "kicad_cruncher.pcb.rules.a0",
                status="ok",
                payload={
                    "board": str(board_path),
                    "live": False,
                    "net_count": len(pcb.nets),
                    "zone_count": len(getattr(pcb, "zones", None) or ()),
                },
            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        if as_json:
            print(json.dumps(live_json_envelope("kicad_cruncher.pcb.rules.a0", status="error", error=str(exc)), indent=2))
        else:
            ui.step_err("PCB Rules", str(exc))
        return 1

    if as_json:
        print(json.dumps(result, indent=2))
    else:
        ui.step_ok("PCB Rules", str(result.get("board")))
    return 0


def cmd_pcb_focus(args: argparse.Namespace) -> int:
    as_json = bool(getattr(args, "json", False))
    ui = CruncherUI.from_args(args)
    try:
        refs = _parse_refs_csv(getattr(args, "refs", None))
        nets = _parse_refs_csv(getattr(args, "nets", None))
        clear_only = bool(getattr(args, "clear", False))
        if not (refs or nets or clear_only):
            raise ValueError("Specify --refs, --nets, or --clear")
        with connect_live_kicad(
            socket_path=getattr(args, "ipc_socket", None),
            timeout_ms=getattr(args, "ipc_timeout", None),
            client_name="kcr-pcb-focus",
        ) as session:
            target = _resolve_file_board(args.file) if getattr(args, "file", None) else None
            snapshot = open_live_board(
                session, expected_target=target, socket_path=getattr(args, "ipc_socket", None)
            )
            board = snapshot.board
            if hasattr(board, "clear_selection"):
                board.clear_selection()
            selected_ids: list[str] = []
            if not clear_only:
                pcb = snapshot.to_pcb()
                ref_set = {r.upper() for r in refs}
                net_set = {n.upper() for n in nets}
                for fp in pcb.footprints:
                    ref = str(fp.get_property_value("Reference", "") or "").strip()
                    if ref_set and ref.upper() in ref_set and fp.uuid:
                        selected_ids.append(fp.uuid)
                if net_set:
                    net_ids = {n.ordinal for n in pcb.nets if str(n.name).upper() in net_set}
                    for trk in getattr(pcb, "segments", None) or ():
                        if getattr(trk, "net", None) in net_ids and getattr(trk, "uuid", None):
                            selected_ids.append(str(trk.uuid))
                if selected_ids and hasattr(board, "add_to_selection"):
                    board.add_to_selection(selected_ids)
                if selected_ids and hasattr(board, "focus_on_items"):
                    board.focus_on_items(selected_ids)
            result = live_json_envelope(
                "kicad_cruncher.pcb.focus.a0",
                status="ok",
                payload={
                    "board": str(snapshot.board_path),
                    "cleared": clear_only,
                    "focused_count": len(selected_ids),
                    "item_ids": selected_ids,
                },
            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        if as_json:
            print(json.dumps(live_json_envelope("kicad_cruncher.pcb.focus.a0", status="error", error=str(exc)), indent=2))
        else:
            ui.step_err("PCB Focus", str(exc))
        return 1

    if as_json:
        print(json.dumps(result, indent=2))
    else:
        ui.step_ok("PCB Focus", f"{result['focused_count']} item(s) highlighted")
    return 0


def cmd_pcb_place_silk(args: argparse.Namespace) -> int:
    as_json = bool(getattr(args, "json", False))
    ui = CruncherUI.from_args(args)
    try:
        refs = _parse_refs_csv(getattr(args, "refs", None)) or None
        raw_offset = str(getattr(args, "offset_mm", "0,0") or "0,0")
        parts = [p.strip() for p in raw_offset.split(",")]
        if len(parts) != 2:
            raise ValueError("--offset-mm expects DX,DY (e.g. 0,-1.5)")
        dx_mm, dy_mm = float(parts[0]), float(parts[1])
        angle_deg = getattr(args, "angle", None)
        do_apply = bool(getattr(args, "apply", False))
        use_reload = bool(getattr(args, "reload", False))

        if getattr(args, "live", False):
            target = _resolve_file_board(args.file) if getattr(args, "file", None) else None
            with connect_live_kicad(
                socket_path=getattr(args, "ipc_socket", None),
                timeout_ms=getattr(args, "ipc_timeout", None),
                client_name="kcr-pcb-place-silk",
            ) as session:
                snapshot = open_live_board(
                    session, expected_target=target, socket_path=getattr(args, "ipc_socket", None)
                )
                pcb = snapshot.to_pcb()
                nudges = plan_silk_nudges(pcb, refs=refs, dx_mm=dx_mm, dy_mm=dy_mm, angle_deg=angle_deg)
                status = "planned"
                backup_str: str | None = None
                if do_apply and nudges:
                    apply_silk_nudges_to_pcb(pcb, nudges)
                    tx = SafeReloadTransaction(
                        snapshot,
                        tag="place-silk",
                        kicad_cli=getattr(args, "reload_kicad_cli", None),
                        timeout_ms=getattr(args, "ipc_timeout", None),
                    )
                    res = tx.execute(pcb.to_string())
                    backup_str = str(res.backup_path)
                    status = "reloaded"
                elif do_apply:
                    status = "no_changes"
                result = live_json_envelope(
                    "kicad_cruncher.pcb.place_silk.a0",
                    status=status,
                    payload={
                        "board": str(snapshot.board_path),
                        "mode": "reload" if use_reload or do_apply else "live_plan",
                        "nudge_count": len(nudges),
                        "nudges": nudges,
                        "backup": backup_str,
                    },
                )
        else:
            board_path = _resolve_file_board(getattr(args, "file", None))
            pcb = KiCadPcb.from_file(board_path)
            nudges = plan_silk_nudges(pcb, refs=refs, dx_mm=dx_mm, dy_mm=dy_mm, angle_deg=angle_deg)
            status = "planned"
            if do_apply and nudges:
                check_kicad_lock_files(board_path)
                apply_silk_nudges_to_pcb(pcb, nudges)
                pcb.save(board_path)
                status = "applied"
            elif do_apply:
                status = "no_changes"
            result = live_json_envelope(
                "kicad_cruncher.pcb.place_silk.a0",
                status=status,
                payload={
                    "board": str(board_path),
                    "mode": "file",
                    "nudge_count": len(nudges),
                    "nudges": nudges,
                },
            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        if as_json:
            print(json.dumps(live_json_envelope("kicad_cruncher.pcb.place_silk.a0", status="error", error=str(exc)), indent=2))
        else:
            ui.step_err("PCB Place Silk", str(exc))
        return 1

    if as_json:
        print(json.dumps(result, indent=2))
    else:
        ui.step_ok(f"PCB Place Silk ({result['status']})", f"{result['nudge_count']} footprint(s)")
    return 0


def register_pcb_live_subparsers(
    pcb_subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
    handler: Any,
) -> None:
    """Register inspect, props, rules, focus, and place-silk under ``kcr pcb``."""
    inspect_p = pcb_subparsers.add_parser(
        "inspect",
        help="Inspect placed footprints, properties, 3D models, and KiCad live selection",
        description="Inspect board footprints, properties, 3D models, and layers from disk or the open KiCad session (with optional --selection).",
    )
    inspect_p.add_argument("file", nargs="?", help=".kicad_pcb or .kicad_pro (optional with --live)")
    inspect_p.add_argument("--refs", action="append", help="Filter to specific reference designators (comma-separated or repeatable)")
    inspect_p.add_argument("--selection", action="store_true", help="Filter to items currently selected in KiCad (requires --live)")
    add_live_arguments(inspect_p)
    inspect_p.add_argument("--json", action="store_true", help="Emit machine-readable JSON (kicad_cruncher.pcb.inspect.a0)")
    inspect_p.set_defaults(handler=handler)

    props_p = pcb_subparsers.add_parser(
        "props",
        help="Batch-update footprint properties and visibility (file, live IPC, or live reload)",
        description="Plan (default) or apply (--apply) batch footprint property edits, deletions, and visibility changes.",
    )
    props_p.add_argument("file", nargs="?", help=".kicad_pcb or .kicad_pro (optional with --live)")
    props_p.add_argument("--refs", action="append", help="Target specific reference designators (comma-separated or repeatable)")
    props_p.add_argument("--selection", action="store_true", help="Target footprints currently selected in KiCad (requires --live)")
    props_p.add_argument("--set", dest="set_prop", action="append", metavar="KEY=VAL", help="Set footprint property KEY to VAL")
    props_p.add_argument("--delete", dest="delete_prop", action="append", metavar="KEY", help="Delete non-mandatory footprint property KEY")
    props_p.add_argument("--show", dest="show_prop", action="append", metavar="KEY", help="Make footprint property KEY visible")
    props_p.add_argument("--hide", dest="hide_prop", action="append", metavar="KEY", help="Hide footprint property KEY")
    add_live_arguments(props_p, include_reload=True)
    props_mode = props_p.add_mutually_exclusive_group()
    props_mode.add_argument("--dry-run", action="store_true", help="Plan property mutations only")
    props_mode.add_argument("--apply", action="store_true", help="Apply property mutations")
    props_p.add_argument("--json", action="store_true", help="Emit machine-readable JSON (kicad_cruncher.pcb.props.a0)")
    props_p.set_defaults(handler=handler)

    rules_p = pcb_subparsers.add_parser(
        "rules",
        help="Inspect board rules/netclasses or trigger live text-var, zone refill, and DRC tasks",
        description="Inspect board rules or apply live text variables, zone refills, and DRC checks via KiCad IPC.",
    )
    rules_p.add_argument("file", nargs="?", help=".kicad_pcb or .kicad_pro (optional with --live)")
    rules_p.add_argument("--set-var", action="append", metavar="KEY=VAL", help="Set project text variable via live IPC")
    rules_p.add_argument("--refill-zones", action="store_true", help="Trigger zone refill on the open KiCad board")
    rules_p.add_argument("--run-drc", action="store_true", help="Trigger DRC on the open KiCad board")
    add_live_arguments(rules_p)
    rules_p.add_argument("--json", action="store_true", help="Emit machine-readable JSON (kicad_cruncher.pcb.rules.a0)")
    rules_p.set_defaults(handler=handler)

    focus_p = pcb_subparsers.add_parser(
        "focus",
        help="Highlight and focus footprints or nets in the open KiCad editor",
        description="Select and focus specific footprints or nets inside the running KiCad PCB editor via IPC.",
    )
    focus_p.add_argument("file", nargs="?", help="Optional .kicad_pcb / .kicad_pro target to validate against open board")
    focus_p.add_argument("--refs", action="append", help="Reference designators to highlight (comma-separated or repeatable)")
    focus_p.add_argument("--nets", action="append", help="Net names to highlight (comma-separated or repeatable)")
    focus_p.add_argument("--clear", action="store_true", help="Clear the current KiCad editor selection")
    add_live_arguments(focus_p)
    focus_p.add_argument("--json", action="store_true", help="Emit machine-readable JSON (kicad_cruncher.pcb.focus.a0)")
    focus_p.set_defaults(handler=handler)

    silk_p = pcb_subparsers.add_parser(
        "place-silk",
        help="Plan or apply deterministic silkscreen reference text placement nudges",
        description="Offset or rotate footprint Reference silkscreen text on disk or through live KiCad reload.",
    )
    silk_p.add_argument("file", nargs="?", help=".kicad_pcb or .kicad_pro (optional with --live)")
    silk_p.add_argument("--refs", action="append", help="Reference designators to adjust")
    silk_p.add_argument("--offset-mm", default="0,0", metavar="DX,DY", help="Relative X,Y offset in mm (default: 0,0)")
    silk_p.add_argument("--angle", type=float, default=None, help="Explicit rotation angle in degrees")
    add_live_arguments(silk_p, include_reload=True)
    silk_mode = silk_p.add_mutually_exclusive_group()
    silk_mode.add_argument("--dry-run", action="store_true", help="Plan nudges only")
    silk_mode.add_argument("--apply", action="store_true", help="Apply nudges")
    silk_p.add_argument("--json", action="store_true", help="Emit machine-readable JSON (kicad_cruncher.pcb.place_silk.a0)")
    silk_p.set_defaults(handler=handler)
