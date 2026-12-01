"""Execute the declared engine signoff through Rack."""

from __future__ import annotations

import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tomllib

PACKAGE_ROOT = Path(__file__).resolve().parents[2]


def test_declared_signoff_commands() -> None:
    """Fail when any real governance, test or language command fails."""
    with (PACKAGE_ROOT / "tests/rack.toml").open("rb") as handle:
        commands = tomllib.load(handle)["signoff_commands"]
    for entry in commands:
        arguments = shlex.split(entry["command"])
        environment = os.environ.copy()
        while arguments and "=" in arguments[0]:
            name, value = arguments.pop(0).split("=", 1)
            environment[name] = value
        executable = shutil.which(arguments[0])
        assert executable is not None, f"Required tool missing: {arguments[0]}"
        arguments[0] = executable
        result = subprocess.run(arguments, cwd=PACKAGE_ROOT, env=environment, check=False)
        assert result.returncode == 0, f"{entry['id']} failed with exit {result.returncode}"
