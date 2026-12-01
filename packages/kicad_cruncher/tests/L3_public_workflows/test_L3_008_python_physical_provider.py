"""Python PCB rendering independence and transactional publication."""

from __future__ import annotations

import argparse
import json
import xml.etree.ElementTree as ET
from collections.abc import Callable
from pathlib import Path

import pytest
from kicad_cruncher import kicad_cruncher_cmd_design as design_cmd
from kicad_cruncher import kicad_cruncher_cmd_pcb_svg as pcb_svg_cmd
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import (
    PcbSvgCompositionRenderCache,
    _render_root_svg_uncached,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig
from kicad_monkey import KiCadPcb


@pytest.mark.parametrize(
    ("bottom", "global_mirror", "view_mirror", "expected"),
    [
        (True, True, None, True),
        (True, False, None, False),
        (True, True, False, False),
        (True, False, True, True),
        (False, True, None, False),
        (False, False, True, True),
    ],
)
def test_json_mirroring_controls_the_final_copper_only_view(
    tmp_path: Path, bottom: bool, global_mirror: bool, view_mirror: bool | None, expected: bool
) -> None:
    pcb = KiCadPcb.from_string("""(kicad_pcb (version 20240108)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
      (gr_rect (start 100 80) (end 120 100)
        (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
      (segment (start 103 85) (end 107 85) (width 0.3) (layer "B.Cu"))
      (segment (start 103 85) (end 107 85) (width 0.3) (layer "F.Cu")))""")
    payload = _PcbSvgConfig.default().to_dict()
    global_options = payload["global"]
    assert isinstance(global_options, dict)
    global_options["mirror_bottom_view"] = global_mirror
    view = {"name": "configured", "layers": ["B.Cu" if bottom else "F.Cu"]}
    if view_mirror is not None:
        view["mirror"] = view_mirror
    payload["views"] = [view]
    config_path = tmp_path / "pcb.svg.config"
    config_path.write_text(json.dumps(payload), encoding="utf-8")
    config = pcb_svg_cmd._load_pcb_svg_config(config_path)
    output = tmp_path / "output"
    manifest: dict[str, object] = {}
    cache = PcbSvgCompositionRenderCache(pcb)
    source_svg = ET.tostring(cache.root_svg(pcb, ["B.Cu"]))
    pcb_svg_cmd._render_a0_configured_views(
        config,
        pcb,
        tmp_path / "asymmetric.kicad_pcb",
        output_dir=output,
        board_name="asymmetric",
        view_manifest=manifest,
        render_cache=cache,
    )
    root = ET.parse(next(output.rglob("*.svg"))).getroot()
    mirrors = [g for g in root if g.get("data-feature") == "view-mirror"]
    assert bool(mirrors) is expected
    assert root.get("data-mirror-x") == str(expected).lower()
    manifest_view = manifest["configured"]
    assert isinstance(manifest_view, dict)
    assert manifest_view["mirrored"] is expected
    if expected:
        # The 20 mm outline's 0.1 mm stroke widens the all-layer canvas to 20.1 mm.
        assert mirrors[0].get("transform") == "translate(20.1 0) scale(-1 1)"
        assert any(g.get("data-primitive") == "track" for g in mirrors[0].iter())
    assert ET.tostring(cache.root_svg(pcb, ["B.Cu"])) == source_svg


def test_view_reflection_preserves_metadata_and_leaves_labels_as_written() -> None:
    """Labels come written for the reflection, so the pass moves them as any item."""
    source = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="-10.123456 2 40.123456 20">
      <title>Asymmetric view</title><defs><clipPath id="clip" /></defs>
      <metadata id="facts">source facts</metadata>
      <text x="5" y="7" transform="rotate(-90 5 7)"
        data-primitive="assembly-designator">R1</text>
      <text x="4" y="8" data-primitive="board-text">Authored</text>
      <circle cx="3" cy="9" r="1" data-primitive="pin1-marker" />
    </svg>"""
    root = ET.fromstring(pcb_svg_cmd._mirror_view_svg(source))
    assert [child.tag.rsplit("}", 1)[-1] for child in root] == ["title", "defs", "metadata", "g"]
    drawing = root[-1]
    assert drawing.get("transform") == "translate(19.876544 0) scale(-1 1)"
    assert drawing[0].get("transform") == "rotate(-90 5 7)"
    assert drawing[1].get("transform") is None
    assert drawing[2].get("data-primitive") == "pin1-marker"


def test_cached_and_uncached_rendering_ignore_native_selection(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("KICAD_CRUNCHER_NATIVE_PHYSICAL", "1")
    monkeypatch.setenv("KICAD_CRUNCHER_NATIVE_DESIGN_FACTS", "1")
    monkeypatch.setenv("KICAD_MONKEY_NATIVE", str(tmp_path / "missing-native.exe"))

    def forbidden(*_args: object, **_kwargs: object) -> object:
        raise AssertionError("Python rendering invoked the Rust helper")

    pcb = KiCadPcb.from_string("""(kicad_pcb (version 20240108)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
      (gr_rect (start 100 80) (end 120 100)
        (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
      (footprint "Fixture:Pad" (layer "F.Cu") (at 110 90 90)
        (pad "1" smd rect (at 1 0 90) (size 2 1) (layers "F.Cu"))))""")
    cache = PcbSvgCompositionRenderCache(pcb)
    first = cache.root_svg(pcb, ["F.Cu", "Edge.Cuts"])
    again = cache.root_svg(pcb, ["F.Cu", "Edge.Cuts"])
    assert first is not again
    assert ET.tostring(first) == ET.tostring(again)
    assert len(cache._root_svg_text_by_layers) == 1
    uncached = _render_root_svg_uncached(pcb, ["F.Cu", "Edge.Cuts"])
    for svg in (first, uncached):
        assert svg.get("viewBox") == "0 0 20.1 20.1"  # the outline's 0.1 mm stroke
        assert any(item.get("data-ref") == "footprint" for item in svg.iter())
        assert "scale(0.000001)" not in ET.tostring(svg, encoding="unicode")


def test_pcb_svg_command_stages_all_inputs_before_publication(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    output = tmp_path / "published"
    output.mkdir()
    (output / "existing.svg").write_text("keep", encoding="utf-8")
    inputs = [tmp_path / "first.kicad_pcb", tmp_path / "second.kicad_pcb"]
    for item in inputs:
        item.write_text("fixture", encoding="utf-8")
    calls = 0

    def render(_config: object, input_file: Path, *, output_dir: Path, **_kwargs: object) -> int:
        nonlocal calls
        calls += 1
        output_dir.mkdir(parents=True, exist_ok=True)
        (output_dir / f"{input_file.stem}.svg").write_text("staged", encoding="utf-8")
        if calls == 2:
            raise RuntimeError("later Python render failure")
        return 1

    monkeypatch.setattr(pcb_svg_cmd, "_render_a0_board_outputs", render)
    result = pcb_svg_cmd._render_pcb_svg_to_output(
        inputs,
        output,
        {item.resolve(): object() for item in inputs},  # type: ignore[dict-item]
    )
    assert result == 1
    assert (output / "existing.svg").read_text(encoding="utf-8") == "keep"
    assert sorted(path.name for path in output.iterdir()) == ["existing.svg"]


def test_pcb_svg_success_reports_published_destination(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    source = tmp_path / "board.kicad_pcb"
    output = tmp_path / "published"

    def render(_config: object, _source: Path, *, output_dir: Path, **_kwargs: object) -> int:
        output_dir.mkdir(parents=True)
        (output_dir / "board.svg").write_text("<svg />", encoding="utf-8")
        return 1

    monkeypatch.setattr(pcb_svg_cmd, "_render_a0_board_outputs", render)
    with caplog.at_level("INFO"):
        result = pcb_svg_cmd._render_pcb_svg_to_output(
            [source],
            output,
            {source.resolve(): object()},  # type: ignore[dict-item]
        )
    assert result == 0
    assert (output / "board.svg").is_file()
    assert caplog.messages[-1] == (
        f"Successfully generated 1 PCB SVG artifact file(s) into {output.resolve()}"
    )


@pytest.mark.parametrize("existing_destination", [False, True])
def test_pcb_svg_command_failure_preserves_destination_and_authored_config_boundary(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    *,
    existing_destination: bool,
) -> None:
    input_file = tmp_path / "failure.kicad_pcb"
    input_file.write_text("(kicad_pcb (version 20240108))", encoding="utf-8")
    output = tmp_path / "published"
    if existing_destination:
        output.mkdir()
        (output / "existing.svg").write_bytes(b"keep\r\nexact\n")

    before = (
        {
            path.relative_to(output).as_posix(): path.read_bytes()
            for path in output.rglob("*")
            if path.is_file()
        }
        if output.exists()
        else None
    )

    def fail(_config: object, _input_file: Path, *, output_dir: Path) -> int:
        output_dir.mkdir(parents=True, exist_ok=True)
        (output_dir / "partial.svg").write_text("partial", encoding="utf-8")
        raise RuntimeError("Python PCB render failed")

    monkeypatch.setattr(pcb_svg_cmd, "_render_a0_board_outputs", fail)
    result = pcb_svg_cmd.cmd_pcb_svg(
        argparse.Namespace(file=input_file, output=output, config=None)
    )

    assert result == 1
    # The board's own <stem>.pcb.svg.config, not a folder pcb.svg.config.
    config_path = input_file.parent / "failure.pcb.svg.config"
    assert config_path.is_file()
    assert not (input_file.parent / pcb_svg_cmd.PCB_SVG_CONFIG_FILENAME).exists()
    assert "kicad_cruncher.pcb_svg.config.a0" in config_path.read_text(encoding="utf-8")
    if before is None:
        assert not output.exists()
    else:
        after = {
            path.relative_to(output).as_posix(): path.read_bytes()
            for path in output.rglob("*")
            if path.is_file()
        }
        assert after == before


def test_design_review_staging_preserves_destination_on_python_failure(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    output = tmp_path / "published"
    output.mkdir()
    (output / "existing.json").write_text("keep", encoding="utf-8")

    def fail(_input: Path, staging: Path, **_kwargs: object) -> object:
        staging.mkdir(parents=True, exist_ok=True)
        (staging / "partial.svg").write_text("partial", encoding="utf-8")
        raise RuntimeError("Python PCB render failed")

    monkeypatch.setattr(design_cmd, "_write_design_review_bundle_staged", fail)
    with pytest.raises(RuntimeError, match="Python PCB render failed"):
        design_cmd.write_design_review_bundle(tmp_path / "input.kicad_pro", output)
    assert (output / "existing.json").read_text(encoding="utf-8") == "keep"
    assert sorted(path.name for path in output.iterdir()) == ["existing.json"]


@pytest.mark.parametrize(
    "publish",
    [pcb_svg_cmd._publish_staged_pcb_svg_tree, design_cmd._publish_design_review_tree],
)
def test_successful_tree_publication_replaces_stale_destination(
    tmp_path: Path,
    publish: Callable[[Path, Path], None],
) -> None:
    staging_parent = tmp_path / "transaction"
    staging = staging_parent / "staging"
    destination = tmp_path / "published"
    staging.mkdir(parents=True)
    destination.mkdir()
    (staging / "new.svg").write_text("new", encoding="utf-8")
    (destination / "stale.svg").write_text("stale", encoding="utf-8")

    publish(staging, destination)

    assert not staging.exists()
    assert sorted(path.name for path in destination.iterdir()) == ["new.svg"]
    assert (destination / "new.svg").read_text(encoding="utf-8") == "new"
