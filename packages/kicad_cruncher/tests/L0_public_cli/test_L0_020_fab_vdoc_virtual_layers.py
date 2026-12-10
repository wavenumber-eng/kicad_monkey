"""L0 CLI tests for kcr fab, kcr vdoc, FabView virtual layers in pcb-svg, and Micro-STEP."""

from __future__ import annotations

import json
from pathlib import Path
from xml.etree import ElementTree as ET

import pytest

from kicad_cruncher._cli import build_parser
from kicad_cruncher.kicad_cruncher_cmd_fab import cmd_fab
from kicad_cruncher.kicad_cruncher_cmd_pcb_layer_step import cmd_pcb_layer_step
from kicad_cruncher.kicad_cruncher_cmd_vdoc import cmd_vdoc
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import compose_pcb_svg
from kicad_cruncher.kicad_cruncher_pcb_svg_config import (
    PCB_SVG_CONFIG_SCHEMA,
    _PcbSvgConfig,
    normalize_layer_token,
)
from kicad_monkey import KiCadPcb

RACK = {
    "id": "L0_020",
    "layer": "L0_public_cli",
    "name": "fab_vdoc_virtual_layers_and_micro_step",
    "description": "Verify kcr fab, kcr vdoc, FabView virtual layers in pcb-svg, and micro-step backend.",
}

_SAMPLE_BOARD = """(kicad_pcb (version 20241229) (generator "pcbnew")
  (general (thickness 1.6))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user "B.Silkscreen")
    (37 "F.SilkS" user "F.Silkscreen")
    (38 "B.Mask" user)
    (39 "F.Mask" user)
    (44 "Edge.Cuts" user)
    (50 "User.1" user)
    (51 "User.2" user)
    (52 "User.3" user)
    (53 "User.4" user)
    (54 "User.5" user)
    (55 "User.6" user)
    (56 "User.7" user)
    (57 "User.8" user)
    (58 "User.9" user)
  )
  (net 0 "")
  (net 1 "VCC")
  (net 2 "GND")
  (gr_rect (start 0 0) (end 40 30) (stroke (width 0.15) (type solid)) (layer "Edge.Cuts") (uuid "o1"))
  (gr_rect (start 28 18) (end 36 26) (stroke (width 0.15) (type solid)) (layer "Edge.Cuts") (uuid "c1"))
  (segment (start 5 10) (end 15 10) (width 0.3) (layer "F.Cu") (net 1) (uuid "s1"))
  (via (at 15 10) (size 0.8) (drill 0.4) (layers "F.Cu" "B.Cu") (net 1) (uuid "v1"))
  (footprint "LED_SMD:LED_0805" (layer "F.Cu") (at 10 8 0) (uuid "fp-d1")
    (property "Reference" "D1" (at 0 -2 0) (layer "F.SilkS") (uuid "p-d1-r"))
    (property "Value" "LED_GREEN" (at 0 2 0) (layer "F.Fab") (uuid "p-d1-v"))
    (property "DIODE_TYPE" "led" (at 0 0 0) (layer "F.Fab") (uuid "p-d1-t"))
    (pad "1" smd rect (at -1 0) (size 0.8 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (uuid "pd-d1-1"))
    (pad "2" smd rect (at 1 0) (size 0.8 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "GND") (uuid "pd-d1-2"))
  )
  (footprint "Capacitor_Tantalum_SMD:CP_EIA-3216" (layer "F.Cu") (at 20 8 0) (uuid "fp-c1")
    (property "Reference" "C1" (at 0 -2 0) (layer "F.SilkS") (uuid "p-c1-r"))
    (property "Value" "10uF Tantalum" (at 0 2 0) (layer "F.Fab") (uuid "p-c1-v"))
    (property "POSITIVE_PAD" "1" (at 0 0 0) (layer "F.Fab") (uuid "p-c1-p"))
    (pad "1" smd rect (at -1.5 0) (size 0.9 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (uuid "pd-c1-1"))
    (pad "2" smd rect (at 1.5 0) (size 0.9 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "GND") (uuid "pd-c1-2"))
  )
  (footprint "Resistor_SMD:R_0805" (layer "F.Cu") (at 10 18 0) (uuid "fp-r1")
    (property "Reference" "R1" (at 0 -2 0) (layer "F.SilkS") (uuid "p-r1-r"))
    (property "Value" "10k" (at 0 2 0) (layer "F.Fab") (uuid "p-r1-v"))
    (pad "1" smd rect (at -1 0) (size 0.8 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (uuid "pd-r1-1"))
    (pad "2" smd rect (at 1 0) (size 0.8 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "GND") (uuid "pd-r1-2"))
  )
  (footprint "Inductor_SMD:L_1210" (layer "F.Cu") (at 20 18 0) (uuid "fp-l1")
    (property "Reference" "L1" (at 0 -2 0) (layer "F.SilkS") (uuid "p-l1-r"))
    (property "Value" "4.7uH" (at 0 2 0) (layer "F.Fab") (uuid "p-l1-v"))
    (property "INDUCTOR_POLARITY_PAD" "1" (at 0 0 0) (layer "F.Fab") (uuid "p-l1-p"))
    (pad "1" smd rect (at -1.5 0) (size 1.0 1.4) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (uuid "pd-l1-1"))
    (pad "2" smd rect (at 1.5 0) (size 1.0 1.4) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "GND") (uuid "pd-l1-2"))
  )
)
"""


def _write_sample(tmp_path: Path) -> Path:
    board = tmp_path / "sample.kicad_pcb"
    board.write_text(_SAMPLE_BOARD, encoding="utf-8")
    return board


def test_kcr_fab_gerbers_ipc2581_pnp_bom_and_micro_step(tmp_path: Path) -> None:
    board = _write_sample(tmp_path)
    out_dir = tmp_path / "fab_out"
    parser = build_parser()
    args = parser.parse_args(
        [
            "fab",
            str(board),
            "-o",
            str(out_dir),
            "--ipc2581",
            "--pnp",
            "--bom",
            "--micro-step",
            "--virtual-layers",
            "CUTOUTS,PIN1_TOP,DIODES_TOP,CAPACITORS_TOP,INDUCTORS_TOP,RESISTORS_TOP",
        ]
    )
    args._invoked_alias = "fab"
    assert cmd_fab(args) == 0

    assert (tmp_path / "fab.jsonc").is_file()
    report_path = out_dir / "sample.fab-report.json"
    assert report_path.is_file()
    report = json.loads(report_path.read_text(encoding="utf-8"))
    assert report["outputs"]["gerbers"]["file_count"] >= 10
    assert (out_dir / "ipc2581" / "sample.cvg").is_file()
    assert len(list((out_dir / "assembly").glob("*.csv"))) == 2
    step_path = out_dir / "step" / "sample__micro.step"
    assert step_path.is_file()
    assert "ISO-10303-21;" in step_path.read_text(encoding="utf-8")


def test_kcr_vdoc_bake_collision_guard_and_clear(tmp_path: Path) -> None:
    board = _write_sample(tmp_path)
    baked = tmp_path / "baked.kicad_pcb"
    parser = build_parser()

    args = parser.parse_args(
        [
            "vdoc",
            str(board),
            "--layers",
            "CUTOUTS,PIN1_TOP,DIODES_TOP",
            "-o",
            str(baked),
        ]
    )
    assert cmd_vdoc(args) == 0
    assert (tmp_path / "sample.vdoc.jsonc").is_file()
    assert baked.is_file()

    # Verify fallback auto-discovery of non-prepended vdoc.jsonc when <stem>.vdoc.jsonc is absent
    (tmp_path / "sample.vdoc.jsonc").unlink()
    plain_cfg = tmp_path / "vdoc.jsonc"
    plain_cfg.write_text(
        json.dumps(
            {
                "schema": "kicad_cruncher.vdoc_config.a0",
                "layer_preset": "user_only",
            }
        ),
        encoding="utf-8",
    )
    fallback_baked = tmp_path / "fallback_baked.kicad_pcb"
    args_fallback = parser.parse_args(
        ["vdoc", str(board), "--layers", "ASSEMBLY_OUTLINES_TOP", "-o", str(fallback_baked)]
    )
    assert cmd_vdoc(args_fallback) == 0
    assert not (tmp_path / "sample.vdoc.jsonc").exists()
    fb_pcb = KiCadPcb.from_file(fallback_baked)
    fb_groups = {g.name: set(g.members) for g in fb_pcb.groups}
    fb_gr = {
        str(g.uuid): g.layer
        for col in (fb_pcb.gr_lines, fb_pcb.gr_arcs, fb_pcb.gr_circles, fb_pcb.gr_polys)
        for g in col
        if getattr(g, "uuid", None)
    }
    assert all(fb_gr[u] == "User.6" for u in fb_groups["Virtual_ASSEMBLY_OUTLINES_TOP"])

    reloaded = KiCadPcb.from_file(baked)
    group_names = {g.name for g in reloaded.groups}
    assert {"Virtual_CUTOUTS", "Virtual_PIN1_TOP", "Virtual_DIODES_TOP"} <= group_names

    # Clear-only removes the baked groups
    clear_args = parser.parse_args(
        [
            "vdoc",
            str(baked),
            "--layers",
            "CUTOUTS,PIN1_TOP,DIODES_TOP",
            "--clear-only",
            "--no-backup",
        ]
    )
    assert cmd_vdoc(clear_args) == 0
    cleared = KiCadPcb.from_file(baked)
    assert not ({g.name for g in cleared.groups} & {"Virtual_CUTOUTS", "Virtual_PIN1_TOP", "Virtual_DIODES_TOP"})


def test_kcr_vdoc_presets_shared_clean_takeover_and_layer_naming(tmp_path: Path) -> None:
    """Verify vdoc presets (fab/fab-outlines/user-only), shared clean engine, and User.N naming."""
    board_path = tmp_path / "dirty_board.kicad_pcb"
    board_path.write_text(
        """(kicad_pcb (version 20241229) (generator "pcbnew")
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (2 "B.Cu" signal)
    (31 "F.CrtYd" user "F.Courtyard")
    (35 "F.Fab" user "Mechanical 12")
    (33 "B.Fab" user "[13] Assembly Top")
    (39 "User.1" user "Top 3D Body")
    (41 "User.2" user "Bottom 3D Body")
    (25 "Edge.Cuts" user)
  )
  (net 0 "")
  (net 1 "VCC")
  (gr_rect (start 0 0) (end 30 20) (stroke (width 0.15) (type solid)) (layer "Edge.Cuts") (uuid "o1"))
  (gr_line (start 1 1) (end 5 1) (stroke (width 0.1) (type solid)) (layer "User.1") (uuid "stale-u1"))
  (footprint "Resistor_SMD:R_0805" (layer "F.Cu") (at 10 10 0) (uuid "fp-r1")
    (property "Reference" "R1" (at 0 0 0) (layer "F.Fab") (uuid "p-r1-ref")
      (effects (font (size 1 1) (thickness 0.15)))
    )
    (property "Value" "10k" (at 0 2 0) (layer "F.Fab") (uuid "p-r1-val")
      (effects (font (size 1 1) (thickness 0.15)))
    )
    (fp_line (start -1 -1) (end 1 1) (stroke (width 0.1) (type solid)) (layer "F.Fab") (uuid "fl-fab"))
    (fp_line (start -2 -2) (end 2 2) (stroke (width 0.05) (type solid)) (layer "F.CrtYd") (uuid "fl-crtyd"))
    (fp_text user "${REFERENCE}" (at 0 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))) (uuid "ft-ref"))
    (pad "1" smd rect (at -1 0) (size 0.8 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (uuid "pd-1"))
    (pad "2" smd rect (at 1 0) (size 0.8 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (uuid "pd-2"))
  )
)
""",
        encoding="utf-8",
    )
    parser = build_parser()

    # 1) Default preset ("user_only"): User.1..User.9 receive dedicated named layers (outlines User.6/7,
    #    designators User.8/9); clean removes legacy F.Fab/User.1 graphics, hides Reference/Value on F.Fab
    #    without deleting them, preserves F.CrtYd, and sets native front/back User.N names.
    baked_default = tmp_path / "baked_default.kicad_pcb"
    args_default = parser.parse_args(["vdoc", str(board_path), "-o", str(baked_default)])
    assert cmd_vdoc(args_default) == 0
    pcb_default = KiCadPcb.from_file(baked_default)

    fp = pcb_default.footprints[0]
    ref_prop = fp.get_property_object("Reference")
    val_prop = fp.get_property_object("Value")
    assert ref_prop is not None and ref_prop.hide is True
    assert val_prop is not None and val_prop.hide is True
    assert not any(line.layer == "F.Fab" for line in fp.fp_lines)
    assert any(line.layer == "F.CrtYd" for line in fp.fp_lines)
    assert not any(t.layer == "F.Fab" for t in fp.fp_texts)
    assert not any(getattr(g, "uuid", None) == "stale-u1" for g in pcb_default.gr_lines)

    from kicad_monkey.kicad_base import LayerType

    layers_by_name = {layer.canonical_name: layer for layer in pcb_default.layers}
    assert layers_by_name["F.Fab"].user_name is None
    assert layers_by_name["F.Fab"].layer_type == LayerType.USER
    assert layers_by_name["B.Fab"].layer_type == LayerType.USER
    assert layers_by_name["F.CrtYd"].user_name == "F.Courtyard"
    assert layers_by_name["User.1"].layer_type == LayerType.USER
    assert layers_by_name["User.1"].user_name == "CUTOUTS"
    assert layers_by_name["User.2"].layer_type == LayerType.FRONT
    assert layers_by_name["User.2"].user_name == "F.Pin1"
    assert layers_by_name["User.3"].layer_type == LayerType.BACK
    assert layers_by_name["User.3"].user_name == "B.Pin1"
    assert layers_by_name["User.4"].layer_type == LayerType.FRONT
    assert layers_by_name["User.4"].user_name == "F.Diodes / Capacitors / Inductors / Resistors"
    assert layers_by_name["User.5"].layer_type == LayerType.BACK
    assert layers_by_name["User.5"].user_name == "B.Diodes / Capacitors / Inductors / Resistors"
    assert layers_by_name["User.6"].layer_type == LayerType.FRONT
    assert layers_by_name["User.6"].user_name == "F.Assembly Outlines"
    assert layers_by_name["User.7"].layer_type == LayerType.BACK
    assert layers_by_name["User.7"].user_name == "B.Assembly Outlines"
    assert layers_by_name["User.8"].layer_type == LayerType.FRONT
    assert layers_by_name["User.8"].user_name == "F.Assembly Designators"
    assert layers_by_name["User.9"].layer_type == LayerType.BACK
    assert layers_by_name["User.9"].user_name == "B.Assembly Designators"

    groups_by_name = {g.name: set(g.members) for g in pcb_default.groups}
    assert "Virtual_ASSEMBLY_OUTLINES_TOP" in groups_by_name
    assert "Virtual_ASSEMBLY_DESIGNATORS_TOP" in groups_by_name
    gr_by_uuid = {
        str(g.uuid): g.layer
        for col in (pcb_default.gr_lines, pcb_default.gr_arcs, pcb_default.gr_circles, pcb_default.gr_polys)
        for g in col
        if getattr(g, "uuid", None)
    }
    assert all(gr_by_uuid[u] == "User.6" for u in groups_by_name["Virtual_ASSEMBLY_OUTLINES_TOP"])
    assert all(gr_by_uuid[u] == "User.8" for u in groups_by_name["Virtual_ASSEMBLY_DESIGNATORS_TOP"])

    # 2) Explicit preset "fab": F.Fab receives BOTH outlines + designators
    baked_fab = tmp_path / "baked_fab.kicad_pcb"
    args_fab = parser.parse_args(
        ["vdoc", str(board_path), "--preset", "fab", "-o", str(baked_fab)]
    )
    assert cmd_vdoc(args_fab) == 0
    pcb_fab = KiCadPcb.from_file(baked_fab)
    fab_groups = {g.name: set(g.members) for g in pcb_fab.groups}
    fab_gr = {
        str(g.uuid): g.layer
        for col in (pcb_fab.gr_lines, pcb_fab.gr_arcs, pcb_fab.gr_circles, pcb_fab.gr_polys)
        for g in col
        if getattr(g, "uuid", None)
    }
    assert all(fab_gr[u] == "F.Fab" for u in fab_groups["Virtual_ASSEMBLY_OUTLINES_TOP"])
    assert all(fab_gr[u] == "F.Fab" for u in fab_groups["Virtual_ASSEMBLY_DESIGNATORS_TOP"])

    # 3) Preset "fab-outlines": outlines on F.Fab, designators pushed to User.6
    baked_outlines = tmp_path / "baked_fab_outlines.kicad_pcb"
    args_outlines = parser.parse_args(
        ["vdoc", str(board_path), "--preset", "fab-outlines", "-o", str(baked_outlines)]
    )
    assert cmd_vdoc(args_outlines) == 0
    pcb_outlines = KiCadPcb.from_file(baked_outlines)
    outlines_groups = {g.name: set(g.members) for g in pcb_outlines.groups}
    outlines_gr = {
        str(g.uuid): g.layer
        for col in (pcb_outlines.gr_lines, pcb_outlines.gr_arcs, pcb_outlines.gr_circles, pcb_outlines.gr_polys)
        for g in col
        if getattr(g, "uuid", None)
    }
    assert all(outlines_gr[u] == "F.Fab" for u in outlines_groups["Virtual_ASSEMBLY_OUTLINES_TOP"])
    assert all(outlines_gr[u] == "User.6" for u in outlines_groups["Virtual_ASSEMBLY_DESIGNATORS_TOP"])
    outlines_layers = {l.canonical_name: l for l in pcb_outlines.layers}
    assert outlines_layers["User.6"].layer_type == LayerType.FRONT
    assert outlines_layers["User.6"].user_name == "F.Assembly Designators"
    assert outlines_layers["User.7"].layer_type == LayerType.BACK
    assert outlines_layers["User.7"].user_name == "B.Assembly Designators"

    # 4) --clean-only cleans without baking Virtual_* groups
    cleaned_only = tmp_path / "cleaned_only.kicad_pcb"
    args_clean_only = parser.parse_args(
        ["vdoc", str(board_path), "--clean-only", "-o", str(cleaned_only)]
    )
    assert cmd_vdoc(args_clean_only) == 0
    pcb_clean_only = KiCadPcb.from_file(cleaned_only)
    assert not any(g.name.startswith("Virtual_") for g in pcb_clean_only.groups)
    assert not any(line.layer == "F.Fab" for line in pcb_clean_only.footprints[0].fp_lines)
    assert pcb_clean_only.footprints[0].get_property_object("Reference").hide is True

    # 5) --no-clean triggers collision refusal on occupied User.1
    blocked_out = tmp_path / "blocked.kicad_pcb"
    args_blocked = parser.parse_args(
        ["vdoc", str(board_path), "--no-clean", "--layers", "CUTOUTS", "-o", str(blocked_out)]
    )
    assert cmd_vdoc(args_blocked) == 1
    assert not blocked_out.exists()


def test_pcb_svg_compositor_renders_fabview_virtual_layers_with_config(tmp_path: Path) -> None:
    board = _write_sample(tmp_path)
    pcb = KiCadPcb.from_file(board)
    cfg = _PcbSvgConfig.from_dict(
        {
            "schema": PCB_SVG_CONFIG_SCHEMA,
            "virtual_layers": {
                "resistors": {"enabled": True, "style": "box"},
                "capacitors": {"enabled": True},
                "inductors": {"enabled": True},
            },
        }
    )
    assert normalize_layer_token("DIODES_TOP") == "DIODES_TOP"
    assert normalize_layer_token("POLARITY_TOP") == "PIN1_TOP"

    composed = compose_pcb_svg(
        pcb,
        [
            "F.Cu",
            "VIRTUAL_CUTOUTS",
            "DIODES_TOP",
            "CAPACITORS_TOP",
            "INDUCTORS_TOP",
            "RESISTORS_TOP",
            "ASSEMBLY_OUTLINES_TOP",
            "PAD_LABELS_TOP",
        ],
        styles=cfg.global_options.styles,
        group_id="test-virtual",
        config=cfg,
    )
    svg_text = ET.tostring(composed.root, encoding="unicode")
    for expected_key in (
        'data-layer-key="CUTOUTS"',
        'data-layer-key="DIODES_TOP"',
        'data-layer-key="CAPACITORS_TOP"',
        'data-layer-key="INDUCTORS_TOP"',
        'data-layer-key="RESISTORS_TOP"',
        'data-layer-key="ASSEMBLY_OUTLINES_TOP"',
        'data-layer-key="PAD_LABELS_TOP"',
    ):
        assert expected_key in svg_text, f"Missing {expected_key} in composed SVG"


def test_pcb_layer_step_micro_step_backend(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    import sys

    # Prove pcb-layer-step never imports Geometer / OCCT.
    monkeypatch.setitem(sys.modules, "geometer", None)

    board = _write_sample(tmp_path)
    out_dir = tmp_path / "step_out"
    parser = build_parser()
    args = parser.parse_args(
        [
            "pcb-layer-step",
            str(board),
            "--layer",
            "F.Cu",
            "-o",
            str(out_dir),
        ]
    )
    assert cmd_pcb_layer_step(args) == 0
    step_files = list(out_dir.glob("*.step"))
    assert len(step_files) == 1
    assert "ISO-10303-21;" in step_files[0].read_text(encoding="utf-8")
    manifests = list(out_dir.glob("*.json"))
    assert len(manifests) == 1
    manifest = json.loads(manifests[0].read_text(encoding="utf-8"))
    assert manifest["schema"] == "kicad_cruncher.pcb_layer_step.a0"
    assert manifest["backend"] == "micro-step"
    assert manifest["solid_count"] >= 1


def test_toon_default_config_aligns_with_acr_preset() -> None:
    import importlib.resources

    raw = (
        importlib.resources.files("kicad_cruncher") / "resources" / "toon.config.json"
    ).read_text(encoding="utf-8")
    cfg = json.loads(raw)
    styles = cfg["global"]["styles"]
    assert styles["board_cutouts"]["hatch"] is False
    assert styles["drills"]["outline"] is True
    assert styles["slots"]["outline"] is True
    assert styles["silkscreen_component_graphics"]["color"] == "contrast"
    assert styles["silkscreen_designators"]["color"] == "contrast"
    assert styles["silkscreen_board_graphics"]["color"] == "contrast"
    for view in cfg["views"]:
        layers = view["layers"]
        assert layers.index("BOARD_OUTLINE") < layers.index("DRILLS")
        assert layers.index("BOARD_OUTLINE") < layers.index("SLOTS")


def test_pcb_svg_default_config_and_overhanging_hlr_not_clipped(tmp_path: Path) -> None:
    import xml.etree.ElementTree as ET

    from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import cmd_pcb_svg
    from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig

    cfg = _PcbSvgConfig.default()
    assert cfg.global_options.styles["illustration"]["opacity"] == 0.25
    assert [v.name for v in cfg.views] == [
        "top_assy_view",
        "bottom_assy_view",
        "top_diode_view",
        "bottom_diode_view",
    ]

    board = tmp_path / "overhang.kicad_pcb"
    board.write_text(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user)
    (37 "F.SilkS" user)
    (44 "Edge.Cuts" user)
  )
  (gr_rect (start 0 0) (end 20 10)
    (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
  (footprint "Connector:USB_Overhang" (layer "F.Cu") (at 20 5)
    (property "Reference" "J1" (at 0 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu"))
    (pad "2" smd rect (at 8 0) (size 2 2) (layers "F.Cu"))
  )
  (footprint "Connector:USB_Overhang_Bot" (layer "B.Cu") (at 20 5)
    (property "Reference" "J2" (at 0 0 0) (layer "B.SilkS"))
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "B.Cu"))
    (pad "2" smd rect (at 8 0) (size 2 2) (layers "B.Cu"))
  )
  (footprint "Diode_SMD:D_0603" (layer "F.Cu") (at 5 5)
    (property "Reference" "D1" (at 0 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
    (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu"))
  )
)
""",
        encoding="utf-8",
    )
    hlr_cfg = tmp_path / "hlr_only.pcb.svg.config"
    payload = cfg.to_dict()
    payload["views"] = [
        {
            "name": "top_hlr_only",
            "enabled": True,
            "output_svg": "views/{board}__top_hlr_only.svg",
            "layers": ["BOARD_OUTLINE", "ASSEMBLY_HLR_TOP"],
            "assembly_hlr_mode": "pad_bounds",
            "mirror": False,
        },
        {
            "name": "bottom_hlr_only",
            "enabled": True,
            "output_svg": "views/{board}__bottom_hlr_only.svg",
            "layers": ["BOARD_OUTLINE", "ASSEMBLY_HLR_BOTTOM"],
            "assembly_hlr_mode": "pad_bounds",
            "mirror": True,
        },
        {
            "name": "top_diode_view",
            "enabled": True,
            "output_svg": "views/{board}__top_diode_view.svg",
            "layers": ["BOARD_OUTLINE", "F.Cu", "DIODES_TOP"],
            "mirror": False,
        },
    ]
    hlr_cfg.write_text(json.dumps(payload, indent=2), encoding="utf-8")

    out_dir = tmp_path / "out"
    parser = build_parser()
    args = parser.parse_args(
        ["pcb-svg", str(board), "--config", str(hlr_cfg), "-o", str(out_dir), "--no-cache"]
    )
    assert cmd_pcb_svg(args) == 0

    # Board is 20x10 with 1mm margin (initial width ~22mm). J1/J2 pad 2 reaches x=29 (width ~30mm).
    top_svg = (out_dir / "views" / "overhang__top_hlr_only.svg").read_text(encoding="utf-8")
    top_vb = [float(v) for v in ET.fromstring(top_svg).attrib["viewBox"].split()]
    assert top_vb[2] > 27.0, f"Top viewBox clipped overhanging connector: {top_vb}"

    bot_svg = (out_dir / "views" / "overhang__bottom_hlr_only.svg").read_text(encoding="utf-8")
    bot_root = ET.fromstring(bot_svg)
    bot_vb = [float(v) for v in bot_root.attrib["viewBox"].split()]
    assert bot_root.attrib.get("data-mirror-x") == "true"
    assert bot_vb[2] > 27.0, f"Mirrored bottom viewBox clipped overhanging connector: {bot_vb}"

    diode_svg = (out_dir / "views" / "overhang__top_diode_view.svg").read_text(encoding="utf-8")
    assert 'data-layer-key="DIODES_TOP"' in diode_svg


def test_pcb_svg_silkscreen_and_physical_style_visibility_color_and_opacity() -> None:
    import xml.etree.ElementTree as ET

    from kicad_monkey.kicad_pcb import KiCadPcb

    from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import (
        PcbSvgCompositionRenderCache,
        render_pcb_svg_composition,
    )
    from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig

    pcb = KiCadPcb.from_string(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user)
    (37 "F.SilkS" user)
    (38 "B.Mask" user)
    (39 "F.Mask" user)
    (41 "F.Paste" user)
    (44 "Edge.Cuts" user)
  )
  (gr_rect (start 0 0) (end 20 10)
    (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts") (uuid "edge-1"))
  (gr_rect (start 15 1) (end 19 4)
    (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts") (uuid "cutout-1"))
  (gr_line (start 1 1) (end 4 1)
    (stroke (width 0.15) (type solid)) (layer "F.SilkS") (uuid "board-silk-line"))
  (gr_text "BOARD_TXT" (at 3 3 0) (layer "F.SilkS") (uuid "board-silk-text")
    (effects (font (size 1 1) (thickness 0.15))))
  (zone (net 0) (net_name "") (layer "F.SilkS") (uuid "board-silk-zone")
    (polygon (pts (xy 1 5) (xy 4 5) (xy 4 8) (xy 1 8)))
    (filled_polygon (layer "F.SilkS") (pts (xy 1 5) (xy 4 5) (xy 4 8) (xy 1 8))))
  (footprint "Pkg:U_Test" (layer "F.Cu") (at 10 5) (uuid "fp-u1")
    (property "Reference" "U1" (at 0 -2 0) (layer "F.SilkS") (uuid "u1-ref")
      (effects (font (size 1 1) (thickness 0.15))))
    (fp_text user "COMP_NOTE" (at 0 2 0) (layer "F.SilkS") (uuid "u1-user")
      (effects (font (size 0.8 0.8) (thickness 0.12))))
    (fp_line (start -1 -1) (end 1 -1)
      (stroke (width 0.12) (type solid)) (layer "F.SilkS") (uuid "u1-silk-line"))
    (fp_line (start -1 1) (end 1 1)
      (stroke (width 0.2) (type solid)) (layer "F.Cu") (uuid "u1-cu-line"))
    (fp_rect (start -2 -2) (end -1 -1)
      (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts") (uuid "u1-edge-rect"))
    (pad "1" smd rect (at 0 0) (size 1.2 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (uuid "u1-pad1"))
  )
)
"""
    )

    cfg = _PcbSvgConfig.default()
    top_assy = next(v for v in cfg.views if v.name == "top_assy_view")
    assy_styles = cfg.resolved_styles_for_view(top_assy)
    render_cache = PcbSvgCompositionRenderCache(pcb)

    # 1. Default top_assy_view (even with a footprint that owns an Edge.Cuts graphic!):
    #    board silkscreen (#AAAAAA) kept; component graphics & designators hidden;
    #    copper fp_line (#EEEEEE) and SMD pad (#DDDDDD) preserved; dashed cutout emitted.
    composed = render_pcb_svg_composition(
        pcb,
        ["BOARD_OUTLINE", "BOARD_CUTOUTS", "F.Cu", "F.SilkS"],
        styles=assy_styles,
        group_id="test-assy-silk",
        config=cfg,
        render_cache=render_cache,
    ).svg_text
    root = ET.fromstring(composed)
    ns = "{http://www.w3.org/2000/svg}"

    def by_uuid(tree: ET.Element, uid: str) -> list[ET.Element]:
        return [el for el in tree.iter() if el.get("data-uuid") == uid]

    assert 'stroke-dasharray="0.5 0.5"' in composed

    # Board silkscreen line, text, and zone must all be present and colored #AAAAAA.
    for uid in ("board-silk-line", "board-silk-text", "board-silk-zone"):
        nodes = by_uuid(root, uid)
        assert nodes, f"Expected board silkscreen {uid} to remain visible"
        paints = {
            p
            for node in nodes
            for el in node.iter()
            for p in (el.get("fill"), el.get("stroke"))
            if p and p != "none"
        }
        assert paints == {"#AAAAAA"}, f"Expected #AAAAAA for {uid}, got {paints}"

    # Footprint silkscreen graphic, designator, and non-designator text must all be hidden.
    for uid in ("u1-ref", "u1-user", "u1-silk-line"):
        assert not by_uuid(root, uid), f"Expected {uid} to be hidden on default assy view"

    # Copper graphic inside the footprint must NOT be misclassified as silkscreen or board_outline.
    cu_lines = by_uuid(root, "u1-cu-line")
    assert cu_lines, "Expected footprint F.Cu graphic to remain visible"
    cu_paints = {
        p
        for node in cu_lines
        for el in node.iter()
        for p in (el.get("fill"), el.get("stroke"))
        if p and p != "none"
    }
    assert cu_paints == {"#EEEEEE"}, f"Expected #EEEEEE copper paint, got {cu_paints}"

    # 2. Enabling all 3 silkscreen styles on the SAME render_cache honors distinct colors + opacity.
    custom_styles = {
        **assy_styles,
        "silkscreen_board_graphics": {"enabled": True, "color": "#AAAAAA", "opacity": 0.4},
        "silkscreen_designators": {"enabled": True, "color": "#112233", "opacity": 0.6},
        "silkscreen_component_graphics": {"enabled": True, "color": "#445566", "opacity": 0.8},
    }
    composed_all = render_pcb_svg_composition(
        pcb,
        ["F.SilkS"],
        styles=custom_styles,
        group_id="test-all-silk",
        config=cfg,
        render_cache=render_cache,
    ).svg_text
    root_all = ET.fromstring(composed_all)
    for uid, color, op in (
        ("board-silk-line", "#AAAAAA", "0.4"),
        ("board-silk-zone", "#AAAAAA", "0.4"),
        ("u1-ref", "#112233", "0.6"),
        ("u1-user", "#445566", "0.8"),
        ("u1-silk-line", "#445566", "0.8"),
    ):
        nodes = by_uuid(root_all, uid)
        assert nodes, f"Expected {uid} when enabled"
        drawables = [
            el
            for node in nodes
            for el in node.iter()
            if el.tag.startswith(ns) and el.tag[len(ns) :] != "g"
        ]
        assert drawables, f"Expected drawable shapes for {uid}"
        paints = {
            p for el in drawables for p in (el.get("fill"), el.get("stroke")) if p and p != "none"
        }
        opacities = {
            o
            for el in drawables
            for o in (el.get("fill-opacity"), el.get("stroke-opacity"))
            if o is not None
        }
        assert paints == {color}, f"{uid}: got {paints}"
        assert opacities == {op}, f"{uid}: got {opacities}"

    # 3. Disabling smd_pads hides copper pads but preserves F.Mask film AND F.Paste pads.
    no_pads = {**assy_styles, "smd_pads": {"enabled": False, "color": "#DDDDDD"}}
    composed_mask = render_pcb_svg_composition(
        pcb,
        ["BOARD_OUTLINE", "F.Cu", "SOLDERMASK_FILM_TOP"],
        styles=no_pads,
        group_id="test-mask-no-pads",
        config=cfg,
        render_cache=render_cache,
    ).svg_text
    root_mask = ET.fromstring(composed_mask)
    mask_el = next(el for el in root_mask.iter(f"{ns}mask") if el.get("id") == "soldermask-top")
    assert by_uuid(mask_el, "u1-pad1"), "Soldermask film must retain pad aperture when smd_pads=false"
    outside_defs = [
        el
        for child in root_mask
        if child.tag != f"{ns}defs"
        for el in child.iter()
        if el.get("data-uuid") == "u1-pad1"
    ]
    assert not outside_defs, "Disabled smd_pads must be pruned from F.Cu"

    composed_paste = render_pcb_svg_composition(
        pcb,
        ["F.Paste"],
        styles=no_pads,
        group_id="test-paste-no-pads",
        config=cfg,
        render_cache=render_cache,
    ).svg_text
    assert by_uuid(ET.fromstring(composed_paste), "u1-pad1"), (
        "Disabled smd_pads must not hide F.Paste apertures"
    )
