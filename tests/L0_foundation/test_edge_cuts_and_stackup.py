"""Regression tests for Edge.Cuts hardening, PROFILE cutout masking, real stackup dielectrics,
KiCadFootprint per-layer SVG coloring, and KiCadProject.name derivation.
"""

from __future__ import annotations

from pathlib import Path

from kicad_monkey import (
    FpLine,
    GrLine,
    GrRect,
    KiCadFootprint,
    KiCadPcb,
    KiCadProject,
    KiCadSvgRenderOptions,
    Pad,
    Stroke,
    format_kicad_sexp,
)
from kicad_monkey.kicad_pad import PadShape, PadType


def test_fab_to_svg_profile_uses_luminance_mask_for_overlapping_cutouts() -> None:
    """Two crossing interior cutouts (+ shape) must be masked via <mask>, never evenodd."""
    pcb = KiCadPcb.new(paper="A4")
    # Outer 40 x 40 mm board
    pcb.gr_rects.append(GrRect(start_x=0.0, start_y=0.0, end_x=40.0, end_y=40.0, layer="Edge.Cuts"))
    # Two crossing interior slots forming a + sign
    pcb.gr_rects.append(GrRect(start_x=15.0, start_y=18.0, end_x=25.0, end_y=22.0, layer="Edge.Cuts"))
    pcb.gr_rects.append(GrRect(start_x=18.0, start_y=15.0, end_x=22.0, end_y=25.0, layer="Edge.Cuts"))

    fab = pcb.fab(stem="cross_cutout")
    view = fab.view()
    profile = view.profile()
    assert profile is not None
    assert len(profile.cutouts) == 2

    svg = next(iter(fab.to_svg(layers=("PROFILE",)).values())).text
    assert "<mask " in svg
    assert 'mask="url(#' in svg
    # Each cutout is painted black as its own <path> inside <mask> so crossing slots stay punched out
    assert svg.count('fill="black"') == 2


def test_edge_cuts_drops_tiny_stubs_and_duplicate_back_and_forth_lines() -> None:
    """Sub-1um stubs and back-and-forth duplicate Edge.Cuts segments must not break outline walking."""
    pcb = KiCadPcb.new(paper="A4")
    # Clean rectangle via 4 lines
    pcb.gr_lines.extend(
        [
            GrLine(0.0, 0.0, 20.0, 0.0, layer="Edge.Cuts"),
            GrLine(20.0, 0.0, 20.0, 10.0, layer="Edge.Cuts"),
            GrLine(20.0, 10.0, 0.0, 10.0, layer="Edge.Cuts"),
            GrLine(0.0, 10.0, 0.0, 0.0, layer="Edge.Cuts"),
            # Duplicate reversed segment
            GrLine(20.0, 0.0, 0.0, 0.0, layer="Edge.Cuts"),
            # 10 nm dangling stub attached to a corner
            GrLine(0.0, 0.0, 0.00001, 0.0, layer="Edge.Cuts"),
        ]
    )

    profile = pcb.fab().view().profile()
    assert profile is not None
    assert len(profile.cutouts) == 0
    xs = [pt.x / 1_000_000.0 for pt in profile.outer.points]
    ys = [pt.y / 1_000_000.0 for pt in profile.outer.points]
    assert abs((max(xs) - min(xs)) - 20.0) < 1e-3
    assert abs((max(ys) - min(ys)) - 10.0) < 1e-3


def test_edge_cuts_flattens_kicad11_ellipse_into_closed_profile() -> None:
    """KiCad 11 gr_ellipse on Edge.Cuts must flatten into a closed board profile."""
    raw = """(kicad_pcb (version 20260206) (generator "test")
  (general (thickness 1.6))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (44 "Edge.Cuts" user)
  )
  (gr_ellipse (center 50 50) (major_radius 20) (minor_radius 10) (rotation_angle 0) (stroke (width 0.15) (type solid)) (fill none) (layer "Edge.Cuts"))
)
"""
    pcb = KiCadPcb.from_string(raw)
    profile = pcb.fab().view().profile()
    assert profile is not None
    assert len(profile.outer.points) >= 16
    xs = [pt.x / 1_000_000.0 for pt in profile.outer.points]
    ys = [pt.y / 1_000_000.0 for pt in profile.outer.points]
    assert abs((max(xs) - min(xs)) - 40.0) < 0.2
    assert abs((max(ys) - min(ys)) - 20.0) < 0.2


def test_stackup_parses_addsublayer_and_populates_fab_dielectric() -> None:
    """Multi-ply prepreg (addsublayer) must round-trip and expose series-capacitor effective Dk."""
    raw = """(kicad_pcb (version 20260206) (generator "test")
  (general (thickness 1.54))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (44 "Edge.Cuts" user)
  )
  (setup
    (stackup
      (layer "F.Mask" (type "Top Solder Mask") (thickness 0.015) (epsilon_r 3.5) (loss_tangent 0.02))
      (layer "F.Cu" (type "copper") (thickness 0.035))
      (layer "dielectric 1" (type "prepreg") (thickness 0.10) (material "FR408HR") (epsilon_r 3.2) (loss_tangent 0.009)
        addsublayer (thickness 0.10) (material "FR408HR") (epsilon_r 4.0) (loss_tangent 0.011)
      )
      (layer "B.Cu" (type "copper") (thickness 0.035))
    )
  )
  (gr_rect (start 0 0) (end 20 20) (stroke (width 0.1) (type solid)) (layer "Edge.Cuts"))
)
"""
    pcb = KiCadPcb.from_string(raw)
    # Round-trip addsublayer through to_sexp()
    roundtripped = KiCadPcb.from_string(format_kicad_sexp(pcb.to_sexp()))
    assert roundtripped.stackup is not None
    diel_layer = next(ly for ly in roundtripped.stackup.layers if ly.name == "dielectric 1")
    assert len(diel_layer.sublayers) == 1

    stackup = roundtripped.fab().view().stackup()
    diel_row = next(r for r in stackup.rows if r.name == "dielectric 1")
    assert diel_row.thickness == 200_000  # 0.10 + 0.10 mm in nm
    assert diel_row.dielectric is not None
    # Series capacitor effective Dk of equal thicknesses 3.2 and 4.0: 2 / (1/3.2 + 1/4.0) = 3.5555...
    assert abs(diel_row.dielectric.constant - (2.0 / (1.0 / 3.2 + 1.0 / 4.0))) < 1e-4
    assert abs(diel_row.dielectric.loss_tangent - 0.010) < 1e-4


def test_footprint_to_svg_supports_per_layer_colors() -> None:
    """KiCadSvgRenderOptions.layer_colors must render copper pads, silkscreen, and courtyard distinctly."""
    fp = KiCadFootprint()
    fp.name = "Test_2Pin"
    fp.pads.append(
        Pad(
            number="1",
            pad_type=PadType.SMD,
            shape=PadShape.RECT,
            at_x=-1.0,
            at_y=0.0,
            size_x=0.8,
            size_y=0.8,
            layers=["F.Cu", "F.Mask", "F.Paste"],
        )
    )
    fp.fp_lines.append(FpLine(-2.0, -1.0, 2.0, -1.0, layer="F.SilkS", stroke=Stroke(width=0.12)))
    fp.fp_lines.append(FpLine(-2.2, 1.2, 2.2, 1.2, layer="F.CrtYd", stroke=Stroke(width=0.05)))

    svg = fp.to_svg(
        black_and_white=False,
        options=KiCadSvgRenderOptions(
            background_color="#FFFFFF",
            layer_colors={"F.Cu": "#C83434", "F.SilkS": "#0F172A", "F.CrtYd": "#7C3AED"},
        ),
    )
    assert "#C83434" in svg
    assert "#0F172A" in svg
    assert "#7C3AED" in svg


def test_kicad_project_from_file_populates_name(tmp_path: Path) -> None:
    """KiCadProject.from_file() must derive project.name from the project file stem."""
    project = KiCadProject.create("demo_board", tmp_path)
    project.write_project()
    reloaded = KiCadProject.from_file(tmp_path / "demo_board.kicad_pro")
    assert reloaded.name == "demo_board"
