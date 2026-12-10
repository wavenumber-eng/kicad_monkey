"""Whole-board GLB export command (``kcr glb``)."""

from __future__ import annotations

import argparse
from typing import Any

from kicad_cruncher._board_3d_cli import add_common_board_3d_args, run_board_3d_command


def cmd_glb(args: argparse.Namespace) -> int:
    """Export a populated KiCad PCB to binary glTF 2.0 (plain or Draco)."""
    return run_board_3d_command(args, kind="glb")


def register_parser(subparsers: Any) -> argparse.ArgumentParser:
    """Register the ``glb`` subcommand."""
    parser = subparsers.add_parser(
        "glb",
        help="Export a populated KiCad PCB to binary glTF 2.0 (default directory ./output/glb).",
        description=(
            "Export a populated KiCad PCB to a binary glTF 2.0 (.glb) scene via wn-geometer, "
            "with embedded PNG face textures or 3D geometry surfaces, optional Google Draco mesh "
            "compression, and per-component glTF extras."
        ),
    )
    add_common_board_3d_args(parser, kind="glb")
    parser.add_argument(
        "--compression",
        choices=("plain", "draco"),
        default=None,
        help="Mesh compression mode (default plain).",
    )
    parser.add_argument(
        "--surface-mode",
        choices=("texture", "geometry"),
        default=None,
        help="Board face representation: baked PNG textures or 3D geometry (default texture).",
    )
    density = parser.add_mutually_exclusive_group()
    density.add_argument(
        "--texture-ppm",
        type=float,
        default=None,
        metavar="PX_PER_MM",
        help="Baked face texture density in pixels per mm (1..500, default 40).",
    )
    density.add_argument(
        "--texture-ppi",
        type=float,
        default=None,
        metavar="PX_PER_INCH",
        help="Baked face texture density in pixels per inch (25..12700; 1016 ppi = 40 ppm).",
    )
    parser.add_argument(
        "--texture-max-size",
        type=int,
        default=None,
        metavar="PIXELS",
        help="Maximum width/height in pixels for baked face textures (16..8192, default 4096).",
    )
    parser.add_argument(
        "--metadata",
        choices=("minimal", "component"),
        default=None,
        help="glTF node extras richness (default component).",
    )
    parser.add_argument(
        "--html",
        dest="html",
        action="store_true",
        default=None,
        help="Write a minimal standalone HTML viewer (<board>.html) with the GLB embedded inline.",
    )
    parser.add_argument(
        "--no-html",
        dest="html",
        action="store_false",
        default=argparse.SUPPRESS,
        help="Do not write a standalone HTML viewer (default).",
    )
    parser.set_defaults(handler=cmd_glb)
    return parser
