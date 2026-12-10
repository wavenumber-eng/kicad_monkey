"""Fill-missing-only virtual parameter stamping for KiCad PCB footprints and schematic symbols."""

from __future__ import annotations

from collections.abc import Mapping
from pathlib import Path
from uuid import uuid4

from kicad_monkey import KiCadPcb, parse_sexp
from kicad_monkey.kicad_base import find_all_elements, find_element, get_value
from kicad_monkey.kicad_pcb_footprint import Property as PcbProperty
from kicad_monkey.kicad_sexpr import QuotedString, SexpWriter

from kicad_cruncher.kicad_cruncher_live_ipc import atomic_replace, check_kicad_lock_files

_STANDARD_PCB_PROPS = frozenset({"Reference", "Value", "Footprint", "Datasheet", "Description"})


def _footprint_ref_from_sexp(fp_node: list) -> str:
    for child in fp_node[1:]:
        if (
            isinstance(child, list)
            and len(child) >= 3
            and child[0] == "property"
            and str(child[1]) == "Reference"
        ):
            return str(child[2]).strip()
    for child in fp_node[1:]:
        if (
            isinstance(child, list)
            and len(child) >= 3
            and child[0] == "fp_text"
            and str(child[1]) == "reference"
        ):
            return str(child[2]).strip()
    return ""


def _preferred_property_angle(fp_node: list) -> int | float:
    """Pick a KiCad-native angle from existing properties on ``fp_node`` (default 0)."""
    fallback_rot: int | float | None = None
    for child in fp_node[1:]:
        if not (isinstance(child, list) and len(child) >= 3 and child[0] == "property"):
            continue
        name = str(child[1])
        at_elem = find_element(child, "at")
        if not (isinstance(at_elem, list) and len(at_elem) >= 4):
            continue
        rot = at_elem[3]
        if not isinstance(rot, (int, float)):
            continue
        if name not in _STANDARD_PCB_PROPS:
            return rot
        if name in {"Datasheet", "Description"} and fallback_rot is None:
            fallback_rot = rot
    return fallback_rot if fallback_rot is not None else 0


def _property_insert_index(fp_node: list) -> int:
    last_prop_idx = -1
    header_idx = 0
    for idx, child in enumerate(fp_node[1:], start=1):
        if isinstance(child, list) and child:
            tag = str(child[0])
            if tag == "property":
                last_prop_idx = idx
            elif tag in {"layer", "uuid", "at", "descr", "tags"}:
                header_idx = idx
    return (last_prop_idx + 1) if last_prop_idx >= 0 else (header_idx + 1)


def _hide_property_node_in_place(prop_node: list) -> bool:
    """Mark a raw ``(property ...)`` S-expr node hidden in KiCad 10's native format."""
    for child in prop_node[3:]:
        if child == "hide":
            return False
        if isinstance(child, list) and child:
            if child[0] == "hide":
                if len(child) >= 2 and str(child[1]).lower() == "no":
                    child[1] = "yes"
                    return True
                return False
            if child[0] == "effects":
                for sub in child[1:]:
                    if sub == "hide":
                        return False
                    if isinstance(sub, list) and sub and sub[0] == "hide":
                        if len(sub) >= 2 and str(sub[1]).lower() == "no":
                            sub[1] = "yes"
                            return True
                        return False
    insert_at = len(prop_node)
    for idx, child in enumerate(prop_node[3:], start=3):
        if isinstance(child, list) and child and child[0] == "layer":
            insert_at = idx + 1
            break
    prop_node.insert(insert_at, ["hide", "yes"])
    return True


def clean_pcb_sexp_in_place(
    source: str,
    operations: list[dict[str, object]],
) -> tuple[str, dict[str, int], dict[str, set[str]]]:
    """Apply ``pcb_clean_operations_on_board`` operations directly to a raw ``.kicad_pcb`` S-expr.

    Preserves 100% of untouched footprints, ``render_cache`` blocks, pads, tracks,
    vias, zones, and float literals verbatim so KiCad's live reload verification
    never trips on ``KiCadPcb.to_string()`` reformatting.

    Returns ``(cleaned_source, counts, hidden_fields_by_fp_uuid)``.
    """
    counts = {
        "layer_user_names_reset": 0,
        "footprint_graphics": 0,
        "board_graphics": 0,
        "generated_items": 0,
        "reference_fields_hidden": 0,
        "value_fields_hidden": 0,
    }
    if not operations:
        return source, counts, {}

    fp_removals: dict[str, set[str]] = {}
    board_removals: set[str] = set()
    fp_hide_refs: dict[str, set[str]] = {}
    fp_hide_vals: dict[str, set[str]] = {}
    reset_layers: set[str] = set()

    for op in operations:
        kind = str(op.get("op", ""))
        uid = str(op.get("item_uuid", "") or "")
        fp_uid = str(op.get("footprint_uuid", "") or "")
        if kind == "remove_footprint_item" and uid and fp_uid:
            fp_removals.setdefault(fp_uid, set()).add(uid)
        elif kind == "remove_board_item" and uid:
            board_removals.add(uid)
        elif kind == "hide_footprint_reference_field" and fp_uid:
            fp_hide_refs.setdefault(fp_uid, set()).add(uid)
        elif kind == "hide_footprint_value_field" and fp_uid:
            fp_hide_vals.setdefault(fp_uid, set()).add(uid)
        elif kind == "reset_user_layer_name":
            layer_name = str(op.get("layer", "") or "")
            if layer_name:
                reset_layers.add(layer_name)

    root = parse_sexp(source)
    hidden_fields_by_fp_uuid: dict[str, set[str]] = {}
    mutated = False

    if reset_layers:
        layers_elem = find_element(root, "layers")
        if layers_elem is not None:
            for entry in layers_elem[1:]:
                if (
                    isinstance(entry, list)
                    and len(entry) > 3
                    and str(entry[1]) in reset_layers
                    and str(entry[3]) != "hide"
                ):
                    del entry[3]
                    counts["layer_user_names_reset"] += 1
                    mutated = True

    if board_removals:
        new_root: list[object] = [root[0]]
        for node in root[1:]:
            if isinstance(node, list) and node:
                uid_val = get_value(node, "uuid")
                if uid_val is not None and str(uid_val) in board_removals:
                    counts["board_graphics"] += 1
                    mutated = True
                    continue
            new_root.append(node)
        root[:] = new_root
        # Also remove board-level Virtual_* groups whose members were all removed.
        cleaned_root: list[object] = [root[0]]
        for node in root[1:]:
            if (
                isinstance(node, list)
                and len(node) >= 2
                and node[0] == "group"
                and str(node[1]).startswith("Virtual_")
            ):
                members = find_element(node, "members")
                if (
                    members
                    and len(members) > 1
                    and all(str(m) in board_removals for m in members[1:])
                ):
                    mutated = True
                    continue
            cleaned_root.append(node)
        root[:] = cleaned_root

    for fp_node in find_all_elements(root, "footprint"):
        fp_uid = str(get_value(fp_node, "uuid") or "")
        if not fp_uid:
            continue
        rem_ids = fp_removals.get(fp_uid)
        if rem_ids:
            new_fp: list[object] = [fp_node[0]]
            for child in fp_node[1:]:
                if isinstance(child, list) and child:
                    uid_val = get_value(child, "uuid")
                    if uid_val is not None and str(uid_val) in rem_ids:
                        counts["footprint_graphics"] += 1
                        mutated = True
                        continue
                new_fp.append(child)
            # Prune emptied footprint Virtual_* groups.
            pruned_fp: list[object] = [new_fp[0]]
            for child in new_fp[1:]:
                if (
                    isinstance(child, list)
                    and len(child) >= 2
                    and child[0] == "group"
                    and str(child[1]).startswith("Virtual_")
                ):
                    members = find_element(child, "members")
                    if members and len(members) > 1 and all(str(m) in rem_ids for m in members[1:]):
                        mutated = True
                        continue
                pruned_fp.append(child)
            fp_node[:] = pruned_fp

        hide_refs = fp_hide_refs.get(fp_uid)
        hide_vals = fp_hide_vals.get(fp_uid)
        if hide_refs or hide_vals:
            for child in fp_node[1:]:
                if not (isinstance(child, list) and len(child) >= 3):
                    continue
                if child[0] == "property":
                    pname = str(child[1])
                    if (
                        pname == "Reference"
                        and hide_refs is not None
                        and _hide_property_node_in_place(child)
                    ):
                        counts["reference_fields_hidden"] += 1
                        hidden_fields_by_fp_uuid.setdefault(fp_uid, set()).add("Reference")
                        mutated = True
                    elif (
                        pname == "Value"
                        and hide_vals is not None
                        and _hide_property_node_in_place(child)
                    ):
                        counts["value_fields_hidden"] += 1
                        hidden_fields_by_fp_uuid.setdefault(fp_uid, set()).add("Value")
                        mutated = True
                elif child[0] == "fp_text":
                    tkind = str(child[1])
                    if (
                        tkind == "reference"
                        and hide_refs is not None
                        and _hide_property_node_in_place(child)
                    ):
                        counts["reference_fields_hidden"] += 1
                        mutated = True
                    elif (
                        tkind == "value"
                        and hide_vals is not None
                        and _hide_property_node_in_place(child)
                    ):
                        counts["value_fields_hidden"] += 1
                        mutated = True

    if not mutated:
        return source, counts, {}
    return SexpWriter().write(root), counts, hidden_fields_by_fp_uuid


def stamp_virtual_params_to_sexp(
    source: str,
    detected_by_ref: Mapping[str, Mapping[str, str]],
) -> tuple[str, dict[str, int], dict[str, dict[str, str]]]:
    """Stamp missing virtual-layer properties directly into a raw ``.kicad_pcb`` S-expression.

    Unlike ``KiCadPcb.to_string()``, this preserves 100% of untouched footprints,
    ``render_cache`` blocks, float literals, tracks, vias, and zones verbatim so
    KiCad's live reload verification sees zero unintended board mutations.

    Returns ``(updated_source, counts, stamped_by_fp_uuid)``.
    """
    empty_counts = {"footprints_updated": 0, "properties_added": 0}
    if not detected_by_ref:
        return source, empty_counts, {}

    lookup = {ref.strip().upper(): params for ref, params in detected_by_ref.items() if ref.strip()}
    if not lookup:
        return source, empty_counts, {}

    root = parse_sexp(source)
    footprints_updated = 0
    properties_added = 0
    stamped_by_fp_uuid: dict[str, dict[str, str]] = {}

    for fp_node in find_all_elements(root, "footprint"):
        ref = _footprint_ref_from_sexp(fp_node)
        wanted = lookup.get(ref.upper())
        if not wanted:
            continue

        existing_keys: set[str] = set()
        for child in fp_node[1:]:
            if isinstance(child, list) and len(child) >= 2 and child[0] == "property":
                existing_keys.add(str(child[1]).strip().casefold())

        fp_layer = str(get_value(fp_node, "layer") or "F.Cu")
        fp_fab_layer = "B.Fab" if fp_layer == "B.Cu" else "F.Fab"
        prop_rot = _preferred_property_angle(fp_node)
        fp_uuid = str(get_value(fp_node, "uuid") or "")

        new_nodes: list[list[object]] = []
        added_here: dict[str, str] = {}
        for key, value in wanted.items():
            if not value or key.strip().casefold() in existing_keys:
                continue
            effects: list[object] = ["effects", ["font", ["size", 1, 1], ["thickness", 0.15]]]
            if fp_fab_layer == "B.Fab":
                effects.append(["justify", "mirror"])
            new_nodes.append(
                [
                    "property",
                    QuotedString(key),
                    QuotedString(value),
                    ["at", 0, 0, prop_rot],
                    ["unlocked", "yes"],
                    ["layer", QuotedString(fp_fab_layer)],
                    ["hide", "yes"],
                    ["uuid", QuotedString(str(uuid4()))],
                    effects,
                ]
            )
            existing_keys.add(key.strip().casefold())
            added_here[key] = value

        if new_nodes:
            insert_at = _property_insert_index(fp_node)
            fp_node[insert_at:insert_at] = new_nodes
            footprints_updated += 1
            properties_added += len(new_nodes)
            if fp_uuid:
                stamped_by_fp_uuid[fp_uuid] = added_here

    if properties_added == 0:
        return source, empty_counts, {}

    return (
        SexpWriter().write(root),
        {
            "footprints_updated": footprints_updated,
            "properties_added": properties_added,
        },
        stamped_by_fp_uuid,
    )


def stamp_virtual_params_to_pcb(
    pcb: KiCadPcb,
    detected_by_ref: Mapping[str, Mapping[str, str]],
) -> dict[str, int]:
    """Add missing detected virtual-layer properties to placed footprints on ``pcb``.

    Never overwrites existing properties (case-insensitive key match). Newly
    added properties are marked ``hide=True`` on the footprint's Fab layer.
    """
    if not detected_by_ref:
        return {"footprints_updated": 0, "properties_added": 0}

    lookup = {ref.strip().upper(): params for ref, params in detected_by_ref.items() if ref.strip()}
    footprints_updated = 0
    properties_added = 0

    for fp in pcb.footprints:
        ref = str(fp.get_property_value("Reference", "") or "").strip()
        wanted = lookup.get(ref.upper())
        if not wanted:
            continue
        existing_keys = {str(p.name).strip().casefold() for p in (fp.properties or ())}
        fp_layer = "B.Fab" if str(getattr(fp, "layer", "") or "") == "B.Cu" else "F.Fab"
        added_here = 0
        for key, value in wanted.items():
            if not value or key.strip().casefold() in existing_keys:
                continue
            fp.properties.append(PcbProperty(name=key, value=value, layer=fp_layer, hide=True))
            existing_keys.add(key.strip().casefold())
            added_here += 1
        if added_here:
            footprints_updated += 1
            properties_added += added_here

    return {
        "footprints_updated": footprints_updated,
        "properties_added": properties_added,
    }


def _symbol_ref_and_at(sym_node: list) -> tuple[str, int | float, int | float]:
    ref = ""
    sym_x: int | float = 0
    sym_y: int | float = 0
    for child in sym_node[1:]:
        if not (isinstance(child, list) and child):
            continue
        if child[0] == "at" and len(child) >= 3:
            if isinstance(child[1], (int, float)):
                sym_x = child[1]
            if isinstance(child[2], (int, float)):
                sym_y = child[2]
        elif child[0] == "property" and len(child) >= 3 and str(child[1]) == "Reference":
            ref = str(child[2]).strip()
    return ref, sym_x, sym_y


def _stamp_virtual_params_to_sch_sexp(
    source: str,
    lookup: Mapping[str, Mapping[str, str]],
) -> tuple[str, int, int]:
    """Patch top-level schematic ``(symbol ...)`` nodes in-place without reordering the sheet."""
    root = parse_sexp(source)
    raw_version = get_value(root, "version")
    try:
        version_num = int(raw_version) if raw_version is not None else 0
    except (TypeError, ValueError):
        version_num = 0
    is_kicad_10 = version_num >= 20250101

    symbols_updated = 0
    properties_added = 0

    for node in root[1:]:
        if not (isinstance(node, list) and node and node[0] == "symbol"):
            continue
        ref, sym_x, sym_y = _symbol_ref_and_at(node)
        wanted = lookup.get(ref.upper())
        if not wanted:
            continue

        existing_keys: set[str] = set()
        last_prop_idx = -1
        for idx, child in enumerate(node[1:], start=1):
            if isinstance(child, list) and len(child) >= 2 and child[0] == "property":
                existing_keys.add(str(child[1]).strip().casefold())
                last_prop_idx = idx

        new_nodes: list[list[object]] = []
        for key, value in wanted.items():
            if not value or key.strip().casefold() in existing_keys:
                continue
            if is_kicad_10:
                new_nodes.append(
                    [
                        "property",
                        QuotedString(key),
                        QuotedString(value),
                        ["at", sym_x, sym_y, 0],
                        ["hide", "yes"],
                        ["show_name", "no"],
                        ["do_not_autoplace", "no"],
                        ["effects", ["font", ["size", 1.27, 1.27]]],
                    ]
                )
            else:
                new_nodes.append(
                    [
                        "property",
                        QuotedString(key),
                        QuotedString(value),
                        ["at", sym_x, sym_y, 0],
                        ["effects", ["font", ["size", 1.27, 1.27]], ["hide", "yes"]],
                    ]
                )
            existing_keys.add(key.strip().casefold())

        if new_nodes:
            insert_at = (last_prop_idx + 1) if last_prop_idx >= 0 else len(node)
            node[insert_at:insert_at] = new_nodes
            symbols_updated += 1
            properties_added += len(new_nodes)

    if properties_added == 0:
        return source, 0, 0
    return SexpWriter().write(root), symbols_updated, properties_added


def stamp_virtual_params_to_project_schematics(
    board_path: Path,
    detected_by_ref: Mapping[str, Mapping[str, str]],
    *,
    dry_run: bool = False,
) -> dict[str, object]:
    """Stamp missing detected virtual-layer properties onto matching sibling ``.kicad_sch`` symbols.

    Patches the raw S-expression tree in-place so KiCad 8/9/10 formatting,
    ``lib_symbols``, and element ordering remain verbatim. Skips any schematic
    sheet with an active KiCad lock file so unsaved Eeschema edits are never clobbered.
    """
    if not detected_by_ref:
        return {
            "sheets_updated": [],
            "symbols_updated": 0,
            "properties_added": 0,
            "locked_sheets": [],
        }

    lookup = {ref.strip().upper(): params for ref, params in detected_by_ref.items() if ref.strip()}
    sheets = sorted(board_path.parent.glob("*.kicad_sch"))
    sheets_updated: list[str] = []
    locked_sheets: list[str] = []
    symbols_updated = 0
    properties_added = 0

    for sch_path in sheets:
        if not dry_run:
            try:
                check_kicad_lock_files(sch_path)
            except RuntimeError:
                locked_sheets.append(sch_path.name)
                continue
        source = sch_path.read_text(encoding="utf-8")
        updated_source, sheet_syms, sheet_added = _stamp_virtual_params_to_sch_sexp(source, lookup)
        if sheet_added:
            sheets_updated.append(sch_path.name)
            symbols_updated += sheet_syms
            properties_added += sheet_added
            if not dry_run:
                atomic_replace(sch_path, updated_source.encode("utf-8"))

    return {
        "sheets_updated": sheets_updated,
        "symbols_updated": symbols_updated,
        "properties_added": properties_added,
        "locked_sheets": locked_sheets,
    }
