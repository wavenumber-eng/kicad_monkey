"""Contained directory-tree publication for Cruncher artifact commands."""

from __future__ import annotations

import os
import shutil
from pathlib import Path


def publish_staged_tree(staging: Path, destination: Path) -> None:
    """Publish a staged directory tree into ``destination`` in place.

    Avoids renaming an existing ``destination`` directory (which fails with
    ``WinError 5`` on Windows whenever Explorer, an editor, or a shell holds a
    handle on the output folder) while still pruning stale files.
    """
    if not staging.is_dir():
        return
    destination = destination.resolve()
    if not destination.exists():
        destination.parent.mkdir(parents=True, exist_ok=True)
        staging.replace(destination)
        return
    if not destination.is_dir():
        raise NotADirectoryError(
            f"Output path exists and is not a directory: {destination}"
        )

    staged_files: set[Path] = set()
    for root, _dirs, files in os.walk(staging):
        rel = Path(root).relative_to(staging)
        target_dir = destination / rel
        target_dir.mkdir(parents=True, exist_ok=True)
        for name in files:
            src = Path(root) / name
            dst = target_dir / name
            staged_files.add(rel / name)
            try:
                src.replace(dst)
            except OSError:
                shutil.copy2(src, dst)
                src.unlink(missing_ok=True)

    for root, _dirs, files in os.walk(destination, topdown=False):
        rel = Path(root).relative_to(destination)
        for name in files:
            if (rel / name) not in staged_files:
                (Path(root) / name).unlink(missing_ok=True)
        if rel != Path("."):
            try:
                Path(root).rmdir()
            except OSError:
                pass

    shutil.rmtree(staging, ignore_errors=True)
