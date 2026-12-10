"""Footprint-library (``.kicad_mod`` / ``.pretty``) runner for ``kcr vdoc``.

Shares the exact same cleanup engine (``kicad_cruncher_pcb_clean``), config
resolution (``vdoc.jsonc`` / ``fab.jsonc``), and ``KiCadFabView`` virtual-layer
pipeline (``bake_virtual_layers_to_footprint``) as board ``vdoc``, while
exposing deterministic batch filtering, single-footprint polarity overrides,
``--clean-only``, ``--dry-run``, ``-o OUTPUT``, and machine-readable ``--json``
output for agent workflows.
"""

from __future__ import annotations

import argparse
import contextlib
import copy
import json
import logging
import os
import shutil
import tempfile
import time
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import Any, Literal

from kicad_monkey import KiCadFootprint
from kicad_monkey.fab.virtual import (
    DEFAULT_FOOTPRINT_VIRTUAL_LAYERS,
    BakeFootprintVirtualLayersOptions,
    HlrProjectedGeometry,
    bake_virtual_layers_to_footprint,
    canonical_footprint_virtual_layer_key,
    detect_footprint_layer_collisions,
    normalize_vdoc_preset,
    resolve_vdoc_preset_layer_map,
)

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_fab_config import (
    FAB_CONFIG_FILENAME,
    load_fab_config,
    resolve_fab_settings,
)
from kicad_cruncher.kicad_cruncher_pcb_clean import (
    apply_pcb_clean_to_footprint,
    build_pcb_clean_config,
    discover_footprint_files,
)
from kicad_cruncher.kicad_cruncher_vdoc_config import (
    VDOC_CONFIG_FILENAME,
    VdocCleanConfig,
    VdocConfig,
    load_vdoc_config,
)
from kicad_cruncher.kicad_cruncher_virtual_layers_config import (
    VirtualLayerSettings,
    build_virtual_layer_options,
    deep_merge_mappings,
    normalize_virtual_layer_raw,
    resolve_virtual_layer_settings,
    virtual_settings_to_raw_dict,
)

log = logging.getLogger(__name__)


class _InMemoryHlrCache:
    """Per-run HLR cache shared across all footprints in a ``.pretty`` batch."""

    def __init__(self) -> None:
        self._store: dict[tuple[str, str, tuple[float, ...]], HlrProjectedGeometry] = {}

    def load(
        self,
        model_hash: str,
        side: Literal["top", "bottom"],
        pose_signature: tuple[float, ...],
    ) -> HlrProjectedGeometry | None:
        return self._store.get((model_hash, side, pose_signature))

    def store(
        self,
        model_hash: str,
        side: Literal["top", "bottom"],
        pose_signature: tuple[float, ...],
        geometry: HlrProjectedGeometry,
    ) -> None:
        self._store[(model_hash, side, pose_signature)] = geometry


@dataclass(slots=True)
class FootprintVdocEntry:
    """Outcome for one processed ``.kicad_mod`` file."""

    input_path: Path
    output_path: Path
    footprint_name: str
    synthetic_designator: str = ""
    model_source: str = "none"
    cleaned_graphics: int = 0
    cleaned_ref_hidden: int = 0
    cleaned_val_hidden: int = 0
    baked_items: int = 0
    baked_by_layer: dict[str, int] = field(default_factory=dict)
    wrote_file: bool = False
    warnings: list[str] = field(default_factory=list)
    error: str | None = None

    @property
    def total_cleaned(self) -> int:
        return self.cleaned_graphics + self.cleaned_ref_hidden + self.cleaned_val_hidden

    def to_dict(self) -> dict[str, Any]:
        return {
            "input": str(self.input_path),
            "output": str(self.output_path),
            "footprint": self.footprint_name,
            "synthetic_designator": self.synthetic_designator,
            "model_source": self.model_source,
            "cleaned": {
                "footprint_graphics": self.cleaned_graphics,
                "reference_fields_hidden": self.cleaned_ref_hidden,
                "value_fields_hidden": self.cleaned_val_hidden,
                "total": self.total_cleaned,
            },
            "baked": {
                "total": self.baked_items,
                "by_layer": dict(self.baked_by_layer),
            },
            "wrote_file": self.wrote_file,
            "warnings": list(self.warnings),
            "error": self.error,
        }


def _atomic_save_footprint(
    footprint: KiCadFootprint,
    *,
    src_path: Path,
    out_path: Path,
    backup: bool,
) -> Path | None:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    backup_path: Path | None = None
    if backup and out_path.resolve() == src_path.resolve() and src_path.is_file():
        backup_path = src_path.with_name(src_path.name + ".bak")
        shutil.copy2(src_path, backup_path)
    existing_mode: int | None = None
    if out_path.is_file():
        try:
            existing_mode = out_path.stat().st_mode & 0o777
        except OSError:
            existing_mode = None
    text = footprint.to_string()
    fd, tmp_name = tempfile.mkstemp(
        prefix=f".{out_path.stem}-vdoc-",
        suffix=".tmp",
        dir=str(out_path.parent),
    )
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(text)
            handle.flush()
            os.fsync(handle.fileno())
        if existing_mode is not None:
            with contextlib.suppress(OSError):
                os.chmod(tmp_path, existing_mode)
        os.replace(tmp_path, out_path)
    except BaseException:
        tmp_path.unlink(missing_ok=True)
        raise
    return backup_path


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


def _parse_footprint_map_args(values: Sequence[str] | None) -> dict[str, str]:
    mapping: dict[str, str] = {}
    for tok in _split_csv(values):
        if "=" not in tok:
            raise ValueError(f"Invalid --map entry {tok!r}; expected KEY=LAYER")
        raw_key, raw_layer = tok.split("=", 1)
        raw_key = raw_key.strip()
        raw_layer = raw_layer.strip()
        if not raw_key or not raw_layer:
            raise ValueError(f"Invalid --map entry {tok!r}; both key and layer are required")
        canon = canonical_footprint_virtual_layer_key(raw_key)
        if canon is None:
            raise ValueError(
                f"Unknown or board-only virtual layer key in --map for footprint target: {raw_key!r}"
            )
        mapping[canon] = raw_layer
    return mapping


def _resolve_footprint_layer_map(
    *,
    cli_preset: str | None,
    cli_map: Mapping[str, str],
    cli_layers: Sequence[str],
    config_preset: str,
    config_layers: Mapping[str, str],
    has_config_file: bool,
) -> dict[str, str]:
    effective_preset = normalize_vdoc_preset(
        cli_preset if cli_preset is not None else (config_preset if has_config_file else "fab")
    )
    preset_full_map = resolve_vdoc_preset_layer_map(effective_preset)

    base_layers: dict[str, str] = {}
    if cli_preset is None and has_config_file and config_layers:
        for raw_key, klayer in config_layers.items():
            canon = canonical_footprint_virtual_layer_key(raw_key)
            if canon is not None:
                base_layers[canon] = klayer
    if not base_layers:
        base_layers = {k: preset_full_map[k] for k in DEFAULT_FOOTPRINT_VIRTUAL_LAYERS}

    canon_filter: list[str] = []
    for raw in cli_layers:
        canon = canonical_footprint_virtual_layer_key(raw)
        if canon is None:
            raise ValueError(
                f"Unknown or board-only virtual layer key in --layers for footprint target: {raw!r}"
            )
        if canon not in canon_filter:
            canon_filter.append(canon)

    if canon_filter:
        return {
            k: cli_map.get(k, base_layers.get(k, preset_full_map[k]))
            for k in canon_filter
        }

    result = dict(base_layers)
    for k, target_layer in cli_map.items():
        result[k] = target_layer
    return result


def _resolve_footprint_configs(
    *,
    target_path: Path,
    config_arg: str | None,
) -> tuple[VdocConfig, VirtualLayerSettings, Path | None]:
    search_root = target_path.parent if target_path.is_file() else target_path
    sibling_fab = search_root / FAB_CONFIG_FILENAME
    if not sibling_fab.is_file() and search_root.suffix.lower() == ".pretty":
        sibling_fab = search_root.parent / FAB_CONFIG_FILENAME
    base_vl = (
        resolve_fab_settings(load_fab_config(sibling_fab)).virtual_layers
        if sibling_fab.is_file()
        else VirtualLayerSettings()
    )

    resolved_cfg_path: Path | None = None
    if config_arg:
        cfg_path = Path(config_arg).resolve()
        if not cfg_path.is_file():
            raise FileNotFoundError(f"Config file not found: {cfg_path}")
        vdoc_cfg = load_vdoc_config(cfg_path)
        resolved_cfg_path = cfg_path
    else:
        candidates = [search_root / VDOC_CONFIG_FILENAME]
        if search_root.suffix.lower() == ".pretty":
            candidates.append(search_root.parent / VDOC_CONFIG_FILENAME)
        found = next((c for c in candidates if c.is_file()), None)
        if found is not None:
            vdoc_cfg = load_vdoc_config(found)
            resolved_cfg_path = found
        else:
            vdoc_cfg = VdocConfig()

    if vdoc_cfg.virtual_layers:
        merged = deep_merge_mappings(
            virtual_settings_to_raw_dict(base_vl),
            normalize_virtual_layer_raw(vdoc_cfg.virtual_layers),
        )
        effective_vl = resolve_virtual_layer_settings(merged)
    else:
        effective_vl = base_vl
    return vdoc_cfg, effective_vl, resolved_cfg_path


def _expand_clean_layers(
    clean_cfg: VdocCleanConfig,
    layer_map: Mapping[str, str],
) -> list[str]:
    expanded: list[str] = []
    seen: set[str] = set()
    for token in clean_cfg.layers:
        if token.strip().lower() == "target":
            for klayer in layer_map.values():
                if klayer and klayer not in seen:
                    seen.add(klayer)
                    expanded.append(klayer)
        elif token and token not in seen:
            seen.add(token)
            expanded.append(token)
    return expanded


def _clean_footprint(
    footprint: KiCadFootprint,
    clean_cfg: VdocCleanConfig,
    layer_map: Mapping[str, str],
) -> tuple[int, int, int]:
    include_layers = _expand_clean_layers(clean_cfg, layer_map)
    if not include_layers:
        return (0, 0, 0)
    pcb_clean_cfg = build_pcb_clean_config(
        include_layers=include_layers,
        exclude_layers=clean_cfg.exclude_layers,
        user_layers=False,
        footprint_graphics=clean_cfg.footprint_graphics,
        board_graphics=False,
        generated_graphics=False,
        reference_fields=clean_cfg.hide_reference_fields,
        value_fields=clean_cfg.hide_value_fields,
    )
    report = apply_pcb_clean_to_footprint(footprint, pcb_clean_cfg)
    return (
        report.footprint_graphics_removed.total,
        report.reference_fields_hidden.total,
        report.value_fields_hidden.total,
    )


def _resolve_footprint_output_path(
    *,
    fp_path: Path,
    target_path: Path,
    output_arg: str | None,
) -> Path:
    if not output_arg:
        return fp_path
    out_root = Path(output_arg).resolve()
    if target_path.is_file():
        if (
            out_root.is_dir()
            or out_root.suffix.lower() == ".pretty"
            or str(output_arg).endswith(("/", "\\"))
        ):
            return out_root / fp_path.name
        return out_root
    target_resolved = target_path.resolve()
    try:
        rel = fp_path.relative_to(target_resolved)
    except ValueError:
        rel = fp_path.resolve().relative_to(target_resolved)
    return out_root / rel


def _build_extra_parameters(args: argparse.Namespace) -> dict[str, str]:
    params: dict[str, str] = {}
    mapping = (
        ("diode_type", "DIODE_TYPE"),
        ("cathode_pad", "CATHODE_PAD"),
        ("anode_pad", "ANODE_PAD"),
        ("positive_pad", "POSITIVE_PAD"),
        ("negative_pad", "NEGATIVE_PAD"),
        ("pin1_pad", "PIN1_PAD"),
    )
    for attr, param_name in mapping:
        val = getattr(args, attr, None)
        if val is not None and str(val).strip():
            params[param_name] = str(val).strip()
    return params


def run_vdoc_footprint_library(
    args: argparse.Namespace,
    *,
    target_path: Path,
    ui: CruncherUI,
    started: float,
) -> int:
    """Execute ``kcr vdoc`` against a ``.kicad_mod``, ``.pretty`` folder, or library directory."""
    as_json = bool(getattr(args, "json", False))
    if bool(getattr(args, "clear_only", False)):
        msg = (
            "--clear-only is not supported for .kicad_mod / .pretty footprint targets "
            "(standalone footprints have no board-level Virtual_* groups); use --clean-only instead."
        )
        if as_json:
            print(json.dumps({"error": msg}, indent=2))
        else:
            ui.step_err("Virtual Doc error:", msg)
        return 1

    dry_run = bool(getattr(args, "dry_run", False))
    clean_only = bool(getattr(args, "clean_only", False))
    force = bool(getattr(args, "force", False))
    name_filter = getattr(args, "filter", None)
    output_arg = getattr(args, "output", None)
    embedded_only = bool(getattr(args, "embedded_only", False))
    search_dirs = tuple(Path(p) for p in (getattr(args, "model_search_dir", None) or ()))
    synthetic_ref = getattr(args, "ref", None)
    extra_params = _build_extra_parameters(args)

    try:
        if not target_path.exists():
            raise FileNotFoundError(f"Input path not found: {target_path}")
        if output_arg and target_path.is_dir():
            out_root = Path(output_arg).resolve()
            if out_root.exists() and not out_root.is_dir():
                raise ValueError(
                    f"Output path {out_root} exists and is a file; expected a directory for footprint library target"
                )
            target_resolved = target_path.resolve()
            if out_root != target_resolved and out_root.is_relative_to(target_resolved):
                raise ValueError(
                    f"Output directory {out_root} must not be nested inside input library {target_resolved}"
                )
        files = discover_footprint_files(target_path, name_filter=name_filter)
        if not files:
            msg = f"No .kicad_mod footprint files found under {target_path}"
            if name_filter:
                msg += f" matching filter {name_filter!r}"
            raise FileNotFoundError(msg)
        vdoc_cfg, vl_settings, resolved_cfg_path = _resolve_footprint_configs(
            target_path=target_path,
            config_arg=getattr(args, "config", None),
        )
        cli_preset = getattr(args, "preset", None)
        cli_map = _parse_footprint_map_args(getattr(args, "map", None))
        cli_layers = _split_csv(getattr(args, "layers", None))
        if bool(getattr(args, "outlines_only", False)):
            if cli_layers:
                raise ValueError("--outlines-only/--fab-only cannot be combined with --layers")
            cli_layers = ["ASSEMBLY_OUTLINES_TOP"]
        layer_map = _resolve_footprint_layer_map(
            cli_preset=cli_preset,
            cli_map=cli_map,
            cli_layers=cli_layers,
            config_preset=vdoc_cfg.layer_preset,
            config_layers=vdoc_cfg.layers,
            has_config_file=resolved_cfg_path is not None,
        )
    except (FileNotFoundError, ValueError) as exc:
        if as_json:
            print(json.dumps({"error": str(exc)}, indent=2))
        else:
            ui.step_err("Virtual Doc error:", str(exc))
        return 1

    clean_flag = getattr(args, "clean", None)
    clean_enabled = True if clean_only else (vdoc_cfg.clean.enabled if clean_flag is None else bool(clean_flag))
    do_backup = vdoc_cfg.backup and not bool(getattr(args, "no_backup", False))
    selected_keys = tuple(layer_map.keys())
    shared_hlr_cache = _InMemoryHlrCache()
    vopts = replace(build_virtual_layer_options(vl_settings), hlr_cache=shared_hlr_cache)

    if not as_json:
        rows: list[tuple[str, str]] = [
            ("Target", str(target_path)),
            ("Footprints", f"{len(files)} file(s)"),
            ("Output", str(Path(output_arg).resolve()) if output_arg else "in-place"),
            (
                "Mode",
                "clean-only"
                if clean_only
                else ("clean + bake" if clean_enabled else "bake only"),
            ),
        ]
        if resolved_cfg_path is not None:
            rows.append(("Config", str(resolved_cfg_path)))
        if name_filter:
            rows.append(("Filter", str(name_filter)))
        ui.header("Virtual Doc (Footprint Library)", target_path.name, rows=rows)

    entries: list[FootprintVdocEntry] = []
    failed = 0

    for fp_path in files:
        out_path = fp_path
        try:
            out_path = _resolve_footprint_output_path(
                fp_path=fp_path,
                target_path=target_path,
                output_arg=output_arg,
            )
            fp = KiCadFootprint.from_file(fp_path)
            entry = FootprintVdocEntry(
                input_path=fp_path,
                output_path=out_path,
                footprint_name=str(fp.name or fp_path.stem),
            )
            snapshot = copy.deepcopy(fp)

            if clean_enabled:
                cg, cr, cv = _clean_footprint(fp, vdoc_cfg.clean, layer_map)
                entry.cleaned_graphics = cg
                entry.cleaned_ref_hidden = cr
                entry.cleaned_val_hidden = cv

            if not clean_only:
                collisions = detect_footprint_layer_collisions(fp, selected_keys, layer_map)
                if collisions and not force:
                    names = ", ".join(
                        f"{c.kicad_layer} ({c.existing_count} items)" for c in collisions
                    )
                    entry.error = (
                        f"Occupied layer(s): {names}. Enable --clean, remap with --map, or pass --force."
                    )
                    failed += 1
                    entries.append(entry)
                    continue

                lib_name = (
                    fp_path.parent.stem
                    if fp_path.parent.suffix.lower() == ".pretty"
                    else None
                )
                bake_report = bake_virtual_layers_to_footprint(
                    fp,
                    BakeFootprintVirtualLayersOptions(
                        layers=selected_keys,
                        layer_map=layer_map,
                        virtual_options=vopts,
                        force=force,
                        library_name=lib_name,
                        source_path=fp_path,
                        search_dirs=search_dirs,
                        embedded_only=embedded_only,
                        synthetic_designator=synthetic_ref,
                        extra_parameters=extra_params,
                    ),
                    source_footprint=snapshot,
                )
                entry.synthetic_designator = bake_report.synthetic_designator
                entry.model_source = bake_report.model_source
                entry.baked_items = bake_report.total_items_written
                entry.baked_by_layer = {
                    lr.virtual_key: lr.items_written
                    for lr in bake_report.layers
                    if lr.items_written > 0
                }
                entry.warnings.extend(bake_report.warnings)

            changed = (
                entry.total_cleaned > 0
                or entry.baked_items > 0
                or out_path.resolve() != fp_path.resolve()
            )
            if not dry_run and changed:
                _atomic_save_footprint(
                    fp,
                    src_path=fp_path,
                    out_path=out_path,
                    backup=do_backup,
                )
                entry.wrote_file = True
            entries.append(entry)
        except Exception as exc:
            failed += 1
            entries.append(
                FootprintVdocEntry(
                    input_path=fp_path,
                    output_path=out_path,
                    footprint_name=fp_path.stem,
                    error=str(exc),
                )
            )

    elapsed = time.perf_counter() - started
    total_cleaned = sum(e.total_cleaned for e in entries)
    total_baked = sum(e.baked_items for e in entries)
    total_written_files = sum(1 for e in entries if e.wrote_file)

    if as_json:
        payload = {
            "schema": "kicad_cruncher.vdoc_footprint_library.a0",
            "target": str(target_path),
            "mode": "clean_only" if clean_only else ("clean_and_bake" if clean_enabled else "bake_only"),
            "dry_run": dry_run,
            "layer_map": dict(layer_map),
            "summary": {
                "footprints_processed": len(entries),
                "files_written": total_written_files,
                "failed": failed,
                "total_cleaned": total_cleaned,
                "total_baked_items": total_baked,
            },
            "footprints": [e.to_dict() for e in entries],
            "elapsed_s": round(elapsed, 4),
        }
        print(json.dumps(payload, indent=2))
        return 1 if failed else 0

    if not clean_only:
        ui.section("Layer Map")
        map_rows = [[k, v] for k, v in layer_map.items()]
        ui.table(["VIRTUAL LAYER", "KICAD LAYER"], map_rows)

    ui.section("Footprints", f"{len(entries)} file(s)")
    table_rows: list[list[str]] = []
    shown = entries[:40]
    for e in shown:
        if e.error:
            table_rows.append([e.footprint_name, e.synthetic_designator or "-", "ERROR", str(e.total_cleaned), e.error])
        else:
            layers_str = (
                ", ".join(f"{k.removesuffix('_TOP')}={cnt}" for k, cnt in e.baked_by_layer.items())
                if e.baked_by_layer
                else ("clean-only" if clean_only else "0")
            )
            table_rows.append(
                [
                    e.footprint_name,
                    e.synthetic_designator or "-",
                    e.model_source if not clean_only else "-",
                    str(e.total_cleaned),
                    layers_str,
                ]
            )
    ui.table(
        ["FOOTPRINT", "CLASS", "3D MODEL", "CLEANED", "BAKED"],
        table_rows,
        right_align={3},
    )
    if len(entries) > len(shown):
        ui.step_info("Additional footprints", f"+{len(entries) - len(shown)} more (use --json for full list)")

    warn_entries = [e for e in entries if e.warnings]
    for e in warn_entries[:10]:
        for w in e.warnings:
            ui.step_warn(e.footprint_name, w)
    if len(warn_entries) > 10:
        ui.step_warn("Additional warnings", f"+{len(warn_entries) - 10} more footprint(s)")

    status_verb = (
        "completed with errors"
        if failed
        else (
            "dry-run complete"
            if dry_run
            else ("cleaned" if clean_only else "complete")
        )
    )
    kv_rows: list[tuple[str, str]] = [
        ("Footprints", f"{len(entries)} processed, {total_written_files} saved"),
        ("Cleaned", f"{total_cleaned} item(s)"),
    ]
    if not clean_only:
        kv_rows.append(("Baked", f"{total_baked} item(s)"))
    if failed:
        kv_rows.append(("Errors", f"{failed} footprint(s) failed"))
    ui.summary_banner(
        "Virtual Doc (Footprint Library)",
        status_verb,
        elapsed_s=elapsed,
        ok=(failed == 0),
        kv_rows=kv_rows,
    )
    return 1 if failed else 0


__all__ = [
    "FootprintVdocEntry",
    "run_vdoc_footprint_library",
]
