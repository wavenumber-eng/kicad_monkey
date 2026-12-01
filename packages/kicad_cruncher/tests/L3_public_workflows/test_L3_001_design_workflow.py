"""Public workflow tests for the design command."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from collections import Counter
from copy import deepcopy
from pathlib import Path
from typing import Any

import pytest
from kicad_cruncher import kicad_cruncher_cmd_pcb_svg as pcb_svg_cmd
from kicad_cruncher.config_json import load_json_config
from kicad_cruncher.kicad_cruncher_cmd_design import (
    _PCB_TRACE_COLOR,
    _cached_pcb_review_svg_text,
    _pcb_copper_layers,
    _style_pcb_review_svg,
)
from kicad_cruncher.kicad_cruncher_cmd_pcb_svg import (
    _active_pcb_layers,
    _apply_pcb_view_selection,
    _default_pcb_svg_config_text,
    _layer_output_token_groups,
    _render_footprint_hlr,
)
from kicad_cruncher.kicad_cruncher_pcb_board_occlusion import reference
from kicad_cruncher.kicad_cruncher_pcb_designator_pads import (
    footprint_pad_region,
    footprint_pad_shapes,
)
from kicad_cruncher.kicad_cruncher_pcb_model_pose import (
    board_world_to_svg,
    kicad_model_pose,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import (
    PcbSvgCanvas,
    PcbSvgCompositionRenderCache,
    _classify_edge_cut_regions,
    _interior_board_regions,
    _outer_board_region,
    _plot_order,
    render_pcb_svg_composition,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_config import (
    PCB_SVG_SPECIAL_LAYERS,
    _PcbSvgConfig,
    _PcbSvgViewConfig,
    normalize_layer_token,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_projection import (
    _AssemblyProjectedArc,
    _AssemblyProjectedGeometry,
    _get_assembly_projection_cache,
    _normalize_projected_geometry,
)
from kicad_monkey import (
    KiCadPcb,
    find_all_elements,
    find_element,
    kicad_embedded_resources,
    parse_sexp,
)
from kicad_monkey.kicad_pcb_bounds import compute_pcb_svg_bounding_box
from kicad_monkey.testing.corpus import RealWorldCase, real_world_case, real_world_cases
from kicad_monkey.testing.synthetics import synthetic_case
from shapely.geometry import Point

pytestmark = pytest.mark.release

_PROJECT_ROOT = Path(__file__).resolve().parents[2]
_SVG_COLOR_RE = re.compile(r"#[0-9A-Fa-f]{6}")
# Synthetic cases come from KiCad Monkey's tests/cases (WN_KICAD_SYNTHETICS).
_HLR_INPUT = synthetic_case("assembly", "hlr") / "input"
_CORPUS_HLR_TEST_PCB = _HLR_INPUT / "hlr_test.kicad_pcb"
_CORPUS_HLR_TEST_PROJECT = _HLR_INPUT / "hlr_test.kicad_pro"
_CORPUS_CUTOUT_TEST_PCB = (
    synthetic_case("board_outline", "cutouts") / "input" / "cutout_test.kicad_pcb"
)
# Real-world projects come from WN_TEST_CORPUS/kicad/real_world; whole-board
# checks run over every case and assert only what holds for any board.
_REAL_WORLD_CASES = real_world_cases()
_REAL_WORLD_BOARDS = tuple(
    pytest.param(case.board, id=case.key) for case in _REAL_WORLD_CASES if case.board is not None
)
# Checks that need one real project with plated and non-plated holes.
_REAL_PROJECT = real_world_case("taillight_C")
_CORPUS_PROJECT_CASES = (
    pytest.param(
        _CORPUS_HLR_TEST_PROJECT,
        "hlr_test_design.json",
        1,
        5,
        1,
        2,
        id="hlr_test",
    ),
)

_MIN_SCH_TEXT = """(kicad_sch (version 20250114) (generator "eeschema")
  (generator_version "9.0")
  (uuid "11111111-2222-3333-4444-555555555555")
  (paper "A4")
)
"""

_MIN_PCB_TEXT = """(kicad_pcb
  (version 20241229)
  (generator "pcbnew")
  (generator_version "9.0")
  (general (thickness 1.6) (legacy_teardrops no))
  (paper "A4")
  (layers)
  (embedded_fonts no)
)
"""

_SYNTHETIC_CUTOUT_PCB_TEXT = """(kicad_pcb
  (version 20241229)
  (generator "pcbnew")
  (generator_version "9.0")
  (general (thickness 1.6) (legacy_teardrops no))
  (paper "A4")
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (25 "Edge.Cuts" user)
  )
  (gr_rect
    (start 0 0)
    (end 60 40)
    (stroke (width 0.1) (type solid))
    (fill no)
    (layer "Edge.Cuts")
    (uuid "00000000-0000-4000-8000-000000000001")
  )
  (gr_line
    (start 15 14)
    (end 25 14)
    (stroke (width 0.1) (type solid))
    (layer "Edge.Cuts")
    (uuid "00000000-0000-4000-8000-000000000002")
  )
  (gr_arc
    (start 25 14)
    (mid 29 18)
    (end 25 22)
    (stroke (width 0.1) (type solid))
    (layer "Edge.Cuts")
    (uuid "00000000-0000-4000-8000-000000000003")
  )
  (gr_line
    (start 25 22)
    (end 15 22)
    (stroke (width 0.1) (type solid))
    (layer "Edge.Cuts")
    (uuid "00000000-0000-4000-8000-000000000004")
  )
  (gr_arc
    (start 15 22)
    (mid 11 18)
    (end 15 14)
    (stroke (width 0.1) (type solid))
    (layer "Edge.Cuts")
    (uuid "00000000-0000-4000-8000-000000000005")
  )
  (gr_circle
    (center 45 26)
    (end 48 26)
    (stroke (width 0.1) (type solid))
    (fill no)
    (layer "Edge.Cuts")
    (uuid "00000000-0000-4000-8000-000000000006")
  )
  (embedded_fonts no)
)
"""


def _run_cli(*args: str, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    """Run the current checkout's CLI through the active Python environment."""
    # The kcr process, and any kicad-cli it starts, reads a fresh empty
    # KICAD_CONFIG_HOME, never the real KiCad configuration.
    with tempfile.TemporaryDirectory(
        prefix="kicad-config-home-", ignore_cleanup_errors=True
    ) as home:
        return subprocess.run(
            [sys.executable, "-m", "kicad_cruncher", *args],
            cwd=cwd or _PROJECT_ROOT,
            env={**os.environ, "KICAD_CONFIG_HOME": home},
            capture_output=True,
            text=True,
            check=False,
        )


def _write_synthetic_project(root: Path) -> Path:
    """Write a redistributable minimal KiCad project fixture."""
    project_path = root / "demo.kicad_pro"
    project_path.write_text(
        json.dumps(
            {
                "text_variables": {"TITLE": "Demo"},
                "schematic": {
                    "variants": [
                        {"name": "Default"},
                        {"name": "Alt", "description": "alternate assembly"},
                    ]
                },
            },
            indent=2,
        ),
        encoding="utf-8",
    )
    (root / "demo.kicad_sch").write_text(_MIN_SCH_TEXT, encoding="utf-8")
    (root / "demo.kicad_pcb").write_text(_MIN_PCB_TEXT, encoding="utf-8")
    return project_path


def _write_synthetic_cutout_pcb(root: Path) -> Path:
    """Write a minimal PCB with generic internal Edge.Cuts regions."""
    pcb_path = root / "cutout_regions.kicad_pcb"
    pcb_path.write_text(_SYNTHETIC_CUTOUT_PCB_TEXT, encoding="utf-8")
    return pcb_path


def _write_pcb_svg_config(root: Path, *, include_hlr: bool) -> Path:
    """Write a focused kicad_cruncher.pcb_svg.config.a0 test config."""
    config_path = root / "pcb.svg.config"
    views = [
        {
            "name": "top_view",
            "enabled": True,
            "group_id": "pcb-svg-view-top",
            "output_svg": "top_view/{board}__top_view.svg",
            "layers": ["BOARD_OUTLINE", "F.Cu", "F.SilkS"],
            "assembly_hlr_mode": "none",
        }
    ]
    if include_hlr:
        views = [
            {
                "name": "assembly_top_view",
                "enabled": True,
                "group_id": "pcb-svg-view-assembly-top",
                "output_svg": "assembly_top_view/{board}__assembly_top_view.svg",
                "layers": ["BOARD_OUTLINE", "F.Cu", "ASSEMBLY_HLR_TOP"],
                "assembly_hlr_mode": "outline",
                "styles": {"assembly_hlr": {"curve_mode": "polyline"}},
            }
        ]
    config_path.write_text(
        json.dumps(
            {
                "schema": "kicad_cruncher.pcb_svg.config.a0",
                "global": {"include_metadata": True, "show_empty_layers": False},
                "layer_outputs": {
                    "enabled": not include_hlr,
                    "layers": "auto",
                    "include_special_layers": ["BOARD_OUTLINE"],
                },
                "views": views,
            },
            indent=2,
        ),
        encoding="utf-8",
    )
    return config_path


def _write_pcb_svg_virtual_config(root: Path) -> Path:
    """Write a focused config for virtual layer composition tests."""
    config_path = root / "pcb.svg.config"
    config_path.write_text(
        json.dumps(
            {
                "schema": "kicad_cruncher.pcb_svg.config.a0",
                "global": {"include_metadata": True, "show_empty_layers": True},
                "layer_outputs": {"enabled": False},
                "views": [
                    {
                        "name": "board_cutouts",
                        "enabled": True,
                        "group_id": "pcb-svg-view-board-cutouts",
                        "output_svg": "views/{board}__board_cutouts.svg",
                        "layers": ["BOARD_OUTLINE", "BOARD_CUTOUTS"],
                        "assembly_hlr_mode": "none",
                    },
                    {
                        "name": "top_pin1_view",
                        "enabled": True,
                        "group_id": "pcb-svg-view-top-pin1",
                        "output_svg": "views/{board}__top_pin1_view.svg",
                        "layers": ["BOARD_OUTLINE", "F.Cu", "DRILLS", "SLOTS", "PIN1_TOP"],
                        "assembly_hlr_mode": "none",
                    },
                ],
            },
            indent=2,
        ),
        encoding="utf-8",
    )
    return config_path


def _kicad_cli_netlist_counts(case: RealWorldCase) -> tuple[int, int]:
    """Component and net counts from the case's kicad-cli netlist reference."""
    assert case.netlist is not None, case.key
    export = parse_sexp(case.netlist.read_text(encoding="utf-8"))
    if isinstance(export, list) and export and export[0] != "export" and len(export) == 1:
        export = export[0]
    components = find_element(export, "components")
    nets = find_element(export, "nets")
    return (
        len(find_all_elements(components, "comp")) if components is not None else 0,
        len(find_all_elements(nets, "net")) if nets is not None else 0,
    )


def _kicad_cli_page_count(case: RealWorldCase) -> int:
    """Pages kicad-cli plotted for the case's schematic reference."""
    assert case.sch_svg is not None, case.key
    return len(list(case.sch_svg.glob("*.svg")))


def _board_pad_types(pcb: KiCadPcb) -> set[str]:
    return {
        str(getattr(getattr(pad, "pad_type", ""), "value", getattr(pad, "pad_type", "")))
        for footprint in pcb.footprints
        for pad in footprint.pads
    }


def _read_json(path: Path) -> dict[str, Any]:
    """Read a JSON object from a generated artifact."""
    payload = json.loads(path.read_text(encoding="utf-8"))
    assert isinstance(payload, dict)
    return payload


def _schematic_enrichment_payload(svg_text: str) -> dict[str, Any]:
    root = ET.fromstring(svg_text)
    metadata = next(
        element
        for element in root.iter()
        if element.tag.rsplit("}", 1)[-1] == "metadata"
        and element.attrib.get("id") == "schematic-enrichment-d0"
    )
    payload = json.loads("".join(metadata.itertext()))
    assert isinstance(payload, dict)
    return payload


def _assert_design_review_bundle(
    output_dir: Path,
    *,
    expect_pcb_svgs: bool,
) -> dict[str, Any]:
    """Verify the design command emitted the D0 review bundle layout."""
    manifest_path = output_dir / "design_review_manifest.json"
    readme_path = output_dir / "README.md"

    assert manifest_path.exists()
    assert readme_path.exists()
    manifest = _read_json(manifest_path)
    assert manifest["schema"] == "kicad_cruncher.design_review_manifest.d0"
    assert manifest["status"] in {"complete", "partial"}
    assert manifest["files"]["readme"] == "README.md"
    assert manifest["files"]["review_summary"] == "review_summary.json"
    assert manifest["files"]["compilation"] == "compilation.json"
    assert manifest["files"]["report"] == "design_review_report.json"

    summary = _read_json(output_dir / "review_summary.json")
    assert summary["schema"] == "kicad_cruncher.design_review_summary.a0"
    assert (output_dir / "compilation.json").exists()
    assert (output_dir / "bom.csv").exists()
    assert (output_dir / "notes.json").exists()
    assert (output_dir / "design_review_report.json").exists()

    readme_text = readme_path.read_text(encoding="utf-8")
    assert "KiCad Design Review Bundle" in readme_text
    assert "review_summary.json" in readme_text
    assert "bom.csv" in readme_text
    assert "compilation.json" in readme_text

    design_entry = manifest["designs"][0]
    sheets = design_entry["sheets"]
    assert isinstance(sheets, list) and sheets
    for item in sheets:
        assert item["status"] == "written"
        svg_path = output_dir / item["svg"]
        layout_path = output_dir / item["layout"]
        assert svg_path.exists()
        assert layout_path.exists()
        schematic_svg = svg_path.read_text(encoding="utf-8")
        assert "<svg" in schematic_svg
        assert "kicad_cruncher.schematic.svg.enrichment.d0" in schematic_svg
        assert 'data-review-theme="kicad_cruncher.design_review.schematic_svg.a0"' in schematic_svg
        enrichment = _schematic_enrichment_payload(schematic_svg)
        assert (svg_path.parent / enrichment["compilation_artifact"]).resolve() == (
            output_dir / "compilation.json"
        ).resolve()
        layout = _read_json(layout_path)
        assert layout["schema"] == "kicad_cruncher.schematic_page_layout.a0"
        assert layout["svg"] == item["svg"]
        assert len(layout["view_box"]) == 4
        colors = {match.upper() for match in _SVG_COLOR_RE.findall(schematic_svg)}
        assert colors <= {"#000000", "#FFFFFF"}
        assert "#000000" in colors
        assert item["sheet_path"]
        assert item["page_ref"]

    boards = design_entry["boards"]
    assert isinstance(boards, list)
    if expect_pcb_svgs:
        assert len(boards) == 1
        board = boards[0]
        assert board["status"] == "written"
        assert (output_dir / board["pnp"]).exists()
        assert (output_dir / board["board_summary"]).exists()
        assert (output_dir / board["routing_context"]).exists()
        assert (output_dir / board["svg_manifest"]).exists()
        assert board["layers"]
    else:
        assert all(board.get("layers", []) == [] for board in boards)
    return manifest


def _assert_pcb_review_svg_contract(output_dir: Path, item: dict[str, Any]) -> None:
    """Verify a generated PCB review SVG carries the visual review contract."""
    svg_path = output_dir / item["file"]
    assert svg_path.exists()
    svg_text = svg_path.read_text(encoding="utf-8")
    assert 'data-review-theme="kicad_cruncher.design_review.pcb_svg.a0"' in svg_text
    assert f'data-review-layer="{item["layer"]}"' in svg_text
    assert 'data-review-draw-order="tracks,polygons-zones,edge-cuts,pads,drills-slots"' in svg_text
    assert "#000000" in svg_text
    root = ET.fromstring(svg_text)
    has_trace_or_zone = any(
        element.attrib.get("data-ref") in {"segment", "track_arc", "via", "zone_fill"}
        or element.attrib.get("data-primitive") in {"track", "via", "zone"}
        for element in root.iter()
    )
    if has_trace_or_zone:
        assert "#B8B8B8" in svg_text
    edge_cut_subtrees = [
        ET.tostring(element, encoding="unicode")
        for element in root.iter()
        if element.attrib.get("data-layer-name") == "Edge.Cuts"
        or "Edge.Cuts" in element.attrib.get("data-layer-names", "")
    ]
    assert edge_cut_subtrees
    assert any("#000000" in subtree for subtree in edge_cut_subtrees)
    assert all("#D0D0D0" not in subtree for subtree in edge_cut_subtrees)
    assert 'id="design-review-drills-slots"' not in svg_text
    assert "data-review-object=" not in svg_text
    assert "data-source-uuid=" not in svg_text
    assert "data-hole-plated=" not in svg_text
    assert 'data-hole-plating="non-plated"' not in svg_text
    if int(item["drill_slot_record_count"]) > 0:
        assert 'data-primitive="pad-hole"' in svg_text or 'data-primitive="via-hole"' in svg_text
        assert "data-hole-kind=" in svg_text
        assert "data-hole-plating=" in svg_text
        assert any(color in svg_text for color in ("#2563EB", "#0891B2", "#DC2626", "#F97316"))


def _review_attrs_by_source_uuid(
    svg_text: str,
    *,
    component: str,
) -> dict[str, dict[str, str]]:
    """Index KiCad Monkey enriched hole attributes for a component by owner UUID."""
    root = ET.fromstring(svg_text)
    attrs_by_uuid: dict[str, dict[str, str]] = {}
    for element in root.iter():
        attrs = element.attrib
        if attrs.get("data-primitive") not in {"pad-hole", "via-hole"}:
            continue
        if attrs.get("data-component") != component:
            continue
        source_uuid = attrs.get("data-hole-owner")
        if source_uuid:
            attrs_by_uuid[source_uuid] = dict(attrs)
    return attrs_by_uuid


def _review_svgs_by_source_uuid(
    svg_text: str,
    *,
    component: str,
) -> dict[str, str]:
    """Index KiCad Monkey enriched hole SVG subtrees for a component by owner UUID."""
    root = ET.fromstring(svg_text)
    svg_by_uuid: dict[str, str] = {}
    for element in root.iter():
        attrs = element.attrib
        if attrs.get("data-primitive") not in {"pad-hole", "via-hole"}:
            continue
        if attrs.get("data-component") != component:
            continue
        source_uuid = attrs.get("data-hole-owner")
        if source_uuid:
            svg_by_uuid[source_uuid] = ET.tostring(element, encoding="unicode")
    return svg_by_uuid


@pytest.mark.parametrize("pcb_path", _REAL_WORLD_BOARDS)
def test_cached_pcb_review_renderer_matches_direct_to_svg_contract(
    pcb_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Verify cached design-review rendering preserves direct SVG semantics."""
    pcb = KiCadPcb.from_file(pcb_path)
    render_cache = PcbSvgCompositionRenderCache(pcb, page=True)  # as the review builds it
    selected_layers = _pcb_copper_layers(pcb)

    for layer in selected_layers:
        direct_svg = pcb.to_svg(
            layers=[layer, "Edge.Cuts"],
            fill=_PCB_TRACE_COLOR,
            stroke=_PCB_TRACE_COLOR,
            black_and_white=False,
            profile="enriched",
        )
        direct_styled, direct_drill_count = _style_pcb_review_svg(str(direct_svg), layer)
        cached_svg = _cached_pcb_review_svg_text(pcb, render_cache, layer)
        cached_styled, cached_drill_count = _style_pcb_review_svg(cached_svg, layer)

        direct_root = ET.fromstring(direct_styled)
        cached_root = ET.fromstring(cached_styled)

        assert cached_drill_count == direct_drill_count
        assert cached_root.attrib["viewBox"] == direct_root.attrib["viewBox"]
        assert cached_root.attrib["width"] == direct_root.attrib["width"]
        assert cached_root.attrib["height"] == direct_root.attrib["height"]
        assert cached_styled == direct_styled


def test_design_command_generates_project_json(tmp_path: Path) -> None:
    """Verify design writes the D0 review bundle (and optional source docs)."""
    project_path = _write_synthetic_project(tmp_path)
    output_dir = tmp_path / "out"

    result = _run_cli("design", str(project_path), "-o", str(output_dir), "--include-source-docs")

    assert result.returncode == 0, result.stderr + result.stdout
    assert "Design review: starting bundle" in result.stdout
    assert "Design review: loading design" in result.stdout
    assert "Design review: rendering schematic SVG" in result.stdout
    summary = _read_json(output_dir / "review_summary.json")
    assert summary["schema"] == "kicad_cruncher.design_review_summary.a0"
    assert isinstance(summary["components"], dict)
    assert isinstance(summary["nets"], dict)
    src_payload = _read_json(output_dir / "source_documents" / "demo_design.json")
    assert src_payload["generator"] == "kicad_monkey"
    assert src_payload["project"]["text_variables"] == {"TITLE": "Demo"}
    assert "indexes" in src_payload
    _assert_design_review_bundle(output_dir, expect_pcb_svgs=False)


@pytest.mark.parametrize("command", ("design-review", "dr"))
def test_design_aliases_generate_review_bundle(tmp_path: Path, command: str) -> None:
    """Verify public aliases generate the same D0 review bundle shape."""
    project_path = _write_synthetic_project(tmp_path)
    output_dir = tmp_path / command

    result = _run_cli(command, str(project_path), "-o", str(output_dir))

    assert result.returncode == 0, result.stderr + result.stdout
    _assert_design_review_bundle(output_dir, expect_pcb_svgs=False)


@pytest.mark.parametrize(
    (
        "project_path",
        "output_name",
        "component_count",
        "net_count",
        "schematic_svg_count",
        "pcb_svg_count",
    ),
    _CORPUS_PROJECT_CASES,
)
def test_design_command_uses_copied_kicad_monkey_corpus_projects(
    tmp_path: Path,
    project_path: Path,
    output_name: str,
    component_count: int,
    net_count: int,
    schematic_svg_count: int,
    pcb_svg_count: int,
) -> None:
    """Verify design runs against copied real KiCad Monkey corpus projects."""
    output_dir = tmp_path / "out"

    result = _run_cli("design", str(project_path), "-o", str(output_dir))

    assert result.returncode == 0, result.stderr + result.stdout
    summary = _read_json(output_dir / "review_summary.json")
    assert summary["counts"]["components"] == component_count
    assert summary["counts"]["nets"] == net_count
    manifest = _assert_design_review_bundle(output_dir, expect_pcb_svgs=True)
    design_entry = manifest["designs"][0]
    layers = design_entry["boards"][0]["layers"]
    assert len(design_entry["sheets"]) == schematic_svg_count
    assert len(layers) == pcb_svg_count
    assert any(item["layer"] == "F.Cu" for item in layers)
    assert any(item["layer"] == "B.Cu" for item in layers)
    _assert_pcb_review_svg_contract(output_dir, layers[0])
    all_pcb_svg_text = "\n".join(
        (output_dir / item["file"]).read_text(encoding="utf-8") for item in layers
    )
    if output_name != "hlr_test_design.json":
        assert "#B8B8B8" in all_pcb_svg_text


@pytest.mark.parametrize("case", _REAL_WORLD_CASES, ids=lambda case: case.key)
def test_design_command_matches_kicad_cli_on_real_world_cases(
    tmp_path: Path,
    case: RealWorldCase,
) -> None:
    """Design bundles agree with kicad-cli's references for every real board."""
    output_dir = tmp_path / "out"

    result = _run_cli("design", str(case.project), "-o", str(output_dir))

    assert result.returncode == 0, result.stderr + result.stdout
    summary = _read_json(output_dir / "review_summary.json")
    component_count, net_count = _kicad_cli_netlist_counts(case)
    assert summary["counts"]["components"] == component_count
    assert summary["counts"]["nets"] == net_count
    has_board = case.board is not None
    manifest = _assert_design_review_bundle(output_dir, expect_pcb_svgs=has_board)
    design_entry = manifest["designs"][0]
    assert len(design_entry["sheets"]) == _kicad_cli_page_count(case)
    if not has_board:
        return
    layers = design_entry["boards"][0]["layers"]
    assert any(item["layer"] == "F.Cu" for item in layers)
    assert any(item["layer"] == "B.Cu" for item in layers)
    _assert_pcb_review_svg_contract(output_dir, layers[0])
    all_pcb_svg_text = "\n".join(
        (output_dir / item["file"]).read_text(encoding="utf-8") for item in layers
    )
    assert "#B8B8B8" in all_pcb_svg_text

    # Every drawn pad hole keeps its pad's plating: non-plated holes belong to
    # numberless NPTH pads, plated ones to PTH pads. The review colour follows
    # plating and `data-hole-kind`: round holes blue/red, slots cyan/orange.
    front_copper = next(item for item in layers if item["layer"] == "F.Cu")
    root = ET.fromstring((output_dir / front_copper["file"]).read_text(encoding="utf-8"))
    pad_holes = [
        element
        for element in root.iter()
        if element.attrib.get("data-primitive") == "pad-hole"
    ]
    expected_hole_colours = {
        ("plated", "round"): "#2563EB",
        ("plated", "slot"): "#0891B2",
        ("non_plated", "round"): "#DC2626",
        ("non_plated", "slot"): "#F97316",
    }
    for element in pad_holes:
        attrs = element.attrib
        subtree = ET.tostring(element, encoding="unicode")
        if attrs.get("data-pad-type") == "np_thru_hole":
            assert attrs["data-hole-plating"] == "non_plated", attrs
            assert "data-pad-number" not in attrs, attrs
        elif attrs.get("data-pad-type") == "thru_hole":
            assert attrs["data-hole-plating"] == "plated", attrs
        else:
            continue
        hole_kind = "slot" if attrs.get("data-hole-kind") == "slot" else "round"
        expected = expected_hole_colours[(attrs["data-hole-plating"], hole_kind)]
        assert expected in subtree, (attrs.get("data-pad-designator"), hole_kind, subtree)
    pad_types = _board_pad_types(KiCadPcb.from_file(case.board))
    plating = {element.attrib.get("data-hole-plating") for element in pad_holes}
    assert ("non_plated" in plating) == ("np_thru_hole" in pad_types)


def test_design_command_can_auto_detect_single_project(tmp_path: Path) -> None:
    """Verify design auto-detects one project in the working directory."""
    _write_synthetic_project(tmp_path)

    result = _run_cli("design", "--include-source-docs", "--no-indexes", cwd=tmp_path)

    assert result.returncode == 0, result.stderr + result.stdout
    out_dir = tmp_path / "output" / "design_review"
    src_payload = _read_json(out_dir / "source_documents" / "demo_design.json")
    assert "indexes" not in src_payload
    _assert_design_review_bundle(out_dir, expect_pcb_svgs=False)


def test_design_review_agent_can_trace_svg_to_connectivity_and_back(tmp_path: Path) -> None:
    """Consume only D0 bundle files to navigate review_summary -> layout -> SVG -> compilation."""
    project_path = _REAL_PROJECT.project
    output_dir = tmp_path / "agent-review"

    result = _run_cli("dr", str(project_path), "-o", str(output_dir))

    assert result.returncode == 0, result.stderr + result.stdout
    manifest = _read_json(output_dir / "design_review_manifest.json")
    summary = _read_json(output_dir / manifest["files"]["review_summary"])
    compilation = _read_json(output_dir / manifest["files"]["compilation"])
    assert compilation["schema"] == "kicad_monkey.compiled_schematic_graph.a0"
    assert summary["components"]
    assert summary["nets"]

    matched_component = False
    for sheet in manifest["designs"][0]["sheets"]:
        layout = _read_json(output_dir / sheet["layout"])
        svg_root = ET.fromstring((output_dir / sheet["svg"]).read_text("utf-8"))
        svg_uuids = {
            e.get("data-uuid") or e.get("id")
            for e in svg_root.iter()
            if e.get("data-uuid") or e.get("id")
        }
        for designator, entry in layout["components"].items():
            if designator in summary["components"]:
                assert entry["svg_id"] in svg_uuids
                assert len(entry["bbox"]) == 4
                matched_component = True
                break
        if matched_component:
            break
    assert matched_component


def test_design_command_rejects_pcb_only_input(tmp_path: Path) -> None:
    """Verify the first design command slice rejects PCB-only inputs."""
    pcb_path = tmp_path / "demo.kicad_pcb"
    pcb_path.write_text(_MIN_PCB_TEXT, encoding="utf-8")

    result = _run_cli("design", str(pcb_path), cwd=tmp_path)

    assert result.returncode == 1
    assert "Unsupported file type" in result.stdout


def test_pcb_svg_command_uses_public_kicad_pcb_with_explicit_config(tmp_path: Path) -> None:
    """Exercise pcb-svg layer outputs and configured views against a copied PCB."""
    config_path = _write_pcb_svg_config(tmp_path, include_hlr=False)
    output_dir = tmp_path / "pcb-svg"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_HLR_TEST_PCB),
        "--config",
        str(config_path),
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    manifest = json.loads((output_dir / "hlr_test__views.json").read_text(encoding="utf-8"))
    assert manifest["schema"] == "pcb.svg.manifest.a0"
    assert manifest["board"] == "hlr_test"
    assert "F.Cu" in manifest["layer_outputs"]
    assert "B.Cu" not in manifest["layer_outputs"]
    assert manifest["layer_outputs"]["F.Cu"]["layers"] == [
        "F.Cu",
        "Edge.Cuts",
        "DRILLS",
        "SLOTS",
    ]
    assert manifest["layer_outputs"]["F.Cu"]["context_layers"] == [
        "Edge.Cuts",
        "DRILLS",
        "SLOTS",
    ]
    assert manifest["layer_outputs"]["Edge.Cuts"]["layers"] == ["Edge.Cuts"]
    assert manifest["layer_outputs"]["Edge.Cuts"]["context_layers"] == []
    assert manifest["layer_outputs"]["BOARD_OUTLINE"]["virtual"] is True
    assert manifest["layer_outputs"]["BOARD_OUTLINE"]["layers"] == ["BOARD_OUTLINE"]
    assert (output_dir / "layers" / "hlr_test__F.Cu.svg").exists()
    assert not (output_dir / "layers" / "hlr_test__B.Cu.svg").exists()
    assert (output_dir / "layers" / "hlr_test__Edge.Cuts.svg").exists()
    assert (output_dir / "layers" / "hlr_test__virtual__board_outline.svg").exists()
    front_layer_svg = (output_dir / "layers" / "hlr_test__F.Cu.svg").read_text(encoding="utf-8")
    edge_cuts_svg = (output_dir / "layers" / "hlr_test__Edge.Cuts.svg").read_text(encoding="utf-8")
    assert 'data-layer-name="Edge.Cuts"' in front_layer_svg
    assert 'data-layer-token="BOARD_OUTLINE"' not in front_layer_svg
    assert 'data-layer-token="BOARD_OUTLINE"' not in edge_cuts_svg
    assert 'data-layer-token="DRILLS"' not in edge_cuts_svg
    assert 'data-layer-token="SLOTS"' not in edge_cuts_svg
    assert (output_dir / "top_view" / "hlr_test__top_view.svg").exists()


def test_pcb_svg_layer_context_and_virtual_outputs_can_be_disabled(
    tmp_path: Path,
) -> None:
    """Verify physical outputs can stay raw while standalone virtual files are disabled."""
    config_path = _write_pcb_svg_config(tmp_path, include_hlr=False)
    config_payload = _read_json(config_path)
    config_payload["layer_outputs"]["add_edge_cuts_to_physical_layers"] = False
    config_payload["layer_outputs"]["add_drills_to_physical_layers"] = False
    config_payload["layer_outputs"]["add_slots_to_physical_layers"] = False
    config_payload["layer_outputs"]["write_virtual_layers"] = False
    config_path.write_text(json.dumps(config_payload, indent=2), encoding="utf-8")
    output_dir = tmp_path / "pcb-svg"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_HLR_TEST_PCB),
        "--config",
        str(config_path),
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    manifest = _read_json(output_dir / "hlr_test__views.json")
    assert manifest["layer_outputs"]["F.Cu"]["layers"] == ["F.Cu"]
    assert manifest["layer_outputs"]["F.Cu"]["context_layers"] == []
    assert "BOARD_OUTLINE" not in manifest["layer_outputs"]
    assert "DRILLS" not in manifest["layer_outputs"]
    assert "SLOTS" not in manifest["layer_outputs"]
    assert not (output_dir / "layers" / "hlr_test__virtual__board_outline.svg").exists()
    front_layer_svg = (output_dir / "layers" / "hlr_test__F.Cu.svg").read_text(encoding="utf-8")
    root = ET.fromstring(front_layer_svg)
    assert not any(element.attrib.get("data-layer-name") == "Edge.Cuts" for element in root.iter())
    assert 'data-layer-token="DRILLS"' not in front_layer_svg
    assert 'data-layer-token="SLOTS"' not in front_layer_svg


def test_pcb_svg_default_config_writes_views_only(tmp_path: Path) -> None:
    """Verify generated defaults do not emit standalone layer SVG files."""
    config_path = tmp_path / "pcb.svg.config"
    config_path.write_text(_default_pcb_svg_config_text(), encoding="utf-8")
    output_dir = tmp_path / "pcb-svg"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_HLR_TEST_PCB),
        "--config",
        str(config_path),
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    manifest = _read_json(output_dir / "hlr_test__views.json")
    assert manifest["layer_outputs"] == {}
    assert set(manifest["views"]) == {
        "top_assy_view",
        "bottom_assy_view",
        "top_diode_view",
        "bottom_diode_view",
    }
    assert (output_dir / "views" / "hlr_test__top_assy_view.svg").exists()
    assert (output_dir / "views" / "hlr_test__bottom_assy_view.svg").exists()
    assert (output_dir / "views" / "hlr_test__top_diode_view.svg").exists()
    assert (output_dir / "views" / "hlr_test__bottom_diode_view.svg").exists()
    assert not (output_dir / "layers").exists()


@pytest.mark.parametrize("pcb_path", _REAL_WORLD_BOARDS)
def test_pcb_svg_auto_layer_outputs_skip_table_only_physical_layers(pcb_path: Path) -> None:
    """Verify auto layer outputs do not render table-only physical layers by default."""
    pcb = KiCadPcb.from_file(pcb_path)
    table_layers = {
        str(getattr(layer, "canonical_name", None) or getattr(layer, "name", None) or "")
        for layer in getattr(pcb, "layers", [])
    }
    config = _PcbSvgConfig.default()

    physical, virtual = _layer_output_token_groups(config, pcb)
    active = _active_pcb_layers(pcb)
    inactive = table_layers - active

    assert set(physical) <= active
    assert "F.Cu" in physical
    assert "B.Cu" in physical
    assert "Edge.Cuts" in physical
    assert not inactive.intersection(physical)
    assert "BOARD_OUTLINE" in virtual
    assert "ASSEMBLY_DESIGNATORS_TOP" in virtual

    config.global_options.show_empty_layers = True
    physical_with_empty, _virtual_with_empty = _layer_output_token_groups(config, pcb)
    assert inactive <= set(physical_with_empty)


def test_pcb_svg_default_config_exposes_review_virtual_views() -> None:
    """Verify the default A0 config includes the expected virtual layer views."""
    config = _PcbSvgConfig.default()
    views = {view.name: view for view in config.views}

    assert config.layer_outputs["enabled"] is False
    assert config.layer_outputs["layers"] == "auto"
    assert config.layer_outputs["add_edge_cuts_to_physical_layers"] is True
    assert config.layer_outputs["add_drills_to_physical_layers"] is True
    assert config.layer_outputs["add_slots_to_physical_layers"] is True
    assert config.layer_outputs["write_virtual_layers"] is True
    assert config.layer_outputs["include_special_layers"] == [
        "BOARD_OUTLINE",
        "BOARD_CUTOUTS",
        "DRILLS",
        "SLOTS",
        "ASSEMBLY_HLR_TOP_OUTLINE",
        "ASSEMBLY_HLR_TOP_DETAIL",
        "ASSEMBLY_HLR_BOTTOM_OUTLINE",
        "ASSEMBLY_HLR_BOTTOM_DETAIL",
        "ASSEMBLY_BOUNDS_TOP_MODEL",
        "ASSEMBLY_BOUNDS_BOTTOM_MODEL",
        "ASSEMBLY_BOUNDS_TOP_PADS",
        "ASSEMBLY_BOUNDS_BOTTOM_PADS",
        "ASSEMBLY_DESIGNATORS_TOP",
        "ASSEMBLY_DESIGNATORS_BOTTOM",
    ]
    assert config.pin1.exclude_designators == ["R", "C", "L", "F", "FB", "FU", "SW"]
    assert config.pin1.exclude_single_pin is True
    assert config.global_options.styles["pin1_marker"]["pad_diameter_ratio"] == 0.60
    assert config.global_options.styles["board_outline"]["max_arc_segment_mm"] == 1.0
    assert config.global_options.styles["board_outline"]["max_curve_segment_mm"] == 0.5
    assert config.global_options.styles["board_outline"]["max_circle_segment_mm"] == 1.0
    assert config.global_options.styles["board_outline"]["max_arc_segments"] == 2048
    assert config.global_options.styles["assembly_hlr"]["opacity"] == 0.75
    assert config.global_options.styles["illustration"]["opacity"] == 0.25
    assert config.global_options.styles["assembly_designators"]["color"] == "#0094FFA0"
    assert config.global_options.styles["assembly_designators"]["opacity"] == 1.0
    for removed in ("min_font_size_mm", "rotation_aspect_threshold", "rotation_direction"):
        assert removed not in config.global_options.styles["assembly_designators"]
    assert set(views) == {
        "top_assy_view",
        "bottom_assy_view",
        "top_diode_view",
        "bottom_diode_view",
    }
    assert "top_view" not in views
    assert "bottom_view" not in views
    assert "board_cutouts" not in views
    assert "top_pin1_view" not in views
    assert "bottom_pin1_view" not in views
    assert "top_hlr_bounding_boxes" not in views
    assert "bottom_hlr_bounding_boxes" not in views
    assert "top_model_bounding_boxes" not in views
    assert "bottom_model_bounding_boxes" not in views
    assert "top_pad_bounding_boxes" not in views
    assert "bottom_pad_bounding_boxes" not in views
    assert views["top_assy_view"].layers == [
        "BOARD_OUTLINE",
        "BOARD_CUTOUTS",
        "F.Cu",
        "DRILLS",
        "SLOTS",
        "F.SilkS",
        "ASSEMBLY_HLR_TOP",
        "ILLUSTRATION_TOP",
        "ASSEMBLY_DESIGNATORS_TOP",
        "PIN1_TOP",
    ]
    assert views["top_assy_view"].assembly_hlr_mode == "outline"
    resolved_top = config.resolved_styles_for_view(views["top_assy_view"])
    assert resolved_top["drills"]["plated_color"] == "#D0D0D0"
    assert resolved_top["drills"]["non_plated_color"] == "#ADD8E6"
    assert resolved_top["slots"]["plated_color"] == "#D0D0D0"
    assert resolved_top["slots"]["non_plated_color"] == "#ADD8E6"
    assert resolved_top["smd_pads"]["color"] == "#DDDDDD"
    assert resolved_top["through_hole_pads"]["color"] == "#DDDDDD"
    assert resolved_top["copper_traces"]["color"] == "#EEEEEE"
    assert resolved_top["vias"]["color"] == "#EEEEEE"
    assert resolved_top["copper_polygons"]["color"] == "#EEEEEE"
    assert resolved_top["silkscreen_component_graphics"]["enabled"] is False
    assert resolved_top["silkscreen_designators"]["enabled"] is False
    assert resolved_top["illustration"]["opacity"] == 0.25
    assert (
        resolved_top["assembly_designators"]["font_family"]
        == "Consolas, 'Liberation Mono', 'Courier New', monospace"
    )
    assert resolved_top["assembly_designators"]["font_weight"] == "700"
    assert views["bottom_assy_view"].layers == [
        "BOARD_OUTLINE",
        "BOARD_CUTOUTS",
        "B.Cu",
        "DRILLS",
        "SLOTS",
        "B.SilkS",
        "ASSEMBLY_HLR_BOTTOM",
        "ILLUSTRATION_BOTTOM",
        "ASSEMBLY_DESIGNATORS_BOTTOM",
        "PIN1_BOTTOM",
    ]
    assert views["bottom_assy_view"].assembly_hlr_mode == "outline"
    assert views["top_diode_view"].layers == [
        "BOARD_OUTLINE",
        "BOARD_CUTOUTS",
        "F.Cu",
        "DRILLS",
        "SLOTS",
        "DIODES_TOP",
    ]
    assert views["bottom_diode_view"].layers == [
        "BOARD_OUTLINE",
        "BOARD_CUTOUTS",
        "B.Cu",
        "DRILLS",
        "SLOTS",
        "DIODES_BOTTOM",
    ]


def test_pcb_svg_pin1_view_aliases_select_merged_assembly_views() -> None:
    """Verify old default view aliases select the merged assembly views."""
    config = _PcbSvgConfig.default()

    _apply_pcb_view_selection(config, "top,top-pin1,bottom,bottom-pin1,board-cutouts")

    enabled_views = {view.name for view in config.views if view.enabled}
    assert enabled_views == {"top_assy_view", "bottom_assy_view"}
    assert config.layer_outputs["enabled"] is False

    _apply_pcb_view_selection(config, "assembly-top,diodes")
    enabled_views = {view.name for view in config.views if view.enabled}
    assert enabled_views == {"top_assy_view", "top_diode_view", "bottom_diode_view"}


def test_pcb_svg_removed_simple_projection_aliases_are_rejected() -> None:
    """Verify old simple config terms are no longer accepted."""
    with pytest.raises(ValueError, match="Unsupported assembly_hlr_mode"):
        _PcbSvgViewConfig.from_dict(
            {
                "name": "old_simple",
                "layers": ["ASSEMBLY_HLR_TOP_OUTLINE"],
                "assembly_hlr_mode": "simple",
            }
        )

    assert normalize_layer_token("HLR_BOTTOM_SIMPLE") == "HLR_BOTTOM_SIMPLE"


def test_pcb_svg_default_config_documents_virtual_layers_and_overrides(tmp_path: Path) -> None:
    """Verify the generated config is documented JSONC and still parses."""
    text = _default_pcb_svg_config_text()

    assert text.startswith("// kicad-cruncher pcb-svg configuration.")
    assert "Projection for standalone ASSEMBLY_HLR_* and ASSEMBLY_DESIGNATORS_*" in text
    assert "View projection mode for ASSEMBLY_HLR_TOP/BOTTOM tokens" in text
    assert "Canvas bounds mode Options: board_outline, all_geometry." in text
    assert "The generated default writes only configured views." in text
    assert "Default is disabled so the command writes configured views only." in text
    assert "To enable standalone layer outputs, set enabled to true. Example:" in text
    assert '/*   "enabled": true, */' in text
    assert '"enabled": false' in text
    assert "ASSEMBLY_HLR_TOP_SIMPLE" not in text
    assert '"simple"' not in text

    for token in sorted(PCB_SVG_SPECIAL_LAYERS):
        assert token in text

    config_path = tmp_path / "pcb.svg.config"
    config_path.write_text(text, encoding="utf-8")
    payload = load_json_config(config_path)
    assert payload["schema"] == "kicad_cruncher.pcb_svg.config.a0"

    assert "Per-view style overrides merged over global styles." in text
    assert "Global pin-1 marker selection policy." in text
    assert "A key that is a designator on the board, for example" in text


def test_pcb_svg_generated_config_lists_the_assembly_part_rules(tmp_path: Path) -> None:
    """The generated config's components hold the assembly part rules (plan step 17).

    Groups in rule order with one comment each, parts in board order, the first
    part of a repeated designator deciding, keys JSON-escaped; a visible model
    takes no entry and a hidden one counts as none. TP1 then draws in its pad's shape.
    """

    def part(ref: str, body: str, x: int) -> str:
        return (
            f'(footprint "T:P" (layer "F.Cu") (at {x} 10) (property "Reference" "{ref}") {body})'
        )

    def smd(number: int, x: int = 0) -> str:
        return f'(pad "{number}" smd rect (at {x} 0) (size 1 1) (layers "F.Cu" "F.Mask"))'

    edge = '(fp_line (start 0 0) (end 5 0) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts"))'
    hole = '(pad "" np_thru_hole circle (at 0 0) (size 2 2) (drill 2) (layers "*.Cu" "*.Mask"))'
    parts = [
        part("U1", smd(1) + smd(2, 2) + '(model "u1.step")', 2),
        part("U2", smd(1) + smd(2, 2) + '(model "u2.step" (hide yes))', 4),
        part("JEDEC1", edge + smd(1), 6),
        part("LOGO1", "(attr board_only)", 8),
        part("MH1", "", 10),
        part("TP1", smd(1), 12),
        part("H1", hole, 14),
        part("M1", smd(1) + smd(1, 2), 16),
        part('X\\"1', smd(1), 18),
        part("J1", smd(1) + smd(2, 2), 20),
        part("TP1", smd(1) + smd(2, 2), 22),
    ]
    outline = (
        '(gr_rect (start 0 0) (end 40 20) (stroke (width 0.1) (type solid)) (fill none) '
        '(layer "Edge.Cuts"))'
    )
    board = tmp_path / "board.kicad_pcb"
    board.write_text(
        f"(kicad_pcb (version 20260101) (general (thickness 1.6)) {outline} {' '.join(parts)})",
        encoding="utf-8",
    )
    config_path = tmp_path / "pcb.svg.config"

    pcb_svg_cmd._write_default_pcb_svg_config(config_path, board)

    text = config_path.read_text(encoding="utf-8")
    assert (
        "\n".join(
            [
                '  "components": {',
                "    // Excluded: no 3D model; the footprint draws on Edge.Cuts (board template)",
                '    "JEDEC1": { "projection": "none", "show_designator": false },',
                "    // Excluded: board_only (not in the schematic)",
                '    "LOGO1": { "projection": "none", "show_designator": false },',
                "    // Excluded: no pads and no 3D model",
                '    "MH1": { "projection": "none", "show_designator": false },',
                "    // No 3D model; one pad or holes only: outline in the pad's shape",
                '    "TP1": { "projection": "pad_shape" },',
                '    "H1": { "projection": "pad_shape" },',
                '    "M1": { "projection": "pad_shape" },',
                '    "X\\"1": { "projection": "pad_shape" },',
                "    // No 3D model; several pads: box around all pads and holes",
                '    "U2": { "projection": "pad_bounds" },',
                '    "J1": { "projection": "pad_bounds" }',
                "  },",
            ]
        )
        in text
    )
    config = pcb_svg_cmd._load_pcb_svg_config(config_path)
    resolved = config.component("TP1")
    assert resolved is not None and resolved.projection == "pad_shape"
    pcb = KiCadPcb.from_file(board)
    rendered = "\n".join(
        _render_footprint_hlr(
            pcb,
            board,
            pcb.footprints[5],
            designator="TP1",
            side="top",
            mode="pad_shape",
            styles=config.global_options.styles,
            color="#000000",
            line_width=0.12,
            opacity=0.75,
            bbox=compute_pcb_svg_bounding_box(pcb, None),
        )
    )
    assert 'data-projection="pad_shape"' in rendered and "<path " in rendered


def test_pcb_svg_hlr_test_model_pose_matches_kicad_step_order() -> None:
    """Verify the HLR fixture pose resolves KiCad model offset and rotations."""
    pcb = KiCadPcb.from_file(_CORPUS_HLR_TEST_PCB)
    footprint = pcb.footprints[0]
    model = footprint.models[0]

    pose = kicad_model_pose(pcb, footprint, model)
    bbox = compute_pcb_svg_bounding_box(pcb, None)
    origin_svg = board_world_to_svg((pose.matrix[0][3], pose.matrix[1][3]), bbox=bbox)

    assert pose.side == "top"
    assert pose.board_thickness_mm == pytest.approx(1.6)
    assert pose.matrix[0][3] == pytest.approx(136.5208)
    assert pose.matrix[1][3] == pytest.approx(-96.15)
    assert pose.matrix[2][3] == pytest.approx(1.6)
    assert pose.matrix[0][0] == pytest.approx(0.0, abs=1e-9)
    assert pose.matrix[1][0] == pytest.approx(-1.0)
    assert pose.matrix[2][1] == pytest.approx(1.0)
    assert pose.matrix[0][2] == pytest.approx(-1.0)
    # The canvas starts half the outline's 0.05 mm stroke outside its centreline.
    assert origin_svg == pytest.approx((25.5458, 12.175))


def test_pcb_svg_reuses_hlr_projection_for_repeated_model_instances(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Verify repeated model instances share one cached Geometer projection."""
    pcb = KiCadPcb.from_file(_CORPUS_HLR_TEST_PCB)
    footprint_a = pcb.footprints[0]
    footprint_b = deepcopy(footprint_a)
    footprint_b.at_x = float(footprint_a.at_x) + 25.0
    bbox = compute_pcb_svg_bounding_box(pcb, None)
    styles = _PcbSvgConfig.default().global_options.styles
    cache = _get_assembly_projection_cache()
    cache._projection_by_key.clear()
    pcb_svg_cmd._STEP_BYTES_CACHE.clear()

    decode_calls = 0
    project_calls = 0

    def fake_decode(_file: object) -> bytes:
        nonlocal decode_calls
        decode_calls += 1
        return b"same-step"

    def fake_project_with_geometer(**_kwargs: object) -> _AssemblyProjectedGeometry:
        nonlocal project_calls
        project_calls += 1
        return _AssemblyProjectedGeometry(
            outline_line_segments=(((0.0, 0.0), (1.0, 0.0)),),
            outline_arcs=(),
            detail_line_segments=(((0.0, 0.0), (0.0, 1.0)),),
            detail_arcs=(),
        )

    # Monkey's per-board decoder calls this once per distinct payload.
    monkeypatch.setattr(kicad_embedded_resources, "decode_embedded_file", fake_decode)
    monkeypatch.setattr(cache, "_project_with_geometer", fake_project_with_geometer)

    rendered_a = pcb_svg_cmd._render_footprint_geometer_hlr(
        pcb,
        _CORPUS_HLR_TEST_PCB,
        footprint_a,
        side="top",
        mode="outline",
        styles=styles,
        bbox=bbox,
    )
    rendered_b = pcb_svg_cmd._render_footprint_geometer_hlr(
        pcb,
        _CORPUS_HLR_TEST_PCB,
        footprint_b,
        side="top",
        mode="outline",
        styles=styles,
        bbox=bbox,
    )

    assert decode_calls == 1
    assert project_calls == 1
    assert rendered_a != rendered_b


def test_pcb_svg_reuses_model_bounds_for_repeated_model_instances(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Verify repeated model instances share one cached Geometer bounds result."""
    pcb = KiCadPcb.from_file(_CORPUS_HLR_TEST_PCB)
    footprint_a = pcb.footprints[0]
    footprint_b = deepcopy(footprint_a)
    footprint_b.at_x = float(footprint_a.at_x) + 25.0
    bbox = compute_pcb_svg_bounding_box(pcb, None)
    pcb_svg_cmd._STEP_BYTES_CACHE.clear()
    pcb_svg_cmd._MODEL_BOUNDS_CACHE.clear()

    decode_calls = 0
    bounds_calls = 0

    def fake_decode(_file: object) -> bytes:
        nonlocal decode_calls
        decode_calls += 1
        return b"same-step"

    class _FakeBoundsResult:
        bounds = {"min": [0.0, 0.0, 0.0], "max": [1.0, 2.0, 3.0]}

    class _FakeGeometer:
        @staticmethod
        def model_bounds(*_args: object, **_kwargs: object) -> _FakeBoundsResult:
            nonlocal bounds_calls
            bounds_calls += 1
            return _FakeBoundsResult()

    # Monkey's per-board decoder calls this once per distinct payload.
    monkeypatch.setattr(kicad_embedded_resources, "decode_embedded_file", fake_decode)
    monkeypatch.setitem(sys.modules, "geometer", _FakeGeometer)

    rect_a = pcb_svg_cmd._footprint_model_bounds_rect_values(
        pcb,
        _CORPUS_HLR_TEST_PCB,
        footprint_a,
        bbox=bbox,
    )
    rect_b = pcb_svg_cmd._footprint_model_bounds_rect_values(
        pcb,
        _CORPUS_HLR_TEST_PCB,
        footprint_b,
        bbox=bbox,
    )

    assert decode_calls == 1
    assert bounds_calls == 1
    assert rect_a is not None
    assert rect_b is not None
    assert rect_a != rect_b


def test_pcb_svg_bottom_projection_normalizes_camera_x_to_board_x() -> None:
    """Verify bottom HLR camera coordinates are mapped back to board-world X."""
    geometry = _AssemblyProjectedGeometry(
        outline_line_segments=(((-10.0, -2.0), (-8.0, -2.0)),),
        outline_arcs=(
            _AssemblyProjectedArc(
                start=(-10.0, -1.0),
                end=(-8.0, -1.0),
                center=(-9.0, -1.0),
                radius=1.0,
                extent_rad=1.5708,
                ccw=True,
                full_circle=False,
            ),
        ),
        detail_line_segments=(((-7.0, -3.0), (-6.0, -3.0)),),
        detail_arcs=(),
    )

    normalized = _normalize_projected_geometry(geometry, flip_x=True)

    assert normalized.outline_line_segments[0][0] == pytest.approx((10.0, -2.0))
    assert normalized.outline_line_segments[0][1] == pytest.approx((8.0, -2.0))
    assert normalized.detail_line_segments[0][0] == pytest.approx((7.0, -3.0))
    assert normalized.detail_line_segments[0][1] == pytest.approx((6.0, -3.0))
    assert normalized.outline_arcs[0].start == pytest.approx((10.0, -1.0))
    assert normalized.outline_arcs[0].end == pytest.approx((8.0, -1.0))
    assert normalized.outline_arcs[0].center == pytest.approx((9.0, -1.0))
    assert normalized.outline_arcs[0].ccw is False
    assert _normalize_projected_geometry(geometry, flip_x=False) is geometry


def test_pcb_svg_hlr_debug_layers_emit_all_projection_and_bounds_modes(
    tmp_path: Path,
) -> None:
    """Verify standalone layer outputs expose HLR and bounds modes separately."""
    config_path = _write_pcb_svg_config(tmp_path, include_hlr=False)
    config_payload = _read_json(config_path)
    config_payload["layer_outputs"]["include_special_layers"] = [
        "ASSEMBLY_HLR_TOP_OUTLINE",
        "ASSEMBLY_HLR_TOP_DETAIL",
        "ASSEMBLY_BOUNDS_TOP_MODEL",
        "ASSEMBLY_BOUNDS_TOP_PADS",
        "ASSEMBLY_HLR_BOTTOM_OUTLINE",
        "ASSEMBLY_HLR_BOTTOM_DETAIL",
        "ASSEMBLY_BOUNDS_BOTTOM_MODEL",
        "ASSEMBLY_BOUNDS_BOTTOM_PADS",
    ]
    config_path.write_text(json.dumps(config_payload, indent=2), encoding="utf-8")
    output_dir = tmp_path / "pcb-svg-hlr-layers"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_HLR_TEST_PCB),
        "--config",
        str(config_path),
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    manifest = _read_json(output_dir / "hlr_test__views.json")
    for token in config_payload["layer_outputs"]["include_special_layers"]:
        assert manifest["layer_outputs"][token]["virtual"] is True

    layers_dir = output_dir / "layers"
    top_outline = (layers_dir / "hlr_test__virtual__assembly_hlr_top_outline.svg").read_text(
        encoding="utf-8"
    )
    top_detail = (layers_dir / "hlr_test__virtual__assembly_hlr_top_detail.svg").read_text(
        encoding="utf-8"
    )
    top_model = (layers_dir / "hlr_test__virtual__assembly_bounds_top_model.svg").read_text(
        encoding="utf-8"
    )
    top_pads = (layers_dir / "hlr_test__virtual__assembly_bounds_top_pads.svg").read_text(
        encoding="utf-8"
    )
    bottom_model_path = layers_dir / "hlr_test__virtual__assembly_bounds_bottom_model.svg"

    assert 'data-assembly-symbol="outline"' in top_outline
    assert 'data-projection="outline"' in top_outline
    assert "<line " in top_outline
    assert 'data-assembly-symbol="detail"' in top_detail
    assert 'data-projection="detail"' in top_detail
    assert 'data-bounds-kind="model"' in top_model
    assert 'data-projection="model_bounds"' in top_model
    assert 'data-bounds-kind="pads"' in top_pads
    assert 'data-projection="pad_bounds"' in top_pads
    assert bottom_model_path.exists()


def test_pcb_svg_component_hlr_overrides_apply_projection_and_style(
    tmp_path: Path,
) -> None:
    """Verify exact component HLR overrides affect projection and style."""
    config_path = _write_pcb_svg_config(tmp_path, include_hlr=True)
    config_payload = _read_json(config_path)
    config_payload["components"] = {
        # A selector applies beneath the exact designator, field by field.
        "U*": {"projection": "pad_bounds", "assembly_hlr": {"color": "#654321", "opacity": 0.5}},
        "U1": {
            "projection": "model_bounds",
            "assembly_hlr": {
                "color": "#123456",
                "line_width_mm": 0.33,
            },
        },
    }
    config_path.write_text(json.dumps(config_payload, indent=2), encoding="utf-8")
    output_dir = tmp_path / "pcb-svg-component-hlr"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_HLR_TEST_PCB),
        "--config",
        str(config_path),
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    svg_text = (output_dir / "assembly_top_view" / "hlr_test__assembly_top_view.svg").read_text(
        encoding="utf-8"
    )
    root = ET.fromstring(svg_text)
    component_group = next(
        element
        for element in root.iter()
        if element.attrib.get("data-component") == "U1"
        and element.attrib.get("data-projection") == "model_bounds"
    )

    assert component_group.attrib["stroke"] == "#123456"
    assert component_group.attrib["stroke-width"] == "0.33"
    assert component_group.attrib["opacity"] == "0.5"
    assert any(
        element.attrib.get("data-bounds-kind") == "model" for element in component_group.iter()
    )


@pytest.mark.parametrize("pcb_path", _REAL_WORLD_BOARDS)
def test_pcb_svg_model_less_outline_falls_back_to_pad_bounds(pcb_path: Path) -> None:
    """Verify no-model footprints fall back to pad_shape (1 pad/hole) or pad box (multi-pad)."""
    pcb = KiCadPcb.from_file(pcb_path)
    bbox = compute_pcb_svg_bounding_box(pcb, None)
    styles = _PcbSvgConfig.default().global_options.styles
    for footprint in pcb.footprints:
        if getattr(footprint, "models", []):
            continue
        if not any(getattr(pad, "drill", None) for pad in footprint.pads):
            continue
        designator = footprint.get_property_value("Reference", "")
        side = "bottom" if str(getattr(footprint, "layer", "")).startswith("B.") else "top"
        shapes = footprint_pad_shapes(footprint, side, (float(bbox.min_x), float(bbox.min_y)))
        rendered = _render_footprint_hlr(
            pcb,
            pcb_path,
            footprint,
            designator=designator,
            side=side,
            mode="outline",
            styles=styles,
            color="#000000",
            line_width=0.12,
            opacity=0.75,
            bbox=bbox,
        )
        svg = "\n".join(rendered)

        assert 'data-projection="outline"' in svg, designator
        expected_kind = "pad_shape" if len(shapes) == 1 else "pads"
        assert f'data-bounds-kind="{expected_kind}"' in svg, designator
        assert 'opacity="0.75"' in svg, designator


def test_pcb_svg_hlr_no_model_single_pad_uses_pad_shape_and_multi_pad_uses_box(
    tmp_path: Path,
) -> None:
    """1-pad no-model footprints draw exact pad_shape; multi-pad ones draw pad_bounds."""
    pcb_text = """(kicad_pcb
      (version 20240108) (generator pcbnew)
      (general (thickness 1.6))
      (layers
        (0 "F.Cu" signal) (31 "B.Cu" signal)
        (37 "F.SilkS" user) (44 "Edge.Cuts" user))
      (gr_rect (start 0 0) (end 20 10)
        (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
      (footprint "TestPoint:TP_Circle" (layer "F.Cu") (at 5 5)
        (property "Reference" "TP1" (at 0 -2 0) (layer "F.SilkS"))
        (pad "1" smd circle (at 0 0) (size 1.5 1.5) (layers "F.Cu")))
      (footprint "Connector:PinHeader_1x02" (layer "F.Cu") (at 12 5)
        (property "Reference" "J1" (at 0 -2 0) (layer "F.SilkS"))
        (pad "1" thru_hole rect (at 0 0) (size 1.7 1.7) (drill 1.0) (layers "*.Cu"))
        (pad "2" thru_hole oval (at 2.54 0) (size 1.7 1.7) (drill 1.0) (layers "*.Cu"))))"""
    pcb_path = tmp_path / "fallback.kicad_pcb"
    pcb_path.write_text(pcb_text, encoding="utf-8")
    pcb = KiCadPcb.from_file(pcb_path)
    bbox = compute_pcb_svg_bounding_box(pcb, None)
    styles = _PcbSvgConfig.default().global_options.styles

    by_ref = {fp.get_property_value("Reference", ""): fp for fp in pcb.footprints}
    tp1_svg = "\n".join(
        _render_footprint_hlr(
            pcb,
            pcb_path,
            by_ref["TP1"],
            designator="TP1",
            side="top",
            mode="outline",
            styles=styles,
            color="#000000",
            line_width=0.12,
            opacity=0.75,
            bbox=bbox,
        )
    )
    j1_svg = "\n".join(
        _render_footprint_hlr(
            pcb,
            pcb_path,
            by_ref["J1"],
            designator="J1",
            side="top",
            mode="outline",
            styles=styles,
            color="#000000",
            line_width=0.12,
            opacity=0.75,
            bbox=bbox,
        )
    )
    assert '<path ' in tp1_svg and 'data-bounds-kind="pad_shape"' in tp1_svg
    assert '<rect ' not in tp1_svg
    assert '<rect ' in j1_svg and 'data-bounds-kind="pads"' in j1_svg


@pytest.mark.parametrize("pcb_path", _REAL_WORLD_BOARDS)
def test_pcb_svg_virtual_layers_use_full_board_canvas_origin(pcb_path: Path) -> None:
    """Verify virtual overlays align with KiCad Monkey's all-layer SVG canvas."""
    pcb = KiCadPcb.from_file(pcb_path)
    config = _PcbSvgConfig.default()
    composition = render_pcb_svg_composition(
        pcb,
        ["F.Cu", "BOARD_OUTLINE"],
        styles=config.global_options.styles,
        group_id="pcb-svg-test-origin",
        config=config,
    )
    root = ET.fromstring(composition.svg_text)
    outline_group = next(
        element for element in root.iter() if element.attrib.get("id") == "pcb-svg-board-outline"
    )
    outline_path = next(element for element in outline_group.iter() if element.tag.endswith("path"))
    match = re.match(r"M ([\d.-]+) ([\d.-]+)", outline_path.attrib["d"])
    assert match is not None
    first_svg_point = (float(match.group(1)), float(match.group(2)))

    outer_region = _outer_board_region(_classify_edge_cut_regions(pcb))
    assert outer_region is not None
    first_board_point = outer_region.points[0]
    full_bbox = compute_pcb_svg_bounding_box(pcb, None)
    expected = (
        first_board_point[0] - full_bbox.min_x,
        first_board_point[1] - full_bbox.min_y,
    )

    assert first_svg_point == pytest.approx(expected, abs=0.0001)


@pytest.mark.parametrize("pcb_path", _REAL_WORLD_BOARDS)
def test_pcb_svg_board_outline_is_found_and_finer_arcs_sample_more_points(pcb_path: Path) -> None:
    """Every board has an outer Edge.Cuts region; finer arc sampling never loses points."""
    pcb = KiCadPcb.from_file(pcb_path)
    config = _PcbSvgConfig.default()
    smooth_region = _outer_board_region(
        _classify_edge_cut_regions(pcb, styles=config.global_options.styles)
    )
    coarse_styles = {name: dict(style) for name, style in config.global_options.styles.items()}
    coarse_styles["board_outline"]["max_arc_segment_mm"] = 100.0
    coarse_region = _outer_board_region(_classify_edge_cut_regions(pcb, styles=coarse_styles))

    assert smooth_region is not None
    assert coarse_region is not None
    assert smooth_region.area > 0
    assert len(smooth_region.points) >= len(coarse_region.points)
    regions = _classify_edge_cut_regions(pcb)
    assert all(region.area < smooth_region.area for region in _interior_board_regions(regions))


def test_pcb_svg_board_cutouts_detect_generic_internal_closed_regions(tmp_path: Path) -> None:
    """Verify BOARD_CUTOUTS is synthesized from any internal closed Edge.Cuts region."""
    pcb_path = _write_synthetic_cutout_pcb(tmp_path)
    config_path = _write_pcb_svg_virtual_config(tmp_path)
    output_dir = tmp_path / "pcb-svg"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(pcb_path),
        "--config",
        str(config_path),
        "--views",
        "cutouts",
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    svg = (output_dir / "views" / "cutout_regions__board_cutouts.svg").read_text(encoding="utf-8")
    assert 'id="board-cutout-hatch"' in svg
    assert 'data-layer-token="BOARD_OUTLINE"' in svg
    assert 'data-layer-token="BOARD_CUTOUTS"' in svg
    assert 'data-cutout-count="2"' in svg
    assert 'data-source-kinds="gr_arc+gr_line"' in svg
    assert 'data-source-kinds="gr_circle"' in svg
    cutout_group = svg.split('id="pcb-svg-board-cutouts"', 1)[1]
    assert 'data-source-kinds="gr_rect"' not in cutout_group


def test_pcb_svg_cutout_project_detects_generalized_edge_cut_regions(
    tmp_path: Path,
) -> None:
    """Verify the cutout signoff fixture detects closed Edge.Cuts primitives only."""
    config_path = _write_pcb_svg_virtual_config(tmp_path)
    output_dir = tmp_path / "pcb-svg"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_CUTOUT_TEST_PCB),
        "--config",
        str(config_path),
        "--views",
        "cutouts",
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    svg = (output_dir / "views" / "cutout_test__board_cutouts.svg").read_text(encoding="utf-8")
    assert 'id="board-cutout-hatch"' in svg
    assert 'data-layer-token="BOARD_OUTLINE"' in svg
    assert 'data-layer-token="BOARD_CUTOUTS"' in svg
    assert 'data-cutout-count="8"' in svg
    root = ET.fromstring(svg)
    cutout_elements = [
        element for element in root.iter() if element.attrib.get("data-feature") == "board-cutout"
    ]
    assert len(cutout_elements) == 8
    assert Counter(
        element.attrib.get("data-source-kinds") for element in cutout_elements
    ) == Counter(
        {
            "gr_rect": 2,
            "gr_arc+gr_line": 2,
            "gr_circle": 1,
            "gr_curve": 1,
            "gr_line": 1,
            "gr_poly": 1,
        }
    )
    source_uuids = ",".join(
        element.attrib.get("data-source-uuids", "") for element in cutout_elements
    )
    assert "2f5a58a7-37b3-4cdf-a529-a917340a8c17" not in source_uuids
    assert "1b50bc9f-2d6e-41c9-a172-e3815c9c4059" not in source_uuids


def test_pcb_svg_pin1_view_uses_virtual_markers_and_enriched_drill_metadata(
    tmp_path: Path,
) -> None:
    """Verify pin-1 and drill virtual layers compose with KiCad Monkey enrichment."""
    config_path = _write_pcb_svg_virtual_config(tmp_path)
    output_dir = tmp_path / "pcb-svg"
    project_path = _REAL_PROJECT.project

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(project_path),
        "--config",
        str(config_path),
        "--views",
        "top-pin1",
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    svg = (output_dir / "views" / f"{project_path.stem}__top_pin1_view.svg").read_text(
        encoding="utf-8"
    )
    pad_types = _board_pad_types(KiCadPcb.from_file(project_path.with_suffix(".kicad_pcb")))
    assert 'id="pcb-svg-board-outline"' in svg
    assert 'id="pcb-svg-drills"' in svg
    assert 'data-layer-token="PIN1_TOP"' in svg
    assert 'data-primitive="pin1-marker"' in svg
    assert ('data-hole-plating="plated"' in svg) == ("thru_hole" in pad_types)
    assert ('data-hole-plating="non_plated"' in svg) == ("np_thru_hole" in pad_types)


@pytest.mark.parametrize("pcb_path", _REAL_WORLD_BOARDS)
def test_pcb_svg_pin1_selector_exclusions_and_relative_dot_size(pcb_path: Path) -> None:
    """Verify pin-1 selectors handle ranges, prefixes, exact refs, and one-pin parts."""
    pcb = KiCadPcb.from_file(pcb_path)
    config = _PcbSvgConfig.default()
    config.pin1.exclude_designators = ["U1-U9", "Q*", "R44"]
    config.pin1.exclude_single_pin = True

    composition = render_pcb_svg_composition(
        pcb,
        ["BOTTOM", "PIN1_BOTTOM"],
        styles=config.global_options.styles,
        group_id="pin1-selector-test",
        config=config,
    )
    svg = composition.svg_text
    root = ET.fromstring(svg)
    marker_components = {
        element.attrib.get("data-component")
        for element in root.iter()
        if element.attrib.get("data-primitive") == "pin1-marker"
    }
    pad_counts = {
        footprint.get_property_value("Reference", ""): len(footprint.pads)
        for footprint in pcb.footprints
    }

    for designator in marker_components:
        assert designator, "pin-1 marker without a designator"
        assert not designator.startswith("Q"), designator
        assert designator != "R44"
        assert designator not in {f"U{index}" for index in range(1, 10)}
        assert pad_counts.get(designator, 0) > 1, designator
    if marker_components:
        assert 'data-dot-diameter-mm="' in svg


def test_pcb_svg_view_pin1_override_replaces_global_defaults() -> None:
    """Verify a view can provide its own pin-1 exclusion policy."""
    payload = _PcbSvgConfig.default().to_dict()
    payload["views"] = [
        {
            "name": "pin1_custom",
            "layers": ["BOTTOM", "PIN1_BOTTOM"],
            "pin1": {
                "exclude_designators": ["R"],
                "exclude_single_pin": False,
            },
            "assembly_hlr_mode": "none",
        }
    ]
    config = _PcbSvgConfig.from_dict(payload)
    view = config.views[0]
    resolved = config.resolved_pin1_for_view(view)

    assert resolved.exclude_designators == ["R"]
    assert resolved.exclude_single_pin is False


def test_pcb_svg_default_assembly_view_draws_outline_designators_and_opacity(
    tmp_path: Path,
) -> None:
    """Verify default assembly view uses outline HLR, labels that follow it, and 75% opacity."""
    config_payload: dict[str, Any] = _PcbSvgConfig.default().to_dict()
    layer_outputs = config_payload["layer_outputs"]
    assert isinstance(layer_outputs, dict)
    layer_outputs["enabled"] = False
    views = config_payload["views"]
    assert isinstance(views, list)
    selected_views = [
        view for view in views if isinstance(view, dict) and view["name"] == "top_assy_view"
    ]
    styles = selected_views[0].setdefault("styles", {})
    assert isinstance(styles, dict)
    assembly_designators = styles.setdefault("assembly_designators", {})
    assert isinstance(assembly_designators, dict)
    assembly_designators["selector_overrides"] = {"U": {"color": "#00AAFF", "opacity": 0.4}}
    config_payload["views"] = selected_views
    config_payload["components"] = {
        "U1": {
            "assembly_designators": {
                "color": "#FF00AA",
                "opacity": 0.6,
            }
        }
    }
    config_path = tmp_path / "pcb.svg.config"
    config_path.write_text(json.dumps(config_payload, indent=2), encoding="utf-8")
    output_dir = tmp_path / "pcb-svg-assembly-designators"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_HLR_TEST_PCB),
        "--config",
        str(config_path),
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    svg = (output_dir / "views" / "hlr_test__top_assy_view.svg").read_text(encoding="utf-8")

    assert 'data-assembly-symbol="outline"' in svg
    assert 'data-projection="outline"' in svg
    assert 'opacity="0.75"' in svg
    assert 'opacity="0.25"' in svg
    assert 'data-layer-token="ASSEMBLY_DESIGNATORS_TOP"' in svg
    assert 'data-primitive="assembly-designator"' in svg
    # U1 sets no projection, so its label follows the view's "outline" HLR: its model.
    namespace = "{http://www.w3.org/2000/svg}"

    def u1_label(text: str) -> tuple[ET.Element, ET.Element]:
        group = next(
            group
            for group in ET.fromstring(text).iter(f"{namespace}g")
            if group.get("data-component") == "U1" and group.get("data-geometry-source")
        )
        return group, next(group.iter(f"{namespace}text"))

    u1_group, u1 = u1_label(svg)
    assert u1_group.get("data-geometry-source") == "model"
    assert u1.get("data-primitive") == "assembly-designator"
    assert u1.get("fill") == "#FF00AA" and u1.get("opacity") == "0.6"
    assert u1.get("font-family", "").startswith("Consolas,")
    assert "monospace" in u1.get("font-family", "")
    assert u1.get("font-weight") == "700"
    assert u1.get("data-projection") is None and u1.get("data-bounds-kind") is None
    assert "textLength=" not in svg
    assert "lengthAdjust=" not in svg
    assert svg.index('data-projection="outline"') < svg.index(
        'data-primitive="assembly-designator"'
    )

    # A component projection of pad_bounds fits its label to its pad hull.
    config_payload["components"]["U1"]["projection"] = "pad_bounds"
    config_path.write_text(json.dumps(config_payload, indent=2), encoding="utf-8")
    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_HLR_TEST_PCB),
        "--config",
        str(config_path),
        "-o",
        str(tmp_path / "pads"),
    )
    assert result.returncode == 0, result.stderr + result.stdout
    pads_group, pads_label = u1_label(
        (tmp_path / "pads" / "views" / "hlr_test__top_assy_view.svg").read_text(
            encoding="utf-8"
        )
    )
    assert pads_group.get("data-geometry-source") == "pads"
    pcb = KiCadPcb.from_file(_CORPUS_HLR_TEST_PCB)
    hull = footprint_pad_region(
        next(f for f in pcb.footprints if reference(f) == "U1"),
        "top",
        # The default config's canvas: the outline drawn 0.1 mm wide, 1 mm margin.
        PcbSvgCompositionRenderCache(pcb, canvas=PcbSvgCanvas(outline_width_mm=0.1)).root_origin(
            pcb
        ),
    )
    assert hull is not None
    centre = Point(float(pads_label.get("x", "nan")), float(pads_label.get("y", "nan")))
    assert hull.buffer(1e-6).covers(centre)


def test_pcb_svg_default_assembly_view_composes_pin1_and_holes(
    tmp_path: Path,
) -> None:
    """Verify the fresh default assembly view includes pin-1, drills, and slots."""
    config_payload: dict[str, Any] = _PcbSvgConfig.default().to_dict()
    layer_outputs = config_payload["layer_outputs"]
    assert isinstance(layer_outputs, dict)
    layer_outputs["enabled"] = False
    views = config_payload["views"]
    assert isinstance(views, list)
    config_payload["views"] = [
        view for view in views if isinstance(view, dict) and view["name"] == "top_assy_view"
    ]
    config_path = tmp_path / "pcb.svg.config"
    config_path.write_text(json.dumps(config_payload, indent=2), encoding="utf-8")
    output_dir = tmp_path / "pcb-svg-assembly-top"

    board_path = _REAL_PROJECT.project.with_suffix(".kicad_pcb")
    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(board_path),
        "--config",
        str(config_path),
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    svg = (output_dir / "views" / f"{board_path.stem}__top_assy_view.svg").read_text(
        encoding="utf-8"
    )
    pad_types = _board_pad_types(KiCadPcb.from_file(board_path))

    assert 'id="pcb-svg-drills"' in svg
    assert 'data-layer-token="PIN1_TOP"' in svg
    assert ('data-hole-plating="plated"' in svg) == ("thru_hole" in pad_types)
    assert ('data-hole-plating="non_plated"' in svg) == ("np_thru_hole" in pad_types)
    assert "#D0D0D0" in svg
    assert 'data-projection="outline"' in svg


def test_pcb_svg_copper_draw_priority_orders_traces_polygons_vias_pads() -> None:
    """Verify copper primitives draw tracks/arcs, polygons, vias, then pads."""
    root = ET.Element("svg")
    for primitive, attrs in (
        ("pad", {"data-primitive": "pad"}),
        ("via", {"data-primitive": "via"}),
        ("zone", {"data-ref": "zone_fill"}),
        ("arc", {"data-primitive": "arc"}),
        ("track", {"data-primitive": "track"}),
    ):
        root.append(ET.Element("g", {"id": primitive, **attrs}))

    assert [child.attrib["id"] for child in _plot_order(list(root))] == [
        "arc",
        "track",
        "zone",
        "via",
        "pad",
    ]


def test_pcb_svg_assembly_view_uses_geometer_hlr(tmp_path: Path) -> None:
    """Exercise pcb-svg assembly HLR against an embedded STEP model."""
    config_path = _write_pcb_svg_config(tmp_path, include_hlr=True)
    output_dir = tmp_path / "pcb-svg-hlr"

    result = _run_cli(
        "pcb-svg",
        "--no-cache",
        str(_CORPUS_HLR_TEST_PCB),
        "--config",
        str(config_path),
        "-o",
        str(output_dir),
    )

    assert result.returncode == 0, result.stderr + result.stdout
    svg = (output_dir / "assembly_top_view" / "hlr_test__assembly_top_view.svg").read_text(
        encoding="utf-8"
    )
    assert 'id="assembly-overlay"' in svg
    assert 'data-assembly-symbol="outline"' in svg
    assert 'data-projection="outline"' in svg
    assert "<line " in svg
