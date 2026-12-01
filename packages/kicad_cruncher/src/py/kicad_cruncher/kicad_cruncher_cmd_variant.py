"""``kcr variant`` command group — inspect and edit KiCad assembly variants (file or live reload)."""

from __future__ import annotations

import argparse
from collections.abc import Sequence
import json
from pathlib import Path
import sys
from typing import Any

from kicad_monkey import KiCadPcb

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_live_ipc import (
    LiveIpcError,
    SafeReloadTransaction,
    add_live_arguments,
    check_kicad_lock_files,
    connect_live_kicad,
    live_json_envelope,
    open_live_board,
)
from kicad_cruncher.kicad_cruncher_pcb_clean import _resolve_board_path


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


def apply_variant_dnp_edits_to_pcb(
    pcb: KiCadPcb,
    *,
    dnp_refs: Sequence[str],
    fit_refs: Sequence[str],
    variant_name: str | None = None,
) -> list[dict[str, Any]]:
    """Toggle footprint DNP flags (default or named variant) on ``pcb``."""
    dnp_set = {r.upper() for r in dnp_refs}
    fit_set = {r.upper() for r in fit_refs}
    overlap = dnp_set & fit_set
    if overlap:
        raise ValueError(f"Refs cannot be in both --dnp and --fit: {', '.join(sorted(overlap))}")

    changes: list[dict[str, Any]] = []
    for fp in pcb.footprints:
        ref = str(fp.get_property_value("Reference", "") or "").strip()
        upper = ref.upper()
        if variant_name:
            existing = next((v for v in (getattr(fp, "variants", None) or ()) if v.name == variant_name), None)
            current = bool(existing.dnp) if existing is not None and existing.dnp is not None else False
            if upper in dnp_set and (existing is None or not current):
                fp.set_variant_override(variant_name, dnp=True)
                changes.append({"op": "set_variant_dnp", "variant": variant_name, "ref": ref, "dnp": True})
            elif upper in fit_set and (existing is None or existing.dnp is not False):
                fp.set_variant_override(variant_name, dnp=False)
                changes.append({"op": "set_variant_fit", "variant": variant_name, "ref": ref, "dnp": False})
        else:
            attrs = list(getattr(fp, "attr", None) or [])
            is_dnp = "dnp" in attrs
            if upper in dnp_set and not is_dnp:
                attrs.append("dnp")
                fp.attr = attrs
                changes.append({"op": "set_dnp", "ref": ref, "dnp": True})
            elif upper in fit_set and is_dnp:
                fp.attr = [a for a in attrs if a != "dnp"]
                changes.append({"op": "set_fit", "ref": ref, "dnp": False})
    return changes


def cmd_variant_edit(args: argparse.Namespace) -> int:
    as_json = bool(getattr(args, "json", False))
    ui = CruncherUI.from_args(args)
    try:
        dnp_refs = _parse_refs(getattr(args, "dnp", None))
        fit_refs = _parse_refs(getattr(args, "fit", None))
        variant_name = getattr(args, "variant", None)
        do_apply = bool(getattr(args, "apply", False))
        use_live = bool(getattr(args, "live", False))
        use_reload = bool(getattr(args, "reload", False))
        if use_reload and not use_live:
            raise ValueError("--reload requires --live")

        if use_live:
            raw_file = getattr(args, "file", None)
            expected = Path(raw_file).resolve() if raw_file else None
            with connect_live_kicad(
                socket_path=getattr(args, "ipc_socket", None),
                timeout_ms=getattr(args, "ipc_timeout", None),
                client_name="kcr-variant-edit",
            ) as session:
                snapshot = open_live_board(
                    session, expected_target=expected, socket_path=getattr(args, "ipc_socket", None)
                )
                pcb = snapshot.to_pcb()
                changes = apply_variant_dnp_edits_to_pcb(
                    pcb, dnp_refs=dnp_refs, fit_refs=fit_refs, variant_name=variant_name
                )
                backup_str: str | None = None
                status = "planned"
                if do_apply and changes:
                    if not use_reload:
                        raise ValueError("Applying variant DNP edits to an open board requires `--live --reload --apply`")
                    tx = SafeReloadTransaction(
                        snapshot,
                        tag="variant-edit",
                        kicad_cli=getattr(args, "reload_kicad_cli", None),
                        timeout_ms=getattr(args, "ipc_timeout", None),
                    )
                    res = tx.execute(pcb.to_string())
                    backup_str = str(res.backup_path)
                    status = "reloaded"
                elif do_apply:
                    status = "no_changes"
                result = live_json_envelope(
                    "kicad_cruncher.variant.edit.a0",
                    status=status,
                    payload={
                        "board": str(snapshot.board_path),
                        "variant": variant_name,
                        "live": True,
                        "change_count": len(changes),
                        "changes": changes,
                        "backup": backup_str,
                    },
                )
        else:
            raw_file = getattr(args, "file", None)
            if raw_file:
                target = _resolve_board_path(Path(raw_file).resolve())
            else:
                pcbs = sorted(Path.cwd().glob("*.kicad_pcb"))
                target = pcbs[0].resolve() if len(pcbs) == 1 else None
            if target is None:
                raise ValueError("Specify a .kicad_pcb or .kicad_pro path")
            pcb = KiCadPcb.from_file(target)
            changes = apply_variant_dnp_edits_to_pcb(
                pcb, dnp_refs=dnp_refs, fit_refs=fit_refs, variant_name=variant_name
            )
            status = "planned"
            if do_apply and changes:
                check_kicad_lock_files(target)
                pcb.save(target)
                status = "applied"
            elif do_apply:
                status = "no_changes"
            result = live_json_envelope(
                "kicad_cruncher.variant.edit.a0",
                status=status,
                payload={
                    "board": str(target),
                    "variant": variant_name,
                    "live": False,
                    "change_count": len(changes),
                    "changes": changes,
                },
            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        if as_json:
            print(json.dumps(live_json_envelope("kicad_cruncher.variant.edit.a0", status="error", error=str(exc)), indent=2))
        else:
            ui.step_err("Variant Edit", str(exc))
        return 1

    if as_json:
        print(json.dumps(result, indent=2))
    else:
        ui.step_ok(f"Variant Edit ({result['status']})", f"{result['change_count']} change(s)")
    return 0


def cmd_variant(args: argparse.Namespace) -> int:
    action = str(getattr(args, "variant_action", ""))
    if action == "edit":
        return cmd_variant_edit(args)
    variant_parser = getattr(args, "variant_parser", None)
    if variant_parser is not None:
        variant_parser.print_help(sys.stderr)
    else:
        print("variant subcommand required", file=sys.stderr)
    return 2


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    parser = subparsers.add_parser(
        "variant",
        help="Inspect and edit KiCad assembly variants and DNP states",
        description="Manage KiCad board DNP / fitted states and assembly variants (file mode or verified --live --reload).",
    )
    var_sub = parser.add_subparsers(dest="variant_action", metavar="<variant-action>")

    edit_p = var_sub.add_parser(
        "edit",
        help="Plan or apply footprint DNP/fitted variant edits",
        description="Toggle footprint DNP/fitted states on a .kicad_pcb/.kicad_pro or an open KiCad board via verified --live --reload.",
    )
    edit_p.add_argument("file", nargs="?", help=".kicad_pcb or .kicad_pro (optional with --live)")
    edit_p.add_argument("--variant", help="Optional named assembly variant label")
    edit_p.add_argument("--dnp", action="append", help="Mark reference designators as DNP (comma-separated or repeatable)")
    edit_p.add_argument("--fit", action="append", help="Mark reference designators as fitted (comma-separated or repeatable)")
    add_live_arguments(edit_p, include_reload=True)
    mode = edit_p.add_mutually_exclusive_group()
    mode.add_argument("--dry-run", action="store_true", help="Plan edits only")
    mode.add_argument("--apply", action="store_true", help="Apply edits")
    edit_p.add_argument("--json", action="store_true", help="Emit machine-readable JSON (kicad_cruncher.variant.edit.a0)")
    edit_p.set_defaults(handler=cmd_variant)

    parser.set_defaults(handler=cmd_variant, variant_parser=parser)
    return parser


__all__ = ["apply_variant_dnp_edits_to_pcb", "cmd_variant", "cmd_variant_edit", "register_parser"]
