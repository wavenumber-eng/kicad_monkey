"""Explicit source-free startup for opted-in native Rack tests."""

from __future__ import annotations

import os

SOURCE_FREE_NATIVE_ENV = "KICAD_MONKEY_RACK_SOURCE_FREE_NATIVE"
SOURCE_FREE_NATIVE_MARKER = "source_free_native"


def source_free_native_enabled() -> bool:
    return os.environ.get(SOURCE_FREE_NATIVE_ENV) == "1"


def select_source_free_native_profile(argv: list[str]) -> list[str]:
    """Consume the suite option; never inherit it into an ordinary run."""
    selected = "--source-free-native" in argv
    args = [argument for argument in argv if argument != "--source-free-native"]
    if selected and (not args or args[0] != "run"):
        raise ValueError("--source-free-native requires the Rack run command")
    if selected:
        os.environ[SOURCE_FREE_NATIVE_ENV] = "1"
    else:
        os.environ.pop(SOURCE_FREE_NATIVE_ENV, None)
    return args
