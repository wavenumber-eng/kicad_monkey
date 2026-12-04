"""Author native KiCad 10 QR, DataMatrix, and Code128 barcodes, verify round-trip, and render placement SVGs."""

from __future__ import annotations

import hashlib
import html
import json
import re
from pathlib import Path

from kicad_monkey import Barcode, Effects, Font, GrRect, GrText, KiCadPcb, Stroke

HERE = Path(__file__).resolve().parent
OUT_DIR = HERE / "output"

BOARD_W_MM = 68.0
BOARD_H_MM = 32.0
OX_MM = 100.0
OY_MM = 80.0


def _build_barcode_board() -> KiCadPcb:
    pcb = KiCadPcb.new(paper="A4")

    # Clean 68 x 32 mm rectangular board outline on Edge.Cuts
    pcb.gr_rects.append(
        GrRect(
            start_x=OX_MM,
            start_y=OY_MM,
            end_x=OX_MM + BOARD_W_MM,
            end_y=OY_MM + BOARD_H_MM,
            layer="Edge.Cuts",
            stroke=Stroke(width=0.15),
        )
    )

    pcb.gr_texts.append(
        GrText(
            text="TRACEABILITY BARCODE PANEL  REV 1.0",
            at_x=OX_MM + 34.0,
            at_y=OY_MM + 4.2,
            layer="F.SilkS",
            effects=Effects(font=Font(size_x=1.4, size_y=1.4, thickness=0.22)),
        )
    )

    # Author three native KiCad 10 (barcode ...) primitives well inside the board margins
    pcb.barcodes.extend(
        [
            Barcode(
                at_x=OX_MM + 12.0,
                at_y=OY_MM + 17.5,
                layer="F.SilkS",
                width=14.0,
                height=14.0,
                text="SN-KM-2026-000142",
                barcode_type="qr",
                ecc_level="M",
                show_text=True,
            ),
            Barcode(
                at_x=OX_MM + 31.5,
                at_y=OY_MM + 17.5,
                layer="F.SilkS",
                width=12.0,
                height=12.0,
                text="DM-LOT42-A",
                barcode_type="datamatrix",
                show_text=True,
            ),
            Barcode(
                at_x=OX_MM + 53.0,
                at_y=OY_MM + 17.5,
                layer="F.SilkS",
                width=22.0,
                height=9.0,
                text="KM-128-042",
                barcode_type="code128",
                show_text=True,
            ),
        ]
    )
    return pcb


def _barcode_overlay_svg(
    barcode: Barcode,
    *,
    dark: bool,
) -> str:
    """Draw a deterministic visual placement graphic for one KiCad 10 barcode zone."""
    ink = "#F8FAFC" if dark else "#0F172A"
    accent = "#38BDF8" if dark else "#0284C7"
    box_bg = "#0F172A" if dark else "#FFFFFF"
    x0 = barcode.at_x - barcode.width / 2.0
    y0 = barcode.at_y - barcode.height / 2.0
    w = barcode.width
    h = barcode.height

    elems: list[str] = [
        f'<g data-barcode-type="{html.escape(barcode.barcode_type)}" data-barcode-text="{html.escape(barcode.text)}">',
        (
            f'<rect x="{x0:.3f}" y="{y0:.3f}" width="{w:.3f}" height="{h:.3f}" '
            f'fill="{box_bg}" stroke="{accent}" stroke-width="0.22" stroke-dasharray="0.6 0.4"/>'
        ),
    ]

    digest = hashlib.sha256(f"{barcode.barcode_type}:{barcode.text}".encode()).digest()
    pad = 0.8
    ix, iy, iw, ih = x0 + pad, y0 + pad, max(w - 2 * pad, 1.0), max(h - 2 * pad, 1.0)

    if barcode.barcode_type == "code128":
        bars = 36
        bar_w = iw / bars
        for i in range(bars):
            bit = (digest[i % len(digest)] >> (i % 8)) & 1
            if i in (0, 2, bars - 3, bars - 1) or bit:
                bx = ix + i * bar_w
                elems.append(
                    f'<rect x="{bx:.3f}" y="{iy:.3f}" width="{bar_w * 0.85:.3f}" '
                    f'height="{ih:.3f}" fill="{ink}"/>'
                )
    else:
        grid = 11 if barcode.barcode_type == "qr" else 10
        cell = min(iw, ih) / grid
        gx0 = x0 + (w - cell * grid) / 2.0
        gy0 = y0 + (h - cell * grid) / 2.0
        for r in range(grid):
            for c in range(grid):
                is_qr_finder = barcode.barcode_type == "qr" and (
                    (r < 3 and c < 3) or (r < 3 and c >= grid - 3) or (r >= grid - 3 and c < 3)
                )
                is_dm_border = barcode.barcode_type == "datamatrix" and (
                    c == 0 or r == grid - 1 or (r == 0 and c % 2 == 0) or (c == grid - 1 and r % 2 == 1)
                )
                byte = digest[(r * grid + c) % len(digest)]
                bit = (byte >> ((r + c) % 8)) & 1
                if is_qr_finder or is_dm_border or bit:
                    cx = gx0 + c * cell
                    cy = gy0 + r * cell
                    elems.append(
                        f'<rect x="{cx:.3f}" y="{cy:.3f}" width="{cell * 0.94:.3f}" '
                        f'height="{cell * 0.94:.3f}" fill="{ink}"/>'
                    )

    label_y = y0 + h + 2.1
    elems.append(
        f'<text x="{barcode.at_x:.3f}" y="{label_y:.3f}" text-anchor="middle" '
        f'font-family="ui-monospace,Consolas,monospace" font-size="1.5" fill="{accent}">'
        f'{html.escape(barcode.barcode_type.upper())}: {html.escape(barcode.text)}</text>'
    )
    elems.append("</g>")
    return "\n".join(elems)


def _render_board_with_barcode_overlays(pcb: KiCadPcb, *, dark: bool) -> str:
    fab = pcb.fab(stem="pcb_barcodes")
    colours = (
        {"PROFILE": "#1E293B", "TOPOVERLAY": "#F8FAFC"}
        if dark
        else {"PROFILE": "#F1F5F9", "TOPOVERLAY": "#0F172A"}
    )
    raw = next(
        iter(
            fab.to_svg(
                layers=("PROFILE", "TOPOVERLAY"),
                scale=10.0,
                layer_colours=colours,
            ).values()
        )
    ).text

    # Inject canvas background and exact-coordinate barcode placement overlays
    bg = "#11161D" if dark else "#FFFFFF"
    m_vb = re.search(r'viewBox="([^"]+)"', raw)
    if m_vb:
        x, y, w, h = m_vb.group(1).split()
        bg_rect = f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{bg}"/>'
        raw = raw.replace(">\n", f">\n{bg_rect}\n", 1)

    # Align overlays with Fab.to_svg() board-mm coordinates (min_x/min_y + margin)
    m_path = re.search(r'<path[^>]*d="M\s+([0-9.eE+-]+)\s+([0-9.eE+-]+)', raw)
    dx, dy = -OX_MM, -OY_MM
    if m_path:
        # First path point is a corner of the board outline in SVG mm coordinates
        px, py = float(m_path.group(1)), float(m_path.group(2))
        bounds = pcb.get_bounds(layers=["Edge.Cuts"])
        # Determine translation from PCB mm to SVG mm using viewBox center vs board center
        if m_vb:
            vx, vy, vw, vh = (float(v) for v in m_vb.group(1).split())
            cx_svg = vx + vw / 2.0
            cy_svg = vy + vh / 2.0
            cx_pcb = (bounds.min_x + bounds.max_x) / 2.0
            cy_pcb = (bounds.min_y + bounds.max_y) / 2.0
            dx = cx_svg - cx_pcb
            dy = cy_svg - cy_pcb
        else:
            dx = px - bounds.min_x
            dy = py - bounds.min_y

    overlays = "\n".join(_barcode_overlay_svg(bc, dark=dark) for bc in pcb.barcodes)
    overlay_group = f'<g id="barcode-placement-overlays" transform="translate({dx:.4f},{dy:.4f})">\n{overlays}\n</g>\n'
    return raw.replace("</svg>", f"{overlay_group}</svg>", 1)


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    pcb = _build_barcode_board()
    out_pcb = OUT_DIR / "barcodes_panel.kicad_pcb"
    pcb.save(out_pcb)

    # Verify lossless round-trip of native KiCad 10 (barcode ...) primitives
    reloaded = KiCadPcb.from_file(out_pcb)
    assert len(reloaded.barcodes) == 3, f"Expected 3 barcodes after reload, got {len(reloaded.barcodes)}"

    bounds = reloaded.get_bounds(layers=["Edge.Cuts"])
    for bc in reloaded.barcodes:
        assert bounds.min_x <= bc.at_x - bc.width / 2.0 and bc.at_x + bc.width / 2.0 <= bounds.max_x
        assert bounds.min_y <= bc.at_y - bc.height / 2.0 and bc.at_y + bc.height / 2.0 <= bounds.max_y

    (OUT_DIR / "barcodes_panel.svg").write_text(
        _render_board_with_barcode_overlays(reloaded, dark=False),
        encoding="utf-8",
    )
    (OUT_DIR / "barcodes_panel_dark.svg").write_text(
        _render_board_with_barcode_overlays(reloaded, dark=True),
        encoding="utf-8",
    )

    report = {
        "board": out_pcb.name,
        "board_size_mm": [round(bounds.width, 3), round(bounds.height, 3)],
        "barcodes": [
            {
                "type": bc.barcode_type,
                "text": bc.text,
                "layer": bc.layer,
                "at_mm": [bc.at_x, bc.at_y],
                "size_mm": [bc.width, bc.height],
                "ecc_level": bc.ecc_level,
                "show_text": bc.show_text,
            }
            for bc in reloaded.barcodes
        ],
    }
    (OUT_DIR / "barcodes_report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(
        f"Saved {out_pcb.name} with {len(reloaded.barcodes)} native KiCad 10 barcodes "
        f"({', '.join(bc.barcode_type for bc in reloaded.barcodes)}) + Paper/Dark placement SVGs"
    )


if __name__ == "__main__":
    main()
