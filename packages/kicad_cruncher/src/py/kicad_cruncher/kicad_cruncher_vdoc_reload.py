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


def _atomic_replace(path: Path, payload: bytes) -> None:
    existing_mode: int | None = None
    try:
        existing_mode = stat.S_IMODE(path.stat().st_mode)
    except OSError:
        existing_mode = None
    with NamedTemporaryFile(dir=path.parent, prefix=f".{path.stem}-vdoc-", delete=False) as file:
        staging = Path(file.name)
        file.write(payload)
        file.flush()
        os.fsync(file.fileno())
    try:
        if existing_mode is not None:
            try:
                os.chmod(staging, existing_mode)
            except OSError:
                pass
        for attempt in range(5):
            try:
                staging.replace(path)
                break
            except PermissionError:
                if attempt == 4:
                    raise
                time.sleep(0.05 * (attempt + 1))
    finally:
        staging.unlink(missing_ok=True)


def reload_live_vdoc(
    board: Board,
    source: str,
    plan: LiveVdocPlan,
    *,
    kicad_cli: str | None = None,
) -> tuple[int, Path]:
    """Verify a snapshot against native KiCad and reload the open board from it."""
    from kipy import KiCad

    path = live_board_path(board)
    if path != plan.board_path:
        raise ValueError("The open PCB does not match the vdoc target")
    saved_disk = path.read_bytes()
    authoring = _authored_tree(source, plan)
    revised = render_footprint_vdoc(source, plan)
    if _authored_tree(revised, plan) != authoring:
        raise ValueError("The vdoc bake changed authored board data")
    with TemporaryDirectory(prefix="kcr-vdoc-verify-") as temp:
        scratch = Path(temp) / path.name
        scratch.write_text(revised, encoding="utf-8", newline="\n")
        project = path.with_suffix(".kicad_pro")
        if project.is_file():
            copy2(project, scratch.with_suffix(".kicad_pro"))
        with KiCad(
            headless=True, kicad_cli_path=kicad_cli, file_path=str(scratch), timeout_ms=15000
        ) as session:
            copy = session.get_board()
            native = copy.get_as_string()
            if _authored_tree(native, plan) != authoring:
                raise ValueError("KiCad reload changed authored board data")
            counts = _group_counts(native, plan)
            copy.save()
        payload = scratch.read_bytes()
        payload_text = payload.decode("utf-8")
        if _authored_tree(payload_text, plan) != authoring or _group_counts(payload_text, plan) != counts:
            raise ValueError("KiCad scratch save did not match verified authored data")

    if board.get_as_string() != source or path.read_bytes() != saved_disk:
        raise ValueError("The board changed during verification. Retry against the current board.")
    backup = Path(mkdtemp(prefix="kcr-vdoc-backup-"))
    pre_save_backup = backup / f"pre-save__{path.name}"
    pre_reload_backup = backup / f"pre-reload__{path.name}"
    pre_save_backup.write_bytes(saved_disk)
    board.save()
    if board.get_as_string() != source:
        raise ValueError(
            f"The board changed while saving. Pre-save backup preserved at: {pre_save_backup}"
        )
    baseline = path.read_bytes()
    pre_reload_backup.write_bytes(baseline)
    if path.read_bytes() != baseline or board.get_as_string() != source:
        raise ValueError(
            f"The board changed before reload. Backups preserved in: {backup}"
        )
    _atomic_replace(path, payload)
    try:
        board.revert()
        loaded = board.get_as_string()
        if _authored_tree(loaded, plan) != authoring or _group_counts(loaded, plan) != counts:
            raise ValueError("The board after reload did not match the verified scratch copy")
    except Exception as exc:
        rollback_note = ""
        try:
            if path.read_bytes() == payload:
                _atomic_replace(path, baseline)
                board.revert()
        except Exception as rollback_exc:
            rollback_note = f" (rollback also failed: {rollback_exc})"
        raise RuntimeError(
            f"{exc}{rollback_note}. Backups preserved in: {backup}"
        ) from exc
    return sum(counts.values()), pre_reload_backup
