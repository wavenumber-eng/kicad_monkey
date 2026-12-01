"""Apply shared PCB Clean operations to the current KiCad document."""

from __future__ import annotations

import argparse
import json
from collections import Counter, defaultdict
from pathlib import Path
from typing import TYPE_CHECKING

from kicad_monkey import KiCadPcb, parse_sexp
from kicad_monkey.kicad_base import find_all_elements, find_element, get_value

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_live_ipc import (
    LiveIpcError,
    SafeReloadTransaction,
    connect_live_kicad,
    live_board_path,
    live_json_envelope,
    open_live_board,
)
from kicad_cruncher.kicad_cruncher_pcb_clean import (
    _resolve_board_path,
    apply_pcb_clean_to_board,
    default_pcb_clean_config,
    load_pcb_clean_config,
    pcb_clean_operations_on_board,
)

if TYPE_CHECKING:
    from kipy.board import Board

_REMOVE = {"remove_footprint_item", "remove_board_item"}
_HIDE = {"hide_footprint_reference_field", "hide_footprint_value_field"}


def _partition_operations(operations: list[dict[str, object]]):
    removals: dict[str, str] = {}
    fields: dict[str, str] = {}
    skipped: Counter[str] = Counter()
    for op in operations:
        name = str(op["op"])
        uid, footprint = op.get("item_uuid"), op.get("footprint_uuid")
        if name in _REMOVE and isinstance(uid, str) and uid:
            removals[uid] = name
        elif (
            name in _HIDE
            and isinstance(uid, str)
            and uid
            and isinstance(footprint, str)
            and footprint
            and op.get("collection") == "properties"
        ):
            fields[uid] = footprint
        else:
            skipped[name] += 1
    return removals, fields, skipped


def _empty_generated_groups(source: str, removed_items: set[str]) -> set[str]:
    root = parse_sexp(source)
    groups: set[str] = set()
    for container in (root, *find_all_elements(root, "footprint")):
        live_items = {
            str(get_value(node, "uuid"))
            for node in container
            if isinstance(node, list) and node and get_value(node, "uuid") is not None
        }
        for group in find_all_elements(container, "group"):
            if not str(group[1]).startswith("Virtual_"):
                continue
            members = find_element(group, "members")
            uid = get_value(group, "uuid")
            if not uid or not members or not members[1:]:
                continue
            member_ids = {str(m) for m in members[1:]}
            existing_members = member_ids & live_items
            if existing_members and existing_members <= removed_items:
                groups.add(str(uid))
    return groups


def _delete_native_items(board: Board, ids: set[str]) -> None:
    from kipy.proto.common.commands import editor_commands_pb2 as commands
    from kipy.proto.common.types import KIID, base_types_pb2

    if not ids:
        return
    command = commands.DeleteItems()
    command.header.document.CopyFrom(board.document)
    command.item_ids.extend(KIID(value=uid) for uid in sorted(ids))
    response = board._kicad.send(command, commands.DeleteItemsResponse)
    removed = {
        item.id.value
        for item in response.deleted_items
        if item.status == commands.ItemDeletionStatus.IDS_OK
    }
    if response.status != base_types_pb2.ItemRequestStatus.IRS_OK or removed != ids:
        raise ValueError("KiCad did not remove every selected documentation item")


def _hidden_field_updates(board: Board, fields: dict[str, str]):
    from kipy.proto.board.board_types_pb2 import Field
    from kipy.proto.common.commands import editor_commands_pb2 as commands
    from kipy.proto.common.types import KIID
    from kipy.util import pack_any

    if not fields:
        return []
    command = commands.GetItemsById()
    command.header.document.CopyFrom(board.document)
    command.items.extend(KIID(value=uid) for uid in sorted(fields))
    response = board._kicad.send(command, commands.GetItemsResponse)
    by_owner = defaultdict(list)
    found: set[str] = set()
    for item in response.items:
        field = Field()
        if not item.Unpack(field):
            raise ValueError("PCB Clean expected a native footprint field")
        uid = field.text.id.value
        if uid not in fields or field.name not in {"Reference", "Value"}:
            raise ValueError("PCB Clean found an unexpected footprint field")
        field.visible = False
        by_owner[fields[uid]].append(pack_any(field))
        found.add(uid)
    if found != fields.keys():
        raise ValueError("KiCad could not resolve every selected footprint field")

    updates = []
    for owner, items in by_owner.items():
        update = commands.UpdateItems()
        update.header.document.CopyFrom(board.document)
        update.header.container.value = owner
        update.items.extend(items)
        updates.append(update)
    return updates


def clean_live_pcb(
    board: Board,
    source: str,
    operations: list[dict[str, object]],
    *,
    apply: bool,
) -> dict[str, object]:
    """Preview or commit same-snapshot graphic removals and field visibility edits."""
    from kipy.proto.common.commands import editor_commands_pb2 as commands
    from kipy.proto.common.types import base_types_pb2

    removals, fields, skipped = _partition_operations(operations)
    groups = _empty_generated_groups(source, set(removals))
    counts = dict(sorted(Counter(removals.values()).items()))
    counts.update(hide_fields=len(fields), remove_empty_vdoc_groups=len(groups))
    result = {
        "status": "planned",
        "operations": counts,
        "unsupported": dict(sorted(skipped.items())),
    }
    if not apply:
        return result
    if not (removals or fields or groups):
        return {**result, "status": "no_changes"}
    updates = _hidden_field_updates(board, fields)
    if board.get_as_string() != source:
        raise ValueError("The open PCB changed during cleanup planning. Run PCB Clean again.")

    commit = board.begin_commit()
    try:
        _delete_native_items(board, groups)
        _delete_native_items(board, set(removals))
        for command in updates:
            response = board._kicad.send(command, commands.UpdateItemsResponse)
            if (
                response.status != base_types_pb2.ItemRequestStatus.IRS_OK
                or len(response.updated_items) != len(command.items)
                or any(
                    item.status.code != commands.ItemStatusCode.ISC_OK
                    for item in response.updated_items
                )
            ):
                raise ValueError("KiCad did not hide every selected footprint field")
    except Exception:
        board.drop_commit(commit)
        raise
    board.push_commit(commit, "KiCad Cruncher PCB Clean")
    return {**result, "status": "applied"}


def cmd_pcb_clean_live(args: argparse.Namespace) -> int:
    ui = CruncherUI.from_args(args)
    try:
        if getattr(args, "write_config", None):
            raise ValueError("--write-config cannot be used with --live")
        use_reload = bool(getattr(args, "reload", False))
        if use_reload and not bool(getattr(args, "apply", False)):
            raise ValueError("--reload requires --apply on `kcr pcb clean --live`")
        config_arg = getattr(args, "config", None)
        config = (
            load_pcb_clean_config(Path(config_arg)) if config_arg else default_pcb_clean_config()
        )
        target_arg = getattr(args, "file", None)
        if target_arg:
            raw_target = Path(target_arg).resolve()
            if not raw_target.exists():
                raise ValueError(f"File not found: {raw_target}")
            target = _resolve_board_path(raw_target)
            if target is None:
                raise ValueError("--live expects an open .kicad_pcb or .kicad_pro target")
        else:
            target = None
        socket_path = getattr(args, "ipc_socket", None)
        timeout_ms = getattr(args, "ipc_timeout", None)
        with connect_live_kicad(
            socket_path=socket_path,
            timeout_ms=timeout_ms,
            client_name="kcr-pcb-clean",
        ) as session:
            snapshot = open_live_board(
                session, expected_target=target, socket_path=socket_path
            )
            if use_reload:
                pcb = snapshot.to_pcb()
                report = apply_pcb_clean_to_board(pcb, config)
                revised_text = pcb.to_string()
                tx = SafeReloadTransaction(
                    snapshot,
                    tag="pcb-clean",
                    kicad_cli=getattr(args, "reload_kicad_cli", None),
                    timeout_ms=timeout_ms,
                )
                reload_res = tx.execute(revised_text)
                payload = live_json_envelope(
                    "kicad_cruncher.pcb_clean.live.a0",
                    status="reloaded",
                    payload={
                        "board": str(snapshot.board_path),
                        "mode": "reload",
                        "backup": str(reload_res.backup_path),
                        "mutation_report": report.to_json(snapshot.board_path),
                    },
                )
                print(json.dumps(payload, indent=2))
            else:
                operations = pcb_clean_operations_on_board(snapshot.to_pcb(), config)
                result = clean_live_pcb(
                    snapshot.board,
                    snapshot.source_text,
                    operations,
                    apply=bool(args.apply),
                )
                payload = live_json_envelope(
                    "kicad_cruncher.pcb_clean.live.a0",
                    status=str(result["status"]),
                    payload={
                        "board": str(snapshot.board_path),
                        "mode": "ipc",
                        "operations": result["operations"],
                        "unsupported": result["unsupported"],
                    },
                )
                print(json.dumps(payload, indent=2))
    except (OSError, ValueError, RuntimeError, LiveIpcError) as error:
        ui.step_err("Live PCB Clean", str(error))
        return 1
    return 0
