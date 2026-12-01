"""A board with nothing to plot is reviewed, not refused.

Twin of the Rust ``src/rs/kicad-cruncher-cli/tests/empty_board_review.rs``.
"""

from __future__ import annotations

import logging
import shutil
import xml.etree.ElementTree as ET
from pathlib import Path

import pytest
from kicad_cruncher.kicad_cruncher_cmd_design import (
    NOTHING_TO_PLOT_WARNING,
    write_design_review_bundle,
)
from kicad_monkey.testing.synthetics import synthetic_case

RACK = {
    "id": "L3_015",
    "title": "Design Review Of A Board With Nothing To Plot",
    "purpose": {
        "checks": (
            "KiCad 10.0.8's default board, which has no Edge.Cuts outline and "
            "nothing to plot, gets one empty review SVG per copper layer and the "
            "warning Rust reports too, and the review does not fail."
        ),
        "because": "A degenerate board is not a reason to stop.",
    },
    "concerns": ["cli", "contracts"],
    "resources": [],
    "implementations": {
        "python": {
            "status": "implemented",
            "code": [
                {
                    "file": "src/py/kicad_cruncher/kicad_cruncher_cmd_design.py",
                    "module": "kicad_cruncher.kicad_cruncher_cmd_design",
                    "function": "write_design_review_bundle",
                }
            ],
        },
        "rust": {
            "status": "implemented",
            "test": "src/rs/kicad-cruncher-cli/tests/empty_board_review.rs",
            "code": [
                {
                    "file": "src/rs/kicad-cruncher-cli/src/design_bundle.rs",
                    "module": "design_bundle",
                    "function": "write_design_review_bundle",
                }
            ],
        },
    },
    "test_case_type": "contract",
}

# The board kicad-cli 10.0.8 `pcb upgrade --force` saves from a header-only board.
DEFAULT_BOARD = (
    Path(__file__).resolve().parents[4] / "tests" / "data" / "kicad_10_0_8_default_board.kicad_pcb"
)


def test_board_with_nothing_to_plot_gets_empty_svgs_and_a_warning(
    tmp_path: Path, caplog: pytest.LogCaptureFixture
) -> None:
    source = tmp_path / "source"
    shutil.copytree(synthetic_case("bus_alias", "project_hierarchy") / "input", source)
    shutil.copyfile(DEFAULT_BOARD, source / "project_bus_alias_hierarchy.kicad_pcb")

    with caplog.at_level(logging.WARNING):
        bundle = write_design_review_bundle(
            source / "project_bus_alias_hierarchy.kicad_pro", tmp_path / "review"
        )

    warnings = [
        record.getMessage() for record in caplog.records if record.levelno == logging.WARNING
    ]
    assert warnings == [f"Design review: {NOTHING_TO_PLOT_WARNING}"]
    assert [artifact["layer"] for artifact in bundle.pcb_svgs] == ["F.Cu", "B.Cu"]
    for artifact in bundle.pcb_svgs:
        root = ET.parse(tmp_path / "review" / str(artifact["file"])).getroot()
        assert root.get("viewBox") == "0 0 0 0"
        assert list(root) == []
