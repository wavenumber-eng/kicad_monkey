"""Manufacturing release package on ThunderScope Rev 5.3 (Gerber X2/X1, Drill, IPC-2581B, PnP, BOM & 3D HLR DNP SVGs)."""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Literal

from kicad_monkey import KiCadPcb
from kicad_monkey.fab import (
    AssemblyDesignatorLayerOptions,
    AssemblyOutlineLayerOptions,
    ComponentVisibilityOverride,
    ComponentVisibilityPolicy,
    CutoutLayerOptions,
    HlrProjectedGeometry,
    Pin1LayerOptions,
    VirtualLayerOptions,
)

HERE = Path(__file__).resolve().parent
PROJECT_DIR = HERE.parent / "assets" / "projects" / "thunderscope_rev5_3"
PCB_FILE = PROJECT_DIR / "Thunderscope_Rev5.3.kicad_pcb"
OUT_DIR = HERE / "output"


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


def _style_and_pad_svg(
    svg_text: str,
    bg_color: str,
    *,
    outline_color: str,
    outline_opacity: float,
    pad_x: float = 16.0,
    pad_y: float = 4.0,
) -> str:
    """Expand viewBox to include overhanging BNC/edge connectors, add a canvas background, and stroke the board profile."""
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
    # Stroke the board silhouette to match the kcr pcb-svg outline style
    svg_text = re.sub(
        r'(<g data-key="PROFILE"[^>]*>.*?<path [^>]*?)stroke="none"',
        rf'\1stroke="{outline_color}" stroke-width="0.12" stroke-opacity="{outline_opacity:.2f}"',
        svg_text,
        count=1,
        flags=re.DOTALL,
    )
    bg = f'<rect x="{nx:.3f}" y="{ny:.3f}" width="{nw:.3f}" height="{nh:.3f}" fill="{bg_color}"/>'
    return svg_text.replace(">\n", f">\n{bg}\n", 1)


def _render_pair(
    fab,
    layers: tuple[str, ...],
    opts: VirtualLayerOptions,
    stem: str,
    *,
    top_paper: str = "#DDDDDD",
    top_dark: str = "#3A4B63",
) -> None:
    paper = next(
        iter(
            fab.to_svg(
                layers=layers,
                scale=4.0,
                virtual_options=opts,
                layer_colours={
                    "PROFILE": "#FFFFFF",
                    "CUTOUTS": "#880000",
                    "TOP": top_paper,
                    "DRILLS": "#D0D0D0",
                    "ASSEMBLY_OUTLINES_TOP": "#009EFF",
                    "ASSEMBLY_DESIGNATORS_TOP": "#0094FF",
                    "PIN1_TOP": "#FF0000",
                },
            ).values()
        )
    ).text
    (OUT_DIR / f"{stem}.svg").write_text(
        _style_and_pad_svg(paper, "#FFFFFF", outline_color="#000000", outline_opacity=0.35),
        encoding="utf-8",
    )

    dark = next(
        iter(
            fab.to_svg(
                layers=layers,
                scale=4.0,
                virtual_options=opts,
                layer_colours={
                    "PROFILE": "#19222E",
                    "CUTOUTS": "#F87171",
                    "TOP": top_dark,
                    "DRILLS": "#64748B",
                    "ASSEMBLY_OUTLINES_TOP": "#F0E800",
                    "ASSEMBLY_DESIGNATORS_TOP": "#FFEA00",
                    "PIN1_TOP": "#F03333",
                },
            ).values()
        )
    ).text
    (OUT_DIR / f"{stem}_dark.svg").write_text(
        _style_and_pad_svg(dark, "#11161D", outline_color="#A3A3A3", outline_opacity=0.32),
        encoding="utf-8",
    )


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    pcb = KiCadPcb.from_file(PCB_FILE)
    hlr_cache = _MemoryHlrCache()

    # P1 is the PCIe x4 PCB gold-finger edge connector (exclude_from_bom + exclude_from_pos_files),
    # not an assembled component, so suppress it from assembly outlines, designators, and Pin 1.
    visibility = ComponentVisibilityPolicy(
        overrides={
            "P1": ComponentVisibilityOverride(
                assembly_outline=False,
                assembly_designator=False,
                pin1=False,
            ),
        },
    )

    crossout_opts = VirtualLayerOptions(
        font_mode="truetype",
        font_family="Arial",
        font_bold=True,
        dnp_mode="crossout",
        hlr_cache=hlr_cache,
        visibility=visibility,
        cutouts=CutoutLayerOptions(
            scope="interior",
            hatch=True,
            hatch_pitch_mm=1.0,
            color_mode="monochrome",
        ),
        pin1=Pin1LayerOptions(style="dot", color_mode="monochrome"),
        assembly_outlines=AssemblyOutlineLayerOptions(detail="simple"),
        assembly_designators=AssemblyDesignatorLayerOptions(),
    )
    omit_opts = VirtualLayerOptions(
        font_mode="truetype",
        font_family="Arial",
        font_bold=True,
        dnp_mode="omit",
        hlr_cache=hlr_cache,
        visibility=visibility,
        cutouts=crossout_opts.cutouts,
        pin1=crossout_opts.pin1,
        assembly_outlines=crossout_opts.assembly_outlines,
        assembly_designators=crossout_opts.assembly_designators,
    )

    # 1. Bare-board fabrication outputs (Gerber X2, Gerber X1, Excellon NC Drill, IPC-2581B, PnP, BOM)
    fab = pcb.fab(stem="thunderscope_rev5_3")
    view = fab.view()

    gerber_x2 = fab.to_gerbers(
        virtual_layers=("CUTOUTS", "PIN1_TOP", "ASSEMBLY_OUTLINES_TOP"),
        profile_cutouts=True,
        virtual_options=crossout_opts,
    )
    gerber_x2.write(OUT_DIR / "gerber_x2", overwrite=True)

    gerber_x1 = fab.to_gerbers(x2_attributes=False, profile_cutouts=True)
    gerber_x1.write(OUT_DIR / "gerber_x1", overwrite=True)

    nc_drill = fab.to_nc_drill()
    nc_drill.write(OUT_DIR / "drill", overwrite=True)

    ipc2581 = fab.to_ipc2581(
        virtual_layers=("CUTOUTS", "PIN1_TOP"),
        virtual_options=crossout_opts,
    )
    ipc2581.write(OUT_DIR / "ipc2581", overwrite=True)

    pnp_out = fab.to_pnp()
    pnp_out.write(OUT_DIR / "assembly", overwrite=True)

    bom_out = fab.to_bom()
    bom_out.write(OUT_DIR / "assembly", overwrite=True)

    # 2. Bare-board top copper + cutouts preview SVG (Paper + Dark)
    _render_pair(
        fab,
        ("PROFILE", "TOP", "CUTOUTS", "DRILLS"),
        crossout_opts,
        "bare_board_fab",
        top_paper="#B91C1C",
        top_dark="#E88D4F",
    )

    # 3. 3D STEP HLR assembly comparison across ThunderScope's 32 DNP parts:
    #    dnp_mode="crossout" vs dnp_mode="omit" with kcr pcb-svg palette, Arial designators, and red Pin 1
    assy_layers = (
        "PROFILE",
        "CUTOUTS",
        "TOP",
        "DRILLS",
        "ASSEMBLY_OUTLINES_TOP",
        "ASSEMBLY_DESIGNATORS_TOP",
        "PIN1_TOP",
    )
    _render_pair(fab, assy_layers, crossout_opts, "assembly_dnp_crossout")
    _render_pair(fab, assy_layers, omit_opts, "assembly_dnp_omit")

    dnp_refs = sorted(c.designator for c in view.components() if not c.fitted)
    fitted_refs = sorted(c.designator for c in view.components() if c.fitted)

    manifest = {
        "board": PCB_FILE.name,
        "fitted_components": len(fitted_refs),
        "dnp_components": len(dnp_refs),
        "dnp_sample": dnp_refs[:12],
        "unique_3d_hlr_models": len(hlr_cache._store),
        "interior_cutouts": len(view.profile().cutouts),
        "bom_lines": len(view.bom()),
        "gerber_x2_files": sorted(gerber_x2.keys()),
        "gerber_x1_files": sorted(gerber_x1.keys()),
        "nc_drill_files": sorted(nc_drill.keys()),
        "ipc2581_files": sorted(ipc2581.keys()),
        "pnp_files": sorted(pnp_out.keys()),
        "bom_files": sorted(bom_out.keys()),
    }
    (OUT_DIR / "release_manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n",
        encoding="utf-8",
    )

    print(
        f"Release package complete for {PCB_FILE.name}: "
        f"{len(gerber_x2)} Gerber X2, {len(gerber_x1)} Gerber X1, "
        f"{len(nc_drill)} NC Drill, {len(ipc2581)} IPC-2581B, "
        f"{len(fitted_refs)} fitted / {len(dnp_refs)} DNP, "
        f"{len(hlr_cache._store)} unique 3D HLR models projected + 6 Paper/Dark SVGs"
    )


if __name__ == "__main__":
    main()
