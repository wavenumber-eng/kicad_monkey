"""Shared CLI parser and CruncherUI orchestration for ``kcr step`` and ``kcr glb``."""

from __future__ import annotations

import argparse
import dataclasses
import logging
import time
from pathlib import Path
from typing import Literal

from kicad_cruncher._cruncher_console import CruncherUI, format_size
from kicad_cruncher.kicad_cruncher_board_3d import (
    export_board_glb,
    export_board_step,
)
from kicad_cruncher.kicad_cruncher_board_3d_config import (
    BOARD_3D_CONFIG_FILENAME,
    Board3DConfig,
    load_board_3d_config,
    parse_hex_colour,
    parse_opacity,
    write_default_board_3d_config,
)
from kicad_cruncher.kicad_cruncher_common import resolve_output_dir

log = logging.getLogger(__name__)


def add_common_board_3d_args(
    parser: argparse.ArgumentParser,
    *,
    kind: Literal["step", "glb"],
) -> None:
    """Register shared CLI arguments for ``kcr step`` and ``kcr glb``."""
    default_dir = f"./output/{kind}"
    parser.add_argument(
        "file",
        nargs="?",
        default=None,
        help=".kicad_pcb or .kicad_pro; omit to discover the current project or board.",
    )
    parser.add_argument(
        "-o",
        "--output",
        default=None,
        help=f"Output directory (default {default_dir}).",
    )
    parser.add_argument(
        "--doc",
        "--pcbdoc",
        dest="doc",
        default=None,
        help="Select a .kicad_pcb file when opening a .kicad_pro project.",
    )
    parser.add_argument(
        "--variant",
        default=None,
        help="Named KiCad project variant (omits DNP components).",
    )
    parser.add_argument(
        "--config",
        default=None,
        help=f"Settings file (defaults to {BOARD_3D_CONFIG_FILENAME} beside the input).",
    )
    parser.add_argument(
        "--write-config",
        metavar="PATH",
        default=None,
        help=f"Write a commented starter {BOARD_3D_CONFIG_FILENAME} file and exit.",
    )
    parser.add_argument(
        "--mask-color",
        default=None,
        help="Solder mask color override in #RRGGBB format.",
    )
    parser.add_argument(
        "--mask-opacity",
        type=float,
        default=None,
        help="Solder mask opacity override from 0 to 1.",
    )
    parser.add_argument(
        "--drills",
        choices=("cut", "none"),
        default=None,
        help="Cut drilled holes and slots through board slabs, or omit cuts (default cut).",
    )
    parser.add_argument(
        "--via-barrels",
        dest="via_barrels",
        action="store_true",
        default=None,
        help="Emit hollow cylindrical copper barrels inside plated vias and PTH holes.",
    )
    parser.add_argument(
        "--no-via-barrels",
        dest="via_barrels",
        action="store_false",
        default=argparse.SUPPRESS,
        help="Omit plated via barrels (default).",
    )
    parser.add_argument(
        "--no-outer-copper",
        action="store_true",
        help="Omit top and bottom outer copper layers.",
    )
    parser.add_argument(
        "--inner-copper",
        dest="inner_copper",
        action="store_true",
        default=None,
        help="Include internal copper layers (omitted by default in STEP and GLB).",
    )
    parser.add_argument(
        "--no-inner-copper",
        dest="inner_copper",
        action="store_false",
        default=argparse.SUPPRESS,
        help="Omit internal copper layers without changing board thickness (default).",
    )
    parser.add_argument(
        "--no-component-copper",
        action="store_true",
        help="Omit footprint-owned copper.",
    )
    parser.add_argument(
        "--no-board-copper",
        action="store_true",
        help="Omit free board-level copper.",
    )
    parser.add_argument(
        "--no-copper-polygons",
        action="store_true",
        help="Omit poured copper zones.",
    )
    parser.add_argument(
        "--no-silkscreen",
        action="store_true",
        help="Omit silkscreen ink from both board faces.",
    )
    parser.add_argument(
        "--designators",
        dest="designators",
        action="store_true",
        default=None,
        help="Include printed reference designators (default on in GLB, off in STEP).",
    )
    parser.add_argument(
        "--no-designators",
        dest="designators",
        action="store_false",
        default=argparse.SUPPRESS,
        help="Hide printed reference designators (default in STEP).",
    )
    parser.add_argument(
        "--no-footprint-graphics",
        action="store_true",
        help="Hide other footprint-owned silkscreen graphics.",
    )
    parser.add_argument(
        "--no-board-graphics",
        action="store_true",
        help="Hide free board-level silkscreen graphics.",
    )
    parser.add_argument(
        "--no-component-models",
        action="store_true",
        help="Omit component-owned 3D models.",
    )
    parser.add_argument(
        "--exclude-component-model",
        action="append",
        default=[],
        metavar="PATTERN",
        help=(
            "Exclude component 3D models matching a designator or glob pattern "
            "(repeatable, e.g. J1 or SH*)."
        ),
    )
    parser.add_argument(
        "--embedded-only",
        action="store_true",
        help="Resolve only kicad-embed:// STEP models; skip external KiCad library paths.",
    )
    parser.add_argument(
        "--no-color",
        action="store_true",
        help="Disable ANSI colors and animated spinners.",
    )


def _resolve_kicad_pcb(raw_file: str | None, doc: str | None) -> tuple[Path, bool]:
    """Return ``(pcb_path, was_auto_detected)`` from CLI positional arg and ``--doc``."""
    cwd = Path.cwd()
    auto = False
    if raw_file is None:
        auto = True
        pcbs = sorted(cwd.glob("*.kicad_pcb"))
        if doc:
            target = _match_board(pcbs, doc, cwd)
            if target is not None:
                return target, False
            raise ValueError(f"Could not find board matching --doc {doc!r} in {cwd}")
        if len(pcbs) == 1:
            return pcbs[0].resolve(), True
        if len(pcbs) > 1:
            names = ", ".join(p.name for p in pcbs)
            raise ValueError(
                f"Multiple .kicad_pcb files found in {cwd}: {names}. Specify one or use --doc."
            )
        pros = sorted(cwd.glob("*.kicad_pro"))
        if len(pros) == 1:
            cand = pros[0].with_suffix(".kicad_pcb")
            if cand.exists():
                return cand.resolve(), True
        raise ValueError(f"No .kicad_pcb file found in {cwd}. Pass a board or project path.")

    path = Path(raw_file)
    if not path.exists():
        raise ValueError(f"Input file not found: {path}")
    if path.is_dir():
        pcbs = sorted(path.glob("*.kicad_pcb"))
        if doc:
            target = _match_board(pcbs, doc, path)
            if target is not None:
                return target, False
            raise ValueError(f"Could not find board matching --doc {doc!r} in {path}")
        if len(pcbs) == 1:
            return pcbs[0].resolve(), auto
        raise ValueError(f"Expected one .kicad_pcb in {path}, found {len(pcbs)}.")
    if path.suffix.lower() == ".kicad_pro":
        if doc:
            pcbs = sorted(path.parent.glob("*.kicad_pcb"))
            target = _match_board(pcbs, doc, path.parent)
            if target is not None:
                return target, False
            raise ValueError(f"Could not find board matching --doc {doc!r} beside {path}")
        cand = path.with_suffix(".kicad_pcb")
        if cand.exists():
            return cand.resolve(), auto
        pcbs = sorted(path.parent.glob("*.kicad_pcb"))
        if len(pcbs) == 1:
            return pcbs[0].resolve(), auto
        raise ValueError(f"No .kicad_pcb found beside project {path}.")
    if path.suffix.lower() != ".kicad_pcb":
        raise ValueError(f"Unsupported input {path}: expected .kicad_pcb or .kicad_pro.")
    return path.resolve(), auto


def _match_board(candidates: list[Path], doc: str, base_dir: Path) -> Path | None:
    direct = Path(doc)
    if direct.is_file():
        return direct.resolve()
    rel = base_dir / doc
    if rel.is_file():
        return rel.resolve()
    low = doc.lower()
    for p in candidates:
        if p.name.lower() == low or p.stem.lower() == low:
            return p.resolve()
    return None


def _apply_cli_overrides(cfg: Board3DConfig, args: argparse.Namespace) -> Board3DConfig:
    updates: dict[str, object] = {}
    if args.mask_color is not None:
        updates["mask_color"] = parse_hex_colour(args.mask_color, field_name="--mask-color")
    if args.mask_opacity is not None:
        updates["mask_opacity"] = parse_opacity(args.mask_opacity, field_name="--mask-opacity")
    if args.drills is not None:
        updates["drills"] = args.drills
    if args.via_barrels is not None:
        updates["via_barrels"] = bool(args.via_barrels)
    if args.no_outer_copper:
        updates["outer_copper"] = False
    inner_copper_cli = getattr(args, "inner_copper", None)
    if inner_copper_cli is not None:
        updates["inner_copper"] = bool(inner_copper_cli)
    if args.no_component_copper:
        updates["component_copper"] = False
    if args.no_board_copper:
        updates["board_copper"] = False
    if args.no_copper_polygons:
        updates["copper_polygons"] = False
    if args.no_silkscreen:
        updates["silkscreen"] = False
    designators_cli = getattr(args, "designators", None)
    if designators_cli is not None:
        updates["designators"] = bool(designators_cli)
    if args.no_footprint_graphics:
        updates["footprint_graphics"] = False
    if args.no_board_graphics:
        updates["board_graphics"] = False
    if args.no_component_models:
        updates["component_models"] = False
    cli_excludes = [
        item.strip()
        for item in (getattr(args, "exclude_component_model", None) or ())
        if isinstance(item, str) and item.strip()
    ]
    if cli_excludes:
        updates["exclude_component_models"] = (*cfg.exclude_component_models, *cli_excludes)
    if args.embedded_only:
        updates["embedded_only"] = True
    step_schema = getattr(args, "step_schema", None)
    if step_schema is not None:
        updates["step_schema"] = step_schema
    compression = getattr(args, "compression", None)
    if compression is not None:
        updates["compression"] = compression
    surface_mode = getattr(args, "surface_mode", None)
    if surface_mode is not None:
        updates["surface_mode"] = surface_mode
    texture_ppm = getattr(args, "texture_ppm", None)
    texture_ppi = getattr(args, "texture_ppi", None)
    if texture_ppm is not None and texture_ppi is not None:
        raise ValueError("specify only one of --texture-ppm or --texture-ppi")
    if texture_ppm is not None:
        if not (1.0 <= float(texture_ppm) <= 500.0):
            raise ValueError(f"--texture-ppm must be between 1 and 500, got {texture_ppm}")
        updates["texture_pixels_per_mm"] = float(texture_ppm)
        updates["texture_ppi"] = None
    elif texture_ppi is not None:
        if not (25.0 <= float(texture_ppi) <= 12700.0):
            raise ValueError(f"--texture-ppi must be between 25 and 12700, got {texture_ppi}")
        updates["texture_ppi"] = float(texture_ppi)
        updates["texture_pixels_per_mm"] = None
    texture_max_size = getattr(args, "texture_max_size", None)
    if texture_max_size is not None:
        if not (16 <= int(texture_max_size) <= 8192):
            raise ValueError(
                f"--texture-max-size must be between 16 and 8192, got {texture_max_size}"
            )
        updates["texture_max_size"] = int(texture_max_size)
    metadata = getattr(args, "metadata", None)
    if metadata is not None:
        updates["metadata"] = metadata
    html_cli = getattr(args, "html", None)
    if html_cli is not None:
        updates["html_viewer"] = bool(html_cli)
    return dataclasses.replace(cfg, **updates)  # type: ignore[arg-type]


def run_board_3d_command(args: argparse.Namespace, *, kind: Literal["step", "glb"]) -> int:
    """Execute ``kcr step`` or ``kcr glb`` in pure Python with ``CruncherUI`` reporting."""
    ui = CruncherUI.from_args(args)
    title = "Board STEP" if kind == "step" else "Board GLB"

    write_cfg = getattr(args, "write_config", None)
    if write_cfg:
        dest = Path(write_cfg)
        write_default_board_3d_config(dest)
        ui.step_ok("Wrote config template:", str(dest.resolve()))
        return 0

    started = time.perf_counter()
    try:
        pcb_path, auto = _resolve_kicad_pcb(args.file, getattr(args, "doc", None))
        explicit_cfg = Path(args.config) if args.config else None
        cfg, loaded_cfg_path = load_board_3d_config(
            explicit_path=explicit_cfg,
            input_path=pcb_path,
        )
        cfg = _apply_cli_overrides(cfg, args)
    except ValueError as exc:
        log.error("%s", exc)
        ui.step_err(f"{title} error:", str(exc))
        return 1

    output_dir = resolve_output_dir(Path(args.output) if args.output else None, kind)
    output_path = output_dir / f"{pcb_path.stem}.{kind}"

    header_rows: list[tuple[str, str]] = [
        ("Board", str(pcb_path)),
        ("Output", str(output_path)),
        ("Config", str(loaded_cfg_path) if loaded_cfg_path else "(defaults)"),
    ]
    if kind == "step":
        header_rows.append(("Schema", cfg.step_schema.upper()))
    else:
        mode = f"{cfg.surface_mode} / {cfg.compression} / {cfg.metadata}"
        if cfg.html_viewer:
            mode += " / html"
        header_rows.append(("Mode", mode))

    ui.header(
        title,
        pcb_path.name,
        rows=header_rows,
        auto_detected=pcb_path.name if auto else None,
    )

    try:
        with ui.spinner(f"Exporting {pcb_path.name} -> {output_path.name}"):
            if kind == "step":
                result = export_board_step(
                    pcb_path,
                    output_path,
                    cfg,
                    variant=getattr(args, "variant", None),
                )
            else:
                result = export_board_glb(
                    pcb_path,
                    output_path,
                    cfg,
                    variant=getattr(args, "variant", None),
                )
    except Exception as exc:
        log.error("%s export failed: %s", kind.upper(), exc)
        ui.step_err(f"{title} failed:", str(exc))
        return 1

    for warn in result.warnings:
        ui.step_warn("Warning:", warn)

    detail = f"{format_size(result.bytes_written)} ({result.component_instances} 3D instance(s))"
    if result.html_path is not None:
        detail += f" + {result.html_path.name}"
    ui.step_ok(f"Wrote {result.output_path.name}", detail)
    kv_rows: list[tuple[str, str]] = [
        ("Output", str(result.output_path)),
        ("Size", format_size(result.bytes_written)),
        ("3D Parts", str(result.component_instances)),
    ]
    if result.html_path is not None:
        kv_rows.append(("HTML", str(result.html_path)))
    ui.summary_banner(
        title,
        "complete",
        elapsed_s=time.perf_counter() - started,
        ok=True,
        kv_rows=tuple(kv_rows),
    )
    return 0
