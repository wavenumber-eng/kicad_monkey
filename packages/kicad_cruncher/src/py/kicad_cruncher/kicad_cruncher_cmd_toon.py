"""Generate shaded top/bottom Toon SVGs: the Toon preset drawn by the pcb-svg session.

Toon is a built-in pcb-svg config (``kicad_cruncher_toon_config``). This command
keeps input resolution, themes, ``--side/--footprint/--assembly/--variant``,
the transaction, the manifest and the timings; each view is composed by
``compose_pcb_svg`` with the command's session and then framed: the side's
copper and Edge.Cuts bounds with a 1 mm margin (3 mm for ``--footprint``), at
least 5 mm, grown to the drawn model copies plus 0.05 mm.
"""

from __future__ import annotations

import argparse
import copy
import html
import json
import logging
import math
import re
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any
from xml.etree import ElementTree as ET

from ._cruncher_console import CruncherUI
from ._version import __version__
from .kicad_cruncher_assembly_part_rules import component_entries
from .kicad_cruncher_cache import add_cache_arguments, command_cache
from .kicad_cruncher_geometer_workers import GeometerWorkers
from .kicad_cruncher_model_art import svg_element, svg_number
from .kicad_cruncher_pcb_board_occlusion import board_designators, mount_side, reference
from .kicad_cruncher_pcb_illustration import ABI, RELEASE, SOURCE, canonical, digest
from .kicad_cruncher_pcb_svg_compositor import (
    PcbSvgCompositionRenderCache,
    PcbSvgSession,
    board_source_document_id,
    compose_pcb_svg,
)
from .kicad_cruncher_pcb_svg_config import (
    _PcbSvgComponentOverride,
    _PcbSvgConfig,
    _PcbSvgViewConfig,
)
from .kicad_cruncher_toon_config import (
    THEMES,
    default_config,
    resolve_config,
    view_styles,
    view_tokens,
    views,
)
from .kicad_cruncher_transaction import publish_staged_tree
from .logging_utils import log_cache_summary, phase_seconds_text
from .output_path_templates import resolve_output_relative_path

log = logging.getLogger(__name__)
NS = "http://www.w3.org/2000/svg"
ET.register_namespace("", NS)
# Board items a one-footprint view leaves out of its board copy.
_FOOTPRINT_SCOPE_CLEARED = (
    "gr_texts",
    "gr_lines",
    "gr_rects",
    "gr_arcs",
    "gr_circles",
    "gr_polys",
    "gr_curves",
    "gr_text_boxes",
    "images",
    "barcodes",
    "tables",
    "zones",
    "dimensions",
    "segments",
    "vias",
    "arcs",
    "groups",
    "generated_items",
)

__all__ = [
    "THEMES",
    "cmd_toon",
    "default_config",
    "register_parser",
    "resolve_config",
    "write_toon",
]


@dataclass
class ToonViewResult:
    svg: str
    models: int
    warnings: list[str]
    soldermask: str
    silk: str
    requests: int
    hits: int
    disk_hits: int
    milliseconds: float
    phases: dict[str, float]


def _session(
    pcb: Any,
    render_cache: PcbSvgCompositionRenderCache,
    workers: GeometerWorkers,
    footprint_ref: str | None,
    *,
    embedded_only: bool = False,
) -> PcbSvgSession:
    """The command's session; a one-footprint view draws a board copy of its own."""
    cache = render_cache
    if footprint_ref is not None:
        scope = copy.copy(pcb)
        scope.footprints = [f for f in pcb.footprints if reference(f) == footprint_ref]
        for name in _FOOTPRINT_SCOPE_CLEARED:
            setattr(scope, name, [])
        # The copy keeps the current-state identity and a cache of its own.
        cache = PcbSvgCompositionRenderCache(scope)
    return PcbSvgSession(
        pcb,
        cache,
        workers=workers,
        footprint_ref=footprint_ref,
        embedded_only=embedded_only,
    )


def render_view(
    session: PcbSvgSession,
    path: Path,
    view: dict,
    side: str,
    styles: dict,
    config: Any,
    excluded: set[str],
    *,
    assembly: bool,
) -> ToonViewResult:
    """Render one Toon view through the session, then frame it."""
    start = time.perf_counter()
    jobs = session.workers
    assert jobs is not None
    before = (jobs.requests, jobs.hits, jobs.disk_hits)
    cache = session.render_cache
    physical_pcb = session.physical_pcb
    origin = session.origin
    frame_layers = ["F.Cu" if side == "top" else "B.Cu", "Edge.Cuts"]
    root = cache.root_shell(physical_pcb, frame_layers)
    vx, vy, width, height = [float(v) for v in root.get("viewBox", "0 0 1 1").split()]
    root.attrib.pop("id", None)
    root.set("data-toon-schema", "kicad_cruncher.toon.a0")
    root.set("data-review-side", side)
    root.set("data-source", path.name)
    defs = svg_element("defs", {})
    root.append(defs)
    drawing = svg_element("g", {"id": view.get("group_id") or f"toon-{side}"})
    root.append(drawing)
    visibility = session.visibility
    warnings = list(visibility.warnings)
    thickness = float(session.pcb.thickness)
    if not (visibility.qualified and math.isfinite(thickness) and thickness > 0):
        warnings.append(
            "Board material or surface plane unqualified; retain authored-side model artwork only"
        )
    if session.footprint_ref is not None:
        root.set("data-toon-scope", "footprint")
        root.set("data-footprint", session.footprint_ref)
    tokens = view_tokens(
        view,
        side,
        assembly=assembly,
        qualified=visibility.qualified,
        footprint=session.footprint_ref is not None,
    )
    mirrored = bool(
        view.get("mirror", side == "bottom" and config.global_options.mirror_bottom_view)
    )
    preparation_ms = (time.perf_counter() - start) * 1000
    composed_started = time.perf_counter()
    composed = compose_pcb_svg(
        physical_pcb,
        tokens,
        styles=styles,
        group_id=f"toon-{side}-composition",
        config=config,
        render_cache=cache,
        mask_side="B" if side == "bottom" else "F",
        session=session,
        excluded=frozenset(excluded),
        mirrored=mirrored,
        projection=_PcbSvgViewConfig.from_dict(view).assembly_hlr_mode,
    )
    composed_ms = (time.perf_counter() - composed_started) * 1000
    report = composed.report
    warnings.extend(report.warnings)
    composition_started = time.perf_counter()
    for child in list(composed.root):
        name = child.tag.rsplit("}", 1)[-1]
        if name == "metadata":
            continue
        if name == "defs":
            defs.extend(list(child))
            continue
        drawing.append(child)
    # Preserve the shared source canvas for every coordinate/label transform,
    # but fit Toon's presentation to the physical base (as native does).
    # Documentation/Fab artwork on unused layers must not enlarge the view.
    physical_bounds = cache.layer_bounds(frame_layers)
    if physical_bounds.is_valid():
        padding = 3.0 if session.footprint_ref is not None else 1.0
        extent_x = max(5.0, physical_bounds.max_x - physical_bounds.min_x + 2 * padding)
        extent_y = max(5.0, physical_bounds.max_y - physical_bounds.min_y + 2 * padding)
        center_x = (physical_bounds.min_x + physical_bounds.max_x) / 2 - origin[0]
        center_y = (physical_bounds.min_y + physical_bounds.max_y) / 2 - origin[1]
        minx, maxx = center_x - extent_x / 2, center_x + extent_x / 2
        miny, maxy = center_y - extent_y / 2, center_y + extent_y / 2
        if mirrored:
            minx, maxx = width - maxx, width - minx
    else:
        minx, miny, maxx, maxy = vx, vy, vx + width, vy + height
    # The frame's corner is the SVG origin, as acr's SvgFrame and Rust: the view
    # box starts at 0 0, and only model art past the frame reaches below it.
    shift_x, shift_y = minx, miny
    for x0, y0, x1, y1 in report.accepted:
        if mirrored:
            x0, x1 = width - x1, width - x0
        minx, miny, maxx, maxy = (
            min(minx, x0 - 0.05),
            min(miny, y0 - 0.05),
            max(maxx, x1 + 0.05),
            max(maxy, y1 + 0.05),
        )
    transform = f"translate({svg_number(-shift_x)} {svg_number(-shift_y)})"
    if mirrored:
        transform += f" translate({width} 0) scale(-1 1)"
    drawing.set("transform", transform)
    minx, maxx, miny, maxy = minx - shift_x, maxx - shift_x, miny - shift_y, maxy - shift_y
    root.set("viewBox", f"{minx:.9f} {miny:.9f} {maxx - minx:.9f} {maxy - miny:.9f}")
    root.set("width", f"{maxx - minx:.9f}mm")
    root.set("height", f"{maxy - miny:.9f}mm")
    svg = ET.tostring(root, encoding="unicode")
    total_ms = (time.perf_counter() - start) * 1000
    phases = {
        "preparation": preparation_ms,
        "physical_render": max(0.0, composed_ms - report.model_milliseconds),
        "model_illustration": report.model_milliseconds,
        "composition": (time.perf_counter() - composition_started) * 1000,
        "total": total_ms,
    }
    return ToonViewResult(
        svg,
        report.models,
        warnings,
        report.soldermask,
        report.silk,
        jobs.requests - before[0],
        jobs.hits - before[1],
        jobs.disk_hits - before[2],
        total_ms,
        phases,
    )


def _input(args: Any) -> tuple[Path, Path | None]:
    from .kicad_cruncher_cmd_pcb_svg import _resolve_project_pcb

    candidate = Path(args.file).resolve() if args.file else None
    if candidate is None:
        projects = list(Path.cwd().glob("*.kicad_pro"))
        choices = projects or list(Path.cwd().glob("*.kicad_pcb"))
        if len(choices) != 1:
            raise ValueError(
                "Specify a board/project or run beside exactly one KiCad board/project"
            )
        candidate = choices[0].resolve()
    if not candidate.is_file():
        raise FileNotFoundError(candidate)
    if candidate.suffix.lower() == ".kicad_pro":
        return _resolve_project_pcb(candidate, args.pcbdoc), candidate
    if candidate.suffix.lower() != ".kicad_pcb":
        raise ValueError("Toon input must be .kicad_pcb or .kicad_pro")
    if args.pcbdoc and args.pcbdoc not in {candidate.name, candidate.stem}:
        raise ValueError("--doc does not select this board")
    project = candidate.with_suffix(".kicad_pro")
    return candidate, project if project.is_file() else None


def _variants(project: Path | None, args: Any) -> list[tuple[str | None, set[str]]]:
    if project is None:
        if args.variant or args.all_variants:
            raise ValueError("named variants require a KiCad project")
        return [(None, set())]
    if not args.variant and not args.all_variants:
        return [(None, set())]
    from kicad_monkey import KiCadDesign

    payload = KiCadDesign.from_file(project).to_json()
    rows = payload.get("variants", [])
    available = {str(row["name"]): set(str(ref) for ref in row.get("dnp", [])) for row in rows}
    if args.all_variants:
        return [(None, set()), *available.items()]
    if args.variant not in available:
        raise ValueError(f"Unknown variant {args.variant!r}")
    return [(args.variant, available[args.variant])]


def _token(value: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]", "_", value)


def write_toon(args: Any, *, ui: CruncherUI | None = None) -> dict:
    start = time.perf_counter()
    if args.write_config:
        config = resolve_config(args, args.config)
        args.write_config.parent.mkdir(parents=True, exist_ok=True)
        args.write_config.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")
        if ui is not None:
            ui.step_ok("Wrote toon config", target=str(args.write_config.resolve()))
        return {"config_file": str(args.write_config.resolve())}
    board_path, project = _input(args)
    config_path = (args.config or board_path.parent / "toon.config").resolve()
    destination = (args.output or Path("output/toon")).resolve()
    cache, cache_mode = command_cache(args.cache_dir, args.no_cache, project or board_path)
    cache_dir = cache.directory if cache is not None else None
    protected = [
        board_path,
        config_path,
        *([project] if project else []),
        *([cache_dir] if cache_dir else []),
    ]
    if any(p.is_relative_to(destination) for p in protected):
        raise ValueError("Toon output must not contain board, project, config or cache inputs")
    if config_path in {board_path, project}:
        raise ValueError("Toon config must be separate from board/project input")
    if args.timings:
        args.timings = args.timings.resolve()
        if (
            args.timings in protected
            or args.timings.is_relative_to(destination)
            or (cache_dir and args.timings.is_relative_to(cache_dir))
            or args.timings.is_dir()
            or not next(p for p in args.timings.parents if p.exists()).is_dir()
        ):
            raise ValueError("Toon timings must be a separate file outside output and inputs/cache")
    if ui is not None:
        raw_file = getattr(args, "file", None)
        input_path = project or board_path
        rows: list[tuple[str, str]] = []
        if raw_file:
            rows.append(("Input", str(input_path)))
        rows.append(("Output", str(destination)))
        if args.config is not None:
            rows.append(("Config", str(config_path)))
        ui.header(
            "PCB Toon",
            input_path.name,
            rows=rows,
            auto_detected=input_path.name if not raw_file else None,
        )
    existed = config_path.exists()
    raw = resolve_config(args, config_path)
    if not existed:
        config_path.parent.mkdir(parents=True, exist_ok=True)
        config_path.write_text(json.dumps(raw, indent=2) + "\n", encoding="utf-8")
    config = _PcbSvgConfig.from_dict(raw)
    from kicad_monkey import KiCadPcb
    from kicad_monkey.kicad_model_resolver import resolve_board_step_resolver

    embedded_only = bool(getattr(args, "embedded_only", False))
    t_load = time.perf_counter()
    log.info("Loading project/board context: %s", board_path)
    if ui is not None:
        with ui.spinner(f"Loading {board_path.name}..."):
            pcb = KiCadPcb.from_file(board_path)
    else:
        pcb = KiCadPcb.from_file(board_path)
    pcb._kcr_embedded_models_only = embedded_only
    model_resolver = resolve_board_step_resolver(
        pcb,
        project_root=board_path.parent,
        embedded_only=embedded_only,
    )
    # A components key that is one of this board's designators is exact.
    config.set_board_designators(board_designators(pcb))
    # Toon writes no components: the assembly part rules apply in memory,
    # beneath the config's own components, under any --config.
    config.set_generated_components(
        {
            designator: _PcbSvgComponentOverride.from_dict(designator, entry)
            for designator, entry in component_entries(pcb).items()
        }
    )
    # One board IR, bounds and visibility domain serve every view and variant.
    render_cache = PcbSvgCompositionRenderCache(pcb, document_id=board_source_document_id(pcb))
    requested = [args.side] if args.side in {"top", "bottom"} else ["top", "bottom"]
    if args.footprint:
        found = [f for f in pcb.footprints if reference(f) == args.footprint]
        if len(found) != 1:
            raise ValueError("footprint reference must select exactly one footprint")
        side = mount_side(found[0])
        if args.side in {"top", "bottom"} and side != args.side:
            raise ValueError("footprint is outside requested --side")
        requested = [side]
    selected = views(raw, requested)
    variants = _variants(project, args)
    if ui is not None:
        ui.step_ok(
            "Loaded board",
            f"1 board(s), {len(variants)} variant(s)",
            elapsed_s=time.perf_counter() - t_load,
        )
    scoped = bool(args.variant or args.all_variants)
    folders = [_token(name or "base").strip(".") for name, _ in variants]
    if any(not f for f in folders) or len(set(folders)) != len(folders):
        raise ValueError("variant output folders collide or are empty")
    if destination.exists() and not destination.is_dir():
        raise ValueError("Toon output is not a directory")
    destination.parent.mkdir(parents=True, exist_ok=True)
    artifacts = []
    details = []
    paths = {"manifest.json"}
    colors = {
        side: {"soldermask_color": "auto", "silkscreen_color": "contrast"}
        for side in ["top", "bottom"]
    }
    before_render = (time.perf_counter() - start) * 1000
    render_started = time.perf_counter()
    with tempfile.TemporaryDirectory(
        prefix=".kicad-cruncher-toon-", dir=destination.parent
    ) as temporary:
        staging = Path(temporary) / "output"
        staging.mkdir()
        with GeometerWorkers(args.workers, cache) as jobs:
            session = _session(
                pcb,
                render_cache,
                jobs,
                args.footprint,
                embedded_only=embedded_only,
            )
            for (name, excluded), folder in zip(variants, folders, strict=True):
                variant_label = name or "base"
                if ui is not None and selected:
                    ui.section("Views", f"{board_path.stem} / {variant_label} ({len(selected)})")
                for side, view in selected:
                    styles = view_styles(raw, view)
                    colors[side] = {
                        "soldermask_color": styles["soldermask_film"]["color"],
                        "silkscreen_color": styles["silkscreen_board_graphics"]["color"],
                    }
                    board = board_path.stem + (
                        f"__{_token(args.footprint)}" if args.footprint else ""
                    )
                    relative = resolve_output_relative_path(
                        str(view.get("output_svg", "{board}__toon_{view}.svg")),
                        {},
                        tokens={"board": board, "view": str(view["name"])},
                    )
                    relative = (
                        Path(folder) / Path(relative.as_posix())
                        if scoped
                        else Path(relative.as_posix())
                    )
                    if relative.suffix != ".svg":
                        raise ValueError("Toon output_svg must end in .svg")
                    key = relative.as_posix()
                    if key.lower() in paths:
                        raise ValueError("Toon output paths collide")
                    paths.add(key.lower())
                    log.info(
                        "Rendering %s / %s / %s", board_path.stem, variant_label, view["name"]
                    )
                    t_view = time.perf_counter()
                    if ui is not None:
                        with ui.spinner(
                            f"Rendering {board_path.stem} / {variant_label} / {view['name']}...",
                            log_when_plain=False,
                        ):
                            result = render_view(
                                session,
                                board_path,
                                view,
                                side,
                                styles,
                                config,
                                excluded,
                                assembly=args.assembly,
                            )
                    else:
                        result = render_view(
                            session,
                            board_path,
                            view,
                            side,
                            styles,
                            config,
                            excluded,
                            assembly=args.assembly,
                        )
                    log.debug(
                        "Toon timing %s/%s: %s",
                        variant_label,
                        side,
                        phase_seconds_text(result.phases),
                    )
                    data = result.svg.encode()
                    if name is not None:
                        data = data.replace(
                            b"<svg ",
                            f'<svg data-variant="{html.escape(name, quote=True)}" '.encode(),
                            1,
                        )
                    target = staging / relative
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(data)
                    if ui is not None:
                        ui.step_ok(
                            str(view["name"]),
                            detail=f"({variant_label})",
                            target=key,
                            elapsed_s=time.perf_counter() - t_view,
                        )
                    artifacts.append(
                        {
                            "file": key,
                            "variant": name or "base",
                            "side": side,
                            "svg_bytes": len(data),
                            "svg_sha256": digest(data),
                            "soldermask_color": result.soldermask,
                            "silkscreen_color": result.silk,
                            "rendered_model_count": result.models,
                            "geometer_request_count": result.requests,
                            "model_cache_hit_count": result.hits,
                            "persistent_model_cache_hit_count": result.disk_hits,
                            "warnings": result.warnings,
                        }
                    )
                    details.append((name or "base", side, result))
            workers_started = jobs.started
            startup_ms = jobs.startup_ms
        selection = (
            {"kind": "footprint", "reference": args.footprint}
            if args.footprint
            else {"kind": "board"}
        )
        variant_selection = (
            {"mode": "all"}
            if args.all_variants
            else {"mode": "named", "name": args.variant}
            if args.variant
            else {"mode": "base"}
        )
        presentation = {
            "theme": "custom" if args.soldermask_color else args.theme or "config",
            "assembly_designators": args.assembly,
            "sides": colors,
        }
        manifest = {
            "schema": "kicad_cruncher.toon_manifest.a0",
            "version": "a0",
            "source": board_path.name,
            "requested_sides": args.side or "both",
            "selection": selection,
            "variant_selection": variant_selection,
            "presentation": presentation,
            "config": {"file": config_path.name, "resolved_sha256": digest(canonical(raw))},
            "geometer": {"release": RELEASE, "c_abi_generation": ABI, "source_revision": SOURCE},
            "artifacts": artifacts,
        }
        (staging / "manifest.json").write_text(
            json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
        )
        render_ms = (time.perf_counter() - render_started) * 1000
        publication_started = time.perf_counter()
        publish_staged_tree(staging, destination)
        publication_ms = (time.perf_counter() - publication_started) * 1000
    for artifact in artifacts:
        log.info("Wrote SVG: %s", destination.joinpath(*artifact["file"].split("/")))
    for level, label, detail in model_resolver.summary.summary_messages():
        if level == "warn":
            log.warning("%s: %s", label, detail)
            if ui is not None:
                ui.step_warn(label, detail)
        else:
            log.info("%s: %s", label, detail)
            if ui is not None:
                ui.step_info(label, detail)
    if cache is not None:
        cache.finish()
        log_cache_summary(log, cache.hits, cache.writes, cache.directory)
        if ui is not None and (cache.hits or cache.writes):
            ui.step_info("Cache", f"{cache.hits} reused, {cache.writes} stored ({cache.directory})")
    command_phases = {
        "input": before_render,
        "geometer_start": startup_ms,
        "render_and_shutdown": render_ms,
        "publication": publication_ms,
        "total_before_timings_write": (time.perf_counter() - start) * 1000,
    }
    log.debug("Toon timing command: %s", phase_seconds_text(command_phases))
    if args.timings:
        timing = {
            "schema": "kicad_cruncher.toon_timings.a0",
            **{k: v for k, v in manifest.items() if k not in {"schema", "version", "artifacts"}},
            "build_profile": "release",
            "cruncher_version": __version__,
            "cache_mode": cache_mode,
            "workers": {"requested": args.workers, "started": workers_started},
            "command_phases_ms": command_phases,
            "sides": [],
        }
        # The timing writer below uses the existing public field names.
        for variant, side, result in details:
            artifact = next(a for a in artifacts if a["variant"] == variant and a["side"] == side)
            timing["sides"].append(
                {
                    "variant": variant,
                    "side": side,
                    "model_instances": result.models,
                    "geometer_requests": result.requests,
                    "model_cache_hits": result.hits,
                    "persistent_model_cache_hits": result.disk_hits,
                    "warning_count": len(result.warnings),
                    "svg_bytes": artifact["svg_bytes"],
                    "svg_sha256": artifact["svg_sha256"],
                    "phases_ms": result.phases,
                }
            )
        args.timings.parent.mkdir(parents=True, exist_ok=True)
        args.timings.write_text(json.dumps(timing, indent=2) + "\n", encoding="utf-8")
        if ui is not None:
            ui.step_info("Timing report:", str(args.timings))
    return {"output_dir": str(destination), "manifest": manifest}


def cmd_toon(args: Any) -> int:
    from kicad_cruncher.kicad_cruncher_live_ipc import live_pcb_read_context

    started = time.perf_counter()
    ui = CruncherUI.from_args(args)
    try:
        with live_pcb_read_context(args, client_name="kcr-toon"):
            result = write_toon(args, ui=ui)
        if "config_file" in result:
            log.info("Toon config: %s", result["config_file"])
        else:
            written = len(result["manifest"]["artifacts"])
            noun = "file" if written == 1 else "files"
            summary = f"Success: wrote {written} SVG {noun} to {result['output_dir']}"
            log.info(
                "Toon: %s SVG(s) -> %s", written, result["output_dir"]
            )
            seen_warnings: list[str] = []
            for art in result["manifest"]["artifacts"]:
                for warn in art.get("warnings", []):
                    if warn not in seen_warnings:
                        seen_warnings.append(str(warn))
            if seen_warnings:
                ui.blank()
                for warn in seen_warnings:
                    ui.step_warn("", warn)
            ui.summary_banner(
                "PCB Toon",
                "complete",
                elapsed_s=time.perf_counter() - started,
                ok=True,
                kv_rows=(("Summary", summary),),
            )
        return 0
    except Exception as exc:
        log.error("Toon generation failed: %s", exc)
        ui.step_err("toon:", str(exc))
        return 1


def _workers(value: str) -> int:
    count = int(value)
    if not 1 <= count <= 64:
        raise argparse.ArgumentTypeError("workers must be between 1 and 64")
    return count


def register_parser(subparsers: Any) -> argparse.ArgumentParser:
    parser = subparsers.add_parser(
        "toon",
        help="Generate shaded PCB Toon SVGs",
        description=(
            "Generate shaded top and bottom PCB illustration SVGs with board-aware 3D STEP "
            "model clipping, soldermask themes, and optional assembly designators."
        ),
    )
    parser.add_argument(
        "file", nargs="?", help="KiCad board or project (auto-detects a single project in CWD)"
    )
    parser.add_argument(
        "-o", "--output", type=Path, help="Output directory (default: ./output/toon)"
    )
    parser.add_argument(
        "--side",
        choices=["top", "bottom", "both"],
        default=None,
        help="Board side(s) to render (default: all enabled views in config)",
    )
    parser.add_argument(
        "--footprint",
        help="Render a single footprint by reference designator (drops board-level layers)",
    )
    parser.add_argument(
        "--assembly",
        action="store_true",
        help="Overlay assembly designators on top of shaded 3D component art",
    )
    parser.add_argument(
        "--doc",
        "--pcbdoc",
        dest="pcbdoc",
        help="Select a specific .kicad_pcb board filename or stem inside a project",
    )
    variants = parser.add_mutually_exclusive_group()
    variants.add_argument(
        "--variant",
        help="Render a single named assembly variant from .kicad_pro",
    )
    variants.add_argument(
        "--all-variants",
        action="store_true",
        help="Render every assembly variant declared in .kicad_pro",
    )
    colors = parser.add_mutually_exclusive_group()
    colors.add_argument(
        "--theme",
        choices=list(THEMES),
        help="Built-in soldermask/silkscreen color preset (overrides config mask & silk colors)",
    )
    colors.add_argument(
        "--soldermask-color",
        help="Explicit soldermask color ('auto' or #RRGGBB) with auto-contrasting silkscreen",
    )
    parser.add_argument(
        "--config",
        type=Path,
        help="Path to toon.config JSON/JSONC file (default: <board_dir>/toon.config)",
    )
    parser.add_argument(
        "--write-config",
        type=Path,
        help="Write the resolved toon.config JSON file and exit without rendering",
    )
    parser.add_argument(
        "--embedded-only",
        action="store_true",
        help="Resolve only kicad-embed:// STEP models; skip external KiCad library paths",
    )
    parser.add_argument(
        "--workers",
        type=_workers,
        default=4,
        help="Parallel Geometer worker count (1-64, default: 4)",
    )
    add_cache_arguments(parser)
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(parser, live_help="Render Toon SVGs from the open KiCad PCB snapshot over IPC")
    parser.add_argument(
        "--timings",
        type=Path,
        help="Write a JSON timing breakdown report to this file path",
    )
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=argparse.SUPPRESS,
        help="disable ANSI colors and animated spinners",
    )
    parser.set_defaults(handler=cmd_toon)
    return parser
