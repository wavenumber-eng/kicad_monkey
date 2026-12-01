"""Focused Python Toon source policy, config, transaction and cache checks."""

from __future__ import annotations

import argparse
import json
import math
import re
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from xml.etree import ElementTree as ET

import geometer as g
import pytest
from kicad_cruncher.kicad_cruncher_cache import KcrCache
from kicad_cruncher.kicad_cruncher_cmd_toon import default_config, register_parser, write_toon
from kicad_cruncher.kicad_cruncher_geometer_workers import GeometerWorkers
from kicad_cruncher.kicad_cruncher_pcb_board_occlusion import BoardVisibility, capsule
from kicad_cruncher.kicad_cruncher_pcb_designator_layout import fit_label
from kicad_cruncher.kicad_cruncher_pcb_illustration import ModelJob, model_request
from kicad_cruncher.kicad_cruncher_pcb_model_pose import (
    _matrix_multiply,
    _rotation_z_matrix,
    kicad_model_local_pose,
)
from kicad_monkey import KiCadPcb, pcb_setup_policy
from kicad_monkey.testing.synthetics import synthetic_case
from shapely.geometry import Point, box

TOON_PROJECTION = synthetic_case("toon", "projection")
VECTORS = json.loads((TOON_PROJECTION / "visibility.json").read_text())
OUTLINE = '(gr_rect (start 0 0) (end 20 10) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))'  # noqa: E501


def board(extra="", setup=""):
    return KiCadPcb.from_string(
        f"(kicad_pcb (version 20260101) (general (thickness 1.6)) (setup {setup}) {OUTLINE} {extra})"  # noqa: E501
    )


def args(*values):
    parser = argparse.ArgumentParser()
    subs = parser.add_subparsers()
    register_parser(subs)
    return parser.parse_args(["toon", *map(str, values)])


@pytest.mark.parametrize("case", VECTORS["tenting"])
def test_both_ends_must_be_open_with_inherited_override(case):
    local = f"(tenting (back {'yes' if case['back'] else 'no'}))"
    pcb = board(
        f'(via (at 5 5) (size 1) (drill 0.5) (layers "F.Cu" "B.Cu") {local})',
        f"(tenting (front {'yes' if case['front'] else 'no'}) (back yes))",
    )
    domain = BoardVisibility.build(pcb, (0, 0))
    assert domain.qualified
    assert domain.material.covers(Point(5, 5)) is not case["open"]


@pytest.mark.parametrize("treatment", ["filling", "capping", "plugging", "covering"])
def test_inherited_closure_and_explicit_false(treatment):
    paired = treatment in {"plugging", "covering"}
    setup = f"({treatment} (front yes))" if paired else f"({treatment} yes)"
    via = '(via (at 5 5) (size 1) (drill 0.5) (layers "F.Cu" "B.Cu") (tenting (front no) (back no)) {policy})'  # noqa: E501
    closed = board(via.format(policy=""), setup)
    assert pcb_setup_policy(closed, treatment, "front" if paired else None) is True
    assert BoardVisibility.build(closed, (0, 0)).material.covers(Point(5, 5))
    policy = f"({treatment} (front no))" if paired else f"({treatment} no)"
    opened = board(via.format(policy=policy), setup)
    before = opened.to_string()
    assert not BoardVisibility.build(opened, (0, 0)).material.covers(Point(5, 5))
    assert opened.to_string() == before


def test_unknown_via_policy_and_blind_hole_do_not_prove_through_opening():
    pcb = board(
        '(via (at 5 5) (size 1) (drill .5) (layers "F.Cu" "B.Cu")) (via blind (at 8 5) (size 1) (drill .5) (layers "F.Cu" "In1.Cu") (tenting (front no) (back no)))'  # noqa: E501
    )
    domain = BoardVisibility.build(pcb, (0, 0))
    assert domain.warnings and domain.material.covers(Point(5, 5))
    assert domain.material.covers(Point(8, 5)) and domain.substrate.covers(Point(8, 5))


def test_slot_capsule_offset_mask_and_nested_multiple_profiles():
    pcb = board(
        '(gr_rect (start 2 2) (end 18 8) (stroke (width .1) (type solid)) (fill none) (layer "Edge.Cuts")) (gr_rect (start 30 0) (end 32 2) (stroke (width .1) (type solid)) (fill none) (layer "Edge.Cuts"))'  # noqa: E501
    )
    domain = BoardVisibility.build(pcb, (0, 0))
    assert (
        domain.qualified
        and not domain.material.covers(Point(10, 5))
        and domain.material.covers(Point(31, 1))
    )
    slot = capsule(4, 2)
    assert slot.covers(Point(1.8, 0.5))  # A capsule contains this; an ellipse does not.
    assert not slot.covers(Point(1.99, 0.8))
    pcb = board(
        '(footprint "P" (layer "F.Cu") (at 10 5 90) (pad "1" thru_hole oval (at 0 0 90) (size 5 3) (drill oval 4 2 (offset .5 0)) (layers "*.Cu" "*.Mask")))'  # noqa: E501
    )
    assert not BoardVisibility.build(pcb, (0, 0)).material.covers(Point(10, 5))
    pcb.footprints[0].solder_mask_margin = -2
    assert BoardVisibility.build(pcb, (0, 0)).material.covers(Point(10, 5))


def test_incomplete_profile_falls_back_and_footprint_profile_is_transformed():
    pcb = board(
        '(gr_line (start 7 7) (end 8 7) (stroke (width .1) (type solid)) (layer "Edge.Cuts"))'
    )
    assert not BoardVisibility.build(pcb, (0, 0)).qualified
    pcb = board(
        '(footprint "slot" (layer "F.Cu") (at 10 5 90) (fp_rect (start -2 -1) (end 2 1) (stroke (width .1) (type solid)) (fill none) (layer "Edge.Cuts")))'  # noqa: E501
    )
    area = BoardVisibility.build(pcb, (0, 0))
    assert (
        area.qualified
        and not area.material.covers(Point(10, 5))
        and area.material.covers(Point(12, 5))
    )


@pytest.mark.parametrize("case", VECTORS["poses"])
def test_mount_pose_is_independent_of_camera_and_preserves_step_root(case):
    pcb = board(
        f'(footprint "P" (layer "{"F.Cu" if case["mount"] == "top" else "B.Cu"}") (at 10 5 37) (model "kicad-embed://x.step" (offset (xyz .3 .4 .2)) (scale (xyz 2 3 4)) (rotate (xyz 13 27 41))))'  # noqa: E501
    )
    # General finished thickness is the Toon authority, even if stackup disagrees.
    pcb.stackup = SimpleNamespace(get_board_thickness=lambda: 9)
    request = model_request(
        pcb, pcb.footprints[0], pcb.footprints[0].models[0], case["view"], {}, clipped=True
    )
    assert request.source.transform[14] == pytest.approx(case["z"])
    # The footprint turn is in the request, Rz(37 deg) . local pose, so the
    # light stays fixed to the board; z is the local pose's.
    footprint, model = pcb.footprints[0], pcb.footprints[0].models[0]
    general: Any = SimpleNamespace(thickness=pcb.thickness, stackup=None)
    local = kicad_model_local_pose(general, footprint, model).matrix
    turned = _matrix_multiply(_rotation_z_matrix(math.radians(37)), local)
    column_major = [turned[r][c] for c in range(4) for r in range(4)]
    assert list(request.source.transform) == pytest.approx(column_major)
    assert request.source.transform[0] != pytest.approx(local[0][0])
    assert request.source.transform[14] == pytest.approx(local[2][3])
    assert request.view.direction[2] == case["normal_z"]
    assert request.source.tessellation.root_placement.value == "preserve"
    assert request.clipping.planes[0].distance_mm == 0.8
    assert request.clipping.planes[0].tolerance_mm == 1e-6


def test_labels_keep_holes_and_choose_readable_axes():
    region = box(-4, -2, 4, 2).difference(box(-0.5, -2, 0.5, 2))
    fit = fit_label("U1", region, {}, 23)
    assert fit and abs(fit[3]) <= 90
    assert region.covers(Point(fit[0], fit[1]))


def test_output_ancestor_and_timing_overlap_are_rejected_before_writes(tmp_path):
    source = tmp_path / "board.kicad_pcb"
    source.write_text(board().to_string())
    before = source.read_bytes()
    with pytest.raises(ValueError, match="output must not contain"):
        write_toon(args(source, "-o", tmp_path))
    assert source.read_bytes() == before and not (tmp_path / "toon.config").exists()
    with pytest.raises(ValueError, match="timings must be"):
        write_toon(args(source, "-o", tmp_path / "out", "--timings", source))
    assert source.read_bytes() == before


def test_disabled_illustration_config_and_footprint_scope_without_engine(tmp_path, monkeypatch):
    source = tmp_path / "board.kicad_pcb"
    source.write_text(
        board(
            # J1's silk line draws its footprint group on a second layer, whose ids
            # repeated the copper layer's before they were namespaced.
            '(footprint "P" (layer "F.Cu") (at 5 5) (property "Reference" "J1") (fp_line (start -1 -1.5) (end 1 -1.5) (stroke (width 0.12) (type solid)) (layer "F.SilkS")) (pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu"))) (footprint "P" (layer "F.Cu") (at 15 5) (property "Reference" "J2") (pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu")))'  # noqa: E501
        ).to_string()
    )
    config = default_config()
    config["global"]["styles"]["illustration"]["enabled"] = False
    config["views"][0].update(
        {"group_id": "chosen", "output_svg": "views/{board}-{view}.svg", "mirror": False}
    )
    config["views"][1]["enabled"] = False
    path = tmp_path / "config.json"
    path.write_text(json.dumps(config))
    monkeypatch.setattr(
        GeometerWorkers,
        "_client",
        lambda self: pytest.fail("disabled illustration started Geometer"),
    )
    result = write_toon(
        args(
            source,
            "--footprint",
            "J1",
            "--config",
            path,
            "-o",
            tmp_path / "out",
            "--timings",
            tmp_path / "timings.json",
        )
    )
    artifact = result["manifest"]["artifacts"][0]
    root = ET.fromstring((tmp_path / "out" / artifact["file"]).read_text())
    refs = {node.get("data-component") for node in root.iter()}
    assert "J1" in refs and "J2" not in refs
    assert any(node.get("id") == "chosen" for node in root.iter())
    ids = [n.get("id") for n in root.iter() if n.get("id")]
    assert len(ids) == len(set(ids))
    assert all(
        ref[1:] in ids for n in root.iter() for k, ref in n.attrib.items() if k.endswith("href")
    )
    import jsonschema

    contracts = Path(__file__).resolve().parents[2] / "docs/contracts"
    jsonschema.validate(
        result["manifest"], json.loads((contracts / "toon_manifest.a0.schema.json").read_text())
    )
    jsonschema.validate(
        json.loads((tmp_path / "timings.json").read_text()),
        json.loads((contracts / "toon_timings.a0.schema.json").read_text()),
    )


def test_engine_failure_is_fatal_and_source_operation_failure_retries(tmp_path, monkeypatch):
    request = model_request(
        board(),
        SimpleNamespace(layer="F.Cu"),
        SimpleNamespace(offset=(0, 0, 0), scale=(1, 1, 1), rotate=(0, 0, 0)),
        "top",
        {},
    )
    job = ModelJob("a" * 64, b"not a step", request)

    def fatal(self, job):
        raise g.GeometerIpcProtocolError("bad wire")

    with GeometerWorkers(1, KcrCache(tmp_path)) as jobs:
        monkeypatch.setattr(GeometerWorkers, "_execute", fatal)
        with pytest.raises(g.GeometerIpcProtocolError):
            jobs.complete([job, job])


@pytest.mark.parametrize(
    "bad",
    [
        "(covering (front no) (back bogus))",
        "(covering (front no) (back no) unknown)",
        "(covering (front no) front)",
    ],
)
def test_setup_policy_rejects_malformed_siblings_and_unknown_tokens(bad):
    pcb = board(setup=bad)
    with pytest.raises(ValueError):
        pcb_setup_policy(pcb, "covering", "front")


def test_operation_contract_errors_abort_and_model_failures_retry(tmp_path, monkeypatch):
    request = model_request(
        board(),
        SimpleNamespace(layer="F.Cu"),
        SimpleNamespace(offset=(0, 0, 0), scale=(1, 1, 1), rotate=(0, 0, 0)),
        "top",
        {},
    )
    job = ModelJob("b" * 64, b"step", request)
    code = "geometer.contract.unsupported_operation"

    def fail(self, job):
        raise g.GeometerOperationError(
            "geometry.model_illustration_geometry.b0",
            (SimpleNamespace(code=code, message="failure"),),
        )

    with GeometerWorkers(1, KcrCache(tmp_path)) as jobs:
        monkeypatch.setattr(GeometerWorkers, "_execute", fail)
        with pytest.raises(g.GeometerOperationError):
            jobs.complete([job])
        code = "geometer.operation.model_illustration_failed"
        assert isinstance(jobs.complete([job])[job.key], g.GeometerOperationError)
        assert isinstance(jobs.complete([job])[job.key], g.GeometerOperationError)
        assert jobs.requests == 3 and not jobs.memory


def test_successful_empty_coalesces_and_inconsistent_pair_is_rejected(tmp_path, monkeypatch):
    request = model_request(
        board(),
        SimpleNamespace(layer="F.Cu"),
        SimpleNamespace(offset=(0, 0, 0), scale=(1, 1, 1), rotate=(0, 0, 0)),
        "top",
        {},
        clipped=True,
    )
    job = ModelJob("c" * 64, b"step", request)
    metadata = SimpleNamespace(empty=True, bounds_mm=None, fragment="same", stats={}, warnings=[])
    geometry = SimpleNamespace(empty=True, bounds=None, fragment="same", stats={}, warnings=[])
    result = SimpleNamespace(metadata=metadata, geometry=geometry)
    assert GeometerWorkers._consistent(result)
    with GeometerWorkers(2, KcrCache(tmp_path)) as jobs:
        monkeypatch.setattr(GeometerWorkers, "_execute", lambda self, job: result)
        assert jobs.complete([job, job])[job.key] is result
        assert jobs.complete([job])[job.key] is result
        assert jobs.requests == 1 and jobs.hits == 2
    geometry.fragment = "different"
    assert not GeometerWorkers._consistent(result)


def test_invalid_boolean_and_exclusive_cli_controls(tmp_path):
    from kicad_cruncher.kicad_cruncher_cmd_toon import resolve_config

    for controls in [
        ("--theme", "red", "--soldermask-color", "#000000"),
        ("--cache-dir", "cache", "--no-cache"),
    ]:
        with pytest.raises(SystemExit):
            args(*controls)
    config = default_config()
    config["views"][0]["mirror"] = "false"
    path = tmp_path / "config"
    path.write_text(json.dumps(config))
    with pytest.raises(ValueError, match="must be a boolean"):
        resolve_config(args(), path)


def test_degenerate_face_preserves_other_fill_and_real_hole():
    from geometer._generated.contracts.codecs import decode_mesh_illustration_geometry_b0_json
    from kicad_cruncher.kicad_cruncher_model_art import local_art

    payload = json.loads((TOON_PROJECTION / "degenerate-surface.b0.json").read_text())
    geometry = decode_mesh_illustration_geometry_b0_json(json.dumps(payload))
    primitives, bounds = local_art(geometry, "top")
    # One even-odd path keeps the outer ring and its hole; the collinear ring goes.
    assert [(p["kind"], p["fill-rule"]) for p in primitives] == [("path", "evenodd")]
    assert primitives[0]["d"] == "M0 0L4 0L4 -2L0 -2ZM1 -0.5L2 -0.5L2 -1.5L1 -1.5Z"
    assert bounds == pytest.approx((0, -2, 4, 0))
    payload["surfaces"][0]["layers"][0]["rings"] = payload["surfaces"][0]["layers"][0]["rings"][2:]
    primitives, bounds = local_art(
        decode_mesh_illustration_geometry_b0_json(json.dumps(payload)), "top"
    )
    assert primitives == [] and bounds is None


@pytest.mark.parametrize(
    "extra",
    [
        OUTLINE,
        '(gr_rect (start 0 2) (end 4 8) (stroke (width .1) (type solid)) (fill none) (layer "Edge.Cuts"))',  # noqa: E501
    ],
)
def test_duplicate_and_tangent_closed_profiles_are_unqualified(extra):
    assert not BoardVisibility.build(board(extra), (0, 0)).qualified


def test_roundrect_circle_aperture_and_chamfer_uncertainty():
    pad = '(footprint "P" (layer "F.Cu") (at 5 5) (pad "1" thru_hole roundrect (at 0 0) (size 2 2) (roundrect_rratio .5) (drill .6) (layers "*.Cu" "*.Mask")))'  # noqa: E501
    assert not BoardVisibility.build(board(pad), (0, 0)).material.covers(Point(5, 5))
    closed = board(
        pad.replace(
            "(roundrect_rratio .5)", "(roundrect_rratio .5) (chamfer_ratio .1) (chamfer top_left)"
        )
    )
    visibility = BoardVisibility.build(closed, (0, 0))
    assert visibility.material.covers(Point(5, 5)) and visibility.warnings


def test_invalid_timing_parent_preserves_previous_output(tmp_path):
    source = tmp_path / "board.kicad_pcb"
    source.write_text(board().to_string())
    output = tmp_path / "output"
    output.mkdir()
    sentinel = output / "previous"
    sentinel.write_text("retain")
    with pytest.raises(ValueError, match="timings must be"):
        write_toon(args(source, "-o", output, "--timings", source / "stats.json"))
    assert sentinel.read_text() == "retain" and not (tmp_path / "toon.config").exists()


def test_real_project_all_and_named_variant_exclude_assembly_reference(tmp_path):
    from kicad_cruncher.kicad_cruncher_cmd_toon import _variants
    from kicad_monkey import KiCadSchematic
    from kicad_monkey.kicad_sch_symbol import SchSymbol, SchSymbolInstance

    project = tmp_path / "board.kicad_pro"
    project.write_text(json.dumps({"schematic": {"variants": [{"name": "NoJ1"}]}}))
    source = project.with_suffix(".kicad_pcb")
    source.write_text(
        board(
            '(footprint "P" (layer "F.Cu") (at 5 5) (property "Reference" "J1") (pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu")))'  # noqa: E501
        ).to_string()
    )  # noqa: E501
    sch_path = project.with_suffix(".kicad_sch")
    sch_path.write_text(
        '(kicad_sch (version 20260101) (uuid "11111111-1111-1111-1111-111111111111") (paper "A4"))'
    )  # noqa: E501
    sch = KiCadSchematic.from_file(sch_path)
    sym = SchSymbol(lib_id="Device:R", uuid="22222222-2222-2222-2222-222222222222")
    sym.instances.append(
        SchSymbolInstance(
            project="board", path="/11111111-1111-1111-1111-111111111111", reference="J1", unit=1
        )
    )
    sym.set_variant_override("NoJ1", dnp=True)
    sch.symbols.append(sym)
    sch.save(sch_path)
    assert _variants(project, args("--variant", "NoJ1")) == [("NoJ1", {"J1"})]
    result = write_toon(
        args(project, "--all-variants", "--side", "top", "--assembly", "-o", tmp_path / "out")
    )
    artifacts = result["manifest"]["artifacts"]
    assert [a["variant"] for a in artifacts] == ["base", "NoJ1"]
    labels = []
    for artifact in artifacts:
        root = ET.fromstring((tmp_path / "out" / artifact["file"]).read_text())
        labels.append(
            [node.text for node in root.iter() if node.tag.endswith("text") and node.text == "J1"]
        )
    assert labels == [["J1"], []]


def test_toon_frame_excludes_unused_documentation_and_preserves_bottom_transform(
    tmp_path, monkeypatch
):
    source = tmp_path / "board.kicad_pcb"
    source.write_text(
        board(
            "(gr_line (start 1000 1000) (end 1001 1001) "
            '(stroke (width .1) (type solid)) (layer "Dwgs.User"))'
        ).to_string()
    )  # noqa: E501
    monkeypatch.setattr(
        GeometerWorkers, "_client", lambda self: pytest.fail("empty board started Geometer")
    )
    result = write_toon(args(source, "-o", tmp_path / "out"))
    frames, transforms = {}, {}
    for artifact in result["manifest"]["artifacts"]:
        root = ET.fromstring((tmp_path / "out" / artifact["file"]).read_text())
        frames[artifact["side"]] = list(map(float, root.get("viewBox").split()))
        transforms[artifact["side"]] = next(n for n in root if n.tag.endswith("g")).get("transform")
        assert frames[artifact["side"]][2] < 30 and frames[artifact["side"]][3] < 20
    # The frame's corner is the origin (as acr and Rust); the bottom view stays mirrored.
    assert frames["top"][:2] == frames["bottom"][:2] == [0, 0]
    assert "scale(-1 1)" in transforms["bottom"] and "scale" not in transforms["top"]
    assert frames["top"][2:] == frames["bottom"][2:]


def test_mask_recolor_preserves_fill_only_stroke_only_and_inherited_paint():
    from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import _mask_ink

    root = ET.fromstring("""<g fill="#123456" stroke="none" style="opacity:.7;stroke-width:.2">
      <circle id="aperture" cx="2" cy="3" r=".9906" fill="#FFD700" stroke="none"/>
      <path d="M0 0L2 2" fill="none" stroke="#123456" stroke-width=".12" stroke-linecap="round"/>
      <polyline points="0,0 1,1"
        style="fill:none;stroke:#ABCDEF;stroke-width:.15;stroke-linejoin:round"/>
      <text style="fill:#FFFFFF!important;stroke:none;fill-rule:evenodd">A</text>
      <rect x="0" y="0" width="1" height="1"/>
    </g>""")
    _mask_ink(root)
    assert root.get("fill") == "black" and root.get("stroke") == "none"
    assert root.get("style") == "opacity:.7;stroke-width:.2"
    circle, path, line, text, rect = list(root)
    assert circle.attrib == {
        "id": "aperture",
        "cx": "2",
        "cy": "3",
        "r": ".9906",
        "fill": "black",
        "stroke": "none",
    }
    assert path.get("fill") == "none" and path.get("stroke") == "black"
    assert path.get("stroke-width") == ".12" and path.get("stroke-linecap") == "round"
    assert line.get("style") == "fill:none;stroke:black;stroke-width:.15;stroke-linejoin:round"
    assert text.get("style") == "fill:black!important;stroke:none;fill-rule:evenodd"
    assert "fill" not in rect.attrib and "stroke" not in rect.attrib


def test_film_opening_uses_source_mask_clearance_without_an_added_stroke(tmp_path, monkeypatch):
    source = tmp_path / "board.kicad_pcb"
    pcb = board(
        '(footprint "P" (layer "F.Cu") (at 5 5) (property "Reference" "J1") '
        '(pad "1" thru_hole circle (at 0 0) (size 2 2) (drill 1) (layers "*.Cu" "*.Mask")))',
        "(pad_to_mask_clearance .1)",
    )  # noqa: E501
    source.write_text(pcb.to_string())
    monkeypatch.setattr(
        GeometerWorkers, "_client", lambda self: pytest.fail("no model should launch Geometer")
    )
    result = write_toon(args(source, "-o", tmp_path / "out"))
    for artifact in result["manifest"]["artifacts"]:
        root = ET.fromstring((tmp_path / "out" / artifact["file"]).read_text())
        mask = next(
            e
            for e in root.iter()
            if e.tag.endswith("mask") and e.get("id") == f"soldermask-{artifact['side']}"
        )
        circle = next(
            e for e in mask.iter() if e.tag.endswith("circle") and e.get("fill") == "black"
        )
        assert float(circle.get("r")) == pytest.approx(1.1)
        assert circle.get("stroke") == "none"
        assert "stroke-width" not in circle.attrib


def test_copper_artwork_theme_preserves_paint_and_other_layer_colors():
    from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import _apply_a0_theme

    root = ET.fromstring("""<g>
      <g data-layer-name="B.Cu" data-ref="gr_text" data-primitive="text">
        <g style="fill:#000000;stroke:none"><path d="M0 0L2 0L2 2Z"/></g>
      </g>
      <path data-layer-name="F.Cu" data-ref="gr_line" data-primitive="line"
        d="M0 0L2 2" style="fill:none;stroke:#000000;stroke-width:.12"/>
      <path data-layer-name="B.Mask" d="M0 0L2 0L2 2Z" fill="#123456" stroke="none"/>
      <circle data-layer-name="B.Cu" data-ref="pad_hole" r=".5"
        fill="#000000" stroke="none"/>
      <g data-layer-names="B.Cu,B.Mask">
        <path data-layer-name="B.Mask" d="M0 0L2 0L2 2Z" fill="#123456" stroke="none"/>
      </g>
    </g>""")
    styles = {"copper_traces": {"color": "#DFC951"}, "drills": {"plated_color": "#D3D3D3"}}
    _apply_a0_theme(root, styles, set())
    text, line, mask, hole, mixed = list(root)
    glyph = text[0]
    assert glyph.get("style") == "fill:#DFC951;stroke:none"
    assert glyph[0].attrib == {"d": "M0 0L2 0L2 2Z"}
    assert line.get("style") == "fill:none;stroke:#DFC951;stroke-width:.12"
    assert mask.get("fill") == "#123456" and mask.get("stroke") == "none"
    assert hole.get("fill") == "#D3D3D3" and hole.get("stroke") == "none"
    assert mixed[0].get("fill") == "#123456" and mixed[0].get("stroke") == "none"


def test_cached_custom_font_copper_and_mask_survive_toon(tmp_path, monkeypatch):
    source = tmp_path / "board.kicad_pcb"
    text = (
        '(gr_text "W" (at 5 5) (layer "{layer}") (uuid "{uuid}") '
        '(effects (font (face "Wavenumber") (size 2 2))) '
        '(render_cache "W" 0 (polygon (pts (xy 4 4) (xy 6 4) (xy 6 6) (xy 4 6)))))'
    )
    source.write_text(
        board(
            " ".join(
                text.format(layer=layer, uuid=f"00000000-0000-0000-0000-{index:012d}")
                for index, layer in enumerate(["F.Cu", "B.Cu", "F.Mask", "B.Mask"], 1)
            )
        ).to_string()
    )
    monkeypatch.setattr(
        GeometerWorkers, "_client", lambda self: pytest.fail("no model should launch Geometer")
    )
    result = write_toon(args(source, "-o", tmp_path / "out"))
    for artifact in result["manifest"]["artifacts"]:
        root = ET.fromstring((tmp_path / "out" / artifact["file"]).read_text())
        prefix = "F" if artifact["side"] == "top" else "B"
        groups = {
            node.get("data-layer-name"): node
            for node in root.iter()
            if node.get("data-ref") == "gr_text"
        }
        for layer, color in [(f"{prefix}.Cu", "#DFC951"), (f"{prefix}.Mask", "black")]:
            glyph = next(node for node in groups[layer].iter() if node.get("style"))
            assert f"fill:{color}" in glyph.get("style")
            assert "stroke:none" in glyph.get("style")
            assert any(node.tag.endswith("path") for node in glyph.iter())


def test_component_illustration_opacity_validates_and_roundtrips():
    from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig

    for value in [0, 0.4, 1]:
        config = default_config()
        config["components"] = {"SH1": {"illustration": {"opacity": value}}}
        assert _PcbSvgConfig.from_dict(config).to_dict()["components"]["SH1"]["illustration"] == {
            "opacity": value
        }
    for value in [None, True, "0.4", -0.1, 1.1, float("nan"), float("inf")]:
        config = default_config()
        config["components"] = {"SH1": {"illustration": {"opacity": value}}}
        with pytest.raises(ValueError, match="opacity"):
            _PcbSvgConfig.from_dict(config)


@pytest.mark.parametrize("angle", [90, -90])
def test_rotated_offset_slot_and_documentation_marks_share_source_coordinates(angle, tmp_path):
    from kicad_cruncher.kicad_cruncher_pcb_board_occlusion import place_pad
    from kicad_monkey.kicad_pcb_ir_svg import _synthesize_pad_drill_outlines_for_layer

    pcb = board(
        f'(footprint "P" (layer "F.Cu") (at 10 5 {angle}) '
        '(property "Reference" "J1") '
        f'(pad "1" thru_hole oval (at -1 2 {angle}) (size 1 2) '
        '(drill oval .6 1.2 (offset .2 .3)) (layers "*.Cu" "*.Mask")))'
    )
    fp = pcb.footprints[0]
    pad = fp.pads[0]
    bore = place_pad(capsule(0.6, 1.2), fp, pad, (0, 0), drill=True)
    # The hole sits at the pad position; the offset moves only the copper, as
    # kicad-cli plots this board (slot centred at 12 6 for 90, 8 4 for -90).
    x, y = (12.0, 6.0) if angle == 90 else (8.0, 4.0)
    assert (bore.centroid.x, bore.centroid.y) == pytest.approx((x, y))
    a, b, c, d = bore.bounds
    assert (c - a, d - b) == pytest.approx((1.2, 0.6))
    assert not BoardVisibility.build(pcb, (0, 0)).material.covers(Point(x, y))
    records = _synthesize_pad_drill_outlines_for_layer(pcb, "F.SilkS")
    op = records[0].operations[0]
    # Both segment endpoints must lie along the source's horizontal slot axis.
    assert op.payload["start_y"] == op.payload["end_y"] == pytest.approx(y * 1e6)
    source = tmp_path / "board.kicad_pcb"
    source.write_text(pcb.to_string())
    result = write_toon(args(source, "-o", tmp_path / "out"))
    for artifact in result["manifest"]["artifacts"]:
        root = ET.fromstring((tmp_path / "out" / artifact["file"]).read_text())
        assert not any(n.get("data-ref") == "pad_drill_outline" for n in root.iter())


def test_label_mask_uses_actual_artwork_and_stable_other_component_order():
    from kicad_cruncher.kicad_cruncher_pcb_svg_component_layers import (
        _label_visibility_mask,
        element,
    )

    defs = element("defs")

    def model(name, opacity):
        group = element("g", {"id": name, "opacity": opacity})
        group.append(
            element(
                "path", {"d": "M0 0H4V4H0Z M1 1H3V3H1Z", "fill-rule": "evenodd", "fill": "#808080"}
            )
        )
        return group

    chip = model("chip", 1)
    shield = model("shield", 0.4)
    second = model("second", 0.5)
    covers = [
        ("U1", 1, box(0, 0, 4, 4), chip),
        ("SH1", 2, box(0, 0, 4, 4), shield),
        ("SH2", 3, box(0, 0, 4, 4), second),
    ]
    assert (
        _label_visibility_mask(defs, covers, "U1", box(1, 1, 3, 3), "mask-u1", 0.8)
        == "url(#mask-u1)"
    )
    mask = next(n for n in defs if n.get("id") == "mask-u1")
    assert [n.get("href") for n in mask if n.tag.endswith("use")] == ["#shield", "#second"]
    assert float(shield.get("opacity")) == 0.4 and "M1 1H3V3H1Z" in shield[0].get("d")
    assert _label_visibility_mask(defs, covers, "SH2", box(0, 0, 4, 4), "own", 0.8) is None
    # The last attachment belonging to U1 prevents earlier models from self-occluding it.
    covers.append(("U1", 4, box(0, 0, 4, 4), chip))
    assert _label_visibility_mask(defs, covers, "U1", box(0, 0, 4, 4), "multi", 0.8) is None


def test_label_paint_overrides_and_percent_width_in_both_views(tmp_path, monkeypatch):
    from kicad_cruncher.kicad_cruncher_label_style import merge_label_style
    from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig

    parts = []
    for ref, layer, x, size in [
        ("A1", "F.Cu", 4, 2),
        ("A2", "F.Cu", 13, 4),
        ("B1", "B.Cu", 4, 2),
        ("B2", "B.Cu", 13, 4),
    ]:
        parts.append(
            f'(footprint "P" (layer "{layer}") (at {x} 5) '
            f'(property "Reference" "{ref}") '
            f'(pad "1" smd rect (at 0 0) (size {size} {size}) (layers "{layer}")))'
        )
    source = tmp_path / "board.kicad_pcb"
    source.write_text(board(" ".join(parts)).to_string())
    config = default_config()
    config["global"]["styles"]["assembly_designators"].update(
        opacity=0.9, stroke_color="#FFFFFF", stroke_width_mm=0.5, stroke_width_pct=10
    )
    config["views"][1]["styles"] = {"assembly_designators": {"stroke_width_mm": 0.07}}
    config["components"] = {
        "A1": {
            "assembly_designators": {
                "opacity": 0.4,
                "color": "#00AAFF",
                "stroke_width_pct": 8,
                "future_style": {"kept": True},
            }
        },
        "B1": {"assembly_designators": {"stroke_color": "#00FF00"}},
        "B2": {"assembly_designators": {"stroke_width_pct": 0}},
    }
    assert _PcbSvgConfig.from_dict(config).to_dict()["components"]["A1"]["assembly_designators"][
        "future_style"
    ] == {"kept": True}
    assert "stroke_width_pct" not in merge_label_style(
        {"stroke_width_pct": 10}, {"stroke_width_mm": 0.03}
    )
    path = tmp_path / "toon.config"
    path.write_text(json.dumps(config))
    monkeypatch.setattr(
        GeometerWorkers, "_client", lambda self: pytest.fail("no model should launch Geometer")
    )
    result = write_toon(args(source, "--assembly", "--config", path, "-o", tmp_path / "out"))
    texts = {}
    for artifact in result["manifest"]["artifacts"]:
        root = ET.parse(tmp_path / "out" / artifact["file"]).getroot()
        texts.update({n.text: n for n in root.iter() if n.tag.endswith("text")})
    assert texts["A1"].get("fill") == "#00AAFF" and texts["A1"].get("opacity") == "0.4"
    assert (
        texts["A1"].get("stroke") == "#FFFFFF" and texts["A1"].get("paint-order") == "stroke fill"
    )
    for ref, pct in [("A1", 8), ("A2", 10)]:
        assert float(texts[ref].get("stroke-width")) == pytest.approx(
            float(texts[ref].get("font-size")) * pct / 100
        )
    assert float(texts["A2"].get("font-size")) > float(texts["A1"].get("font-size"))
    assert texts["A2"].get("opacity") == "0.9"
    assert float(texts["B1"].get("stroke-width")) == 0.07 and texts["B1"].get("stroke") == "#00FF00"
    assert texts["B2"].get("stroke-width") is None


@pytest.mark.parametrize(
    "field,value",
    [
        ("opacity", 1.1),
        ("opacity", True),
        ("opacity", None),
        ("opacity", float("nan")),
        ("stroke_width_pct", -1),
        ("stroke_width_pct", float("inf")),
        ("stroke_width_pct", False),
        ("stroke_width_mm", None),
        ("color", "white"),
        ("stroke_color", "url(bad)"),
    ],
)
def test_invalid_label_paint_is_rejected_before_rendering(field, value, tmp_path):
    from kicad_cruncher.kicad_cruncher_cmd_toon import resolve_config

    config = default_config()
    config["components"] = {"U1": {"assembly_designators": {field: value}}}
    path = tmp_path / "toon.config"
    path.write_text(json.dumps(config))
    with pytest.raises(ValueError):
        resolve_config(args(), path)


def test_label_halo_cover_is_not_discarded_outside_fit_region():
    from kicad_cruncher.kicad_cruncher_pcb_svg_component_layers import (
        _label_visibility_mask,
        element,
    )

    defs = element("defs")
    cover = element("g", {"id": "shield", "opacity": 1})
    cover.append(element("rect", {"x": 4.5, "y": 1, "width": 1, "height": 2, "fill": "black"}))
    covers = [("SH1", 2, box(4.5, 1, 5.5, 3), cover)]
    assert (
        _label_visibility_mask(defs, covers, "U1", box(0, 0, 4, 4), "halo", 0.8, padding=3)
        == "url(#halo)"
    )
    mask = next(n for n in defs if n.get("id") == "halo")
    assert any(n.get("href") == "#shield" for n in mask)
    assert float(mask.get("x")) == -3 and float(mask.get("width")) == 10


def test_unrequested_label_style_does_not_block_requested_view(tmp_path):
    source = tmp_path / "board.kicad_pcb"
    source.write_text(board().to_string())
    config = default_config()
    config["views"][1]["styles"] = {"assembly_designators": {"color": "white"}}
    path = tmp_path / "toon.config"
    path.write_text(json.dumps(config))
    write_toon(args(source, "--side", "top", "--config", path, "-o", tmp_path / "top"))
    with pytest.raises(ValueError, match="color"):
        write_toon(args(source, "--side", "bottom", "--config", path, "-o", tmp_path / "bottom"))


def test_copies_at_one_rotation_share_one_drawing(tmp_path, monkeypatch):
    """Copies at 0, 0 and 90 degrees make two requests per side; the 0-degree pair
    places one drawing (owner's key rule: model, pose, rotation and side)."""
    from geometer._generated.contracts.codecs import decode_mesh_illustration_geometry_b0_json
    from kicad_cruncher import kicad_cruncher_pcb_svg_component_layers as render

    parts = " ".join(
        f'(footprint "P" (layer "F.Cu") (at {x} 5 {angle}) (property "Reference" "{ref}") '
        '(model "kicad-embed://part.step"))'
        for ref, x, angle in [("J1", 4, 0), ("J2", 10, 0), ("J3", 16, 90)]
    )
    source = tmp_path / "board.kicad_pcb"
    source.write_text(board(parts).to_string())
    geometry = decode_mesh_illustration_geometry_b0_json(
        (TOON_PROJECTION / "degenerate-surface.b0.json").read_text()
    )
    metadata = SimpleNamespace(empty=False, bounds_mm=[0, 0, 1, 4, 2, 2])
    result = SimpleNamespace(metadata=metadata, geometry=geometry)
    monkeypatch.setattr(
        render,
        "embedded_models",
        lambda _pcb, f, _warnings, **_kw: [(m, b"step") for m in f.models],
    )
    monkeypatch.setattr(GeometerWorkers, "_execute", lambda self, job: result)
    manifest = write_toon(args(source, "--no-cache", "-o", tmp_path / "out"))["manifest"]
    assert [a["geometer_request_count"] for a in manifest["artifacts"]] == [2, 2]
    top = next(a for a in manifest["artifacts"] if a["side"] == "top")
    root = ET.fromstring((tmp_path / "out" / top["file"]).read_text())
    placed = {
        group.get("data-component"): next(group.iter("{http://www.w3.org/2000/svg}use"))
        for group in root.iter("{http://www.w3.org/2000/svg}g")
        if (group.get("id") or "").startswith("toon-model-")
    }
    j1, j2, j3 = placed["J1"], placed["J2"], placed["J3"]
    assert j1.get("href") == j2.get("href") != j3.get("href")
    assert j1.get("href", "").startswith("#toon-art-")
    assert j1.get("transform") != j2.get("transform")
    # A copy above the board is a bare <use>; masked branches carry a mask, never a clip.
    assert not any(node.tag.endswith("clipPath") for node in root.iter())
    for group in root.iter("{http://www.w3.org/2000/svg}g"):
        if (group.get("id") or "").startswith("toon-model-"):
            for branch in group:
                assert branch.tag.endswith("use") or branch.get("mask", "").startswith("url(#")
            assert [b.get("data-visibility-domain") for b in group] == ["board-surface"]


def test_designators_follow_the_part_its_pads_and_a_missing_drawing(tmp_path, monkeypatch):
    """One designator path (design log 5): a 45-degree part reads along its pads, a
    round test point keeps a round pad region, and a footprint whose model gives no
    drawing is fitted to its pads with one warning."""
    from kicad_cruncher import kicad_cruncher_pcb_svg_component_layers as render
    from kicad_cruncher.kicad_cruncher_pcb_designator_pads import footprint_pad_region

    parts = [
        '(footprint "R" (layer "F.Cu") (at 5 5 45) (property "Reference" "R1") '
        '(pad "1" smd rect (at -1.5 0 45) (size 1 1.2) (layers "F.Cu")) '
        '(pad "2" smd rect (at 1.5 0 45) (size 1 1.2) (layers "F.Cu")))',
        '(footprint "TP" (layer "F.Cu") (at 12 5) (property "Reference" "TP1") '
        '(pad "1" smd circle (at 0 0) (size 1.5 1.5) (layers "F.Cu")))',
        '(footprint "M" (layer "F.Cu") (at 16 5) (property "Reference" "M1") '
        '(pad "1" smd rect (at 0 0) (size 2 1) (layers "F.Cu")) '
        '(model "kicad-embed://part.step"))',
    ]
    pcb = board(" ".join(parts))
    round_pad = footprint_pad_region(pcb.footprints[1], "top", (0, 0))
    x0, y0, x1, y1 = round_pad.bounds
    assert round_pad.area / ((x1 - x0) * (y1 - y0)) == pytest.approx(math.pi / 4, rel=0.01)
    source = tmp_path / "board.kicad_pcb"
    source.write_text(pcb.to_string())
    empty = SimpleNamespace(empty=True, bounds_mm=None, fragment="same", stats={}, warnings=[])
    nothing = SimpleNamespace(metadata=empty, geometry=empty)
    monkeypatch.setattr(
        render,
        "embedded_models",
        lambda _pcb, f, _warnings, **_kw: [(m, b"step") for m in f.models],
    )
    monkeypatch.setattr(GeometerWorkers, "_execute", lambda self, job: nothing)
    manifest = write_toon(
        args(source, "--assembly", "--side", "top", "--no-cache", "-o", tmp_path / "out")
    )["manifest"]
    (artifact,) = manifest["artifacts"]
    root = ET.parse(tmp_path / "out" / artifact["file"]).getroot()
    labels = {}
    for group in root.iter("{http://www.w3.org/2000/svg}g"):
        if group.get("data-geometry-source"):
            text = next(group.iter("{http://www.w3.org/2000/svg}text"))
            rotation = float(text.get("transform", "").removeprefix("rotate(").split()[0])
            point = (float(text.get("x")), float(text.get("y")))
            kind = group.get("data-geometry-source")
            labels[group.get("data-component")] = (kind, point, rotation)
    assert {ref: source for ref, (source, _p, _r) in labels.items()} == {
        "R1": "pads",
        "TP1": "pads",
        "M1": "pads",
    }
    (rx, ry), (tx, ty) = labels["R1"][1], labels["TP1"][1]
    assert labels["R1"][2] == pytest.approx(-45)
    assert (tx - rx, ty - ry) == pytest.approx((7, 0), abs=1e-6)
    assert labels["TP1"][2] == pytest.approx(0)
    fallback = "M1: its 3D model gives no illustration; designator fitted to its pads"
    assert artifact["warnings"].count(fallback) == 1


TOON_MASKS = synthetic_case("toon", "masks")


def _png_rgba(data: bytes) -> tuple[int, bytes]:
    """resvg's 8-bit RGBA PNG as its width and unfiltered rows."""
    import struct
    import zlib

    assert data[:8] == b"\x89PNG\r\n\x1a\n"
    pos, packed, width, height = 8, b"", 0, 0
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos : pos + 8])
        body = data[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if kind == b"IHDR":
            width, height, depth, color, _, _, interlace = struct.unpack(">IIBBBBB", body)
            assert (depth, color, interlace) == (8, 6, 0)
        elif kind == b"IDAT":
            packed += body
    raw = zlib.decompress(packed)
    stride = width * 4
    rows, previous = bytearray(), bytearray(stride)
    for y in range(height):
        kind, line = (
            raw[y * (stride + 1)],
            bytearray(raw[y * (stride + 1) + 1 : (y + 1) * (stride + 1)]),
        )
        for i in range(stride):
            a = line[i - 4] if i >= 4 else 0
            b = previous[i]
            c = previous[i - 4] if i >= 4 else 0
            if kind == 1:
                line[i] = (line[i] + a) & 255
            elif kind == 2:
                line[i] = (line[i] + b) & 255
            elif kind == 3:
                line[i] = (line[i] + (a + b) // 2) & 255
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows += line
        previous = line
    return width, bytes(rows)


def test_board_masks_paint_the_pixel_vectors_in_both_views(tmp_path, monkeypatch):
    """The two board masks, judged on the rendered result (tests/cases/toon/masks/pixels.json).

    A fake illustrator answers U1's requests with the uncut and clipped results;
    each point must show the aperture colour, the surface colour or nothing, in
    the top view and the mirrored bottom view.
    """
    from geometer._generated.contracts.codecs import (
        decode_mesh_illustration_geometry_b0_json,
        decode_model_illustration_geometry_result_b0_json,
    )
    from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import PcbSvgCompositionRenderCache
    from resvg_py import svg_to_bytes

    vectors = json.loads((TOON_MASKS / "pixels.json").read_text())
    results = {}
    for name in ("uncut", "clipped"):
        pair = json.loads((TOON_MASKS / vectors["illustrator"][name]).read_text())
        results[name] = g.ModelIllustrationGeometry(
            decode_model_illustration_geometry_result_b0_json(json.dumps(pair["metadata"])),
            decode_mesh_illustration_geometry_b0_json(json.dumps(pair["geometry"])),
        )
    monkeypatch.setattr(
        GeometerWorkers,
        "_execute",
        lambda self, job: results["clipped" if job.request.clipping is not None else "uncut"],
    )
    source = tmp_path / "toon_masks.kicad_pcb"
    source.write_bytes((TOON_MASKS / vectors["board"]).read_bytes())
    config = default_config()
    config["views"] = [
        {"name": view["side"], "enabled": True, "mirror": view["mirror"], "layers": view["layers"]}
        for view in vectors["views"]
    ]
    path = tmp_path / "toon.config"
    path.write_text(json.dumps(config))
    manifest = write_toon(args(source, "--config", path, "--no-cache", "-o", tmp_path / "out"))[
        "manifest"
    ]
    pcb = KiCadPcb.from_file(source)
    ox, oy = PcbSvgCompositionRenderCache(pcb).root_origin(pcb)
    dpi = vectors["raster"]["dpi"]
    tolerance = vectors["raster"]["channel_tolerance"]
    colors = {
        name: tuple(int(value[n : n + 2], 16) for n in (1, 3, 5))
        for name, value in vectors["colors"].items()
    }
    seen = []
    for artifact in manifest["artifacts"]:
        svg = (tmp_path / "out" / artifact["file"]).read_text()
        root = ET.fromstring(svg)
        x0, y0, frame_width, _ = map(float, root.attrib["viewBox"].split())
        drawing = next(n for n in root if n.tag.endswith("g"))
        steps = re.findall(r"(translate|scale)\(([^)]*)\)", drawing.get("transform", ""))
        width, pixels = _png_rgba(bytes(svg_to_bytes(svg_string=svg, dpi=dpi)))
        scale = width / frame_width
        for point in vectors["points"]:
            x, y = point["at_mm"][0] - ox, point["at_mm"][1] - oy
            for name, values in reversed(steps):  # the drawing's transform, last step first
                a, b = (float(value) for value in values.split())
                x, y = (x + a, y + b) if name == "translate" else (x * a, y * b)
            column, row = int((x - x0) * scale), int((y - y0) * scale)
            index = (row * width + column) * 4
            red, green, blue, alpha = pixels[index : index + 4]
            if point["expect"] == "none":
                assert alpha <= tolerance, (artifact["side"], point)
            else:
                expected = colors[point["expect"]]
                assert alpha >= 255 - tolerance, (artifact["side"], point)
                assert all(
                    abs(have - want) <= tolerance
                    for have, want in zip((red, green, blue), expected, strict=True)
                ), (artifact["side"], point, (red, green, blue))
            seen.append((artifact["side"], point["name"]))
    assert len(seen) == 2 * len(vectors["points"])
