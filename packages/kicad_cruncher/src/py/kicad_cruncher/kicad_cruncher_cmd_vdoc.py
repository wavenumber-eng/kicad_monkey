"""``kcr vdoc`` (alias ``virtual-doc``) — clean & bake FabView virtual layers onto KiCad doc layers.

Bakes any subset of the 17 canonical virtual fab layers (``CUTOUTS``, ``PIN1_*``,
``DIODES_*``, ``CAPACITORS_*``, ``INDUCTORS_*``, ``RESISTORS_*``,
``ASSEMBLY_OUTLINES_*``, ``ASSEMBLY_DESIGNATORS_*``, ``PAD_LABELS_*``) as native
KiCad ``GrLine``/``GrArc``/``GrCircle``/``GrPoly`` graphics grouped under
``Virtual_<LAYER_KEY>``. Shares the safe documentation-layer cleanup engine with
``kcr pcb clean`` so ``vdoc`` can cleanly take over ``F.Fab`` / ``B.Fab`` / ``User.*``
layers, reset stale aliases, hide visible Reference/Value fields on cleaned layers,
and assign readable KiCad ``User.N`` display names.
"""

from __future__ import annotations

import argparse
import json
import logging
import shutil
import time
from collections.abc import Mapping, Sequence
from dataclasses import replace
from pathlib import Path

from kicad_monkey import KiCadPcb
from kicad_monkey.fab.virtual import (
    BakeVirtualLayersOptions,
    bake_virtual_layers_to_pcb,
    canonical_virtual_layer_key,
    clear_baked_virtual_layers,
    detect_user_layer_collisions,
    detect_virtual_parameters,
    normalize_vdoc_preset,
    resolve_vdoc_preset_layer_map,
)

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import _resolve_project_pcb
from kicad_cruncher.kicad_cruncher_fab_config import (
    FAB_CONFIG_FILENAME,
    load_fab_config,
    resolve_fab_settings,
)
from kicad_cruncher.kicad_cruncher_pcb_clean import (
    apply_pcb_clean_to_board,
    build_pcb_clean_config,
    is_footprint_library_target,
    pcb_clean_operations_on_board,
)
from kicad_cruncher.kicad_cruncher_vdoc_config import (
    DEFAULT_VDOC_PCB_LAYERS,
    VDOC_CONFIG_FILENAME,
    VdocCleanConfig,
    VdocConfig,
    load_vdoc_config,
    write_default_vdoc_config,
)
from kicad_cruncher.kicad_cruncher_vdoc_footprint import run_vdoc_footprint_library
from kicad_cruncher.kicad_cruncher_vdoc_params import (
    clean_pcb_sexp_in_place,
    stamp_virtual_params_to_pcb,
    stamp_virtual_params_to_project_schematics,
    stamp_virtual_params_to_sexp,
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


def _parse_map_args(values: Sequence[str] | None) -> dict[str, str]:
    mapping: dict[str, str] = {}
    for tok in _split_csv(values):
        if "=" not in tok:
            raise ValueError(f"Invalid --map entry {tok!r}; expected KEY=LAYER")
        raw_key, raw_layer = tok.split("=", 1)
        raw_key = raw_key.strip()
        raw_layer = raw_layer.strip()
        if not raw_key or not raw_layer:
            raise ValueError(f"Invalid --map entry {tok!r}; both key and layer are required")
        canon = canonical_virtual_layer_key(raw_key)
        if canon is None:
            raise ValueError(f"Unknown virtual layer key in --map: {raw_key!r}")
        mapping[canon] = raw_layer
    return mapping


def _resolve_layer_map(
    *,
    cli_preset: str | None,
    cli_map: Mapping[str, str],
    cli_layers: Sequence[str],
    config_preset: str,
    config_layers: Mapping[str, str],
) -> dict[str, str]:
    effective_preset = normalize_vdoc_preset(cli_preset if cli_preset is not None else config_preset)
    preset_full_map = resolve_vdoc_preset_layer_map(effective_preset)

    base_layers: dict[str, str]
    if cli_preset is not None:
        base_layers = {k: preset_full_map[k] for k in DEFAULT_VDOC_PCB_LAYERS}
    elif config_layers:
        base_layers = dict(config_layers)
    else:
        base_layers = {k: preset_full_map[k] for k in DEFAULT_VDOC_PCB_LAYERS}

    canon_filter: list[str] = []
    for raw in cli_layers:
        canon = canonical_virtual_layer_key(raw)
        if canon is None:
            raise ValueError(f"Unknown virtual layer key in --layers: {raw!r}")
        if canon not in canon_filter:
            canon_filter.append(canon)

    if canon_filter:
        out: dict[str, str] = {}
        for key in canon_filter:
            target = cli_map.get(key) or base_layers.get(key) or preset_full_map.get(key)
            if not target:
                raise ValueError(f"No KiCad target layer configured for {key!r}")
            out[key] = target
        return out

    if cli_map and cli_preset is None:
        return dict(cli_map)

    if cli_map:
        merged = dict(base_layers)
        merged.update(cli_map)
        return merged

    return base_layers


def _expand_pair_layer_map(
    selected_map: Mapping[str, str],
    *,
    cli_map: Mapping[str, str],
    config_layers: Mapping[str, str],
    cli_preset: str | None,
    config_preset: str,
) -> dict[str, str]:
    """Include mapped opposite-side counterparts so User.N front/back pairs configure together."""
    from kicad_monkey.fab.virtual._bake import paired_virtual_counterpart

    effective = dict(selected_map)
    candidate_sources: dict[str, str] = {}
    if cli_preset is not None:
        candidate_sources.update(resolve_vdoc_preset_layer_map(cli_preset))
    elif config_layers:
        candidate_sources.update(config_layers)
    else:
        candidate_sources.update(resolve_vdoc_preset_layer_map(config_preset))
    candidate_sources.update(cli_map)

    for key in list(selected_map):
        counterpart = paired_virtual_counterpart(key)
        if counterpart is None or counterpart in effective:
            continue
        if counterpart in candidate_sources:
            effective[counterpart] = candidate_sources[counterpart]
    return effective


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


def _run_shared_clean(
    pcb: KiCadPcb,
    clean_cfg: VdocCleanConfig,
    layer_map: Mapping[str, str],
) -> dict[str, int]:
    include_layers = _expand_clean_layers(clean_cfg, layer_map)
    if not include_layers:
        return {
            "layer_user_names_reset": 0,
            "footprint_graphics": 0,
            "board_graphics": 0,
            "generated_items": 0,
            "reference_fields_hidden": 0,
            "value_fields_hidden": 0,
        }
    pcb_clean_cfg = build_pcb_clean_config(
        include_layers=include_layers,
        exclude_layers=clean_cfg.exclude_layers,
        user_layers=clean_cfg.reset_user_layer_names,
        footprint_graphics=clean_cfg.footprint_graphics,
        board_graphics=clean_cfg.board_graphics,
        generated_graphics=clean_cfg.generated_graphics,
        reference_fields=clean_cfg.hide_reference_fields,
        value_fields=clean_cfg.hide_value_fields,
    )
    report = apply_pcb_clean_to_board(pcb, pcb_clean_cfg)
    return {
        "layer_user_names_reset": report.layer_user_names_reset,
        "footprint_graphics": report.footprint_graphics_removed.total,
        "board_graphics": report.board_graphics_removed.total,
        "generated_items": report.generated_items_removed.total,
        "reference_fields_hidden": report.reference_fields_hidden.total,
        "value_fields_hidden": report.value_fields_hidden.total,
    }


def _format_clean_summary(counts: Mapping[str, int]) -> str:
    parts: list[str] = []
    if counts["footprint_graphics"]:
        parts.append(f"{counts['footprint_graphics']} fp graphics")
    if counts["board_graphics"]:
        parts.append(f"{counts['board_graphics']} board graphics")
    if counts["generated_items"]:
        parts.append(f"{counts['generated_items']} generated")
    if counts["reference_fields_hidden"]:
        parts.append(f"{counts['reference_fields_hidden']} ref hidden")
    if counts["value_fields_hidden"]:
        parts.append(f"{counts['value_fields_hidden']} val hidden")
    if counts["layer_user_names_reset"]:
        parts.append(f"{counts['layer_user_names_reset']} layer names reset")
    return ", ".join(parts) if parts else "already clean"


def _resolve_pcb_input(file_arg: str | None, doc_arg: str | None) -> tuple[Path, str]:
    if file_arg:
        candidate = Path(file_arg).resolve()
        if not candidate.is_file():
            raise FileNotFoundError(f"Input file not found: {candidate}")
    else:
        cwd = Path.cwd()
        choices = sorted(cwd.glob("*.kicad_pro")) or sorted(cwd.glob("*.kicad_pcb"))
        if len(choices) != 1:
            raise ValueError(
                "Specify a .kicad_pcb or .kicad_pro file, or run in a folder with exactly one"
            )
        candidate = choices[0].resolve()
    suffix = candidate.suffix.lower()
    if suffix == ".kicad_pro":
        return _resolve_project_pcb(candidate, doc_arg), candidate.stem
    if suffix == ".kicad_pcb":
        sibling_pro = candidate.with_suffix(".kicad_pro")
        stem = sibling_pro.stem if sibling_pro.is_file() else candidate.stem
        return candidate, stem
    raise ValueError(f"Unsupported input file {candidate.name!r}; expected .kicad_pcb or .kicad_pro")


def _default_vdoc_config_path(pcb_path: Path, config_stem: str) -> Path:
    """Return ``<stem>.vdoc.jsonc`` if present, else ``vdoc.jsonc``, else ``<stem>.vdoc.jsonc``."""
    prepended = pcb_path.parent / f"{config_stem}.{VDOC_CONFIG_FILENAME}"
    if prepended.is_file():
        return prepended
    plain = pcb_path.parent / VDOC_CONFIG_FILENAME
    if plain.is_file():
        return plain
    return prepended


def _resolve_configs(
    *,
    pcb_path: Path,
    config_stem: str,
    config_arg: str | None,
    dry_run: bool,
) -> tuple[VdocConfig, VirtualLayerSettings, Path | None]:
    sibling_fab = pcb_path.parent / FAB_CONFIG_FILENAME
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
        candidate = _default_vdoc_config_path(pcb_path, config_stem)
        if candidate.is_file():
            vdoc_cfg = load_vdoc_config(candidate)
            resolved_cfg_path = candidate
        elif not dry_run:
            created = write_default_vdoc_config(candidate, force=False)
            log.info("Created default vdoc config: %s", created)
            vdoc_cfg = load_vdoc_config(created)
            resolved_cfg_path = created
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


def _save_pcb_with_optional_backup(
    pcb: KiCadPcb,
    *,
    pcb_path: Path,
    out_path: Path,
    backup: bool,
    ui: CruncherUI,
) -> None:
    if out_path == pcb_path:
        from kicad_cruncher.kicad_cruncher_live_ipc import check_kicad_lock_files

        check_kicad_lock_files(pcb_path)
    if out_path == pcb_path and backup:
        backup_path = pcb_path.with_name(pcb_path.name + ".bak")
        shutil.copy2(pcb_path, backup_path)
        log.info("Saved backup: %s", backup_path)
        ui.step_info("Backup", str(backup_path))
    out_path.parent.mkdir(parents=True, exist_ok=True)
    pcb.save(out_path)


def _detect_footprint_library_input(file_arg: str | None) -> Path | None:
    """Return a resolved footprint/library path when ``file_arg`` (or CWD) targets footprints."""
    if file_arg:
        candidate = Path(file_arg).resolve()
        if is_footprint_library_target(candidate):
            return candidate
        # Preserve footprint-mode error formatting (including --json) for missing .kicad_mod/.pretty paths.
        if not candidate.exists() and candidate.suffix.lower() in {".kicad_mod", ".pretty"}:
            return candidate
        return None
    cwd = Path.cwd()
    # Boards/projects always take priority on auto-detect to preserve existing board vdoc behavior.
    if list(cwd.glob("*.kicad_pro")) or list(cwd.glob("*.kicad_pcb")):
        return None
    if cwd.suffix.lower() == ".pretty":
        return cwd.resolve()
    pretty_dirs = sorted(d for d in cwd.iterdir() if d.is_dir() and d.suffix.lower() == ".pretty")
    if len(pretty_dirs) == 1:
        return pretty_dirs[0].resolve()
    mods = sorted(p for p in cwd.iterdir() if p.is_file() and p.suffix.lower() == ".kicad_mod")
    if len(mods) == 1:
        return mods[0].resolve()
    return None


def _cmd_live_vdoc(args: argparse.Namespace, ui: CruncherUI) -> int:
    from kicad_cruncher.kicad_cruncher_cache import PersistentAssemblyHlrCache, command_cache
    from kicad_cruncher.kicad_cruncher_live_ipc import (
        LiveIpcError,
        _retry_while_kicad_busy,
        connect_live_kicad,
        create_bounded_backup_dir,
        live_json_envelope,
        open_live_board,
    )
    from kicad_cruncher.kicad_cruncher_vdoc_ipc import (
        FAB_OUTLINE_LAYERS,
        apply_live_vdoc_detailed,
        plan_live_vdoc,
        render_footprint_vdoc,
    )

    as_json = bool(getattr(args, "json", False))
    try:
        incompatible = (
            ("init_config", "--init-config"),
            ("clean_only", "--clean-only"), ("clear_only", "--clear-only"),
            ("no_clear", "--no-clear"), ("filter", "--filter"),
        )
        for attribute, option in incompatible:
            if getattr(args, attribute, None):
                raise ValueError(f"{option} cannot be used with --live")
        reload_board = bool(getattr(args, "reload", False))
        if reload_board and (getattr(args, "dry_run", False) or getattr(args, "output", None)):
            raise ValueError("--reload cannot be combined with --dry-run or --output")

        raw_file = getattr(args, "file", None)
        expected_target: Path | None = None
        if raw_file:
            candidate = Path(raw_file).resolve()
            if candidate.is_dir() or (
                candidate.exists()
                and candidate.suffix.lower() not in {".kicad_pcb", ".kicad_pro"}
            ):
                raise ValueError("--live expects a .kicad_pcb or .kicad_pro target")
            expected_target, _ = _resolve_pcb_input(raw_file, getattr(args, "pcbdoc", None))

        socket_path = getattr(args, "ipc_socket", None)
        timeout_ms = getattr(args, "ipc_timeout", None)
        with connect_live_kicad(
            socket_path=socket_path,
            timeout_ms=timeout_ms,
            client_name="kcr-vdoc",
        ) as session:
            snapshot = open_live_board(
                session,
                expected_target=expected_target,
                socket_path=socket_path,
            )
            if reload_board and snapshot.is_dirty:
                # Save unsaved KiCad edits first (after backing up the prior on-disk copy)
                # so KiCad's save-time normalization (version/render_cache) is captured in
                # the snapshot before planning and reload verification.
                if snapshot.disk_bytes:
                    pre_dir = create_bounded_backup_dir(snapshot.board_path, tag="vdoc-presave")
                    (pre_dir / f"pre-save__{snapshot.board_path.name}").write_bytes(
                        snapshot.disk_bytes
                    )
                if not as_json:
                    ui.step_info("Saving open PCB before reload...", snapshot.board_path.name)
                _retry_while_kicad_busy(snapshot.board.save)
                snapshot = open_live_board(
                    session,
                    expected_target=expected_target,
                    socket_path=socket_path,
                )
            board = snapshot.board
            pcb_path = snapshot.board_path
            stem = snapshot.project_path.stem if snapshot.project_path is not None else pcb_path.stem
            source = snapshot.source_text

            vdoc_cfg, vl_settings, _ = _resolve_configs(
                pcb_path=pcb_path,
                config_stem=stem,
                config_arg=getattr(args, "config", None),
                dry_run=True,
            )
            clean_flag = getattr(args, "clean", None)
            want_clean = vdoc_cfg.clean.enabled if clean_flag is None else bool(clean_flag)
            cli_preset = getattr(args, "preset", None)
            keys = _split_csv(getattr(args, "layers", None))
            outlines_only = bool(getattr(args, "outlines_only", False))
            if keys and outlines_only:
                raise ValueError("--outlines-only/--fab-only cannot be combined with --layers")
            mappings = _parse_map_args(getattr(args, "map", None))
            if outlines_only:
                keys = ["ASSEMBLY_OUTLINES_TOP", "ASSEMBLY_OUTLINES_BOTTOM"]
            layer_map = _resolve_layer_map(
                cli_preset=cli_preset,
                cli_map=mappings,
                cli_layers=keys,
                config_preset=vdoc_cfg.layer_preset,
                config_layers=vdoc_cfg.layers,
            )
            bake_layer_map = _expand_pair_layer_map(
                layer_map,
                cli_map=mappings,
                config_layers=vdoc_cfg.layers,
                cli_preset=cli_preset,
                config_preset=vdoc_cfg.layer_preset,
            )

            is_dry_run = bool(getattr(args, "dry_run", False))
            output_arg = getattr(args, "output", None)
            if output_arg:
                output_preview = Path(output_arg).resolve()
                if output_preview == pcb_path or output_preview.suffix.lower() != ".kicad_pcb":
                    raise ValueError("--live --output requires a separate .kicad_pcb path")

            kcr_cache, _ = command_cache(
                getattr(args, "cache_dir", None),
                bool(getattr(args, "no_cache", False)),
                snapshot.project_path or pcb_path,
            )
            hlr_cache = PersistentAssemblyHlrCache(kcr_cache) if kcr_cache is not None else None
            vopts = replace(build_virtual_layer_options(vl_settings), hlr_cache=hlr_cache)

            # Snapshot-before-clean invariant: plan FabView from untouched live snapshot BEFORE clean!
            with ui.spinner("Baking Fab graphics from the live PCB..."):
                plan = plan_live_vdoc(
                    source,
                    board_path=pcb_path,
                    options=BakeVirtualLayersOptions(
                        layers=tuple(layer_map),
                        layer_map=bake_layer_map,
                        virtual_options=vopts,
                        rename_user_layers=(
                            vdoc_cfg.rename_user_layers and not args.no_rename_layers
                        ),
                    ),
                    variant=getattr(args, "variant", None),
                )

            cleaned_counts: dict[str, int] | None = None
            hidden_fields_by_fp_uuid: dict[str, set[str]] | None = None
            stamped_pcb_counts: dict[str, int] | None = None
            stamped_sch_counts: dict[str, object] | None = None
            stamped_by_fp_uuid: dict[str, dict[str, str]] | None = None
            revised_override: str | None = None
            baseline_source: str | None = None
            clean_ops: list[dict[str, object]] = []
            want_stamp = bool(getattr(args, "stamp_params", False))
            sync_sch = want_stamp and not bool(getattr(args, "no_sync_sch", False))
            detected_params: dict[str, dict[str, str]] = {}
            if want_stamp:
                view_for_params = (
                    snapshot.to_pcb().fab(variant=getattr(args, "variant", None)).view()
                )
                detected_params = detect_virtual_parameters(view_for_params, vopts)

            if want_clean:
                include_layers = _expand_clean_layers(vdoc_cfg.clean, layer_map)
                if include_layers:
                    pcb_clean_cfg = build_pcb_clean_config(
                        include_layers=include_layers,
                        exclude_layers=vdoc_cfg.clean.exclude_layers,
                        user_layers=vdoc_cfg.clean.reset_user_layer_names,
                        footprint_graphics=vdoc_cfg.clean.footprint_graphics,
                        board_graphics=vdoc_cfg.clean.board_graphics,
                        generated_graphics=vdoc_cfg.clean.generated_graphics,
                        reference_fields=vdoc_cfg.clean.hide_reference_fields,
                        value_fields=vdoc_cfg.clean.hide_value_fields,
                    )
                    clean_ops = pcb_clean_operations_on_board(snapshot.to_pcb(), pcb_clean_cfg)

            is_direct_ipc = not is_dry_run and not output_arg and not reload_board
            if (want_clean or want_stamp) and not is_direct_ipc:
                from kicad_cruncher.kicad_cruncher_live_ipc import sha256_text

                working_source = source
                if want_clean:
                    working_source, cleaned_counts, hidden_fields_by_fp_uuid = (
                        clean_pcb_sexp_in_place(working_source, clean_ops)
                    )
                baseline_source = working_source

                if want_stamp:
                    working_source, stamped_pcb_counts, stamped_by_fp_uuid = (
                        stamp_virtual_params_to_sexp(working_source, detected_params)
                    )

                has_cleaned = bool(cleaned_counts and any(cleaned_counts.values()))
                has_stamped = bool(
                    stamped_pcb_counts and stamped_pcb_counts["properties_added"] > 0
                )
                if has_cleaned or has_stamped:
                    working_plan = replace(plan, snapshot_sha256=sha256_text(working_source))
                    revised_override = render_footprint_vdoc(working_source, working_plan)

            count = sum(len(group.graphics) for group in plan.groups)
            if not as_json:
                if cleaned_counts is not None:
                    ui.step_ok("Cleaned doc layers", _format_clean_summary(cleaned_counts))
                for layer, name in plan.layer_names.items():
                    ui.step_info(layer, name)
                for group in plan.groups:
                    ui.step_info(
                        group.name.removeprefix("Virtual_"),
                        f"{len(group.graphics)} graphics on {group.layer}",
                    )
                if stamped_pcb_counts is not None:
                    ui.step_info(
                        "PCB virtual params",
                        f"+{stamped_pcb_counts['properties_added']} hidden property(s) "
                        f"across {stamped_pcb_counts['footprints_updated']} footprint(s)",
                    )
            summary: dict[str, object] = {
                "board": str(pcb_path),
                "layer_names": dict(plan.layer_names),
                "layers": [
                    {
                        "key": group.name.removeprefix("Virtual_"),
                        "kicad_layer": group.layer,
                        "graphics": len(group.graphics),
                    }
                    for group in plan.groups
                ],
                "total_graphics": count,
            }
            if cleaned_counts is not None:
                summary["cleaned"] = cleaned_counts
            if stamped_pcb_counts is not None:
                summary["stamped_pcb_params"] = stamped_pcb_counts
            if is_dry_run:
                if sync_sch:
                    stamped_sch_counts = stamp_virtual_params_to_project_schematics(
                        pcb_path, detected_params, dry_run=True
                    )
                    summary["stamped_schematic_params"] = stamped_sch_counts
                summary["mode"] = "dry_run"
                if as_json:
                    print(
                        json.dumps(
                            live_json_envelope("kicad_cruncher.vdoc.live.a0", payload=summary),
                            indent=2,
                        )
                    )
                else:
                    ui.step_ok("Live vdoc preview", f"{count} Fab graphics")
            elif output_arg:
                output = Path(output_arg).resolve()
                rendered = (
                    revised_override
                    if revised_override is not None
                    else render_footprint_vdoc(source, plan)
                )
                with output.open("x", encoding="utf-8", newline="\n") as file:
                    file.write(rendered)
                summary["mode"] = "output"
                summary["output"] = str(output)
                if as_json:
                    print(
                        json.dumps(
                            live_json_envelope("kicad_cruncher.vdoc.live.a0", payload=summary),
                            indent=2,
                        )
                    )
                else:
                    ui.step_ok("Footprint-owned vdoc copy", str(output))
            elif reload_board:
                from kicad_cruncher.kicad_cruncher_vdoc_reload import reload_live_vdoc

                written, backup = reload_live_vdoc(
                    board,
                    source,
                    plan,
                    kicad_cli=getattr(args, "reload_kicad_cli", None),
                    timeout_ms=timeout_ms,
                    snapshot=snapshot,
                    revised_override=revised_override,
                    baseline_source=baseline_source,
                    stamped_properties=stamped_by_fp_uuid or None,
                    hidden_fields=hidden_fields_by_fp_uuid or None,
                )
                if sync_sch:
                    stamped_sch_counts = stamp_virtual_params_to_project_schematics(
                        pcb_path, detected_params, dry_run=False
                    )
                    summary["stamped_schematic_params"] = stamped_sch_counts
                summary["mode"] = "reload"
                summary["written_graphics"] = written
                summary["backup"] = str(backup)
                if as_json:
                    print(
                        json.dumps(
                            live_json_envelope("kicad_cruncher.vdoc.live.a0", payload=summary),
                            indent=2,
                        )
                    )
                else:
                    ui.step_ok("Footprint-owned vdoc reloaded", f"{written} graphics")
                    if stamped_sch_counts is not None:
                        sch_added = stamped_sch_counts.get("properties_added", 0)
                        sch_syms = stamped_sch_counts.get("symbols_updated", 0)
                        locked = stamped_sch_counts.get("locked_sheets", [])
                        if sch_added:
                            ui.step_ok(
                                "Schematic params synced",
                                f"+{sch_added} hidden property(s) across {sch_syms} symbol(s)",
                            )
                        if isinstance(locked, list) and locked:
                            ui.step_warn(
                                "Schematic sheets locked in Eeschema (skipped):",
                                ", ".join(str(s) for s in locked),
                            )
                    ui.step_info("PCB undo history cleared. Backup", str(backup))
            else:
                live_source = source
                live_plan = plan
                if want_clean and clean_ops:
                    from kicad_cruncher.kicad_cruncher_live_ipc import sha256_text
                    from kicad_cruncher.kicad_cruncher_pcb_clean_ipc import clean_live_pcb

                    clean_res = clean_live_pcb(board, live_source, clean_ops, apply=True)
                    summary["cleaned_live"] = clean_res
                    live_source = str(board.get_as_string())
                    live_plan = replace(plan, snapshot_sha256=sha256_text(live_source))
                    if not as_json:
                        ui.step_ok("Cleaned doc layers", str(clean_res.get("status", "applied")))
                ipc_res = apply_live_vdoc_detailed(
                    board,
                    live_plan,
                    source=live_source,
                    detected_params=detected_params if want_stamp else None,
                )
                if want_stamp:
                    summary["stamped_pcb_params"] = {
                        "footprints_updated": ipc_res.stamped_footprints,
                        "properties_added": ipc_res.stamped_properties,
                    }
                    if ipc_res.params_note:
                        summary["stamped_pcb_params_note"] = ipc_res.params_note
                if sync_sch:
                    stamped_sch_counts = stamp_virtual_params_to_project_schematics(
                        pcb_path, detected_params, dry_run=False
                    )
                    summary["stamped_schematic_params"] = stamped_sch_counts
                summary["mode"] = "ipc"
                summary["written_graphics"] = ipc_res.graphics_written
                summary["removed_groups"] = ipc_res.removed_groups
                summary["removed_graphics"] = ipc_res.removed_graphics
                if ipc_res.enabled_layers:
                    summary["enabled_layers"] = list(ipc_res.enabled_layers)
                if as_json:
                    print(
                        json.dumps(
                            live_json_envelope("kicad_cruncher.vdoc.live.a0", payload=summary),
                            indent=2,
                        )
                    )
                else:
                    if ipc_res.enabled_layers:
                        ui.step_ok(
                            "Enabled KiCad layers",
                            ", ".join(ipc_res.enabled_layers),
                        )
                    ui.step_ok(
                        "Live vdoc applied",
                        f"{ipc_res.graphics_written} graphics in the open editor (Ctrl+Z to undo)",
                    )
                    if want_stamp:
                        if ipc_res.stamped_properties:
                            ui.step_ok(
                                "PCB virtual params",
                                f"+{ipc_res.stamped_properties} hidden property(s) "
                                f"across {ipc_res.stamped_footprints} footprint(s)",
                            )
                        elif ipc_res.params_note:
                            ui.step_warn("PCB virtual params", ipc_res.params_note)
                        else:
                            ui.step_info("PCB virtual params", "already stamped")
                    if stamped_sch_counts is not None:
                        sch_added = stamped_sch_counts.get("properties_added", 0)
                        sch_syms = stamped_sch_counts.get("symbols_updated", 0)
                        locked = stamped_sch_counts.get("locked_sheets", [])
                        if sch_added:
                            ui.step_ok(
                                "Schematic params synced",
                                f"+{sch_added} hidden property(s) across {sch_syms} symbol(s)",
                            )
                        if isinstance(locked, list) and locked:
                            ui.step_warn(
                                "Schematic sheets locked in Eeschema (skipped):",
                                ", ".join(str(s) for s in locked),
                            )
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        if as_json:
            print(json.dumps(live_json_envelope("kicad_cruncher.vdoc.live.a0", status="error", error=str(exc)), indent=2))
        else:
            ui.step_err("Live vdoc", str(exc))
        return 1
    return 0


def cmd_vdoc(args: argparse.Namespace) -> int:
    """Execute ``kcr vdoc`` / ``kcr virtual-doc``."""
    ui = CruncherUI.from_args(args)
    if getattr(args, "live", False):
        return _cmd_live_vdoc(args, ui)
    if any(getattr(args, option, None) for option in ("ipc_socket", "reload", "reload_kicad_cli")):
        ui.step_err("--ipc-socket and reload options require --live")
        return 1
    started = time.perf_counter()
    if bool(getattr(args, "init_config", False)):
        if getattr(args, "config", None):
            target = Path(args.config).resolve()
        else:
            try:
                pcb_path_init, stem_init = _resolve_pcb_input(
                    getattr(args, "file", None), getattr(args, "pcbdoc", None)
                )
                target = pcb_path_init.parent / f"{stem_init}.{VDOC_CONFIG_FILENAME}"
            except (FileNotFoundError, ValueError):
                target = Path.cwd() / VDOC_CONFIG_FILENAME
        written = write_default_vdoc_config(target, force=bool(getattr(args, "force_config", False)))
        log.info("Wrote vdoc config template: %s", written)
        ui.step_ok("Config template", target=str(written))
        return 0

    raw_file = getattr(args, "file", None)
    fp_target = _detect_footprint_library_input(raw_file)
    if fp_target is not None:
        return run_vdoc_footprint_library(
            args,
            target_path=fp_target,
            ui=ui,
            started=started,
        )

    dry_run = bool(getattr(args, "dry_run", False))
    clear_only = bool(getattr(args, "clear_only", False))
    clean_only = bool(getattr(args, "clean_only", False))
    force = bool(getattr(args, "force", False))

    try:
        pcb_path, config_stem = _resolve_pcb_input(raw_file, getattr(args, "pcbdoc", None))
        vdoc_cfg, vl_settings, resolved_cfg_path = _resolve_configs(
            pcb_path=pcb_path,
            config_stem=config_stem,
            config_arg=getattr(args, "config", None),
            dry_run=dry_run,
        )
        cli_preset = getattr(args, "preset", None)
        cli_map = _parse_map_args(getattr(args, "map", None))
        cli_layers = _split_csv(getattr(args, "layers", None))
        if bool(getattr(args, "outlines_only", False)):
            if cli_layers:
                raise ValueError("--outlines-only/--fab-only cannot be combined with --layers")
            cli_layers = ["ASSEMBLY_OUTLINES_TOP", "ASSEMBLY_OUTLINES_BOTTOM"]
        layer_map = _resolve_layer_map(
            cli_preset=cli_preset,
            cli_map=cli_map,
            cli_layers=cli_layers,
            config_preset=vdoc_cfg.layer_preset,
            config_layers=vdoc_cfg.layers,
        )
    except (FileNotFoundError, ValueError) as exc:
        log.error(str(exc))
        ui.step_err("Virtual Doc error:", str(exc))
        return 1

    output_arg = getattr(args, "output", None)
    if output_arg:
        out_path = Path(output_arg).resolve()
        if out_path.is_dir() or str(output_arg).endswith(("/", "\\")):
            out_path = out_path / pcb_path.name
    else:
        out_path = pcb_path

    header_rows: list[tuple[str, str]] = []
    if raw_file:
        header_rows.append(("Input", str(pcb_path)))
    header_rows.append(("Output", str(out_path)))
    if resolved_cfg_path is not None:
        header_rows.append(("Config", str(resolved_cfg_path)))
    ui.header(
        "Virtual Doc",
        pcb_path.name,
        rows=header_rows,
        auto_detected=pcb_path.name if not raw_file else None,
    )

    t_load = time.perf_counter()
    with ui.spinner(f"Loading {pcb_path.name}..."):
        pcb = KiCadPcb.from_file(pcb_path)
    ui.step_ok("Loaded board", pcb_path.name, elapsed_s=time.perf_counter() - t_load)

    do_backup = vdoc_cfg.backup and not bool(getattr(args, "no_backup", False))
    selected_keys = tuple(layer_map.keys())

    if clear_only:
        removed = clear_baked_virtual_layers(pcb, keys=selected_keys)
        log.info("Cleared %d baked virtual item(s) from %s", removed, pcb_path.name)
        ui.step_ok("Cleared virtual layers", f"{removed} item(s) removed")
        if not dry_run:
            _save_pcb_with_optional_backup(
                pcb, pcb_path=pcb_path, out_path=out_path, backup=do_backup, ui=ui
            )
        ui.summary_banner(
            "Virtual Doc",
            "cleared (dry-run)" if dry_run else "cleared",
            elapsed_s=time.perf_counter() - started,
            ok=True,
            kv_rows=(("Output", str(out_path)), ("Removed", f"{removed} item(s)")),
        )
        return 0

    if clean_only:
        clean_counts = _run_shared_clean(pcb, vdoc_cfg.clean, layer_map)
        summary = _format_clean_summary(clean_counts)
        log.info("Cleaned doc layers on %s: %s", pcb_path.name, summary)
        ui.step_ok("Cleaned doc layers", summary)
        if not dry_run:
            _save_pcb_with_optional_backup(
                pcb, pcb_path=pcb_path, out_path=out_path, backup=do_backup, ui=ui
            )
        ui.summary_banner(
            "Virtual Doc",
            "cleaned (dry-run)" if dry_run else "cleaned",
            elapsed_s=time.perf_counter() - started,
            ok=True,
            kv_rows=(("Output", str(out_path)), ("Cleaned", summary)),
        )
        return 0

    clean_flag = getattr(args, "clean", None)
    clean_enabled = vdoc_cfg.clean.enabled if clean_flag is None else bool(clean_flag)

    # Snapshot FabView from the untouched source board BEFORE clean mutates F.Fab /
    # hides Reference/Value properties (preserves primary-field snapshots and fallback geometry).
    fab_view = pcb.fab(variant=getattr(args, "variant", None)).view()
    fab_view.layers()

    if clean_enabled:
        clean_counts = _run_shared_clean(pcb, vdoc_cfg.clean, layer_map)
        summary = _format_clean_summary(clean_counts)
        log.info("Cleaned doc layers on %s: %s", pcb_path.name, summary)
        ui.step_ok("Cleaned doc layers", summary)

    from kicad_cruncher.kicad_cruncher_cache import PersistentAssemblyHlrCache, command_cache

    kcr_cache, _ = command_cache(
        getattr(args, "cache_dir", None),
        bool(getattr(args, "no_cache", False)),
        pcb_path,
    )
    hlr_cache = PersistentAssemblyHlrCache(kcr_cache) if kcr_cache is not None else None
    vopts = replace(build_virtual_layer_options(vl_settings), hlr_cache=hlr_cache)
    clear_existing = False if bool(getattr(args, "no_clear", False)) else vdoc_cfg.clear_existing
    rename_user_layers = (
        False if bool(getattr(args, "no_rename_layers", False)) else vdoc_cfg.rename_user_layers
    )

    collisions = detect_user_layer_collisions(pcb, selected_keys, layer_map=layer_map)
    if collisions and not force:
        for col in collisions:
            log.error(
                "Occupied target layer %s (for %s): %d existing non-virtual item(s)",
                col.kicad_layer,
                col.virtual_key,
                col.existing_count,
            )
            ui.step_err(
                f"Occupied {col.kicad_layer} ({col.virtual_key}):",
                f"{col.existing_count} existing non-virtual item(s)",
            )
        log.error(
            "Remap target layers in %s / --map, enable clean, or pass --force to overwrite.",
            VDOC_CONFIG_FILENAME,
        )
        ui.step_info(
            "Hint:",
            f"Remap target layers in {VDOC_CONFIG_FILENAME} / --map, pass --clean, or pass --force.",
        )
        return 1

    bake_layer_map = _expand_pair_layer_map(
        layer_map,
        cli_map=cli_map,
        config_layers=vdoc_cfg.layers,
        cli_preset=cli_preset,
        config_preset=vdoc_cfg.layer_preset,
    )
    try:
        with ui.spinner(f"Baking {len(selected_keys)} virtual layer(s)..."):
            report = bake_virtual_layers_to_pcb(
                pcb,
                fab_view,
                BakeVirtualLayersOptions(
                    layers=selected_keys,
                    layer_map=bake_layer_map,
                    virtual_options=vopts,
                    clear_existing=clear_existing,
                    force=force,
                    rename_user_layers=rename_user_layers,
                ),
            )
    except ValueError as exc:
        ui.step_err("Virtual Doc error", str(exc))
        return 1

    total_written = sum(lr.items_written for lr in report.layers)
    ui.section("Virtual Layers", f"({len(report.layers)})")
    key_width = max((len(lr.virtual_key) for lr in report.layers), default=18)
    for lr in report.layers:
        log.info(
            "  %-28s -> %-10s  written=%d  cleared=%d",
            lr.virtual_key,
            lr.kicad_layer,
            lr.items_written,
            lr.removed_previous,
        )
        ui.step_ok(
            lr.virtual_key.ljust(key_width),
            f"{lr.items_written:>4} written, {lr.removed_previous} cleared",
            target=lr.kicad_layer,
        )

    want_stamp_file = bool(getattr(args, "stamp_params", False))
    sync_sch_file = want_stamp_file and not bool(getattr(args, "no_sync_sch", False))
    detected_file_params: dict[str, dict[str, str]] = {}
    if want_stamp_file:
        detected_file_params = detect_virtual_parameters(fab_view, vopts)
        stamped_pcb = stamp_virtual_params_to_pcb(pcb, detected_file_params)
        ui.step_ok(
            "PCB virtual params",
            f"+{stamped_pcb['properties_added']} hidden property(s) "
            f"across {stamped_pcb['footprints_updated']} footprint(s)",
        )

    if dry_run:
        log.info("Dry run complete (%d total item(s)); board not modified.", total_written)
        ui.summary_banner(
            "Virtual Doc",
            "dry-run complete",
            elapsed_s=time.perf_counter() - started,
            ok=True,
            kv_rows=(("Board", str(pcb_path)), ("Items", f"{total_written} item(s) (not saved)")),
        )
        return 0

    _save_pcb_with_optional_backup(
        pcb, pcb_path=pcb_path, out_path=out_path, backup=do_backup, ui=ui
    )
    if sync_sch_file:
        sch_res = stamp_virtual_params_to_project_schematics(
            pcb_path, detected_file_params, dry_run=False
        )
        sch_added = sch_res.get("properties_added", 0)
        sch_syms = sch_res.get("symbols_updated", 0)
        locked = sch_res.get("locked_sheets", [])
        if sch_added:
            ui.step_ok(
                "Schematic params synced",
                f"+{sch_added} hidden property(s) across {sch_syms} symbol(s)",
            )
        if isinstance(locked, list) and locked:
            ui.step_warn(
                "Schematic sheets locked in Eeschema (skipped):",
                ", ".join(str(s) for s in locked),
            )
    log.info("Wrote baked KiCad PCB (%d item(s)): %s", total_written, out_path)
    ui.summary_banner(
        "Virtual Doc",
        "complete",
        elapsed_s=time.perf_counter() - started,
        ok=True,
        kv_rows=(
            ("Output", str(out_path)),
            ("Baked", f"{total_written} item(s) across {len(report.layers)} layer(s)"),
        ),
    )
    return 0


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> None:
    """Register ``vdoc`` (alias ``virtual-doc``) on the CLI parser."""
    parser = subparsers.add_parser(
        "vdoc",
        aliases=["virtual-doc"],
        help="Clean and bake FabView virtual documentation layers onto KiCad Fab/User layers",
        description=(
            "Clean legacy documentation-layer artwork (shared with `kcr pcb clean`) and bake "
            "canonical FabView virtual layers (CUTOUTS, PIN1_*, DIODES_*, CAPACITORS_*, "
            "INDUCTORS_*, RESISTORS_*, ASSEMBLY_OUTLINES_*, ASSEMBLY_DESIGNATORS_*, "
            "PAD_LABELS_*) onto KiCad F.Fab/B.Fab/User.* layers as grouped native graphic items."
        ),
    )
    parser.add_argument(
        "file",
        nargs="?",
        help=(
            "Input .kicad_pcb, .kicad_pro, .kicad_mod, or .pretty footprint library "
            "(auto-detects single board/project/library in cwd)"
        ),
    )
    parser.add_argument("--doc", dest="pcbdoc", help="Board filename/stem when input is .kicad_pro")
    from kicad_cruncher.kicad_cruncher_cache import add_cache_arguments
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(
        parser,
        include_reload=True,
        live_help="Refresh virtual documentation layers on the open PCB through KiCad IPC",
        reload_help="Save, apply the verified footprint-owned bake, and reload the PCB (clears undo)",
    )
    add_cache_arguments(parser)
    parser.add_argument("--config", help=f"Path to {VDOC_CONFIG_FILENAME}")
    parser.add_argument(
        "--init-config",
        action="store_true",
        help=f"Write a commented default {VDOC_CONFIG_FILENAME} template and exit",
    )
    parser.add_argument(
        "--force-config",
        action="store_true",
        help="Overwrite an existing config file when used with --init-config",
    )
    parser.add_argument(
        "--preset",
        choices=["fab", "fab-outlines", "fab_outlines", "user-only", "user_only"],
        default=None,
        help=(
            "Target layer layout preset: user-only (board default: all virtual layers on "
            "named User.1..User.9), fab-outlines (F.Fab/B.Fab get outlines only, "
            "designators on User.6/7), or fab (standalone footprint default: "
            "F.Fab/B.Fab get outlines+designators)"
        ),
    )
    parser.add_argument(
        "--layers",
        action="append",
        help="Comma-separated canonical virtual layer keys to bake (default: all configured layers)",
    )
    parser.add_argument(
        "--outlines-only",
        "--fab-only",
        dest="outlines_only",
        action="store_true",
        help=(
            "Bake only assembly outlines (User.6/User.7 under default board preset, or "
            "F.Fab/B.Fab under fab/fab-outlines/footprint mode) without diodes, passives, "
            "Pin 1 markers, cutouts, or designators"
        ),
    )
    parser.add_argument(
        "--map",
        action="append",
        help="Explicit virtual-to-KiCad layer mapping KEY=LAYER (repeatable or comma-separated)",
    )
    parser.add_argument("--variant", help="Board assembly variant name")
    clean_group = parser.add_mutually_exclusive_group()
    clean_group.add_argument(
        "--clean",
        dest="clean",
        action="store_true",
        default=None,
        help="Run shared PCB doc-layer cleanup before baking (overrides vdoc.jsonc clean.enabled)",
    )
    clean_group.add_argument(
        "--no-clean",
        dest="clean",
        action="store_false",
        default=None,
        help="Skip PCB doc-layer cleanup before baking",
    )
    parser.add_argument(
        "--clean-only",
        action="store_true",
        help="Run the shared PCB doc-layer cleanup without baking new virtual layers",
    )
    parser.add_argument(
        "--stamp-params",
        action="store_true",
        help=(
            "Auto-stamp missing detected virtual-layer parameters (ASSEMBLY_OUTLINE, PIN1_PAD, "
            "PIN1_STYLE, DIODE_TYPE, RESISTOR_STYLE, etc.) as hidden properties on PCB footprints "
            "and sibling schematic symbols"
        ),
    )
    parser.add_argument(
        "--no-sync-sch",
        action="store_true",
        help="With --stamp-params, stamp PCB footprints only without updating .kicad_sch symbols",
    )
    parser.add_argument(
        "--no-rename-layers",
        action="store_true",
        help="Do not set KiCad User.N layer display names from baked virtual layers",
    )
    parser.add_argument(
        "--no-clear",
        action="store_true",
        help="Keep previously baked Virtual_* groups instead of clearing before baking",
    )
    parser.add_argument(
        "--clear-only",
        action="store_true",
        help="Remove baked Virtual_* groups for the selected layers without baking new items",
    )
    parser.add_argument(
        "--force",
        action="store_true",
        help="Allow baking onto KiCad layers that still hold non-virtual artwork",
    )
    parser.add_argument(
        "--no-backup",
        action="store_true",
        help="Skip creating a <board>.kicad_pcb.bak backup when editing in place",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Preview cleanup and baked virtual layers without modifying the PCB",
    )
    parser.add_argument(
        "-o",
        "--output",
        help="Write the baked .kicad_pcb / .kicad_mod / .pretty to a separate file or directory",
    )
    parser.add_argument(
        "--filter",
        help="Glob filter for .kicad_mod filenames/stems when targeting a .pretty library",
    )
    parser.add_argument(
        "--embedded-only",
        action="store_true",
        help="Resolve only embedded kicad-embed:// STEP models; skip external KiCad 3D libraries",
    )
    parser.add_argument(
        "--model-search-dir",
        action="append",
        default=[],
        help="Additional 3D model search directory for footprint library mode (repeatable)",
    )
    parser.add_argument(
        "--ref",
        help="Override transient classification reference (e.g. D1, C1, R1, U1) in footprint mode",
    )
    parser.add_argument(
        "--diode-type",
        choices=["normal", "led", "schottky", "zener", "tvs"],
        help="Explicit diode subtype override in footprint library mode",
    )
    parser.add_argument(
        "--cathode-pad",
        help="Explicit cathode pad name override (e.g. 1, K) in footprint library mode",
    )
    parser.add_argument(
        "--anode-pad",
        help="Explicit anode pad name override (e.g. 2, A) in footprint library mode",
    )
    parser.add_argument(
        "--positive-pad",
        help="Explicit positive pad name override in footprint library mode",
    )
    parser.add_argument(
        "--negative-pad",
        help="Explicit negative pad name override in footprint library mode",
    )
    parser.add_argument(
        "--pin1-pad",
        help="Explicit Pin 1 pad name override in footprint library mode",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON report (footprint library mode and --live board mode)",
    )
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=argparse.SUPPRESS,
        help="Disable ANSI colors and animated spinners",
    )
    parser.set_defaults(handler=cmd_vdoc)


__all__ = [
    "cmd_vdoc",
    "register_parser",
]
