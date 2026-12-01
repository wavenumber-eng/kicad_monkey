"""Runnable example: KiCadFabView, virtual fab layers, Gerber/Drill/IPC-2581,
and native KiCad User.* layer baking (vdoc) on the 34-component
``virtual_fab_layers.kicad_pcb`` KiCad 10 board (24 embedded 3D STEP models).
"""

from __future__ import annotations

import re
from pathlib import Path

from kicad_monkey import KiCadPcb
from kicad_monkey.fab import (
    AssemblyDesignatorLayerOptions,
    AssemblyOutlineLayerOptions,
    BakeVirtualLayersOptions,
    CapacitorLayerOptions,
    CutoutLayerOptions,
    DiodeLayerOptions,
    DiodeOverride,
    InductorLayerOptions,
    InductorOverride,
    PadLabelLayerOptions,
    Pin1LayerOptions,
    ResistorLayerOptions,
    VirtualLayerOptions,
)


class _MemoryHlrCache:
    """In-memory AssemblyHlrCache so each embedded 3D STEP model is projected once."""

    def __init__(self) -> None:
        self._store: dict[tuple[str, str, tuple[float, ...]], object] = {}

    def load(self, model_hash: str, side: str, pose_signature: tuple[float, ...]) -> object | None:
        return self._store.get((model_hash, side, pose_signature))

    def store(self, model_hash: str, side: str, pose_signature: tuple[float, ...], geometry: object) -> None:
        self._store[(model_hash, side, pose_signature)] = geometry


def _add_canvas_bg(svg_text: str, color: str) -> str:
    match = re.search(r'viewBox="([^"]+)"', svg_text)
    if not match:
        return svg_text
    x, y, w, h = match.group(1).split()
    bg = f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{color}"/>'
    return svg_text.replace(">\n", f">\n{bg}\n", 1)


def _render_pair(fab, layers: tuple[str, ...], opts: VirtualLayerOptions, out_dir: Path, stem: str) -> None:
    paper = next(
        iter(
            fab.to_svg(
                layers=layers,
                virtual_options=opts,
                layer_colours={"TOP": "#E2E8F0", "PROFILE": "#334155", "DRILLS": "#CBD5E1"},
            ).values()
        )
    ).text
    (out_dir / f"{stem}.svg").write_text(_add_canvas_bg(paper, "#FFFFFF"), encoding="utf-8")

    dark = next(
        iter(
            fab.to_svg(
                layers=layers,
                virtual_options=opts,
                layer_colours={"TOP": "#283546", "PROFILE": "#94A3B8", "DRILLS": "#11161D"},
            ).values()
        )
    ).text
    (out_dir / f"{stem}_dark.svg").write_text(_add_canvas_bg(dark, "#11161D"), encoding="utf-8")


def main() -> None:
    here = Path(__file__).resolve().parent
    pcb = KiCadPcb.from_file(here / "virtual_fab_layers.kicad_pcb")
    fab = pcb.fab()

    opts = VirtualLayerOptions(
        font_mode="stroke",
        stroke_font="sans_serif",
        dnp_mode="crossout",
        hlr_cache=_MemoryHlrCache(),
        cutouts=CutoutLayerOptions(scope="interior", hatch=True, hatch_pitch_mm=1.0),
        pin1=Pin1LayerOptions(style="dot", knockout=False),
        diodes=DiodeLayerOptions(
            color_mode="shaded",
            overrides={
                "D7": DiodeOverride(anode_pad="1", cathode_pad="3", diode_type="normal"),
                "D10": DiodeOverride(diode_type="schottky"),
            },
        ),
        capacitors=CapacitorLayerOptions(visibility_mode="all", color_mode="shaded"),
        inductors=InductorLayerOptions(
            visibility_mode="all",
            color_mode="shaded",
            overrides={"L2": InductorOverride(polarized=True, polarity_pad="1")},
        ),
        resistors=ResistorLayerOptions(style="zigzag", color_mode="shaded"),
        assembly_outlines=AssemblyOutlineLayerOptions(detail="simple"),
        assembly_designators=AssemblyDesignatorLayerOptions(),
        pad_labels=PadLabelLayerOptions(orientation="pad", knockout=False),
    )

    out_dir = here / "output"
    out_dir.mkdir(parents=True, exist_ok=True)

    # 1. Render Paper + Dark SVG pairs (composite + focused virtual layer views)
    views: tuple[tuple[str, tuple[str, ...]], ...] = (
        (
            "virtual_fab_layers",
            (
                "PROFILE",
                "CUTOUTS",
                "TOP",
                "DRILLS",
                "ASSEMBLY_OUTLINES_TOP",
                "ASSEMBLY_DESIGNATORS_TOP",
                "PIN1_TOP",
                "DIODES_TOP",
                "CAPACITORS_TOP",
                "INDUCTORS_TOP",
                "RESISTORS_TOP",
            ),
        ),
        ("virtual_cutouts", ("PROFILE", "CUTOUTS", "DRILLS")),
        ("virtual_pin1", ("PROFILE", "TOP", "DRILLS", "ASSEMBLY_OUTLINES_TOP", "PIN1_TOP")),
        ("virtual_diodes", ("PROFILE", "TOP", "DRILLS", "ASSEMBLY_OUTLINES_TOP", "DIODES_TOP")),
        (
            "virtual_passives",
            ("PROFILE", "TOP", "DRILLS", "ASSEMBLY_OUTLINES_TOP", "CAPACITORS_TOP", "INDUCTORS_TOP", "RESISTORS_TOP"),
        ),
        ("virtual_pad_labels", ("PROFILE", "TOP", "DRILLS", "ASSEMBLY_OUTLINES_TOP", "PAD_LABELS_TOP")),
    )
    for stem, layer_tuple in views:
        _render_pair(fab, layer_tuple, opts, out_dir, stem)

    # 2. Gerber X2 + Excellon NC Drill + IPC-2581B in memory
    gerbers = fab.to_gerbers(
        virtual_layers=("CUTOUTS", "PIN1_TOP", "DIODES_TOP", "ASSEMBLY_OUTLINES_TOP"),
        profile_cutouts=True,
        virtual_options=opts,
    )
    drills = fab.to_nc_drill()
    ipc = fab.to_ipc2581(virtual_layers=("CUTOUTS", "PIN1_TOP"), virtual_options=opts)
    print(f"Gerbers: {len(gerbers)} files | Drills: {len(drills)} files | IPC-2581: {len(ipc)} file")

    # 3. Bake virtual layers onto native KiCad User.* layers (idempotent Virtual_* groups)
    report = pcb.bake_virtual_layers(
        BakeVirtualLayersOptions(
            layers=("CUTOUTS", "PIN1_TOP", "DIODES_TOP", "ASSEMBLY_OUTLINES_TOP"),
            virtual_options=opts,
        )
    )
    print(f"Baked {sum(r.items_written for r in report.layers)} native KiCad primitives")


if __name__ == "__main__":
    main()
