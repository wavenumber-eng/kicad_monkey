"""Explicit save-and-reload adapter for the footprint-owned vdoc plan."""

from __future__ import annotations

from collections import Counter
import os
from pathlib import Path
from shutil import copy2
import stat
from tempfile import NamedTemporaryFile, TemporaryDirectory, mkdtemp
import time
from typing import TYPE_CHECKING

from kicad_monkey import parse_sexp
from kicad_monkey.kicad_base import find_all_elements, find_element, get_value

from kicad_cruncher.kicad_cruncher_live_ipc import (
    LiveBoardSnapshot,
    SafeReloadTransaction,
    atomic_replace as _atomic_replace,
    sha256_text,
)
from kicad_cruncher.kicad_cruncher_vdoc_ipc import (
    LiveVdocPlan,
    _clear_layer_display_name,
    _layer_entries,
    _remove_footprint_vdoc,
    live_board_path,
    render_footprint_vdoc,
)

if TYPE_CHECKING:
    from kipy.board import Board


def _group_counts(source: str, plan: LiveVdocPlan) -> Counter[tuple[str | None, str]]:
    root = parse_sexp(source)
    entries = _layer_entries(root)
    for key, spec in plan.layer_specs.items():
        entry = entries.get(key)
        if entry is None:
            raise ValueError(f"KiCad did not enable expected layer {key}")
        if len(entry) <= 2 or str(entry[2]) != spec.layer_type.value:
            raise ValueError(
                f"KiCad did not load expected layer type {spec.layer_type.value!r} for {key}"
            )
        if key in plan.layer_names and entry[3:4] != [plan.layer_names[key]]:
            raise ValueError(f"KiCad did not load the expected display name for {key}")
    for key, name in plan.layer_names.items():
        if key in plan.layer_specs:
            continue
        if entries.get(key, [])[3:4] != [name]:
            raise ValueError(f"KiCad did not load the expected display name for {key}")
    chosen = {group.name: group.layer for group in plan.groups}
    counts: Counter[tuple[str | None, str]] = Counter()
    for container in (root, *find_all_elements(root, "footprint")):
        owner = str(get_value(container, "uuid")) if container is not root else None
        graphics = {
            str(get_value(node, "uuid")): str(get_value(node, "layer"))
            for node in container
            if isinstance(node, list) and node and str(node[0]).startswith(("fp_", "gr_"))
        }
        for group in find_all_elements(container, "group"):
            name = str(group[1])
            if name not in chosen:
                continue
            if (owner is None) != (name == "Virtual_CUTOUTS"):
                raise ValueError(f"Wrong owner for {name} on the baked board")
            members = (find_element(group, "members") or ["members"])[1:]
            if (
                (owner, name) in counts
                or len(set(members)) != len(members)
                or any(graphics.get(str(uid)) != chosen[name] for uid in members)
            ):
                raise ValueError(f"Invalid membership for {name} on the baked board")
            counts[owner, name] = len(members)

    expected = Counter(
        (group.owners.get(graphic.uuid), group.name)
        for group in plan.groups
        for graphic in group.graphics
    )
    if counts != expected:
        raise ValueError("KiCad did not load the expected footprint-owned graphics")
    return counts


def _authored_tree(source: str, plan: LiveVdocPlan) -> list:
    root = parse_sexp(source)
    _remove_footprint_vdoc(root, {group.name for group in plan.groups})
    layers_elem = find_element(root, "layers")
    if layers_elem is not None and plan.added_layers:
        layers_elem[1:] = [
            entry
            for entry in layers_elem[1:]
            if not (isinstance(entry, list) and len(entry) > 1 and str(entry[1]) in plan.added_layers)
        ]
    managed_layers = set(plan.layer_specs) | set(plan.layer_names)
    for key, entry in _layer_entries(root).items():
        if key in managed_layers:
            if len(entry) > 2:
                entry[2] = "user"
            _clear_layer_display_name(entry)
    return root


def reload_live_vdoc(
    board: Board,
    source: str,
    plan: LiveVdocPlan,
    *,
    kicad_cli: str | None = None,
    timeout_ms: int | None = None,
    snapshot: LiveBoardSnapshot | None = None,
    revised_override: str | None = None,
) -> tuple[int, Path]:
    """Verify a snapshot against native KiCad and reload the open board from it."""
    path = live_board_path(board)
    if path != plan.board_path:
        raise ValueError("The open PCB does not match the vdoc target")
    saved_disk = path.read_bytes() if path.is_file() else None
    revised = revised_override if revised_override is not None else render_footprint_vdoc(source, plan)
    # When revised_override came from snapshot-before-clean (--clean --live --reload),
    # verify against the cleaned baseline; otherwise verify against the exact original source.
    baseline_text = revised_override if revised_override is not None else source
    authoring = _authored_tree(baseline_text, plan)
    if _authored_tree(revised, plan) != authoring:
        raise ValueError("The vdoc bake changed authored board data")

    effective_snapshot = snapshot or LiveBoardSnapshot(
        board=board,
        board_path=path,
        project_path=path.with_suffix(".kicad_pro") if path.with_suffix(".kicad_pro").is_file() else None,
        source_text=source,
        snapshot_sha256=sha256_text(source),
        disk_bytes=saved_disk,
        is_dirty=True,
        kicad_version=None,
        enabled_layers=(),
        layer_display_names={},
        socket_path=None,
    )
    verified_counts: list[Counter[tuple[str | None, str]]] = []

    def _verify(text: str) -> None:
        if _authored_tree(text, plan) != authoring:
            raise ValueError("KiCad reload changed authored board data")
        counts = _group_counts(text, plan)
        if verified_counts and counts != verified_counts[0]:
            raise ValueError("The board after reload did not match the verified scratch copy")
        if not verified_counts:
            verified_counts.append(counts)

    tx = SafeReloadTransaction(
        effective_snapshot,
        tag="vdoc",
        kicad_cli=kicad_cli,
        timeout_ms=timeout_ms,
    )
    result = tx.execute(revised, verify_loaded=_verify)
    total = sum(verified_counts[0].values()) if verified_counts else 0
    return total, result.backup_path
