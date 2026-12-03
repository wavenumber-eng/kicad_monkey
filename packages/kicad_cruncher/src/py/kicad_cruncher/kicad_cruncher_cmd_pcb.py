"""pcb command group for KiCad Cruncher."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments
from kicad_cruncher.kicad_cruncher_pcb_clean import (
    PCB_CLEAN_CONFIG_FILENAME,
    apply_pcb_clean,
    plan_pcb_clean,
    write_default_pcb_clean_config,
)
from kicad_cruncher.kicad_cruncher_pcb_embed_models import (
    cmd_pcb_embed_models,
    register_embed_models_subparser,
)
from kicad_cruncher.kicad_cruncher_pcb_live_tools import (
    cmd_pcb_focus,
    cmd_pcb_inspect,
    cmd_pcb_place_silk,
    cmd_pcb_props,
    cmd_pcb_rules,
    register_pcb_live_subparsers,
)


def cmd_pcb(args: argparse.Namespace) -> int:
    """Run one PCB command."""
    action = str(getattr(args, "pcb_action", ""))
    if action == "clean":
        return _cmd_pcb_clean(args)
    if action == "embed-models":
        return cmd_pcb_embed_models(args)
    if action == "inspect":
        return cmd_pcb_inspect(args)
    if action == "props":
        return cmd_pcb_props(args)
    if action == "rules":
        return cmd_pcb_rules(args)
    if action == "focus":
        return cmd_pcb_focus(args)
    if action == "place-silk":
        return cmd_pcb_place_silk(args)
    pcb_parser = getattr(args, "pcb_parser", None)
    if pcb_parser is not None:
        pcb_parser.print_help(sys.stderr)
    else:
        print("pcb subcommand required", file=sys.stderr)
    return 2


def _cmd_pcb_clean(args: argparse.Namespace) -> int:
    if getattr(args, "live", False):
        from kicad_cruncher.kicad_cruncher_pcb_clean_ipc import cmd_pcb_clean_live

        return cmd_pcb_clean_live(args)
    if any(
        getattr(args, opt, None)
        for opt in ("ipc_socket", "ipc_timeout", "reload", "reload_kicad_cli")
    ):
        CruncherUI.from_args(args).step_err("--ipc-socket, --ipc-timeout, and reload options require --live")
        return 1
    write_config = getattr(args, "write_config", None)
    if write_config is not None:
        write_default_pcb_clean_config(Path(write_config))
        ui = CruncherUI.from_args(args)
        ui.step_ok("Wrote PCB clean config", target=str(write_config))
        return 0
    board = getattr(args, "file", None)
    config = getattr(args, "config", None)
    if bool(getattr(args, "apply", False)):
        result = apply_pcb_clean(
            board_path=Path(board) if board is not None else None,
            config_path=Path(config) if config is not None else None,
        )
        print(json.dumps(result, indent=2))
        return 0 if result["status"] == "applied" else 1
    plan = plan_pcb_clean(
        board_path=Path(board) if board is not None else None,
        config_path=Path(config) if config is not None else None,
        dry_run=bool(getattr(args, "dry_run", False)),
    )
    print(json.dumps(plan, indent=2))
    return 0


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    """Register the pcb command parser."""
    parser = subparsers.add_parser(
        "pcb",
        help="Run PCB utility commands",
        description="Board and footprint maintenance and live co-design commands: clean, embed-models, inspect, props, rules, focus, and place-silk.",
    )
    pcb_subparsers = parser.add_subparsers(dest="pcb_action", metavar="<pcb-action>")

    clean_parser = pcb_subparsers.add_parser(
        "clean",
        help="Plan or apply PCB / footprint-library (.pretty / .kicad_mod) doc-layer cleanup",
        description="Plan (default) or apply (--apply) documentation-layer cleanup on a .kicad_pcb, .kicad_pro, .kicad_mod, or .pretty library.",
    )
    clean_parser.add_argument(
        "file",
        nargs="?",
        help=".kicad_pcb, .kicad_pro, .kicad_mod, or .pretty library directory",
    )
    clean_parser.add_argument(
        "--config",
        help=f"PCB clean JSONC config ({PCB_CLEAN_CONFIG_FILENAME})",
    )
    clean_parser.add_argument("--write-config", help="Write the default PCB clean config")
    add_live_arguments(
        clean_parser,
        include_reload=True,
        live_help="Clean the open PCB through IPC",
        reload_help="Apply full cleanup (including user-layer name resets) via verified headless reload",
    )
    clean_mode = clean_parser.add_mutually_exclusive_group()
    clean_mode.add_argument("--dry-run", action="store_true", help="Write a cleanup plan only")
    clean_mode.add_argument("--apply", action="store_true", help="Apply cleanup changes")
    clean_parser.set_defaults(handler=cmd_pcb)

    register_embed_models_subparser(pcb_subparsers, cmd_pcb)
    register_pcb_live_subparsers(pcb_subparsers, cmd_pcb)

    parser.set_defaults(handler=cmd_pcb, pcb_parser=parser)
    return parser
