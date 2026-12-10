"""KiCad Cruncher CLI entry point.

Output policy:
    - Output-producing commands accept ``-o/--output`` as an output directory.
    - If omitted, artifacts are written under ``./output/<command>/``.
      ``project-lib`` defaults to ``./local-library/``.
    - Command modules own artifact filenames inside that command directory.
"""

from __future__ import annotations

import argparse
import logging
import os
import re
import sys
from collections.abc import Sequence
from typing import cast

from colorama import Fore, Style, just_fix_windows_console

from kicad_cruncher._version import cli_version_report, cli_version_text
from kicad_cruncher.kicad_cruncher_cmd_bom import (
    register_parser as register_bom_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_daemon import (
    register_parser as register_daemon_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_design import (
    register_parser as register_design_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_fab import (
    register_parser as register_fab_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_glb import (
    register_parser as register_glb_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_health import (
    register_parser as register_health_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_jlc import (
    register_parser as register_jlc_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_kicad import (
    register_parser as register_kicad_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_lib_extract import (
    register_parser as register_lib_extract_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_megamaid import (
    register_parser as register_megamaid_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_pcb import (
    register_parser as register_pcb_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_pcb_layer_step import (
    register_parser as register_pcb_layer_step_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import (
    register_parser as register_pcb_svg_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_plugin import (
    register_parser as register_plugin_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_pnp import (
    register_parser as register_pnp_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_project import (
    register_parser as register_project_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_project_lib import (
    register_parser as register_project_lib_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_sch import (
    register_parser as register_sch_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_step import (
    register_parser as register_step_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_toon import register_parser as register_toon_parser
from kicad_cruncher.kicad_cruncher_cmd_variant import (
    register_parser as register_variant_parser,
)
from kicad_cruncher.kicad_cruncher_cmd_vdoc import (
    register_parser as register_vdoc_parser,
)
from kicad_cruncher.logging_utils import setup_cli_logging

LOG_LEVEL_BY_NAME = {
    "debug": logging.DEBUG,
    "info": logging.INFO,
    "warning": logging.WARNING,
    "error": logging.ERROR,
    "critical": logging.CRITICAL,
}


def _help_color_enabled(stream: object | None = None) -> bool:
    """Return whether help text should include ANSI color escapes."""
    if os.environ.get("NO_COLOR") is not None or os.environ.get("TERM") == "dumb":
        return False
    if os.environ.get("FORCE_COLOR"):
        just_fix_windows_console()
        return True
    output_stream = sys.stdout if stream is None else stream
    isatty = getattr(output_stream, "isatty", None)
    enabled = bool(callable(isatty) and isatty())
    if enabled:
        just_fix_windows_console()
    return enabled


def _color_command_names_in_help(help_text: str, command_names: tuple[str, ...]) -> str:
    """Color command names in the root argparse command list."""
    if not command_names:
        return help_text
    command_pattern = "|".join(re.escape(command) for command in command_names)
    line_pattern = re.compile(
        rf"^(?P<indent>\s{{4}})(?P<command>{command_pattern})(?P<rest>(?:\s.*)?)$",
        re.MULTILINE,
    )

    def replace(match: re.Match[str]) -> str:
        command = match.group("command")
        color = f"{Style.BRIGHT}{Fore.YELLOW}"
        return f"{match.group('indent')}{color}{command}{Style.RESET_ALL}{match.group('rest')}"

    return line_pattern.sub(replace, help_text)


def _format_parser_error_line(prog: str, message: str, *, color: bool) -> str:
    """Format the argparse error line, optionally with terminal color."""
    error_text = f"{prog}: error: {message}"
    if color:
        error_text = f"{Style.BRIGHT}{Fore.RED}{error_text}{Style.RESET_ALL}"
    return f"{error_text}\n"


class CruncherArgumentParser(argparse.ArgumentParser):
    """Argument parser that prints the package version in help output."""

    command_names_for_help_color: tuple[str, ...] = ()

    def format_help(self, *, color_stream: object | None = None) -> str:
        """Return help text with a visible version line at the top."""
        help_text = super().format_help().rstrip()
        if _help_color_enabled(color_stream):
            help_text = _color_command_names_in_help(
                help_text,
                self.command_names_for_help_color,
            )
        return f"{cli_version_text()}\n\n{help_text}\n"

    def print_help(self, file=None) -> None:
        if file is None:
            file = sys.stdout
        self._print_message(self.format_help(color_stream=file), file)

    def error(self, message: str) -> None:
        """Print parser errors with red highlighting on interactive terminals."""
        use_color = _help_color_enabled(sys.stderr)
        is_subcommand_choice = (
            "invalid choice:" in message
            and bool(self.command_names_for_help_color)
            and not message.startswith("argument -")
        )
        if is_subcommand_choice:
            concise_message = re.sub(r"\s*\(choose from .*\)$", "", message)
            sys.stderr.write(self.format_help(color_stream=sys.stderr))
            sys.stderr.write("\n")
            self.exit(
                2,
                _format_parser_error_line(
                    self.prog,
                    concise_message,
                    color=use_color,
                ),
            )
        self.print_usage(sys.stderr)
        self.exit(
            2,
            _format_parser_error_line(
                self.prog,
                message,
                color=use_color,
            ),
        )


class VersionReportAction(argparse.Action):
    """Print the full version report without argparse whitespace normalization."""

    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: str | Sequence[str] | None,
        option_string: str | None = None,
    ) -> None:
        del namespace, values, option_string
        print(cli_version_report())
        parser.exit(0)


def _configure_root_help_color(
    parser: CruncherArgumentParser,
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> None:
    """Attach root command names used for colorized terminal help."""
    parser.command_names_for_help_color = tuple(str(command) for command in subparsers.choices)
    _configure_nested_help_color(parser)


def _configure_nested_help_color(parser: argparse.ArgumentParser) -> None:
    """Attach nested subcommand names used for colorized terminal help."""
    for action in parser._actions:
        if not isinstance(action, argparse._SubParsersAction):
            continue
        command_names = tuple(str(command) for command in action.choices)
        if isinstance(parser, CruncherArgumentParser):
            parser.command_names_for_help_color = command_names
        for child_parser in action.choices.values():
            _configure_nested_help_color(child_parser)


def _cmd_version(_args: argparse.Namespace) -> int:
    print(cli_version_report())
    return 0


def _cli_log_level(args: argparse.Namespace) -> int:
    """Return the requested root CLI logging threshold."""
    if bool(getattr(args, "quiet", False)):
        return logging.WARNING
    if bool(getattr(args, "verbose", False)):
        return logging.DEBUG
    log_level = getattr(args, "log_level", None)
    if log_level:
        return LOG_LEVEL_BY_NAME[str(log_level)]
    return logging.INFO


def build_parser() -> CruncherArgumentParser:
    """Build and return the root ``kicad-cruncher`` CLI argument parser."""
    parser = CruncherArgumentParser(
        prog="kicad-cruncher",
        description="High-level CLI for KiCad design workflows",
        epilog="Run `kicad-cruncher <command> --help` for command-specific options.",
    )
    parser.add_argument(
        "-V",
        "--version",
        nargs=0,
        action=VersionReportAction,
        help="Print version information and exit",
    )
    logging_group = parser.add_mutually_exclusive_group()
    logging_group.add_argument(
        "--quiet",
        action="store_true",
        help="Only print warnings and errors from command logging",
    )
    logging_group.add_argument(
        "--verbose",
        action="store_true",
        help="Print debug-level command and parser logging",
    )
    logging_group.add_argument(
        "--log-level",
        choices=tuple(LOG_LEVEL_BY_NAME),
        help="Set command logging level explicitly",
    )
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=False,
        help="Disable ANSI colors and animated spinners",
    )
    subparsers = parser.add_subparsers(
        dest="command",
        help="Available commands",
        metavar="<command>",
        parser_class=CruncherArgumentParser,
    )
    command_subparsers = cast(
        "argparse._SubParsersAction[argparse.ArgumentParser]",
        subparsers,
    )

    register_bom_parser(command_subparsers)
    register_daemon_parser(command_subparsers)
    register_design_parser(command_subparsers)
    register_fab_parser(command_subparsers)
    register_glb_parser(command_subparsers)
    register_health_parser(command_subparsers)
    register_jlc_parser(command_subparsers)
    register_kicad_parser(command_subparsers)
    register_lib_extract_parser(command_subparsers)
    register_megamaid_parser(command_subparsers)
    register_pcb_parser(command_subparsers)
    register_pcb_layer_step_parser(command_subparsers)
    register_pcb_svg_parser(command_subparsers)
    register_plugin_parser(command_subparsers)
    register_pnp_parser(command_subparsers)
    register_project_parser(command_subparsers)
    register_project_lib_parser(command_subparsers)
    register_sch_parser(command_subparsers)
    register_step_parser(command_subparsers)
    register_toon_parser(command_subparsers)
    register_variant_parser(command_subparsers)
    register_vdoc_parser(command_subparsers)
    version_parser = command_subparsers.add_parser("version", help="Print version information")
    version_parser.set_defaults(handler=_cmd_version)
    _configure_root_help_color(parser, command_subparsers)
    return parser


_CRUNCHER_UI_COMMANDS = frozenset(
    {
        "bom",
        "design",
        "design-review",
        "dr",
        "fab",
        "gerbz",
        "glb",
        "health",
        "ipc2581",
        "jlc",
        "pcb-layer-step",
        "pcb-svg",
        "pnp",
        "step",
        "toon",
        "vdoc",
        "virtual-doc",
    }
)

_CRUNCHER_UI_SUPPRESSED_INFO_LOGGERS: dict[str, frozenset[str]] = {
    "bom": frozenset({"kicad_cruncher.kicad_cruncher_cmd_bom"}),
    "design": frozenset({"kicad_cruncher.kicad_cruncher_cmd_design"}),
    "design-review": frozenset({"kicad_cruncher.kicad_cruncher_cmd_design"}),
    "dr": frozenset({"kicad_cruncher.kicad_cruncher_cmd_design"}),
    "fab": frozenset({"kicad_cruncher.kicad_cruncher_cmd_fab"}),
    "gerbz": frozenset({"kicad_cruncher.kicad_cruncher_cmd_fab"}),
    "glb": frozenset({"kicad_cruncher._board_3d_cli", "kicad_cruncher.kicad_cruncher_board_3d"}),
    "health": frozenset({"kicad_cruncher.kicad_cruncher_cmd_health"}),
    "ipc2581": frozenset({"kicad_cruncher.kicad_cruncher_cmd_fab"}),
    "jlc": frozenset({"kicad_cruncher.kicad_cruncher_cmd_jlc"}),
    "pcb-layer-step": frozenset(
        {
            "kicad_cruncher.kicad_cruncher_cmd_pcb_layer_step",
            "kicad_cruncher.kicad_cruncher_pcb_layer_step",
        }
    ),
    "pcb-svg": frozenset(
        {
            "kicad_cruncher.kicad_cruncher_cmd_pcb_svg",
            "kicad_cruncher.kicad_cruncher_pcb_svg_compositor",
            "kicad_cruncher.kicad_cruncher_pcb_svg_projection",
            "kicad_cruncher.kicad_cruncher_pcb_illustration",
        }
    ),
    "pnp": frozenset({"kicad_cruncher.kicad_cruncher_cmd_pnp"}),
    "step": frozenset({"kicad_cruncher._board_3d_cli", "kicad_cruncher.kicad_cruncher_board_3d"}),
    "toon": frozenset(
        {
            "kicad_cruncher.kicad_cruncher_cmd_toon",
            "kicad_cruncher.kicad_cruncher_pcb_svg_compositor",
            "kicad_cruncher.kicad_cruncher_pcb_svg_projection",
            "kicad_cruncher.kicad_cruncher_pcb_illustration",
        }
    ),
    "vdoc": frozenset({"kicad_cruncher.kicad_cruncher_cmd_vdoc"}),
    "virtual-doc": frozenset({"kicad_cruncher.kicad_cruncher_cmd_vdoc"}),
}


def main(argv: Sequence[str] | None = None) -> None:
    """Main entry point for the kicad-cruncher CLI tool."""
    parser = build_parser()

    args = parser.parse_args(argv)
    args._invoked_alias = getattr(args, "command", None)

    log_level = _cli_log_level(args)
    cmd_name = str(getattr(args, "command", "") or "")
    setup_cli_logging(
        log_level,
        stream=sys.stderr if cmd_name in _CRUNCHER_UI_COMMANDS else None,
        no_color=bool(getattr(args, "no_color", False)),
    )
    suppressed = _CRUNCHER_UI_SUPPRESSED_INFO_LOGGERS.get(cmd_name)
    if suppressed and log_level == logging.INFO:
        # CruncherUI commands render user-facing progress on stderr while
        # retaining structured INFO log records for unit/caplog tests.
        class _CruncherUiLogFilter(logging.Filter):
            def filter(self, record: logging.LogRecord) -> bool:
                return not (record.levelno == logging.INFO and record.name in suppressed)

        for log_handler in logging.getLogger().handlers:
            log_handler.addFilter(_CruncherUiLogFilter())

    handler = getattr(args, "handler", None)
    if handler is None:
        parser.print_help()
        return
    sys.exit(handler(args))


if __name__ == "__main__":
    main()
