"""Project asset health and model-reference diagnostics command."""

from __future__ import annotations

import argparse
import json
import logging
import re
import time
from collections import Counter
from pathlib import Path
from typing import Any, cast

from colorama import Fore, Style

from kicad_cruncher._cruncher_console import CruncherUI
from kicad_cruncher.kicad_cruncher_assembly_part_rules import (
    BOARD_ONLY,
    EDGE_CUTS,
    NO_PADS,
    PAD_BOUNDS,
    PAD_SHAPE,
    part_rule,
)
from kicad_cruncher.kicad_cruncher_common import find_kicad_project_in_cwd, resolve_output_dir
from kicad_cruncher.kicad_cruncher_pcb_board_occlusion import reference_value, tag

log = logging.getLogger(__name__)

_MAX_TABLE_ROWS = 15
_REF_PREFIX_RE = re.compile(r"^([A-Za-z]+)")

_TEST_POINT_PREFIXES = frozenset({"TP", "TEST", "PROBE"})
_FIDUCIAL_PREFIXES = frozenset({"FID", "FD"})
_MOUNTING_HOLE_PREFIXES = frozenset({"H", "MH", "MP", "MTG", "HOLE"})

_TEST_POINT_TOKENS = ("testpoint", "test_point", "testpad", "test_pad")
_FIDUCIAL_TOKENS = ("fiducial",)
_MOUNTING_HOLE_TOKENS = ("mountinghole", "mounting_hole", "mountingpad", "mounting_pad", "tooling")
_NET_TIE_OR_JUMPER_TOKENS = ("nettie", "net_tie", "solderjumper", "solder_jumper")


def _write_json(path: Path, payload: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def _scan_assets_with_progress(project_path: Path, ui: CruncherUI) -> dict[str, object]:
    from kicad_monkey.kicad_library_extraction import scan_project_assets

    with ui.spinner("Scanning project assets and 3D models...") as spin:

        def progress(message: str) -> None:
            spin.update(f"Scanning: {message}")

        return cast(
            dict[str, object],
            scan_project_assets(project_path, progress=progress).to_dict(),
        )


def _resolve_input_project(file_arg: str | None, ui: CruncherUI) -> tuple[Path | None, bool]:
    if file_arg:
        path = Path(file_arg)
        if not path.exists():
            ui.step_err("Input project does not exist:", str(path))
            return None, False
        if path.suffix != ".kicad_pro":
            ui.step_err("health requires a .kicad_pro input:", str(path))
            return None, False
        return path, False

    project = find_kicad_project_in_cwd()
    if project is None:
        ui.step_err(
            "No input provided",
            "and current directory does not contain exactly one .kicad_pro",
        )
        return None, False
    return project, True


def _dict_list(value: object) -> list[dict[str, object]]:
    if not isinstance(value, list | tuple):
        return []
    out: list[dict[str, object]] = []
    for item in value:
        if isinstance(item, dict):
            out.append({str(key): item[key] for key in item})
    return out


def _string_list(value: object) -> list[str]:
    if not isinstance(value, list | tuple):
        return []
    return [str(item) for item in value]


def _sequence_len(value: object) -> int:
    if isinstance(value, list | tuple):
        return len(value)
    return 0


def _object_int(value: object) -> int:
    if isinstance(value, bool):
        return int(value)
    if isinstance(value, int):
        return value
    if isinstance(value, str):
        try:
            return int(value)
        except ValueError:
            return 0
    return 0


def _ref_prefix(designator: str) -> str:
    match = _REF_PREFIX_RE.match(designator.strip())
    return match.group(1).upper() if match else ""


def _footprint_search_blob(footprint: Any) -> str:
    parts = [
        str(getattr(footprint, "library_link", "") or ""),
        str(getattr(footprint, "descr", "") or ""),
        str(getattr(footprint, "tags", "") or ""),
    ]
    return " ".join(parts).lower()


def _classify_model_less_footprint(footprint: Any) -> tuple[str | None, str, int]:
    """Classify a footprint without a visible 3D model.

    Returns ``(exempt_reason, rule, pad_count)`` where ``exempt_reason`` is
    ``None`` when the footprint should be flagged as an actionable missing-3D-model
    warning, or a stable reason token when the footprint is expected to lack a
    3D model (test points, fiducials, mounting holes, board-only, Edge.Cuts,
    no-pad graphics, DNP, non-BOM/non-POS etched features).

    Guardrail: reference/footprint heuristics for ``test_point``, ``fiducial``,
    and ``mounting_hole`` only exempt single-pad / NPTH-only (``pad_shape``)
    footprints so a multi-pin header named ``TP1`` still gets flagged.
    """
    rule = part_rule(footprint)
    if rule is None:
        return None, "visible_model", len(getattr(footprint, "pads", None) or ())

    pads = list(getattr(footprint, "pads", None) or [])
    pad_count = len(pads)
    attrs = {str(a).strip().lower() for a in (getattr(footprint, "attr", None) or ())}
    designator = reference_value(footprint)
    prefix = _ref_prefix(designator)
    blob = _footprint_search_blob(footprint)

    if rule == EDGE_CUTS:
        return "edge_cuts", rule, pad_count
    if rule == BOARD_ONLY or "board_only" in attrs:
        return "board_only", rule, pad_count
    if rule == NO_PADS:
        return "no_pads", rule, pad_count
    if "dnp" in attrs:
        return "dnp", rule, pad_count
    if "exclude_from_bom" in attrs and "exclude_from_pos_files" in attrs:
        return "non_bom_non_pos", rule, pad_count

    net_ties = getattr(footprint, "net_tie_pad_groups", None) or ()
    if net_ties or (
        "exclude_from_bom" in attrs and any(tok in blob for tok in _NET_TIE_OR_JUMPER_TOKENS)
    ):
        return "net_tie_or_jumper", rule, pad_count

    if rule == PAD_SHAPE:
        has_copper = any(
            tag(p.pad_type) != "np_thru_hole" and any(str(layer).endswith(".Cu") for layer in p.layers)
            for p in pads
        )
        has_npth = any(tag(p.pad_type) == "np_thru_hole" for p in pads)
        if not has_copper and has_npth:
            return "mounting_hole", rule, pad_count
        if prefix in _FIDUCIAL_PREFIXES or any(tok in blob for tok in _FIDUCIAL_TOKENS):
            return "fiducial", rule, pad_count
        if prefix in _MOUNTING_HOLE_PREFIXES or any(tok in blob for tok in _MOUNTING_HOLE_TOKENS):
            return "mounting_hole", rule, pad_count
        if prefix in _TEST_POINT_PREFIXES or any(tok in blob for tok in _TEST_POINT_TOKENS):
            return "test_point", rule, pad_count

    return None, rule, pad_count


def _classify_pcb_footprints(
    pcbs: list[str],
) -> tuple[list[dict[str, object]], list[dict[str, object]], dict[str, int]] | None:
    """Inspect existing project PCBs to split actionable vs exempt model-less footprints.

    Returns ``None`` when no listed PCB exists on disk (e.g., synthetic unit tests
    calling ``_health_payload`` directly without PCB files), preserving fallback behavior.
    """
    existing_pcbs = [Path(p) for p in pcbs if p and Path(p).is_file()]
    if not existing_pcbs:
        return None

    from kicad_monkey import KiCadPcb

    actionable_groups: dict[tuple[str, str, str], dict[str, object]] = {}
    exempt_groups: dict[tuple[str, str, str], dict[str, object]] = {}
    total_placed = 0
    modeled_placed = 0
    exempt_placed = 0
    actionable_placed = 0

    for pcb_path in existing_pcbs:
        try:
            pcb = KiCadPcb.from_file(pcb_path)
        except Exception:
            return None

        source_str = str(pcb_path)
        for fp in pcb.footprints:
            total_placed += 1
            visible_models = [m for m in (fp.models or ()) if not getattr(m, "hidden", False)]
            if visible_models:
                modeled_placed += 1
                continue

            exempt_reason, rule, pad_count = _classify_model_less_footprint(fp)
            fp_name = str(getattr(fp, "library_link", "") or "<unknown footprint>")
            designator = reference_value(fp) or "<unreferenced>"
            hidden_only = bool(fp.models) and not visible_models

            if exempt_reason is not None:
                exempt_placed += 1
                key = (source_str, fp_name, exempt_reason)
                bucket = exempt_groups.get(key)
                if bucket is None:
                    bucket = {
                        "footprint": fp_name,
                        "source_path": source_str,
                        "reason": exempt_reason,
                        "part_rule": rule,
                        "pad_count": pad_count,
                        "designators": [],
                        "instance_count": 0,
                    }
                    exempt_groups[key] = bucket
                desigs = cast(list[str], bucket["designators"])
                desigs.append(designator)
                bucket["instance_count"] = len(desigs)
            else:
                actionable_placed += 1
                key = (source_str, fp_name, rule)
                bucket = actionable_groups.get(key)
                if bucket is None:
                    bucket = {
                        "footprint": fp_name,
                        "source_path": source_str,
                        "part_rule": rule,
                        "pad_count": pad_count,
                        "hidden_only_models": hidden_only,
                        "designators": [],
                        "instance_count": 0,
                    }
                    actionable_groups[key] = bucket
                desigs = cast(list[str], bucket["designators"])
                desigs.append(designator)
                bucket["instance_count"] = len(desigs)

    def _sort_key(item: dict[str, object]) -> tuple[int, str, str]:
        return (-_object_int(item.get("instance_count", 0)), str(item["footprint"]), str(item["source_path"]))

    actionable = sorted(actionable_groups.values(), key=_sort_key)
    exempt = sorted(exempt_groups.values(), key=_sort_key)
    for item in (*actionable, *exempt):
        item["designators"] = sorted(cast(list[str], item["designators"]))

    fitted_requiring_models = modeled_placed + actionable_placed
    coverage_stats = {
        "total_placed_footprints": total_placed,
        "modeled_footprints": modeled_placed,
        "fitted_footprints": fitted_requiring_models,
        "exempt_footprints_without_models": len(exempt),
        "exempt_footprint_instances_without_models": exempt_placed,
        "actionable_footprint_instances_without_models": actionable_placed,
    }
    return actionable, exempt, coverage_stats


def _model_reference_issue(ref: dict[str, object], *, require_embedded: bool = False) -> str | None:
    kind = str(ref.get("reference_kind", ""))
    if kind == "embedded":
        if not bool(ref.get("has_embedded_payload")):
            return "missing_embedded_payload"
        return None
    if not bool(ref.get("exists")):
        return "missing_or_unresolved_model"
    if require_embedded:
        return "external_model_reference"
    return None


def _is_wrl_only_ref(ref: dict[str, object]) -> bool:
    """Return True when a resolved reference points to a .wrl with no .step/.stp sibling."""
    if not bool(ref.get("exists")):
        return False
    resolved = str(ref.get("resolved_path", "") or ref.get("model_path", "") or "")
    return Path(resolved).suffix.lower() == ".wrl"


def _is_external_resolved_ref(ref: dict[str, object]) -> bool:
    return str(ref.get("reference_kind", "")) != "embedded" and bool(ref.get("exists"))


def _model_issue_key(ref: dict[str, object]) -> str:
    """Return the unique-model-file identity used to de-duplicate model issues."""
    for field in ("resolved_path", "model_path", "embedded_name", "path"):
        value = str(ref.get(field, "") or "")
        if value:
            return value
    return ""


def _model_reference_site(ref: dict[str, object]) -> dict[str, object]:
    """Return the place a model is referenced, for listing under a grouped issue."""
    return {
        "source_kind": ref.get("source_kind", ""),
        "source_path": ref.get("source_path", ""),
        "owner": ref.get("owner", ""),
    }


def _health_payload(
    project_path: Path,
    asset_scan: dict[str, object],
    *,
    require_embedded: bool = False,
) -> dict[str, object]:
    model_refs = _dict_list(asset_scan.get("model_references", []))
    raw_footprints_without_models = _dict_list(asset_scan.get("footprints_without_models", []))
    diagnostics = _string_list(asset_scan.get("diagnostics", ()))
    pcbs = _string_list(asset_scan.get("pcbs", ()))
    kind_counts = Counter(str(ref.get("reference_kind", "unknown")) for ref in model_refs)

    classified = _classify_pcb_footprints(pcbs)
    if classified is not None:
        footprints_without_models, exempt_without_models, coverage_stats = classified
    else:
        footprints_without_models = raw_footprints_without_models
        exempt_without_models = []
        coverage_stats = {}

    issue_refs: list[dict[str, object]] = []
    issue_counts: Counter[str] = Counter()
    grouped_issues: dict[tuple[str, str], dict[str, object]] = {}
    wrl_only_refs: list[dict[str, object]] = []
    wrl_only_seen: set[str] = set()
    external_resolved_keys: set[str] = set()

    for ref in model_refs:
        if _is_wrl_only_ref(ref):
            wrl_key = _model_issue_key(ref)
            if wrl_key and wrl_key not in wrl_only_seen:
                wrl_only_seen.add(wrl_key)
                wrl_only_refs.append(dict(ref))
        if _is_external_resolved_ref(ref):
            ext_key = _model_issue_key(ref)
            if ext_key:
                external_resolved_keys.add(ext_key)

        issue = _model_reference_issue(ref, require_embedded=require_embedded)
        if issue is None:
            continue
        group_key = (issue, _model_issue_key(ref))
        group = grouped_issues.get(group_key)
        if group is None:
            group = dict(ref)
            group["issue"] = issue
            group["references"] = []
            grouped_issues[group_key] = group
            issue_refs.append(group)
            issue_counts[issue] += 1
        references = group["references"]
        assert isinstance(references, list)
        references.append(_model_reference_site(ref))
        group["reference_count"] = len(references)

    if footprints_without_models:
        issue_counts["footprint_without_model"] = len(footprints_without_models)
    if diagnostics:
        issue_counts["diagnostic"] = len(diagnostics)
    issue_count = len(issue_refs) + len(footprints_without_models) + len(diagnostics)
    footprint_instances_without_models = sum(
        _object_int(ref.get("instance_count", 0)) for ref in footprints_without_models
    )

    exempt_reason_counts = Counter(
        str(item.get("reason", "other"))
        for item in exempt_without_models
        for _ in range(max(1, _object_int(item.get("instance_count", 1))))
    )

    summary: dict[str, object] = {
        "schematics": _sequence_len(asset_scan.get("schematics", ())),
        "pcbs": len(pcbs),
        "symbol_libraries": _sequence_len(asset_scan.get("symbol_libraries", ())),
        "pretty_libraries": _sequence_len(asset_scan.get("pretty_libraries", ())),
        "footprint_files": _sequence_len(asset_scan.get("footprint_files", ())),
        "model_references": len(model_refs),
        "model_reference_kinds": dict(sorted(kind_counts.items())),
        "external_resolved_models": len(external_resolved_keys),
        "wrl_only_models": len(wrl_only_refs),
        "footprints_without_models": len(footprints_without_models),
        "footprint_instances_without_models": footprint_instances_without_models,
        "exempt_footprints_without_models": len(exempt_without_models),
        "exempt_footprint_instances_without_models": sum(
            _object_int(item.get("instance_count", 0)) for item in exempt_without_models
        ),
        "exempt_reason_counts": dict(sorted(exempt_reason_counts.items())),
        "issues": issue_count,
        "issue_kinds": dict(sorted(issue_counts.items())),
    }
    if coverage_stats:
        fitted = coverage_stats["fitted_footprints"]
        modeled = coverage_stats["modeled_footprints"]
        summary["total_placed_footprints"] = coverage_stats["total_placed_footprints"]
        summary["modeled_footprints"] = modeled
        summary["fitted_footprints"] = fitted
        summary["model_coverage_pct"] = round((100.0 * modeled / fitted), 1) if fitted > 0 else 100.0

    return {
        "schema": "kicad_cruncher.project_health.a0",
        "project": str(project_path),
        "ok": issue_count == 0,
        "summary": summary,
        "issues": {
            "model_references": issue_refs,
            "footprints_without_models": footprints_without_models,
            "exempt_footprints_without_models": exempt_without_models,
            "wrl_only_models": wrl_only_refs,
            "diagnostics": diagnostics,
        },
        "assets": asset_scan,
    }


def _issue_kind_lines(summary: dict[object, object]) -> list[str]:
    issue_kinds = summary.get("issue_kinds", {})
    if not isinstance(issue_kinds, dict) or not issue_kinds:
        return []
    return [
        f"- {kind}: `{count}`"
        for kind, count in sorted(issue_kinds.items(), key=lambda item: str(item[0]))
    ]


def _model_issue_example(ref: dict[str, object]) -> str:
    issue = str(ref.get("issue", "model_reference"))
    model_path = str(ref.get("model_path", "") or ref.get("path", "") or "<unknown model>")
    source = str(ref.get("source", "") or ref.get("source_path", "") or "")
    if source:
        return f"- {issue}: `{model_path}` from `{source}`"
    return f"- {issue}: `{model_path}`"


def _model_issue_example_lines(model_refs: object, *, limit: int) -> list[str]:
    if not isinstance(model_refs, list):
        return []

    lines_by_kind: dict[str, list[str]] = {}
    for ref in model_refs:
        if not isinstance(ref, dict):
            continue
        issue = str(ref.get("issue", "model_reference"))
        lines = lines_by_kind.setdefault(issue, [])
        example = _model_issue_example(ref)
        if example not in lines and len(lines) < 2:
            lines.append(example)

    lines: list[str] = []
    for issue in sorted(lines_by_kind):
        lines.extend(lines_by_kind[issue])
        if len(lines) >= limit:
            return lines[:limit]
    return lines


def _diagnostic_example_lines(diagnostics: object, *, limit: int) -> list[str]:
    if not isinstance(diagnostics, list) or limit <= 0:
        return []
    return [f"- diagnostic: `{diagnostic}`" for diagnostic in diagnostics[:limit]]


def _footprint_without_model_example(ref: dict[str, object]) -> str:
    footprint = str(ref.get("footprint", "") or "<unknown footprint>")
    designators = _string_list(ref.get("designators", ()))
    shown = ", ".join(designators)
    return f"- footprint_without_model: `{footprint}` refs `{shown}`"


def _footprint_without_model_example_lines(footprints: object, *, limit: int) -> list[str]:
    if not isinstance(footprints, list) or limit <= 0:
        return []
    lines: list[str] = []
    for ref in footprints[:limit]:
        if isinstance(ref, dict):
            lines.append(_footprint_without_model_example(ref))
    return lines


def _issue_example_lines(report: dict[str, object], *, limit: int = 12) -> list[str]:
    issues = report.get("issues", {})
    if not isinstance(issues, dict):
        return []

    lines = _model_issue_example_lines(issues.get("model_references", []), limit=limit)
    remaining = limit - len(lines)
    lines.extend(
        _footprint_without_model_example_lines(
            issues.get("footprints_without_models", []),
            limit=remaining,
        )
    )
    remaining = limit - len(lines)
    lines.extend(_diagnostic_example_lines(issues.get("diagnostics", []), limit=remaining))
    return lines


def _format_designator_sample(designators: list[str], *, max_items: int = 6) -> str:
    if len(designators) <= max_items:
        return ", ".join(designators)
    return f"{', '.join(designators[:max_items])}, +{len(designators) - max_items} more"


def _render_health_ui(
    ui: CruncherUI,
    report: dict[str, object],
    *,
    report_path: Path,
    readme_path: Path,
    elapsed_s: float,
    show_exempt: bool,
    show_all: bool,
) -> None:
    summary = cast(dict[str, object], report["summary"])
    issues = cast(dict[str, object], report["issues"])
    model_issues = _dict_list(issues.get("model_references", []))
    missing_fps = _dict_list(issues.get("footprints_without_models", []))
    exempt_fps = _dict_list(issues.get("exempt_footprints_without_models", []))
    wrl_only = _dict_list(issues.get("wrl_only_models", []))
    diagnostics = _string_list(issues.get("diagnostics", []))

    ui.section("Inventory & 3D Coverage")
    ui.step_info(
        "Assets",
        (
            f"{summary['schematics']} schematic(s), {summary['pcbs']} PCB(s), "
            f"{summary['symbol_libraries']} symbol lib(s), "
            f"{summary['pretty_libraries']} pretty lib(s) ({summary['footprint_files']} .kicad_mod)"
        ),
    )

    if "fitted_footprints" in summary:
        modeled = _object_int(summary["modeled_footprints"])
        fitted = _object_int(summary["fitted_footprints"])
        pct = summary.get("model_coverage_pct", 100.0)
        exempt_inst = _object_int(summary.get("exempt_footprint_instances_without_models", 0))
        exempt_note = f" ({exempt_inst} mechanical/TP/FID/DNP exempt)" if exempt_inst else ""
        if modeled == fitted:
            ui.step_ok(
                "3D Models",
                f"{modeled}/{fitted} fitted footprints modeled ({pct}%){exempt_note}",
            )
        else:
            missing_inst = _object_int(summary.get("footprint_instances_without_models", 0))
            ui.step_warn(
                "3D Models",
                f"{modeled}/{fitted} fitted footprints modeled ({pct}%), "
                f"{missing_inst} missing{exempt_note}",
            )

    kind_counts = summary.get("model_reference_kinds", {})
    if isinstance(kind_counts, dict) and kind_counts:
        breakdown = ", ".join(f"{count} {kind}" for kind, count in sorted(kind_counts.items()))
        ui.step_info(f"Model Refs ({summary['model_references']})", breakdown)
    else:
        ui.step_info("Model Refs", "0")

    ext_count = _object_int(summary.get("external_resolved_models", 0))
    if ext_count:
        ui.step_info(
            "Portability",
            f"{ext_count} unique external model(s) resolved locally (not embedded)",
        )

    if wrl_only:
        sample = ", ".join(
            Path(str(ref.get("model_path", "") or ref.get("resolved_path", ""))).name
            for ref in wrl_only[:4]
        )
        suffix = f", +{len(wrl_only) - 4} more" if len(wrl_only) > 4 else ""
        ui.step_warn(
            "WRL-only models",
            f"{len(wrl_only)} model(s) have no .step/.stp sibling (STEP required for HLR/Toon): {sample}{suffix}",
        )

    hard_errors = len(model_issues) + len(diagnostics)
    if hard_errors:
        ui.section("Broken References & Diagnostics", f"{hard_errors} issue(s)")
        rows: list[tuple[str, str, str, str]] = []
        for ref in model_issues:
            kind = str(ref.get("issue", "model_reference"))
            count = str(_object_int(ref.get("reference_count", 1)))
            model_name = str(ref.get("model_path", "") or ref.get("embedded_name", "") or "<unknown>")
            refs_list = _dict_list(ref.get("references", []))
            source = str(refs_list[0].get("owner", "") or refs_list[0].get("source_path", "")) if refs_list else ""
            rows.append((kind, count, model_name, source))
        for diag in diagnostics:
            rows.append(("diagnostic", "1", diag, ""))
        shown_rows = rows if show_all else rows[:_MAX_TABLE_ROWS]
        ui.table(
            ("KIND", "REFS", "MODEL / DIAGNOSTIC", "SAMPLE SOURCE"),
            shown_rows,
            right_align=(1,),
            col_colors={
                0: f"{Fore.RED}{Style.BRIGHT}",
                1: Fore.YELLOW,
                2: Fore.CYAN,
                3: Style.DIM,
            },
            max_widths={2: 52, 3: 30},
            always_show=True,
        )
        if not show_all and len(rows) > _MAX_TABLE_ROWS:
            ui.step_info(
                f"... and {len(rows) - _MAX_TABLE_ROWS} more",
                "see project_health.json or pass --show-all",
            )

    if missing_fps:
        missing_inst = _object_int(summary.get("footprint_instances_without_models", 0))
        ui.section(
            "Missing 3D Models",
            f"{len(missing_fps)} footprint(s), {missing_inst} instance(s)",
        )
        fp_rows: list[tuple[str, str, str, str]] = []
        for item in missing_fps:
            qty = str(_object_int(item.get("instance_count", 0)))
            fp_name = str(item.get("footprint", "<unknown>"))
            rule = str(item.get("part_rule", PAD_BOUNDS))
            if bool(item.get("hidden_only_models")):
                rule = f"{rule} (hidden)"
            desigs = _format_designator_sample(_string_list(item.get("designators", [])))
            fp_rows.append((qty, fp_name, rule, desigs))
        shown_fp = fp_rows if show_all else fp_rows[:_MAX_TABLE_ROWS]
        ui.table(
            ("QTY", "FOOTPRINT", "RULE", "DESIGNATORS"),
            shown_fp,
            right_align=(0,),
            col_colors={
                0: f"{Fore.YELLOW}{Style.BRIGHT}",
                1: Fore.CYAN,
                2: Style.DIM,
            },
            max_widths={1: 44, 3: 36},
            always_show=True,
        )
        if not show_all and len(fp_rows) > _MAX_TABLE_ROWS:
            ui.step_info(
                f"... and {len(fp_rows) - _MAX_TABLE_ROWS} more footprint(s)",
                "see project_health.json or pass --show-all",
            )

    if exempt_fps:
        reason_counts = summary.get("exempt_reason_counts", {})
        exempt_inst = _object_int(summary.get("exempt_footprint_instances_without_models", 0))
        if isinstance(reason_counts, dict) and reason_counts:
            breakdown = ", ".join(
                f"{count} {reason}"
                for reason, count in sorted(reason_counts.items(), key=lambda kv: (-int(kv[1]), str(kv[0])))
            )
            ui.step_info(
                f"Ignored (expected model-less: {exempt_inst})",
                breakdown + ("" if show_exempt else " (use --show-exempt to list)"),
            )
        if show_exempt:
            ui.section("Exempt Model-Less Footprints", f"{len(exempt_fps)} group(s)")
            ex_rows = [
                (
                    str(_object_int(item.get("instance_count", 0))),
                    str(item.get("reason", "")),
                    str(item.get("footprint", "<unknown>")),
                    _format_designator_sample(_string_list(item.get("designators", []))),
                )
                for item in exempt_fps
            ]
            ui.table(
                ("QTY", "REASON", "FOOTPRINT", "DESIGNATORS"),
                ex_rows,
                right_align=(0,),
                col_colors={0: Style.DIM, 1: Fore.CYAN, 3: Style.DIM},
                max_widths={2: 42, 3: 34},
            )

    ok = bool(report["ok"])
    if ok:
        status = "healthy"
        severity = "ok"
    elif hard_errors > 0:
        parts = [f"{hard_errors} error(s)"]
        if missing_fps:
            parts.append(f"{len(missing_fps)} missing model(s)")
        status = ", ".join(parts)
        severity = "error"
    else:
        status = f"{len(missing_fps)} missing model(s)"
        severity = "warn"

    ui.summary_banner(
        "Project Health",
        status,
        elapsed_s=elapsed_s,
        ok=ok,
        severity=severity,
        kv_rows=[
            ("JSON", str(report_path)),
            ("README", str(readme_path)),
        ],
    )


def _readme_text(report: dict[str, object]) -> str:
    summary = cast(dict[str, object], report["summary"])
    issue_kind_lines = _issue_kind_lines(summary)
    issue_example_lines = _issue_example_lines(report)
    issue_kinds = "\n".join(issue_kind_lines)
    issue_examples = "\n".join(issue_example_lines)
    details = ""
    if issue_kinds:
        details += "\nIssue kinds:\n\n" + issue_kinds + "\n"
    if issue_examples:
        details += "\nExample issues:\n\n" + issue_examples + "\n"

    kind_counts = summary.get("model_reference_kinds", {})
    ref_kinds_str = (
        ", ".join(f"{k}={v}" for k, v in sorted(kind_counts.items()))
        if isinstance(kind_counts, dict) and kind_counts
        else "none"
    )
    exempt_inst = _object_int(summary.get("exempt_footprint_instances_without_models", 0))
    coverage_line = (
        f"- Fitted 3D model coverage: `{summary['modeled_footprints']}/{summary['fitted_footprints']} "
        f"({summary['model_coverage_pct']}%)`\n"
        if "fitted_footprints" in summary
        else ""
    )

    return (
        "# KiCad Project Health\n\n"
        f"Source project: `{report['project']}`\n\n"
        f"Status: `{'ok' if report['ok'] else 'issues'}`\n\n"
        "Summary:\n\n"
        f"- Schematics: `{summary['schematics']}`\n"
        f"- PCBs: `{summary['pcbs']}`\n"
        f"- Symbol libraries: `{summary['symbol_libraries']}`\n"
        f"- Pretty libraries: `{summary['pretty_libraries']}`\n"
        f"- Footprint files: `{summary['footprint_files']}`\n"
        f"- Model references: `{summary['model_references']}` ({ref_kinds_str})\n"
        f"{coverage_line}"
        f"- Footprints without models (actionable): `{summary['footprints_without_models']}`\n"
        f"- Footprint instances without models (actionable): "
        f"`{summary['footprint_instances_without_models']}`\n"
        f"- Exempt model-less instances (TP/FID/MH/board-only/DNP): `{exempt_inst}`\n"
        f"- WRL-only models (no STEP sibling): `{summary.get('wrl_only_models', 0)}`\n"
        f"- Issues: `{summary['issues']}`\n\n"
        f"{details}"
        "Generated artifacts:\n\n"
        "- Report: `project_health.json`\n\n"
        "This command is non-destructive. It scans project assets and model "
        "references without editing schematic, PCB, or library files.\n"
    )


def cmd_health(args: argparse.Namespace) -> int:
    """Run non-destructive project asset health checks."""
    from kicad_cruncher.kicad_cruncher_live_ipc import LiveIpcError, live_pcb_read_context

    ui = CruncherUI.from_args(args)
    try:
        with live_pcb_read_context(args, client_name="kcr-health", prefer_project=True):
            return _cmd_health_body(args, ui)
    except (OSError, ValueError, RuntimeError, LiveIpcError) as exc:
        ui.step_err("Project health live error:", str(exc))
        return 1


def _cmd_health_body(args: argparse.Namespace, ui: CruncherUI) -> int:
    project_path, auto_detected = _resolve_input_project(
        str(args.file) if args.file else None,
        ui,
    )
    if project_path is None:
        return 1

    output_dir = resolve_output_dir(args.output, "health")
    header_rows = [("Output", str(output_dir))]
    if not auto_detected:
        header_rows.insert(0, ("Project", str(project_path)))
    ui.header(
        "Project Health",
        project_path.name,
        rows=header_rows,
        auto_detected=str(project_path) if auto_detected else None,
    )

    try:
        started = time.perf_counter()
        asset_scan = _scan_assets_with_progress(project_path, ui)
        report = _health_payload(
            project_path,
            asset_scan,
            require_embedded=bool(getattr(args, "require_embedded", False)),
        )
        report_path = output_dir / "project_health.json"
        readme_path = output_dir / "README.md"
        _write_json(report_path, report)
        readme_path.write_text(_readme_text(report), encoding="utf-8")
    except Exception as exc:
        ui.step_err("Project health failed:", str(exc))
        return 1

    elapsed_s = time.perf_counter() - started
    _render_health_ui(
        ui,
        report,
        report_path=report_path,
        readme_path=readme_path,
        elapsed_s=elapsed_s,
        show_exempt=bool(getattr(args, "show_exempt", False)),
        show_all=bool(getattr(args, "show_all", False)),
    )
    if bool(getattr(args, "json", False)):
        print(json.dumps(report, indent=2, sort_keys=True))
    if bool(args.fail_on_issues) and not bool(report["ok"]):
        return 1
    return 0


def register_parser(
    subparsers: argparse._SubParsersAction[argparse.ArgumentParser],
) -> argparse.ArgumentParser:
    """Register the health command parser."""
    parser = subparsers.add_parser(
        "health",
        help="scan KiCad project assets and model references",
        description=(
            "Scan a KiCad project for local assets, embedded model references, "
            "external STEP/STP references, and missing model payloads."
        ),
    )
    parser.add_argument(
        "file",
        nargs="?",
        help="KiCad .kicad_pro project; optional when one .kicad_pro is in CWD",
    )
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        help="output directory (default: ./output/health)",
    )
    parser.add_argument(
        "--fail-on-issues",
        action="store_true",
        help="return a nonzero exit code when diagnostics or missing models are found",
    )
    parser.add_argument(
        "--require-embedded",
        action="store_true",
        help="treat resolved external 3D models as issues (enforce embedded portability)",
    )
    parser.add_argument(
        "--show-exempt",
        action="store_true",
        help="list expected model-less footprints (test points, fiducials, mounting holes, DNP)",
    )
    parser.add_argument(
        "--show-all",
        action="store_true",
        help="show every table row instead of truncating after 15 rows",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="also print the machine-readable JSON report to stdout",
    )
    from kicad_cruncher.kicad_cruncher_live_ipc import add_live_arguments

    add_live_arguments(parser, live_help="Audit the open KiCad PCB snapshot over IPC")
    parser.add_argument(
        "--no-color",
        action="store_true",
        default=False,
        help="disable ANSI colors and animated spinners",
    )
    parser.set_defaults(handler=cmd_health)
    return parser
