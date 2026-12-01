"""``kcr sch`` command group — schematic co-design utilities (`sch props`)."""

from __future__ import annotations

import argparse
from collections.abc import Mapping, Sequence
import json
from pathlib import Path
import sys
from typing import Any

from kicad_monkey import KiCadSchematic
from kicad_monkey.kicad_sym_property import SymProperty

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_live_ipc import (
    LiveIpcError,
    add_live_arguments,
    check_kicad_lock_files,
    connect_live_kicad,
    live_json_envelope,
)


def _parse_refs(raw_values: Sequence[str] | None) -> tuple[str, ...]:
    out: list[str] = []
    seen: set[str] = set()
    for raw in raw_values or ():
        for tok in str(raw).split(","):
            ref = tok.strip()
            if ref and ref not in seen:
                seen.add(ref)
                out.append(ref)
    return tuple(out)


def _parse_kv(raw_values: Sequence[str] | None, *, flag: str) -> dict[str, str]:
    out: dict[str, str] = {}
    for raw in raw_values or ():
        if "=" not in raw:
            raise ValueError(f"{flag} expects KEY=VALUE, got {raw!r}")
        k, v = raw.split("=", 1)
        k = k.strip()
        if not k:
            raise ValueError(f"{flag} key must not be empty")
        out[k] = v
    return out


def _resolve_sch_paths(raw_file: str | None) -> list[Path]:
    if raw_file:
        p = Path(raw_file).resolve()
        if not p.exists():
            raise FileNotFoundError(f"File not found: {p}")
        if p.suffix.lower() == ".kicad_sch":
            return [p]
        if p.suffix.lower() == ".kicad_pro":
            sheets = sorted(p.parent.glob("*.kicad_sch"))
            if not sheets:
                raise FileNotFoundError(f"No .kicad_sch files found beside {p.name}")
            return sheets
        raise ValueError(f"Expected a .kicad_sch or .kicad_pro file, got {p.name}")
    cwd = Path.cwd()
    pros = sorted(cwd.glob("*.kicad_pro"))
    if len(pros) == 1:
        sheets = sorted(cwd.glob("*.kicad_sch"))
        if sheets:
            return sheets
    sheets = sorted(cwd.glob("*.kicad_sch"))
    if len(sheets) == 1:
        return sheets
    raise ValueError("Specify a .kicad_sch or .kicad_pro path")


def apply_schematic_props(
    sch: KiCadSchematic,
    *,
    refs: Sequence[str] | None,
    set_props: Mapping[str, str],
    delete_props: Sequence[str],
    show_props: Sequence[str],
    hide_props: Sequence[str],
) -> list[dict[str, Any]]:
    """Apply batch property mutations to placed schematic symbols on ``sch``."""
    ref_filter = {r.upper() for r in refs} if refs else None
    delete_set = set(delete_props)
    show_set = set(show_props)
    hide_set = set(hide_props)
    changes: list[dict[str, Any]] = []

    for sym in getattr(sch, "symbols", None) or ():
        props = getattr(sym, "properties", None) or []
        by_name = {str(p.key): p for p in props}
        ref_prop = by_name.get("Reference")
        ref = str(getattr(ref_prop, "value", "") or "").strip()
        if ref_filter is not None and ref.upper() not in ref_filter:
            continue

        for key, value in set_props.items():
            existing = by_name.get(key)
            if existing is not None:
                old_val = existing.value
                if old_val != value:
                    existing.value = value
                    changes.append(
                        {
                            "op": "update_property",
                            "ref": ref,
                            "symbol_uuid": getattr(sym, "uuid", None),
                            "property": key,
                            "old_value": old_val,
                            "new_value": value,
                        }
                    )
            else:
                new_prop = SymProperty(key=key, value=value, hide=True)
                props.append(new_prop)
                by_name[key] = new_prop
                changes.append(
                    {
                        "op": "add_property",
                        "ref": ref,
                        "symbol_uuid": getattr(sym, "uuid", None),
                        "property": key,
                        "old_value": None,
                        "new_value": value,
                    }
                )

        for key in delete_set:
            if key in {"Reference", "Value", "Footprint", "Datasheet"}:
                raise ValueError(f"Cannot delete mandatory schematic property {key!r}")
            existing = by_name.get(key)
            if existing is not None:
                props.remove(existing)
                changes.append(
                    {
                        "op": "delete_property",
                        "ref": ref,
                        "symbol_uuid": getattr(sym, "uuid", None),
                        "property": key,
                        "old_value": existing.value,
                        "new_value": None,
                    }
                )

        for key in show_set:
            existing = by_name.get(key)
            if existing is not None and (bool(existing.hide) or (existing.effects is not None and existing.effects.hide)):
                existing.hide = False
                if existing.effects is not None:
                    existing.effects.hide = False
                changes.append({"op": "show_property", "ref": ref, "property": key})

        for key in hide_set:
            existing = by_name.get(key)
            if existing is not None and not (bool(existing.hide) or (existing.effects is not None and existing.effects.hide)):
                existing.hide = True
                if existing.effects is not None:
                    existing.effects.hide = True
                changes.append({"op": "hide_property", "ref": ref, "property": key})

    return changes


def cmd_sch_props(args: argparse.Namespace) -> int:
    as_json = bool(getattr(args, "json", False))
    ui = CruncherUI.from_args(args)
    try:
        refs = _parse_refs(getattr(args, "refs", None)) or None
        set_props = _parse_kv(getattr(args, "set_prop", None), flag="--set")
        delete_props = tuple(getattr(args, "delete_prop", None) or ())
        show_props = tuple(getattr(args, "show_prop", None) or ())
        hide_props = tuple(getattr(args, "hide_prop", None) or ())
        if not (set_props or delete_props or show_props or hide_props):
            raise ValueError("Specify at least one of --set, --delete, --show, or --hide")
        do_apply = bool(getattr(args, "apply", False))

        if getattr(args, "live", False):
            with connect_live_kicad(
                socket_path=getattr(args, "ipc_socket", None),
                timeout_ms=getattr(args, "ipc_timeout", None),
                client_name="kcr-sch-props",
            ) as session:
                get_sch = getattr(session, "get_schematic", None)
                if not callable(get_sch):
                    raise LiveIpcError(
                        "Connected kicad-python client does not expose live schematic IPC (`get_schematic`). "
                        "Close eeschema and run `kcr sch props <sheet.kicad_sch> --apply`."
                    )
                live_sch = get_sch()
                doc_path = Path(str(getattr(live_sch, "path", "") or ""))
                if not doc_path.is_file():
                    raise LiveIpcError("Open KiCad schematic has no saved path on disk")
                sch = KiCadSchematic.from_file(doc_path)
                changes = apply_schematic_props(
                    sch,
                    refs=refs,
                    set_props=set_props,
                    delete_props=delete_props,
                    show_props=show_props,
                    hide_props=hide_props,
                )
                result = live_json_envelope(
                    "kicad_cruncher.sch.props.a0",
                    status="planned" if not do_apply else "applied",
                    payload={
                        "sheets": [str(doc_path)],
                        "live": True,
                        "change_count": len(changes),
                        "changes": changes,
                    },
                )
        else:
            sheets = _resolve_sch_paths(getattr(args, "file", None))
            all_changes: list[dict[str, Any]] = []
            modified_sheets: list[tuple[Path, KiCadSchematic]] = []
            for sheet_path in sheets:
                sch = KiCadSchematic.from_file(sheet_path)
                changes = apply_schematic_props(
                    sch,
                    refs=refs,
                    set_props=set_props,
                    delete_props=delete_props,
                    show_props=show_props,
                    hide_props=hide_props,
                )
                for ch in changes:
                    ch["sheet"] = sheet_path.name
                all_changes.extend(changes)
                if changes:
                    modified_sheets.append((sheet_path, sch))

            status = "planned"
            if do_apply and modified_sheets:
                for sheet_path, _ in modified_sheets:
                    check_kicad_lock_files(sheet_path)
                for sheet_path, sch in modified_sheets:
                    sch.save(sheet_path)
                status = "applied"
            elif do_apply:
                status = "no_changes"
            result = live_json_envelope(
                "kicad_cruncher.sch.props.a0",
                status=status,
                payload={
                    "sheets": [str(p) for p in sheets],
                    "live": False,
                    "change_count": len(all_changes),
                    "changes": all_changes,
                },
            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        if as_json:
            print(json.dumps(live_json_envelope("kicad_cruncher.sch.props.a0", status="error", error=str(exc)), indent=2))
        else:
            ui.step_err("Schematic Props", str(exc))
        return 1

    if as_json:
        print(json.dumps(result, indent=2))
    else:
        ui.step_ok(f"Schematic Props ({result['status']})", f"{result['change_count']} change(s)")
    return 0


def cmd_sch(args: argparse.Namespace) -> int:
    action = str(getattr(args, "sch_action", ""))
    if action == "props":
        return cmd_sch_props(args)
    sch_parser = getattr(args, "sch_parser", None)
    if sch_parser is not None:
        sch_parser.print_help(sys.stderr)
    else:
        print("sch subcommand required", file=sys.stderr)
    return 2


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    parser = subparsers.add_parser(
        "sch",
        help="Run schematic utility commands",
        description="Schematic maintenance and co-design commands: batch property and visibility updates.",
    )
    sch_sub = parser.add_subparsers(dest="sch_action", metavar="<sch-action>")

    props_p = sch_sub.add_parser(
        "props",
        help="Batch-update schematic symbol properties and visibility",
        description="Plan (default) or apply (--apply) batch property edits (MPN, Value, DNP, custom parameters) on .kicad_sch / .kicad_pro sheets.",
    )
    props_p.add_argument("file", nargs="?", help=".kicad_sch or .kicad_pro path")
    props_p.add_argument("--refs", action="append", help="Target reference designators (comma-separated or repeatable)")
    props_p.add_argument("--set", dest="set_prop", action="append", metavar="KEY=VAL", help="Set symbol property KEY=VAL")
    props_p.add_argument("--delete", dest="delete_prop", action="append", metavar="KEY", help="Delete non-mandatory symbol property KEY")
    props_p.add_argument("--show", dest="show_prop", action="append", metavar="KEY", help="Show symbol property KEY")
    props_p.add_argument("--hide", dest="hide_prop", action="append", metavar="KEY", help="Hide symbol property KEY")
    add_live_arguments(props_p, live_help="Connect to live KiCad schematic IPC when available")
    mode = props_p.add_mutually_exclusive_group()
    mode.add_argument("--dry-run", action="store_true", help="Plan mutations only")
    mode.add_argument("--apply", action="store_true", help="Apply mutations")
    props_p.add_argument("--json", action="store_true", help="Emit machine-readable JSON (kicad_cruncher.sch.props.a0)")
    props_p.set_defaults(handler=cmd_sch)

    parser.set_defaults(handler=cmd_sch, sch_parser=parser)
    return parser


__all__ = ["apply_schematic_props", "cmd_sch", "cmd_sch_props", "register_parser"]
