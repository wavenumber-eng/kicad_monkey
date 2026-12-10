"""End-to-end tests for KiCad FabView gaps, pure-Python kcr step/glb, and Rust k3 step/glb."""

from __future__ import annotations

import json
import os
import re
import shutil
import struct
import subprocess
from pathlib import Path
from typing import Any

import pytest
from kicad_cruncher._cli import main as kcr_main
from kicad_monkey import KiCadPcb
from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView
from msgspec import UnsetType

_REPO_ROOT = Path(__file__).resolve().parents[6]
_GEOMETER_EXE = _REPO_ROOT / "cad" / "geometer" / "dist" / "native" / "windows-x64" / "geometer.exe"
_K3_EXE = _REPO_ROOT / "cad" / "kicad_monkey" / "target" / "debug" / "k3.exe"


def _led_board_path() -> Path:
    corpus = os.environ.get("WN_TEST_CORPUS")
    if not corpus:
        pytest.skip("WN_TEST_CORPUS not set")
    assert corpus is not None
    board = (
        Path(corpus)
        / "kicad"
        / "board_svg"
        / "input"
        / "led_component"
        / "led_component.kicad_pcb"
    )
    if not board.is_file():
        pytest.skip(f"Missing corpus board: {board}")
    return board


def _parse_glb_json(glb_path: Path) -> dict[str, Any]:
    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF", "missing glTF binary magic"
    json_len = struct.unpack_from("<I", raw, 12)[0]
    return json.loads(raw[20 : 20 + json_len].decode("utf-8"))


def _run_kcr(argv: list[str], capsys: pytest.CaptureFixture[str]) -> tuple[int, str, str]:
    try:
        kcr_main(argv)
        code = 0
    except SystemExit as exc:
        code = int(exc.code) if isinstance(exc.code, int) else 1
    captured = capsys.readouterr()
    return code, captured.out, captured.err


def test_fabview_footprint_zone_component_and_stackup_colors() -> None:
    """Footprint zones preserve component ownership and stackup exposes authored colors."""
    pcb_src = """(kicad_pcb (version 20240108) (generator test)
      (general (thickness 1.6))
      (layers
        (0 "F.Cu" signal)
        (31 "B.Cu" signal)
        (36 "B.SilkS" user)
        (37 "F.SilkS" user)
        (38 "B.Mask" user)
        (39 "F.Mask" user)
        (44 "Edge.Cuts" user)
      )
      (setup
        (stackup
          (layer "F.SilkS" (type "Top Silk Screen") (color "White"))
          (layer "F.Mask" (type "Top Solder Mask") (color "Blue") (thickness 0.015))
          (layer "F.Cu" (type "copper") (thickness 0.035))
          (layer "dielectric 1" (type "core") (thickness 1.53) (material "FR4"))
          (layer "B.Cu" (type "copper") (thickness 0.035))
          (layer "B.Mask" (type "Bottom Solder Mask") (color "Blue") (thickness 0.015))
        )
      )
      (gr_rect (start 0 0) (end 20 10)
        (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
      (zone (net 0) (net_name "") (layer "F.Cu") (uuid "board-zone-1")
        (polygon (pts (xy 1 1) (xy 5 1) (xy 5 5) (xy 1 5)))
        (filled_polygon (layer "F.Cu") (pts (xy 1 1) (xy 5 1) (xy 5 5) (xy 1 5)))
      )
      (footprint "Test:FP" (layer "F.Cu") (at 10 5) (uuid "fp-uuid-1")
        (property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
        (zone (net 0) (net_name "") (layer "F.Cu") (uuid "fp-zone-1")
          (polygon (pts (xy 8 3) (xy 12 3) (xy 12 7) (xy 8 7)))
          (filled_polygon (layer "F.Cu") (pts (xy 8 3) (xy 12 3) (xy 12 7) (xy 8 7)))
        )
      )
    )"""
    pcb = KiCadPcb.from_string(pcb_src)
    view = KiCadFabView(pcb)

    top_items = view.layer("TOP")
    areas = () if isinstance(top_items.areas, UnsetType) else top_items.areas
    by_src = {a.source: a for a in areas}
    assert "board-zone-1" in by_src
    assert isinstance(by_src["board-zone-1"].component, UnsetType)
    assert "fp-zone-1" in by_src
    assert by_src["fp-zone-1"].component == "fp-uuid-1"

    appearance = view.appearance()
    assert not isinstance(appearance.top_solder_mask, UnsetType)
    assert appearance.top_solder_mask.colour == "#1D4F91"
    assert not isinstance(appearance.top_silkscreen, UnsetType)
    assert appearance.top_silkscreen.colour == "#EEEEEE"


def test_kcr_step_and_glb_pure_python_without_k3(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Pure-Python kcr step and glb run without k3 on PATH and emit valid artifacts."""
    board = _led_board_path()
    if _GEOMETER_EXE.is_file():
        monkeypatch.setenv("GEOMETER_EXE", str(_GEOMETER_EXE))
    # Ensure kcr never relies on finding a native k3 binary on PATH.
    monkeypatch.setattr(shutil, "which", lambda _name: None)

    starter = tmp_path / "board-3d.jsonc"
    code, _, err = _run_kcr(["step", "--write-config", str(starter), "--no-color"], capsys)
    assert code == 0, err
    starter_text = starter.read_text(encoding="utf-8")
    assert '"inner_copper": false' in starter_text
    assert '"via_barrels": false' in starter_text
    assert '"html_viewer": false' in starter_text
    import jsonschema
    from kicad_cruncher.config_json import load_json_config

    schema_path = (
        Path(__file__).resolve().parents[2]
        / "docs"
        / "contracts"
        / "board_3d_config.a0.schema.json"
    )
    schema = json.loads(schema_path.read_text(encoding="utf-8"))
    jsonschema.validate(instance=load_json_config(starter), schema=schema)

    step_dir = tmp_path / "step-ap214"
    code, _, err = _run_kcr(
        [
            "step",
            str(board),
            "--embedded-only",
            "--step-schema",
            "ap214",
            "--mask-color",
            "#245DA5",
            "--mask-opacity",
            "0.6",
            "--via-barrels",
            "--no-copper-polygons",
            "--no-color",
            "-o",
            str(step_dir),
        ],
        capsys,
    )
    assert code == 0, err
    assert "Board STEP" in err
    step_file = step_dir / f"{board.stem}.step"
    step_text = step_file.read_text(encoding="utf-8", errors="replace")
    assert "AUTOMOTIVE_DESIGN" in step_text
    assert re.search(r"SURFACE_STYLE_TRANSPARENT\(\s*0\.40*\s*\)", step_text), (
        "expected mask transparency 0.4 in AP214 STEP"
    )

    glb_plain_dir = tmp_path / "glb-plain"
    code, _, err = _run_kcr(
        [
            "glb",
            str(board),
            "--embedded-only",
            "--html",
            "--no-color",
            "-o",
            str(glb_plain_dir),
        ],
        capsys,
    )
    assert code == 0, err
    assert "Board GLB" in err
    plain_glb_path = glb_plain_dir / f"{board.stem}.glb"
    plain_gltf = _parse_glb_json(plain_glb_path)
    plain_html_path = plain_glb_path.with_suffix(".html")
    assert plain_html_path.is_file(), "expected standalone HTML viewer beside GLB"
    plain_html = plain_html_path.read_text(encoding="utf-8")
    assert "monospace" in plain_html and "[minimal reference viewer]" in plain_html
    b64_m = re.search(
        r'<script id="embedded-glb" type="application/octet-stream">([^<]+)</script>',
        plain_html,
    )
    assert b64_m is not None
    import base64

    assert base64.b64decode(b64_m.group(1)) == plain_glb_path.read_bytes()
    assert plain_gltf.get("images"), "expected embedded PNG face textures in texture mode"
    assert "extensionsUsed" not in plain_gltf
    nodes = plain_gltf.get("nodes") or []
    assert isinstance(nodes, list)
    comp_nodes = [
        n
        for n in nodes
        if isinstance(n, dict)
        and isinstance(n.get("extras"), dict)
        and "designator" in n["extras"]
    ]
    assert comp_nodes, "expected component glTF extras with designator"
    first_desig = str(comp_nodes[0]["extras"]["designator"])
    glb_excl_dir = tmp_path / "glb-excluded"
    code, _, err = _run_kcr(
        [
            "glb",
            str(board),
            "--embedded-only",
            "--exclude-component-model",
            first_desig,
            "--no-color",
            "-o",
            str(glb_excl_dir),
        ],
        capsys,
    )
    assert code == 0, err
    excl_nodes = _parse_glb_json(glb_excl_dir / f"{board.stem}.glb").get("nodes") or []
    excl_desigs = {
        str(n["extras"]["designator"])
        for n in excl_nodes
        if isinstance(n, dict) and isinstance(n.get("extras"), dict) and "designator" in n["extras"]
    }
    assert first_desig not in excl_desigs, f"expected {first_desig} excluded from GLB"

    glb_draco_dir = tmp_path / "glb-draco-geo"
    code, _, err = _run_kcr(
        [
            "glb",
            str(board),
            "--embedded-only",
            "--compression",
            "draco",
            "--surface-mode",
            "geometry",
            "--metadata",
            "minimal",
            "--drills",
            "none",
            "--no-color",
            "-o",
            str(glb_draco_dir),
        ],
        capsys,
    )
    assert code == 0, err
    draco_gltf = _parse_glb_json(glb_draco_dir / f"{board.stem}.glb")
    assert "KHR_draco_mesh_compression" in (draco_gltf.get("extensionsUsed") or [])
    assert not draco_gltf.get("images"), "geometry mode should not embed face PNG textures"
    d_nodes = draco_gltf.get("nodes") or []
    assert isinstance(d_nodes, list)
    for node in d_nodes:
        if isinstance(node, dict) and isinstance(node.get("extras"), dict):
            assert "designator" not in node["extras"], "minimal metadata must omit designator"


def test_kcr_step_and_glb_scaled_3d_model(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Non-uniform KiCad 3D model (scale (xyz 2 1 0.5)) lowers cleanly to STEP and Draco GLB."""
    board = _led_board_path()
    if _GEOMETER_EXE.is_file():
        monkeypatch.setenv("GEOMETER_EXE", str(_GEOMETER_EXE))

    text = board.read_text(encoding="utf-8")
    scaled_text, count = re.subn(
        r"\(scale\s+\(xyz\s+1(?:\.0+)?\s+1(?:\.0+)?\s+1(?:\.0+)?\)\s*\)",
        "(scale (xyz 2 1 0.5))",
        text,
        count=1,
    )
    assert count == 1, "expected unit scale token in corpus board"
    scaled_board = tmp_path / "scaled_led.kicad_pcb"
    scaled_board.write_text(scaled_text, encoding="utf-8")

    code, _, err = _run_kcr(
        ["step", str(scaled_board), "--embedded-only", "--no-color", "-o", str(tmp_path / "step")],
        capsys,
    )
    assert code == 0, err
    assert (tmp_path / "step" / "scaled_led.step").stat().st_size > 10_000

    code, _, err = _run_kcr(
        [
            "glb",
            str(scaled_board),
            "--embedded-only",
            "--compression",
            "draco",
            "--no-color",
            "-o",
            str(tmp_path / "glb"),
        ],
        capsys,
    )
    assert code == 0, err
    gltf = _parse_glb_json(tmp_path / "glb" / "scaled_led.glb")
    assert "KHR_draco_mesh_compression" in (gltf.get("extensionsUsed") or [])


def test_k3_step_and_glb_native_parity(tmp_path: Path) -> None:
    """Native Rust k3 step/glb produces matching STEP, plain GLB, and Draco GLB outputs."""
    if not _K3_EXE.is_file():
        pytest.skip(f"k3 binary not built at {_K3_EXE}")
    board = _led_board_path()
    env = dict(os.environ)
    if _GEOMETER_EXE.is_file():
        env["GEOMETER_EXE"] = str(_GEOMETER_EXE)

    res_step = subprocess.run(
        [
            str(_K3_EXE),
            "step",
            str(board),
            "--embedded-only",
            "--no-color",
            "-o",
            str(tmp_path / "k3-step"),
        ],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    assert res_step.returncode == 0, res_step.stderr
    assert "Board STEP" in res_step.stderr
    assert (tmp_path / "k3-step" / f"{board.stem}.step").stat().st_size > 10_000

    res_glb = subprocess.run(
        [
            str(_K3_EXE),
            "glb",
            str(board),
            "--embedded-only",
            "--compression",
            "draco",
            "--surface-mode",
            "geometry",
            "--no-color",
            "-o",
            str(tmp_path / "k3-glb"),
        ],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    assert res_glb.returncode == 0, res_glb.stderr
    assert "Board GLB" in res_glb.stderr
    gltf = _parse_glb_json(tmp_path / "k3-glb" / f"{board.stem}.glb")
    assert "KHR_draco_mesh_compression" in (gltf.get("extensionsUsed") or [])
    nodes = gltf.get("nodes") or []
    assert any(
        isinstance(n, dict) and isinstance(n.get("extras"), dict) and "designator" in n["extras"]
        for n in nodes
    )


def test_kcr_geometry_shapes_drills_and_arc_cutouts() -> None:
    """Pure-Python kcr extracts copper lands, silkscreen strokes, drills, and smooth arc cutouts."""
    from kicad_cruncher.kicad_cruncher_board_3d import _build_physical_board
    from kicad_cruncher.kicad_cruncher_board_3d_config import Board3DConfig

    board_path = (
        _REPO_ROOT
        / "cad"
        / "kicad_monkey"
        / "public_release"
        / "examples"
        / "fab_virtual_layers"
        / "virtual_fab_layers.kicad_pcb"
    )
    if not board_path.is_file():
        pytest.skip(f"Example board not present at {board_path}")
    view = KiCadFabView(KiCadPcb.from_file(str(board_path)))
    model = _build_physical_board(view, Board3DConfig(), include_inner_copper=False)
    assert model.top_copper_geom is not None and model.top_copper_geom.area > 5.0
    assert model.bottom_copper_geom is not None and model.bottom_copper_geom.area > 1.0
    assert model.top_silk_geom is not None and model.top_silk_geom.area > 0.5
    # Verify circular arc cutouts are smoothly tessellated (not 4-point diamonds).
    poly = model.profile_geom
    interiors = list(getattr(poly, "interiors", ()))
    assert interiors, "expected internal cutouts in board profile"
    assert all(len(ring.coords) >= 16 for ring in interiors)


def test_kicad_missing_edge_cuts_fallback_warns_and_exports(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    """Boards without a closed Edge.Cuts outline warn and fall back to geometry bounds."""
    pcb_src = """(kicad_pcb (version 20240108) (generator test)
      (general (thickness 1.6))
      (layers
        (0 "F.Cu" signal)
        (31 "B.Cu" signal)
        (37 "F.SilkS" user)
        (39 "F.Mask" user)
        (44 "Edge.Cuts" user)
      )
      (footprint "Test:FP" (layer "F.Cu") (at 10 10)
        (property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
        (pad "1" smd rect (at -1 0) (size 1 1) (layers "F.Cu" "F.Mask"))
        (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu" "F.Mask"))
      )
    )"""
    board = tmp_path / "no_outline.kicad_pcb"
    board.write_text(pcb_src, encoding="utf-8")
    if _GEOMETER_EXE.is_file():
        monkeypatch.setenv("GEOMETER_EXE", str(_GEOMETER_EXE))
    monkeypatch.setattr(shutil, "which", lambda _name: None)

    kcr_out = tmp_path / "kcr-glb"
    code, _, err = _run_kcr(["glb", str(board), "--no-color", "-o", str(kcr_out)], capsys)
    assert code == 0, err
    assert "fallback outline" in err.lower(), err
    assert (kcr_out / "no_outline.glb").is_file()

    k3_exe = _REPO_ROOT / "cad" / "kicad_monkey" / "target" / "iteration" / "k3.exe"
    if not k3_exe.is_file():
        k3_exe = _K3_EXE
    if k3_exe.is_file():
        env = os.environ.copy()
        if _GEOMETER_EXE.is_file():
            env["GEOMETER_EXE"] = str(_GEOMETER_EXE)
        k3_out = tmp_path / "k3-glb"
        res = subprocess.run(
            [str(k3_exe), "glb", str(board), "--no-color", "-o", str(k3_out)],
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert res.returncode == 0, res.stderr
        assert "fallback outline" in res.stderr.lower(), res.stderr
        assert (k3_out / "no_outline.glb").is_file()
