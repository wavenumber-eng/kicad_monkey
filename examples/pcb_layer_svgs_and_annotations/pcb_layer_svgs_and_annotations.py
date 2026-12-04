"""Query KiCadFabView, emit per-layer SVGs, and render annotated top & mirrored bottom views."""

from __future__ import annotations

import json
import re
from pathlib import Path

from kicad_monkey import KiCadPcb
from kicad_monkey.fab import KiCadFabView

HERE = Path(__file__).resolve().parent
INPUT_PCB = HERE.parent / "assets" / "projects" / "impedance_4layer" / "impedance_4layer.kicad_pcb"
OUT_DIR = HERE / "output"
LAYERS_DIR = OUT_DIR / "layers"


def _add_canvas_bg(svg_text: str, color: str) -> str:
    match = re.search(r'viewBox="([^"]+)"', svg_text)
    if not match:
        return svg_text
    x, y, w, h = match.group(1).split()
    bg = f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{color}"/>'
    return svg_text.replace(">\n", f">\n{bg}\n", 1)


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    LAYERS_DIR.mkdir(parents=True, exist_ok=True)

    pcb = KiCadPcb.from_file(INPUT_PCB)
    fab = pcb.fab(stem="impedance_4layer")
    view = fab.view()

    # 1. Serialize & reload KiCadFabView JSON round-trip (portable fabrication IR)
    fabview_bytes = view.to_json()
    reloaded_view = KiCadFabView.from_json(fabview_bytes)
    assert len(reloaded_view.layers()) == len(view.layers())
    assert len(reloaded_view.holes()) == len(view.holes())

    summary = {
        "layers": [{"key": layer.key, "role": layer.role} for layer in view.layers()],
        "component_count": len(view.components()),
        "net_count": len(view.nets()),
        "hole_count": len(view.holes()),
        "fabview_json_bytes": len(fabview_bytes),
    }
    (OUT_DIR / "fabview_summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    # 2. Emit per-layer SVGs for populated copper, silkscreen, mask, and profile layers
    populated_layers = ("PROFILE", "TOP", "TOPOVERLAY", "TOPSOLDER", "BOTTOM", "BOTTOMSOLDER")
    layer_svgs = fab.to_layer_svgs(layers=populated_layers, scale=8.0)
    layer_svgs.write(LAYERS_DIR, overwrite=True)

    # 3. Render annotated TOP view (pad labels + origin marker) in Paper + Dark themes
    top_layers = ("PROFILE", "TOP", "TOPOVERLAY", "DRILLS")
    annotations = ({"kind": "pad_labels"}, {"kind": "origin_marker"})

    top_paper = next(
        iter(
            fab.to_svg(
                layers=top_layers,
                scale=8.0,
                annotations=annotations,
                layer_colours={
                    "PROFILE": "#F1F5F9",
                    "TOP": "#C2410C",
                    "TOPOVERLAY": "#0F172A",
                    "DRILLS": "#FFFFFF",
                },
            ).values()
        )
    ).text
    (OUT_DIR / "board_top_annotated.svg").write_text(_add_canvas_bg(top_paper, "#FFFFFF"), encoding="utf-8")

    top_dark = next(
        iter(
            fab.to_svg(
                layers=top_layers,
                scale=8.0,
                annotations=annotations,
                layer_colours={
                    "PROFILE": "#1E293B",
                    "TOP": "#F97316",
                    "TOPOVERLAY": "#E2E8F0",
                    "DRILLS": "#11161D",
                },
            ).values()
        )
    ).text
    top_dark = re.sub(
        r'(<g data-annotation="pad_labels"[^>]*fill=")[^"]+(")',
        r"\1#F8FAFC\2",
        top_dark,
    )
    (OUT_DIR / "board_top_annotated_dark.svg").write_text(_add_canvas_bg(top_dark, "#11161D"), encoding="utf-8")

    # 4. Render mirrored BOTTOM inspection view in Paper + Dark themes
    bot_layers = ("PROFILE", "BOTTOM", "BOTTOMSOLDER", "DRILLS")
    bot_paper = next(
        iter(
            fab.to_svg(
                layers=bot_layers,
                scale=8.0,
                mirror=True,
                annotations=({"kind": "origin_marker"},),
                layer_colours={
                    "PROFILE": "#F1F5F9",
                    "BOTTOM": "#1D4ED8",
                    "BOTTOMSOLDER": "#059669",
                    "DRILLS": "#FFFFFF",
                },
            ).values()
        )
    ).text
    (OUT_DIR / "board_bottom_mirrored.svg").write_text(_add_canvas_bg(bot_paper, "#FFFFFF"), encoding="utf-8")

    bot_dark = next(
        iter(
            fab.to_svg(
                layers=bot_layers,
                scale=8.0,
                mirror=True,
                annotations=({"kind": "origin_marker"},),
                layer_colours={
                    "PROFILE": "#1E293B",
                    "BOTTOM": "#38BDF8",
                    "BOTTOMSOLDER": "#34D399",
                    "DRILLS": "#11161D",
                },
            ).values()
        )
    ).text
    (OUT_DIR / "board_bottom_mirrored_dark.svg").write_text(_add_canvas_bg(bot_dark, "#11161D"), encoding="utf-8")

    print(
        f"Queried KiCadFabView: {len(view.layers())} layers, {len(view.components())} components, "
        f"{len(view.holes())} holes, {len(layer_svgs)} per-layer SVGs + annotated top/bottom views"
    )


if __name__ == "__main__":
    main()
