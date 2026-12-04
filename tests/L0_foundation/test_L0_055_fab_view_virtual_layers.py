"""L0 foundation tests for KiCadFabView, all 17 virtual fab layers, writers, Micro-STEP, and vdoc baking."""

from __future__ import annotations

from pathlib import Path

import pytest
from kicad_monkey import KiCadPcb
from kicad_monkey.fab import (
    AssemblyOutlineLayerOptions,
    BakeVirtualLayersOptions,
    CapacitorLayerOptions,
    DiodeLayerOptions,
    InductorLayerOptions,
    Pin1LayerOptions,
    ResistorLayerOptions,
    VirtualLayerOptions,
    bake_virtual_layers_to_pcb,
    clear_baked_virtual_layers,
    detect_user_layer_collisions,
)

RACK = {
    "id": "L0_055",
    "stratum": "L0_foundation",
    "concerns": ["rendering.board", "parsing.pcb"],
    "lanes": ["fast", "full", "strict"],
    "title": "Analytic KiCadFabView, 17 virtual layers, Gerber/Drill/IPC-2581/SVG/Micro-STEP, and vdoc baking",
}


def _sample_board_sexp() -> str:
    """Self-contained KiCad board exercising cutouts, diodes, caps, inductors, resistors, ICs, and DNP."""
    return """(kicad_pcb (version 20241229) (generator "pcbnew") (generator_version "9.0")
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
    (48 "B.Fab" user)
    (49 "F.Fab" user)
    (50 "User.1" user)
    (51 "User.2" user)
  )
  (setup (pad_to_mask_clearance 0.05))
  (net 0 "")
  (net 1 "GND")
  (net 2 "+3V3")
  (net 3 "SIG")
  (gr_rect (start 0 0) (end 50 40) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts") (uuid "00000000-0000-0000-0000-000000000001"))
  (gr_rect (start 30 22) (end 44 34) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts") (uuid "00000000-0000-0000-0000-000000000002"))
  (segment (start 10 10) (end 20 10) (width 0.25) (layer "F.Cu") (net 2) (uuid "00000000-0000-0000-0000-000000000003"))
  (via (at 20 10) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 2) (uuid "00000000-0000-0000-0000-000000000004"))

  (footprint "LED_SMD:LED_0805" (layer "F.Cu") (at 10 10 0) (uuid "10000000-0000-0000-0000-000000000001")
    (property "Reference" "D1" (at 0 -2 0) (layer "F.SilkS") (uuid "10000000-0000-0000-0000-000000000011"))
    (property "Value" "LED_GREEN" (at 0 2 0) (layer "F.Fab") (uuid "10000000-0000-0000-0000-000000000012"))
    (property "DIODE_TYPE" "led" (at 0 0 0) (layer "F.Fab") (hide yes) (uuid "10000000-0000-0000-0000-000000000013"))
    (pad "1" smd roundrect (at -1.0 0) (size 1.0 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (roundrect_rratio 0.25) (net 2 "+3V3"))
    (pad "2" smd roundrect (at 1.0 0) (size 1.0 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (roundrect_rratio 0.25) (net 1 "GND"))
  )

  (footprint "Capacitor_Tantalum_SMD:CP_EIA-3216-18_Kemet-A" (layer "F.Cu") (at 20 10 0) (uuid "20000000-0000-0000-0000-000000000001")
    (property "Reference" "C1" (at 0 -2 0) (layer "F.SilkS") (uuid "20000000-0000-0000-0000-000000000011"))
    (property "Value" "10uF Tantalum" (at 0 2 0) (layer "F.Fab") (uuid "20000000-0000-0000-0000-000000000012"))
    (property "POSITIVE_PAD" "1" (at 0 0 0) (layer "F.Fab") (hide yes) (uuid "20000000-0000-0000-0000-000000000013"))
    (pad "1" smd rect (at -1.5 0) (size 1.0 1.4) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "+3V3"))
    (pad "2" smd rect (at 1.5 0) (size 1.0 1.4) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND"))
  )

  (footprint "Inductor_SMD:L_0805" (layer "F.Cu") (at 30 10 0) (uuid "30000000-0000-0000-0000-000000000001")
    (property "Reference" "L1" (at 0 -2 0) (layer "F.SilkS") (uuid "30000000-0000-0000-0000-000000000011"))
    (property "Value" "4.7uH" (at 0 2 0) (layer "F.Fab") (uuid "30000000-0000-0000-0000-000000000012"))
    (property "INDUCTOR_POLARITY_PAD" "1" (at 0 0 0) (layer "F.Fab") (hide yes) (uuid "30000000-0000-0000-0000-000000000013"))
    (pad "1" smd rect (at -1.2 0) (size 0.9 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "+3V3"))
    (pad "2" smd rect (at 1.2 0) (size 0.9 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 3 "SIG"))
  )

  (footprint "Resistor_SMD:R_0805" (layer "F.Cu") (at 10 20 0) (uuid "40000000-0000-0000-0000-000000000001")
    (property "Reference" "R1" (at 0 -2 0) (layer "F.SilkS") (uuid "40000000-0000-0000-0000-000000000011"))
    (property "Value" "10k" (at 0 2 0) (layer "F.Fab") (uuid "40000000-0000-0000-0000-000000000012"))
    (pad "1" smd rect (at -1.0 0) (size 0.9 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 3 "SIG"))
    (pad "2" smd rect (at 1.0 0) (size 0.9 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND"))
  )

  (footprint "Package_SO:SOIC-8" (layer "F.Cu") (at 20 25 0) (uuid "50000000-0000-0000-0000-000000000001")
    (property "Reference" "U1" (at 0 -4 0) (layer "F.SilkS") (uuid "50000000-0000-0000-0000-000000000011"))
    (property "Value" "OPAMP" (at 0 4 0) (layer "F.Fab") (uuid "50000000-0000-0000-0000-000000000012"))
    (pad "1" smd rect (at -2.5 -1.9) (size 1.5 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "+3V3"))
    (pad "2" smd rect (at -2.5 -0.63) (size 1.5 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 3 "SIG"))
    (pad "3" smd rect (at -2.5 0.63) (size 1.5 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND"))
    (pad "4" smd rect (at -2.5 1.9) (size 1.5 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND"))
    (pad "5" smd rect (at 2.5 1.9) (size 1.5 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 3 "SIG"))
    (pad "6" smd rect (at 2.5 0.63) (size 1.5 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 3 "SIG"))
    (pad "7" smd rect (at 2.5 -0.63) (size 1.5 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "+3V3"))
    (pad "8" smd rect (at 2.5 -1.9) (size 1.5 0.6) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "+3V3"))
  )

  (footprint "Resistor_SMD:R_0805" (layer "F.Cu") (at 10 30 0) (attr smd dnp) (uuid "60000000-0000-0000-0000-000000000001")
    (property "Reference" "R2" (at 0 -2 0) (layer "F.SilkS") (uuid "60000000-0000-0000-0000-000000000011"))
    (property "Value" "DNP" (at 0 2 0) (layer "F.Fab") (uuid "60000000-0000-0000-0000-000000000012"))
    (pad "1" smd rect (at -1.0 0) (size 0.9 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 3 "SIG"))
    (pad "2" smd rect (at 1.0 0) (size 0.9 1.2) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND"))
  )
)
"""


def test_kicad_fab_view_virtual_layers_and_dnp_crossout() -> None:
    pcb = KiCadPcb.from_string(_sample_board_sexp())
    fab = pcb.fab(stem="sample")
    view = fab.view()

    prof = view.profile()
    assert prof is not None
    assert len(prof.cutouts) == 1
    assert len(view.components()) == 6
    assert len(view.holes()) == 1

    # Check all top-side virtual layer families produce items
    opts = VirtualLayerOptions(
        dnp_mode="crossout",
        pin1=Pin1LayerOptions(),
        diodes=DiodeLayerOptions(),
        capacitors=CapacitorLayerOptions(),
        inductors=InductorLayerOptions(),
        resistors=ResistorLayerOptions(),
        assembly_outlines=AssemblyOutlineLayerOptions(),
    )
    for key in (
        "CUTOUTS",
        "PIN1_TOP",
        "DIODES_TOP",
        "CAPACITORS_TOP",
        "INDUCTORS_TOP",
        "RESISTORS_TOP",
        "ASSEMBLY_OUTLINES_TOP",
        "ASSEMBLY_DESIGNATORS_TOP",
        "PAD_LABELS_TOP",
    ):
        res = view.virtual_layer(key, opts)
        assert len(res.placed) > 0, f"Expected non-empty virtual layer {key}"

    # Verify DNP crossout emits crossout items for R2
    asm = view.virtual_layer("ASSEMBLY_OUTLINES_TOP", opts)
    assert any(it.kind == "assembly_dnp_crossout" for it in asm.placed)


def test_kicad_fab_writers_and_micro_step(tmp_path: Path) -> None:
    pcb = KiCadPcb.from_string(_sample_board_sexp())
    fab = pcb.fab(stem="sample")

    svg = fab.to_svg(
        layers=["TOP", "TOPOVERLAY", "CUTOUTS", "PIN1_TOP", "DIODES_TOP", "RESISTORS_TOP"]
    )
    assert "<svg" in svg["sample.svg"].text

    gerbers = fab.to_gerbers(
        virtual_layers=["CUTOUTS", "PIN1_TOP", "DIODES_TOP", "RESISTORS_TOP"],
        profile_cutouts=True,
    )
    assert "sample.GTL" in gerbers
    assert "sample.GCU" in gerbers
    assert "sample.GDT" in gerbers
    assert "Wavenumber,kicad-monkey" in gerbers["sample.GTL"].text

    drill = fab.to_nc_drill()
    assert len(drill) >= 1

    ipc = fab.to_ipc2581(virtual_layers=["CUTOUTS", "PIN1_TOP", "DIODES_TOP"])
    assert "<IPC-2581" in ipc["sample.cvg"].text

    pnp = fab.to_pnp()
    assert next(iter(pnp.values())).count == 5  # R2 is DNP

    bom = fab.to_bom()
    assert next(iter(bom.values())).count == 5

    step_path = tmp_path / "sample.step"
    stats = fab.to_micro_step(step_path)
    assert step_path.is_file()
    assert stats.solid_count >= 1
    assert "ISO-10303-21;" in step_path.read_text(encoding="utf-8")


def test_kicad_vdoc_bake_collision_guard_and_roundtrip() -> None:
    pcb = KiCadPcb.from_string(_sample_board_sexp())
    opts = BakeVirtualLayersOptions(
        layers=("CUTOUTS", "PIN1_TOP", "DIODES_TOP", "RESISTORS_TOP", "ASSEMBLY_DESIGNATORS_TOP")
    )
    rep = pcb.bake_virtual_layers(opts)
    assert sum(r.items_written for r in rep.layers) > 0
    assert any(g.name == "Virtual_CUTOUTS" for g in pcb.groups)

    # Round-trip through S-expression and re-bake cleanly without false collision
    pcb2 = KiCadPcb.from_string(pcb.to_string())
    assert detect_user_layer_collisions(pcb2, opts.layers) == ()
    rep2 = bake_virtual_layers_to_pcb(pcb2, pcb2.fab().view(), opts)
    assert sum(r.removed_previous for r in rep2.layers) > 0

    removed = clear_baked_virtual_layers(pcb2)
    assert removed > 0
    assert not any(g.name.startswith("Virtual_") for g in pcb2.groups)


def test_kicad_fab_has_zero_altium_monkey_imports() -> None:
    pkg_root = Path(__file__).resolve().parents[2] / "src" / "py" / "kicad_monkey"
    for sub in ("fab", "geom", "fab_view_contracts", "gerber"):
        for py in (pkg_root / sub).rglob("*.py"):
            for line in py.read_text(encoding="utf-8").splitlines():
                if ("import " in line or "from " in line) and "altium_monkey" in line:
                    pytest.fail(f"Found forbidden altium_monkey import in {py}: {line}")


def test_kcr_fab_overwrites_prunes_stale_layers_and_prints_acr_table(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    from kicad_cruncher._cli import main as kcr_main

    pcb_path = tmp_path / "demo.kicad_pcb"
    pcb_path.write_text(_sample_board_sexp(), encoding="utf-8")
    out_dir = tmp_path / "fab_out"

    with pytest.raises(SystemExit) as exc1:
        kcr_main(
            [
                "fab",
                str(pcb_path),
                "-o",
                str(out_dir),
                "--virtual-layers",
                "DIODES_TOP",
                "--no-color",
            ]
        )
    assert exc1.value.code == 0
    err1 = capsys.readouterr().err
    assert "EXT" in err1 and "LAYER" in err1 and "STATUS" in err1 and "COUNT" in err1
    assert "Top Diode Orientation" in err1
    assert "Excellon NC drill" in err1
    assert (out_dir / "gerbers" / "demo.GTL").is_file()
    assert (out_dir / "gerbers" / "demo.GDT").is_file()
    assert (out_dir / "demo.fab-report.json").is_file()

    # Second run without virtual layers: overwrites cleanly without FileExistsError
    # and prunes stale demo.GDT from the first run.
    with pytest.raises(SystemExit) as exc2:
        kcr_main(
            [
                "fab",
                str(pcb_path),
                "-o",
                str(out_dir),
                "--no-virtual-layers",
                "--no-color",
            ]
        )
    assert exc2.value.code == 0
    _ = capsys.readouterr()
    assert (out_dir / "gerbers" / "demo.GTL").is_file()
    assert not (out_dir / "gerbers" / "demo.GDT").exists()


def test_pin1_oblique_polarity_orientation_and_nearly_square_tie_break(tmp_path: Path) -> None:
    """Oblique A/K & +/- rotate along component angle under 'pad' while orthogonal stays upright."""
    import math
    from kicad_monkey.fab.view.kicad_fab_view import KiCadFabView
    from kicad_monkey.fab.virtual import build_virtual_layer

    pcb_text = """(kicad_pcb (version 20240108) (generator pcbnew)
      (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
      (gr_rect (start 0 0) (end 40 20) (stroke (width 0.1)) (layer "Edge.Cuts"))
      (footprint "Diode_SMD:D_SMB" (layer "F.Cu") (at 10 10 45)
        (property "Reference" "D8" (at 0 0) (layer "F.SilkS"))
        (property "Value" "SMBJ100A" (at 0 0) (layer "F.Fab"))
        (pad "1" smd rect (at -2.15 0 45) (size 2.5 2.3) (layers "F.Cu"))
        (pad "2" smd rect (at 2.15 0 225) (size 2.5 2.3) (layers "F.Cu")))
      (footprint "Capacitor_SMD:CP_Elec" (layer "F.Cu") (at 22 10 -90)
        (property "Reference" "C2" (at 0 0) (layer "F.SilkS"))
        (property "Value" "100uF" (at 0 0) (layer "F.Fab"))
        (pad "1" smd rect (at -2 0 270) (size 3.0 1.4) (layers "F.Cu"))
        (pad "2" smd rect (at 2 0 270) (size 3.0 1.4) (layers "F.Cu")))
      (footprint "Capacitor_THT:CP_Radial_Elec" (layer "F.Cu") (at 32 10 30)
        (property "Reference" "C3" (at 0 0) (layer "F.SilkS"))
        (property "Value" "10uF" (at 0 0) (layer "F.Fab"))
        (pad "1" thru_hole circle (at -1.5 0 30) (size 1.8 1.8) (drill 0.8) (layers "*.Cu"))
        (pad "2" thru_hole circle (at 1.5 0 30) (size 1.8 1.8) (drill 0.8) (layers "*.Cu"))))"""
    pcb_path = tmp_path / "oblique.kicad_pcb"
    pcb_path.write_text(pcb_text, encoding="utf-8")
    view = KiCadFabView(KiCadPcb.from_file(pcb_path))

    def longest_angle(items: list[object], prefix: str) -> float:
        best_len = -1.0
        best_ang = 0.0
        for item in items:
            if not getattr(item, "id", "").startswith(prefix):
                continue
            start = getattr(item, "start", None)
            end = getattr(item, "end", None)
            if start is None or end is None:
                continue
            dx, dy = end[0] - start[0], end[1] - start[1]
            length = math.hypot(dx, dy)
            if length > best_len:
                best_len = length
                best_ang = math.degrees(math.atan2(dy, dx)) % 180.0
        assert best_len > 0.0, f"No strokes matched prefix {prefix}"
        return best_ang

    comp_ids = {c.designator: c.id for c in view.placements()}

    # Default ("pad"): D8 K stem rotated +45 deg from vertical -> 135 deg; C2 '-' stays 0 deg; C3 '-' at 30 deg.
    res_pad = build_virtual_layer(view, "PIN1_TOP", VirtualLayerOptions())
    assert abs(longest_angle(res_pad.placed, f"pin1.{comp_ids['D8']}.diode_K.") - 135.0) < 2.0
    c2_ang = longest_angle(res_pad.placed, f"pin1.{comp_ids['C2']}.cap_neg.")
    assert c2_ang < 2.0 or abs(c2_ang - 180.0) < 2.0
    assert abs(longest_angle(res_pad.placed, f"pin1.{comp_ids['C3']}.cap_neg.") - 30.0) < 2.0

    # Upright & Orthogonal keep polarity labels horizontal (D8 K vertical stem at 90 deg, C3 '-' at 0 deg).
    for mode in ("upright", "orthogonal"):
        res_mode = build_virtual_layer(
            view,
            "PIN1_TOP",
            VirtualLayerOptions(pin1=Pin1LayerOptions(label_orientation=mode)),
        )
        assert abs(longest_angle(res_mode.placed, f"pin1.{comp_ids['D8']}.diode_K.") - 90.0) < 2.0
        c3_ang = longest_angle(res_mode.placed, f"pin1.{comp_ids['C3']}.cap_neg.")
        assert c3_ang < 2.0 or abs(c3_ang - 180.0) < 2.0

    # Nearly-square 2.5 x 2.3 mm pad at +45 deg picks +45 deg (not -45 deg) in PAD_LABELS_TOP.
    pad_labels = build_virtual_layer(view, "PAD_LABELS_TOP", VirtualLayerOptions())
    d8_1_ang = longest_angle(pad_labels.placed, f"padlbl.{comp_ids['D8']}.1.")
    assert abs(d8_1_ang - 135.0) < 2.0  # '1' vertical stem rotated +45 deg CCW -> 135 deg


def test_assembly_designator_max_font_size_and_arc_concave_outline() -> None:
    """Regression: max_font_size_mm must cap in nm, and arc-bounded concave HLR outlines must polygonize."""
    from kicad_monkey.fab import AssemblyDesignatorLayerOptions
    from kicad_monkey.fab.geometry.placed import PlacedStroke
    from kicad_monkey.fab.virtual._assembly import (
        _component_annotation_region,
        _fit_designator_in_region,
        fit_assembly_designators,
    )

    # 1. Verify max_font_size_mm is strictly respected in nanometres on a large 25x12 mm component
    large_pcb = """(kicad_pcb (version 20241229) (generator "pcbnew") (generator_version "9.0")
      (general (thickness 1.6))
      (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
      (gr_rect (start 0 0) (end 40 30) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
      (footprint "Test:BigConn" (layer "F.Cu") (at 20 15 0)
        (property "Reference" "J1" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "BIG" (at 0 0 0) (layer "F.Fab"))
        (pad "1" smd rect (at -12 -5) (size 1 1) (layers "F.Cu"))
        (pad "2" smd rect (at 12 5) (size 1 1) (layers "F.Cu"))))"""
    view = KiCadPcb.from_string(large_pcb).fab().view()
    opts = VirtualLayerOptions(
        assembly_designators=AssemblyDesignatorLayerOptions(max_font_size_mm=2.4)
    )
    fitted = fit_assembly_designators(view, "top", opts)
    assert len(fitted) == 1
    assert fitted[0].ref == "J1"
    assert fitted[0].height_nm <= 2_400_000.0 + 1.0

    # 2. Concave U-shaped outline with rounded outer corners (circular arcs): must NOT collapse to convex hull
    mm = 1_000_000.0

    def seg(p0: tuple[float, float], p1: tuple[float, float], idx: int) -> PlacedStroke:
        return PlacedStroke(
            layer="Top Assembly Outlines",
            net=None,
            kind="assembly_outline",
            id=f"s{idx}",
            source=None,
            start=(p0[0] * mm, p0[1] * mm),
            end=(p1[0] * mm, p1[1] * mm),
            center=None,
            clockwise=False,
            width=120_000.0,
            cap="round",
            layer_key="ASSEMBLY_OUTLINES_TOP",
        )

    def arc(
        p0: tuple[float, float],
        p1: tuple[float, float],
        ctr: tuple[float, float],
        cw: bool,
        idx: int,
    ) -> PlacedStroke:
        return PlacedStroke(
            layer="Top Assembly Outlines",
            net=None,
            kind="assembly_outline",
            id=f"a{idx}",
            source=None,
            start=(p0[0] * mm, p0[1] * mm),
            end=(p1[0] * mm, p1[1] * mm),
            center=(ctr[0] * mm, ctr[1] * mm),
            clockwise=cw,
            width=120_000.0,
            cap="round",
            layer_key="ASSEMBLY_OUTLINES_TOP",
        )

    # C-shape: solid vertical spine on x in [8, 10], y in [0, 10], two arms x in [0, 8] at y in [0, 2] & [8, 10],
    # with 1 mm circular fillets at top-right (10, 10) and bottom-right (10, 0).
    # True area ~ 10*2 + 8*2 + 8*2 - 2*(1 - pi/4) = 51.57 mm2 (vs convex hull ~ 99.6 mm2).
    strokes = [
        seg((0.0, 0.0), (9.0, 0.0), 0),
        arc((9.0, 0.0), (10.0, 1.0), (9.0, 1.0), False, 1),
        seg((10.0, 1.0), (10.0, 9.0), 2),
        arc((10.0, 9.0), (9.0, 10.0), (9.0, 9.0), False, 3),
        seg((9.0, 10.0), (0.0, 10.0), 4),
        seg((0.0, 10.0), (0.0, 8.0), 5),
        seg((0.0, 8.0), (8.0, 8.0), 6),
        seg((8.0, 8.0), (8.0, 2.0), 7),
        seg((8.0, 2.0), (0.0, 2.0), 8),
        seg((0.0, 2.0), (0.0, 0.0), 9),
    ]
    region = _component_annotation_region(strokes, [], None)
    assert region is not None
    area_mm2 = region.area / 1e12
    assert 48.0 < area_mm2 < 54.0, f"Expected concave C-shape area ~51.6 mm2, got {area_mm2:.2f}"

    fit = _fit_designator_in_region(region, 2.0, (0.0, 90.0), max_height_nm=2_400_000.0)
    assert fit is not None
    cx_mm, cy_mm = fit[0][0] / mm, fit[0][1] / mm
    # Must sit inside the solid C-shape, NOT inside the empty notch (x in [0, 8], y in [2, 8])
    assert not (0.0 <= cx_mm <= 7.9 and 2.1 <= cy_mm <= 7.9), (
        f"Designator center ({cx_mm:.2f}, {cy_mm:.2f}) landed in empty concave notch"
    )

    # 3. Component spanning an interior board slot must keep its full body (not clip out the slot)
    slot_pcb = """(kicad_pcb (version 20241229) (generator "pcbnew") (generator_version "9.0")
      (general (thickness 1.6))
      (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
      (gr_rect (start 0 0) (end 40 30) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
      (gr_rect (start 10 14.5) (end 26 15.5) (stroke (width 0.1) (type solid)) (fill none) (layer "Edge.Cuts"))
      (footprint "Test:SlotConn" (layer "F.Cu") (at 20 15 0)
        (property "Reference" "J3" (at 0 0 0) (layer "F.SilkS"))
        (property "Value" "CONN" (at 0 0 0) (layer "F.Fab"))
        (pad "1" smd rect (at -6 -4) (size 1 1) (layers "F.Cu"))
        (pad "2" smd rect (at 6 -4) (size 1 1) (layers "F.Cu"))
        (pad "3" smd rect (at 6 4) (size 1 1) (layers "F.Cu"))
        (pad "4" smd rect (at -6 4) (size 1 1) (layers "F.Cu"))))"""
    slot_view = KiCadPcb.from_string(slot_pcb).fab().view()
    slot_fit = fit_assembly_designators(slot_view, "top", opts)
    assert len(slot_fit) == 1
    assert slot_fit[0].ref == "J3"
    assert abs(slot_fit[0].angle_deg) < 1e-6
    assert abs(slot_fit[0].center_nm[0] / mm - 20.0) < 0.5
    assert abs(slot_fit[0].center_nm[1] / mm - (-15.0)) < 0.5
    assert abs(slot_fit[0].height_nm / mm - 2.4) < 0.05
