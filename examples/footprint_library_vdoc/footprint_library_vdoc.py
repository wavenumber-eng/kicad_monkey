"""Extract footprints with embedded 3D STEP models, bake vdoc layers, and render multi-color before/after SVGs."""

from __future__ import annotations

import json
import re
from pathlib import Path

from kicad_monkey import KiCadFootprint, KiCadPcb, KiCadSvgRenderOptions
from kicad_monkey.fab import (
    AssemblyOutlineLayerOptions,
    BakeFootprintVirtualLayersOptions,
    CapacitorLayerOptions,
    DiodeLayerOptions,
    DiodeOverride,
    Pin1LayerOptions,
    ResistorLayerOptions,
    VirtualLayerOptions,
    bake_virtual_layers_to_footprint,
    detect_footprint_layer_collisions,
)
from kicad_monkey.kicad_library_extraction import (
    extract_footprints,
    write_pretty_library,
)

HERE = Path(__file__).resolve().parent
SOURCE_PCB = HERE.parent / "fab_virtual_layers" / "virtual_fab_layers.kicad_pcb"
OUT_DIR = HERE / "output"
PRETTY_DIR = OUT_DIR / "vdoc_parts.pretty"

# Representative parts spanning IC, Schottky diode, tantalum capacitor, and 0402 resistor
TARGET_REFS = ("U1", "D10", "C1", "R1")
VDOC_LAYERS = ("ASSEMBLY_OUTLINES_TOP", "PIN1_TOP", "DIODES_TOP", "CAPACITORS_TOP", "RESISTORS_TOP")

# Copper rendered underneath; 3D HLR (F.Fab) & baked User.* vdoc layers rendered ON TOP (silkscreen hidden!)
_COPPER_LAYERS = ["F.Cu", "*.Cu", "B.Cu"]
_OVERLAY_LAYERS = [
    "F.Fab",
    "B.Fab",
    "User.1",
    "User.2",
    "User.3",
    "User.4",
    "User.5",
    "User.6",
    "User.7",
    "User.8",
    "User.9",
]

# Distinct high-contrast per-layer palettes (copper underneath, bright HLR & vdoc on top, no silkscreen)
_PAPER_LAYER_COLORS: dict[str, str] = {
    "F.Cu": "#D97706",
    "*.Cu": "#D97706",
    "B.Cu": "#2563EB",
    "F.Fab": "#0284C7",
    "B.Fab": "#0369A1",
    "User.1": "#DC2626",
    "User.2": "#E11D48",
    "User.3": "#F43F5E",
    "User.4": "#059669",
    "User.5": "#10B981",
    "User.6": "#B45309",
    "User.7": "#D97706",
    "User.8": "#0284C7",
    "User.9": "#0EA5E9",
}

_DARK_LAYER_COLORS: dict[str, str] = {
    "F.Cu": "#B45309",
    "*.Cu": "#B45309",
    "B.Cu": "#3B82F6",
    "F.Fab": "#38F6FF",
    "B.Fab": "#7DD3FC",
    "User.1": "#FF5A79",
    "User.2": "#FF4D6D",
    "User.3": "#FDA4AF",
    "User.4": "#70FF86",
    "User.5": "#6EE7B7",
    "User.6": "#FFE45E",
    "User.7": "#FCD34D",
    "User.8": "#38F6FF",
    "User.9": "#7DD3FC",
}

_SVG_INNER_RE = re.compile(r"<svg\b[^>]*>(.*)</svg>", re.DOTALL)


def _render_layered_fp_svg(
    fp: KiCadFootprint,
    *,
    bg: str,
    fallback: str,
    layer_colors: dict[str, str],
) -> str:
    """Render copper pads underneath, then 3D HLR (F.Fab) & baked User.* vdoc layers on top (hiding silk)."""
    base_svg = fp.to_svg(
        layers=_COPPER_LAYERS,
        fill=fallback,
        stroke=fallback,
        black_and_white=False,
        options=KiCadSvgRenderOptions(
            background_color=bg,
            layer_colors=layer_colors,
        ),
    )
    overlay_svg = fp.to_svg(
        layers=_OVERLAY_LAYERS,
        fill=fallback,
        stroke=fallback,
        black_and_white=False,
        options=KiCadSvgRenderOptions(
            background_color=None,
            layer_colors=layer_colors,
        ),
    )
    m = _SVG_INNER_RE.search(overlay_svg)
    if not m:
        return base_svg
    overlay_inner = m.group(1).strip()
    return base_svg.replace("</svg>", f"\n{overlay_inner}\n</svg>", 1)


def _render_fp_pair(fp: KiCadFootprint, stem: str) -> None:
    paper = _render_layered_fp_svg(
        fp,
        bg="#F7FBFF",
        fallback="#0C2438",
        layer_colors=_PAPER_LAYER_COLORS,
    )
    (OUT_DIR / f"{stem}.svg").write_text(paper, encoding="utf-8")

    dark = _render_layered_fp_svg(
        fp,
        bg="#071322",
        fallback="#D8F4FF",
        layer_colors=_DARK_LAYER_COLORS,
    )
    (OUT_DIR / f"{stem}_dark.svg").write_text(dark, encoding="utf-8")


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    PRETTY_DIR.mkdir(parents=True, exist_ok=True)

    # 1. Extract standalone footprints with embedded 3D STEP payloads preserved so 3D HLR works
    records = extract_footprints(SOURCE_PCB, embed_models=True)
    write_pretty_library(records, PRETTY_DIR, overwrite=True)

    # Map board references (U1, D10, C1, R1) to their extracted .kicad_mod files
    pcb = KiCadPcb.from_file(SOURCE_PCB)
    fp_by_ref = {fp.get_property("Reference") or "": fp for fp in pcb.footprints}
    mod_by_stem = {p.stem: p for p in PRETTY_DIR.glob("*.kicad_mod")}

    vopts = VirtualLayerOptions(
        pin1=Pin1LayerOptions(style="dot"),
        diodes=DiodeLayerOptions(
            color_mode="shaded",
            overrides={"D10": DiodeOverride(diode_type="schottky")},
        ),
        capacitors=CapacitorLayerOptions(visibility_mode="all", color_mode="shaded"),
        resistors=ResistorLayerOptions(style="zigzag", color_mode="shaded"),
        assembly_outlines=AssemblyOutlineLayerOptions(detail="simple"),
    )

    reports: list[dict[str, object]] = []
    for ref in TARGET_REFS:
        board_fp = fp_by_ref.get(ref)
        if board_fp is None:
            continue
        fp_name = board_fp.library_link.split(":")[-1]
        mod_path = mod_by_stem.get(fp_name)
        if mod_path is None:
            continue

        fp = KiCadFootprint.from_file(mod_path)
        _render_fp_pair(fp, f"{ref}_{fp_name}_before")

        # 2. Check for User.* / F.Fab layer collisions before baking
        collisions = detect_footprint_layer_collisions(fp, VDOC_LAYERS)

        # 3. Bake 3D HLR outlines, Pin 1 dot, and component polarity glyphs into the footprint
        bake_report = bake_virtual_layers_to_footprint(
            fp,
            BakeFootprintVirtualLayersOptions(
                layers=VDOC_LAYERS,
                virtual_options=vopts,
                synthetic_designator=ref,
                force=bool(collisions),
            ),
        )
        fp.save(mod_path)
        _render_fp_pair(fp, f"{ref}_{fp_name}_after")

        total_written = sum(layer.items_written for layer in bake_report.layers)
        reports.append(
            {
                "reference": ref,
                "footprint": fp_name,
                "embedded_3d_models": len(fp.embedded_files),
                "collisions": len(collisions),
                "primitives_baked": total_written,
                "layers": [
                    {
                        "key": layer.virtual_key,
                        "kicad_layer": layer.kicad_layer,
                        "items_written": layer.items_written,
                    }
                    for layer in bake_report.layers
                    if layer.items_written > 0
                ],
            }
        )

    (OUT_DIR / "footprint_vdoc_report.json").write_text(
        json.dumps(reports, indent=2) + "\n",
        encoding="utf-8",
    )
    for rep in reports:
        print(
            f"Baked {rep['reference']} ({rep['footprint']}, {rep['embedded_3d_models']} embedded 3D): "
            f"{rep['primitives_baked']} native primitives ({rep['collisions']} collisions)"
        )


if __name__ == "__main__":
    main()
