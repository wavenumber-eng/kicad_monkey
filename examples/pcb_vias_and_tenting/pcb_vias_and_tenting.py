"""Multi-span via drill pairs (through, blind, buried), solder-mask tenting & split NC Drill export."""

from __future__ import annotations

import json
import re
from pathlib import Path

from kicad_monkey import KiCadPcb

HERE = Path(__file__).resolve().parent
INPUT_PCB = HERE.parent / "assets" / "projects" / "via_spans" / "via_spans_and_tenting.kicad_pcb"
OUT_DIR = HERE / "output"
DRILL_DIR = OUT_DIR / "drill"


def _add_canvas_bg(svg_text: str, color: str) -> str:
    match = re.search(r'viewBox="([^"]+)"', svg_text)
    if not match:
        return svg_text
    x, y, w, h = match.group(1).split()
    bg = f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{color}"/>'
    return svg_text.replace(">\n", f">\n{bg}\n", 1)


def _render_pair(
    fab,
    layers: tuple[str, ...],
    stem: str,
    *,
    paper_colours: dict[str, str],
    dark_colours: dict[str, str],
) -> None:
    paper = next(
        iter(
            fab.to_svg(
                layers=layers,
                scale=14.0,
                layer_colours=paper_colours,
            ).values()
        )
    ).text
    (OUT_DIR / f"{stem}.svg").write_text(_add_canvas_bg(paper, "#FFFFFF"), encoding="utf-8")

    dark = next(
        iter(
            fab.to_svg(
                layers=layers,
                scale=14.0,
                layer_colours=dark_colours,
            ).values()
        )
    ).text
    (OUT_DIR / f"{stem}_dark.svg").write_text(_add_canvas_bg(dark, "#11161D"), encoding="utf-8")


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    DRILL_DIR.mkdir(parents=True, exist_ok=True)

    # 1. Load the 4-layer through/blind/buried via-spans & tenting reference board
    pcb = KiCadPcb.from_file(INPUT_PCB)
    fab = pcb.fab(stem="via_spans_and_tenting")
    view = fab.view()

    # 2. Emit split Excellon NC Drill files (one per unique drill span pair)
    nc_drills = fab.to_nc_drill()
    nc_drills.write(DRILL_DIR, overwrite=True)

    # 3. Render Top Copper + Silkscreen + Drills (Paper + Dark)
    _render_pair(
        fab,
        ("PROFILE", "TOP", "TOPOVERLAY", "DRILLS"),
        "vias_top_copper",
        paper_colours={
            "PROFILE": "#F1F5F9",
            "TOP": "#C2410C",
            "TOPOVERLAY": "#0F172A",
            "DRILLS": "#FFFFFF",
        },
        dark_colours={
            "PROFILE": "#1E293B",
            "TOP": "#F97316",
            "TOPOVERLAY": "#F8FAFC",
            "DRILLS": "#11161D",
        },
    )

    # 4. Render Top Solder Mask Openings (highlights untented vias vs tented vias)
    _render_pair(
        fab,
        ("PROFILE", "TOP", "TOPSOLDER", "DRILLS"),
        "vias_top_mask_openings",
        paper_colours={
            "PROFILE": "#F8FAFC",
            "TOP": "#CBD5E1",
            "TOPSOLDER": "#059669",
            "DRILLS": "#FFFFFF",
        },
        dark_colours={
            "PROFILE": "#1E293B",
            "TOP": "#334155",
            "TOPSOLDER": "#34D399",
            "DRILLS": "#11161D",
        },
    )

    # 5. Render Bottom Solder Mask Openings (reveals asymmetric top/bottom tenting)
    _render_pair(
        fab,
        ("PROFILE", "BOTTOM", "BOTTOMSOLDER", "DRILLS"),
        "vias_bottom_mask_openings",
        paper_colours={
            "PROFILE": "#F8FAFC",
            "BOTTOM": "#CBD5E1",
            "BOTTOMSOLDER": "#0284C7",
            "DRILLS": "#FFFFFF",
        },
        dark_colours={
            "PROFILE": "#1E293B",
            "BOTTOM": "#334155",
            "BOTTOMSOLDER": "#38BDF8",
            "DRILLS": "#11161D",
        },
    )

    report = {
        "board": INPUT_PCB.name,
        "drill_pairs": [
            {"id": dp.id, "kind": dp.kind, "span": list(dp.span)}
            for dp in view.drill_pairs()
        ],
        "vias": [
            {
                "at_mm": [round(v.at_x, 3), round(v.at_y, 3)],
                "size_mm": v.size,
                "drill_mm": v.drill,
                "layers": list(v.layers),
                "tenting_front": v.tenting.front if v.tenting else None,
                "tenting_back": v.tenting.back if v.tenting else None,
                "net": pcb.resolve_net_name(v.net),
            }
            for v in pcb.vias
        ],
        "holes": [
            {
                "id": h.id,
                "drill_pair": h.drill_pair,
                "diameter_mm": round(h.drill.tool / 1_000_000.0, 3) if getattr(h, "drill", None) else None,
                "via_protection": getattr(h.via_protection, "type", None),
                "net": h.net,
            }
            for h in view.holes()
        ],
        "nc_drill_files": sorted(nc_drills.keys()),
    }
    (OUT_DIR / "vias_tenting_report.json").write_text(
        json.dumps(report, indent=2) + "\n",
        encoding="utf-8",
    )

    print(
        f"Inspected {len(pcb.vias)} vias across {len(view.drill_pairs())} drill span pairs "
        f"-> {len(nc_drills)} split NC Drill files + 6 Paper/Dark SVGs"
    )


if __name__ == "__main__":
    main()
