"""Find KiCad Monkey's synthetic test cases.

Synthetic cases are small KiCad projects authored for one feature. They live
in git at ``tests/cases/<topic>/<case>/``, beside this package's source, and
each one is a whole project:

- ``input/`` holds the ``.kicad_pro``, the ``.kicad_sch`` and the
  ``.kicad_pcb`` (the board may be blank);
- ``reference_output/`` holds the checked-in kicad-cli references, when the
  case has any;
- ``output/`` is ignored by git and holds results for people to look at;
- ``case_metadata.json`` describes the case, hashes its files and records the
  kicad-cli version that made the references.

``WN_KICAD_SYNTHETICS`` names the folder that holds the topics. When it is
unset or empty, the in-repo ``tests/cases`` folder is used, so the cases can
move later by changing only the variable. Rust has the same resolver,
``kicad_monkey_core::testing::synthetics``, and the two behave alike.

Cases are shared test input: a test that runs kicad-cli (which writes a
``.kicad_prl`` next to any project it opens) or writes anything else copies
the input to a temporary folder first.
"""

from __future__ import annotations

import os
import re
from pathlib import Path

SYNTHETICS_ENV = "WN_KICAD_SYNTHETICS"
CASE_METADATA_FILE = "case_metadata.json"
DEFAULT_SYNTHETICS_ROOT = Path(__file__).resolve().parents[4] / "tests" / "cases"
"""``tests/cases`` of the KiCad Monkey source tree this module belongs to."""

_NAME = re.compile(r"[A-Za-z0-9_-]+")
_BLANKS = " \t\r\n"


def resolve_synthetic_cases_root(value: str | None) -> Path:
    """Return the synthetic cases folder for a ``WN_KICAD_SYNTHETICS`` value.

    ``value`` is the variable's value, or ``None`` when it is unset. An unset
    value, or one of only spaces, tabs and line breaks, selects
    :data:`DEFAULT_SYNTHETICS_ROOT`. Any other value, with those characters
    trimmed from both ends, must be an absolute path. The folder must exist.
    """
    text = (value or "").strip(_BLANKS)
    if text:
        root = Path(text)
        if not root.is_absolute():
            raise ValueError(f"{SYNTHETICS_ENV} must be an absolute path: {text}")
    else:
        root = DEFAULT_SYNTHETICS_ROOT
    if not root.is_dir():
        raise FileNotFoundError(
            f"KiCad synthetic cases folder not found: {root} "
            f"(set {SYNTHETICS_ENV} to the folder that holds <topic>/<case>/)"
        )
    return root


def synthetic_cases_root() -> Path:
    """Return the synthetic cases folder that ``WN_KICAD_SYNTHETICS`` selects."""
    return resolve_synthetic_cases_root(os.environ.get(SYNTHETICS_ENV))


def _check_name(name: str, label: str) -> None:
    if not _NAME.fullmatch(name):
        raise ValueError(
            f'synthetic case {label} must be a plain folder name: "{name}"'
        )


def synthetic_case(topic: str, case: str) -> Path:
    """Return the ``<topic>/<case>/`` folder, which holds ``case_metadata.json``.

    ``topic`` and ``case`` must be plain folder names: ASCII letters, digits,
    ``_`` and ``-``.
    """
    _check_name(topic, "topic")
    _check_name(case, "case")
    case_dir = synthetic_cases_root() / topic / case
    if not (case_dir / CASE_METADATA_FILE).is_file():
        raise FileNotFoundError(f"KiCad synthetic case not found: {case_dir}")
    return case_dir


def iter_synthetic_cases(topic: str | None = None) -> tuple[Path, ...]:
    """Return every ``<topic>/<case>/`` folder under :func:`synthetic_cases_root`.

    When ``topic`` is provided, only cases inside that topic directory are returned.
    """
    root = synthetic_cases_root()
    if topic is not None:
        _check_name(topic, "topic")
        topic_dir = root / topic
        if not topic_dir.is_dir():
            return ()
        return tuple(
            meta.parent for meta in sorted(topic_dir.glob(f"*/{CASE_METADATA_FILE}"))
        )
    return tuple(meta.parent for meta in sorted(root.glob(f"*/*/{CASE_METADATA_FILE}")))
