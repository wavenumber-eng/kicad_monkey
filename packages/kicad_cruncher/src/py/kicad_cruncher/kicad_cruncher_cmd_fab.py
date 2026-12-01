"""``kcr fab`` (aliases ``gerbz``, ``ipc2581``) — analytic fabrication outputs from ``KiCadFabView``.

Writes Gerber X2/X1 + Excellon NC Drill, optional IPC-2581 Rev B ``.cvg``,
optional Pick-and-Place / BOM CSV, optional pure-Python Micro-STEP, and
optional ``vdoc`` baking through :meth:`kicad_monkey.KiCadPcb.fab`.
"""

from __future__ import annotations

import argparse
import json
import logging
import re
import shutil
import time
from collections import Counter
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any

from colorama import Fore, Style
from kicad_monkey import KiCadPcb
from kicad_monkey.fab.virtual import (
    BakeVirtualLayersOptions,
    canonical_virtual_layer_key,
    detect_user_layer_collisions,
    is_virtual_layer_key,
    virtual_layer_spec,
)

from kicad_cruncher._cruncher_console import CruncherUI, _SpinnerHandle, format_size
from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import _resolve_project_pcb
from kicad_cruncher.kicad_cruncher_common import resolve_output_dir
from kicad_cruncher.kicad_cruncher_fab_config import (
    FAB_CONFIG_FILENAME,
    FabSettings,
    default_virtual_layer_keys,
    load_fab_config,
    resolve_fab_settings,
    write_fab_config_template,
)
from kicad_cruncher.kicad_cruncher_virtual_layers_config import (
    build_virtual_layer_options,
)

if TYPE_CHECKING:
    from kicad_monkey.fab import FabFile, FabOutput
    from kicad_monkey.fab.virtual import HlrProjectedGeometry
    from kicad_monkey.fab_view_contracts.generated import FabDiagnostic, FabLayer


class _InMemoryAssemblyHlrCache:
    """Per-run HLR projection cache shared across assembly outlines, designators, IPC-2581, and bake."""

    def __init__(self) -> None:
        self._entries: dict[
            tuple[str, str, tuple[float, ...]], HlrProjectedGeometry
        ] = {}

    def load(
        self,
        model_hash: str,
        side: str,
        pose_signature: tuple[float, ...],
    ) -> HlrProjectedGeometry | None:
        return self._entries.get((model_hash, side, pose_signature))

    def store(
        self,
        model_hash: str,
        side: str,
        pose_signature: tuple[float, ...],
        geometry: HlrProjectedGeometry,
    ) -> None:
        self._entries[(model_hash, side, pose_signature)] = geometry

log = logging.getLogger(__name__)

FAB_REPORT_SCHEMA = "kicad_cruncher.fab_report.a0"
DEFAULT_EXAMPLES = 3

_OUR_GERBER = re.compile(
    r"G(?:[TB][LOPS]\d*|KO|M\d*|P(?:\d+[TB]?|L?[TB])|[GD]\d+|CU|[DCLRA][TB]|AD[TB]|\d+|BR)",
    re.IGNORECASE,
)
_VIRTUAL_ROLES = frozenset(
    {
        "cutouts",
        "pin1",
        "diodes",
        "capacitors",
        "inductors",
        "resistors",
        "assembly_drawing",
        "pad_labels",
    }
)
_COL_EXT_MIN = 7
_COL_LAYER_MIN = 28
_COL_STATUS = 11
_MESSAGE_CHARS = 240


@dataclass(frozen=True, slots=True)
class _FabTableStyle:
    """Column widths and ACR-aligned ANSI styling for ``kcr fab`` layer tables."""

    ui: CruncherUI
    ext_w: int = _COL_EXT_MIN
    layer_w: int = _COL_LAYER_MIN

    def dim(self, text: str) -> str:
        return self.ui.paint(text, Style.DIM)

    def warning(self, text: str) -> str:
        return self.ui.paint(text, Fore.YELLOW)

    def error(self, text: str) -> str:
        return self.ui.paint(text, Fore.RED, Style.BRIGHT)

    def ext(self, text: str, *, kind: str = "physical") -> str:
        padded = f"{text:<{self.ext_w}}"
        if kind == "virtual":
            return self.ui.paint(padded, Fore.MAGENTA, Style.BRIGHT)
        if kind == "drill":
            return self.ui.paint(padded, Fore.YELLOW, Style.BRIGHT)
        if kind == "ipc2581":
            return self.ui.paint(padded, Fore.BLUE, Style.BRIGHT)
        return self.ui.paint(padded, Fore.CYAN)

    def layer_name(self, text: str, *, empty: bool = False) -> str:
        padded = f"{text:<{self.layer_w}}"
        return self.dim(padded) if empty else padded

    def status(self, text: str) -> str:
        padded = f"{text:<{_COL_STATUS}}"
        if text == "written":
            return self.ui.paint(padded, Fore.GREEN)
        if text == "empty":
            return self.ui.paint(padded, Style.DIM)
        if text == "partial":
            return self.ui.paint(padded, Fore.YELLOW)
        if text == "unavailable":
            return self.ui.paint(padded, Fore.RED)
        return padded

    def emit_header(self) -> None:
        if self.ui.quiet:
            return
        hdr = (
            f"  {'EXT':<{self.ext_w}}  {'LAYER':<{self.layer_w}}  "
            f"{'STATUS':<{_COL_STATUS}}  {'COUNT':>14}"
        )
        rule = (
            f"  {'-' * self.ext_w}  {'-' * self.layer_w}  "
            f"{'-' * _COL_STATUS}  {'-' * 14}"
        )
        self.ui.write_line(self.dim(hdr))
        self.ui.write_line(self.dim(rule))


def _split_csv(values: Sequence[str] | None) -> list[str]:
    out: list[str] = []
    if not values:
        return out
    for raw in values:
        for piece in raw.split(","):
            tok = piece.strip()
            if tok:
                out.append(tok)
    return out


def _resolve_pcb_input(file_arg: str | None, doc_arg: str | None) -> Path:
    if file_arg:
        candidate = Path(file_arg).resolve()
        if not candidate.is_file():
            raise FileNotFoundError(f"Input file not found: {candidate}")
    else:
        cwd = Path.cwd()
        projects = sorted(cwd.glob("*.kicad_pro"))
        boards = sorted(cwd.glob("*.kicad_pcb"))
        choices = projects or boards
        if len(choices) != 1:
            raise ValueError(
                "Specify a .kicad_pcb or .kicad_pro file, or run in a folder with exactly one"
            )
        candidate = choices[0].resolve()

    suffix = candidate.suffix.lower()
    if suffix == ".kicad_pro":
        return _resolve_project_pcb(candidate, doc_arg)
    if suffix == ".kicad_pcb":
        return candidate
    raise ValueError(
        f"Unsupported input file {candidate.name!r}; expected .kicad_pcb or .kicad_pro"
    )


def _resolve_fab_config(
    *,
    pcb_path: Path,
    config_arg: str | None,
    dry_run: bool,
) -> tuple[FabSettings, Path | None, bool]:
    if config_arg:
        cfg_path = Path(config_arg).resolve()
        if not cfg_path.is_file():
            raise FileNotFoundError(f"Config file not found: {cfg_path}")
        return resolve_fab_settings(load_fab_config(cfg_path)), cfg_path, False

    sibling = pcb_path.parent / FAB_CONFIG_FILENAME
    if sibling.is_file():
        return resolve_fab_settings(load_fab_config(sibling)), sibling, False

    if not dry_run:
        created = write_fab_config_template(sibling, force=False)
        return resolve_fab_settings(load_fab_config(created)), created, True
    return FabSettings(), None, False


def _resolve_virtual_keys(
    *,
    settings: FabSettings,
    config_keys: tuple[str, ...] | None,
    cli_keys: Sequence[str] | None,
    no_virtual_layers: bool,
) -> tuple[str, ...]:
    if no_virtual_layers:
        return ()
    if cli_keys:
        resolved: list[str] = []
        for raw in _split_csv(cli_keys):
            canon = canonical_virtual_layer_key(raw)
            if canon is None:
                raise ValueError(f"Unknown virtual layer key: {raw!r}")
            if canon not in resolved:
                resolved.append(canon)
        return tuple(resolved)
    if config_keys is not None:
        return tuple(canonical_virtual_layer_key(k) or k for k in config_keys)
    return default_virtual_layer_keys(settings.virtual_layers)


def _unlink_prior_report_files(
    target_dir: Path, prior_report: Path, section: str
) -> None:
    if not prior_report.is_file() or not target_dir.is_dir():
        return
    try:
        payload = json.loads(prior_report.read_text(encoding="utf-8"))
        outputs = payload.get("outputs")
        sec = outputs.get(section) if isinstance(outputs, dict) else None
        files = sec.get("files") if isinstance(sec, dict) else None
        if not isinstance(files, list):
            return
        for row in files:
            name = row.get("name") if isinstance(row, dict) else None
            if (
                isinstance(name, str)
                and name
                and "/" not in name
                and "\\" not in name
            ):
                candidate = target_dir / name
                if candidate.is_file():
                    candidate.unlink()
    except (OSError, ValueError):
        pass


def _remove_earlier_gerbers(
    gerber_dir: Path, stem: str, prior_report: Path
) -> None:
    """Clean this board's earlier Gerbers (including custom extensions recorded
    in its prior fab report) so re-runs overwrite cleanly without stale layers."""
    if not gerber_dir.is_dir():
        return
    _unlink_prior_report_files(gerber_dir, prior_report, "gerbers")
    stem_cf = stem.casefold()
    for path in gerber_dir.iterdir():
        if (
            path.is_file()
            and path.stem.casefold() == stem_cf
            and _OUR_GERBER.fullmatch(path.suffix[1:])
        ):
            path.unlink()


def _remove_earlier_drills(
    drill_dir: Path, stem: str, prior_report: Path
) -> None:
    """Clean this board's earlier NC drill files before writing the new set."""
    if not drill_dir.is_dir():
        return
    _unlink_prior_report_files(drill_dir, prior_report, "nc_drill")
    prefix_cf = f"{stem}-".casefold()
    stem_cf = stem.casefold()
    for path in drill_dir.iterdir():
        if not path.is_file():
            continue
        suf = path.suffix.upper()
        if not (suf.startswith(".TX") or suf == ".DRL"):
            continue
        name_cf = path.name.casefold()
        if name_cf.startswith(prefix_cf) or path.stem.casefold() == stem_cf:
            path.unlink()


def _layer_display_name(
    fobj: FabFile, view_layers: Mapping[str, FabLayer]
) -> str:
    if fobj.role == "profile":
        return "Board profile"
    if fobj.key is not None:
        row = view_layers.get(fobj.key)
        if row is not None and row.name:
            return str(row.name)
        if is_virtual_layer_key(fobj.key):
            return virtual_layer_spec(fobj.key).name
        if fobj.key.upper().startswith("MECHANICAL"):
            return f"Mechanical {fobj.key[10:]}"
        return fobj.key
    return fobj.role or fobj.name


def _found_summary(gerbers: FabOutput) -> str:
    roles = Counter(file.role or "" for file in gerbers.values())
    virtual_count = sum(roles[role] for role in _VIRTUAL_ROLES)
    derived = {
        "mechanical",
        "keepout",
        "profile",
        "pad_master",
        "drill_guide",
        "drill_drawing",
        *_VIRTUAL_ROLES,
    }
    output_layers = sum(count for role, count in roles.items() if role not in derived)
    parts = [f"found {output_layers} output layer{'' if output_layers == 1 else 's'}"]
    if roles["mechanical"]:
        parts.append(f"{roles['mechanical']} mechanical")
    if roles["pad_master"]:
        parts.append(
            f"{roles['pad_master']} pad master{'' if roles['pad_master'] == 1 else 's'}"
        )
    if roles["drill_guide"]:
        parts.append(
            f"{roles['drill_guide']} drill pair{'' if roles['drill_guide'] == 1 else 's'}"
        )
    if virtual_count:
        parts.append(f"{virtual_count} virtual")
    return ", ".join(parts)


def _short_msg(message: object) -> str:
    text = str(message).replace("\n", " ").strip()
    return text if len(text) <= _MESSAGE_CHARS else text[: _MESSAGE_CHARS - 3] + "..."


def _emit_diagnostics(
    diagnostics: Sequence[FabDiagnostic],
    examples: int,
    style: _FabTableStyle,
    error_codes: Counter[str],
    warning_codes: Counter[str],
) -> None:
    grouped: dict[tuple[str, str], list[FabDiagnostic]] = {}
    for item in diagnostics:
        sev = str(item.severity)
        code = str(item.code)
        if sev == "error":
            error_codes[code] += 1
            grouped.setdefault((sev, code), []).append(item)
        elif sev == "warning":
            warning_codes[code] += 1
            grouped.setdefault((sev, code), []).append(item)
    if style.ui.quiet or not grouped:
        return
    indent = " " * style.ext_w
    for (sev, code), items in grouped.items():
        tag = style.error(sev) if sev == "error" else style.warning(sev)
        style.ui.write_line(f"  {indent}  {tag} {code} x{len(items)}")
        for item in items[: max(0, examples)]:
            src = item.source if isinstance(item.source, str) and item.source else "-"
            style.ui.write_line(
                f"  {indent}    {style.dim(f'{src}: {_short_msg(item.message)}')}"
            )


def _emit_gerber_row(
    fobj: FabFile,
    layer_name: str,
    examples: int,
    style: _FabTableStyle,
    error_codes: Counter[str],
    warning_codes: Counter[str],
) -> None:
    ext = fobj.name.rsplit(".", 1)[-1] if "." in fobj.name else fobj.name
    is_empty = fobj.status == "empty"
    kind = "virtual" if (fobj.role or "") in _VIRTUAL_ROLES else "physical"
    items_txt = "-" if fobj.count is None else str(fobj.count)
    count_col = f"{items_txt:>8} items"
    if not style.ui.quiet:
        style.ui.write_line(
            f"  {style.ext(ext, kind=kind)}  "
            f"{style.layer_name(layer_name, empty=is_empty)}  "
            f"{style.status(fobj.status)}  "
            f"{style.dim(count_col) if is_empty else count_col}"
        )
        if fobj.cause:
            style.ui.write_line(
                f"  {' ' * style.ext_w}  cause: {style.warning(str(fobj.cause))}"
            )
    _emit_diagnostics(fobj.diagnostics, examples, style, error_codes, warning_codes)


def _make_progress_callback(
    ui: CruncherUI, spin: _SpinnerHandle | None
):
    def _progress(message: str) -> None:
        if ui.quiet:
            return
        if ui.interactive and spin is not None:
            spin.update(message)
        else:
            ui.write_line(f"  {ui.paint(message, Fore.MAGENTA)}")

    return _progress


def cmd_fab(args: argparse.Namespace) -> int:
    """Execute ``kcr fab`` / ``kcr gerbz`` / ``kcr ipc2581``."""
    from kicad_cruncher.kicad_cruncher_live_ipc import LiveIpcError, live_pcb_read_context

    ui = CruncherUI.from_args(args)
    if getattr(args, "live", False) and getattr(args, "bake", False):
        ui.step_err("Fab:", "--bake cannot be combined with --live; use `kcr vdoc --live --reload`")
        return 1
    try:
        with live_pcb_read_context(args, client_name="kcr-fab"):
            return _cmd_fab_body(args, ui)
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        log.error(str(exc))
        ui.step_err("Fab live error:", str(exc))
        return 1


def _cmd_fab_body(args: argparse.Namespace, ui: CruncherUI) -> int:
    t0 = time.perf_counter()

    if bool(getattr(args, "init_config", False)):
        target = (
            Path(args.config).resolve()
            if getattr(args, "config", None)
            else Path.cwd() / FAB_CONFIG_FILENAME
        )
        written = write_fab_config_template(
            target, force=bool(getattr(args, "force_config", False))
        )
        log.info("Wrote fab config template: %s", written)
        ui.step_ok("Wrote fab config template", target=str(written))
        return 0

    raw_file = getattr(args, "file", None)
    try:
        pcb_path = _resolve_pcb_input(raw_file, getattr(args, "pcbdoc", None))
        settings, cfg_path, created_cfg = _resolve_fab_config(
            pcb_path=pcb_path,
            config_arg=getattr(args, "config", None),
            dry_run=bool(getattr(args, "dry_run", False)),
        )
    except (FileNotFoundError, ValueError) as exc:
        log.error(str(exc))
        ui.step_err("Fab input error:", str(exc))
        return 1

    invoked = str(getattr(args, "_invoked_alias", "fab") or "fab").lower()
    command_title = {
        "gerbz": "Gerbers",
        "ipc2581": "IPC-2581",
    }.get(invoked, "Fab")

    raw_output = getattr(args, "output", None)
    output_root = resolve_output_dir(Path(raw_output) if raw_output else None, "fab")
    header_rows: list[tuple[str, str]] = []
    if raw_file:
        header_rows.append(("Board", str(pcb_path)))
    header_rows.append(("Output", str(output_root)))
    if cfg_path is not None:
        header_rows.append(("Config", str(cfg_path)))
    ui.header(
        command_title,
        pcb_path.name,
        rows=header_rows,
        auto_detected=pcb_path.name if not raw_file else None,
    )

    if created_cfg and cfg_path is not None:
        log.info("Created default fab config: %s", cfg_path)
        ui.step_info("Created config template:", str(cfg_path))

    want_gerbers = settings.gerbers.enabled
    want_drill = settings.nc_drill.enabled
    want_ipc2581 = settings.ipc2581.enabled
    want_pnp = settings.pnp.enabled
    want_bom = settings.bom.enabled
    want_micro_step = settings.micro_step.enabled
    want_bake = bool(getattr(args, "bake", False)) or settings.bake_to_pcb.enabled

    if invoked == "ipc2581":
        want_gerbers = bool(getattr(args, "gerbers", False))
        want_drill = bool(getattr(args, "gerbers", False))
        want_ipc2581 = True
    elif invoked == "gerbz":
        want_gerbers = True
        want_drill = True

    if bool(getattr(args, "gerbers", False)):
        want_gerbers = True
        want_drill = True
    if bool(getattr(args, "no_gerbers", False)):
        want_gerbers = False
        want_drill = False
    if bool(getattr(args, "ipc2581", False)):
        want_ipc2581 = True
    if bool(getattr(args, "pnp", False)):
        want_pnp = True
    if bool(getattr(args, "bom", False)):
        want_bom = True
    if bool(getattr(args, "micro_step", False)):
        want_micro_step = True

    no_vl = bool(getattr(args, "no_virtual_layers", False))
    cli_vl = getattr(args, "virtual_layers", None)
    try:
        gerber_vkeys = _resolve_virtual_keys(
            settings=settings,
            config_keys=settings.gerbers.virtual_layers,
            cli_keys=cli_vl,
            no_virtual_layers=no_vl,
        )
        ipc_vkeys = _resolve_virtual_keys(
            settings=settings,
            config_keys=settings.ipc2581.virtual_layers,
            cli_keys=cli_vl,
            no_virtual_layers=no_vl,
        )
    except ValueError as exc:
        log.error(str(exc))
        ui.step_err("Virtual layer error:", str(exc))
        return 1

    variant = getattr(args, "variant", None)
    stem = getattr(args, "stem", None) or pcb_path.stem
    dry_run = bool(getattr(args, "dry_run", False))
    examples = int(getattr(args, "examples", DEFAULT_EXAMPLES))
    report_path = output_root / f"{stem}.fab-report.json"

    t_load = time.perf_counter()
    with ui.spinner(f"Loading {pcb_path.name}..."):
        pcb = KiCadPcb.from_file(pcb_path)
        fab = pcb.fab(variant=variant, stem=stem)
        view_layers = {row.key: row for row in fab.view().layers()}
    ui.step_ok("Loaded board", pcb_path.name, elapsed_s=time.perf_counter() - t_load)

    ui.section("Outputs", f"{stem}{' (dry-run)' if dry_run else ''}")
    report: dict[str, Any] = {
        "schema": FAB_REPORT_SCHEMA,
        "board": str(pcb_path),
        "stem": stem,
        "config": str(cfg_path) if cfg_path else None,
        "variant": variant,
        "dry_run": dry_run,
        "outputs": {},
    }
    total_files = 0
    layer_statuses: Counter[str] = Counter()
    error_codes: Counter[str] = Counter()
    warning_codes: Counter[str] = Counter()
    omitted_notes: list[str] = []
    hlr_cache = _InMemoryAssemblyHlrCache()
    style = _FabTableStyle(ui=ui)
    printed_header = False

    if want_gerbers:
        t_step = time.perf_counter()
        gerber_kwargs: dict[str, Any] = {
            "x2_attributes": settings.gerbers.x2_attributes,
            "datum": settings.gerbers.datum,
            "decimal_digits": settings.gerbers.decimal_digits,
            "stem": stem,
            "pad_masters": settings.gerbers.pad_masters,
            "drill_guide": settings.gerbers.drill_guide,
            "drill_drawing": settings.gerbers.drill_drawing,
            "keepout": settings.gerbers.keepout,
            "profile": settings.gerbers.profile,
            "profile_cutouts": settings.gerbers.profile_cutouts and not no_vl,
            "extensions": dict(settings.gerbers.extensions),
            "virtual_layers": gerber_vkeys,
        }
        if settings.gerbers.mechanical_layers is not None:
            gerber_kwargs["mechanical_layers"] = settings.gerbers.mechanical_layers
        with ui.spinner(
            f"Generating Gerbers for {pcb_path.name}...", log_when_plain=False
        ) as spin:
            vopts = build_virtual_layer_options(
                settings.virtual_layers,
                hlr_cache=hlr_cache,
                progress=_make_progress_callback(ui, spin),
            )
            gerber_out = fab.to_gerbers(virtual_options=vopts, **gerber_kwargs)
            gerber_dir = output_root / "gerbers"
            if not dry_run:
                gerber_dir.mkdir(parents=True, exist_ok=True)
                _remove_earlier_gerbers(gerber_dir, stem, report_path)
                gerber_out.write(gerber_dir, overwrite=True)

        gerber_secs = time.perf_counter() - t_step
        ui.step_ok(
            "Gerbers",
            _found_summary(gerber_out),
            target="gerbers/",
            elapsed_s=gerber_secs,
        )

        layer_entries = [
            (fobj, _layer_display_name(fobj, view_layers), fname.rsplit(".", 1)[-1])
            for fname, fobj in gerber_out.items()
        ]
        if layer_entries:
            ext_w = max(_COL_EXT_MIN, *(len(ext) for _, _, ext in layer_entries))
            layer_w = max(
                _COL_LAYER_MIN, *(len(lname) for _, lname, _ in layer_entries)
            )
            style = _FabTableStyle(ui=ui, ext_w=ext_w, layer_w=layer_w)
            style.emit_header()
            printed_header = True

        written_files: list[dict[str, Any]] = []
        for fobj, lname, _ext in layer_entries:
            layer_statuses[fobj.status] += 1
            _emit_gerber_row(fobj, lname, examples, style, error_codes, warning_codes)
            written_files.append(
                {
                    "name": fobj.name,
                    "key": fobj.key,
                    "layer": lname,
                    "role": fobj.role,
                    "status": fobj.status,
                    "count": fobj.count,
                    "bytes": len(fobj.data),
                }
            )
        for om in gerber_out.omitted:
            omitted_notes.append(f"not written: {om.output} ({om.files}): {om.reason}")

        report["outputs"]["gerbers"] = {
            "folder": str(gerber_dir),
            "status": gerber_out.status,
            "file_count": len(written_files),
            "files": written_files,
        }
        total_files += len(written_files)
        log.info("Gerbers (%s): %d file(s) -> %s", stem, len(written_files), gerber_dir)

    if want_drill:
        t_step = time.perf_counter()
        if not printed_header:
            style.emit_header()
            printed_header = True
        with ui.spinner(
            f"Generating NC Drill for {pcb_path.name}...", log_when_plain=False
        ):
            drill_out = fab.to_nc_drill(
                stem=stem,
                datum=settings.nc_drill.datum,
                decimal_digits=settings.nc_drill.decimal_digits,
                board_edge_rout=settings.nc_drill.board_edge_rout,
            )
            drill_dir = output_root / "gerbers"
            if not dry_run:
                drill_dir.mkdir(parents=True, exist_ok=True)
                _remove_earlier_drills(drill_dir, stem, report_path)
                drill_out.write(drill_dir, overwrite=True)

        drill_secs = time.perf_counter() - t_step
        drill_files = [
            {
                "name": name,
                "role": f.role,
                "plated": f.plated,
                "span": list(f.span) if f.span else None,
                "count": f.count or 0,
                "bytes": len(f.data),
            }
            for name, f in drill_out.items()
        ]
        total_holes = sum(int(item["count"]) for item in drill_files)
        if not ui.quiet:
            count_col = f"{total_holes:8d} holes"
            ui.write_line(
                f"  {style.ext('NC', kind='drill')}  "
                f"{style.layer_name('Excellon NC drill')}  "
                f"{style.status(drill_out.status)}  "
                f"{count_col}  {style.dim(f'{drill_secs:.2f} s')}"
            )
            if drill_files:
                max_name = max(len(str(item["name"])) for item in drill_files)
                indent = " " * style.ext_w
                for item in drill_files:
                    holes = int(item["count"])
                    line = f"{str(item['name']):<{max_name}}  {holes:5d} holes"
                    ui.write_line(f"  {indent}  {style.dim(line)}")
        _emit_diagnostics(drill_out.diagnostics, examples, style, error_codes, warning_codes)

        report["outputs"]["nc_drill"] = {
            "folder": str(drill_dir),
            "status": drill_out.status,
            "files": drill_files,
        }
        total_files += len(drill_out)
        log.info("NC Drill (%s): %d file(s) -> %s", stem, len(drill_out), drill_dir)

    if want_ipc2581:
        t_step = time.perf_counter()
        if not printed_header:
            style.emit_header()
            printed_header = True
        ipc_kwargs: dict[str, Any] = {
            "stem": stem,
            "negative_standoffs": settings.ipc2581.negative_standoffs,
            "virtual_layers": ipc_vkeys,
        }
        if settings.ipc2581.document_layers is not None:
            ipc_kwargs["document_layers"] = settings.ipc2581.document_layers
        with ui.spinner(
            f"Generating IPC-2581B for {pcb_path.name}...", log_when_plain=False
        ) as spin:
            vopts_ipc = build_virtual_layer_options(
                settings.virtual_layers,
                hlr_cache=hlr_cache,
                progress=_make_progress_callback(ui, spin),
            )
            ipc_out = fab.to_ipc2581(virtual_options=vopts_ipc, **ipc_kwargs)
            ipc_dir = output_root / "ipc2581"
            if not dry_run:
                ipc_dir.mkdir(parents=True, exist_ok=True)
                ipc_out.write(ipc_dir, overwrite=True)

        ipc_secs = time.perf_counter() - t_step
        for fobj in ipc_out.values():
            if not ui.quiet:
                kb = len(fobj.data) / 1024.0
                size_col = f"{kb:11.1f} KB"
                ui.write_line(
                    f"  {style.ext('IPC2581', kind='ipc2581')}  "
                    f"{style.layer_name('IPC-2581B (.cvg)')}  "
                    f"{style.status(fobj.status)}  "
                    f"{size_col}  {style.dim(f'{ipc_secs:.2f} s')}"
                )
                ui.write_line(f"  {' ' * style.ext_w}  {style.dim(fobj.name)}")
            _emit_diagnostics(fobj.diagnostics, examples, style, error_codes, warning_codes)

        report["outputs"]["ipc2581"] = {
            "folder": str(ipc_dir),
            "status": ipc_out.status,
            "files": [
                {"name": name, "count": f.count, "bytes": len(f.data)}
                for name, f in ipc_out.items()
            ],
        }
        total_files += len(ipc_out)
        log.info("IPC-2581 (%s): %d file(s) -> %s", stem, len(ipc_out), ipc_dir)

    if want_pnp:
        t_step = time.perf_counter()
        if not printed_header:
            style.emit_header()
            printed_header = True
        pnp_out = fab.to_pnp(units=settings.pnp.units)
        pnp_dir = output_root / "assembly"
        if not dry_run:
            pnp_dir.mkdir(parents=True, exist_ok=True)
            pnp_out.write(pnp_dir, overwrite=True)
        pnp_secs = time.perf_counter() - t_step
        for fobj in pnp_out.values():
            if not ui.quiet:
                cnt = "-" if fobj.count is None else str(fobj.count)
                count_col = f"{cnt:>9} rows"
                ui.write_line(
                    f"  {style.ext('PNP', kind='physical')}  "
                    f"{style.layer_name('Pick and Place (.csv)')}  "
                    f"{style.status(fobj.status)}  "
                    f"{count_col}  {style.dim(f'{pnp_secs:.2f} s')}"
                )
                ui.write_line(f"  {' ' * style.ext_w}  {style.dim(fobj.name)}")
        report["outputs"]["pnp"] = {
            "folder": str(pnp_dir),
            "files": [{"name": k, "count": v.count} for k, v in pnp_out.items()],
        }
        total_files += len(pnp_out)

    if want_bom:
        t_step = time.perf_counter()
        if not printed_header:
            style.emit_header()
            printed_header = True
        bom_out = fab.to_bom()
        bom_dir = output_root / "assembly"
        if not dry_run:
            bom_dir.mkdir(parents=True, exist_ok=True)
            bom_out.write(bom_dir, overwrite=True)
        bom_secs = time.perf_counter() - t_step
        for fobj in bom_out.values():
            if not ui.quiet:
                cnt = "-" if fobj.count is None else str(fobj.count)
                count_col = f"{cnt:>9} rows"
                ui.write_line(
                    f"  {style.ext('BOM', kind='physical')}  "
                    f"{style.layer_name('Bill of Materials (.csv)')}  "
                    f"{style.status(fobj.status)}  "
                    f"{count_col}  {style.dim(f'{bom_secs:.2f} s')}"
                )
                ui.write_line(f"  {' ' * style.ext_w}  {style.dim(fobj.name)}")
        report["outputs"]["bom"] = {
            "folder": str(bom_dir),
            "files": [{"name": k, "count": v.count} for k, v in bom_out.items()],
        }
        total_files += len(bom_out)

    if want_micro_step:
        from kicad_monkey.fab._fab_micro_step import FabMicroStepOptions

        t_step = time.perf_counter()
        if not printed_header:
            style.emit_header()
            printed_header = True
        step_dir = output_root / "step"
        step_path = step_dir / f"{stem}__micro.step"
        if not dry_run:
            step_dir.mkdir(parents=True, exist_ok=True)
            layer_key = (
                settings.micro_step.layers[0]
                if settings.micro_step.layers
                else "TOP"
            )
            ms_opts = FabMicroStepOptions(
                layer_key=layer_key,
                outline_mode=(
                    "solid" if settings.micro_step.include_board_outline else "none"
                ),
                drill_mode="overlay" if settings.micro_step.include_drills else "none",
            )
            with ui.spinner("Generating Micro-STEP...", log_when_plain=False):
                ms_res = fab.to_micro_step(step_path, options=ms_opts)
            step_secs = time.perf_counter() - t_step
            step_bytes = step_path.stat().st_size
            report["outputs"]["micro_step"] = {
                "path": str(step_path),
                "solids": ms_res.solid_count,
                "bytes": step_bytes,
            }
            total_files += 1
            log.info(
                "Micro-STEP (%s): %d solid(s) -> %s", stem, ms_res.solid_count, step_path
            )
            if not ui.quiet:
                count_col = f"{ms_res.solid_count:7d} solids"
                ui.write_line(
                    f"  {style.ext('STEP', kind='physical')}  "
                    f"{style.layer_name('Micro-STEP (.step)')}  "
                    f"{style.status('written')}  "
                    f"{count_col}  {style.dim(f'{format_size(step_bytes)}  {step_secs:.2f} s')}"
                )
                ui.write_line(f"  {' ' * style.ext_w}  {style.dim(step_path.name)}")

    if want_bake:
        t_step = time.perf_counter()
        layer_map = settings.bake_to_pcb.layers or None
        bake_keys = (
            tuple(layer_map.keys()) if layer_map else BakeVirtualLayersOptions().layers
        )
        collisions = detect_user_layer_collisions(pcb, bake_keys, layer_map=layer_map)
        if collisions and not bool(getattr(args, "force_bake", False)):
            msg = ", ".join(f"{c.kicad_layer} ({c.virtual_key})" for c in collisions)
            log.error(
                "Occupied KiCad user layer(s) blocked --bake: %s (use --force-bake to override)",
                msg,
            )
            ui.step_err(
                "Occupied user layer(s) blocked --bake:", f"{msg} (use --force-bake)"
            )
            return 1
        vopts_bake = build_virtual_layer_options(
            settings.virtual_layers,
            hlr_cache=hlr_cache,
        )
        bake_report = pcb.bake_virtual_layers(
            BakeVirtualLayersOptions(
                layers=bake_keys,
                layer_map=layer_map,
                virtual_options=vopts_bake,
                clear_existing=settings.bake_to_pcb.clear_existing,
                force=bool(getattr(args, "force_bake", False)),
            ),
            variant=variant,
        )
        if not dry_run:
            if settings.bake_to_pcb.backup:
                backup_path = pcb_path.with_name(pcb_path.name + ".bak")
                shutil.copy2(pcb_path, backup_path)
            pcb.save(pcb_path)
        report["outputs"]["bake"] = {
            "layers": [
                {
                    "virtual_key": lr.virtual_key,
                    "kicad_layer": lr.kicad_layer,
                    "written": lr.items_written,
                    "cleared": lr.removed_previous,
                }
                for lr in bake_report.layers
            ]
        }
        baked_items = sum(lr.items_written for lr in bake_report.layers)
        ui.step_ok(
            "Baked vdoc",
            f"{len(bake_report.layers)} layer(s), {baked_items} item(s)",
            target=pcb_path.name,
            elapsed_s=time.perf_counter() - t_step,
        )

    if not ui.quiet:
        for title, codes in (("left out", error_codes), ("warnings", warning_codes)):
            if codes:
                text = ", ".join(f"{code} x{count}" for code, count in codes.most_common())
                styled_title = style.error(title) if title == "left out" else style.warning(title)
                ui.write_line(f"  {styled_title}: {text}")
        for note in omitted_notes:
            ui.write_line(f"  {style.dim(note)}")

    elapsed = time.perf_counter() - t0
    report["seconds"] = round(elapsed, 4)
    report["error_codes"] = dict(error_codes.most_common())
    report["warning_codes"] = dict(warning_codes.most_common())
    if not dry_run:
        output_root.mkdir(parents=True, exist_ok=True)
        report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        log.info("Wrote fab report: %s", report_path)

    status_bits = [
        f"{count} {st_name}" for st_name, count in sorted(layer_statuses.items())
    ]
    files_desc = f"{total_files} file(s){' (dry-run)' if dry_run else ' written'}"
    if status_bits:
        files_desc = f"{files_desc} ({', '.join(status_bits)})"

    kv_rows: list[tuple[str, str]] = [
        ("Output", str(output_root)),
        ("Files", files_desc),
    ]
    if not dry_run:
        kv_rows.append(("Report", str(report_path)))
    ui.summary_banner(
        command_title,
        "dry-run complete" if dry_run else "complete",
        elapsed_s=elapsed,
        ok=not error_codes,
        kv_rows=kv_rows,
    )
    return 0


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> None:
    """Register ``fab`` (with aliases ``gerbz``, ``ipc2581``) on the CLI parser."""
    parser = subparsers.add_parser(
        "fab",
        aliases=["gerbz", "ipc2581"],
        help="Generate Gerber X2/X1, NC Drill, IPC-2581B, virtual fab layers, and Micro-STEP",
        description=(
            "Generate analytic fabrication outputs directly from KiCadFabView: "
            "Gerber X2/X1, Excellon NC drill, IPC-2581 Rev B, Pick-and-Place, BOM, "
            "pure-Python Micro-STEP, and all 17 virtual fab layers."
        ),
    )
    parser.add_argument(
        "file",
        nargs="?",
        help="Input .kicad_pcb or .kicad_pro (auto-detects single board/project in cwd)",
    )
    parser.add_argument(
        "--doc", dest="pcbdoc", help="Board filename/stem when input is .kicad_pro"
    )
    parser.add_argument("--config", help=f"Path to {FAB_CONFIG_FILENAME}")
    parser.add_argument(
        "--init-config",
        action="store_true",
        help=f"Write a commented default {FAB_CONFIG_FILENAME} template and exit",
    )
    parser.add_argument(
        "--force-config",
        action="store_true",
        help="Overwrite an existing config file when used with --init-config",
    )
    parser.add_argument(
        "-o", "--output", help="Output directory (default: ./output/fab)"
    )
    parser.add_argument("--stem", help="Override output filename stem")
    parser.add_argument("--variant", help="Board assembly variant name")
    parser.add_argument(
        "--gerbers", action="store_true", help="Enable Gerber + NC Drill outputs"
    )
    parser.add_argument(
        "--no-gerbers", action="store_true", help="Disable Gerber + NC Drill outputs"
    )
    parser.add_argument(
        "--ipc2581", action="store_true", help="Enable IPC-2581 Rev B (.cvg) output"
    )
    parser.add_argument(
        "--pnp", action="store_true", help="Enable Pick-and-Place CSV output"
    )
    parser.add_argument("--bom", action="store_true", help="Enable BOM CSV output")
    parser.add_argument(
        "--micro-step", action="store_true", help="Enable pure-Python Micro-STEP output"
    )
    parser.add_argument(
        "--virtual-layers",
        action="append",
        help="Comma-separated canonical virtual layer keys to emit (e.g. CUTOUTS,PIN1_TOP,DIODES_TOP)",
    )
    parser.add_argument(
        "--no-virtual-layers",
        action="store_true",
        help="Disable all virtual layers and profile cutout callouts",
    )
    parser.add_argument(
        "--bake",
        action="store_true",
        help="Also bake configured virtual layers onto KiCad User.* layers in the board",
    )
    parser.add_argument(
        "--force-bake",
        action="store_true",
        help="Overwrite occupied KiCad User.* layers when --bake is set",
    )
    parser.add_argument(
        "--examples",
        type=int,
        default=DEFAULT_EXAMPLES,
        help=f"Max diagnostic examples printed per code (default: {DEFAULT_EXAMPLES})",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Compute all outputs and report counts without writing files",
    )
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(parser, live_help="Read the open KiCad PCB snapshot over IPC (no Ctrl+S needed)")
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=argparse.SUPPRESS,
        help="Disable ANSI colors and animated spinners",
    )
    parser.set_defaults(handler=cmd_fab)


__all__ = [
    "FAB_REPORT_SCHEMA",
    "cmd_fab",
    "register_parser",
]
