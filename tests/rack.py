#!/usr/bin/env python
"""Delegating rack wrapper for the KiCad monkey test suite."""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
from pathlib import Path

from _native_test_profile import select_source_free_native_profile


def _prepend_pythonpath(env: dict[str, str], *paths: Path | None) -> None:
    existing = env.get("PYTHONPATH")
    entries = [str(path) for path in paths if path is not None]
    if existing:
        entries.append(existing)
    env["PYTHONPATH"] = os.pathsep.join(entries)


def _find_rack_executable(name: str) -> Path | None:
    # Keep the venv path intact; resolving it follows Linux python symlinks to /usr/bin.
    sibling = Path(sys.executable).with_name(name)
    if sibling.exists():
        return sibling
    located = shutil.which(name)
    if located:
        return Path(located)
    return None


def main() -> int:
    try:
        rack_args = select_source_free_native_profile(sys.argv[1:])
    except ValueError as error:
        raise SystemExit(str(error)) from error

    # Select the startup profile before _suite_paths can resolve a corpus. In
    # an ordinary run, importing it resolves WN_TEST_CORPUS and fails clearly
    # when the variable is unset; children inherit the variable unchanged.
    import _suite_paths as paths

    env = os.environ.copy()
    env["RACK_TESTS_DIR"] = str(paths.TESTS_DIR)
    env["WN_RACK_TESTS_DIR"] = str(paths.TESTS_DIR)
    env.setdefault("WN_TEST_SUITES_ROOT", str(paths.TESTS_REPO_ROOT))
    _prepend_pythonpath(env, paths.KICAD_PACKAGE_ROOT / "src" / "py")

    rack_exe_name = "rack.exe" if os.name == "nt" else "rack"
    rack_exe = _find_rack_executable(rack_exe_name)
    if rack_exe is None:
        raise SystemExit(
            f"Rack executable not found near '{sys.executable}' or on PATH. "
            "Run 'uv sync --group dev' from this package to install wn-rack."
        )

    completed = subprocess.run([str(rack_exe), *rack_args], env=env, check=False)
    return completed.returncode


if __name__ == "__main__":
    raise SystemExit(main())
