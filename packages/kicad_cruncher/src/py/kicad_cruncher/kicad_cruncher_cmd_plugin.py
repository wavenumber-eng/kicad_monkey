"""plugin command for KiCad Cruncher."""

from __future__ import annotations

import argparse
import os
import sys
import time
from pathlib import Path

from colorama import Fore, Style

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_plugin_installer import (
    DEFAULT_PLUGIN_NAME,
    api_report_lines,
    available_plugin_names,
    configure_api,
    discover_plugin_targets,
    find_default_python_interpreter,
    inspect_api_config,
    install_plugin,
    ipc_plugin_note_lines,
    plugin_identifier,
    plugin_package_root,
    result_lines,
    uninstall_plugin,
    version_note_lines,
)


def cmd_plugin(args: argparse.Namespace) -> int:
    """Run one plugin management subcommand."""
    action = str(getattr(args, "plugin_action", ""))
    if action == "list-targets":
        return _cmd_list_targets(args)
    if action == "status":
        return _cmd_status(args)
    if action == "install":
        return _cmd_install(args)
    if action == "uninstall":
        return _cmd_uninstall(args)
    plugin_parser = getattr(args, "plugin_parser", None)
    if plugin_parser is not None:
        plugin_parser.print_help(sys.stderr)
    else:
        print("plugin subcommand required", file=sys.stderr)
    return 2


def _use_rich_ui(ui: CruncherUI) -> bool:
    """Emit styled CruncherUI output in interactive terminals; keep plain stdout for pipes/tests."""
    return ui.interactive or bool(os.environ.get("FORCE_COLOR"))


def _cmd_list_targets(args: argparse.Namespace) -> int:
    ui = CruncherUI.from_args(args)
    targets = discover_plugin_targets(
        plugins_dir=getattr(args, "plugins_dir", None),
        kicad_version=getattr(args, "kicad_version", None),
        create_default=bool(getattr(args, "create_default", False)),
    )
    if _use_rich_ui(ui):
        ui.header("KiCad Plugin Targets")
        if not targets:
            ui.step_warn("No KiCad plugin targets discovered.")
            return 0
        rows = [(target.version or "custom", str(target.plugins_dir)) for target in targets]
        ui.table(
            ["KiCad", "Plugins Directory"],
            rows,
            col_colors={0: Fore.YELLOW + Style.BRIGHT, 1: Fore.CYAN},
        )
        ui.blank()
        return 0
    if not targets:
        print("No KiCad plugin targets discovered.")
        return 0
    for target in targets:
        version = target.version or "custom"
        print(f"{version}: {target.plugins_dir}")
    return 0


def _cmd_status(args: argparse.Namespace) -> int:
    ui = CruncherUI.from_args(args)
    plugin_name = str(getattr(args, "plugin_name", DEFAULT_PLUGIN_NAME))
    targets = discover_plugin_targets(
        plugins_dir=getattr(args, "plugins_dir", None),
        kicad_version=getattr(args, "kicad_version", None),
    )
    identifier = plugin_identifier(plugin_package_root(plugin_name))
    if _use_rich_ui(ui):
        ui.header(
            "KiCad Plugin Status",
            plugin_name,
            rows=[("Identifier", identifier)],
        )
        if not targets:
            ui.step_warn("No KiCad plugin targets discovered.")
            return 0
        rows: list[tuple[str, str, str, str, str]] = []
        warnings: list[str] = []
        for target in targets:
            version = target.version or "custom"
            installed = (target.plugins_dir / identifier).exists()
            plugin_state = "installed" if installed else "missing"
            api_state = "-"
            py_text = "-"
            if target.version:
                report = inspect_api_config(target.version)
                if not report.config_exists:
                    api_state = "no config"
                elif report.api_enabled:
                    api_state = "enabled"
                else:
                    api_state = "disabled"
                if report.interpreter_path is None:
                    py_text = "unset"
                elif report.interpreter_exists:
                    py_text = str(report.interpreter_path)
                else:
                    py_text = f"MISSING ({report.interpreter_path})"
                for line in api_report_lines(report):
                    if line.startswith("warning:"):
                        warnings.append(line.removeprefix("warning:").strip())
            rows.append((version, plugin_state, api_state, py_text, str(target.plugins_dir)))
        ui.blank()
        ui.table(
            ["KiCad", "Plugin", "IPC API", "Python Interpreter", "Plugins Folder"],
            rows,
            col_colors={
                0: Fore.YELLOW + Style.BRIGHT,
                1: Fore.GREEN,
                2: Fore.CYAN,
                4: Style.DIM,
            },
        )
        for warn in warnings:
            ui.step_warn("Warning:", warn)
        ui.blank()
        return 0

    if not targets:
        print("No KiCad plugin targets discovered.")
        return 0
    for target in targets:
        version = target.version or "custom"
        installed = (target.plugins_dir / identifier).exists()
        print(f"{version}: {target.plugins_dir} installed={str(installed).lower()}")
        if target.version:
            for line in api_report_lines(inspect_api_config(target.version)):
                print(line)
    return 0


def _cmd_install(args: argparse.Namespace) -> int:
    t0 = time.monotonic()
    ui = CruncherUI.from_args(args)
    plugin_name = str(getattr(args, "plugin_name", DEFAULT_PLUGIN_NAME))
    dry_run = bool(getattr(args, "dry_run", False))
    rich = _use_rich_ui(ui)
    try:
        identifier = plugin_identifier(plugin_package_root(plugin_name))
        if rich:
            ui.header(
                "KiCad Plugin Install",
                plugin_name,
                rows=[
                    ("Identifier", identifier),
                    ("Mode", "dry-run" if dry_run else "install"),
                    ("IPC API", "enabled (default)" if _setup_api_requested(args) else "skipped"),
                ],
            )
        results = install_plugin(
            plugin_name,
            plugins_dir=getattr(args, "plugins_dir", None),
            kicad_version=getattr(args, "kicad_version", None),
            dry_run=dry_run,
            create_default=bool(getattr(args, "create_default", False)),
        )
    except FileNotFoundError as exc:
        if bool(getattr(args, "best_effort", False)):
            if rich:
                ui.step_warn("Skipping KiCad plugin install:", str(exc))
            else:
                print(f"Skipping KiCad plugin install: {exc}")
            return 0
        ui.step_err("Plugin install failed:", str(exc))
        return 1

    if rich:
        ui.section("Plugin Files", f"{len(results)} target(s)")
        for res in results:
            ver_tag = f"KiCad {res.version}" if res.version else "Custom target"
            ui.step_ok(
                ver_tag,
                "would install" if dry_run else "installed",
                target=str(res.target_dir),
            )
        has_warnings = _configure_api_for_results_rich(
            ui, args, [result.version for result in results]
        )
        ui.summary_banner(
            "KiCad Plugin Install",
            "dry-run complete" if dry_run else "ready",
            elapsed_s=time.monotonic() - t0,
            ok=not has_warnings,
            kv_rows=[
                ("Validate", "Preferences > PCB Editor > Action Plugins"),
                ("Toolbar", "Restart KiCad and look for the phosphor blue monkey icon"),
            ],
        )
        ui.blank()
        return 0

    verb = "Would install" if dry_run else "Installed"
    for line in result_lines(results, verb=verb):
        print(line)
    for line in ipc_plugin_note_lines(results):
        print(line)
    _configure_api_for_results(args, [result.version for result in results])
    return 0


def _cmd_uninstall(args: argparse.Namespace) -> int:
    t0 = time.monotonic()
    ui = CruncherUI.from_args(args)
    plugin_name = str(getattr(args, "plugin_name", DEFAULT_PLUGIN_NAME))
    dry_run = bool(getattr(args, "dry_run", False))
    results = uninstall_plugin(
        plugin_name,
        plugins_dir=getattr(args, "plugins_dir", None),
        kicad_version=getattr(args, "kicad_version", None),
        dry_run=dry_run,
    )
    if _use_rich_ui(ui):
        ui.header(
            "KiCad Plugin Uninstall",
            plugin_name,
            rows=[("Mode", "dry-run" if dry_run else "uninstall")],
        )
        if not results:
            ui.step_warn("No KiCad plugin targets discovered.")
            return 0
        for res in results:
            ver_tag = f"KiCad {res.version}" if res.version else "Custom target"
            ui.step_ok(
                ver_tag,
                "would remove" if dry_run else "removed",
                target=str(res.target_dir),
            )
        ui.summary_banner(
            "KiCad Plugin Uninstall",
            "dry-run complete" if dry_run else "complete",
            elapsed_s=time.monotonic() - t0,
        )
        ui.blank()
        return 0

    verb = "Would uninstall" if dry_run else "Uninstalled"
    for line in result_lines(results, verb=verb):
        print(line)
    return 0


def _configure_api_for_results_rich(
    ui: CruncherUI,
    args: argparse.Namespace,
    versions: list[str | None],
) -> bool:
    setup_api = _setup_api_requested(args)
    python_interpreter = getattr(args, "python_interpreter", None)
    unique_versions = _unique_versions(versions)
    if not unique_versions or (not setup_api and python_interpreter is None):
        return False
    dry_run = bool(getattr(args, "dry_run", False))
    has_warnings = False
    ui.section("KiCad IPC API Config")
    for version in unique_versions:
        report = inspect_api_config(version)
        changes = configure_api(
            version,
            enable_api=setup_api,
            python_interpreter=_selected_python_interpreter(
                version,
                setup_api=setup_api,
                explicit=python_interpreter,
                current=report.interpreter_path,
            ),
            dry_run=dry_run,
        )
        after = inspect_api_config(version)
        for change in changes:
            prefix = "Would update" if dry_run else "Updated"
            ui.step_info(f"KiCad {version}", f"{prefix}: {change}")
        if after.api_enabled and after.interpreter_exists:
            ui.step_ok(
                f"KiCad {version}",
                "IPC API enabled",
                target=str(after.interpreter_path),
            )
        else:
            has_warnings = True
            for line in api_report_lines(after):
                if line.startswith("warning:"):
                    ui.step_warn(f"KiCad {version}", line.removeprefix("warning:").strip())
                else:
                    ui.step_info(f"KiCad {version}", line)
        for note in version_note_lines(version):
            has_warnings = True
            ui.step_warn(f"KiCad {version}", note.removeprefix("warning:").strip())
    return has_warnings


def _configure_api_for_results(args: argparse.Namespace, versions: list[str | None]) -> None:
    setup_api = _setup_api_requested(args)
    python_interpreter = getattr(args, "python_interpreter", None)
    if not setup_api and python_interpreter is None:
        return
    dry_run = bool(getattr(args, "dry_run", False))
    for version in _unique_versions(versions):
        report = inspect_api_config(version)
        changes = configure_api(
            version,
            enable_api=setup_api,
            python_interpreter=_selected_python_interpreter(
                version,
                setup_api=setup_api,
                explicit=python_interpreter,
                current=report.interpreter_path,
            ),
            dry_run=dry_run,
        )
        _print_config_changes(version, changes, dry_run=dry_run)
        for line in api_report_lines(inspect_api_config(version)):
            print(line)
        for line in version_note_lines(version):
            print(line)


def _setup_api_requested(args: argparse.Namespace) -> bool:
    return not bool(getattr(args, "skip_api_setup", False))


def _selected_python_interpreter(
    version: str,
    *,
    setup_api: bool,
    explicit: Path | None,
    current: Path | None,
) -> Path | None:
    if explicit is not None:
        return explicit
    if not setup_api:
        return None
    return find_default_python_interpreter(version, current=current)


def _print_config_changes(version: str, changes: list[str], *, dry_run: bool) -> None:
    for change in changes:
        action = "Would update" if dry_run else "Updated"
        print(f"{action} KiCad {version} config: {change}")
    if dry_run and changes:
        print(f"Current KiCad {version} config remains unchanged in dry-run.")


def _unique_versions(versions: list[str | None]) -> list[str]:
    unique: list[str] = []
    seen: set[str] = set()
    for version in versions:
        if version is None or version in seen:
            continue
        seen.add(version)
        unique.append(version)
    return unique


def _path_arg(value: str) -> Path:
    return Path(value).expanduser()


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    """Register the plugin command parser."""
    parser = subparsers.add_parser(
        "plugin",
        help="Install and inspect KiCad IPC plugins",
        description=(
            "Install, inspect, or remove the KiCad IPC toolbar plugin "
            "and configure KiCad IPC API settings."
        ),
    )
    plugin_subparsers = parser.add_subparsers(dest="plugin_action", metavar="<plugin-action>")

    list_parser = plugin_subparsers.add_parser(
        "list-targets",
        help="List KiCad plugin targets",
        description=(
            "List discovered KiCad user plugin directories across installed KiCad versions."
        ),
    )
    _add_target_arguments(list_parser)
    list_parser.add_argument(
        "--create-default",
        action="store_true",
        help="Include the default KiCad plugin directory even if it does not exist yet",
    )
    list_parser.set_defaults(handler=cmd_plugin)

    status_parser = plugin_subparsers.add_parser(
        "status",
        help="Report plugin install status",
        description=(
            "Report installed plugin status, configured runtime, "
            "and KiCad IPC API settings for each target."
        ),
    )
    _add_plugin_name_argument(status_parser)
    _add_target_arguments(status_parser)
    status_parser.set_defaults(handler=cmd_plugin)

    install_parser = plugin_subparsers.add_parser(
        "install",
        help="Install a KiCad IPC plugin",
        description=(
            "Install the KiCad IPC toolbar plugin, write its launcher config, "
            "and enable the KiCad IPC API."
        ),
    )
    _add_plugin_name_argument(install_parser)
    _add_target_arguments(install_parser)
    install_parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Preview install targets and file actions without writing to disk",
    )
    install_parser.add_argument(
        "--create-default",
        action="store_true",
        help="Create the default KiCad plugin directory if none exists yet",
    )
    install_parser.add_argument(
        "--best-effort",
        action="store_true",
        help="Continue installing to remaining targets if one target fails",
    )
    install_parser.add_argument(
        "--enable-api",
        action="store_true",
        default=True,
        help="Enable KiCad IPC API and configure Python interpreter (default)",
    )
    install_parser.add_argument(
        "--skip-api-setup",
        action="store_true",
        help="Skip updating KiCad IPC API settings in kicad_common.json",
    )
    install_parser.add_argument(
        "--python-interpreter",
        type=_path_arg,
        help="Explicit Python interpreter path to record for KiCad IPC API execution",
    )
    install_parser.set_defaults(handler=cmd_plugin)

    uninstall_parser = plugin_subparsers.add_parser(
        "uninstall",
        help="Remove a KiCad IPC plugin",
        description=(
            "Remove the installed KiCad IPC plugin from discovered or selected plugin directories."
        ),
    )
    _add_plugin_name_argument(uninstall_parser)
    _add_target_arguments(uninstall_parser)
    uninstall_parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Preview plugin files that would be removed without deleting them",
    )
    uninstall_parser.set_defaults(handler=cmd_plugin)

    parser.set_defaults(handler=cmd_plugin, plugin_parser=parser)
    return parser


def _add_plugin_name_argument(parser: argparse.ArgumentParser) -> None:
    parser.add_argument(
        "plugin_name",
        nargs="?",
        default=DEFAULT_PLUGIN_NAME,
        choices=available_plugin_names(),
        help="Built-in plugin package name",
    )


def _add_target_arguments(parser: argparse.ArgumentParser) -> None:
    parser.add_argument(
        "--plugins-dir",
        type=_path_arg,
        help="Override the target KiCad plugins directory directly",
    )
    parser.add_argument(
        "--kicad-version",
        help="Target a specific KiCad major.minor version (e.g. 10.0, 10.99, 11.0)",
    )
