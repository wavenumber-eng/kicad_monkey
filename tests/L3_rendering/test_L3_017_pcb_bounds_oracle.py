"""PCB graphical bounds oracle checks against KiCad's own bounding boxes.

Stock KiCad 10's bundled Python loads each board with ``pcbnew.LoadBoard``
and reports ``BOARD_ITEM::GetBoundingBox()`` for the board drawings. These
tests compare ``KiCadPcb`` graphical shape ``get_bounds()`` results against
that KiCad-side oracle in pcb internal units. Without that Python the tests
skip.
"""

from __future__ import annotations

import json
import shutil
import subprocess
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import pytest

from kicad_monkey import KiCadPcb
from kicad_monkey.testing.corpus import (
    get_kicad_common_case_dir,
    get_kicad_pcb_foundation_dir,
    real_world_cases,
)


KICAD_PYTHON = Path(r"C:\Program Files\KiCad\10.0\bin\python.exe")
IU_PER_MM = 1_000_000
PCB_SHAPE_FORMS = {
    "gr_line": "gr_lines",
    "gr_rect": "gr_rects",
    "gr_arc": "gr_arcs",
    "gr_circle": "gr_circles",
    "gr_poly": "gr_polys",
    "gr_curve": "gr_curves",
}
BBOX_KEYS = ("left_iu", "top_iu", "right_iu", "bottom_iu")
# KiCad rounds a stroked shape's bounding box to a whole IU where ours keeps
# the exact edge. yoshi_mainboard_A's Edge.Cuts arc
# 03951aae-09ef-4d1c-8852-845a70057232 ends at x = 154.7965 mm with a 0.25 mm
# stroke: its right edge is exactly 154_921_500 IU, and KiCad reports
# 154_921_501. One nanometre is far below manufacturing tolerance (owner,
# 2026-11-18), so every form without its own entry below allows it. All values
# are integer IU, compared as integers.
KICAD_BBOX_ROUNDING_TOLERANCE_IU = 1
# Near a cardinal angle, KiCad 10.0.8's arc bounding box can differ from the
# arc's exact extremes by up to about 50 nm. Three of yoshi_mainboard_A's
# Edge.Cuts arcs differ by 49 IU: 21b8d0a1 and d6f393fc end 0.35 deg past
# 0 deg and 180 deg, where ours reaches center +/- radius and KiCad stops at
# the end point, and ce5ca385 ends at 180.0006 deg, where KiCad reaches 49 nm
# past the exact extreme. 100 nm is plenty for PCB geometry (owner's standing
# rule, applied here 2026-11-18).
KICAD_ARC_BBOX_TOLERANCE_IU = 100
FORM_TOLERANCE_IU = {
    "gr_arc": KICAD_ARC_BBOX_TOLERANCE_IU,
    # KiCad and kicad_monkey both flatten Beziers before measuring bounds, but
    # their tessellation steps differ by a few microns.
    "gr_curve": 5_000,
}


@dataclass(frozen=True)
class PcbBoundsOracleCase:
    case_id: str
    board_path: Path
    required_forms: tuple[str, ...]


def _synthetic_case(case_id: str, filename: str, *forms: str) -> PcbBoundsOracleCase:
    return PcbBoundsOracleCase(
        case_id=case_id,
        board_path=get_kicad_pcb_foundation_dir() / case_id / "input" / filename,
        required_forms=forms,
    )


SYNTHETIC_BOUNDS_CASES = (
    _synthetic_case(
        "case001__track_top_1mil",
        "case001__track_top_1mil.kicad_pcb",
        "gr_line",
    ),
    _synthetic_case(
        "case005__track_top_default",
        "one_track_top_copper.kicad_pcb",
        "gr_rect",
    ),
    _synthetic_case(
        "case009__arc_silk_solid",
        "silk_arc_top.kicad_pcb",
        "gr_arc",
        "gr_rect",
    ),
    _synthetic_case(
        "case235__circle_silk",
        "silk_circle_top.kicad_pcb",
        "gr_circle",
        "gr_rect",
    ),
    _synthetic_case(
        "case237__poly_silk",
        "silk_poly_top.kicad_pcb",
        "gr_poly",
        "gr_rect",
    ),
    _synthetic_case(
        "case234__bezier_silk",
        "silk_bezier_top.kicad_pcb",
        "gr_curve",
        "gr_rect",
    ),
)


def _real_world_cases() -> tuple[PcbBoundsOracleCase, ...]:
    """The third-party tiny_tapeout board plus every real_world board."""
    return (
        PcbBoundsOracleCase(
            case_id="tiny_tapeout",
            board_path=get_kicad_common_case_dir("tiny_tapeout") / "input" / "tinytapeout-demo.kicad_pcb",
            required_forms=("gr_line", "gr_rect", "gr_arc", "gr_circle", "gr_poly"),
        ),
        *(
            PcbBoundsOracleCase(
                case_id=f"real_world/{case.key}",
                board_path=case.board,
                required_forms=(),
            )
            for case in real_world_cases()
            if case.board is not None
        ),
    )


# Run by KiCad's bundled Python: writes every board drawing's class, uuid,
# normalized GetBoundingBox() and, for PCB_SHAPE, its file form as JSON.
BBOX_SCRIPT = """
import json
import sys

import wx

# Without this, a load warning (such as a font substitution) opens a
# message box and waits for a click.
wx.Log.SetActiveTarget(wx.LogStderr())

import pcbnew

FORMS = {
    pcbnew.SHAPE_T_SEGMENT: "gr_line",
    pcbnew.SHAPE_T_RECTANGLE: "gr_rect",
    pcbnew.SHAPE_T_ARC: "gr_arc",
    pcbnew.SHAPE_T_CIRCLE: "gr_circle",
    pcbnew.SHAPE_T_POLY: "gr_poly",
    pcbnew.SHAPE_T_BEZIER: "gr_curve",
}

board = pcbnew.LoadBoard(sys.argv[1])
drawings = []
for item in board.GetDrawings():
    box = item.GetBoundingBox()
    box.Normalize()
    record = {
        "uuid": item.m_Uuid.AsString(),
        "class": item.GetClass(),
        "bbox": {
            "left_iu": box.GetLeft(),
            "top_iu": box.GetTop(),
            "right_iu": box.GetRight(),
            "bottom_iu": box.GetBottom(),
        },
    }
    if item.GetClass() == "PCB_SHAPE":
        record["kicad_form"] = FORMS.get(item.Cast().GetShape(), "")
    drawings.append(record)

with open(sys.argv[2], "w", encoding="utf-8") as out:
    json.dump({"kicad_version": pcbnew.Version(), "drawings": drawings}, out)
"""


@pytest.fixture(scope="module")
def kicad_python() -> Path:
    if not KICAD_PYTHON.is_file():
        pytest.skip(f"stock KiCad 10 Python not found at {KICAD_PYTHON}")
    return KICAD_PYTHON


def _export_bbox_json(
    *,
    kicad_python: Path,
    board_path: Path,
    output_dir: Path,
) -> dict[str, Any]:
    output_path = output_dir / f"{board_path.stem}.bbox.json"
    # Loading may write sidecar files next to the board; the corpus is read-only.
    staged = output_dir / "input"
    shutil.copytree(
        board_path.parent,
        staged,
        dirs_exist_ok=True,
        ignore=shutil.ignore_patterns("*.kicad_prl", "*.lck"),
    )
    board_path = staged / board_path.name
    # -I keeps this suite's PYTHONPATH and site-packages out of KiCad's Python.
    result = subprocess.run(
        [str(kicad_python), "-I", "-c", BBOX_SCRIPT, str(board_path), str(output_path)],
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert result.returncode == 0, (
        f"KiCad Python bounding boxes failed for {board_path}\n"
        f"stdout:\n{result.stdout}\n"
        f"stderr:\n{result.stderr}"
    )

    return json.loads(output_path.read_text(encoding="utf-8"))


def _to_iu(mm: float) -> int:
    return int(round(mm * IU_PER_MM))


def _shape_bounds_by_uuid(pcb: KiCadPcb) -> dict[str, tuple[str, dict[str, int]]]:
    by_uuid: dict[str, tuple[str, dict[str, int]]] = {}

    for form, collection_name in PCB_SHAPE_FORMS.items():
        for shape in getattr(pcb, collection_name):
            uuid = getattr(shape, "uuid", None)
            if not uuid:
                continue

            bounds = shape.get_bounds()
            assert bounds.is_valid(), f"{form} {uuid} returned invalid bounds"
            by_uuid[str(uuid)] = (
                form,
                {
                    "left_iu": _to_iu(bounds.min_x),
                    "top_iu": _to_iu(bounds.min_y),
                    "right_iu": _to_iu(bounds.max_x),
                    "bottom_iu": _to_iu(bounds.max_y),
                },
            )

    return by_uuid


def _oracle_shape_records(data: dict[str, Any]) -> list[dict[str, Any]]:
    records: list[dict[str, Any]] = []

    for record in data.get("drawings", []):
        if not isinstance(record, dict):
            continue
        if record.get("class") != "PCB_SHAPE":
            continue
        if record.get("kicad_form") not in PCB_SHAPE_FORMS:
            continue
        records.append(record)

    return records


def _assert_case_matches_kicad_bbox_oracle(
    *,
    case: PcbBoundsOracleCase,
    kicad_python: Path,
    tmp_path: Path,
) -> None:
    assert case.board_path.exists(), f"missing PCB fixture: {case.board_path}"

    pcb = KiCadPcb.from_file(case.board_path)
    python_shapes = _shape_bounds_by_uuid(pcb)
    oracle_data = _export_bbox_json(
        kicad_python=kicad_python,
        board_path=case.board_path,
        output_dir=tmp_path,
    )
    oracle_records = _oracle_shape_records(oracle_data)
    assert oracle_records, f"{case.case_id}: KiCad bbox oracle returned no PCB_SHAPE records"

    observed_forms = {str(record["kicad_form"]) for record in oracle_records}
    missing_forms = set(case.required_forms) - observed_forms
    assert not missing_forms, f"{case.case_id}: missing oracle forms: {sorted(missing_forms)}"

    for record in oracle_records:
        uuid = str(record.get("uuid") or "")
        oracle_form = str(record["kicad_form"])
        assert uuid in python_shapes, f"{case.case_id}: missing Python shape for {oracle_form} uuid={uuid}"

        python_form, python_bbox = python_shapes[uuid]
        assert python_form == oracle_form, (
            f"{case.case_id}: form mismatch for uuid={uuid}: "
            f"Python={python_form}, KiCad={oracle_form}"
        )

        oracle_bbox = {key: int(record["bbox"][key]) for key in BBOX_KEYS}
        tolerance = FORM_TOLERANCE_IU.get(oracle_form, KICAD_BBOX_ROUNDING_TOLERANCE_IU)
        deltas = {key: python_bbox[key] - oracle_bbox[key] for key in BBOX_KEYS}
        beyond = {key: delta for key, delta in deltas.items() if abs(delta) > tolerance}
        assert not beyond, (
            f"{case.case_id}: bbox mismatch for {oracle_form} uuid={uuid}; "
            f"tolerance={tolerance} IU, deltas beyond it={beyond}, all deltas={deltas}, "
            f"Python={python_bbox}, KiCad={oracle_bbox}"
        )


@pytest.mark.parametrize("case", SYNTHETIC_BOUNDS_CASES, ids=lambda case: case.case_id)
def test_synthetic_pcb_shape_bounds_match_kicad_bbox_oracle(
    case: PcbBoundsOracleCase,
    kicad_python: Path,
    tmp_path: Path,
) -> None:
    _assert_case_matches_kicad_bbox_oracle(
        case=case,
        kicad_python=kicad_python,
        tmp_path=tmp_path,
    )


@pytest.mark.parametrize("case", _real_world_cases(), ids=lambda case: case.case_id)
def test_real_world_pcb_shape_bounds_match_kicad_bbox_oracle(
    case: PcbBoundsOracleCase,
    kicad_python: Path,
    tmp_path: Path,
) -> None:
    if not case.board_path.exists():
        pytest.skip(f"real-world PCB fixture not present: {case.board_path}")

    _assert_case_matches_kicad_bbox_oracle(
        case=case,
        kicad_python=kicad_python,
        tmp_path=tmp_path,
    )
