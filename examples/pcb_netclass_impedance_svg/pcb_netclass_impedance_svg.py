"""Signature Showcase: net-class & controlled-impedance review SVGs (Paper + Dark) and HTML pages."""

from __future__ import annotations

import html
import json
import math
import re
from dataclasses import dataclass
from pathlib import Path

from kicad_monkey import KiCadPcb, KiCadProject

HERE = Path(__file__).resolve().parent
PROJECT_DIR = HERE.parent / "assets" / "projects" / "impedance_4layer"
PROJECT_FILE = PROJECT_DIR / "impedance_4layer.kicad_pro"
PCB_FILE = PROJECT_DIR / "impedance_4layer.kicad_pcb"

OUT_DIR = HERE / "output"
OUT_SVG_DIR = OUT_DIR / "svgs"
OUT_HTML_DIR = OUT_DIR / "html"
OUT_MANIFEST = OUT_DIR / "impedance_review_manifest.json"

SCALE_FACTOR = 10.0
MIN_ROUTED_MM = 0.25

_ATTR_RE = re.compile(r'([A-Za-z0-9_:-]+)="([^"]*)"')
_LAND_KINDS = frozenset({"pad_land", "via_land"})
_LAYER_ORDER = ("F.Cu", "In1.Cu", "In2.Cu", "B.Cu")
_KICAD_TO_FAB_LAYER = {"F.Cu": "TOP", "In1.Cu": "MID1", "In2.Cu": "MID2", "B.Cu": "BOTTOM"}

# Distinct per-class highlight accents (Paper / Dark)
_CLASS_ACCENTS: dict[str, tuple[str, str]] = {
    "RF_50OHM": ("#DC2626", "#FB7185"),
    "USB_90OHM_DIFF": ("#0284C7", "#38BDF8"),
    "ETH_100OHM_DIFF": ("#059669", "#34D399"),
    "PWR_3V3": ("#D97706", "#FBBF24"),
}


@dataclass(frozen=True)
class ImpedanceClassView:
    name: str
    track_width_mm: float | None
    diff_pair_width_mm: float | None
    diff_pair_gap_mm: float | None
    nets: tuple[str, ...]
    layers: tuple[str, ...]


def _svg_attr(line: str, name: str) -> str | None:
    for k, v in _ATTR_RE.findall(line):
        if k == name:
            return v
    return None


def _recolor_attrs(line: str, color: str) -> str:
    def _sub(match: re.Match[str]) -> str:
        attr, val = match.group(1), match.group(2)
        if attr in ("stroke", "fill") and val.lower() not in ("none", "transparent"):
            return f'{attr}="{color}"'
        return match.group(0)

    return _ATTR_RE.sub(_sub, line)


def _add_canvas_bg(svg_text: str, color: str) -> str:
    match = re.search(r'viewBox="([^"]+)"', svg_text)
    if not match:
        return svg_text
    x, y, w, h = match.group(1).split()
    bg = f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{color}"/>'
    return svg_text.replace(">\n", f">\n{bg}\n", 1)


def _routed_layers_for_nets(pcb: KiCadPcb, target_nets: set[str]) -> tuple[str, ...]:
    found: set[str] = set()
    for seg in pcb.segments:
        if pcb.resolve_net_name(seg.net) in target_nets:
            if math.hypot(seg.end_x - seg.start_x, seg.end_y - seg.start_y) >= MIN_ROUTED_MM:
                found.add(seg.layer)
    for arc in pcb.arcs:
        if pcb.resolve_net_name(arc.net) in target_nets:
            if math.hypot(arc.end_x - arc.start_x, arc.end_y - arc.start_y) >= MIN_ROUTED_MM:
                found.add(arc.layer)
    return tuple(layer for layer in _LAYER_ORDER if layer in found)


def _style_netclass_svg(
    raw_svg: str,
    class_nets: set[str],
    *,
    highlight: str,
    dark: bool,
) -> str:
    bg = "#11161D" if dark else "#FFFFFF"
    muted = "#334155" if dark else "#CBD5E1"
    land = "#E2E8F0" if dark else "#0F172A"

    out_lines: list[str] = []
    in_conductor = False
    conductor_open = ""
    muted_bucket: list[str] = []
    highlight_bucket: list[str] = []
    land_bucket: list[str] = []

    for line in raw_svg.splitlines():
        if not in_conductor:
            if line.startswith("<g ") and _svg_attr(line, "data-role") == "conductor":
                in_conductor = True
                conductor_open = line
                muted_bucket, highlight_bucket, land_bucket = [], [], []
            else:
                out_lines.append(line)
            continue

        if line.strip() == "</g>":
            out_lines.append(conductor_open)
            # Draw muted non-class copper -> vivid active impedance routes -> crisp pads/vias
            out_lines.extend(muted_bucket)
            out_lines.extend(highlight_bucket)
            out_lines.extend(land_bucket)
            out_lines.append(line)
            in_conductor = False
            continue

        kind = _svg_attr(line, "data-kind") or ""
        net = _svg_attr(line, "data-net") or ""
        if kind == "route" and net in class_nets:
            highlight_bucket.append(_recolor_attrs(line, highlight))
        elif kind in _LAND_KINDS:
            land_bucket.append(_recolor_attrs(line, land))
        else:
            muted_bucket.append(_recolor_attrs(line, muted))

    return _add_canvas_bg("\n".join(out_lines), bg)


def _render_html_review(cls_view: ImpedanceClassView, layer_svgs: list[tuple[str, str, str]]) -> str:
    cards: list[str] = []
    for layer_name, paper_svg, dark_svg in layer_svgs:
        cards.append(
            f'<section class="card"><h2>{html.escape(layer_name)}</h2>'
            f'<div class="pair"><div><h3>Paper</h3>{paper_svg}</div>'
            f'<div><h3>Dark</h3>{dark_svg}</div></div></section>'
        )
    spec = f"Width: {cls_view.track_width_mm} mm"
    if cls_view.diff_pair_width_mm and cls_view.diff_pair_gap_mm:
        spec += f" · Diff Pair: {cls_view.diff_pair_width_mm} mm / {cls_view.diff_pair_gap_mm} mm gap"
    return (
        "<!doctype html><html lang='en'><head><meta charset='utf-8'>"
        f"<title>{html.escape(cls_view.name)} — Impedance Review</title>"
        "<style>body{font-family:system-ui,sans-serif;margin:24px;background:#0b0f14;color:#e2e8f0}"
        ".card{background:#11161d;border:1px solid #243041;border-radius:10px;padding:16px;margin:16px 0}"
        ".pair{display:grid;grid-template-columns:1fr 1fr;gap:16px}"
        "svg{width:100%;height:auto;border-radius:6px;border:1px solid #243041}</style></head><body>"
        f"<h1>{html.escape(cls_view.name)}</h1>"
        f"<p>{html.escape(spec)} · Nets: <code>{html.escape(', '.join(cls_view.nets))}</code></p>"
        + "\n".join(cards)
        + "</body></html>\n"
    )


def main() -> None:
    OUT_SVG_DIR.mkdir(parents=True, exist_ok=True)
    OUT_HTML_DIR.mkdir(parents=True, exist_ok=True)

    project = KiCadProject.from_file(PROJECT_FILE)
    pcb = KiCadPcb.from_file(PCB_FILE)
    fab = pcb.fab(stem="impedance_4layer")

    assert project.net_settings is not None, "Expected net_settings in impedance_4layer.kicad_pro"

    # Build net-class membership map from .kicad_pro net_settings.netclass_assignments
    members_by_class: dict[str, list[str]] = {}
    for net_name, class_names in project.net_settings.netclass_assignments.items():
        for cname in class_names:
            members_by_class.setdefault(cname, []).append(net_name)

    class_views: list[ImpedanceClassView] = []
    for nc in project.net_settings.classes:
        nets = tuple(sorted(members_by_class.get(nc.name, ())))
        if not nets:
            continue
        layers = _routed_layers_for_nets(pcb, set(nets))
        if layers:
            class_views.append(
                ImpedanceClassView(
                    name=nc.name,
                    track_width_mm=nc.track_width,
                    diff_pair_width_mm=nc.diff_pair_width,
                    diff_pair_gap_mm=nc.diff_pair_gap,
                    nets=nets,
                    layers=layers,
                )
            )

    manifest_entries: list[dict[str, object]] = []
    svg_count = 0

    for cv in class_views:
        paper_accent, dark_accent = _CLASS_ACCENTS.get(cv.name, ("#DC2626", "#38BDF8"))
        layer_bundle: list[tuple[str, str, str]] = []
        class_svgs: list[dict[str, str]] = []

        for layer_name in cv.layers:
            fab_key = _KICAD_TO_FAB_LAYER[layer_name]
            safe_layer = layer_name.replace(".", "_")
            base_name = f"{cv.name}_{safe_layer}"

            raw_paper = next(
                iter(
                    fab.to_svg(
                        layers=("PROFILE", fab_key, "DRILLS"),
                        metadata=True,
                        scale=SCALE_FACTOR,
                        layer_colours={"PROFILE": "#F8FAFC", fab_key: "#CBD5E1", "DRILLS": "#FFFFFF"},
                    ).values()
                )
            ).text
            paper_svg = _style_netclass_svg(raw_paper, set(cv.nets), highlight=paper_accent, dark=False)

            raw_dark = next(
                iter(
                    fab.to_svg(
                        layers=("PROFILE", fab_key, "DRILLS"),
                        metadata=True,
                        scale=SCALE_FACTOR,
                        layer_colours={"PROFILE": "#1E293B", fab_key: "#334155", "DRILLS": "#11161D"},
                    ).values()
                )
            ).text
            dark_svg = _style_netclass_svg(raw_dark, set(cv.nets), highlight=dark_accent, dark=True)

            paper_path = OUT_SVG_DIR / f"{base_name}.svg"
            dark_path = OUT_SVG_DIR / f"{base_name}_dark.svg"
            paper_path.write_text(paper_svg, encoding="utf-8")
            dark_path.write_text(dark_svg, encoding="utf-8")
            svg_count += 2

            layer_bundle.append((layer_name, paper_svg, dark_svg))
            class_svgs.append(
                {
                    "layer": layer_name,
                    "paper_svg": f"svgs/{paper_path.name}",
                    "dark_svg": f"svgs/{dark_path.name}",
                }
            )

        html_path = OUT_HTML_DIR / f"{cv.name.lower()}.html"
        html_path.write_text(_render_html_review(cv, layer_bundle), encoding="utf-8")
        manifest_entries.append(
            {
                "net_class": cv.name,
                "nets": list(cv.nets),
                "track_width_mm": cv.track_width_mm,
                "diff_pair_width_mm": cv.diff_pair_width_mm,
                "diff_pair_gap_mm": cv.diff_pair_gap_mm,
                "routed_layers": list(cv.layers),
                "svgs": class_svgs,
                "html": f"html/{html_path.name}",
            }
        )

    OUT_MANIFEST.write_text(
        json.dumps({"project": project.name, "classes": manifest_entries}, indent=2) + "\n",
        encoding="utf-8",
    )
    print(
        f"Rendered {svg_count} impedance review SVGs (Paper + Dark) and "
        f"{len(manifest_entries)} HTML review pages across {[c.name for c in class_views]}"
    )


if __name__ == "__main__":
    main()
