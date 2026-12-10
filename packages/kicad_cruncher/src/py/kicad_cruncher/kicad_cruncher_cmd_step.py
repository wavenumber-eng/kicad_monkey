"""Whole-board STEP export command (``kcr step``)."""

from __future__ import annotations

import argparse
from typing import Any

from kicad_cruncher._board_3d_cli import add_common_board_3d_args, run_board_3d_command


def cmd_step(args: argparse.Namespace) -> int:
    """Export a populated KiCad PCB to a colored STEP assembly."""
    return run_board_3d_command(args, kind="step")


def register_parser(subparsers: Any) -> argparse.ArgumentParser:
    """Register the ``step`` subcommand."""
    parser = subparsers.add_parser(
        "step",
        help="Export a populated KiCad PCB to STEP (default directory ./output/step).",
        description=(
            "Export a populated KiCad PCB (board stack, copper, solder mask, silkscreen, "
            "and placed 3D component models) to an AP242 or AP214 STEP assembly using wn-geometer."
        ),
    )
    add_common_board_3d_args(parser, kind="step")
    parser.add_argument(
        "--step-schema",
        choices=("ap214", "ap242"),
        default=None,
        help="STEP application protocol (default ap242).",
    )
    parser.set_defaults(handler=cmd_step)
    return parser
