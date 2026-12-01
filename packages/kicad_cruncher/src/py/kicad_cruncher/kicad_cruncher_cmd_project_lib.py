"""Metadata-preserving project-local library extraction command."""

from __future__ import annotations

import argparse
import logging

from pathlib import Path

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_cmd_megamaid import (
    _add_common_library_args,
    _add_model_validation_args,
    _resolve_input_project,
    _run_library_extraction,
)
from kicad_cruncher.kicad_cruncher_common import resolve_output_dir
from kicad_cruncher.kicad_cruncher_pcb_embed_models import (
    EmbedModelsOptions,
    _render_result_ui,
    embed_models_in_file,
)

log = logging.getLogger(__name__)


def cmd_project_lib(args: argparse.Namespace) -> int:
    """Extract a metadata-preserving project-local library bundle."""
    from kicad_cruncher.kicad_cruncher_live_ipc import (
        LiveIpcError,
        SafeReloadTransaction,
        connect_live_kicad,
        live_pcb_read_context,
        open_live_board,
    )

    if bool(args.relink_sources) and bool(args.no_update_library_tables):
        log.error(
            "--relink-sources requires project library table updates; remove "
            "--no-update-library-tables or use --relink-dry-run"
        )
        return 2
    if bool(args.repair_cache_links) and not (
        bool(args.relink_sources) or bool(args.relink_dry_run)
    ):
        log.error("--repair-cache-links requires --relink-dry-run or --relink-sources")
        return 2

    use_live = bool(getattr(args, "live", False))
    use_reload = bool(getattr(args, "reload", False))
    if not use_live and any(
        getattr(args, opt, None) for opt in ("ipc_socket", "ipc_timeout", "reload", "reload_kicad_cli")
    ):
        CruncherUI.from_args(args).step_err(
            "project-lib:", "--ipc-socket, --ipc-timeout, and reload options require --live"
        )
        return 1

    if use_live and use_reload and bool(args.relink_sources):
        ui = CruncherUI.from_args(args)
        try:
            expected = Path(args.file).resolve() if getattr(args, "file", None) else None
            with connect_live_kicad(
                socket_path=getattr(args, "ipc_socket", None),
                timeout_ms=getattr(args, "ipc_timeout", None),
                client_name="kcr-project-lib",
            ) as session:
                snapshot = open_live_board(
                    session,
                    expected_target=expected,
                    socket_path=getattr(args, "ipc_socket", None),
                )
                target_project = snapshot.project_path or snapshot.board_path
                args.file = str(target_project)
                code = _run_project_lib_body(args)
                if code != 0:
                    return code
                revised_text = snapshot.board_path.read_text(encoding="utf-8")
                tx = SafeReloadTransaction(
                    snapshot,
                    tag="project-lib",
                    kicad_cli=getattr(args, "reload_kicad_cli", None),
                    timeout_ms=getattr(args, "ipc_timeout", None),
                )
                reload_res = tx.execute(revised_text)
                ui.step_ok("Reloaded open PCB after project-lib", str(reload_res.backup_path))
                return 0
        except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
            ui.step_err("project-lib live reload:", str(exc))
            return 1

    try:
        with live_pcb_read_context(args, client_name="kcr-project-lib", prefer_project=True):
            return _run_project_lib_body(args)
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        CruncherUI.from_args(args).step_err("project-lib live:", str(exc))
        return 1


def _run_project_lib_body(args: argparse.Namespace) -> int:
    exit_code = _run_library_extraction(
        args,
        command_label="Project library extraction",
        output_default="project-lib",
        default_output_dir="local-library",
        mode_value="project_local",
        dedupe_value="name",
        manifest_schema="kicad_cruncher.project_lib_manifest.a0",
        manifest_filename="project_lib_manifest.json",
        readme_title="KiCad Project Library Extraction",
        update_project_library_tables=not bool(args.no_update_library_tables),
        project_stem_library_dirs=True,
        symbol_library_dir=args.symbol_library_dir,
        footprint_library_dir=args.footprint_library_dir,
        symbol_library_name=args.symbol_library_name,
        footprint_library_name=args.footprint_library_name,
        footprint_dedupe_value="library_link",
        write_models=bool(args.include_models or args.all_embedded_models),
        extract_all_embedded_models=True,
        preserve_model_filenames=True,
        source_relink_mode=(
            "apply"
            if bool(args.relink_sources)
            else "dry_run"
            if bool(args.relink_dry_run)
            else "none"
        ),
        source_relink_repair_cache_links=bool(args.repair_cache_links),
    )
    if exit_code != 0 or not bool(getattr(args, "embed_board_models", False)):
        return exit_code

    project_path = _resolve_input_project(getattr(args, "file", None))
    if project_path is None:
        return 1
    out_dir = resolve_output_dir(
        getattr(args, "output", None),
        "project-lib",
        default_dir="local-library",
    )
    models_dir = out_dir / "models"
    search_dirs = (models_dir,) if models_dir.is_dir() else ()
    ui = CruncherUI.from_args(args)
    try:
        embed_result = embed_models_in_file(
            project_path,
            options=EmbedModelsOptions(
                dry_run=bool(args.relink_dry_run),
                search_dirs=search_dirs,
            ),
        )
    except Exception as exc:
        log.error("Embedding board STEP models failed: %s", exc)
        ui.step_err("embed-board-models:", str(exc))
        return 1
    _render_result_ui(embed_result, ui)
    return 0


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    """Register the metadata-preserving project-local library command parser."""
    parser = subparsers.add_parser(
        "project-lib",
        aliases=["project-library", "project-local-lib", "local-library"],
        help="extract metadata-preserving KiCad project-local libraries",
        description=(
            "Extract symbols, footprints, metadata, and embedded STEP models from a "
            "KiCad project into metadata-preserving project-local library artifacts."
        ),
    )
    _add_common_library_args(
        parser,
        output_default="project-lib",
        default_output_dir="local-library",
    )
    parser.add_argument(
        "--symbol-library-dir",
        help="symbol library folder under the output directory (default: .kicad_pro stem)",
    )
    parser.add_argument(
        "--footprint-library-dir",
        help=(
            "footprint .pretty folder under the output directory "
            "(default: <.kicad_pro stem>.pretty)"
        ),
    )
    parser.add_argument(
        "--symbol-library-name",
        help="symbol library nickname to add to sym-lib-table (default: symbol folder name)",
    )
    parser.add_argument(
        "--footprint-library-name",
        help="footprint library nickname to add to fp-lib-table (default: .pretty folder stem)",
    )
    parser.add_argument(
        "--include-models",
        action="store_true",
        help="write decoded embedded STEP/STP model files into models/",
    )
    parser.add_argument(
        "--embed-board-models",
        action="store_true",
        help=(
            "after extraction, embed resolved external STEP models natively into the "
            "project .kicad_pcb at deduplicated board scope (dry-run when --relink-dry-run is set)"
        ),
    )
    parser.add_argument(
        "--no-update-library-tables",
        action="store_true",
        help="extract artifacts without editing project sym-lib-table/fp-lib-table",
    )
    relink_group = parser.add_mutually_exclusive_group()
    relink_group.add_argument(
        "--relink-dry-run",
        action="store_true",
        help="write a source_relink.json plan without editing schematic or PCB files",
    )
    relink_group.add_argument(
        "--relink-sources",
        action="store_true",
        help="rewrite source schematic and PCB references to the generated local libraries",
    )
    parser.add_argument(
        "--repair-cache-links",
        action="store_true",
        help=(
            "with relink dry-run/apply, repair placed schematic lib_name aliases "
            "when exactly one embedded cache symbol matches by member name"
        ),
    )
    _add_model_validation_args(parser)
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(
        parser,
        include_reload=True,
        live_help="Read from the open KiCad project/PCB snapshot over IPC",
        reload_help="Reload the open KiCad PCB after --relink-sources completes",
    )
    parser.set_defaults(handler=cmd_project_lib)
    return parser
