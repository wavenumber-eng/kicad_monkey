"""Runnable example: KiCadFabView, virtual fab layers, Gerber/Drill/IPC-2581,
and native KiCad User.* layer baking (vdoc) on the 34-component
``virtual_fab_layers.kicad_pcb`` KiCad 10 board (24 embedded 3D STEP models).
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Literal

from kicad_monkey import KiCadPcb
from kicad_monkey.fab import (
    AssemblyDesignatorLayerOptions,
    AssemblyOutlineLayerOptions,
    BakeVirtualLayersOptions,
    CapacitorLayerOptions,
    CutoutLayerOptions,
    DiodeLayerOptions,
    DiodeOverride,
    HlrProjectedGeometry,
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
        self._store: dict[tuple[str, Literal["top", "bottom"], tuple[float, ...]], HlrProjectedGeometry] = {}

    def load(
        self,
        model_hash: str,
        side: Literal["top", "bottom"],
        pose_signature: tuple[float, ...],
    ) -> HlrProjectedGeometry | None:
        return self._store.get((model_hash, side, pose_signature))

    def store(
        self,
        model_hash: str,
        side: Literal["top", "bottom"],
        pose_signature: tuple[float, ...],
        geometry: HlrProjectedGeometry,
    ) -> None:
        self._store[(model_hash, side, pose_signature)] = geometry


def _pad_and_add_canvas_bg(
    svg_text: str,
    color: str,
    *,
    outline_color: str,
    outline_opacity: float,
    pad_x: float = 12.0,
    pad_y: float = 4.0,
) -> str:
    """Expand viewBox to include overhanging connectors (J4 USB-C, J5 SMA), add a canvas background, and stroke the board profile."""
    match = re.search(r'viewBox="([^"]+)"', svg_text)
    if not match:
        return svg_text
    x, y, w, h = (float(tok) for tok in match.group(1).split())
    nx, ny, nw, nh = x - pad_x, y - pad_y, w + 2.0 * pad_x, h + 2.0 * pad_y
    svg_text = re.sub(
        r'viewBox="[^"]+"',
        f'viewBox="{nx:.3f} {ny:.3f} {nw:.3f} {nh:.3f}"',
        svg_text,
        count=1,
    )
    m_w = re.search(r'width="([0-9.]+)([^"]*)"', svg_text)
    if m_w and w > 0:
        scale = float(m_w.group(1)) / w
        unit = m_w.group(2)
        svg_text = re.sub(r'width="[0-9.]+[^"]*"', f'width="{nw * scale:.1f}{unit}"', svg_text, count=1)
        svg_text = re.sub(r'height="[0-9.]+[^"]*"', f'height="{nh * scale:.1f}{unit}"', svg_text, count=1)
    svg_text = re.sub(
        r'(<g data-key="PROFILE"[^>]*>.*?<path [^>]*?)stroke="none"',
        rf'\1stroke="{outline_color}" stroke-width="0.10" stroke-opacity="{outline_opacity:.2f}"',
        svg_text,
        count=1,
        flags=re.DOTALL,
    )
    bg = f'<rect x="{nx:.3f}" y="{ny:.3f}" width="{nw:.3f}" height="{nh:.3f}" fill="{color}"/>'
    return svg_text.replace(">\n", f">\n{bg}\n", 1)


# Matches kcr pcb-svg paper palette
_PAPER_COLOURS: dict[str, str] = {
    "PROFILE": "#FFFFFF",
    "TOP": "#DDDDDD",
    "DRILLS": "#D0D0D0",
    "CUTOUTS": "#880000",
    "ASSEMBLY_OUTLINES_TOP": "#009EFF",
    "ASSEMBLY_DESIGNATORS_TOP": "#0094FF",
    "PIN1_TOP": "#FF0000",
    "PAD_LABELS_TOP": "#C2410C",
}

_DARK_COLOURS: dict[str, str] = {
    "PROFILE": "#19222E",
    "TOP": "#3A4B63",
    "DRILLS": "#64748B",
    "CUTOUTS": "#F87171",
    "ASSEMBLY_OUTLINES_TOP": "#F0E800",
    "ASSEMBLY_DESIGNATORS_TOP": "#FFEA00",
    "PIN1_TOP": "#F03333",
    "PAD_LABELS_TOP": "#FB923C",
}


def _render_pair(fab, layers: tuple[str, ...], opts: VirtualLayerOptions, out_dir: Path, stem: str) -> None:
    paper = next(
        iter(
            fab.to_svg(
                layers=layers,
                virtual_options=opts,
                layer_colours=_PAPER_COLOURS,
            ).values()
        )
    ).text
    (out_dir / f"{stem}.svg").write_text(
        _pad_and_add_canvas_bg(paper, "#FFFFFF", outline_color="#000000", outline_opacity=0.32),
        encoding="utf-8",
    )

    dark = next(
        iter(
            fab.to_svg(
                layers=layers,
                virtual_options=opts,
                layer_colours=_DARK_COLOURS,
            ).values()
        )
    ).text
    (out_dir / f"{stem}_dark.svg").write_text(
        _pad_and_add_canvas_bg(dark, "#11161D", outline_color="#A3A3A3", outline_opacity=0.28),
        encoding="utf-8",
    )


def main() -> None:
    here = Path(__file__).resolve().parent
    pcb = KiCadPcb.from_file(here / "virtual_fab_layers.kicad_pcb")
    fab = pcb.fab()

    opts = VirtualLayerOptions(
        font_mode="truetype",
        font_family="Arial",
        font_bold=True,
        dnp_mode="crossout",
        hlr_cache=_MemoryHlrCache(),
        cutouts=CutoutLayerOptions(
            scope="interior",
            hatch=True,
            hatch_pitch_mm=1.0,
            color_mode="monochrome",
        ),
        pin1=Pin1LayerOptions(style="dot", knockout=False, color_mode="monochrome"),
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
        pad_labels=PadLabelLayerOptions(
            font_mode="truetype",
            font_family="Arial",
            font_bold=True,
            orientation="pad",
            knockout=False,
            color_mode="monochrome",
        ),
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
