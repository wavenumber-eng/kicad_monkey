"""pcb-layer-step command for kicad_cruncher."""

from __future__ import annotations

import argparse
import logging
import time
from pathlib import Path

from kicad_cruncher._cruncher_console import CruncherUI, format_size
from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import (
    _resolve_project_pcb as _resolve_project_pcb_from_svg,
)
from kicad_cruncher.kicad_cruncher_common import resolve_output_dir
from kicad_cruncher.kicad_cruncher_pcb_layer_step import (
    PCB_LAYER_STEP_CONFIG_FILENAME,
    PcbLayerStepConfig,
    PcbLayerStepOptions,
    export_pcb_layer_step,
    layer_step_output_name,
    load_pcb_layer_step_config,
    resolve_pcb_layer_selector,
    write_default_pcb_layer_step_config,
)
from kicad_cruncher.output_path_templates import (
    OutputPathTemplateError,
    resolve_output_relative_path,
)

log = logging.getLogger(__name__)


def cmd_pcb_layer_step(args: argparse.Namespace) -> int:
    """Generate a STEP alignment model for one selected PCB layer."""
    ui = CruncherUI.from_args(args)
    if bool(getattr(args, "init_config", False)):
        return _cmd_init_pcb_layer_step_config(args, ui=ui)

    started = time.perf_counter()
    raw_file = getattr(args, "file", None)
    input_files = _resolve_input_files(raw_file)
    if not input_files:
        return 1

    output_dir = resolve_output_dir(args.output, "pcb-layer-step")
    raw_config = getattr(args, "config", None)
    if raw_config:
        config_display = str(Path(raw_config).resolve())
    elif len(input_files) == 1:
        config_display = str(_auto_config_path_for_input(input_files[0]))
    else:
        config_display = f"{PCB_LAYER_STEP_CONFIG_FILENAME} beside each input"

    auto_detected: str | None = None
    if not raw_file:
        auto_detected = (
            input_files[0].name if len(input_files) == 1 else f"{len(input_files)} input file(s)"
        )
    subject = input_files[0].name if len(input_files) == 1 else f"{len(input_files)} input(s)"
    header_rows: list[tuple[str, str]] = []
    if not auto_detected:
        header_rows.append(
            (
                "Input" if len(input_files) == 1 else "Inputs",
                str(input_files[0]) if len(input_files) == 1 else f"{len(input_files)} file(s)",
            )
        )
    header_rows.extend([("Output", str(output_dir)), ("Config", config_display)])
    ui.header("PCB Layer STEP", subject, rows=header_rows, auto_detected=auto_detected)

    try:
        config_by_input, created_configs = resolve_pcb_layer_step_configs(args, input_files)
    except ValueError as exc:
        log.error(str(exc))
        ui.step_err("Configuration error:", str(exc))
        return 1

    if created_configs:
        for config_path in created_configs:
            log.info("Created pcb-layer-step config template: %s", config_path)
            ui.step_info("Created config template:", str(config_path))
        log.info("pcb-layer-step config template created and defaulted for this invocation.")

    step_count = 0
    total_bytes = 0
    for input_file in input_files:
        generated = _generate_layer_steps_for_input(
            input_file=input_file,
            config=config_by_input[input_file.resolve()],
            output_dir=output_dir,
            args=args,
            ui=ui,
        )
        if generated is None:
            return 1
        count_i, bytes_i = generated
        step_count += count_i
        total_bytes += bytes_i

    log.info("Generated %d PCB layer STEP artifact file(s) in %s", step_count * 2, output_dir)
    ui.summary_banner(
        "PCB Layer STEP",
        "complete",
        elapsed_s=time.perf_counter() - started,
        ok=True,
        kv_rows=(
            ("Output", str(output_dir)),
            ("Files", f"{step_count} STEP + {step_count} manifest ({format_size(total_bytes)})"),
        ),
    )
    return 0


def _generate_layer_steps_for_input(
    *,
    input_file: Path,
    config: PcbLayerStepConfig,
    output_dir: Path,
    args: argparse.Namespace,
    ui: CruncherUI | None = None,
) -> tuple[int, int] | None:
    t_load = time.perf_counter()
    try:
        if ui is not None:
            with ui.spinner(f"Loading PCB input {input_file.name}..."):
                pcb, pcb_path = _load_kicad_pcb(
                    input_file, getattr(args, "pcbdoc", None) or config.pcbdoc
                )
        else:
            pcb, pcb_path = _load_kicad_pcb(
                input_file, getattr(args, "pcbdoc", None) or config.pcbdoc
            )
    except Exception as exc:
        log.error("Failed loading PCB input %s: %s", input_file.name, exc)
        if ui is not None:
            ui.step_err(f"Failed loading {input_file.name}:", str(exc))
        return None

    if ui is not None:
        ui.step_ok(
            "Loaded",
            f"{input_file.name} (1 board(s))",
            elapsed_s=time.perf_counter() - t_load,
        )

    board_key = pcb_path.stem
    step_count = 0
    total_bytes = 0
    for output_config in _iter_output_configs(config):
        try:
            options = _options_from_config_and_args(output_config, args)
            output_path = _output_path_for_config(output_dir, board_key, output_config, options)
        except (OutputPathTemplateError, ValueError) as exc:
            log.error(str(exc))
            if ui is not None:
                ui.step_err("Output configuration error:", str(exc))
            return None
        log.info(
            "Generating PCB layer STEP request for %s (%s) -> %s",
            board_key,
            options.layer,
            output_path.name,
        )
        t_step = time.perf_counter()
        try:
            if ui is not None:
                with ui.spinner(f"Generating {options.layer} STEP -> {output_path.name}..."):
                    result = export_pcb_layer_step(
                        pcb,
                        output_path,
                        options=options,
                        board_name=board_key,
                        source_input=str(pcb_path),
                    )
            else:
                result = export_pcb_layer_step(
                    pcb,
                    output_path,
                    options=options,
                    board_name=board_key,
                    source_input=str(pcb_path),
                )
        except Exception as exc:
            log.error(
                "Failed generating PCB layer STEP for %s (%s): %s", board_key, options.layer, exc
            )
            if ui is not None:
                ui.step_err(f"Failed generating {board_key} ({options.layer}):", str(exc))
            return None
        elapsed_s = time.perf_counter() - t_step
        size_bytes = result.output_path.stat().st_size if result.output_path.exists() else 0
        body_count = getattr(result, "body_count", 0) or (
            getattr(result, "copper_body_count", 0) + getattr(result, "outline_body_count", 0)
        )
        if ui is not None:
            ui.step_ok(
                f"{options.layer:<10}",
                f"{body_count:>2} bodies  {format_size(size_bytes):>8}",
                target=result.output_path.name,
                elapsed_s=elapsed_s,
            )
        step_count += 1
        total_bytes += size_bytes
        log.info(
            "PCB layer STEP (%s %s): %s, %s",
            board_key,
            options.layer,
            result.output_path.name,
            result.manifest_path.name,
        )
    return step_count, total_bytes


def _cmd_init_pcb_layer_step_config(
    args: argparse.Namespace,
    *,
    ui: CruncherUI | None = None,
) -> int:
    paths = _init_config_paths(args)
    if not paths:
        return 1
    for config_path in paths:
        if config_path.exists() and not bool(getattr(args, "force_config", False)):
            log.info("pcb-layer-step config already exists: %s", config_path)
            if ui is not None:
                ui.step_info("Config already exists:", str(config_path))
            continue
        write_default_pcb_layer_step_config(config_path)
        log.info("Wrote pcb-layer-step config template: %s", config_path)
        if ui is not None:
            ui.step_ok("Wrote config template", target=str(config_path))
    return 0


def _init_config_paths(args: argparse.Namespace) -> list[Path]:
    if getattr(args, "config", None):
        return [Path(args.config).resolve()]
    if getattr(args, "file", None):
        input_files = _resolve_input_files(args.file)
        if not input_files:
            return []
        return sorted({path.parent / PCB_LAYER_STEP_CONFIG_FILENAME for path in input_files})
    return [Path.cwd() / PCB_LAYER_STEP_CONFIG_FILENAME]


def resolve_pcb_layer_step_configs(
    args: argparse.Namespace,
    input_files: list[Path],
) -> tuple[dict[Path, PcbLayerStepConfig], list[Path]]:
    """Resolve one effective pcb-layer-step config per input file."""
    resolved_input_files = [path.resolve() for path in input_files]
    created_paths: list[Path] = []
    config_by_input: dict[Path, PcbLayerStepConfig] = {}
    config_cache: dict[Path, PcbLayerStepConfig] = {}

    if getattr(args, "config", None):
        explicit_config_path = Path(args.config).resolve()
        if not explicit_config_path.exists():
            write_default_pcb_layer_step_config(explicit_config_path)
            created_paths.append(explicit_config_path)
        loaded_config = load_pcb_layer_step_config(explicit_config_path)
        for input_file in resolved_input_files:
            config_by_input[input_file] = loaded_config
        return config_by_input, created_paths

    for input_file in resolved_input_files:
        auto_config_path = _auto_config_path_for_input(input_file)
        if not auto_config_path.exists():
            write_default_pcb_layer_step_config(auto_config_path)
            created_paths.append(auto_config_path)

    for input_file in resolved_input_files:
        auto_config_path = _auto_config_path_for_input(input_file)
        loaded = config_cache.get(auto_config_path)
        if loaded is None:
            loaded = load_pcb_layer_step_config(auto_config_path)
            config_cache[auto_config_path] = loaded
        config_by_input[input_file] = loaded

    return config_by_input, sorted(set(created_paths))


def _auto_config_path_for_input(input_file: Path) -> Path:
    return input_file.parent / PCB_LAYER_STEP_CONFIG_FILENAME


def _iter_output_configs(config: PcbLayerStepConfig) -> tuple[PcbLayerStepConfig, ...]:
    return config.outputs or (config,)


def _output_path_for_config(
    output_dir: Path,
    board_key: str,
    output_config: PcbLayerStepConfig,
    options: PcbLayerStepOptions,
) -> Path:
    if not output_config.output_step:
        return output_dir / layer_step_output_name(board_key, options.layer)
    relative = resolve_output_relative_path(
        output_config.output_step,
        {},
        tokens={
            "board": board_key,
            "Board": board_key,
            "layer": _layer_token_for_template(options.layer).lower(),
            "Layer": _layer_token_for_template(options.layer),
            "output": output_config.name or "",
            "Output": output_config.name or "",
        },
        missing="empty",
    )
    return output_dir.joinpath(*relative.parts)


def _options_from_config_and_args(
    config: PcbLayerStepConfig,
    args: argparse.Namespace,
) -> PcbLayerStepOptions:
    layer = resolve_pcb_layer_selector(getattr(args, "layer", None) or config.layer)
    drill_hole_color = _str_arg_or_config(args, "drill_hole_color", config.drill_hole_color)
    return PcbLayerStepOptions(
        layer=layer,
        thickness_mm=_float_arg_or_config(args, "thickness_mm", config.thickness_mm),
        z_mm=_float_arg_or_config(args, "z_mm", config.z_mm),
        copper_color=_str_arg_or_config(args, "copper_color", config.copper_color),
        outline_width_mm=_float_arg_or_config(
            args,
            "outline_width_mm",
            config.outline_width_mm,
        ),
        outline_color=_str_arg_or_config(args, "outline_color", config.outline_color),
        board_cutout_color=_str_arg_or_config(
            args,
            "board_cutout_color",
            config.board_cutout_color,
        ),
        include_copper=False
        if bool(getattr(args, "outline_only", False))
        else config.include_copper,
        include_board_outline=False
        if bool(getattr(args, "no_board_outline", False))
        else config.include_board_outline,
        include_board_cutouts=False
        if bool(getattr(args, "no_board_cutouts", False))
        else config.include_board_cutouts,
        include_poured_polygons=False
        if bool(getattr(args, "exclude_poured_polygons", False))
        else config.include_poured_polygons,
        cut_holes=False if bool(getattr(args, "no_hole_cuts", False)) else config.cut_holes,
        drill_hole_mode="none"
        if bool(getattr(args, "no_hole_cuts", False))
        else _str_arg_or_config(args, "drill_hole_mode", config.drill_hole_mode),
        max_boolean_drill_cuts=_int_arg_or_config(
            args,
            "max_boolean_drill_cuts",
            config.max_boolean_drill_cuts,
        ),
        drill_hole_color=drill_hole_color,
        drill_plated_hole_color=_drill_plating_color_arg_or_config(
            args=args,
            name="drill_plated_hole_color",
            config_value=config.drill_plated_hole_color,
            drill_hole_color=drill_hole_color,
        ),
        drill_non_plated_hole_color=_drill_plating_color_arg_or_config(
            args=args,
            name="drill_non_plated_hole_color",
            config_value=config.drill_non_plated_hole_color,
            drill_hole_color=drill_hole_color,
        ),
        drill_overlay_thickness_mm=_float_arg_or_config(
            args,
            "drill_overlay_thickness_mm",
            config.drill_overlay_thickness_mm,
        ),
        drill_minimum_diameter_mm=_float_arg_or_config(
            args,
            "drill_minimum_diameter_mm",
            config.drill_minimum_diameter_mm,
        ),
        drill_hole_shape=_str_arg_or_config(
            args,
            "drill_hole_shape",
            config.drill_hole_shape,
        ),
        drill_ring_width_mm=_float_arg_or_config(
            args,
            "drill_ring_width_mm",
            config.drill_ring_width_mm,
        ),
        drill_plated_ring_shape=_str_arg_or_config(
            args,
            "drill_plated_ring_shape",
            config.drill_plated_ring_shape,
        ),
        drill_selected_component_mode=config.drill_selected_component_mode,
        drill_other_component_mode=config.drill_other_component_mode,
        drill_free_pad_mode=config.drill_free_pad_mode,
        drill_via_mode=config.drill_via_mode,
        fuse_copper=False if bool(getattr(args, "no_fuse", False)) else config.fuse_copper,
        fuse_board_outline=False
        if bool(getattr(args, "no_fuse", False))
        else config.fuse_board_outline,
        arc_segments=_int_arg_or_config(args, "arc_segments", config.arc_segments),
        include_tracks=config.include_tracks,
        include_arcs=config.include_arcs,
        include_fills=config.include_fills,
        include_regions=config.include_regions,
        include_vias=config.include_vias,
        include_component_pads=config.include_component_pads,
        include_free_pads=config.include_free_pads,
        include_designators=config.include_designators,
        pad_color_rules=config.pad_color_rules,
        track_color=config.track_color,
        track_body=config.track_body,
        arc_color=config.arc_color,
        arc_body=config.arc_body,
        fill_color=config.fill_color,
        fill_body=config.fill_body,
        polygon_color=config.polygon_color,
        polygon_body=config.polygon_body,
        region_color=config.region_color,
        region_body=config.region_body,
        via_color=config.via_color,
        via_body=config.via_body,
        component_pad_color=config.component_pad_color,
        component_pad_body=config.component_pad_body,
        free_pad_color=config.free_pad_color,
        free_pad_body=config.free_pad_body,
        track_thickness_bias_mm=config.track_thickness_bias_mm,
        arc_thickness_bias_mm=config.arc_thickness_bias_mm,
        fill_thickness_bias_mm=config.fill_thickness_bias_mm,
        polygon_thickness_bias_mm=config.polygon_thickness_bias_mm,
        region_thickness_bias_mm=config.region_thickness_bias_mm,
        via_thickness_bias_mm=config.via_thickness_bias_mm,
        component_pad_thickness_bias_mm=config.component_pad_thickness_bias_mm,
        free_pad_thickness_bias_mm=config.free_pad_thickness_bias_mm,
    )


def _arg_or_config(args: argparse.Namespace, name: str, config_value: object) -> object:
    value = getattr(args, name, None)
    return config_value if value is None else value


def _float_arg_or_config(args: argparse.Namespace, name: str, config_value: float) -> float:
    value = _arg_or_config(args, name, config_value)
    if isinstance(value, str | int | float):
        return float(value)
    raise ValueError(f"Invalid --{name.replace('_', '-')} value: {value!r}")


def _int_arg_or_config(args: argparse.Namespace, name: str, config_value: int) -> int:
    value = _arg_or_config(args, name, config_value)
    if isinstance(value, str | int | float):
        return int(value)
    raise ValueError(f"Invalid --{name.replace('_', '-')} value: {value!r}")


def _str_arg_or_config(args: argparse.Namespace, name: str, config_value: str) -> str:
    return str(_arg_or_config(args, name, config_value))


def _drill_plating_color_arg_or_config(
    *,
    args: argparse.Namespace,
    name: str,
    config_value: str,
    drill_hole_color: str,
) -> str:
    value = getattr(args, name, None)
    if value is not None:
        return str(value)
    if getattr(args, "drill_hole_color", None) is not None:
        return drill_hole_color
    return config_value


def _resolve_input_files(file_arg: str | Path | None) -> list[Path] | None:
    if file_arg:
        input_file = Path(file_arg).resolve()
        if not input_file.exists():
            log.error("File not found: %s", input_file)
            return None
        if not _validate_input_file(input_file):
            return None
        return [input_file]

    projects = sorted(path for path in Path.cwd().glob("*.kicad_pro") if path.is_file())
    pcbs = sorted(path for path in Path.cwd().glob("*.kicad_pcb") if path.is_file())
    candidates = projects or pcbs
    if len(candidates) != 1:
        log.error(
            "No file specified and no single .kicad_pro/.kicad_pcb found in current directory"
        )
        log.info("Usage: kicad-cruncher pcb-layer-step [project.kicad_pro | board.kicad_pcb]")
        return None
    log.info("Auto-detected PCB layer STEP input: %s", candidates[0].name)
    return [candidates[0].resolve()]


def _validate_input_file(input_file: Path) -> bool:
    suffix = input_file.suffix.lower()
    if suffix in {".kicad_pcb", ".kicad_pro"}:
        return True
    log.error("Unsupported file type: %s", suffix)
    log.info("Supported PCB layer STEP types: .kicad_pcb, .kicad_pro")
    return False


def _load_kicad_pcb(input_file: Path, pcb_selector: str | None) -> tuple[object, Path]:
    from kicad_monkey.kicad_pcb import KiCadPcb

    pcb_path = (
        _resolve_project_pcb_from_svg(input_file, pcb_selector)
        if input_file.suffix.lower() == ".kicad_pro"
        else input_file
    )
    return KiCadPcb.from_file(pcb_path), pcb_path.resolve()


def _layer_token_for_template(layer: str) -> str:
    return layer.replace(".", "_").replace("-", "_")


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    parser = subparsers.add_parser(
        "pcb-layer-step",
        help="generate a colored STEP model for one PCB layer",
        description=(
            "Generate a STEP model for one selected KiCad PCB layer. "
            "The default is a bottom-copper fixture-alignment model with highlighted TP* pads, "
            "drill overlays, and a separate board-outline body."
        ),
        epilog="Examples:\n"
        "  kicad-cruncher pcb-layer-step --init-config --config pcb-layer-step.jsonc\n"
        "  kicad-cruncher pcb-layer-step board.kicad_pcb\n"
        "  kicad-cruncher pcb-layer-step project.kicad_pro --doc board.kicad_pcb --layer bottom\n"
        "  kicad-cruncher pcb-layer-step board.kicad_pcb --exclude-poured-polygons\n"
        "  kicad-cruncher pcb-layer-step board.kicad_pcb --outline-only\n",
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "file", nargs="?", help="KiCad project or PCB file (optional if auto-detected in CWD)"
    )
    parser.add_argument(
        "-o", "--output", type=Path, help="output directory (default: ./output/pcb-layer-step)"
    )
    parser.add_argument(
        "--config",
        type=Path,
        help=(
            "path to pcb-layer-step JSON/JSONC config. "
            f"If omitted, pcb-layer-step looks for {PCB_LAYER_STEP_CONFIG_FILENAME} "
            "next to each input file; "
            "if missing, it creates a template and uses defaults."
        ),
    )
    parser.add_argument(
        "--init-config",
        action="store_true",
        help="write a pcb-layer-step JSONC config template and exit without loading PCB data",
    )
    parser.add_argument(
        "--force-config",
        action="store_true",
        help="with --init-config, overwrite an existing config template",
    )
    parser.add_argument(
        "--doc",
        "--pcbdoc",
        dest="pcbdoc",
        type=str,
        help=(
            "with .kicad_pro input, select a specific .kicad_pcb by "
            "filename, stem, or relative path"
        ),
    )
    parser.add_argument(
        "--layer",
        default=None,
        help="PCB layer selector: bottom, top, B.Cu, F.Cu, layer id, or layer name",
    )
    parser.add_argument(
        "--thickness-mm",
        type=float,
        default=None,
        help="extruded layer thickness in millimeters (default: 0.035)",
    )
    parser.add_argument(
        "--z-mm", type=float, default=None, help="bottom Z position in millimeters (default: 0)"
    )
    parser.add_argument(
        "--copper-color",
        default=None,
        help="STEP color for selected-layer copper, #RRGGBB or name (default: #B87333)",
    )
    parser.add_argument(
        "--outline-width-mm",
        type=float,
        default=None,
        help="board-outline body width in millimeters (default: 0.2)",
    )
    parser.add_argument(
        "--outline-color",
        default=None,
        help="STEP color for board outline, #RRGGBB or name (default: #FFFF00)",
    )
    parser.add_argument(
        "--board-cutout-color",
        default=None,
        help="STEP color for interior board-cutout outline bodies (default: #FFFF00)",
    )
    parser.add_argument(
        "--exclude-poured-polygons",
        action="store_true",
        help="exclude poured-zone geometry from the selected layer",
    )
    parser.add_argument(
        "--outline-only", action="store_true", help="emit only the board outline body"
    )
    parser.add_argument(
        "--no-board-outline", action="store_true", help="do not include the board-outline body"
    )
    parser.add_argument(
        "--no-board-cutouts",
        action="store_true",
        help="do not include separate interior board-cutout outline bodies",
    )
    parser.add_argument(
        "--no-hole-cuts",
        action="store_true",
        help="do not subtract or overlay pad/via drill holes in copper geometry",
    )
    parser.add_argument(
        "--drill-hole-mode",
        choices=["auto", "cut", "overlay", "none"],
        default=None,
        help=(
            "drill-hole handling: auto cuts small boards, cut uses booleans, "
            "overlay uses visible disks/rings, none omits them"
        ),
    )
    parser.add_argument(
        "--max-boolean-drill-cuts",
        type=int,
        default=None,
        help="auto mode uses boolean drill cuts up to this count (default: 128)",
    )
    parser.add_argument(
        "--drill-hole-color",
        default=None,
        help="STEP color for drill overlays, #RRGGBB or name (default: #FFFFFF)",
    )
    parser.add_argument(
        "--drill-plated-hole-color",
        default=None,
        help="STEP color for plated drill overlays when plating colors are split",
    )
    parser.add_argument(
        "--drill-non-plated-hole-color",
        default=None,
        help="STEP color for non-plated drill overlays when plating colors are split",
    )
    parser.add_argument(
        "--drill-overlay-thickness-mm",
        type=float,
        default=None,
        help="thickness for fast drill-overlay bodies in millimeters (default: 0.001)",
    )
    parser.add_argument(
        "--drill-minimum-diameter-mm",
        type=float,
        default=None,
        help="only render drills larger than this diameter in millimeters",
    )
    parser.add_argument(
        "--drill-hole-shape",
        choices=["solid", "ring"],
        default=None,
        help="overlay drill shape: solid disk/capsule or annular ring",
    )
    parser.add_argument(
        "--drill-ring-width-mm",
        type=float,
        default=None,
        help="annular ring width when --drill-hole-shape ring is active",
    )
    parser.add_argument(
        "--drill-plated-ring-shape",
        choices=["annulus", "pad"],
        default=None,
        help="plated drill ring source: fixed annulus or full pad shape",
    )
    parser.add_argument(
        "--no-fuse",
        action="store_true",
        help=(
            "preserve primitive-level copper and board-outline regions instead "
            "of requesting 2D copper fusion"
        ),
    )
    parser.add_argument(
        "--arc-segments",
        type=int,
        default=None,
        help="fallback sampling resolution for elliptical pads and slots (default: 32)",
    )
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=argparse.SUPPRESS,
        help="disable ANSI colors and animated spinners",
    )
    parser.set_defaults(handler=cmd_pcb_layer_step)
    return parser
