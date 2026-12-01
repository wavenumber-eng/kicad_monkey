"""Cross-output FabView unification parity tests (SVG vs Gerber/FabView).

Covers:
1. 3D model local pose (offset, rotate, scale, bottom flip) and HLR-to-board
   mapping parity between KiCadFabView/_assembly.py and kcr pcb-svg.
2. Assembly designator fitting horizontal tie-break on square rotated parts (U9)
   and long-axis vertical orientation on narrow rotated parts (L11).
3. PIN1_* A/K diode labels, polarized capacitor +/- markers, and IC pin-1 dots
   routed identically through KiCadFabView in both fab and pcb-svg.
4. Physical and board-domain layers (copper, silk, mask film, drills, outline,
   substrate) lowered through KiCadFabView + fab.svg in kcr pcb-svg.
"""

from __future__ import annotations

import xml.etree.ElementTree as ET
from pathlib import Path

from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView
from kicad_monkey.fab.virtual import VirtualLayerOptions, build_virtual_layer
from kicad_monkey.fab.virtual._assembly import (
    _collect_step_projection_requests,
    _local_hlr_mm_to_board_nm,
    fit_assembly_designators,
)
from kicad_monkey.kicad_pcb import KiCadPcb

from kicad_cruncher.kicad_cruncher_pcb_model_pose import (
    kicad_model_local_pose,
    transform_model_local_world_to_board_world,
)
from kicad_cruncher.kicad_cruncher_pcb_svg_compositor import render_pcb_svg_composition
from kicad_cruncher.kicad_cruncher_pcb_svg_config import _PcbSvgConfig

_MINIMAL_STEP = b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"


def test_kicad_fabview_3d_pose_matches_pcb_svg_for_offset_scale_and_bottom(tmp_path: Path) -> None:
    """Rotated footprints with non-zero model offset, rotation, scale, and bottom flip
    must produce identical 4x4 local poses and board-space HLR coordinates."""
    step_file = tmp_path / "inductor.step"
    step_file.write_bytes(_MINIMAL_STEP)
    pcb_file = tmp_path / "pose_parity.kicad_pcb"
    pcb_file.write_text(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (44 "Edge.Cuts" user)
  )
  (gr_rect (start 0 0) (end 40 40) (stroke (width 0.1)) (fill none) (layer "Edge.Cuts"))
  (footprint "Inductor_SMD:Inductor_1210" (layer "F.Cu") (at 20 15 90) (uuid "fp-l11")
    (property "Reference" "L11" (at 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -1.1 0 90) (size 1.0 2.5) (layers "F.Cu"))
    (pad "2" smd rect (at 1.1 0 90) (size 1.0 2.5) (layers "F.Cu"))
    (model "inductor.step"
      (offset (xyz 0 -1.35 1.2))
      (scale (xyz 1 1 1))
      (rotate (xyz 0 0 0))
    )
  )
  (footprint "Pkg:BottomAsym" (layer "B.Cu") (at 10 25 90) (uuid "fp-b1")
    (property "Reference" "U2" (at 0 0) (layer "B.SilkS"))
    (pad "1" smd rect (at -1 0 90) (size 0.8 0.8) (layers "B.Cu"))
    (pad "2" smd rect (at 1 0 90) (size 0.8 0.8) (layers "B.Cu"))
    (model "inductor.step"
      (offset (xyz 0.5 -1.35 0.8))
      (scale (xyz 1.2 0.8 1.0))
      (rotate (xyz 15 30 45))
    )
  )
)
""",
        encoding="utf-8",
    )

    pcb = KiCadPcb.from_file(pcb_file)
    view = KiCadFabView(pcb)
    models = {m.id: m for m in view.models()}
    comp_by_id = {c.id: c for c in view.placements()}
    fp_by_uuid = {str(fp.uuid): fp for fp in pcb.footprints}

    assert len(view.bodies()) == 2
    for side in ("top", "bottom"):
        bodies_by_comp: dict[str | None, list[object]] = {}
        for body in view.bodies():
            if body.pose.side == side:
                bodies_by_comp.setdefault(body.component, []).append(body)
        reqs = _collect_step_projection_requests(
            view, bodies_by_comp, comp_by_id, models, side, "outline", None  # type: ignore[arg-type]
        )
        assert len(reqs) == 1
        body, _model, _sig, xf, _detail = reqs[0]
        fp = fp_by_uuid[str(body.component)]
        ref_pose = kicad_model_local_pose(pcb, fp, fp.models[0])
        ref_flat = [v for row in ref_pose.matrix for v in row]
        # Every entry except orthographic Z translation (index 11) must match to < 1e-9.
        for idx in range(16):
            if idx == 11:
                continue
            assert abs(xf[idx] - ref_flat[idx]) < 1e-9, f"{side} idx={idx}: {xf[idx]} vs {ref_flat[idx]}"

        # Verify HLR-to-board coordinate mapping agrees with pcb-svg's transform_model_local_world_to_board_world.
        is_bottom = side == "bottom"
        comp = comp_by_id[str(body.component)]
        local_world_pt = (1.25, -0.75)
        # Geometer camera: top sees (+x, +y), bottom sees (-x, +y).
        cam_x = -local_world_pt[0] if is_bottom else local_world_pt[0]
        cam_y = local_world_pt[1]
        fab_pt_nm = _local_hlr_mm_to_board_nm(
            cam_x,
            cam_y,
            origin_nm=(float(comp.placement.tx), float(comp.placement.ty)),
            comp_rot_deg=float(fp.at_angle or 0.0),
            is_bottom=is_bottom,
        )
        svg_world_pt = transform_model_local_world_to_board_world(fp, local_world_pt)
        assert abs(fab_pt_nm[0] / 1e6 - svg_world_pt[0]) < 1e-6
        assert abs(fab_pt_nm[1] / 1e6 - svg_world_pt[1]) < 1e-6


def test_assembly_designator_horizontal_tie_break_on_square_rotated_part() -> None:
    """Square QFN rotated -90 deg (U9 pattern) must fit horizontally (0 deg), while
    narrow vertical inductor rotated 90 deg (L11 pattern) keeps -90 deg vertical."""
    pcb = KiCadPcb.from_string(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
  (gr_rect (start 0 0) (end 40 40) (stroke (width 0.1)) (fill none) (layer "Edge.Cuts"))
  (footprint "Pkg:QFN48_7x7" (layer "F.Cu") (at 15 15 -90) (uuid "fp-u9")
    (property "Reference" "U9" (at 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -3.5 -3.5 -90) (size 0.5 0.5) (layers "F.Cu"))
    (pad "2" smd rect (at 3.5 3.5 -90) (size 0.5 0.5) (layers "F.Cu"))
    (pad "3" smd rect (at -3.5 3.5 -90) (size 0.5 0.5) (layers "F.Cu"))
    (pad "4" smd rect (at 3.5 -3.5 -90) (size 0.5 0.5) (layers "F.Cu"))
  )
  (footprint "Inductor_SMD:L_Narrow" (layer "F.Cu") (at 30 15 90) (uuid "fp-l11")
    (property "Reference" "L11" (at 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -2.2 0 90) (size 1.0 1.2) (layers "F.Cu"))
    (pad "2" smd rect (at 2.2 0 90) (size 1.0 1.2) (layers "F.Cu"))
  )
)
"""
    )
    view = KiCadFabView(pcb)
    fitted = {d.ref: d for d in fit_assembly_designators(view, "top", VirtualLayerOptions())}
    assert fitted["U9"].angle_deg == 0.0
    assert abs(fitted["U9"].center_nm[0] / 1e6 - 15.0) < 0.05
    assert abs(fitted["U9"].center_nm[1] / 1e6 + 15.0) < 0.05
    assert fitted["L11"].angle_deg == 90.0


def test_pin1_and_physical_layers_unified_through_fabview_in_pcb_svg() -> None:
    """pcb-svg renders PIN1_TOP (with diode A/K and polarized cap +/-) and physical/board
    layers directly through KiCadFabView."""
    pcb = KiCadPcb.from_string(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (37 "F.SilkS" user)
    (39 "F.Mask" user)
    (44 "Edge.Cuts" user)
  )
  (gr_rect (start 0 0) (end 30 20) (stroke (width 0.1)) (fill none) (layer "Edge.Cuts"))
  (segment (start 5 5) (end 15 5) (width 0.25) (layer "F.Cu"))
  (gr_line (start 2 2) (end 8 2) (stroke (width 0.15)) (layer "F.SilkS"))
  (footprint "Diode_SMD:D_SOD-123" (layer "F.Cu") (at 6 12) (uuid "fp-d1")
    (property "Reference" "D1" (at 0 -2) (layer "F.SilkS"))
    (property "Value" "1N4148" (at 0 2) (layer "F.Fab"))
    (pad "1" smd rect (at -1.5 0) (size 1.0 1.2) (layers "F.Cu" "F.Mask"))
    (pad "2" smd rect (at 1.5 0) (size 1.0 1.2) (layers "F.Cu" "F.Mask"))
  )
  (footprint "Capacitor_Tantalum_SMD:CP_EIA-3216" (layer "F.Cu") (at 15 12) (uuid "fp-c1")
    (property "Reference" "C1" (at 0 -2) (layer "F.SilkS"))
    (property "Value" "10uF Tantalum" (at 0 2) (layer "F.Fab"))
    (pad "1" smd rect (at -1.4 0) (size 1.0 1.2) (layers "F.Cu" "F.Mask"))
    (pad "2" smd rect (at 1.4 0) (size 1.0 1.2) (layers "F.Cu" "F.Mask"))
  )
  (footprint "Package_SO:SOIC-8" (layer "F.Cu") (at 24 12) (uuid "fp-u1")
    (property "Reference" "U1" (at 0 -3) (layer "F.SilkS"))
    (property "Value" "LM358" (at 0 3) (layer "F.Fab"))
    (pad "1" thru_hole circle (at -2 -1) (size 1.4 1.4) (drill 0.8) (layers "*.Cu" "*.Mask"))
    (pad "2" thru_hole circle (at -2 1) (size 1.4 1.4) (drill 0.8) (layers "*.Cu" "*.Mask"))
  )
)
"""
    )

    cfg = _PcbSvgConfig.default()
    svg = render_pcb_svg_composition(
        pcb,
        [
            "BOARD_SUBSTRATE",
            "F.Cu",
            "SOLDERMASK_FILM_TOP",
            "F.SilkS",
            "DRILLS",
            "BOARD_OUTLINE",
            "PIN1_TOP",
        ],
        styles=cfg.global_options.styles,
        group_id="fabview-unified",
        config=cfg,
    ).svg_text
    root = ET.fromstring(svg)

    # PIN1_TOP must route through KiCadFabView with diode A/K, cap +/-, and IC dot.
    assert 'data-virtual-renderer="kicad_fab_view"' in svg
    assert 'data-diode-terminal="A"' in svg
    assert 'data-diode-terminal="K"' in svg
    assert 'data-polarity="+"' in svg
    assert 'data-polarity="-"' in svg
    u1_markers = [
        el
        for el in root.iter()
        if el.get("data-primitive") == "pin1-marker" and el.get("data-component") == "U1"
    ]
    assert u1_markers, "Expected IC Pin 1 marker for U1"

    # Physical & board-domain layers must also render via KiCadFabView.
    fabview_groups = {
        el.get("id")
        for el in root.iter()
        if el.get("data-fabview-renderer") == "kicad_fab_view"
    }
    assert {
        "pcb-svg-board-substrate",
        "pcb-svg-layer-f-cu",
        "pcb-svg-soldermask-film-top",
        "pcb-svg-layer-f-silks",
        "pcb-svg-drills",
        "pcb-svg-board-outline",
    } <= fabview_groups

    # FabView virtual layer directly produces the same PIN1_TOP items.
    fv_pin1 = build_virtual_layer(KiCadFabView(pcb), "PIN1_TOP", VirtualLayerOptions())
    assert len(fv_pin1.placed) > 0


def test_review_fixes_pin1_color_override_via_setup_tenting_and_copper_text() -> None:
    """Verify independent-review regression fixes:
    1. Configured pin1_marker.color overrides shaded blue default.
    2. Board-level (setup (tenting (front no) (back no))) creates via mask openings.
    3. Copper stroke text uses copper_traces color (not red fallback) and gr_text data-ref.
    4. Unfilled silkscreen circles emit geometry in FabView SVG (1-segment full_turn).
    5. Edge.Cuts cubic Bezier cutouts preserve cutout loop & data-source-kinds.
    """
    pcb = KiCadPcb.from_string(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (37 "F.SilkS" user)
    (39 "F.Mask" user)
    (44 "Edge.Cuts" user)
  )
  (setup (tenting (front no) (back no)))
  (gr_rect (start 0 0) (end 30 20) (stroke (width 0.1)) (fill none) (layer "Edge.Cuts"))
  (gr_line (start 20 5) (end 25 5) (stroke (width 0.1)) (layer "Edge.Cuts") (uuid "ec-l1"))
  (gr_curve (pts (xy 25 5) (xy 27 7) (xy 27 10) (xy 25 12)) (stroke (width 0.1)) (layer "Edge.Cuts") (uuid "ec-c1"))
  (gr_line (start 25 12) (end 20 12) (stroke (width 0.1)) (layer "Edge.Cuts") (uuid "ec-l2"))
  (gr_line (start 20 12) (end 20 5) (stroke (width 0.1)) (layer "Edge.Cuts") (uuid "ec-l3"))
  (via (at 10 10) (size 0.8) (drill 0.4) (layers "F.Cu" "B.Cu") (uuid "via-1"))
  (gr_text "CU" (at 5 5) (layer "F.Cu") (effects (font (size 1 1) (thickness 0.15))))
  (gr_circle (center 12 12) (end 13 12) (stroke (width 0.12)) (fill none) (layer "F.SilkS"))
  (footprint "Diode_SMD:D_SOD-123" (layer "F.Cu") (at 6 15) (uuid "fp-d1")
    (property "Reference" "D1" (at 0 -2) (layer "F.SilkS"))
    (pad "1" smd rect (at -1.5 0) (size 1.0 1.2) (layers "F.Cu" "F.Mask"))
    (pad "2" smd rect (at 1.5 0) (size 1.0 1.2) (layers "F.Cu" "F.Mask"))
  )
  (footprint "Package_SO:SOIC-8" (layer "F.Cu") (at 15 15) (uuid "fp-u1")
    (property "Reference" "U1" (at 0 -3) (layer "F.SilkS"))
    (pad "1" smd rect (at -2 -1) (size 1.2 0.8) (layers "F.Cu" "F.Mask"))
    (pad "2" smd rect (at -2 1) (size 1.2 0.8) (layers "F.Cu" "F.Mask"))
  )
)
"""
    )
    cfg = _PcbSvgConfig.default()
    styles = dict(cfg.global_options.styles)
    styles["pin1_marker"] = {"enabled": True, "color": "#FF00AA"}
    styles["copper_traces"] = {"enabled": True, "color": "#123456"}
    svg = render_pcb_svg_composition(
        pcb,
        ["F.Cu", "SOLDERMASK_FILM_TOP", "F.SilkS", "BOARD_CUTOUTS", "PIN1_TOP"],
        styles=styles,
        group_id="review-fixes",
        config=cfg,
    ).svg_text
    root = ET.fromstring(svg)

    # 1. PIN1_TOP must paint with configured #FF00AA (not default blue #1479CC)
    pin1_group = next(
        (el for el in root.iter() if el.get("id") == "pcb-svg-pin1_top"), None
    )
    assert pin1_group is not None
    pin1_xml = ET.tostring(pin1_group, encoding="unicode")
    assert "#FF00AA" in pin1_xml
    assert "#1479CC" not in pin1_xml

    # 2. Board setup (tenting (front no)) must open via mask in TOPSOLDER & SOLDERMASK_FILM_TOP
    fv = KiCadFabView(pcb)
    via_mask_lands = [
        land for land in fv.layer("TOPSOLDER").lands if land.role == "via"
    ]
    assert len(via_mask_lands) == 1

    # 3. Copper stroke text must use copper_traces color (#123456) and data-ref="gr_text"
    cu_group = next((el for el in root.iter() if el.get("id") == "pcb-svg-layer-f-cu"), None)
    assert cu_group is not None
    cu_text_paths = [el for el in cu_group.iter() if el.get("data-ref") == "gr_text"]
    assert cu_text_paths
    assert all(el.get("stroke") == "#123456" for el in cu_text_paths)

    # 4. Unfilled silkscreen circle must emit a non-empty SVG ring path
    silk_group = next((el for el in root.iter() if el.get("id") == "pcb-svg-layer-f-silks"), None)
    assert silk_group is not None
    assert any(el.tag.endswith("path") for el in silk_group.iter())

    # 5. Edge.Cuts cubic Bezier cutout must appear with gr_curve in data-source-kinds
    cutouts = [el for el in root.iter() if el.get("data-feature") == "board-cutout"]
    assert len(cutouts) == 1
    assert "gr_curve" in (cutouts[0].get("data-source-kinds") or "")


def test_gerber_fabview_hygiene_no_pad_masters_mask_polarity_and_dot_disks() -> None:
    """Verify Gerber & FabView hygiene (kicad-gerber-fabview-hygiene):
    1. KiCad fab.jsonc / GerberSettings defaults omit Altium-only pad_masters/keepout/drill_guide/drill_drawing.
    2. Even with pad_masters=True explicitly passed, KiCad Gerber planning skips absent TOPPADMASTER/BOTTOMPADMASTER.
    3. TOPSOLDER / BOTTOMSOLDER emit zero gerber_plane_without_profile warnings while preserving X2 FilePolarity,Negative.
    4. Sub-100 nm dot segments/lines lower to GeomDisk2D FabAreas with zero stroke_dot_not_stated warnings.
    """
    from kicad_cruncher.kicad_cruncher_fab_config import GerberSettings, default_fab_config_text
    from kicad_monkey.fab import Fab
    from kicad_monkey.geom.generated import GeomDisk2D

    defaults = GerberSettings()
    assert defaults.pad_masters is False
    assert defaults.drill_guide is False
    assert defaults.drill_drawing is False
    assert defaults.keepout is False
    template = default_fab_config_text()
    assert '"pad_masters"' not in template
    assert '"keepout"' not in template
    assert '"drill_guide"' not in template
    assert '"drill_drawing"' not in template

    pcb = KiCadPcb.from_string(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (37 "F.SilkS" user)
    (39 "F.Mask" user)
    (38 "B.Mask" user)
    (44 "Edge.Cuts" user)
  )
  (gr_rect (start 0 0) (end 20 15) (stroke (width 0.1)) (fill none) (layer "Edge.Cuts"))
  (segment (start 5 5) (end 5 5.00003) (width 0.2) (layer "F.Cu") (uuid "dot-seg"))
  (segment (start 5 5) (end 10 5) (width 0.2) (layer "F.Cu") (uuid "real-seg"))
  (gr_line (start 2 2) (end 2 2) (stroke (width 0.15)) (layer "F.SilkS") (uuid "dot-silk"))
  (footprint "R_0603" (layer "F.Cu") (at 12 8) (uuid "fp-r1")
    (property "Reference" "R1" (at 0 -2) (layer "F.SilkS"))
    (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask"))
    (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu" "F.Mask"))
  )
)
"""
    )
    fv = KiCadFabView(pcb)
    mask_rows = {row.key: row for row in fv.layers() if row.role == "solder_mask"}
    assert mask_rows["TOPSOLDER"].polarity == "positive"
    assert mask_rows["BOTTOMSOLDER"].polarity == "positive"

    top_cu = fv.layer("TOP")
    assert any(
        isinstance(a.shape, GeomDisk2D) and a.shape.radius == 100_000 and a.source == "dot-seg"
        for a in top_cu.areas
    )
    silk = fv.layer("TOPOVERLAY")
    assert any(
        isinstance(a.shape, GeomDisk2D) and a.shape.radius == 75_000 and a.source == "dot-silk"
        for a in silk.areas
    )

    out_files = list(Fab(fv).to_gerbers(pad_masters=True, x2_attributes=True).values())
    assert not any(f.status == "unavailable" for f in out_files)
    assert not any(f.role == "pad_master" or f.name.endswith((".GPT", ".GPB")) for f in out_files)
    all_codes = [d.code for f in out_files for d in f.diagnostics]
    assert "stroke_dot_not_stated" not in all_codes
    assert "gerber_plane_without_profile" not in all_codes

    gts = next(f for f in out_files if f.name.endswith(".GTS"))
    assert "%TF.FilePolarity,Negative*%" in gts.data.decode("utf-8")


def test_assembly_designator_oblique_45_deg_rule_square_vs_elongated() -> None:
    """Square-ish parts rotated at 45°/135° (AR < oblique_min_aspect_ratio, default 1.2)
    stay upright at 0°, while 2520 crystals (AR=1.25) and elongated passives rotate along
    their long axis, and ``oblique_min_aspect_ratio`` is configurable via options and fab.jsonc."""
    from kicad_cruncher.kicad_cruncher_virtual_layers_config import (
        build_virtual_layer_options,
        resolve_virtual_layer_settings,
    )
    from kicad_monkey.fab import AssemblyDesignatorLayerOptions

    pcb = KiCadPcb.from_string(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (44 "Edge.Cuts" user)
    (49 "F.Fab" user)
  )
  (gr_rect (start 0 0) (end 40 30) (stroke (width 0.1)) (fill none) (layer "Edge.Cuts"))
  (footprint "TQFP128" (layer "F.Cu") (at 15 15 135) (uuid "fp-u17")
    (property "Reference" "U17" (at 0 0) (layer "F.Fab"))
    (fp_rect (start -7 -7) (end 7 7) (stroke (width 0.1)) (fill none) (layer "F.Fab"))
    (pad "1" smd rect (at -7 -6) (size 0.8 0.3) (layers "F.Cu"))
    (pad "2" smd rect (at -7 6) (size 0.8 0.3) (layers "F.Cu"))
    (pad "3" smd rect (at 7 6) (size 0.8 0.3) (layers "F.Cu"))
    (pad "4" smd rect (at 7 -6) (size 0.8 0.3) (layers "F.Cu"))
  )
  (footprint "QFN_Small" (layer "F.Cu") (at 30 10 45) (uuid "fp-u18")
    (property "Reference" "U18" (at 0 0) (layer "F.Fab"))
    (fp_rect (start -2 -2) (end 2 2) (stroke (width 0.1)) (fill none) (layer "F.Fab"))
    (pad "1" smd rect (at -2 -1.9) (size 0.5 0.3) (layers "F.Cu"))
    (pad "2" smd rect (at -2 1.9) (size 0.5 0.3) (layers "F.Cu"))
    (pad "3" smd rect (at 2 1.9) (size 0.5 0.3) (layers "F.Cu"))
    (pad "4" smd rect (at 2 -1.9) (size 0.5 0.3) (layers "F.Cu"))
  )
  (footprint "XTAL_2520" (layer "F.Cu") (at 22 22 45) (uuid "fp-y2")
    (property "Reference" "Y2" (at 0 0) (layer "F.Fab"))
    (pad "1" smd rect (at -0.95 -0.7) (size 0.6 0.6) (layers "F.Cu"))
    (pad "2" smd rect (at -0.95 0.7) (size 0.6 0.6) (layers "F.Cu"))
    (pad "3" smd rect (at 0.95 0.7) (size 0.6 0.6) (layers "F.Cu"))
    (pad "4" smd rect (at 0.95 -0.7) (size 0.6 0.6) (layers "F.Cu"))
  )
  (footprint "R_0603" (layer "F.Cu") (at 30 22 45) (uuid "fp-r138")
    (property "Reference" "R138" (at 0 0) (layer "F.Fab"))
    (fp_rect (start -1.0 -0.5) (end 1.0 0.5) (stroke (width 0.1)) (fill none) (layer "F.Fab"))
    (pad "1" smd rect (at -0.8 0) (size 0.6 0.8) (layers "F.Cu"))
    (pad "2" smd rect (at 0.8 0) (size 0.6 0.8) (layers "F.Cu"))
  )
)
"""
    )
    fv = KiCadFabView(pcb)
    fitted = {
        d.ref: d for d in fit_assembly_designators(fv, "top", VirtualLayerOptions())
    }
    assert fitted["U17"].angle_deg == 0.0
    assert fitted["U18"].angle_deg == 0.0
    assert abs(fitted["Y2"].angle_deg - 45.0) < 1e-6
    assert abs(fitted["R138"].angle_deg - 45.0) < 1e-6

    # Config round-trip through fab.jsonc virtual_layers.assembly_designators
    strict_settings = resolve_virtual_layer_settings(
        {"assembly_designators": {"oblique_min_aspect_ratio": 3.5}}
    )
    assert strict_settings.assembly_designators.oblique_min_aspect_ratio == 3.5
    strict_opts = build_virtual_layer_options(strict_settings)
    assert strict_opts.assembly_designators.oblique_min_aspect_ratio == 3.5
    fitted_strict = {
        d.ref: d for d in fit_assembly_designators(fv, "top", strict_opts)
    }
    assert fitted_strict["R138"].angle_deg == 0.0

    # Setting oblique_min_aspect_ratio=1.0 allows oblique angles on squarish parts too
    forced_opts = VirtualLayerOptions(
        assembly_designators=AssemblyDesignatorLayerOptions(
            oblique_min_aspect_ratio=1.0
        )
    )
    fitted_forced = {
        d.ref: d for d in fit_assembly_designators(fv, "top", forced_opts)
    }
    assert abs(abs(fitted_forced["U17"].angle_deg) - 45.0) < 1e-6


def test_pin1_default_excludes_f_fb_fu_designators() -> None:
    """Default Pin 1 exclusions skip F, FB, and FU alongside R, C, L."""
    pcb = KiCadPcb.from_string(
        """(kicad_pcb (version 20240108) (generator pcbnew)
  (general (thickness 1.6))
  (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
  (gr_rect (start 0 0) (end 30 20) (stroke (width 0.1)) (fill none) (layer "Edge.Cuts"))
  (footprint "F_0805" (layer "F.Cu") (at 5 5) (uuid "fp-f1")
    (property "Reference" "F1" (at 0 0) (layer "F.Cu"))
    (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
    (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu"))
  )
  (footprint "FB_0805" (layer "F.Cu") (at 12 5) (uuid "fp-fb1")
    (property "Reference" "FB1" (at 0 0) (layer "F.Cu"))
    (pad "1" smd rect (at -0.8 0) (size 0.8 0.8) (layers "F.Cu"))
    (pad "2" smd rect (at 0.8 0) (size 0.8 0.8) (layers "F.Cu"))
  )
  (footprint "FU_1206" (layer "F.Cu") (at 19 5) (uuid "fp-fu1")
    (property "Reference" "FU1" (at 0 0) (layer "F.Cu"))
    (pad "1" smd rect (at -1.0 0) (size 0.8 0.8) (layers "F.Cu"))
    (pad "2" smd rect (at 1.0 0) (size 0.8 0.8) (layers "F.Cu"))
  )
  (footprint "SW_Tact" (layer "F.Cu") (at 24 5) (uuid "fp-sw1")
    (property "Reference" "SW1" (at 0 0) (layer "F.Cu"))
    (pad "1" smd rect (at -1.0 0) (size 0.8 0.8) (layers "F.Cu"))
    (pad "2" smd rect (at 1.0 0) (size 0.8 0.8) (layers "F.Cu"))
  )
  (footprint "J_2pin" (layer "F.Cu") (at 12 14) (uuid "fp-j1")
    (property "Reference" "J1" (at 0 0) (layer "F.Cu"))
    (pad "1" smd rect (at -1.0 0) (size 0.8 0.8) (layers "F.Cu"))
    (pad "2" smd rect (at 1.0 0) (size 0.8 0.8) (layers "F.Cu"))
  )
)
"""
    )
    fv = KiCadFabView(pcb)
    pin1 = fv.virtual_layer("PIN1_TOP", VirtualLayerOptions())
    ref_by_id = {c.id: c.designator for c in fv.components()}
    owners = {ref_by_id[cid] for cid in pin1.owners.values() if cid in ref_by_id}
    assert "J1" in owners
    assert "F1" not in owners
    assert "FB1" not in owners
    assert "FU1" not in owners
    assert "SW1" not in owners
