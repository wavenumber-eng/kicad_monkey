"""Validate a built kicad-monkey wheel contains expected pure-Python & fab modules and zero private deps."""

from __future__ import annotations

import sys
import zipfile
from pathlib import Path

REQUIRED_ENTRIES = (
    "kicad_monkey/__init__.py",
    "kicad_monkey/kicad_pcb.py",
    "kicad_monkey/kicad_embedded_resources.py",
    "kicad_monkey/kicad_model_resolver.py",
    "kicad_monkey/fab/__init__.py",
    "kicad_monkey/fab/view/kicad_fab_view.py",
    "kicad_monkey/fab/virtual/_bake.py",
    "kicad_monkey/fab/virtual/_bake_footprint.py",
    "kicad_monkey/fab/_micro_step.py",
)

FORBIDDEN_SUBSTRINGS = (
    "altium_monkey",
    "altium_cruncher",
    "data_models",
    "wn_test_corpus",
)


def validate_wheel(wheel_path: Path) -> list[str]:
    errors: list[str] = []
    with zipfile.ZipFile(wheel_path) as zf:
        names = set(zf.namelist())
        for req in REQUIRED_ENTRIES:
            if req not in names:
                errors.append(f"Missing required entry: {req}")
        for name in names:
            low = name.lower()
            for bad in FORBIDDEN_SUBSTRINGS:
                if bad in low:
                    errors.append(f"Forbidden path in wheel: {name}")
            if name.endswith("METADATA"):
                meta = zf.read(name).decode("utf-8", errors="ignore").lower()
                for bad in ("wn-design-review", "altium-monkey", "altium-cruncher", "data-models"):
                    if bad in meta:
                        errors.append(f"Forbidden dependency '{bad}' in {name}")
            if name.endswith(".py"):
                body = zf.read(name).decode("utf-8", errors="ignore").lower()
                for bad in ("altium_cruncher", "altium_monkey", "wn_design_review"):
                    if bad in body:
                        errors.append(f"Forbidden reference '{bad}' in {name}")
    return errors


def main(argv: list[str] | None = None) -> int:
    paths = [Path(p) for p in (argv or sys.argv[1:])]
    if not paths:
        print("Usage: validate_wheel.py <wheel.whl> [...]", file=sys.stderr)
        return 2
    failed = False
    for p in paths:
        errs = validate_wheel(p)
        if errs:
            failed = True
            for e in errs:
                print(f"{p.name}: {e}", file=sys.stderr)
        else:
            print(f"OK: {p.name}")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
