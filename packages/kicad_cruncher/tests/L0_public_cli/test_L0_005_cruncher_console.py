"""Unit tests for the shared ``acr``-aligned CruncherUI / DesignReviewUI console."""

from __future__ import annotations

from pathlib import Path

import pytest
from kicad_cruncher._cruncher_console import CruncherUI, format_size, should_use_color
from kicad_cruncher._design_review_console import DesignReviewUI


def test_plain_non_tty_output_goes_to_stderr_without_ansi(
    capsys: pytest.CaptureFixture[str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.delenv("FORCE_COLOR", raising=False)
    monkeypatch.delenv("NO_COLOR", raising=False)
    ui = CruncherUI(quiet=False)
    assert ui.color is False
    assert ui.interactive is False

    ui.header("PCB SVG", "board.kicad_pcb", rows=(("Output", "output/pcb-svg"),))
    ui.section("Outputs", "board (1)")
    ui.step_ok("view top", target="board__top.svg", elapsed_s=0.42)
    ui.step_info("Manifest", "board__views.json")
    ui.summary_banner(
        "PCB SVG",
        "complete",
        elapsed_s=0.5,
        kv_rows=(("Output", "output/pcb-svg"), ("Artifacts", "2 file(s) written")),
    )

    captured = capsys.readouterr()
    assert captured.out == ""
    assert "\x1b[" not in captured.err
    assert "PCB SVG" in captured.err
    assert "board__top.svg" in captured.err
    assert "complete" in captured.err


def test_force_color_and_no_color_override(
    capsys: pytest.CaptureFixture[str],
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("FORCE_COLOR", "1")
    monkeypatch.delenv("NO_COLOR", raising=False)
    monkeypatch.delenv("TERM", raising=False)
    assert should_use_color() is True
    assert should_use_color(no_color=True) is False

    colored = CruncherUI(no_color=False, quiet=False)
    colored.step_ok("Loaded board", "demo.kicad_pcb", elapsed_s=0.1)
    err_colored = capsys.readouterr().err
    assert "\x1b[" in err_colored

    plain = CruncherUI(no_color=True, quiet=False)
    plain.step_ok("Loaded board", "demo.kicad_pcb", elapsed_s=0.1)
    err_plain = capsys.readouterr().err
    assert "\x1b[" not in err_plain


def test_quiet_suppresses_progress_but_keeps_warnings_and_errors(
    capsys: pytest.CaptureFixture[str],
) -> None:
    ui = CruncherUI(no_color=True, quiet=True)
    ui.header("PCB Toon", "board.kicad_pcb")
    ui.step_ok("top", target="board__toon_top.svg")
    ui.summary_banner("PCB Toon", "complete", ok=True)
    assert capsys.readouterr().err == ""

    ui.step_warn("Notice:", "missing 3D model")
    ui.step_err("Fatal:", "bad file")
    err = capsys.readouterr().err
    assert "missing 3D model" in err
    assert "bad file" in err


def test_design_review_ui_summary_and_table(capsys: pytest.CaptureFixture[str]) -> None:
    ui = DesignReviewUI(no_color=True, quiet=False)
    ui.header(Path("demo.kicad_pro"), Path("output/design_review"), auto_detected="demo.kicad_pro")
    ui.table(("QTY", "DESIGNATORS"), (("2", "R1, R2"),), right_align=(0,))
    ui.summary(
        root_kind="design",
        status="complete",
        elapsed_s=1.2,
        output_root=Path("output/design_review"),
        manifest_path="design_review_manifest.json",
        written_pages=2,
        total_pages=2,
        total_errors=0,
        total_warnings=0,
        written_boards=1,
        total_boards=1,
        total_pcb_plots=2,
        issues=(),
    )
    captured = capsys.readouterr()
    assert captured.out == ""
    assert "(auto-detected)" in captured.err
    assert "Design review (design) complete in 1.2s" in captured.err
    assert "2/2 page(s) written" in captured.err
    assert "1/1 board(s), 2 PCB plot(s)" in captured.err
    assert format_size(512) == "512 B"
    assert format_size(2048) == "2.0 KB"
    assert format_size(2 * 1024 * 1024) == "2.00 MB"
