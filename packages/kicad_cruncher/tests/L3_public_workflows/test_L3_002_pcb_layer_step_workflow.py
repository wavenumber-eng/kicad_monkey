"""Public workflow tests for the pcb-layer-step command."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import pytest
from kicad_cruncher.kicad_cruncher_cmd_pcb_layer_step import cmd_pcb_layer_step
from kicad_cruncher.kicad_cruncher_pcb_layer_step import (
    PcbLayerStepOptions,
    _collect_drill_features,
    _collect_layer_features,
    write_default_pcb_layer_step_config,
)
from kicad_cruncher.kicad_cruncher_pcb_layer_step_config import resolve_pcb_layer_selector
from kicad_monkey import KiCadPcb
from kicad_monkey.testing.corpus import real_world_case, real_world_cases

_PROJECT_ROOT = Path(__file__).resolve().parents[2]


def test_public_monkey_cache_recovery_keeps_cruncher_pcb_loading(tmp_path):
    from kicad_cruncher.kicad_cruncher_cmd_pcb_layer_step import _load_kicad_pcb
    source = tmp_path / "cache.kicad_pcb"
    source.write_text('''(kicad_pcb (version 20240108) (generator test)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (37 "F.SilkS" user))
      (footprint "cache" (layer "F.Cu") (at 0 0)
        (fp_text user "X" (at 0 0) (layer "F.SilkS")
          (effects (font (size 1 1))) (render_cache "X" bad))
        (property "Reference" "J1" (at 0 0) (layer "F.SilkS" knockout)
          (effects (font (size 1 1))) (render_cache "J1"))))''', encoding="utf-8")
    board, resolved = _load_kicad_pcb(source, None)
    assert resolved == source.resolve()
    footprint = board.footprints[0]
    assert footprint.fp_texts[0].text == "X" and footprint.fp_texts[0].render_cache_error
    assert footprint.properties[0].knockout and footprint.properties[0].render_cache_error

# Every real_world project with a board.
_LAYER_STEP_PROJECT_CASES = tuple(
    pytest.param(case.project, id=case.key)
    for case in real_world_cases()
    if case.board is not None
)


def _args(project_path: Path, config_path: Path, output_dir: Path) -> argparse.Namespace:
    return argparse.Namespace(
        file=str(project_path),
        output=output_dir,
        config=config_path,
        init_config=False,
        force_config=False,
        pcbdoc=None,
        layer=None,
        thickness_mm=None,
        z_mm=None,
        copper_color=None,
        outline_width_mm=None,
        outline_color=None,
        board_cutout_color=None,
        exclude_poured_polygons=False,
        outline_only=False,
        no_board_outline=False,
        no_board_cutouts=False,
        no_hole_cuts=False,
        drill_hole_mode=None,
        max_boolean_drill_cuts=None,
        drill_hole_color=None,
        drill_plated_hole_color=None,
        drill_non_plated_hole_color=None,
        drill_overlay_thickness_mm=None,
        drill_minimum_diameter_mm=None,
        drill_hole_shape=None,
        drill_ring_width_mm=None,
        drill_plated_ring_shape=None,
        no_fuse=False,
        arc_segments=None,
    )


def _block_geometer(monkeypatch: pytest.MonkeyPatch) -> None:
    """Ensure pcb-layer-step never imports Geometer / OCCT."""
    monkeypatch.setitem(sys.modules, "geometer", None)


def test_pcb_layer_step_uses_effective_pth_flash_layers_but_physical_drill_spans() -> None:
    pcb = KiCadPcb.from_string(
        """(kicad_pcb
          (version 20250830)
          (generator pcbnew)
          (layers
            (0 "F.Cu" signal)
            (2 "In1.Cu" power)
            (4 "In2.Cu" power)
            (31 "B.Cu" signal))
          (net 1 "N")
          (via (at 1 1) (size 0.8) (drill 0.4) (layers "F.Cu" "B.Cu")
            (remove_unused_layers yes) (keep_end_layers no)
            (zone_layer_connections "In2.Cu") (net 1) (uuid "via"))
          (footprint "Test:Policy" (layer "F.Cu") (at 10 10)
            (pad "1" thru_hole circle (at 0 0) (size 1 1) (drill 0.5)
              (layers "F&B.Cu" "*.Mask") (net 1 "N") (uuid "pad"))
            (pad "2" np_thru_hole circle (at 2 0) (size 0.6 0.6) (drill 0.6)
              (layers "*.Mask") (uuid "npth"))))"""
    )
    opts = PcbLayerStepOptions(
        include_tracks=False,
        include_arcs=False,
        include_poured_polygons=False,
        include_regions=False,
    )

    assert _collect_layer_features(pcb, "In1.Cu", opts) == []
    assert [
        feature.kind for feature in _collect_layer_features(pcb, "In2.Cu", opts)
    ] == ["via"]
    assert len(_collect_drill_features(pcb, "In1.Cu", opts)) == 3


@pytest.mark.parametrize("project_path", _LAYER_STEP_PROJECT_CASES)
def test_pcb_layer_step_default_fixture_alignment_outputs_for_public_boards(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    project_path: Path,
) -> None:
    """Verify default fixture-alignment Micro-STEP output on every real_world board."""
    board_key = project_path.stem
    _block_geometer(monkeypatch)
    config_path = tmp_path / "pcb-layer-step.jsonc"
    output_dir = tmp_path / "out"
    write_default_pcb_layer_step_config(config_path)

    rc = cmd_pcb_layer_step(_args(project_path, config_path, output_dir))

    assert rc == 0
    step_path = output_dir / f"{board_key}__fixture_alignment.step"
    manifest_path = output_dir / f"{board_key}__fixture_alignment.json"
    assert step_path.exists()
    assert manifest_path.exists()
    step_text = step_path.read_text(encoding="utf-8")
    assert step_text.startswith("ISO-10303-21;")
    assert "END-ISO-10303-21;" in step_text
    assert "MANIFOLD_SOLID_BREP" in step_text

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    assert manifest["schema"] == "kicad_cruncher.pcb_layer_step.a0"
    assert manifest["backend"] == "micro-step"
    assert manifest["board"] == board_key
    assert manifest["layer"]["json_name"] == "B.Cu"
    assert manifest["coordinate_origin"]["mode"] == "kicad_aux_axis_origin"
    assert "board_outline" in manifest["bodies"]
    assert manifest["counts"]["outline_bodies"] == 1
    assert manifest["solid_count"] >= 1


def test_pcb_layer_step_all_copper_fuses_copper_without_geometer(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Verify all-copper Micro-STEP output fuses copper bodies cleanly with zero Geometer."""
    _block_geometer(monkeypatch)
    config_path = tmp_path / "pcb-layer-step-all-copper.jsonc"
    output_dir = tmp_path / "out"
    copper_color = "#B87333"
    config_path.write_text(
        json.dumps(
            {
                "schema": "kicad_cruncher.pcb_layer_step.config.a0",
                "defaults": {
                    "layer": "bottom",
                    "include_board_outline": False,
                    "include_board_cutouts": False,
                },
                "outputs": [
                    {
                        "name": "all_copper",
                        "output_step": "{board}__all_copper.step",
                        "features": {
                            "defaults": {"color": copper_color},
                            "component_pads": {"mode": "all"},
                            "free_pads": True,
                            "tracks": {
                                "enabled": True,
                                "color": copper_color,
                                "step_body_name": "tracks",
                            },
                            "arcs": True,
                            "polygons": False,
                            "regions": False,
                            "vias": True,
                        },
                        "drills": {"mode": "none"},
                        "fuse_copper": True,
                    }
                ],
            }
        ),
        encoding="utf-8",
    )

    project_path = real_world_case("yoshi_mainboard_A").project
    board_key = project_path.stem
    rc = cmd_pcb_layer_step(_args(project_path, config_path, output_dir))

    assert rc == 0
    step_path = output_dir / f"{board_key}__all_copper.step"
    manifest_path = output_dir / f"{board_key}__all_copper.json"
    assert step_path.exists()
    assert manifest_path.exists()
    step_text = step_path.read_text(encoding="utf-8")
    assert step_text.startswith("ISO-10303-21;")
    assert "MANIFOLD_SOLID_BREP" in step_text

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    assert manifest["backend"] == "micro-step"
    assert "tracks" in manifest["bodies"]
    assert manifest["counts"]["copper_bodies"] >= 1
    assert manifest["counts"]["outline_bodies"] == 0
    assert manifest["solid_count"] >= 1


def test_pcb_layer_step_layer_selector_accepts_common_aliases() -> None:
    """Verify config-compatible layer selectors resolve to KiCad layer tokens."""
    assert resolve_pcb_layer_selector("bottom") == "B.Cu"
    assert resolve_pcb_layer_selector("BOTTOM") == "B.Cu"
    assert resolve_pcb_layer_selector(31) == "B.Cu"
    assert resolve_pcb_layer_selector("top") == "F.Cu"
    assert resolve_pcb_layer_selector(0) == "F.Cu"
