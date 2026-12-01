"""JLCPCB manufacturing bundle command for kicad_cruncher."""

from __future__ import annotations

import argparse
import logging
import time
from collections.abc import Sequence
from pathlib import Path

from colorama import Fore, Style

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.bom_pnp_cli_common import (
    configured_output_root,
    load_optional_bom_pnp_config,
    project_parameters_from_design,
    warn_for_unknown_variants,
    write_config_template,
)
from kicad_cruncher.bom_pnp_model import (
    BOM_PNP_DEFAULT_CONFIG_NAME,
    PNP_POSITION_MODES,
    BomPnpConfig,
    GroupedBomLine,
    filter_bom_components,
    group_bom_components,
    normalize_bom_components,
    normalize_pnp_position_mode,
    ordered_bom_lines,
    select_variant_names,
)
from kicad_cruncher.kicad_cruncher_cmd_bom import (
    _bom_from_configured_source,
    _configured_bom_artifacts,
)
from kicad_cruncher.kicad_cruncher_cmd_pnp import (
    _configured_pnp_artifacts,
    _pnp_format_option_error,
)
from kicad_cruncher.kicad_cruncher_common import find_kicad_project_in_cwd
from kicad_cruncher.kicad_manufacturing_design import KiCadManufacturingDesign

log = logging.getLogger(__name__)


def _position_mode_arg(args: argparse.Namespace, config: BomPnpConfig) -> str:
    """Return the effective PnP position mode for JLC CPL output."""
    return normalize_pnp_position_mode(
        getattr(args, "position_mode", None) or config.pnp_position_mode
    )


def _fitted_grouped_bom_lines(
    raw_bom: list[dict], config: BomPnpConfig
) -> list[GroupedBomLine]:
    normalized = normalize_bom_components(raw_bom, aliases=config.field_aliases)
    filtered = filter_bom_components(normalized, include_dnp=False)
    grouped = group_bom_components(
        filtered,
        group_fields=config.bom_group_fields,
    )
    return ordered_bom_lines(grouped, dnp_placement=config.dnp_placement)


def _report_missing_jlcpcb_parts(
    ui: CruncherUI,
    fitted_lines: Sequence[GroupedBomLine],
    *,
    variant_label: str,
    show_variant_prefix: bool,
) -> tuple[int, int]:
    """Print the JLCPCB Part # completeness status and missing-parts table to stderr."""
    missing = [
        line
        for line in fitted_lines
        if not line.fields.get("jlcpcb_part_number", "").strip()
    ]
    prefix = f" ({variant_label})" if show_variant_prefix else ""
    if not missing:
        ui.step_ok(
            f"JLCPCB Part #{prefix}:",
            f"all {len(fitted_lines)} fitted BOM line(s) populated",
        )
        return 0, 0

    missing_parts = sum(line.quantity for line in missing)
    ui.blank()
    ui.step_warn(
        f"Missing JLCPCB Part #{prefix}:",
        f"{len(missing)} BOM line(s) ({missing_parts} fitted part(s))",
    )
    rows: list[tuple[str, str, str, str, str, str]] = []
    for line in missing:
        fields = line.fields
        rows.append(
            (
                str(line.quantity),
                ", ".join(line.designators),
                fields.get("value", "") or fields.get("description", "") or "-",
                fields.get("footprint", "") or "-",
                fields.get("manufacturer_part_number", "") or "-",
                fields.get("manufacturer", "") or "-",
            )
        )
    ui.table(
        ("QTY", "DESIGNATORS", "VALUE", "FOOTPRINT", "MPN", "MFG"),
        rows,
        right_align=(0,),
        col_colors={
            0: f"{Fore.YELLOW}{Style.BRIGHT}",
            1: Fore.CYAN,
            4: Fore.YELLOW,
        },
        max_widths={1: 32, 2: 24, 3: 24, 4: 28, 5: 22},
    )
    return len(missing), missing_parts


def cmd_jlc(args: argparse.Namespace) -> int:
    """Generate JLCPCB BOM and CPL files from one project input."""
    from kicad_cruncher.kicad_cruncher_live_ipc import LiveIpcError, live_pcb_read_context

    ui = CruncherUI.from_args(args)
    try:
        with live_pcb_read_context(args, client_name="kcr-jlc", prefer_project=True):
            return _cmd_jlc_body(args, ui)
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        log.error(str(exc))
        ui.step_err("JLC live error:", str(exc))
        return 1


def _cmd_jlc_body(args: argparse.Namespace, ui: CruncherUI) -> int:
    started = time.perf_counter()

    write_config = getattr(args, "write_config", None)
    if write_config is not None:
        config_path = write_config_template(write_config)
        log.info("Wrote BOM/PnP config template: %s", config_path)
        ui.step_ok("Wrote BOM/PnP config template", target=str(config_path))
        if not getattr(args, "file", None):
            return 0

    raw_file = getattr(args, "file", None)
    input_file = _resolve_input_file(raw_file, ui=ui)
    if input_file is None:
        return 1

    config, config_path = load_optional_bom_pnp_config(getattr(args, "config", None))
    units = getattr(args, "units", None) or config.pnp_units
    position_mode = _position_mode_arg(args, config)
    option_error = _pnp_format_option_error("jlc-cpl-xlsx", units)
    if option_error:
        log.error(option_error)
        ui.step_err("Option error:", option_error)
        return 1

    output_root = configured_output_root(args.output)
    header_rows: list[tuple[str, str]] = []
    if raw_file:
        header_rows.append(("Input", str(input_file)))
    header_rows.append(("Output", str(output_root)))
    if config_path is not None:
        header_rows.append(("Config", str(config_path)))
    ui.header(
        "JLCPCB Bundle",
        input_file.name,
        rows=header_rows,
        auto_detected=input_file.name if not raw_file else None,
    )

    t_load = time.perf_counter()
    with ui.spinner(f"Loading project {input_file.name}..."):
        design = KiCadManufacturingDesign.from_file(input_file)
    available_variants = design.get_variants()
    if available_variants:
        log.info("Available variants: %s", ", ".join(available_variants))
    else:
        log.info("No variants defined in project")
    variant_detail = (
        f"{len(available_variants)} variant(s): {', '.join(available_variants)}"
        if available_variants
        else "no variants defined"
    )
    ui.step_ok("Loaded project", variant_detail, elapsed_s=time.perf_counter() - t_load)

    variants_to_process = select_variant_names(
        available_variants,
        config,
        cli_variant=getattr(args, "variant", None),
        cli_all_variants=getattr(args, "all_variants", False),
    )
    warn_for_unknown_variants(log, variants_to_process, available_variants)

    project_parameters = project_parameters_from_design(design)
    exclude_no_bom = (
        getattr(args, "exclude_no_bom", False) or config.pnp_exclude_no_bom
    )

    files_written = 0
    total_missing_lines = 0
    total_missing_parts = 0
    multi_variant = len(variants_to_process) > 1
    for variant in variants_to_process:
        variant_label = variant or "base"
        ui.section("Variant", variant_label)
        t_var = time.perf_counter()
        with ui.spinner(f"Generating BOM and CPL ({variant_label})..."):
            bom = _bom_from_configured_source(design, config, variant=variant)
            pnp = design.to_pnp(
                variant=variant,
                units=units,
                position_mode=position_mode,
                exclude_no_bom=exclude_no_bom,
            )
            bom_files = _configured_bom_artifacts(
                output_root,
                bom,
                config=config,
                source=input_file,
                variant=variant,
                project_parameters=project_parameters,
                output_kinds=("jlc-xlsx",),
                command="jlc",
            )
            pnp_files = _configured_pnp_artifacts(
                output_root,
                pnp,
                config=config,
                source=input_file,
                variant=variant,
                units=units,
                position_mode=position_mode,
                project_parameters=project_parameters,
                output_kinds=("jlc-cpl-xlsx",),
                command="jlc",
            )
        var_s = time.perf_counter() - t_var
        for path in bom_files:
            ui.step_ok("JLC BOM", target=path.name, elapsed_s=var_s)
        for path in pnp_files:
            ui.step_ok("JLC CPL", target=path.name)
        written = [*bom_files, *pnp_files]
        files_written += len(written)
        log.info(
            "JLC (%s): %s",
            variant_label,
            ", ".join(path.name for path in written),
        )
        fitted_lines = _fitted_grouped_bom_lines(bom, config)
        miss_lines, miss_parts = _report_missing_jlcpcb_parts(
            ui,
            fitted_lines,
            variant_label=variant_label,
            show_variant_prefix=multi_variant,
        )
        total_missing_lines += miss_lines
        total_missing_parts += miss_parts

    log.info("Generated %s JLC file(s) in %s", files_written, output_root)
    summary_rows: list[tuple[str, str]] = [
        ("Output", str(output_root)),
        ("Files", f"{files_written} JLC file(s) written"),
    ]
    if total_missing_lines:
        summary_rows.append(
            (
                "Missing LCSC",
                f"{total_missing_lines} BOM line(s) ({total_missing_parts} fitted part(s))",
            )
        )
    ui.summary_banner(
        "JLCPCB Bundle",
        "complete" if total_missing_lines == 0 else "complete (missing LCSC)",
        elapsed_s=time.perf_counter() - started,
        ok=(total_missing_lines == 0),
        kv_rows=summary_rows,
    )
    return 0


def _resolve_input_file(
    file_arg: str | None, *, ui: CruncherUI | None = None
) -> Path | None:
    """Resolve an explicit or auto-detected project input."""
    if file_arg:
        input_file = Path(file_arg).resolve()
        if not input_file.exists():
            log.error("File not found: %s", input_file)
            if ui is not None:
                ui.step_err("File not found:", str(input_file))
            return None
    else:
        input_file = find_kicad_project_in_cwd()
        if input_file is None:
            pcbs = sorted(path for path in Path.cwd().glob("*.kicad_pcb") if path.is_file())
            input_file = pcbs[0] if len(pcbs) == 1 else None
        if input_file is None:
            log.error(
                "No file specified and no single .kicad_pro/.kicad_pcb found "
                "in current directory"
            )
            log.info("Usage: kicad-cruncher jlc [project.kicad_pro | board.kicad_pcb]")
            if ui is not None:
                ui.step_err(
                    "No file specified and no single .kicad_pro/.kicad_pcb "
                    "found in current directory"
                )
                ui.step_info("Usage:", "kicad-cruncher jlc [project.kicad_pro | board.kicad_pcb]")
            return None
        log.info("Auto-detected KiCad input: %s", input_file.name)

    if input_file.suffix.lower() not in {".kicad_pro", ".kicad_pcb"}:
        log.error("JLC output requires a .kicad_pro or .kicad_pcb file, got: %s", input_file.suffix)
        if ui is not None:
            ui.step_err(
                f"JLC output requires a .kicad_pro or .kicad_pcb file, got: {input_file.suffix}"
            )
        return None
    return input_file


def register_parser(subparsers: argparse._SubParsersAction) -> argparse.ArgumentParser:
    """Register the jlc subcommand."""
    parser = subparsers.add_parser(
        "jlc",
        help="generate JLCPCB BOM and CPL outputs from a KiCad project/PCB",
        description="Generate a JLCPCB BOM XLSX and CPL XLSX from one KiCad "
        ".kicad_pro or .kicad_pcb file. "
        "The command reuses the BOM/PnP config for aliases, sorting, variants, "
        "BOM group_fields, PnP output_fields, and output naming.",
        epilog="Examples:\n"
        "  kicad-cruncher jlc project.kicad_pro\n"
        "  kicad-cruncher jlc project.kicad_pro --variant B4\n"
        "  kicad-cruncher jlc project.kicad_pro --all-variants\n"
        "  kicad-cruncher jlc project.kicad_pro --position-mode component-center\n"
        "  kicad-cruncher jlc project.kicad_pro --config bom.config\n"
        "  kicad-cruncher jlc --write-config bom.config",
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "file",
        nargs="?",
        help="KiCad .kicad_pro or .kicad_pcb file (optional if one .kicad_pro in CWD)",
    )
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        help="output root directory (default: ./output)",
    )
    parser.add_argument(
        "--config",
        type=Path,
        help="BOM/PnP JSON/JSONC config (default: ./bom.config if present)",
    )
    parser.add_argument(
        "--write-config",
        nargs="?",
        const=Path(BOM_PNP_DEFAULT_CONFIG_NAME),
        type=Path,
        metavar="PATH",
        help="write a documented JSONC BOM/PnP config template",
    )
    parser.add_argument("--variant", type=str, help="filter by specific variant name")
    parser.add_argument(
        "--all-variants",
        action="store_true",
        help="generate outputs for all variants plus base",
    )
    parser.add_argument(
        "--units",
        choices=["mm", "mils"],
        default=None,
        help="coordinate units (JLC CPL requires mm)",
    )
    parser.add_argument(
        "--position-mode",
        choices=list(PNP_POSITION_MODES),
        default=None,
        help="placement position mode (default: config value or component-center)",
    )
    parser.add_argument(
        "--exclude-no-bom",
        action="store_true",
        help="exclude placement-eligible parts that are not BOM-eligible from CPL generation",
    )
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(parser, live_help="Read the open KiCad PCB snapshot over IPC for JLCPCB BOM/CPL")
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=argparse.SUPPRESS,
        help="disable ANSI colors and animated spinners",
    )
    parser.set_defaults(handler=cmd_jlc)
    return parser
