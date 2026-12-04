"""Signature Showcase: controlled-impedance & diff-pair review SVGs on ThunderScope Rev 5.3."""

from __future__ import annotations

import html
import json
import math
import re
from dataclasses import dataclass
from fnmatch import fnmatchcase
from pathlib import Path

from kicad_monkey import KiCadPcb, KiCadProject

HERE = Path(__file__).resolve().parent
PROJECT_DIR = HERE.parent / "assets" / "projects" / "thunderscope_rev5_3"
PROJECT_FILE = PROJECT_DIR / "Thunderscope_Rev5.3.kicad_pro"
PCB_FILE = PROJECT_DIR / "Thunderscope_Rev5.3.kicad_pcb"
DRU_FILE = PROJECT_DIR / "Thunderscope_Rev5.3.kicad_dru"

OUT_DIR = HERE / "output"
OUT_SVG_DIR = OUT_DIR / "svgs"
OUT_HTML_DIR = OUT_DIR / "html"
OUT_MANIFEST = OUT_DIR / "impedance_review_manifest.json"

SCALE_FACTOR = 4.0
MIN_ROUTED_MM = 0.5

_ATTR_RE = re.compile(r'([A-Za-z0-9_:-]+)="([^"]*)"')
_LAND_KINDS = frozenset({"pad_land", "via_land"})

# Curated high-speed classes and representative layers spanning outer microstrip & inner stripline
_FEATURED_VIEWS: tuple[tuple[str, tuple[str, ...], str, tuple[str, str]], ...] = (
    ("FE_50Z", ("F.Cu",), "50 Ω Analog Front-End Microstrip", ("#DC2626", "#FB7185")),
    ("FE_100Z_Diff", ("F.Cu",), "100 Ω Front-End Differential Pairs", ("#0284C7", "#38BDF8")),
    ("LVDS_ADC", ("F.Cu",), "100 Ω ADC LVDS Data Bus", ("#059669", "#34D399")),
    ("PCIe", ("In3.Cu", "B.Cu"), "85 Ω PCIe Gen3 Differential Pairs", ("#7C3AED", "#C084FC")),
)


@dataclass(frozen=True)
class DruConstraintSummary:
    layer_scope: str
    track_width_mm: float | None
    diff_pair_gap_mm: float | None


@dataclass(frozen=True)
class ImpedanceClassView:
    name: str
    description: str
    track_width_mm: float | None
    diff_pair_width_mm: float | None
    diff_pair_gap_mm: float | None
    dru_rules: tuple[DruConstraintSummary, ...]
    nets: tuple[str, ...]
    layers: tuple[str, ...]
    paper_accent: str
    dark_accent: str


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


def _parse_dru_netclass_rules(dru_path: Path) -> dict[str, list[DruConstraintSummary]]:
    """Extract outer/inner track_width & diff_pair_gap constraints from .kicad_dru."""
    if not dru_path.is_file():
        return {}
    text = dru_path.read_text(encoding="utf-8")
    by_class: dict[str, list[DruConstraintSummary]] = {}
    rule_blocks = re.split(r"(?m)^\(rule\s+", text)[1:]
    for block in rule_blocks:
        m_cls = re.search(r"hasNetclass\('([^']+)'\)", block)
        if not m_cls:
            continue
        cls_name = m_cls.group(1)
        m_scope = re.search(r"\(layer\s+(\w+)\)", block)
        scope = m_scope.group(1) if m_scope else "all"
        m_tw = re.search(r"\(constraint\s+track_width\b[^)]*\(opt\s+([0-9.]+)mm\)", block)
        m_gap = re.search(r"\(constraint\s+diff_pair_gap\b[^)]*\(opt\s+([0-9.]+)mm\)", block)
        if m_tw or m_gap:
            by_class.setdefault(cls_name, []).append(
                DruConstraintSummary(
                    layer_scope=scope,
                    track_width_mm=float(m_tw.group(1)) if m_tw else None,
                    diff_pair_gap_mm=float(m_gap.group(1)) if m_gap else None,
                )
            )
    return by_class


def _routed_layers_for_nets(
    pcb: KiCadPcb,
    target_nets: set[str],
    layer_order: tuple[str, ...],
) -> tuple[str, ...]:
    found: set[str] = set()
    for seg in pcb.segments:
        if (
            pcb.resolve_net_name(seg.net) in target_nets
            and math.hypot(seg.end_x - seg.start_x, seg.end_y - seg.start_y) >= MIN_ROUTED_MM
        ):
            found.add(seg.layer)
    for arc in pcb.arcs:
        if (
            pcb.resolve_net_name(arc.net) in target_nets
            and math.hypot(arc.end_x - arc.start_x, arc.end_y - arc.start_y) >= MIN_ROUTED_MM
        ):
            found.add(arc.layer)
    return tuple(layer for layer in layer_order if layer in found)


def _style_netclass_svg(
    raw_svg: str,
    class_nets: set[str],
    *,
    highlight: str,
    dark: bool,
) -> str:
    bg = "#11161D" if dark else "#FFFFFF"
    muted_copper = "#243040" if dark else "#E2E8F0"
    muted_land = "#334155" if dark else "#CBD5E1"

    out_lines: list[str] = []
    in_conductor = False
    conductor_open = ""
    muted_bucket: list[str] = []
    muted_land_bucket: list[str] = []
    highlight_route_bucket: list[str] = []
    highlight_land_bucket: list[str] = []

    for line in raw_svg.splitlines():
        if not in_conductor:
            if line.startswith("<g ") and _svg_attr(line, "data-role") == "conductor":
                in_conductor = True
                conductor_open = line
                muted_bucket = []
                muted_land_bucket = []
                highlight_route_bucket = []
                highlight_land_bucket = []
            else:
                out_lines.append(line)
            continue

        if line.strip() == "</g>":
            out_lines.append(conductor_open)
            # Draw muted non-class copper -> muted pads -> vivid class routes & lands on top
            out_lines.extend(muted_bucket)
            out_lines.extend(muted_land_bucket)
            out_lines.extend(highlight_route_bucket)
            out_lines.extend(highlight_land_bucket)
            out_lines.append(line)
            in_conductor = False
            continue

        kind = _svg_attr(line, "data-kind") or ""
        net = _svg_attr(line, "data-net") or ""
        if net in class_nets:
            if kind in _LAND_KINDS:
                highlight_land_bucket.append(_recolor_attrs(line, highlight))
            else:
                highlight_route_bucket.append(_recolor_attrs(line, highlight))
        elif kind in _LAND_KINDS:
            muted_land_bucket.append(_recolor_attrs(line, muted_land))
        else:
            muted_bucket.append(_recolor_attrs(line, muted_copper))

    return _add_canvas_bg("\n".join(out_lines), bg)


def _format_spec(cls_view: ImpedanceClassView) -> str:
    parts: list[str] = [cls_view.description]
    if cls_view.track_width_mm is not None:
        parts.append(f"Project width: {cls_view.track_width_mm:g} mm")
    if cls_view.diff_pair_width_mm is not None and cls_view.diff_pair_gap_mm is not None:
        parts.append(
            f"Diff pair: {cls_view.diff_pair_width_mm:g} mm / {cls_view.diff_pair_gap_mm:g} mm gap"
        )
    for rule in cls_view.dru_rules:
        pieces: list[str] = []
        if rule.track_width_mm is not None:
            pieces.append(f"W={rule.track_width_mm:g} mm")
        if rule.diff_pair_gap_mm is not None:
            pieces.append(f"S={rule.diff_pair_gap_mm:g} mm")
        if pieces:
            parts.append(f"DRU ({rule.layer_scope}): {', '.join(pieces)}")
    return " · ".join(parts)


def _render_html_review(
    cls_view: ImpedanceClassView,
    layer_svgs: list[tuple[str, str, str]],
) -> str:
    cards: list[str] = []
    for layer_name, paper_svg, dark_svg in layer_svgs:
        cards.append(
            f'<section class="card"><h2>{html.escape(layer_name)}</h2>'
            f'<div class="pair"><div><h3>Paper</h3>{paper_svg}</div>'
            f'<div><h3>Dark</h3>{dark_svg}</div></div></section>'
        )
    spec = _format_spec(cls_view)
    nets_preview = ", ".join(cls_view.nets[:12])
    if len(cls_view.nets) > 12:
        nets_preview += f", … (+{len(cls_view.nets) - 12} more)"
    return (
        "<!doctype html><html lang='en'><head><meta charset='utf-8'>"
        f"<title>{html.escape(cls_view.name)} — Impedance Review</title>"
        "<style>body{font-family:system-ui,sans-serif;margin:24px;background:#0b0f14;color:#e2e8f0}"
        ".card{background:#11161d;border:1px solid #243041;border-radius:10px;padding:16px;margin:16px 0}"
        ".pair{display:grid;grid-template-columns:1fr 1fr;gap:16px}"
        "svg{width:100%;height:auto;border-radius:6px;border:1px solid #243041}</style></head><body>"
        f"<h1>{html.escape(cls_view.name)}</h1>"
        f"<p>{html.escape(spec)}</p>"
        f"<p><strong>{len(cls_view.nets)} nets:</strong> <code>{html.escape(nets_preview)}</code></p>"
        + "\n".join(cards)
        + "</body></html>\n"
    )


def main() -> None:
    OUT_SVG_DIR.mkdir(parents=True, exist_ok=True)
    OUT_HTML_DIR.mkdir(parents=True, exist_ok=True)

    project = KiCadProject.from_file(PROJECT_FILE)
    pcb = KiCadPcb.from_file(PCB_FILE)
    fab = pcb.fab(stem="thunderscope_rev5_3")
    view = fab.view()

    assert project.net_settings is not None, "Expected net_settings in Thunderscope_Rev5.3.kicad_pro"

    # Build dynamic KiCad copper layer -> FabView layer key mapping for any N-layer board
    copper_layers = [layer for layer in view.layers() if layer.role == "conductor"]
    kicad_to_fab = {layer.name: layer.key for layer in copper_layers}
    layer_order = tuple(layer.name for layer in copper_layers)

    # Resolve net-class membership from BOTH explicit assignments and wildcard patterns
    all_board_nets = [net.name for net in pcb.nets if net.name]
    members_by_class: dict[str, set[str]] = {}
    for net_name, class_names in project.net_settings.netclass_assignments.items():
        for cname in class_names:
            members_by_class.setdefault(cname, set()).add(net_name)
    for pat in project.net_settings.netclass_patterns:
        for net_name in all_board_nets:
            if fnmatchcase(net_name, pat.pattern):
                members_by_class.setdefault(pat.netclass_name, set()).add(net_name)

    classes_by_name = {nc.name: nc for nc in project.net_settings.classes}
    dru_rules_by_class = _parse_dru_netclass_rules(DRU_FILE)

    class_views: list[ImpedanceClassView] = []
    for cls_name, preferred_layers, desc, (paper_accent, dark_accent) in _FEATURED_VIEWS:
        nc = classes_by_name.get(cls_name)
        nets = tuple(sorted(members_by_class.get(cls_name, ())))
        if nc is None or not nets:
            continue
        routed = _routed_layers_for_nets(pcb, set(nets), layer_order)
        selected = tuple(layer for layer in preferred_layers if layer in routed) or routed
        if not selected:
            continue
        class_views.append(
            ImpedanceClassView(
                name=cls_name,
                description=desc,
                track_width_mm=nc.track_width,
                diff_pair_width_mm=nc.diff_pair_width,
                diff_pair_gap_mm=nc.diff_pair_gap,
                dru_rules=tuple(dru_rules_by_class.get(cls_name, ())),
                nets=nets,
                layers=selected,
                paper_accent=paper_accent,
                dark_accent=dark_accent,
            )
        )

    # Cache one base metadata-enriched Fab.to_svg() render per (fab_layer, theme)
    base_svg_cache: dict[tuple[str, bool], str] = {}

    def _base_svg(fab_key: str, *, dark: bool) -> str:
        cache_key = (fab_key, dark)
        if cache_key not in base_svg_cache:
            colours = (
                {"PROFILE": "#1A2332", fab_key: "#243040", "DRILLS": "#11161D"}
                if dark
                else {"PROFILE": "#F8FAFC", fab_key: "#E2E8F0", "DRILLS": "#FFFFFF"}
            )
            base_svg_cache[cache_key] = next(
                iter(
                    fab.to_svg(
                        layers=("PROFILE", fab_key, "DRILLS"),
                        metadata=True,
                        scale=SCALE_FACTOR,
                        layer_colours=colours,
                    ).values()
                )
            ).text
        return base_svg_cache[cache_key]

    manifest_entries: list[dict[str, object]] = []
    svg_count = 0

    for cv in class_views:
        layer_bundle: list[tuple[str, str, str]] = []
        class_svgs: list[dict[str, str]] = []
        net_set = set(cv.nets)

        for layer_name in cv.layers:
            fab_key = kicad_to_fab[layer_name]
            safe_layer = layer_name.replace(".", "_")
            base_name = f"{cv.name}_{safe_layer}"

            paper_svg = _style_netclass_svg(
                _base_svg(fab_key, dark=False),
                net_set,
                highlight=cv.paper_accent,
                dark=False,
            )
            dark_svg = _style_netclass_svg(
                _base_svg(fab_key, dark=True),
                net_set,
                highlight=cv.dark_accent,
                dark=True,
            )

            paper_path = OUT_SVG_DIR / f"{base_name}.svg"
            dark_path = OUT_SVG_DIR / f"{base_name}_dark.svg"
            paper_path.write_text(paper_svg, encoding="utf-8")
            dark_path.write_text(dark_svg, encoding="utf-8")
            svg_count += 2

            layer_bundle.append((layer_name, paper_svg, dark_svg))
            class_svgs.append(
                {
                    "layer": layer_name,
                    "fab_layer": fab_key,
                    "paper_svg": f"svgs/{paper_path.name}",
                    "dark_svg": f"svgs/{dark_path.name}",
                }
            )

        html_path = OUT_HTML_DIR / f"{cv.name.lower()}.html"
        html_path.write_text(_render_html_review(cv, layer_bundle), encoding="utf-8")
        manifest_entries.append(
            {
                "net_class": cv.name,
                "description": cv.description,
                "net_count": len(cv.nets),
                "nets": list(cv.nets),
                "track_width_mm": cv.track_width_mm,
                "diff_pair_width_mm": cv.diff_pair_width_mm,
                "diff_pair_gap_mm": cv.diff_pair_gap_mm,
                "dru_rules": [
                    {
                        "layer_scope": r.layer_scope,
                        "track_width_mm": r.track_width_mm,
                        "diff_pair_gap_mm": r.diff_pair_gap_mm,
                    }
                    for r in cv.dru_rules
                ],
                "routed_layers": list(cv.layers),
                "svgs": class_svgs,
                "html": f"html/{html_path.name}",
            }
        )

    OUT_MANIFEST.write_text(
        json.dumps(
            {
                "project": PROJECT_FILE.stem,
                "copper_layers": list(layer_order),
                "classes": manifest_entries,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    print(
        f"Rendered {svg_count} impedance review SVGs (Paper + Dark, {len(base_svg_cache)} cached base renders) "
        f"and {len(manifest_entries)} HTML review pages across {[c.name for c in class_views]}"
    )


if __name__ == "__main__":
    main()
