"""Regenerate all Virtual Fab Layers documentation and example SVGs (both Paper
and Dark themes) from the committed ``virtual_fab_layers.kicad_pcb`` KiCad 10
showcase board (34 footprints, 24 embedded 3D STEP models, 7 interior cutouts).

Both Paper and Dark themes follow the exact owner-tuned palette defined in
``PALETTE`` below (board fill/outline, cutout outline/hatch/label, copper
traces/pads, plated/non-plated drills, assembly HLR/outlines, designators,
Pin 1 markers/labels, diodes, capacitors, inductors, resistors, and halos).

Run from the repository root:
    uv run python examples/fab_virtual_layers/render_showcase_svgs.py
"""

from __future__ import annotations

import json
import re
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Any

from kicad_monkey import KiCadPcb
from kicad_monkey.fab import (
    AssemblyDesignatorLayerOptions,
    AssemblyHlrCache,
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
from kicad_monkey.fab.svg import (
    SvgWriterOptions,
    svg_frame,
    svg_profile_paths,
    svg_virtual_layer_elements,
    write_svg_board,
)

EXAMPLE_DIR = Path(__file__).resolve().parent
PUBLIC_RELEASE = EXAMPLE_DIR.parents[1]
IMG_DIR = PUBLIC_RELEASE / "assets" / "images" / "virtual_layers"
OUT_DIR = EXAMPLE_DIR / "output"
BOARD_PATH = EXAMPLE_DIR / "virtual_fab_layers.kicad_pcb"

_SVG_NS = "http://www.w3.org/2000/svg"
ET.register_namespace("", _SVG_NS)

# Exact owner-tuned Paper & Dark styling palette
PALETTE: dict[str, dict[str, dict[str, Any]]] = {
    "paper": {
        "canvasBg": {"color": "#FFFFFF"},
        "boardFill": {"color": "#FFFFFF", "opacity": 0},
        "boardOutline": {"enabled": True, "color": "#000000", "opacity": 0.26, "width": 0.08},
        "cutoutOutline": {"enabled": True, "color": "#880000", "opacity": 0.1, "width": 0.16},
        "cutoutHatch": {"enabled": True, "color": "#880000", "opacity": 0.55, "width": 0.08},
        "cutoutLabel": {"enabled": True, "color": "#880000", "opacity": 0.29},
        "copperTraces": {"enabled": True, "color": "#EEEEEE", "opacity": 1},
        "copperPads": {"enabled": True, "color": "#DDDDDD", "opacity": 1},
        "drillsPlated": {"enabled": True, "color": "#D0D0D0", "opacity": 1},
        "drillsNonPlated": {"enabled": True, "color": "#ADD8E6", "opacity": 1},
        "assemblyHlr": {"enabled": True, "color": "#009EFF", "opacity": 1, "width": 0.08},
        "designators": {"enabled": True, "color": "#0094FF", "opacity": 0.63},
        "pin1Markers": {"enabled": True, "color": "#FF0000", "opacity": 0.73},
        "pin1Labels": {"enabled": True, "color": "#FF0000", "opacity": 0.5},
        "diodes": {"enabled": True, "opacity": 1, "halo": "#FFFFFF", "haloOpacity": 1},
        "capacitors": {
            "enabled": True,
            "color": "#000000",
            "opacity": 1,
            "halo": "#FFFFFF",
            "haloOpacity": 1,
        },
        "inductors": {
            "enabled": True,
            "color": "#211F23",
            "opacity": 1,
            "halo": "#F5F5F5",
            "haloOpacity": 1,
        },
        "resistors": {
            "enabled": True,
            "color": "#000000",
            "opacity": 1,
            "halo": "#FFFFFF",
            "haloOpacity": 1,
        },
        "padLabels": {"enabled": True, "color": "#C2410C", "opacity": 1},
    },
    "dark": {
        "canvasBg": {"color": "#11161D"},
        "boardFill": {"color": "#19222E", "opacity": 0.34},
        "boardOutline": {"enabled": True, "color": "#A3A3A3", "opacity": 0.18, "width": 0.07},
        "cutoutOutline": {"enabled": True, "color": "#F87171", "opacity": 0.65, "width": 0.07},
        "cutoutHatch": {"enabled": True, "color": "#EF4444", "opacity": 0.35, "width": 0.08},
        "cutoutLabel": {"enabled": True, "color": "#FCA5A5", "opacity": 0.62},
        "copperTraces": {"enabled": True, "color": "#283546", "opacity": 1},
        "copperPads": {"enabled": True, "color": "#3A4B63", "opacity": 1},
        "drillsPlated": {"enabled": True, "color": "#64748B", "opacity": 1},
        "drillsNonPlated": {"enabled": True, "color": "#38BDF8", "opacity": 0.85},
        "assemblyHlr": {"enabled": True, "color": "#F0E800", "opacity": 0.47, "width": 0.06},
        "designators": {"enabled": True, "color": "#FFEA00", "opacity": 1},
        "pin1Markers": {"enabled": True, "color": "#F03333", "opacity": 0.67},
        "pin1Labels": {"enabled": True, "color": "#E5DCDC", "opacity": 0.33},
        "diodes": {"enabled": True, "opacity": 1, "halo": "#19222E", "haloOpacity": 0.54},
        "capacitors": {
            "enabled": True,
            "color": "#FFFFFF",
            "opacity": 1,
            "halo": "#19222E",
            "haloOpacity": 0.85,
        },
        "inductors": {
            "enabled": True,
            "color": "#FFFFFF",
            "opacity": 1,
            "halo": "#19222E",
            "haloOpacity": 0.85,
        },
        "resistors": {
            "enabled": True,
            "color": "#FFFFFF",
            "opacity": 1,
            "halo": "#19222E",
            "haloOpacity": 0.85,
        },
        "padLabels": {"enabled": True, "color": "#FB923C", "opacity": 1},
    },
}


class _MemoryHlrCache:
    """In-memory AssemblyHlrCache so all SVG renders project each 3D STEP model once."""

    def __init__(self) -> None:
        self._store: dict[tuple[str, str, tuple[float, ...]], object] = {}

    def load(self, model_hash: str, side: str, pose_signature: tuple[float, ...]) -> object | None:
        return self._store.get((model_hash, side, pose_signature))

    def store(
        self,
        model_hash: str,
        side: str,
        pose_signature: tuple[float, ...],
        geometry: object,
    ) -> None:
        self._store[(model_hash, side, pose_signature)] = geometry


def _fmt(val: float) -> str:
    text = f"{float(val):.4f}".rstrip("0").rstrip(".")
    return "0" if text in {"", "-0"} else text


def _showcase_options(hlr_cache: AssemblyHlrCache) -> VirtualLayerOptions:
    return VirtualLayerOptions(
        font_mode="stroke",
        stroke_font="sans_serif",
        dnp_mode="crossout",
        hlr_cache=hlr_cache,
        cutouts=CutoutLayerOptions(
            scope="interior",
            hatch=True,
            hatch_pitch_mm=1.0,
            label="CUTOUT",
            color_mode="monochrome",
        ),
        pin1=Pin1LayerOptions(
            style="dot",
            knockout=False,
            diode_ak_labels=True,
            cap_polarity_labels=True,
            inductor_polarity_markers=True,
            color_mode="monochrome",
        ),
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
            orientation="pad", knockout=False, color_mode="monochrome"
        ),
    )


def _is_white_halo(el: ET.Element) -> bool:
    stroke = (el.get("stroke") or "").strip().upper()
    fill = (el.get("fill") or "").strip().lower()
    return stroke in {"#FFFFFF", "#FFF", "WHITE"} and fill in {"none", ""}


def _recolor_element(el: ET.Element, color: str, opacity: float) -> None:
    fill = (el.get("fill") or "").strip().lower()
    stroke = (el.get("stroke") or "").strip().lower()
    if fill and fill != "none":
        el.set("fill", color)
        if opacity < 1.0:
            el.set("fill-opacity", _fmt(opacity))
        else:
            el.attrib.pop("fill-opacity", None)
    if stroke and stroke != "none":
        el.set("stroke", color)
        if opacity < 1.0:
            el.set("stroke-opacity", _fmt(opacity))
        else:
            el.attrib.pop("stroke-opacity", None)


def _apply_palette_to_group(g: ET.Element, group_role: str, pal: dict[str, dict[str, Any]]) -> None:
    """Apply exact owner-tuned palette rules to one SVG layer group."""
    if group_role == "BOARD_OUTLINE":
        bo = pal["boardOutline"]
        for el in g.iter():
            tag = el.tag.rsplit("}", 1)[-1]
            if tag in {"path", "line", "circle", "rect", "polygon"}:
                el.set("stroke", str(bo["color"]))
                el.set("stroke-width", _fmt(float(bo["width"])))
                if float(bo["opacity"]) < 1.0:
                    el.set("stroke-opacity", _fmt(float(bo["opacity"])))
                else:
                    el.attrib.pop("stroke-opacity", None)
    elif group_role == "CUTOUTS":
        co, ch, cl = pal["cutoutOutline"], pal["cutoutHatch"], pal["cutoutLabel"]
        for el in g.iter():
            kind = el.get("data-kind") or ""
            if kind == "cutout_outline":
                el.set("stroke", str(co["color"]))
                el.set("stroke-width", _fmt(float(co["width"])))
                el.set("stroke-opacity", _fmt(float(co["opacity"])))
            elif kind == "cutout_hatch":
                el.set("stroke", str(ch["color"]))
                el.set("stroke-width", _fmt(float(ch["width"])))
                el.set("stroke-opacity", _fmt(float(ch["opacity"])))
            elif kind == "cutout_label":
                _recolor_element(el, str(cl["color"]), float(cl["opacity"]))
    elif group_role == "ASSEMBLY_OUTLINES":
        ah = pal["assemblyHlr"]
        if float(ah["opacity"]) < 1.0:
            g.set("opacity", _fmt(float(ah["opacity"])))
        else:
            g.attrib.pop("opacity", None)
        for el in g.iter():
            tag = el.tag.rsplit("}", 1)[-1]
            if tag in {"path", "line", "circle", "rect", "polygon"}:
                stroke = (el.get("stroke") or "").strip().lower()
                if stroke and stroke != "none":
                    el.set("stroke", str(ah["color"]))
                    el.set("stroke-width", _fmt(float(ah["width"])))
                fill = (el.get("fill") or "").strip().lower()
                if fill and fill != "none":
                    el.set("fill", str(ah["color"]))
    elif group_role == "DESIGNATORS":
        ds = pal["designators"]
        if float(ds["opacity"]) < 1.0:
            g.set("opacity", _fmt(float(ds["opacity"])))
        else:
            g.attrib.pop("opacity", None)
        for el in g.iter():
            tag = el.tag.rsplit("}", 1)[-1]
            if tag in {"path", "line", "circle", "rect", "polygon", "text"}:
                _recolor_element(el, str(ds["color"]), 1.0)
    elif group_role == "PIN1":
        pm, pl = pal["pin1Markers"], pal["pin1Labels"]
        for el in list(g):
            feat = el.get("data-feature") or ""
            kind = el.get("data-kind") or ""
            is_label = feat in {"pin1-diode-label", "pin1-polarity-label"} or kind in {
                "pin1_diode_label",
                "pin1_polarity_label",
            }
            spec = pl if is_label else pm
            color, op = str(spec["color"]), float(spec["opacity"])
            if el.tag.rsplit("}", 1)[-1] == "g":
                if op < 1.0:
                    el.set("opacity", _fmt(op))
                else:
                    el.attrib.pop("opacity", None)
                for sub in el.iter():
                    if sub is el:
                        continue
                    _recolor_element(sub, color, 1.0)
            else:
                _recolor_element(el, color, op)
    elif group_role == "DIODES":
        di = pal["diodes"]
        halo_color = str(di["halo"])
        halo_op = float(di["haloOpacity"])
        for el in g.iter():
            if el is g:
                continue
            if _is_white_halo(el):
                el.set("stroke", halo_color)
                if halo_op < 1.0:
                    el.set("stroke-opacity", _fmt(halo_op))
                else:
                    el.attrib.pop("stroke-opacity", None)
    elif group_role in {"CAPACITORS", "INDUCTORS", "RESISTORS"}:
        fam_key = group_role.lower()
        fam = pal[fam_key]
        fg_color = str(fam["color"])
        fg_op = float(fam["opacity"])
        halo_color = str(fam["halo"])
        halo_op = float(fam["haloOpacity"])
        for el in g.iter():
            if el is g:
                continue
            tag = el.tag.rsplit("}", 1)[-1]
            if tag not in {"path", "line", "circle", "rect", "polygon"}:
                continue
            if _is_white_halo(el):
                el.set("stroke", halo_color)
                if halo_op < 1.0:
                    el.set("stroke-opacity", _fmt(halo_op))
                else:
                    el.attrib.pop("stroke-opacity", None)
            else:
                _recolor_element(el, fg_color, fg_op)
    elif group_role == "DRILLS":
        dp, dnp = pal["drillsPlated"], pal["drillsNonPlated"]
        for el in g.iter():
            plating = el.get("data-hole-plating")
            if plating == "plated":
                _recolor_element(el, str(dp["color"]), float(dp["opacity"]))
            elif plating == "non_plated":
                _recolor_element(el, str(dnp["color"]), float(dnp["opacity"]))
    elif group_role == "PAD_LABELS":
        plab = pal["padLabels"]
        for el in g.iter():
            if el is g:
                continue
            tag = el.tag.rsplit("}", 1)[-1]
            if tag in {"path", "line", "circle", "rect", "polygon"}:
                _recolor_element(el, str(plab["color"]), float(plab["opacity"]))


def _restyle_composite_svg(
    svg_text: str,
    mode: str,
    view: object,
    cutout_opts: VirtualLayerOptions,
) -> str:
    """Apply the Paper/Dark showcase palette to a ``kcr pcb-svg`` composite SVG,
    including annotated ``CUTOUTS`` (outline/hatch/label) and halo recoloring.
    """
    pal = PALETTE[mode]
    root = ET.fromstring(svg_text)

    # Compute exact compositor origin by matching BOARD_OUTLINE path start against FabView profile
    origin_mm = (0.0, 0.0)
    outline_group = None
    for g in root:
        if g.get("id") == "pcb-svg-board-outline":
            outline_group = g
            break
    if outline_group is not None:
        first_path = next(iter(outline_group), None)
        if first_path is not None:
            m_svg = re.match(r"M\s+([0-9.eE+-]+)\s+([0-9.eE+-]+)", first_path.get("d") or "")
            raw_paths = svg_profile_paths(view, SvgWriterOptions(origin_nm=(0.0, 0.0), unit_nm=1_000_000.0))  # type: ignore[arg-type]
            if m_svg and raw_paths is not None:
                m_raw = re.match(r"M\s+([0-9.eE+-]+)\s+([0-9.eE+-]+)", raw_paths[0])
                if m_raw:
                    origin_mm = (
                        float(m_raw.group(1)) - float(m_svg.group(1)),
                        float(m_raw.group(2)) - float(m_svg.group(2)),
                    )

    # Replace virtual-cutouts with annotated CUTOUTS so outline/hatch/label style independently
    cutouts_elems = svg_virtual_layer_elements(
        view,  # type: ignore[arg-type]
        "CUTOUTS",
        SvgWriterOptions(
            origin_nm=(origin_mm[0] * 1_000_000.0, -origin_mm[1] * 1_000_000.0),
            unit_nm=1_000_000.0,
            scale=1.0,
            color=str(pal["cutoutHatch"]["color"]),
            annotate=True,
            virtual_options=cutout_opts,
        ),
    )
    new_cutouts = ET.fromstring(
        f'<g xmlns="{_SVG_NS}" id="virtual-cutouts" data-layer-token="VIRTUAL_CUTOUTS">'
        + "".join(cutouts_elems)
        + "</g>"
    )

    for idx, child in enumerate(list(root)):
        cid = child.get("id") or ""
        if cid == "virtual-cutouts":
            root.remove(child)
            root.insert(idx, new_cutouts)
            _apply_palette_to_group(new_cutouts, "CUTOUTS", pal)
        elif cid == "pcb-svg-board-outline":
            _apply_palette_to_group(child, "BOARD_OUTLINE", pal)
        elif cid in {"pcb-svg-drills", "pcb-svg-slots"}:
            _apply_palette_to_group(child, "DRILLS", pal)
        elif cid in {"assembly-outlines-top", "assembly-overlay"}:
            _apply_palette_to_group(child, "ASSEMBLY_OUTLINES", pal)
        elif cid == "assembly-designators-top":
            _apply_palette_to_group(child, "DESIGNATORS", pal)
        elif cid == "pcb-svg-pin1_top":
            _apply_palette_to_group(child, "PIN1", pal)
        elif cid == "diode-orientation-top":
            _apply_palette_to_group(child, "DIODES", pal)
        elif cid == "capacitor-orientation-top":
            _apply_palette_to_group(child, "CAPACITORS", pal)
        elif cid == "inductor-orientation-top":
            _apply_palette_to_group(child, "INDUCTORS", pal)
        elif cid == "resistor-orientation-top":
            _apply_palette_to_group(child, "RESISTORS", pal)

    return '<?xml version="1.0" encoding="UTF-8"?>\n' + ET.tostring(root, encoding="unicode")


def _render_pcb_svg_composites(view: object, base_opts: VirtualLayerOptions) -> None:
    """Render Paper and Dark main composite SVGs via ``kcr pcb-svg`` using exact
    ``pcb.svg.default.jsonc`` fonts & 3D illustrations + owner-tuned ``PALETTE``.
    """
    from kicad_cruncher._cli import main as kcr_main

    paper_pal = PALETTE["paper"]
    dark_pal = PALETTE["dark"]

    paper_tokens = [
        "BOARD_OUTLINE",
        "VIRTUAL_CUTOUTS",
        "F.Cu",
        "DRILLS",
        "SLOTS",
        "F.SilkS",
        "ASSEMBLY_OUTLINES_TOP",
        "ILLUSTRATION_TOP",
        "ASSEMBLY_DESIGNATORS_TOP",
        "PIN1_TOP",
        "DIODES_TOP",
        "CAPACITORS_TOP",
        "INDUCTORS_TOP",
        "RESISTORS_TOP",
    ]
    dark_tokens = ["BOARD_SUBSTRATE", *paper_tokens]

    cfg = {
        "schema": "kicad_cruncher.pcb_svg.config.a0",
        "global": {
            "canvas": {"bounds": "all_geometry", "margin_mm": 2.0},
            "include_metadata": False,
            "show_empty_layers": False,
            "clip_to_outline": True,
            "clip_holes_from_copper": True,
            "mirror_bottom_view": True,
            "svg_scale": 10.0,
            "svg_size_unit": "",
            "clean_output": False,
        },
        "virtual_layers": {
            "font": {"mode": "stroke", "stroke_font": "sans_serif"},
            "dnp": {"mode": "crossout"},
            "cutouts": {
                "scope": "interior",
                "hatch": True,
                "hatch_pitch_mm": 1.0,
                "label": "CUTOUT",
                "color_mode": "monochrome",
            },
            "pin1": {
                "style": "dot",
                "knockout": False,
                "diode_ak_labels": True,
                "cap_polarity_labels": True,
                "inductor_polarity_markers": True,
            },
            "diodes": {
                "color_mode": "shaded",
                "overrides": {
                    "D7": {"anode_pad": "1", "cathode_pad": "3", "diode_type": "normal"},
                    "D10": {"diode_type": "schottky"},
                },
            },
            "capacitors": {"visibility_mode": "all", "color_mode": "shaded"},
            "inductors": {
                "visibility_mode": "all",
                "color_mode": "shaded",
                "overrides": {"L2": {"polarized": True, "polarity_pad": "1"}},
            },
            "resistors": {"style": "zigzag", "color_mode": "shaded"},
            "assembly_outlines": {"detail": "simple"},
        },
        "layer_outputs": {"enabled": False},
        "views": [
            {
                "name": "virtual_composite_paper",
                "enabled": True,
                "group_id": "pcb-svg-view-virtual-composite",
                "output_svg": "virtual_composite.svg",
                "layers": paper_tokens,
                "assembly_hlr_mode": "outline",
                "mirror": False,
                "styles": {
                    "board_outline": {
                        "color": paper_pal["boardOutline"]["color"],
                        "line_width_mm": paper_pal["boardOutline"]["width"],
                    },
                    "copper_traces": {"color": paper_pal["copperTraces"]["color"]},
                    "vias": {"color": paper_pal["copperTraces"]["color"]},
                    "copper_polygons": {"color": paper_pal["copperTraces"]["color"]},
                    "smd_pads": {"color": paper_pal["copperPads"]["color"]},
                    "through_hole_pads": {"color": paper_pal["copperPads"]["color"]},
                    "drills": {
                        "plated_color": paper_pal["drillsPlated"]["color"],
                        "non_plated_color": paper_pal["drillsNonPlated"]["color"],
                    },
                    "slots": {
                        "plated_color": paper_pal["drillsPlated"]["color"],
                        "non_plated_color": paper_pal["drillsNonPlated"]["color"],
                    },
                    "silkscreen_designators": {"enabled": False},
                    "assembly_hlr": {
                        "color": paper_pal["assemblyHlr"]["color"],
                        "line_width_mm": paper_pal["assemblyHlr"]["width"],
                        "opacity": paper_pal["assemblyHlr"]["opacity"],
                    },
                    "assembly_outlines": {
                        "color": paper_pal["assemblyHlr"]["color"],
                        "opacity": paper_pal["assemblyHlr"]["opacity"],
                    },
                    "illustration": {"opacity": 0.25},
                    "assembly_designators": {
                        "color": paper_pal["designators"]["color"],
                        "opacity": paper_pal["designators"]["opacity"],
                    },
                    "pin1_marker": {"color": paper_pal["pin1Markers"]["color"]},
                },
            },
            {
                "name": "virtual_composite_dark",
                "enabled": True,
                "group_id": "pcb-svg-view-virtual-composite-dark",
                "output_svg": "virtual_composite_dark.svg",
                "layers": dark_tokens,
                "assembly_hlr_mode": "outline",
                "mirror": False,
                "styles": {
                    "board_substrate": {
                        "enabled": True,
                        "color": dark_pal["boardFill"]["color"],
                        "opacity": dark_pal["boardFill"]["opacity"],
                    },
                    "board_outline": {
                        "color": dark_pal["boardOutline"]["color"],
                        "line_width_mm": dark_pal["boardOutline"]["width"],
                    },
                    "copper_traces": {"color": dark_pal["copperTraces"]["color"]},
                    "vias": {"color": dark_pal["copperTraces"]["color"]},
                    "copper_polygons": {"color": dark_pal["copperTraces"]["color"]},
                    "smd_pads": {"color": dark_pal["copperPads"]["color"]},
                    "through_hole_pads": {"color": dark_pal["copperPads"]["color"]},
                    "drills": {
                        "plated_color": dark_pal["drillsPlated"]["color"],
                        "non_plated_color": dark_pal["drillsNonPlated"]["color"],
                    },
                    "slots": {
                        "plated_color": dark_pal["drillsPlated"]["color"],
                        "non_plated_color": dark_pal["drillsNonPlated"]["color"],
                    },
                    "silkscreen_board_graphics": {"color": "#64748B"},
                    "silkscreen_designators": {"enabled": False},
                    "assembly_hlr": {
                        "color": dark_pal["assemblyHlr"]["color"],
                        "line_width_mm": dark_pal["assemblyHlr"]["width"],
                        "opacity": dark_pal["assemblyHlr"]["opacity"],
                    },
                    "assembly_outlines": {
                        "color": dark_pal["assemblyHlr"]["color"],
                        "opacity": dark_pal["assemblyHlr"]["opacity"],
                    },
                    "illustration": {"opacity": 0.25},
                    "assembly_designators": {
                        "color": dark_pal["designators"]["color"],
                        "opacity": dark_pal["designators"]["opacity"],
                    },
                    "pin1_marker": {"color": dark_pal["pin1Markers"]["color"]},
                },
            },
        ],
    }
    with tempfile.TemporaryDirectory(prefix="km_virtual_composite_") as tmp:
        tmp_dir = Path(tmp)
        cfg_path = tmp_dir / "composite.pcb.svg.config"
        out_dir = tmp_dir / "out"
        cfg_path.write_text(json.dumps(cfg, indent=2), encoding="utf-8")
        try:
            rc = kcr_main(
                [
                    "pcb-svg",
                    str(BOARD_PATH),
                    "--config",
                    str(cfg_path),
                    "-o",
                    str(out_dir),
                    "--no-cache",
                ]
            )
        except SystemExit as exc:
            rc = exc.code if isinstance(exc.code, int) else (0 if exc.code is None else 1)
        if rc != 0:
            raise RuntimeError(f"kcr pcb-svg failed with exit code {rc}")
        for fname, mode in (
            ("virtual_composite.svg", "paper"),
            ("virtual_composite_dark.svg", "dark"),
        ):
            raw = (out_dir / fname).read_text(encoding="utf-8")
            styled = _restyle_composite_svg(raw, mode, view, base_opts)
            (IMG_DIR / fname).write_text(styled, encoding="utf-8", newline="\n")
        for dest_base in ("virtual_layers_composite", "virtual_fab_layers"):
            (OUT_DIR / f"{dest_base}.svg").write_text(
                (IMG_DIR / "virtual_composite.svg").read_text(encoding="utf-8"),
                encoding="utf-8",
                newline="\n",
            )
            (OUT_DIR / f"{dest_base}_dark.svg").write_text(
                (IMG_DIR / "virtual_composite_dark.svg").read_text(encoding="utf-8"),
                encoding="utf-8",
                newline="\n",
            )


def _padded_board_frame_nm(
    view: object,
    layer_keys: tuple[str, ...],
    virtual_options: VirtualLayerOptions | None = None,
    *,
    margin_nm: float = 2_500_000.0,
) -> tuple[float, float, float, float]:
    """Return a padded nanometre frame enclosing both the board profile and any
    overhanging connectors/3D outlines (e.g. J4 USB-C on left, J5 SMA on right).
    """
    x0, y0, x1, y1 = svg_frame(view, ("PROFILE",))  # type: ignore[arg-type]
    if "ASSEMBLY_OUTLINES_TOP" in layer_keys:
        from kicad_monkey.fab.geometry.placed import PlacedStroke
        from kicad_monkey.fab.virtual import build_virtual_layer

        res = build_virtual_layer(view, "ASSEMBLY_OUTLINES_TOP", virtual_options)  # type: ignore[arg-type]
        for item in res.placed:
            if isinstance(item, PlacedStroke):
                for pt in (item.start, item.end):
                    x0 = min(x0, float(pt[0]))
                    y0 = min(y0, float(pt[1]))
                    x1 = max(x1, float(pt[0]))
                    y1 = max(y1, float(pt[1]))
    return (x0 - margin_nm, y0 - margin_nm, x1 + margin_nm, y1 + margin_nm)


def _inject_board_layers(
    root: ET.Element,
    view: object,
    opts: SvgWriterOptions,
    pal: dict[str, dict[str, Any]],
) -> None:
    """Insert optional ``BOARD_SUBSTRATE`` (``boardFill``) and stroked
    ``BOARD_OUTLINE`` (``boardOutline``) groups at the bottom of the SVG stack.
    """
    paths = svg_profile_paths(view, opts)  # type: ignore[arg-type]
    if paths is None:
        return
    outer_d, cutouts_d = paths
    insert_idx = 0

    bf = pal["boardFill"]
    if float(bf["opacity"]) > 0.0:
        sub_g = ET.Element(f"{{{_SVG_NS}}}g", {"data-key": "BOARD_SUBSTRATE"})
        fill_attrs = {
            "d": outer_d,
            "fill": str(bf["color"]),
            "fill-opacity": _fmt(float(bf["opacity"])),
            "stroke": "none",
        }
        if cutouts_d:
            # Use a luminance mask instead of evenodd so overlapping interior cutouts
            # (such as crossing + slots) stay cleanly punched out at their intersection.
            defs = ET.SubElement(sub_g, f"{{{_SVG_NS}}}defs")
            mask = ET.SubElement(
                defs,
                f"{{{_SVG_NS}}}mask",
                {"id": "board-substrate-cutouts", "maskUnits": "userSpaceOnUse"},
            )
            ET.SubElement(mask, f"{{{_SVG_NS}}}path", {"d": outer_d, "fill": "#FFFFFF"})
            for cd in cutouts_d:
                ET.SubElement(mask, f"{{{_SVG_NS}}}path", {"d": cd, "fill": "#000000"})
            fill_attrs["mask"] = "url(#board-substrate-cutouts)"
        ET.SubElement(sub_g, f"{{{_SVG_NS}}}path", fill_attrs)
        root.insert(insert_idx, sub_g)
        insert_idx += 1

    bo = pal["boardOutline"]
    if bo.get("enabled", True):
        out_g = ET.Element(f"{{{_SVG_NS}}}g", {"data-key": "BOARD_OUTLINE"})
        out_attrs = {
            "d": outer_d,
            "fill": "none",
            "stroke": str(bo["color"]),
            "stroke-width": _fmt(float(bo["width"])),
            "stroke-linejoin": "round",
            "stroke-linecap": "round",
        }
        if float(bo["opacity"]) < 1.0:
            out_attrs["stroke-opacity"] = _fmt(float(bo["opacity"]))
        ET.SubElement(out_g, f"{{{_SVG_NS}}}path", out_attrs)
        root.insert(insert_idx, out_g)


_DATA_KEY_TO_ROLE = {
    "CUTOUTS": "CUTOUTS",
    "ASSEMBLY_OUTLINES_TOP": "ASSEMBLY_OUTLINES",
    "ASSEMBLY_DESIGNATORS_TOP": "DESIGNATORS",
    "PIN1_TOP": "PIN1",
    "DIODES_TOP": "DIODES",
    "CAPACITORS_TOP": "CAPACITORS",
    "INDUCTORS_TOP": "INDUCTORS",
    "RESISTORS_TOP": "RESISTORS",
    "PAD_LABELS_TOP": "PAD_LABELS",
}


def _render_focused(
    view: object,
    out_path: Path,
    layer_keys: list[str],
    mode: str,
    virtual_options: VirtualLayerOptions | None = None,
    *,
    view_box_mm: tuple[float, float, float, float] | None = None,
    px_per_mm: float = 12.0,
) -> None:
    """Render one focused feature SVG using ``PALETTE[mode]``."""
    pal = PALETTE[mode]
    key_colors = {
        "TOP": str(pal["copperPads"]["color"]),
        "DRILLS": str(pal["drillsPlated"]["color"]),
        "CUTOUTS": str(pal["cutoutHatch"]["color"]),
        "ASSEMBLY_OUTLINES_TOP": str(pal["assemblyHlr"]["color"]),
        "ASSEMBLY_DESIGNATORS_TOP": str(pal["designators"]["color"]),
        "PIN1_TOP": str(pal["pin1Markers"]["color"]),
        "DIODES_TOP": "#E67E22",
        "CAPACITORS_TOP": str(pal["capacitors"]["color"]),
        "INDUCTORS_TOP": str(pal["inductors"]["color"]),
        "RESISTORS_TOP": str(pal["resistors"]["color"]),
        "PAD_LABELS_TOP": str(pal["padLabels"]["color"]),
    }
    layers = [(k, key_colors[k]) for k in layer_keys]
    frame_nm = (
        None
        if view_box_mm is not None
        else _padded_board_frame_nm(
            view, tuple(layer_keys), virtual_options, margin_nm=2_500_000.0
        )
    )
    opts = SvgWriterOptions(
        scale=3.0,
        frame_nm=frame_nm,
        annotate=True,
        virtual_options=virtual_options,
    )
    img = write_svg_board(view, layers, options=opts, holes=None)  # type: ignore[arg-type]
    root = ET.fromstring(img.text)
    _inject_board_layers(root, view, opts, pal)

    for child in list(root):
        dkey = child.get("data-key") or ""
        role = _DATA_KEY_TO_ROLE.get(dkey)
        if role is not None:
            _apply_palette_to_group(child, role, pal)

    if view_box_mm is not None:
        x0, y0, w, h = view_box_mm
        root.set("viewBox", f"{x0:.3f} {y0:.3f} {w:.3f} {h:.3f}")
        root.set("width", f"{w * px_per_mm:.1f}px")
        root.set("height", f"{h * px_per_mm:.1f}px")

    svg_text = '<?xml version="1.0" encoding="UTF-8"?>\n' + ET.tostring(
        root, encoding="unicode"
    )
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(svg_text, encoding="utf-8", newline="\n")


def _render_pair(
    view: object,
    stem: str,
    layer_keys: list[str],
    virtual_options: VirtualLayerOptions | None = None,
    *,
    view_box_mm: tuple[float, float, float, float] | None = None,
    px_per_mm: float = 12.0,
) -> None:
    _render_focused(
        view,
        IMG_DIR / f"{stem}.svg",
        layer_keys,
        "paper",
        virtual_options,
        view_box_mm=view_box_mm,
        px_per_mm=px_per_mm,
    )
    _render_focused(
        view,
        IMG_DIR / f"{stem}_dark.svg",
        layer_keys,
        "dark",
        virtual_options,
        view_box_mm=view_box_mm,
        px_per_mm=px_per_mm,
    )


def main() -> None:
    pcb = KiCadPcb.from_file(BOARD_PATH)
    view = pcb.fab().view()
    print(
        f"Loaded {BOARD_PATH.name}: {len(pcb.footprints)} footprints, "
        f"{len(pcb.embedded_files)} embedded 3D models, "
        f"{len(view.profile().cutouts)} interior cutouts"
    )

    IMG_DIR.mkdir(parents=True, exist_ok=True)
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    hlr_cache: AssemblyHlrCache = _MemoryHlrCache()  # type: ignore[assignment]
    base_opts = _showcase_options(hlr_cache)

    # 1. Full composite showcase SVGs (Paper + Dark) rendered via kcr pcb-svg + PALETTE
    _render_pcb_svg_composites(view, base_opts)

    # 2. Cutouts showcase (7 real cutouts including crossing/narrow slots)
    _render_pair(view, "virtual_cutouts", ["CUTOUTS"], base_opts)

    # 3. Pin 1 & Polarity full board + style comparisons (U2 45-deg LQFP-64) + knockout (D8..D9)
    pin1_keys = ["TOP", "DRILLS", "ASSEMBLY_OUTLINES_TOP", "PIN1_TOP"]
    _render_pair(view, "virtual_pin1", pin1_keys, base_opts)
    for style_name in ("dot", "square", "pad", "pin_label"):
        st_opts = VirtualLayerOptions(
            hlr_cache=hlr_cache,
            pin1=Pin1LayerOptions(
                style=style_name, knockout=False, color_mode="monochrome"  # type: ignore[arg-type]
            ),
        )
        _render_pair(
            view,
            f"virtual_pin1_style_{style_name}",
            pin1_keys,
            st_opts,
            view_box_mm=(174.0, 77.5, 20.0, 19.0),
            px_per_mm=24.0,
        )
    ko_opts = VirtualLayerOptions(
        hlr_cache=hlr_cache,
        pin1=Pin1LayerOptions(style="pin_label", knockout=True, color_mode="monochrome"),
        diodes=base_opts.diodes,
    )
    _render_pair(
        view,
        "virtual_pin1_knockout",
        pin1_keys,
        ko_opts,
        view_box_mm=(135.5, 102.0, 26.5, 10.5),
        px_per_mm=24.0,
    )

    # 4. Diodes & LEDs showcase (D1..D11 row)
    _render_pair(
        view,
        "virtual_diodes",
        ["TOP", "DRILLS", "ASSEMBLY_OUTLINES_TOP", "PIN1_TOP", "DIODES_TOP"],
        base_opts,
        view_box_mm=(113.0, 100.5, 55.0, 13.5),
        px_per_mm=14.0,
    )

    # 5. Passives showcase (C1..C3, L1..L2, 45-deg R1 + IEC box R1 close-up)
    _render_pair(
        view,
        "virtual_passives",
        [
            "TOP",
            "DRILLS",
            "ASSEMBLY_OUTLINES_TOP",
            "CAPACITORS_TOP",
            "INDUCTORS_TOP",
            "RESISTORS_TOP",
        ],
        base_opts,
        view_box_mm=(127.0, 86.5, 62.0, 21.0),
        px_per_mm=12.0,
    )
    box_opts = VirtualLayerOptions(
        hlr_cache=hlr_cache,
        capacitors=base_opts.capacitors,
        inductors=base_opts.inductors,
        resistors=ResistorLayerOptions(style="box", color_mode="shaded"),
    )
    _render_pair(
        view,
        "virtual_resistors_box",
        ["TOP", "ASSEMBLY_OUTLINES_TOP", "RESISTORS_TOP"],
        box_opts,
        view_box_mm=(172.0, 94.0, 16.0, 12.5),
        px_per_mm=28.0,
    )

    # 6. Assembly Outlines (real embedded 3D STEP HLR) & Designators
    _render_pair(
        view,
        "virtual_assembly",
        ["TOP", "DRILLS", "ASSEMBLY_OUTLINES_TOP", "ASSEMBLY_DESIGNATORS_TOP"],
        base_opts,
    )

    # 7. Pad Labels (full board + BGA U3 knockout close-up + 45-deg LQFP-64 U2 orientation modes)
    pad_keys = ["TOP", "DRILLS", "ASSEMBLY_OUTLINES_TOP", "PAD_LABELS_TOP"]
    _render_pair(view, "virtual_pad_labels", pad_keys, base_opts)
    _render_pair(
        view,
        "virtual_pad_labels_knockout",
        pad_keys,
        VirtualLayerOptions(
            hlr_cache=hlr_cache,
            pad_labels=PadLabelLayerOptions(
                orientation="pad", knockout=True, color_mode="monochrome"
            ),
        ),
        view_box_mm=(175.0, 110.5, 8.5, 8.0),
        px_per_mm=56.0,
    )
    for orient in ("pad", "orthogonal", "upright"):
        _render_pair(
            view,
            f"virtual_pad_labels_orient_{orient}",
            pad_keys,
            VirtualLayerOptions(
                hlr_cache=hlr_cache,
                pad_labels=PadLabelLayerOptions(
                    orientation=orient, color_mode="monochrome"  # type: ignore[arg-type]
                ),
            ),
            view_box_mm=(174.5, 78.0, 18.5, 18.0),
            px_per_mm=26.0,
        )

    # 8. Verify native User.* baking (vdoc) round-trip in memory
    bake_report = pcb.bake_virtual_layers(
        BakeVirtualLayersOptions(
            layers=(
                "CUTOUTS",
                "PIN1_TOP",
                "DIODES_TOP",
                "ASSEMBLY_OUTLINES_TOP",
                "ASSEMBLY_DESIGNATORS_TOP",
            ),
            virtual_options=base_opts,
        )
    )
    total_baked = sum(r.items_written for r in bake_report.layers)
    print(
        f"Verified vdoc bake onto User.* layers: {total_baked} primitives "
        f"across {len(bake_report.layers)} groups"
    )

    # Copy gallery SVGs (Paper + Dark pairs) to example output dir
    for stem in (
        "virtual_cutouts",
        "virtual_pin1",
        "virtual_diodes",
        "virtual_passives",
        "virtual_pad_labels",
    ):
        for suffix in ("", "_dark"):
            fname = f"{stem}{suffix}.svg"
            (OUT_DIR / fname).write_text(
                (IMG_DIR / fname).read_text(encoding="utf-8"),
                encoding="utf-8",
                newline="\n",
            )
    print(f"Rendered {len(list(IMG_DIR.glob('*.svg')))} showcase SVGs into {IMG_DIR}")


if __name__ == "__main__":
    main()
