"""PCB review artifacts (``pnp.csv``, ``board_summary.json``, ``routing_context.json``).

Mirrors Altium Cruncher D0's PCB summary, PnP CSV, and routing-context payloads
using pure-Python ``kicad_monkey`` PCB and project models.
"""

from __future__ import annotations

import csv
import io
import math
from collections import Counter, defaultdict
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import TYPE_CHECKING, Any

from ._design_review_summary import designator_sort_key

if TYPE_CHECKING:
    from kicad_monkey import KiCadDesign, KiCadPcb

PCB_BOARD_SUMMARY_SCHEMA = "kicad_cruncher.pcb_board_summary.a0"
PCB_ROUTING_CONTEXT_SCHEMA = "kicad_cruncher.pcb_routing_context.a0"

PNP_COLUMNS: tuple[str, ...] = (
    "Designator",
    "Comment",
    "Layer",
    "Footprint",
    "Center-X(mm)",
    "Center-Y(mm)",
    "Rotation",
    "Fitted",
    "Mount",
    "Height(mm)",
    "Description",
)

_DIFF_PAIR_SUFFIXES: tuple[tuple[str, str], ...] = (
    ("_P", "_N"),
    ("_DP", "_DN"),
    ("_POS", "_NEG"),
    ("+", "-"),
)


def _round4(value: float) -> float:
    return round(float(value), 4)


def _mm_to_mil(value_mm: float | None) -> float | None:
    if value_mm is None:
        return None
    return round(float(value_mm) / 0.0254, 2)


def _aux_axis_origin_mm(pcb: KiCadPcb) -> tuple[float, float]:
    from kicad_monkey import find_element

    setup = getattr(pcb, "setup_sexp", None)
    if setup:
        elem = find_element(setup, "aux_axis_origin")
        if elem and len(elem) >= 3:
            try:
                return float(elem[1]), float(elem[2])
            except (TypeError, ValueError):
                pass
    return 0.0, 0.0


def _footprint_prop(fp: Any, name: str) -> str:
    for prop in getattr(fp, "properties", ()) or ():
        if str(getattr(prop, "name", "") or "").casefold() == name.casefold():
            val = str(getattr(prop, "value", "") or "").strip()
            if val:
                return val
    return ""


def _footprint_reference(fp: Any) -> str:
    ref = _footprint_prop(fp, "Reference")
    if ref:
        return ref
    for txt in getattr(fp, "fp_texts", ()) or ():
        if str(getattr(txt, "text_type", "") or "").casefold() == "reference":
            val = str(getattr(txt, "text", "") or "").strip()
            if val:
                return val
    return ""


def _footprint_value(fp: Any) -> str:
    val = _footprint_prop(fp, "Value")
    if val:
        return val
    for txt in getattr(fp, "fp_texts", ()) or ():
        if str(getattr(txt, "text_type", "") or "").casefold() == "value":
            t = str(getattr(txt, "text", "") or "").strip()
            if t:
                return t
    return ""


def _footprint_side(fp: Any) -> str:
    layer = str(getattr(fp, "layer", "") or "").strip()
    if layer.startswith("B."):
        return "Bottom"
    return "Top"


def _footprint_mount(fp: Any) -> str:
    attr = str(getattr(fp, "attr", "") or "").lower()
    if "smd" in attr:
        return "smd"
    if "through_hole" in attr:
        return "through_hole"
    pads = getattr(fp, "pads", ()) or ()
    has_tht = any(str(getattr(p, "pad_type", "") or "").lower() == "thru_hole" for p in pads)
    has_smd = any(str(getattr(p, "pad_type", "") or "").lower() == "smd" for p in pads)
    if has_tht:
        return "through_hole"
    if has_smd:
        return "smd"
    return "other"


def _footprint_is_board_only(fp: Any) -> bool:
    attr = str(getattr(fp, "attr", "") or "").lower()
    return "board_only" in attr or "exclude_from_pos_files" in attr


def _footprint_fitted(fp: Any, fitted_by_ref: Mapping[str, bool]) -> bool:
    ref = _footprint_reference(fp)
    if ref and ref in fitted_by_ref:
        return bool(fitted_by_ref[ref])
    attr = str(getattr(fp, "attr", "") or "").lower()
    return "dnp" not in attr


def _extract_placements(
    pcb: KiCadPcb,
    *,
    schematic_components: Sequence[Mapping[str, Any]] = (),
) -> list[dict[str, Any]]:
    fitted_by_ref = {
        str(c["designator"]): bool(c.get("fitted", True))
        for c in schematic_components
        if c.get("designator")
    }
    desc_by_ref = {
        str(c["designator"]): str(c.get("description") or "")
        for c in schematic_components
        if c.get("designator")
    }
    ox, oy = _aux_axis_origin_mm(pcb)
    rows: list[dict[str, Any]] = []
    for fp in getattr(pcb, "footprints", ()) or ():
        ref = _footprint_reference(fp)
        if not ref or ref.startswith("#"):
            continue
        if _footprint_is_board_only(fp):
            continue
        at_x = float(getattr(fp, "at_x", 0.0) or 0.0)
        at_y = float(getattr(fp, "at_y", 0.0) or 0.0)
        rot = float(getattr(fp, "at_angle", 0.0) or 0.0) % 360.0
        # KiCad PCB Y is positive-down; convert to shared positive-up frame relative to aux origin.
        cx = at_x - ox
        cy = oy - at_y
        description = (
            _footprint_prop(fp, "Description")
            or str(getattr(fp, "descr", "") or "").strip()
            or desc_by_ref.get(ref, "")
        )
        rows.append(
            {
                "designator": ref,
                "comment": _footprint_value(fp),
                "layer": _footprint_side(fp),
                "footprint": str(
                    getattr(fp, "library_link", None)
                    or getattr(fp, "footprint_lib", None)
                    or getattr(fp, "lib_id", None)
                    or getattr(fp, "name", None)
                    or ""
                ).strip(),
                "center_x": cx,
                "center_y": cy,
                "rotation": rot,
                "fitted": _footprint_fitted(fp, fitted_by_ref),
                "mount": _footprint_mount(fp),
                "height_mm": None,
                "description": description,
            }
        )
    rows.sort(key=lambda r: designator_sort_key(r["designator"]))
    return rows


def encode_pnp_csv(
    pcb: KiCadPcb,
    *,
    schematic_components: Sequence[Mapping[str, Any]] = (),
) -> bytes:
    """Encode variant-resolved PnP CSV matching ``acr dr`` D0 columns."""
    placements = _extract_placements(pcb, schematic_components=schematic_components)
    buf = io.StringIO()
    writer = csv.writer(buf, lineterminator="\n")
    writer.writerow(PNP_COLUMNS)
    for row in placements:
        height = row["height_mm"]
        writer.writerow(
            [
                row["designator"],
                row["comment"],
                row["layer"],
                row["footprint"],
                f"{row['center_x']:.4f}",
                f"{row['center_y']:.4f}",
                f"{row['rotation']:.2f}",
                "Yes" if row["fitted"] else "No",
                row["mount"],
                f"{height:.3f}" if height is not None else "",
                row["description"],
            ]
        )
    return buf.getvalue().encode("utf-8")


def _geometry_summary(pcb: KiCadPcb) -> dict[str, Any]:
    ox, oy = _aux_axis_origin_mm(pcb)
    geometry: dict[str, Any] = {
        "origin_mm": [_round4(ox), _round4(oy)],
        "width_mm": None,
        "height_mm": None,
        "area_mm2": None,
        "outline_bbox_board_mm": None,
        "cutout_count": 0,
    }
    try:
        from .kicad_cruncher_pcb_svg_compositor import (
            _classify_edge_cut_regions,
            _interior_board_regions,
            _outer_board_region,
        )

        regions = _classify_edge_cut_regions(pcb)
        outer = _outer_board_region(regions)
        interiors = _interior_board_regions(regions)
        if outer is not None and not outer.is_empty:
            min_x, min_y, max_x, max_y = outer.bounds
            area = float(outer.area) - sum(float(r.area) for r in interiors if not r.is_empty)
            geometry.update(
                {
                    "width_mm": _round4(max_x - min_x),
                    "height_mm": _round4(max_y - min_y),
                    "area_mm2": round(max(0.0, area), 2),
                    "outline_bbox_board_mm": [
                        _round4(min_x - ox),
                        _round4(oy - max_y),
                        _round4(max_x - ox),
                        _round4(oy - min_y),
                    ],
                    "cutout_count": len(interiors),
                }
            )
            return geometry
    except Exception:  # noqa: BLE001
        pass

    try:
        from kicad_monkey.kicad_pcb_bounds import board_outline_bounding_box

        bbox = board_outline_bounding_box(pcb)
        if (
            bbox is not None
            and getattr(bbox, "is_valid", True)
            and all(math.isfinite(v) for v in (bbox.min_x, bbox.min_y, bbox.max_x, bbox.max_y))
            and bbox.max_x >= bbox.min_x
            and bbox.max_y >= bbox.min_y
        ):
            w = bbox.max_x - bbox.min_x
            h = bbox.max_y - bbox.min_y
            geometry.update(
                {
                    "width_mm": _round4(w),
                    "height_mm": _round4(h),
                    "area_mm2": round(max(0.0, w * h), 2),
                    "outline_bbox_board_mm": [
                        _round4(bbox.min_x - ox),
                        _round4(oy - bbox.max_y),
                        _round4(bbox.max_x - ox),
                        _round4(oy - bbox.min_y),
                    ],
                    "cutout_count": 0,
                }
            )
    except Exception:  # noqa: BLE001
        pass
    return geometry


def _stackup_kind(type_name: str) -> str:
    low = type_name.strip().lower()
    if low == "copper":
        return "copper"
    if low in {"core", "prepreg"}:
        return "dielectric"
    if "mask" in low:
        return "soldermask"
    if "silk" in low:
        return "silkscreen"
    if "paste" in low:
        return "solderpaste"
    return low or "other"


def _stackup_summary(pcb: KiCadPcb) -> dict[str, Any]:
    stackup = getattr(pcb, "stackup", None)
    copper_layers = [
        str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "")
        for layer in (getattr(pcb, "layers", ()) or ())
        if str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "").endswith(
            ".Cu"
        )
    ]
    if stackup is None or not getattr(stackup, "layers", None):
        thickness = getattr(pcb, "thickness", None)
        t_mm = _round4(float(thickness)) if isinstance(thickness, (int, float)) else None
        return {
            "total_thickness_mm": t_mm,
            "total_thickness_mil": _mm_to_mil(t_mm),
            "copper_layer_count": len(copper_layers),
            "copper_finish": None,
            "layers": [],
        }

    rows_out: list[dict[str, Any]] = []
    copper_count = 0
    total_mm = 0.0
    for layer in stackup.layers:
        kind = _stackup_kind(str(getattr(layer, "type_name", "") or ""))
        if kind == "copper":
            copper_count += 1
        thick = float(getattr(layer, "thickness", 0.0) or 0.0)
        if kind in {"copper", "dielectric"}:
            total_mm += thick
        entry: dict[str, Any] = {
            "name": str(getattr(layer, "name", "") or ""),
            "layer_key": str(getattr(layer, "name", "") or ""),
            "kind": kind,
            "thickness_mm": _round4(thick) if thick > 0 else None,
            "thickness_mil": _mm_to_mil(thick) if thick > 0 else None,
        }
        material = getattr(layer, "material", None)
        if isinstance(material, str) and material.strip():
            entry["material"] = material.strip()
        if kind == "dielectric":
            entry["dielectric_type"] = str(getattr(layer, "type_name", "") or "")
            eps = getattr(layer, "epsilon_r", None)
            if isinstance(eps, (int, float)):
                entry["dk"] = round(float(eps), 3)
            df = getattr(layer, "loss_tangent", None)
            if isinstance(df, (int, float)):
                entry["df"] = round(float(df), 5)
        color = getattr(layer, "color", None)
        if isinstance(color, str) and color.strip():
            entry["color"] = color.strip()
        rows_out.append(entry)

    board_thick = total_mm if total_mm > 0 else getattr(pcb, "thickness", None)
    t_mm = _round4(float(board_thick)) if isinstance(board_thick, (int, float)) else None
    return {
        "total_thickness_mm": t_mm,
        "total_thickness_mil": _mm_to_mil(t_mm),
        "copper_layer_count": copper_count or len(copper_layers),
        "copper_finish": getattr(stackup, "copper_finish", None),
        "layers": rows_out,
    }


def _drills_summary(pcb: KiCadPcb) -> dict[str, Any]:
    copper_layers = [
        str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "")
        for layer in (getattr(pcb, "layers", ()) or ())
        if str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "").endswith(
            ".Cu"
        )
    ]
    default_span = (
        f"{copper_layers[0]} - {copper_layers[-1]}"
        if len(copper_layers) >= 2
        else "F.Cu - B.Cu"
    )

    plated_count = 0
    npth_count = 0
    slot_count = 0
    total_holes = 0
    min_drill_mm: float | None = None
    grouped: Counter[tuple[float | None, str, bool, str, str]] = Counter()
    spans_seen: set[tuple[str, str, str]] = set()

    for fp in getattr(pcb, "footprints", ()) or ():
        for pad in getattr(fp, "pads", ()) or ():
            pad_type = str(getattr(pad, "pad_type", "") or "").lower()
            if hasattr(pad.pad_type, "value"):
                pad_type = str(pad.pad_type.value).lower()
            drill = getattr(pad, "drill", None)
            if drill is None or float(drill) <= 0.0:
                continue
            total_holes += 1
            is_plated = pad_type != "np_thru_hole"
            if is_plated:
                plated_count += 1
            else:
                npth_count += 1
            is_oval = bool(getattr(pad, "drill_oval", False))
            dw = getattr(pad, "drill_width", None)
            dh = getattr(pad, "drill_height", None)
            is_slot = is_oval and dw is not None and dh is not None and abs(float(dw) - float(dh)) > 1e-6
            form = "slot" if is_slot else "round"
            if is_slot:
                slot_count += 1
            diam_mm = _round4(min(float(dw), float(dh)) if is_slot and dw and dh else float(drill))
            if diam_mm > 0 and (min_drill_mm is None or diam_mm < min_drill_mm):
                min_drill_mm = diam_mm
            role = "pad_pth" if is_plated else "pad_npth"
            spans_seen.add(("through", copper_layers[0] if copper_layers else "F.Cu", copper_layers[-1] if copper_layers else "B.Cu"))
            grouped[(diam_mm, form, is_plated, role, default_span)] += 1

    for via in getattr(pcb, "vias", ()) or ():
        drill = float(getattr(via, "drill", 0.0) or 0.0)
        if drill <= 0.0:
            continue
        total_holes += 1
        plated_count += 1
        diam_mm = _round4(drill)
        if min_drill_mm is None or diam_mm < min_drill_mm:
            min_drill_mm = diam_mm
        via_layers = list(getattr(via, "layers", ()) or ())
        start_l = via_layers[0] if via_layers else "F.Cu"
        end_l = via_layers[-1] if len(via_layers) >= 2 else "B.Cu"
        span = f"{start_l} - {end_l}"
        vtype = str(getattr(via, "via_type", None) or "through")
        spans_seen.add((vtype, start_l, end_l))
        grouped[(diam_mm, "round", True, f"via_{vtype}", span)] += 1

    drill_pairs = [
        {
            "kind": kind,
            "span_keys": [start_l, end_l],
            "span_names": [start_l, end_l],
        }
        for kind, start_l, end_l in sorted(spans_seen)
    ]
    tools_out = [
        {
            "diameter_mm": diam_mm,
            "diameter_mil": _mm_to_mil(diam_mm),
            "form": form,
            "plated": plated,
            "role": role,
            "span": span,
            "count": count,
        }
        for (diam_mm, form, plated, role, span), count in sorted(
            grouped.items(),
            key=lambda kv: (kv[0][0] or 0.0, kv[0][1], not kv[0][2], kv[0][3], kv[0][4]),
        )
    ]
    return {
        "total_holes": total_holes,
        "plated_count": plated_count,
        "npth_count": npth_count,
        "slot_count": slot_count,
        "min_drill_mm": min_drill_mm,
        "min_drill_mil": _mm_to_mil(min_drill_mm),
        "drill_pairs": drill_pairs,
        "tools": tools_out,
    }


def _copper_and_zones_summary(pcb: KiCadPcb) -> list[dict[str, Any]]:
    net_by_num = {
        int(getattr(n, "ordinal", getattr(n, "number", 0))): str(n.name or "").strip()
        for n in (getattr(pcb, "nets", ()) or ())
    }
    copper_names = [
        str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "")
        for layer in (getattr(pcb, "layers", ()) or ())
        if str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "").endswith(
            ".Cu"
        )
    ]
    zones_by_layer: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for zone in getattr(pcb, "zones", ()) or ():
        z_layers = list(getattr(zone, "layers", ()) or ())
        expanded = copper_names if any(tok in {"*.Cu", "F&B.Cu"} for tok in z_layers) else z_layers
        net_ref = getattr(zone, "net", None)
        net_name = ""
        if net_ref is not None:
            net_name = str(getattr(net_ref, "name", "") or "").strip()
            if not net_name:
                num = getattr(net_ref, "ordinal", getattr(net_ref, "number", None))
                if isinstance(num, int):
                    net_name = net_by_num.get(num, "")
        entry = {
            "name": str(getattr(zone, "name", "") or "").strip() or None,
            "net": net_name or None,
            "keepout": getattr(zone, "keepout", None) is not None,
            "priority": int(getattr(zone, "priority", 0) or 0),
        }
        for layer_name in expanded:
            if layer_name in copper_names:
                zones_by_layer[layer_name].append(entry)

    out: list[dict[str, Any]] = []
    for idx, layer_name in enumerate(copper_names):
        side = "top" if layer_name == "F.Cu" else ("bottom" if layer_name == "B.Cu" else "internal")
        row: dict[str, Any] = {
            "layer_key": layer_name,
            "name": layer_name,
            "copper_index": idx,
            "side": side,
        }
        if zones_by_layer.get(layer_name):
            row["zones"] = zones_by_layer[layer_name]
        out.append(row)
    return out


def build_board_summary(
    *,
    pcb: KiCadPcb,
    document_path: Path,
    schematic_components: Sequence[Mapping[str, Any]] = (),
    schematic_nets: Mapping[str, Any] | None = None,
) -> dict[str, Any]:
    """Build compact ``board_summary.json`` aligned with ``acr dr`` D0."""
    placements = _extract_placements(pcb, schematic_components=schematic_components)
    top_count = sum(1 for c in placements if c["layer"] == "Top")
    bottom_count = sum(1 for c in placements if c["layer"] == "Bottom")
    fitted_count = sum(1 for c in placements if c["fitted"])
    dnp_count = len(placements) - fitted_count
    smd_count = sum(1 for c in placements if c["mount"] == "smd")
    th_count = sum(1 for c in placements if c["mount"] == "through_hole")
    other_count = len(placements) - smd_count - th_count

    pcb_designators = {c["designator"] for c in placements if c["designator"]}
    sch_designators = {
        str(c.get("designator") or "").strip()
        for c in schematic_components
        if str(c.get("designator") or "").strip()
    }
    pcb_nets = {
        str(getattr(n, "name", "") or "").strip()
        for n in (getattr(pcb, "nets", ()) or ())
        if str(getattr(n, "name", "") or "").strip()
    }
    sch_nets = {str(k).strip() for k in (schematic_nets or ()) if str(k).strip()}

    return {
        "schema": PCB_BOARD_SUMMARY_SCHEMA,
        "board": document_path.stem,
        "source_file": document_path.name,
        "geometry": _geometry_summary(pcb),
        "stackup": _stackup_summary(pcb),
        "drills": _drills_summary(pcb),
        "copper_layers": _copper_and_zones_summary(pcb),
        "placements": {
            "total": len(placements),
            "top": top_count,
            "bottom": bottom_count,
            "fitted": fitted_count,
            "dnp": dnp_count,
            "smd": smd_count,
            "through_hole": th_count,
            "other": other_count,
        },
        "reconciliation": {
            "schematic_component_count": len(sch_designators),
            "pcb_component_count": len(pcb_designators),
            "schematic_only_designators": sorted(
                sch_designators - pcb_designators, key=designator_sort_key
            ),
            "pcb_only_designators": sorted(
                pcb_designators - sch_designators, key=designator_sort_key
            ),
            "schematic_net_count": len(sch_nets),
            "pcb_net_count": len(pcb_nets),
            "schematic_only_nets": sorted(sch_nets - pcb_nets),
            "pcb_only_nets": sorted(pcb_nets - sch_nets),
        },
    }


def _parse_kicad_dru_rules(pcb_path: Path) -> list[dict[str, Any]]:
    dru_path = pcb_path.with_suffix(".kicad_dru")
    if not dru_path.is_file():
        return []
    try:
        from kicad_monkey import parse_sexp

        text = dru_path.read_text(encoding="utf-8")
        sexp = parse_sexp(f"({text})")
    except Exception:  # noqa: BLE001
        return []
    rules: list[dict[str, Any]] = []
    for item in sexp:
        if isinstance(item, list) and len(item) >= 2 and item[0] == "rule":
            name = str(item[1]).strip('"')
            constraints: list[str] = []
            condition = ""
            severity = ""
            for child in item[2:]:
                if not isinstance(child, list) or not child:
                    continue
                head = str(child[0])
                if head == "condition" and len(child) >= 2:
                    condition = str(child[1]).strip('"')
                elif head == "severity" and len(child) >= 2:
                    severity = str(child[1]).strip('"')
                elif head == "constraint" and len(child) >= 2:
                    constraints.append(" ".join(str(tok) for tok in child[1:]))
            rules.append(
                {
                    "name": name,
                    "severity": severity or "error",
                    "condition": condition,
                    "constraints": constraints,
                }
            )
    return rules


def build_routing_context(
    *,
    design: KiCadDesign,
    pcb: KiCadPcb,
    document_path: Path,
) -> dict[str, Any]:
    """Build ``pcb/routing_context.json`` from ``.kicad_pro`` net classes, rules & ``.kicad_dru``."""
    project = getattr(design, "project", None)
    net_settings = getattr(project, "net_settings", None)
    net_classes_out: list[dict[str, Any]] = []
    patterns_out: list[dict[str, str]] = []
    memberships: dict[str, list[str]] = {}

    pcb_net_names = sorted(
        {
            str(getattr(n, "name", "") or "").strip()
            for n in (getattr(pcb, "nets", ()) or ())
            if str(getattr(n, "name", "") or "").strip()
        },
        key=str.casefold,
    )
    for net_name in pcb_net_names:
        memberships[net_name] = ["Default"]

    if net_settings is not None:
        for nc in getattr(net_settings, "classes", ()) or ():
            row: dict[str, Any] = {"name": str(nc.name)}
            for field_name, key in (
                ("track_width", "track_width_mm"),
                ("clearance", "clearance_mm"),
                ("via_diameter", "via_diameter_mm"),
                ("via_drill", "via_drill_mm"),
                ("microvia_diameter", "microvia_diameter_mm"),
                ("microvia_drill", "microvia_drill_mm"),
                ("diff_pair_width", "diff_pair_width_mm"),
                ("diff_pair_gap", "diff_pair_gap_mm"),
                ("diff_pair_via_gap", "diff_pair_via_gap_mm"),
                ("priority", "priority"),
            ):
                val = getattr(nc, field_name, None)
                if val is not None:
                    row[key] = val
            net_classes_out.append(row)

        for pat in getattr(net_settings, "netclass_patterns", ()) or ():
            if pat.pattern or pat.netclass_name:
                patterns_out.append(
                    {"pattern": str(pat.pattern), "netclass": str(pat.netclass_name)}
                )

        for net_name, classes in (getattr(net_settings, "netclass_assignments", {}) or {}).items():
            clean_classes = [str(c) for c in classes if str(c).strip()]
            if clean_classes:
                memberships[str(net_name)] = clean_classes

    # Inferred differential pairs on PCB nets.
    folded = {n.casefold(): n for n in pcb_net_names}
    diff_pairs: list[dict[str, str]] = []
    seen_bases: set[str] = set()
    for name in pcb_net_names:
        upper = name.upper()
        for pos_suf, neg_suf in _DIFF_PAIR_SUFFIXES:
            if upper.endswith(pos_suf) and len(name) > len(pos_suf):
                base = name[: -len(pos_suf)]
                mate = folded.get((base + neg_suf).casefold())
                if mate and base.casefold() not in seen_bases:
                    seen_bases.add(base.casefold())
                    diff_pairs.append({"base": base, "positive": name, "negative": mate})
                break

    board_settings_raw = {}
    if project is not None and isinstance(getattr(project, "raw", None), Mapping):
        board_raw = project.raw.get("board")
        if isinstance(board_raw, Mapping):
            ds = board_raw.get("design_settings")
            if isinstance(ds, Mapping):
                rules_block = ds.get("rules")
                if isinstance(rules_block, Mapping):
                    board_settings_raw = dict(rules_block)

    custom_rules = _parse_kicad_dru_rules(document_path)

    return {
        "schema": PCB_ROUTING_CONTEXT_SCHEMA,
        "source": document_path.name,
        "board": document_path.stem,
        "summary": {
            "net_count": len(memberships),
            "net_class_count": len(net_classes_out),
            "netclass_pattern_count": len(patterns_out),
            "differential_pair_count": len(diff_pairs),
            "custom_rule_count": len(custom_rules),
        },
        "net_classes": net_classes_out,
        "netclass_patterns": patterns_out,
        "net_memberships": dict(sorted(memberships.items(), key=lambda kv: kv[0].casefold())),
        "differential_pairs": diff_pairs,
        "design_settings": board_settings_raw,
        "custom_rules": custom_rules,
    }
