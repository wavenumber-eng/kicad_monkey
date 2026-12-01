"""WN_KICAD_SYNTHETICS resolution and the shape of every synthetic case.

The resolver tests mirror the Rust ones in
``src/rs/kicad-monkey-core/tests/synthetic_cases.rs``; the two resolvers
behave alike. The shape tests read every ``<topic>/<case>/`` folder under the
selected root and prove each recorded file by path and SHA-256.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

import pytest

from kicad_monkey.testing import synthetics

RACK = {
    "id": "L0_068",
    "title": "Synthetic Case Resolution And Shape",
    "purpose": {
        "checks": (
            "WN_KICAD_SYNTHETICS selects the synthetic cases folder (unset or "
            "blank selects the in-repo tests/cases; anything else must be an "
            "absolute, existing folder), case names are plain folder names, and "
            "every case is a whole project (input/ holds the .kicad_pro, "
            ".kicad_sch and .kicad_pcb) whose input and kicad-cli reference "
            "files match the paths and SHA-256 hashes in case_metadata.json, "
            "with the kicad-cli version recorded for any reference."
        ),
        "because": (
            "Tests, Crunchers and import read the same synthetic cases through "
            "one resolver per language, and a reference proves only the input "
            "it was captured from."
        ),
    },
    "concerns": ["parsing", "release"],
    "resources": [],
    "implementations": {
        "python": {
            "status": "implemented",
            "code": [
                {
                    "file": "src/py/kicad_monkey/testing/synthetics.py",
                    "module": "kicad_monkey.testing.synthetics",
                    "function": "synthetic_case",
                }
            ],
        },
        "rust": {
            "status": "implemented",
            "test": "src/rs/kicad-monkey-core/tests/synthetic_cases.rs",
            "code": [
                {
                    "file": "src/rs/kicad-monkey-core/src/testing/synthetics.rs",
                    "module": "testing::synthetics",
                    "function": "synthetic_case",
                }
            ],
        },
    },
    "test_case_type": "contract",
}

SCHEMA = "kicad_monkey.synthetic_case.a0"
KICAD_PACKAGE_ROOT = Path(__file__).resolve().parents[2]
IN_REPO_CASES = KICAD_PACKAGE_ROOT / "tests" / "cases"


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _files_under(folder: Path, case_dir: Path) -> set[str]:
    if not folder.is_dir():
        return set()
    return {
        path.relative_to(case_dir).as_posix()
        for path in folder.rglob("*")
        if path.is_file()
    }


# ---------------------------------------------------------------------------
# Resolver (mirrors src/rs/kicad-monkey-core/tests/synthetic_cases.rs)
# ---------------------------------------------------------------------------


def test_default_root_is_this_source_trees_tests_cases() -> None:
    assert synthetics.DEFAULT_SYNTHETICS_ROOT == IN_REPO_CASES.resolve()
    assert synthetics.resolve_synthetic_cases_root(None) == IN_REPO_CASES.resolve()


@pytest.mark.parametrize("value", ["", " ", "\t\r\n "])
def test_blank_value_selects_the_default(value: str) -> None:
    assert (
        synthetics.resolve_synthetic_cases_root(value)
        == synthetics.DEFAULT_SYNTHETICS_ROOT
    )


def test_absolute_value_selects_that_folder(tmp_path: Path) -> None:
    assert synthetics.resolve_synthetic_cases_root(str(tmp_path)) == tmp_path
    assert synthetics.resolve_synthetic_cases_root(f" {tmp_path}\n") == tmp_path


@pytest.mark.parametrize("value", ["tests/cases", "cases", "./cases"])
def test_relative_value_is_refused(value: str) -> None:
    with pytest.raises(ValueError, match="must be an absolute path"):
        synthetics.resolve_synthetic_cases_root(value)


def test_missing_folder_is_not_found(tmp_path: Path) -> None:
    with pytest.raises(FileNotFoundError, match="synthetic cases folder not found"):
        synthetics.resolve_synthetic_cases_root(str(tmp_path / "missing"))


def test_variable_selects_the_root_for_cases(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    case_dir = tmp_path / "topic" / "case-1"
    case_dir.mkdir(parents=True)
    (case_dir / synthetics.CASE_METADATA_FILE).write_text("{}", encoding="utf-8")
    monkeypatch.setenv(synthetics.SYNTHETICS_ENV, str(tmp_path))

    assert synthetics.synthetic_cases_root() == tmp_path
    assert synthetics.synthetic_case("topic", "case-1") == case_dir
    with pytest.raises(FileNotFoundError, match="synthetic case not found"):
        synthetics.synthetic_case("topic", "other")

    monkeypatch.delenv(synthetics.SYNTHETICS_ENV)
    assert synthetics.synthetic_cases_root() == synthetics.DEFAULT_SYNTHETICS_ROOT


def test_folder_without_metadata_is_not_a_case(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    (tmp_path / "topic" / "case").mkdir(parents=True)
    monkeypatch.setenv(synthetics.SYNTHETICS_ENV, str(tmp_path))

    with pytest.raises(FileNotFoundError, match="synthetic case not found"):
        synthetics.synthetic_case("topic", "case")


@pytest.mark.parametrize(
    ("topic", "case"),
    [
        ("", "case"),
        ("topic", ""),
        ("..", "case"),
        ("topic", "."),
        ("a/b", "c"),
        ("a\\b", "c"),
        ("topic", "a b"),
        ("topic", "café"),
    ],
)
def test_case_names_must_be_plain_folder_names(topic: str, case: str) -> None:
    with pytest.raises(ValueError, match="must be a plain folder name"):
        synthetics.synthetic_case(topic, case)


# ---------------------------------------------------------------------------
# Every case under the selected root
# ---------------------------------------------------------------------------

ROOT = synthetics.synthetic_cases_root()
CASES = tuple(
    pytest.param(path.parent, id=path.parent.relative_to(ROOT).as_posix())
    for path in sorted(ROOT.glob(f"*/*/{synthetics.CASE_METADATA_FILE}"))
)


def _metadata(case_dir: Path) -> dict:
    data = json.loads((case_dir / synthetics.CASE_METADATA_FILE).read_text("utf-8"))
    assert isinstance(data, dict)
    return data


def test_root_holds_only_topic_folders_of_cases() -> None:
    assert CASES, ROOT
    for topic in ROOT.iterdir():
        assert topic.is_dir(), topic
        for case_dir in topic.iterdir():
            assert (case_dir / synthetics.CASE_METADATA_FILE).is_file(), case_dir


@pytest.mark.parametrize("case_dir", CASES)
def test_case_is_a_whole_project(case_dir: Path) -> None:
    metadata = _metadata(case_dir)
    assert metadata["schema"] == SCHEMA
    assert (metadata["topic"], metadata["case"]) == (
        case_dir.parent.name,
        case_dir.name,
    )
    synthetics.synthetic_case(metadata["topic"], metadata["case"])
    project = case_dir / "input" / metadata["root_project"]
    assert project.suffix == ".kicad_pro"
    for suffix in (".kicad_pro", ".kicad_sch", ".kicad_pcb"):
        assert project.with_suffix(suffix).is_file(), project.with_suffix(suffix)


@pytest.mark.parametrize("case_dir", CASES)
def test_input_files_match_their_recorded_hashes(case_dir: Path) -> None:
    recorded = {
        entry["path"]: entry["sha256"] for entry in _metadata(case_dir)["files"]
    }

    assert set(recorded) == _files_under(case_dir / "input", case_dir)
    for path, digest in recorded.items():
        assert _sha256(case_dir / path) == digest, path


@pytest.mark.parametrize("case_dir", CASES)
def test_references_match_their_recorded_hashes(case_dir: Path) -> None:
    references = _metadata(case_dir).get("references") or {}
    entries = references.get("files") or []
    recorded = {entry["path"]: entry["sha256"] for entry in entries}

    assert set(recorded) == _files_under(case_dir / "reference_output", case_dir)
    for path, digest in recorded.items():
        assert path.startswith("reference_output/"), path
        assert _sha256(case_dir / path) == digest, path
    if entries:
        assert isinstance(references["kicad_cli_version"], str)
        assert references["kicad_cli_version"]
        assert all(entry["kind"] and entry["command"] for entry in entries)
