"""Native KiCad ``.kicad_pcb`` -> ``FabView`` analytic adapter.

Translates a parsed :class:`~kicad_monkey.kicad_pcb.KiCadPcb` (millimetres,
``+Y`` down) into the canonical normalized :class:`FabView` representation
(whole nanometres, ``+Y`` up) so all 17 virtual fab layers, SVG, Gerber X2/X1,
NC drill, IPC-2581B, and Micro-STEP operate directly on KiCad boards without
touching Plotter IR or re-parsing SVG XML.
"""

from __future__ import annotations

import hashlib
import math
import os
import zlib
from collections import defaultdict
from collections.abc import Sequence
from datetime import UTC, datetime
from pathlib import Path
from typing import TYPE_CHECKING, Any, Literal

from msgspec import UNSET, UnsetType
from shapely.geometry import Polygon as ShapelyPolygon

from kicad_monkey._version import __version__
from kicad_monkey.fab.geometry.placed import dot_disk
from kicad_monkey.fab.view.queries import PROFILE_KEY, FabView
from kicad_monkey.fab_view_contracts.generated import (
    FabAppearance,
    FabArea,
    FabBoard,
    FabBody,
    FabBodyPose,
    FabBomLine,
    FabColour,
    FabComponent,
    FabComponentPin,
    FabCutout,
    FabDielectric,
    FabDielectricType,
    FabDrill,
    FabDrillPair,
    FabFileIdentity,
    FabHole,
    FabHoleRole,
    FabLand,
    FabLandRole,
    FabLayer,
    FabLayerItems,
    FabLayerSide,
    FabModel,
    FabMount,
    FabNet,
    FabOutputStrings,
    FabParameter,
    FabProducer,
    FabProfile,
    FabStackRow,
    FabStackRowKind,
    FabStackup,
    FabStroke,
    FabViaProtection,
    FabViewContext,
    FabViewOptions,
)
from kicad_monkey.geom.generated import (
    Coordinate2D,
    GeomAffine2D,
    GeomArea2D,
    GeomCapsule2D,
    GeomChamferedRectangle2D,
    GeomDisk2D,
    GeomPath2D,
    GeomPathSegment2D,
    GeomPathSegmentCircularArc,
    GeomPathSegmentLine,
    GeomPlanarRegion,
    GeomPoint2D,
    GeomRectangle2D,
    GeomRing2D,
    GeomRoundedRectangle2D,
    GeomSweptPath2D,
    GeomTrapezoid2D,
)
from kicad_monkey.kicad_fp_text import keep_upright_draw_angle
from kicad_monkey.kicad_padstack import ResolvedPadCopperLayer, resolve_pad_copper_layer
from kicad_monkey.kicad_pcb_layer_policy import (
    PcbLayerFlashResolver,
    copper_layer_stack,
    copper_span_layers,
    pad_copper_layers,
)
from kicad_monkey.kicad_stroke_font import get_renderer as _get_stroke_font_renderer

if TYPE_CHECKING:
    from kicad_monkey.kicad_pad import Pad
    from kicad_monkey.kicad_pcb import KiCadPcb
    from kicad_monkey.kicad_pcb_footprint import Footprint

_MM_TO_NM = 1_000_000.0
_FIXED_KICAD_TO_FAB: dict[str, str] = {
    "F.Cu": "TOP",
    "B.Cu": "BOTTOM",
    "F.Mask": "TOPSOLDER",
    "B.Mask": "BOTTOMSOLDER",
    "F.Paste": "TOPPASTE",
    "B.Paste": "BOTTOMPASTE",
    "F.SilkS": "TOPOVERLAY",
    "F.Silkscreen": "TOPOVERLAY",
    "B.SilkS": "BOTTOMOVERLAY",
    "B.Silkscreen": "BOTTOMOVERLAY",
    "Edge.Cuts": PROFILE_KEY,
}
_KICAD_DOC_TO_MECH: dict[str, str] = {
    "F.Fab": "MECHANICAL1",
    "B.Fab": "MECHANICAL2",
    "F.CrtYd": "MECHANICAL3",
    "B.CrtYd": "MECHANICAL4",
    "User.Drawings": "MECHANICAL5",
    "Dwgs.User": "MECHANICAL5",
    "User.Comments": "MECHANICAL6",
    "Cmts.User": "MECHANICAL6",
    "User.Eco1": "MECHANICAL7",
    "Eco1.User": "MECHANICAL7",
    "User.Eco2": "MECHANICAL8",
    "Eco2.User": "MECHANICAL8",
    "F.Adhes": "MECHANICAL9",
    "B.Adhes": "MECHANICAL10",
    "Margin": "MECHANICAL11",
}
for _u_idx in range(1, 10):
    _KICAD_DOC_TO_MECH[f"User.{_u_idx}"] = f"MECHANICAL{11 + _u_idx}"

_KICAD_STACKUP_NAMED_COLOURS: dict[str, str] = {
    "black": "#000000",
    "blue": "#1D4F91",
    "green": "#176B3A",
    "purple": "#6F3C8A",
    "red": "#A62A2A",
    "white": "#EEEEEE",
    "yellow": "#D6A600",
}


def _normalize_kicad_stackup_colour(raw: object) -> str | None:
    """Normalize a KiCad stackup colour name or hex string into ``#RRGGBB``."""
    if not raw or not isinstance(raw, str):
        return None
    text = raw.strip()
    if not text:
        return None
    named = _KICAD_STACKUP_NAMED_COLOURS.get(text.lower())
    if named is not None:
        return named
    if text.startswith("#") and len(text) == 7:
        try:
            int(text[1:], 16)
            return text.upper()
        except ValueError:
            return None
    if text.startswith("#") and len(text) == 4:
        try:
            int(text[1:], 16)
            return f"#{text[1]*2}{text[2]*2}{text[3]*2}".upper()
        except ValueError:
            return None
    return None


def _flatten_cubic_bezier_nm(
    p0: tuple[int, int],
    p1: tuple[int, int],
    p2: tuple[int, int],
    p3: tuple[int, int],
    steps: int = 24,
) -> list[tuple[int, int]]:
    """Sample a cubic Bezier curve in nm into ``steps + 1`` endpoints."""
    out: list[tuple[int, int]] = [p0]
    for i in range(1, steps):
        t = i / steps
        mt = 1.0 - t
        b0 = mt * mt * mt
        b1 = 3.0 * mt * mt * t
        b2 = 3.0 * mt * t * t
        b3 = t * t * t
        x = int(round(b0 * p0[0] + b1 * p1[0] + b2 * p2[0] + b3 * p3[0]))
        y = int(round(b0 * p0[1] + b1 * p1[1] + b2 * p2[1] + b3 * p3[1]))
        if (x, y) != out[-1]:
            out.append((x, y))
    if p3 != out[-1]:
        out.append(p3)
    return out


def _nm(mm: float) -> int:
    return int(round(float(mm) * _MM_TO_NM))


def _pt_up(x_mm: float, y_mm: float) -> tuple[int, int]:
    """Convert KiCad board mm (+Y down) to FabView whole nanometres (+Y up)."""
    return (_nm(x_mm), -_nm(y_mm))


def _affine_translate_rotate(tx_nm: int, ty_nm: int, angle_deg_ccw: float) -> GeomAffine2D:
    rad = math.radians(angle_deg_ccw)
    c = math.cos(rad)
    s = math.sin(rad)
    if abs(c) < 1e-12:
        c = 0.0
    if abs(s) < 1e-12:
        s = 0.0
    return GeomAffine2D(a=c, b=s, c=-s, d=c, tx=tx_nm, ty=ty_nm)


def _fp_local_to_board_mm(fp: Footprint, lx: float, ly: float) -> tuple[float, float]:
    """Map footprint-local mm (+Y down) to KiCad board mm (+Y down), including v11 scale."""
    return fp.transform.map_point(lx, ly)


def _kicad_layer_to_fab_key(layer_name: str, copper_stack: Sequence[str]) -> str | None:
    name = layer_name.strip()
    if not name:
        return None
    fixed = _FIXED_KICAD_TO_FAB.get(name)
    if fixed is not None:
        return fixed
    if name.endswith(".Cu") and name in copper_stack:
        idx = copper_stack.index(name)
        if idx == 0:
            return "TOP"
        if idx == len(copper_stack) - 1:
            return "BOTTOM"
        return f"MID{idx}"
    doc = _KICAD_DOC_TO_MECH.get(name)
    if doc is not None:
        return doc
    return None


def _enum_str(val: object) -> str:
    return str(getattr(val, "value", val) or "")


def _fp_prop(fp: Footprint, name: str) -> str:
    for p in fp.properties or ():
        if str(p.name) == name:
            return str(p.value or "")
    return ""


def _fp_is_fitted(fp: Footprint, variant: str | None) -> bool:
    if variant and getattr(fp, "variants", None):
        for v in fp.variants:
            if str(getattr(v, "name", "") or "") == variant:
                vdnp = getattr(v, "dnp", None)
                if vdnp is not None:
                    return not bool(vdnp)
    return not bool(getattr(fp, "is_dnp", False))


def _fp_kind(fp: Footprint) -> Literal["standard", "standard_no_bom", "graphical", "net_tie", "mechanical"]:
    attrs = getattr(fp, "attr", None)
    if attrs is not None:
        if bool(getattr(attrs, "board_only", False)):
            return "graphical"
    if getattr(fp, "net_tie_pad_groups", None):
        return "net_tie"
    if bool(getattr(fp, "is_excluded_from_bom", False)):
        return "standard_no_bom"
    return "standard"


def _circle_from_3pts(
    p1: tuple[float, float], p2: tuple[float, float], p3: tuple[float, float]
) -> tuple[tuple[float, float], float, bool] | None:
    """Return ``((cx, cy), radius, ccw)`` in +Y up coordinates, or ``None`` if collinear."""
    ax, ay = p1
    bx, by = p2
    cx, cy = p3
    d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by))
    if abs(d) < 1e-6:
        return None
    a2 = ax * ax + ay * ay
    b2 = bx * bx + by * by
    c2 = cx * cx + cy * cy
    ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d
    uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d
    r = math.hypot(ax - ux, ay - uy)
    if r <= 1.0:
        return None
    # Check if p1 -> p2 -> p3 is CCW in +Y up
    cross = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
    return (ux, uy), r, cross > 0.0


def _swept_line(
    p0: tuple[int, int], p1: tuple[int, int], width_nm: int
) -> GeomSweptPath2D:
    pts: list[GeomPoint2D] = [GeomPoint2D(p0[0], p0[1]), GeomPoint2D(p1[0], p1[1])]
    segs: list[GeomPathSegment2D] = [GeomPathSegmentLine()]
    return GeomSweptPath2D(
        path=GeomPath2D(points=pts, segs=segs),
        width=max(width_nm, 0),
        cap="round",
        join="round",
    )


def _swept_arc(
    p_start: tuple[int, int],
    p_mid: tuple[int, int],
    p_end: tuple[int, int],
    width_nm: int,
) -> GeomSweptPath2D:
    circ = _circle_from_3pts(
        (float(p_start[0]), float(p_start[1])),
        (float(p_mid[0]), float(p_mid[1])),
        (float(p_end[0]), float(p_end[1])),
    )
    if circ is None:
        return _swept_line(p_start, p_end, width_nm)
    (cx, cy), _r, ccw = circ
    a0 = math.atan2(p_start[1] - cy, p_start[0] - cx)
    am = math.atan2(p_mid[1] - cy, p_mid[0] - cx)
    a1 = math.atan2(p_end[1] - cy, p_end[0] - cx)
    if ccw:
        sweep = ((am - a0) % math.tau) + ((a1 - am) % math.tau)
    else:
        sweep = -(((a0 - am) % math.tau) + ((am - a1) % math.tau))
    pts: list[GeomPoint2D] = [
        GeomPoint2D(p_start[0], p_start[1]),
        GeomPoint2D(p_end[0], p_end[1]),
    ]
    segs: list[GeomPathSegment2D] = [
        GeomPathSegmentCircularArc(
            center=GeomPoint2D(x=int(round(cx)), y=int(round(cy))),
            direction="ccw" if ccw else "cw",
            major_arc=abs(sweep) > math.pi,
        )
    ]
    return GeomSweptPath2D(
        path=GeomPath2D(points=pts, segs=segs),
        width=max(width_nm, 0),
        cap="round",
        join="round",
    )


def _ring_from_points_nm_oriented(
    pts: Sequence[tuple[int, int]], *, ccw: bool = True
) -> GeomRing2D | None:
    """Build a straight-segment ``GeomRing2D`` with requested winding in a single pass."""
    cleaned: list[tuple[int, int]] = []
    for pt in pts:
        if not cleaned or cleaned[-1] != pt:
            cleaned.append(pt)
    if len(cleaned) > 1 and cleaned[-1] == cleaned[0]:
        cleaned.pop()
    n = len(cleaned)
    if n < 3:
        return None
    area2 = 0.0
    x0, y0 = cleaned[-1]
    for x1, y1 in cleaned:
        area2 += float(x0) * float(y1) - float(x1) * float(y0)
        x0, y0 = x1, y1
    if (area2 > 0.0) != ccw:
        cleaned.reverse()
    ring_pts: list[GeomPoint2D] = [GeomPoint2D(p[0], p[1]) for p in cleaned]
    line_seg = GeomPathSegmentLine()
    segs: list[GeomPathSegment2D] = [line_seg] * n
    return GeomRing2D(points=ring_pts, segs=segs)


def _ring_from_points_nm(pts: Sequence[tuple[int, int]]) -> GeomRing2D | None:
    cleaned: list[tuple[int, int]] = []
    for pt in pts:
        if not cleaned or cleaned[-1] != pt:
            cleaned.append(pt)
    if len(cleaned) > 1 and cleaned[-1] == cleaned[0]:
        cleaned.pop()
    n = len(cleaned)
    if n < 3:
        return None
    ring_pts: list[GeomPoint2D] = [GeomPoint2D(p[0], p[1]) for p in cleaned]
    line_seg = GeomPathSegmentLine()
    segs: list[GeomPathSegment2D] = [line_seg] * n
    return GeomRing2D(points=ring_pts, segs=segs)


def _ring_area_signed(pts: Sequence[tuple[int, int]]) -> float:
    area2 = 0.0
    n = len(pts)
    for i in range(n):
        x0, y0 = pts[i]
        x1, y1 = pts[(i + 1) % n]
        area2 += float(x0) * float(y1) - float(x1) * float(y0)
    return 0.5 * area2


def _ring_signed_area_with_arcs(ring: GeomRing2D) -> float:
    """Signed area of a ``GeomRing2D`` including circular-arc bulges (handles 2-point circles)."""
    pts = [(float(p[0]), float(p[1])) for p in ring.points]
    n = len(pts)
    if n < 2:
        return 0.0
    sampled: list[tuple[float, float]] = []
    segs = list(ring.segs)
    for idx in range(n):
        p0 = pts[idx]
        p1 = pts[(idx + 1) % n]
        sampled.append(p0)
        seg = segs[idx] if idx < len(segs) else None
        if isinstance(seg, GeomPathSegmentCircularArc):
            cx, cy = float(seg.center[0]), float(seg.center[1])
            r = math.hypot(p0[0] - cx, p0[1] - cy)
            if r > 1.0:
                a0 = math.atan2(p0[1] - cy, p0[0] - cx)
                a1 = math.atan2(p1[1] - cy, p1[0] - cx)
                ccw_arc = seg.direction == "ccw"
                if ccw_arc:
                    sweep = (a1 - a0) % math.tau
                    if sweep == 0.0:
                        sweep = math.tau
                else:
                    sweep = -((a0 - a1) % math.tau)
                    if sweep == 0.0:
                        sweep = -math.tau
                steps = max(4, int(math.ceil(abs(sweep) / (math.pi / 8.0))))
                for step in range(1, steps):
                    ang = a0 + sweep * (step / steps)
                    sampled.append((cx + r * math.cos(ang), cy + r * math.sin(ang)))
    if len(sampled) < 3:
        return 0.0
    area2 = 0.0
    m = len(sampled)
    for i in range(m):
        x0, y0 = sampled[i]
        x1, y1 = sampled[(i + 1) % m]
        area2 += x0 * y1 - x1 * y0
    return 0.5 * area2


def _ensure_ring_orientation(ring: GeomRing2D, *, ccw: bool) -> GeomRing2D:
    pts = [(int(p[0]), int(p[1])) for p in ring.points]
    n = len(pts)
    if n < 2:
        return ring
    has_arcs = any(isinstance(s, GeomPathSegmentCircularArc) for s in ring.segs)
    if n < 3 and not has_arcs:
        return ring
    signed = _ring_signed_area_with_arcs(ring) if has_arcs else _ring_area_signed(pts)
    if signed == 0.0:
        return ring
    is_ccw = signed > 0.0
    if is_ccw == ccw:
        return ring
    # Reverse points and segments (flipping arc directions too)
    rev_pts: list[GeomPoint2D] = [
        GeomPoint2D(p[0], p[1]) for p in ([pts[0]] + list(reversed(pts[1:])))
    ]
    rev_segs: list[GeomPathSegment2D] = []
    old_segs = list(ring.segs)
    for idx in range(n):
        orig_seg = old_segs[(n - 1 - idx) % n]
        if isinstance(orig_seg, GeomPathSegmentCircularArc):
            rev_segs.append(
                GeomPathSegmentCircularArc(
                    center=orig_seg.center,
                    direction="cw" if orig_seg.direction == "ccw" else "ccw",
                    major_arc=orig_seg.major_arc,
                )
            )
        else:
            rev_segs.append(orig_seg)
    return GeomRing2D(points=rev_pts, segs=rev_segs)


def _pad_shape_and_placement(
    fp: Footprint,
    pad: Pad,
    *,
    margin_nm: int = 0,
    ratio: float | None = None,
    resolved: ResolvedPadCopperLayer | None = None,
) -> tuple[GeomArea2D, GeomAffine2D] | None:
    """Build local analytic ``GeomArea2D`` and board-space ``GeomAffine2D`` (+Y up) for one pad."""
    if resolved is not None:
        shape_name = str(resolved.shape or "").lower()
        sx_mm = float(resolved.size[0])
        sy_mm = float(resolved.size[1])
        ox_mm = float(resolved.offset[0])
        oy_mm = float(resolved.offset[1])
    else:
        shape_name = _enum_str(pad.shape).lower()
        sx_mm = float(pad.size_x or 0.0)
        sy_mm = float(pad.size_y or 0.0)
        ox_mm = float(getattr(pad, "drill_offset_x", 0.0) or 0.0)
        oy_mm = float(getattr(pad, "drill_offset_y", 0.0) or 0.0)
    lib_min_mm = min(sx_mm, sy_mm)
    tf = fp.transform
    pad_angle = float(pad.at_angle or 0.0)
    if not tf.is_unit_scale:
        lsx, lsy = tf.conjugate_pad_scale(pad_angle - float(fp.at_angle or 0.0))
        lin = tf.linear_scale
        if shape_name == "circle":
            sx_mm *= lin
            sy_mm *= lin
        else:
            sx_mm *= lsx
            sy_mm *= lsy
        ox_mm *= lsx
        oy_mm *= lsy
    if ratio is not None and ratio != 0.0:
        sx_mm = sx_mm * (1.0 + 2.0 * ratio)
        sy_mm = sy_mm * (1.0 + 2.0 * ratio)
    w_nm = max(0, _nm(sx_mm) + 2 * margin_nm)
    h_nm = max(0, _nm(sy_mm) + 2 * margin_nm)
    if w_nm <= 0 or h_nm <= 0:
        return None

    # Pad board center: fp transform of pad.at_x, pad.at_y, then drill offset rotated by pad.at_angle
    px_mm, py_mm = _fp_local_to_board_mm(fp, float(pad.at_x or 0.0), float(pad.at_y or 0.0))
    # KiCad pad.at_angle is absolute CCW in +Y up
    if ox_mm != 0.0 or oy_mm != 0.0:
        rad = math.radians(pad_angle)
        c, s = math.cos(rad), math.sin(rad)
        # In KiCad Y-down, positive angle rotates (ox, oy) by +rad in +Y up -> (ox*c + oy*s, -ox*s + oy*c)
        px_mm += ox_mm * c + oy_mm * s
        py_mm += -ox_mm * s + oy_mm * c

    tx_nm, ty_nm = _pt_up(px_mm, py_mm)
    placement = _affine_translate_rotate(tx_nm, ty_nm, pad_angle)
    zero = Coordinate2D(0, 0)

    if shape_name == "circle":
        return GeomDisk2D(center=zero, radius=max(w_nm, h_nm) // 2), placement
    if shape_name == "oval":
        if w_nm >= h_nm:
            return GeomCapsule2D(center=zero, length=w_nm, width=h_nm), placement
        # Rotate 90 deg so length >= width along local X
        return (
            GeomCapsule2D(center=zero, length=h_nm, width=w_nm),
            _affine_translate_rotate(tx_nm, ty_nm, pad_angle + 90.0),
        )
    if shape_name == "roundrect":
        rratio = (
            float(resolved.roundrect_rratio)
            if resolved is not None
            else float(getattr(pad, "roundrect_rratio", 0.25) or 0.0)
        )
        rratio_clamped = max(0.0, min(0.5, rratio))
        if not tf.is_unit_scale:
            # KiCad PAD::GetRoundRectCornerRadius keeps unscaled lib radius (+ mask/paste margin).
            base_r = int(round(_nm(lib_min_mm) * rratio_clamped))
            radius = max(0, min(min(w_nm, h_nm) // 2, base_r + margin_nm))
        else:
            radius = int(round(min(w_nm, h_nm) * rratio_clamped))
        if radius <= 0:
            return GeomRectangle2D(center=zero, width=w_nm, height=h_nm), placement
        return (
            GeomRoundedRectangle2D(center=zero, width=w_nm, height=h_nm, radius=radius),
            placement,
        )
    if shape_name == "chamfered_rect":
        cratio = (
            float(resolved.chamfer_ratio)
            if resolved is not None
            else float(getattr(pad, "chamfer_ratio", 0.25) or 0.0)
        )
        chamfer = int(round(min(w_nm, h_nm) * max(0.0, min(0.5, cratio))))
        raw_corners = (
            resolved.chamfer_corners
            if resolved is not None
            else (getattr(pad, "chamfer_corners", None) or ())
        )
        corner_map = {
            "top_left": "upper_left",
            "top_right": "upper_right",
            "bottom_left": "lower_left",
            "bottom_right": "lower_right",
        }
        corners = tuple(
            corner_map[_enum_str(c)]
            for c in raw_corners
            if _enum_str(c) in corner_map
        )
        if chamfer > 0 and corners:
            return (
                GeomChamferedRectangle2D(
                    center=zero,
                    width=w_nm,
                    height=h_nm,
                    chamfer=chamfer,
                    corners=corners,  # type: ignore[arg-type]
                ),
                placement,
            )
        return GeomRectangle2D(center=zero, width=w_nm, height=h_nm), placement
    if shape_name == "trapezoid":
        if resolved is not None:
            dx = _nm(float(resolved.rect_delta[0]))
            dy = _nm(float(resolved.rect_delta[1]))
        else:
            dx = _nm(float(getattr(pad, "rect_delta_x", 0.0) or 0.0))
            dy = _nm(float(getattr(pad, "rect_delta_y", 0.0) or 0.0))
        return (
            GeomTrapezoid2D(
                center=zero,
                width=w_nm,
                height=h_nm,
                delta_x=dx,
                delta_y=dy,
            ),
            placement,
        )
    # Default: rect or custom anchor fallback
    if shape_name == "custom":
        # Check if anchor is circle
        if resolved is not None:
            anchor = str(resolved.anchor or "rect").lower()
        else:
            custom_opts = getattr(pad, "custom_options", None)
            anchor = _enum_str(getattr(custom_opts, "anchor_shape", "rect")).lower()
        if anchor == "circle":
            return GeomDisk2D(center=zero, radius=max(w_nm, h_nm) // 2), placement
    return GeomRectangle2D(center=zero, width=w_nm, height=h_nm), placement


def _stroke_width_nm(item: object, default_mm: float = 0.15) -> int:
    stroke = getattr(item, "stroke", None)
    if stroke is not None:
        w = getattr(stroke, "width", None)
        if w is not None:
            return max(0, _nm(float(w)))
    w = getattr(item, "width", None)
    if w is not None:
        return max(0, _nm(float(w)))
    return _nm(default_mm)


def _is_item_filled(item: object) -> bool:
    if hasattr(item, "is_filled"):
        return bool(getattr(item, "is_filled"))
    fill = getattr(item, "fill", None)
    if fill is None:
        return False
    val = _enum_str(fill).lower()
    return val not in ("", "none", "no", "false")


class KiCadFabView(FabView):
    """Analytic ``FabView`` adapter over a parsed :class:`KiCadPcb`."""

    def __init__(
        self,
        pcb: KiCadPcb,
        *,
        variant: str | None = None,
        name: str | None = None,
        geometry: Literal["plotted", "saved"] = "plotted",
        copies: Literal["flatten", "steps"] = "flatten",
        moment: datetime | None = None,
    ) -> None:
        self._pcb = pcb
        self._variant = variant
        src_path = getattr(pcb, "source_path", None)
        self._name = name or (Path(src_path).stem if src_path else "board")
        self._geometry: Literal["plotted", "saved"] = geometry
        self._copies: Literal["flatten", "steps"] = copies
        self._moment = moment or datetime.now(UTC)

        self._copper_stack = copper_layer_stack(pcb)
        self._kicad_to_fab: dict[str, str] = {
            **_FIXED_KICAD_TO_FAB,
            **_KICAD_DOC_TO_MECH,
        }
        n_cu = len(self._copper_stack)
        for cu_idx, cu_name in enumerate(self._copper_stack):
            if cu_name in _FIXED_KICAD_TO_FAB:
                continue
            if cu_idx == 0:
                self._kicad_to_fab[cu_name] = "TOP"
            elif cu_idx == n_cu - 1:
                self._kicad_to_fab[cu_name] = "BOTTOM"
            else:
                self._kicad_to_fab[cu_name] = f"MID{cu_idx}"
        self._flash_resolver: PcbLayerFlashResolver | None = None
        self._net_names: dict[int, str] = {
            int(n.ordinal): str(n.name or "") for n in (pcb.nets or ())
        }

        self._layers_cache: tuple[FabLayer, ...] | None = None
        self._layer_items_cache: dict[str, FabLayerItems] = {}
        self._all_items_built = False
        self._profile_cache: FabProfile | None = None
        self._cutout_source_meta: tuple[tuple[tuple[str, ...], tuple[str, ...]], ...] = ()
        self._profile_built = False
        self._holes_cache: tuple[FabHole, ...] | None = None
        self._drill_pairs_cache: tuple[FabDrillPair, ...] | None = None
        self._components_cache: tuple[FabComponent, ...] | None = None
        self._models_cache: tuple[FabModel, ...] | None = None
        self._bodies_cache: tuple[FabBody, ...] | None = None
        self._model_bytes_map: dict[str, bytes] = {}
        self._body_scales_map: dict[str, tuple[float, float, float]] = {}
        self._body_model_paths_map: dict[str, str] = {}
        self._designator_sources: set[str] = set()
        self._custom_pad_roles: dict[str, str] = {}
        self._models_built = False

        # Internal build buckets per canonical FabLayerKey
        self._lands: dict[str, list[FabLand]] = defaultdict(list)
        self._strokes: dict[str, list[FabStroke]] = defaultdict(list)
        self._areas: dict[str, list[FabArea]] = defaultdict(list)
        self._knockout_glyphs: dict[str, list[Any]] = defaultdict(list)

    def context(self) -> FabViewContext:
        return FabViewContext(
            geometry=self._geometry,
            copies=self._copies,
            variant="applied" if self._variant else "fabrication",
            variations="designator",
            options=FabViewOptions(
                mask_shapes_without_region="draw",
                backdrill_start_lands="draw",
                keepout_texts="omit",
                omit_drilled_away_inner_lands=False,
                font_policy="embedded_first",
                code39_table=True,
                merge_net_ties=False,
                board_edge_rout_tool=2_000_000,
                degenerate_strokes="draw",
                hidden_component_texts="omit",
                unconnected_inner_lands="draw",
                outline_arcs="exact",
                edge_cutouts="saved",
            ),
            output_strings=FabOutputStrings(
                moment=self._moment.isoformat(timespec="seconds"),
                strings=(),
            ),
            producer=FabProducer(
                language="python",
                version=__version__,
                revision="",
            ),
        )

    def board(self) -> FabBoard:
        aux = getattr(self._pcb, "aux_axis_origin_mm", None)
        origin = _pt_up(aux[0], aux[1]) if aux is not None else (0, 0)
        src_path = getattr(self._pcb, "source_path", None)
        fname = Path(src_path).name if src_path else f"{self._name}.kicad_pcb"
        sha = getattr(self._pcb, "source_sha256", None)
        if not isinstance(sha, str) or len(sha) != 64:
            sha = hashlib.sha256(self._name.encode("utf-8")).hexdigest()
        return FabBoard(
            step="s0",
            name=self._name,
            file=FabFileIdentity(file_name=fname, sha256=sha),
            origin=Coordinate2D(origin[0], origin[1]),
        )

    def layers(self) -> tuple[FabLayer, ...]:
        if self._layers_cache is not None:
            return self._layers_cache
        self._ensure_items_built()
        rows: list[FabLayer] = []
        # Copper layers in stack order (fall back to F.Cu / B.Cu when board omits (layers ...))
        copper_stack = self._copper_stack
        if not copper_stack and any(
            self._lands.get(k) or self._strokes.get(k) or self._areas.get(k)
            for k in ("TOP", "BOTTOM")
        ):
            copper_stack = ("F.Cu", "B.Cu")
        n_cu = len(copper_stack)
        for idx, kname in enumerate(copper_stack):
            fab_key = _kicad_layer_to_fab_key(kname, copper_stack)
            if fab_key is None:
                continue
            side: FabLayerSide = (
                "top" if idx == 0 else ("bottom" if idx == n_cu - 1 else "internal")
            )
            rows.append(
                FabLayer(
                    key=fab_key,
                    name=kname,
                    role="conductor",
                    side=side,
                    polarity="positive",
                    copper_index=idx + 1,
                )
            )
        # Standard surface layers
        for fab_key, kname, role, surf_side in (
            ("TOPSOLDER", "F.Mask", "solder_mask", "top"),
            ("BOTTOMSOLDER", "B.Mask", "solder_mask", "bottom"),
            ("TOPPASTE", "F.Paste", "paste", "top"),
            ("BOTTOMPASTE", "B.Paste", "paste", "bottom"),
            ("TOPOVERLAY", "F.SilkS", "silkscreen", "top"),
            ("BOTTOMOVERLAY", "B.SilkS", "silkscreen", "bottom"),
        ):
            rows.append(
                FabLayer(
                    key=fab_key,
                    name=kname,
                    role=role,  # type: ignore[arg-type]
                    side=surf_side,  # type: ignore[arg-type]
                    # Solder mask openings are drawn dark on the film (matching Altium's
                    # layer_matrix.py); Gerber X2 %TF.FilePolarity,Negative*% comes from
                    # _FILM_POLARITY["solder_mask"], not a negative plane film.
                    polarity="positive",
                )
            )
        # Profile
        rows.append(
            FabLayer(
                key=PROFILE_KEY,
                name="Edge.Cuts",
                role="profile",
                side="none",
                polarity="positive",
            )
        )
        # KiCad doc/user layers that have items (deduplicated by mechanical key)
        seen_mech: set[str] = set()
        for kname, mkey in _KICAD_DOC_TO_MECH.items():
            if mkey in seen_mech:
                continue
            if self._lands.get(mkey) or self._strokes.get(mkey) or self._areas.get(mkey):
                seen_mech.add(mkey)
                rows.append(
                    FabLayer(
                        key=mkey,
                        name=kname,
                        role="mechanical",
                        side="none",
                        polarity="positive",
                    )
                )
        self._layers_cache = tuple(rows)
        return self._layers_cache

    def layer(self, key: str) -> FabLayerItems:
        self._ensure_items_built()
        # Accept KiCad native names (e.g., "F.Cu", "F.SilkS") as well as canonical FabView keys!
        canonical = _kicad_layer_to_fab_key(key, self._copper_stack) or key.upper()
        if canonical in self._layer_items_cache:
            return self._layer_items_cache[canonical]
        if canonical == "TOPPADMASTER":
            top = self.layer("TOP")
            top_lands = () if isinstance(top.lands, UnsetType) else top.lands
            lands = tuple(land for land in top_lands if land.kind == "pad_land")
            ans = FabLayerItems(key=canonical, lands=lands or UNSET)
            self._layer_items_cache[canonical] = ans
            return ans
        if canonical == "BOTTOMPADMASTER":
            bot = self.layer("BOTTOM")
            bot_lands = () if isinstance(bot.lands, UnsetType) else bot.lands
            lands = tuple(land for land in bot_lands if land.kind == "pad_land")
            ans = FabLayerItems(key=canonical, lands=lands or UNSET)
            self._layer_items_cache[canonical] = ans
            return ans
        if canonical == PROFILE_KEY:
            prof = self.profile()
            prof_areas: list[FabArea] = []
            if prof is not None:
                prof_areas.append(
                    FabArea(
                        kind="profile_board",
                        shape=GeomPlanarRegion(outer=prof.outer, holes=[]),
                        placement=GeomAffine2D.identity(),
                    )
                )
                for cut in prof.cutouts:
                    prof_areas.append(
                        FabArea(
                            kind="profile_cutout",
                            shape=GeomPlanarRegion(outer=cut.ring, holes=[]),
                            placement=GeomAffine2D.identity(),
                        )
                    )
            ans = FabLayerItems(
                key=canonical, areas=tuple(prof_areas) if prof_areas else UNSET
            )
            self._layer_items_cache[canonical] = ans
            return ans

        lands = tuple(self._lands.get(canonical, ()))
        strokes = tuple(self._strokes.get(canonical, ()))
        layer_areas = tuple(self._areas.get(canonical, ()))
        ans = FabLayerItems(
            key=canonical,
            lands=lands if lands else UNSET,
            strokes=strokes if strokes else UNSET,
            areas=layer_areas if layer_areas else UNSET,
        )
        self._layer_items_cache[canonical] = ans
        return ans

    def _append_stroke_or_dot(
        self,
        fab_key: str,
        shape: GeomSweptPath2D,
        *,
        kind: Literal["route", "text_stroke", "solder_mask_text", "paste_text"] = "route",
        net: str | UnsetType = UNSET,
        component: str | UnsetType = UNSET,
        source: str | UnsetType = UNSET,
        full_turn: bool | UnsetType = UNSET,
    ) -> None:
        """Append ``shape`` as a ``FabStroke``, or as a ``GeomDisk2D`` ``FabArea`` when it is a dot.

        Matches the FabView normalization contract (``dot_disk``): any
        round-capped line ``<= DOT_NM`` (100 nm) or tiny arc with radius
        ``<= DOT_NM / 2`` is stated explicitly as its disk area so Gerber,
        SVG, and IPC-2581 writers never drop it with ``stroke_dot_not_stated``.
        """
        if shape.width <= 0:
            return
        pts = shape.path.points
        segs = shape.path.segs
        if len(pts) == 2 and len(segs) == 1:
            seg = segs[0]
            if isinstance(seg, (GeomPathSegmentLine, GeomPathSegmentCircularArc)):
                start = (float(pts[0][0]), float(pts[0][1]))
                end = (float(pts[1][0]), float(pts[1][1]))
                center = (
                    (float(seg.center[0]), float(seg.center[1]))
                    if isinstance(seg, GeomPathSegmentCircularArc)
                    else None
                )
                disk = dot_disk(start, end, center, float(shape.width), shape.cap)
                if disk is not None:
                    (cx, cy), radius = disk
                    r_nm = int(round(radius))
                    if r_nm <= 0:
                        return
                    area_kind: Literal["region", "text_outline", "solder_mask_text", "paste_text"] = (
                        "text_outline"
                        if kind == "text_stroke"
                        else (
                            "solder_mask_text"
                            if kind == "solder_mask_text"
                            else ("paste_text" if kind == "paste_text" else "region")
                        )
                    )
                    self._areas[fab_key].append(
                        FabArea(
                            kind=area_kind,
                            net=net,
                            component=component,
                            source=source,
                            shape=GeomDisk2D(center=Coordinate2D(0, 0), radius=r_nm),
                            placement=GeomAffine2D(
                                a=1.0, b=0.0, c=0.0, d=1.0, tx=int(round(cx)), ty=int(round(cy))
                            ),
                        )
                    )
                    return
        self._strokes[fab_key].append(
            FabStroke(
                kind=kind,
                net=net,
                component=component,
                source=source,
                shape=shape,
                full_turn=full_turn,
            )
        )

    def _ensure_items_built(self) -> None:
        if self._all_items_built:
            return
        self._all_items_built = True
        pcb = self._pcb
        if self._flash_resolver is None:
            self._flash_resolver = PcbLayerFlashResolver.from_board(pcb)
        flash_resolver = self._flash_resolver
        k2f = self._kicad_to_fab
        id_affine = GeomAffine2D.identity()

        # 1. Board segments (copper tracks)
        for seg in pcb.segments or ():
            fab_key = k2f.get(str(seg.layer or "").strip())
            if fab_key is None:
                continue
            p0 = _pt_up(seg.start_x, seg.start_y)
            p1 = _pt_up(seg.end_x, seg.end_y)
            net = self._resolve_net_name(getattr(seg, "net", None))
            self._append_stroke_or_dot(
                fab_key,
                _swept_line(p0, p1, _nm(seg.width)),
                kind="route",
                net=net if net else UNSET,
                source=str(getattr(seg, "uuid", "") or "") or UNSET,
            )

        # 2. Board track arcs
        for arc in pcb.arcs or ():
            fab_key = k2f.get(str(arc.layer or "").strip())
            if fab_key is None:
                continue
            p0 = _pt_up(arc.start_x, arc.start_y)
            pm = _pt_up(arc.mid_x, arc.mid_y)
            p1 = _pt_up(arc.end_x, arc.end_y)
            net = self._resolve_net_name(getattr(arc, "net", None))
            self._append_stroke_or_dot(
                fab_key,
                _swept_arc(p0, pm, p1, _nm(arc.width)),
                kind="route",
                net=net if net else UNSET,
                source=str(getattr(arc, "uuid", "") or "") or UNSET,
            )

        # 3. Board vias
        board_mask_clearance = float(getattr(pcb, "pad_to_mask_clearance", 0.0) or 0.0)
        try:
            from kicad_monkey import pcb_setup_tenting

            setup_tent = pcb_setup_tenting(pcb)
        except Exception:
            setup_tent = None
        for via in pcb.vias or ():
            cx, cy = _pt_up(via.at_x, via.at_y)
            radius = max(1, _nm(via.size) // 2)
            net = self._resolve_net_name(getattr(via, "net", None))
            placement = GeomAffine2D(a=1.0, b=0.0, c=0.0, d=1.0, tx=cx, ty=cy)
            disk = GeomDisk2D(center=Coordinate2D(0, 0), radius=radius)
            flashed = flash_resolver.via_flash_layers(via)
            src_uid = str(getattr(via, "uuid", "") or "") or UNSET
            for klayer in flashed:
                fab_key = k2f.get(klayer)
                if fab_key is None:
                    continue
                self._lands[fab_key].append(
                    FabLand(
                        kind="via_land",
                        net=net if net else UNSET,
                        source=src_uid,
                        shape=disk,
                        placement=placement,
                        role="via",
                    )
                )
            # Via solder-mask openings: inherit board (setup (tenting ...)) when per-via is unset.
            open_front, open_back = _via_tenting_open_sides(via, setup_tent=setup_tent)
            if open_front or open_back:
                mask_r = max(1, radius + _nm(board_mask_clearance))
                mask_disk = GeomDisk2D(center=Coordinate2D(0, 0), radius=mask_r)
                if open_front and "F.Cu" in flashed:
                    self._lands["TOPSOLDER"].append(
                        FabLand(
                            kind="mask_land",
                            source=src_uid,
                            shape=mask_disk,
                            placement=placement,
                            role="via",
                        )
                    )
                if open_back and "B.Cu" in flashed:
                    self._lands["BOTTOMSOLDER"].append(
                        FabLand(
                            kind="mask_land",
                            source=src_uid,
                            shape=mask_disk,
                            placement=placement,
                            role="via",
                        )
                    )

        # 4. Filled zones
        for zone in pcb.zones or ():
            self._emit_zone(zone, k2f=k2f, id_affine=id_affine, comp_id=None)

        # 5. Board-level graphics + text
        self._emit_graphics(
            lines=pcb.gr_lines or (),
            arcs=pcb.gr_arcs or (),
            circles=pcb.gr_circles or (),
            rects=pcb.gr_rects or (),
            polys=pcb.gr_polys or (),
            curves=getattr(pcb, "gr_curves", None) or (),
            ellipses=getattr(pcb, "gr_ellipses", None) or (),
            ellipse_arcs=getattr(pcb, "gr_ellipse_arcs", None) or (),
            fp=None,
            comp_id=None,
        )
        self._emit_texts(pcb.gr_texts or (), fp=None, comp_id=None)

        # 6. Footprints: pads + footprint graphics + visible footprint text
        cu_stack_eff = self._copper_stack or ("F.Cu", "B.Cu")
        board_paste_margin = float(getattr(pcb, "pad_to_paste_clearance", 0.0) or 0.0)
        board_paste_ratio = float(getattr(pcb, "pad_to_paste_clearance_ratio", 0.0) or 0.0)
        for fp_idx, fp in enumerate(pcb.footprints or ()):
            comp_id = str(getattr(fp, "uuid", "") or f"fp:{fp_idx}")
            fp_mask_margin = getattr(fp, "solder_mask_margin", None)
            fp_paste_margin = getattr(fp, "solder_paste_margin", None)
            fp_paste_ratio = getattr(fp, "solder_paste_margin_ratio", None)

            for pad_idx, pad in enumerate(list(getattr(fp, "pads", None) or ())):
                pad_type = _enum_str(pad.pad_type).lower()
                net = self._resolve_net_name(getattr(pad, "net", None))
                pin_name = str(pad.number or "") or UNSET
                pad_uid = str(getattr(pad, "uuid", "") or "") or UNSET
                role: FabLandRole = (
                    "smd_pad"
                    if pad_type in ("smd", "non_component")
                    else ("non_plated_pad" if pad_type == "np_thru_hole" else "plated_pad")
                )
                # Copper layers: KiCad np_thru_hole pads emit copper only when an annular ring
                # exists beyond the drill (size > drill) and a copper layer is declared.
                if pad_type == "np_thru_hole":
                    d_mm = float(getattr(pad, "drill", 0.0) or 0.0)
                    dw_mm = float(getattr(pad, "drill_width", None) or d_mm)
                    dh_mm = float(getattr(pad, "drill_height", None) or d_mm)
                    sx_mm = float(pad.size_x or 0.0)
                    sy_mm = float(pad.size_y or 0.0)
                    if sx_mm > dw_mm + 1e-4 or sy_mm > dh_mm + 1e-4:
                        cu_layers = pad_copper_layers(pad.layers or (), cu_stack_eff)
                    else:
                        cu_layers = ()
                elif pad_type == "thru_hole":
                    cu_layers = tuple(
                        lay
                        for lay in flash_resolver.pad_item_layers(pad, fp)
                        if lay.endswith(".Cu")
                    )
                    if not cu_layers and not self._copper_stack:
                        cu_layers = pad_copper_layers(pad.layers or (), cu_stack_eff)
                else:
                    cu_layers = pad_copper_layers(pad.layers or (), cu_stack_eff)

                has_padstack = getattr(pad, "padstack", None) is not None
                resolved_cache: dict[str, ResolvedPadCopperLayer | None] = {}

                def _resolve_layer(klayer: str) -> ResolvedPadCopperLayer | None:
                    if not has_padstack:
                        return None
                    if klayer in resolved_cache:
                        return resolved_cache[klayer]
                    try:
                        res = resolve_pad_copper_layer(pad, klayer)
                    except ValueError:
                        res = None
                    resolved_cache[klayer] = res
                    return res

                if not has_padstack:
                    base_geom = _pad_shape_and_placement(fp, pad)
                    if base_geom is not None:
                        shape, placement = base_geom
                        for klayer in cu_layers:
                            fab_key = k2f.get(klayer)
                            if fab_key is None:
                                continue
                            self._lands[fab_key].append(
                                FabLand(
                                    kind="pad_land",
                                    net=net if net else UNSET,
                                    source=pad_uid,
                                    component=comp_id,
                                    shape=shape,
                                    placement=placement,
                                    role=role,
                                    pin=pin_name,
                                )
                            )
                    custom_prims = list(getattr(pad, "custom_primitives", None) or ())
                    if custom_prims and cu_layers:
                        cu_fab_keys = [fk for kl in cu_layers if (fk := k2f.get(kl)) is not None]
                        if cu_fab_keys:
                            self._emit_custom_pad_primitives_to_layers(
                                fp=fp,
                                pad=pad,
                                primitives=custom_prims,
                                fab_keys=cu_fab_keys,
                                comp_id=comp_id,
                                net=net,
                                margin_nm=0,
                            )
                else:
                    for klayer in cu_layers:
                        fab_key = k2f.get(klayer)
                        if fab_key is None:
                            continue
                        res = _resolve_layer(klayer)
                        geom = _pad_shape_and_placement(fp, pad, resolved=res)
                        if geom is not None:
                            shape, placement = geom
                            self._lands[fab_key].append(
                                FabLand(
                                    kind="pad_land",
                                    net=net if net else UNSET,
                                    source=pad_uid,
                                    component=comp_id,
                                    shape=shape,
                                    placement=placement,
                                    role=role,
                                    pin=pin_name,
                                )
                            )
                        prims = (
                            list(res.custom_primitives)
                            if res is not None
                            else list(getattr(pad, "custom_primitives", None) or ())
                        )
                        if prims:
                            self._emit_custom_pad_primitives_to_layers(
                                fp=fp,
                                pad=pad,
                                primitives=prims,
                                fab_keys=(fab_key,),
                                comp_id=comp_id,
                                net=net,
                                margin_nm=0,
                            )

                # Solder mask openings
                authored = {str(x) for x in list(getattr(pad, "layers", None) or ())}
                has_f_mask = "F.Mask" in authored or "*.Mask" in authored
                has_b_mask = "B.Mask" in authored or "*.Mask" in authored
                if has_f_mask or has_b_mask:
                    pm = getattr(pad, "solder_mask_margin", None)
                    eff_mask_mm = (
                        float(pm)
                        if pm is not None
                        else (
                            float(fp_mask_margin)
                            if fp_mask_margin is not None
                            else board_mask_clearance
                        )
                    )
                    mask_margin_nm = _nm(eff_mask_mm)
                    if not has_padstack:
                        mask_geom = _pad_shape_and_placement(fp, pad, margin_nm=mask_margin_nm)
                        if mask_geom is not None:
                            m_shape, m_place = mask_geom
                            for flag, mkey in ((has_f_mask, "TOPSOLDER"), (has_b_mask, "BOTTOMSOLDER")):
                                if flag:
                                    self._lands[mkey].append(
                                        FabLand(
                                            kind="mask_land",
                                            source=pad_uid,
                                            component=comp_id,
                                            shape=m_shape,
                                            placement=m_place,
                                            role=role,
                                            pin=pin_name,
                                        )
                                    )
                        custom_prims = list(getattr(pad, "custom_primitives", None) or ())
                        if custom_prims:
                            mkeys = [
                                mkey
                                for flag, mkey in ((has_f_mask, "TOPSOLDER"), (has_b_mask, "BOTTOMSOLDER"))
                                if flag
                            ]
                            if mkeys:
                                self._emit_custom_pad_primitives_to_layers(
                                    fp=fp,
                                    pad=pad,
                                    primitives=custom_prims,
                                    fab_keys=mkeys,
                                    comp_id=comp_id,
                                    net="",
                                    margin_nm=mask_margin_nm,
                                )
                    else:
                        for flag, mkey, cu_side in (
                            (has_f_mask, "TOPSOLDER", "F.Cu"),
                            (has_b_mask, "BOTTOMSOLDER", "B.Cu"),
                        ):
                            if not flag:
                                continue
                            res = _resolve_layer(cu_side)
                            mask_geom = _pad_shape_and_placement(
                                fp, pad, margin_nm=mask_margin_nm, resolved=res
                            )
                            if mask_geom is not None:
                                m_shape, m_place = mask_geom
                                self._lands[mkey].append(
                                    FabLand(
                                        kind="mask_land",
                                        source=pad_uid,
                                        component=comp_id,
                                        shape=m_shape,
                                        placement=m_place,
                                        role=role,
                                        pin=pin_name,
                                    )
                                )
                            prims = (
                                list(res.custom_primitives)
                                if res is not None
                                else list(getattr(pad, "custom_primitives", None) or ())
                            )
                            if prims:
                                self._emit_custom_pad_primitives_to_layers(
                                    fp=fp,
                                    pad=pad,
                                    primitives=prims,
                                    fab_keys=(mkey,),
                                    comp_id=comp_id,
                                    net="",
                                    margin_nm=mask_margin_nm,
                                )

                # Solder paste openings
                has_f_paste = "F.Paste" in authored or "*.Paste" in authored
                has_b_paste = "B.Paste" in authored or "*.Paste" in authored
                if has_f_paste or has_b_paste:
                    ppm = getattr(pad, "solder_paste_margin", None)
                    ppr = getattr(pad, "solder_paste_margin_ratio", None)
                    eff_pm = (
                        float(ppm)
                        if ppm is not None
                        else (
                            float(fp_paste_margin)
                            if fp_paste_margin is not None
                            else board_paste_margin
                        )
                    )
                    eff_pr = (
                        float(ppr)
                        if ppr is not None
                        else (
                            float(fp_paste_ratio)
                            if fp_paste_ratio is not None
                            else board_paste_ratio
                        )
                    )
                    paste_margin_nm = _nm(eff_pm)
                    if not has_padstack:
                        paste_geom = _pad_shape_and_placement(
                            fp, pad, margin_nm=paste_margin_nm, ratio=eff_pr
                        )
                        if paste_geom is not None:
                            p_shape, p_place = paste_geom
                            for flag, pkey in ((has_f_paste, "TOPPASTE"), (has_b_paste, "BOTTOMPASTE")):
                                if flag:
                                    self._lands[pkey].append(
                                        FabLand(
                                            kind="paste_land",
                                            source=pad_uid,
                                            component=comp_id,
                                            shape=p_shape,
                                            placement=p_place,
                                            role=role,
                                            pin=pin_name,
                                        )
                                    )
                        custom_prims = list(getattr(pad, "custom_primitives", None) or ())
                        if custom_prims:
                            pkeys = [
                                pkey
                                for flag, pkey in ((has_f_paste, "TOPPASTE"), (has_b_paste, "BOTTOMPASTE"))
                                if flag
                            ]
                            if pkeys:
                                self._emit_custom_pad_primitives_to_layers(
                                    fp=fp,
                                    pad=pad,
                                    primitives=custom_prims,
                                    fab_keys=pkeys,
                                    comp_id=comp_id,
                                    net="",
                                    margin_nm=paste_margin_nm,
                                )
                    else:
                        for flag, pkey, cu_side in (
                            (has_f_paste, "TOPPASTE", "F.Cu"),
                            (has_b_paste, "BOTTOMPASTE", "B.Cu"),
                        ):
                            if not flag:
                                continue
                            res = _resolve_layer(cu_side)
                            paste_geom = _pad_shape_and_placement(
                                fp, pad, margin_nm=paste_margin_nm, ratio=eff_pr, resolved=res
                            )
                            if paste_geom is not None:
                                p_shape, p_place = paste_geom
                                self._lands[pkey].append(
                                    FabLand(
                                        kind="paste_land",
                                        source=pad_uid,
                                        component=comp_id,
                                        shape=p_shape,
                                        placement=p_place,
                                        role=role,
                                        pin=pin_name,
                                    )
                                )
                            prims = (
                                list(res.custom_primitives)
                                if res is not None
                                else list(getattr(pad, "custom_primitives", None) or ())
                            )
                            if prims:
                                self._emit_custom_pad_primitives_to_layers(
                                    fp=fp,
                                    pad=pad,
                                    primitives=prims,
                                    fab_keys=(pkey,),
                                    comp_id=comp_id,
                                    net="",
                                    margin_nm=paste_margin_nm,
                                )

            # Footprint graphics (silkscreen, fab, courtyard, user layers) + visible text
            self._emit_graphics(
                lines=fp.fp_lines or (),
                arcs=fp.fp_arcs or (),
                circles=fp.fp_circles or (),
                rects=fp.fp_rects or (),
                polys=fp.fp_polys or (),
                curves=getattr(fp, "fp_curves", None) or (),
                ellipses=getattr(fp, "fp_ellipses", None) or (),
                ellipse_arcs=getattr(fp, "fp_ellipse_arcs", None) or (),
                fp=fp,
                comp_id=comp_id,
            )
            self._emit_footprint_effective_texts(fp=fp, comp_id=comp_id)
            for fp_zone in getattr(fp, "zones", None) or ():
                self._emit_zone(fp_zone, k2f=k2f, id_affine=id_affine, comp_id=comp_id)

        if self._knockout_glyphs:
            from ._knockout import apply_knockout_glyph_subtractions

            apply_knockout_glyph_subtractions(
                self._areas,
                self._strokes,
                self._knockout_glyphs,
                lambda pts, ccw: _ring_from_points_nm_oriented(pts, ccw=ccw),
            )

    def _emit_zone(
        self,
        zone: Any,
        *,
        k2f: dict[str, str],
        id_affine: GeomAffine2D,
        comp_id: str | None,
    ) -> None:
        if getattr(zone, "keepout", None) is not None:
            return
        net = self._resolve_net_name(getattr(zone, "net", None))
        zone_uid = str(getattr(zone, "uuid", "") or "") or UNSET
        fallback_layer = str(getattr(zone, "layer", "") or "").strip()
        if not fallback_layer:
            zone_layers = getattr(zone, "layers", None) or ()
            if zone_layers:
                fallback_layer = str(zone_layers[0] or "").strip()
        for fp_poly in getattr(zone, "filled_polygons", ()) or ():
            klayer = str(getattr(fp_poly, "layer", "") or fallback_layer).strip()
            fab_key = k2f.get(klayer)
            if fab_key is None:
                continue
            pts = [_pt_up(pt[0], pt[1]) for pt in (getattr(fp_poly, "points", ()) or ())]
            ring = _ring_from_points_nm_oriented(pts, ccw=True)
            if ring is None:
                continue
            is_cu = klayer.endswith(".Cu")
            self._areas[fab_key].append(
                FabArea(
                    kind="polygon_copper" if is_cu else "region",
                    net=net if (net and is_cu) else UNSET,
                    component=comp_id if comp_id else UNSET,
                    source=zone_uid,
                    shape=GeomPlanarRegion(outer=ring, holes=[]),
                    placement=id_affine,
                )
            )

    def _emit_footprint_effective_texts(self, *, fp: Footprint, comp_id: str) -> None:
        """Emit visible footprint properties and ``fp_text`` using source-owned primary field resolution."""
        from kicad_monkey.kicad_footprint_primary_fields import (
            _plot_primary_fields,
            _primary_property_names,
        )

        primary_sources: dict[str, tuple[str, int]] = {}
        _primary_values, primary_fields = _plot_primary_fields(fp, sources=primary_sources)
        other_props = [
            p
            for p, name in zip(fp.properties or (), _primary_property_names(fp), strict=True)
            if name is None
        ]
        ordered_props = primary_fields + other_props
        property_rows: list[Any] = []
        legacy_rows: dict[int, Any] = {}
        for prop in ordered_props:
            if prop.name in ("Reference", "Value", "Description"):
                family, prop_index = primary_sources[prop.name]
            else:
                family = "property"
                prop_index = -1
            if family == "fp_text":
                if getattr(prop, "graphical", False):
                    legacy_rows[prop_index] = prop
            elif getattr(prop, "graphical", False):
                property_rows.append(prop)
        if property_rows:
            self._emit_texts(property_rows, fp=fp, comp_id=comp_id)

        effective_fp_texts: list[Any] = []
        for text_index, txt in enumerate(list(getattr(fp, "fp_texts", None) or ())):
            if str(getattr(txt, "text_type", "") or "").lower() in {"reference", "value"}:
                prop = legacy_rows.get(text_index)
                if prop is None:
                    continue
                effective_fp_texts.append(prop)
            else:
                effective_fp_texts.append(txt)
        if effective_fp_texts:
            self._emit_texts(effective_fp_texts, fp=fp, comp_id=comp_id)

    def _emit_custom_pad_primitives_to_layers(
        self,
        *,
        fp: Footprint,
        pad: Pad,
        primitives: Sequence[Any],
        fab_keys: Sequence[str],
        comp_id: str,
        net: str,
        margin_nm: int,
    ) -> None:
        """Lower custom pad primitives once and fan out across ``fab_keys``."""
        if not primitives or not fab_keys:
            return
        px_mm, py_mm = _fp_local_to_board_mm(fp, float(pad.at_x or 0.0), float(pad.at_y or 0.0))
        pad_cx_nm, pad_cy_nm = _pt_up(px_mm, py_mm)
        pad_angle = float(pad.at_angle or 0.0)
        rad = math.radians(pad_angle)
        c_rot, s_rot = math.cos(rad), math.sin(rad)
        lsx, lsy = fp.transform.conjugate_pad_scale(pad_angle - float(fp.at_angle or 0.0))

        def pad_local_to_board_nm(lx_mm: float, ly_mm: float) -> tuple[int, int]:
            # Pad local (+X right, +Y down) -> +Y up is (lx, -ly), then rotate CCW by pad.at_angle
            ux = lx_mm * lsx * 1_000_000.0
            uy = -ly_mm * lsy * 1_000_000.0
            bx = pad_cx_nm + ux * c_rot - uy * s_rot
            by = pad_cy_nm + ux * s_rot + uy * c_rot
            return (int(round(bx)), int(round(by)))

        raw_uid = str(getattr(pad, "uuid", "") or "")
        pad_type_s = _enum_str(getattr(pad, "pad_type", "")).lower()
        pad_role = (
            "smd_pad"
            if pad_type_s == "smd"
            else ("non_plated_pad" if pad_type_s == "np_thru_hole" else "plated_pad")
        )
        src_id: str | UnsetType = raw_uid or f"custom_pad:{comp_id}:{getattr(pad, 'number', '')}"
        if isinstance(src_id, str) and src_id:
            self._custom_pad_roles[src_id] = pad_role
        id_affine = GeomAffine2D.identity()
        built_areas: list[tuple[GeomArea2D, GeomAffine2D]] = []
        built_strokes: list[GeomSweptPath2D] = []

        for prim in primitives:
            ptype = str(getattr(prim, "primitive_type", "") or "").lower()
            w_nm = max(0, _nm(float(getattr(prim, "width", 0.0) or 0.0)))
            if ptype == "gr_poly":
                raw_pts = getattr(prim, "points", ()) or ()
                pts = [pad_local_to_board_nm(float(p[0]), float(p[1])) for p in raw_pts]
                if len(pts) < 3:
                    continue
                if getattr(prim, "is_filled", True):
                    poly = ShapelyPolygon(pts)
                    if not poly.is_valid:
                        poly = poly.buffer(0)
                    expand_nm = (w_nm / 2.0) + float(margin_nm)
                    if expand_nm != 0.0:
                        poly = poly.buffer(expand_nm, join_style="mitre")
                    sub_geoms = getattr(poly, "geoms", None)
                    geoms = (
                        list(sub_geoms)
                        if sub_geoms is not None
                        else ([poly] if not poly.is_empty else [])
                    )
                    for g in geoms:
                        if not isinstance(g, ShapelyPolygon) or g.is_empty:
                            continue
                        ext_pts = [(int(round(x)), int(round(y))) for x, y in list(g.exterior.coords)[:-1]]
                        ring = _ring_from_points_nm_oriented(ext_pts, ccw=True)
                        if ring is None:
                            continue
                        hole_rings: list[GeomRing2D] = []
                        for interior in g.interiors:
                            h_pts = [(int(round(x)), int(round(y))) for x, y in list(interior.coords)[:-1]]
                            h_ring = _ring_from_points_nm_oriented(h_pts, ccw=False)
                            if h_ring is not None:
                                hole_rings.append(h_ring)
                        built_areas.append((GeomPlanarRegion(outer=ring, holes=hole_rings), id_affine))
                else:
                    sw = max(1, w_nm + 2 * margin_nm)
                    for idx in range(len(pts)):
                        built_strokes.append(_swept_line(pts[idx], pts[(idx + 1) % len(pts)], sw))
            elif getattr(prim, "_raw_sexp", None):
                raw = prim._raw_sexp

                def _sub_xy(tag: str) -> tuple[float, float] | None:
                    for ch in raw[1:]:
                        if isinstance(ch, list) and len(ch) >= 3 and str(ch[0]) == tag:
                            return (float(ch[1]), float(ch[2]))
                    return None

                if ptype == "gr_line":
                    st, en = _sub_xy("start"), _sub_xy("end")
                    if st and en:
                        sw = max(1, w_nm + 2 * margin_nm)
                        built_strokes.append(
                            _swept_line(pad_local_to_board_nm(*st), pad_local_to_board_nm(*en), sw)
                        )
                elif ptype == "gr_arc":
                    st, md, en = _sub_xy("start"), _sub_xy("mid"), _sub_xy("end")
                    if st and md and en:
                        sw = max(1, w_nm + 2 * margin_nm)
                        built_strokes.append(
                            _swept_arc(
                                pad_local_to_board_nm(*st),
                                pad_local_to_board_nm(*md),
                                pad_local_to_board_nm(*en),
                                sw,
                            )
                        )
                elif ptype == "gr_circle":
                    ct, en = _sub_xy("center"), _sub_xy("end")
                    if ct and en:
                        c_pt = pad_local_to_board_nm(*ct)
                        e_pt = pad_local_to_board_nm(*en)
                        r_nm = int(round(math.hypot(e_pt[0] - c_pt[0], e_pt[1] - c_pt[1])))
                        r_eff = max(1, r_nm + margin_nm + (w_nm // 2))
                        built_areas.append(
                            (
                                GeomDisk2D(center=Coordinate2D(0, 0), radius=r_eff),
                                GeomAffine2D(a=1.0, b=0.0, c=0.0, d=1.0, tx=c_pt[0], ty=c_pt[1]),
                            )
                        )

        non_cu = ("TOPSOLDER", "BOTTOMSOLDER", "TOPPASTE", "BOTTOMPASTE")
        for fab_key in fab_keys:
            is_non_cu = fab_key in non_cu
            net_val = net if (net and not is_non_cu) else UNSET
            area_kind: Literal["polygon_copper", "region"] = "region" if is_non_cu else "polygon_copper"
            for area_shape, area_place in built_areas:
                self._areas[fab_key].append(
                    FabArea(
                        kind=area_kind,
                        net=net_val,
                        component=comp_id,
                        source=src_id,
                        shape=area_shape,
                        placement=area_place,
                    )
                )
            for stroke_shape in built_strokes:
                self._append_stroke_or_dot(
                    fab_key,
                    stroke_shape,
                    kind="route",
                    net=net_val,
                    component=comp_id,
                    source=src_id,
                )

    def _emit_texts(
        self,
        texts: Sequence[Any],
        *,
        fp: Footprint | None,
        comp_id: str | None,
    ) -> None:
        """Lower visible KiCad text items (``gr_text``, ``fp_text``, graphical ``property``) to Fab strokes/areas."""
        if not texts:
            return
        k2f = self._kicad_to_fab
        comp_val = comp_id if comp_id else UNSET
        renderer = _get_stroke_font_renderer()
        id_affine = GeomAffine2D.identity()

        for item in texts:
            effects = getattr(item, "effects", None)
            if bool(getattr(item, "hide", False)) or bool(getattr(effects, "hide", False)):
                continue
            raw_text = getattr(item, "text", None)
            if raw_text is None:
                raw_text = getattr(item, "value", "")
            text_str = str(raw_text or "")
            if not text_str.strip():
                continue
            klayer = str(getattr(item, "layer", "") or "").strip()
            if klayer == "Edge.Cuts":
                continue
            fab_key = k2f.get(klayer)
            if fab_key is None:
                continue

            raw_uid = str(getattr(item, "uuid", "") or "")
            is_designator = False
            if fp is not None:
                prop_name = str(getattr(item, "name", "") or "").strip().lower()
                text_type = str(getattr(item, "text_type", "") or "").strip().lower()
                is_designator = prop_name == "reference" or text_type == "reference"
            if is_designator:
                src_uid: str | UnsetType = raw_uid or f"designator:{comp_id or 'fp'}:{klayer}"
                self._designator_sources.add(src_uid)
            else:
                src_uid = raw_uid or UNSET
            from ...kicad_ellipse_math import effective_stroke_thickness_mm
            from ._knockout import (
                KnockoutEntry,
                build_knockout_hull_up_nm,
                build_stroke_glyph_union_nm,
                emit_knockout_regions,
                extract_polygons,
                is_builtin_stroke_font_face,
                normalize_polygon_nm,
                scaled_knockout_font,
            )

            is_knockout = bool(getattr(item, "knockout", False))
            font = getattr(effects, "font", None)
            face = getattr(font, "face", None)
            at_x = float(getattr(item, "at_x", 0.0) or 0.0)
            at_y = float(getattr(item, "at_y", 0.0) or 0.0)
            angle = float(getattr(item, "at_angle", 0.0) or 0.0)
            if fp is not None:
                pos_x, pos_y = _fp_local_to_board_mm(fp, at_x, at_y)
                if not bool(getattr(item, "unlocked", False)):
                    angle = keep_upright_draw_angle(angle)
            else:
                pos_x, pos_y = at_x, at_y

            # KiCad uses render_cache only for non-builtin (TrueType/system) font faces.
            render_cache = getattr(item, "render_cache", None)
            cache_polys = (
                getattr(render_cache, "polygons", None)
                if (render_cache is not None and not is_builtin_stroke_font_face(face))
                else None
            )
            if cache_polys:
                rc_text = getattr(render_cache, "text", None)
                rc_angle = float(getattr(render_cache, "angle", angle) or 0.0)
                ang_diff = (rc_angle - angle) % 360.0
                cache_valid = (
                    ("${" in text_str or rc_text is None or rc_text == text_str)
                    and min(ang_diff, 360.0 - ang_diff) <= 1e-3
                )
                if not cache_valid:
                    cache_polys = None
            if cache_polys:
                area_kind: Literal["text_outline", "solder_mask_text", "paste_text"] = (
                    "solder_mask_text"
                    if fab_key in ("TOPSOLDER", "BOTTOMSOLDER")
                    else ("paste_text" if fab_key in ("TOPPASTE", "BOTTOMPASTE") else "text_outline")
                )
                if is_knockout:
                    from shapely import unary_union as _shapely_union

                    pts_down: list[tuple[int, int]] = []
                    glyph_geoms: list[Any] = []
                    for poly in cache_polys:
                        raw_pts = getattr(poly, "points", ()) or ()
                        raw_holes = getattr(poly, "hole_contours", ()) or ()
                        if len(raw_pts) < 3:
                            continue
                        for p in raw_pts:
                            pts_down.append((_nm(float(p[0])), _nm(float(p[1]))))
                        for h in raw_holes:
                            if len(h) < 3:
                                continue
                            for p in h:
                                pts_down.append((_nm(float(p[0])), _nm(float(p[1]))))
                        outer_up = [_pt_up(float(p[0]), float(p[1])) for p in raw_pts]
                        holes_up = [
                            [_pt_up(float(p[0]), float(p[1])) for p in h]
                            for h in raw_holes
                            if len(h) >= 3
                        ]
                        g = normalize_polygon_nm(outer_up, holes_up)
                        if not g.is_empty:
                            glyph_geoms.append(g)
                    if glyph_geoms:
                        glyph_union = _shapely_union(glyph_geoms)
                        hull = build_knockout_hull_up_nm(
                            pts_down,
                            (_nm(pos_x), _nm(pos_y)),
                            angle,
                            scaled_knockout_font(font, fp),
                            file_version=getattr(self._pcb, "version", None),
                        )
                        emitted_span = (
                            emit_knockout_regions(
                                hull,
                                glyph_union,
                                area_kind=area_kind,
                                component=comp_val,
                                source=src_uid,
                                ring_builder=lambda pts, ccw: _ring_from_points_nm_oriented(
                                    pts, ccw=ccw
                                ),
                                target_areas=self._areas[fab_key],
                            )
                            if hull is not None
                            else None
                        )
                        if emitted_span is not None:
                            self._knockout_glyphs[fab_key].append(
                                KnockoutEntry(
                                    glyph=glyph_union,
                                    own_start=emitted_span[0],
                                    own_end=emitted_span[1],
                                )
                            )
                            continue
                    # Fall through to stroke realization if render_cache produced no geometry.
                else:
                    emitted_rc = False
                    for poly in cache_polys:
                        # KiCad stores both board and footprint render_cache points in board mm.
                        raw_pts = getattr(poly, "points", ()) or ()
                        raw_holes = getattr(poly, "hole_contours", ()) or ()
                        pts = [_pt_up(float(p[0]), float(p[1])) for p in raw_pts]
                        ring = _ring_from_points_nm_oriented(pts, ccw=True)
                        if ring is not None:
                            hole_rings: list[GeomRing2D] = []
                            for h in raw_holes:
                                h_pts = [_pt_up(float(p[0]), float(p[1])) for p in h]
                                h_ring = _ring_from_points_nm_oriented(h_pts, ccw=False)
                                if h_ring is not None:
                                    hole_rings.append(h_ring)
                            self._areas[fab_key].append(
                                FabArea(
                                    kind=area_kind,
                                    component=comp_val,
                                    source=src_uid,
                                    shape=GeomPlanarRegion(outer=ring, holes=hole_rings),
                                    placement=id_affine,
                                )
                            )
                            emitted_rc = True
                    if emitted_rc:
                        continue

            size_x = float(getattr(font, "size_x", 1.27) or 0.0)
            size_y = float(getattr(font, "size_y", 1.27) or 0.0)
            if size_x <= 0.0 or size_y <= 0.0:
                continue
            raw_thick = getattr(font, "thickness", None) if font is not None else None
            if fp is not None and not fp.transform.is_unit_scale:
                size_x *= abs(fp.transform.scale_x)
                size_y *= abs(fp.transform.scale_y)
                if raw_thick is not None:
                    raw_thick = float(raw_thick) * fp.transform.linear_scale
            if font is not None and hasattr(font, "thickness"):
                eff_thick = effective_stroke_thickness_mm(
                    raw_thick,
                    size_x,
                    size_y,
                    bold=bool(getattr(font, "bold", False)),
                    face=getattr(font, "face", None),
                    file_version=getattr(self._pcb, "version", None),
                )
            else:
                eff_thick = max(0.15, min(size_x, size_y) / 8.0)
            stroke_w_nm = max(1, _nm(eff_thick))

            justify = getattr(effects, "justify", None) or ()
            h_align = "left" if "left" in justify else ("right" if "right" in justify else "center")
            v_align = "top" if "top" in justify else ("bottom" if "bottom" in justify else "center")
            mirror = "mirror" in justify
            italic = bool(getattr(font, "italic", False))
            line_spacing = float(getattr(font, "line_spacing", None) or 1.0)

            stroke_kind: Literal["text_stroke", "solder_mask_text", "paste_text"] = (
                "solder_mask_text"
                if fab_key in ("TOPSOLDER", "BOTTOMSOLDER")
                else ("paste_text" if fab_key in ("TOPPASTE", "BOTTOMPASTE") else "text_stroke")
            )

            lines_text = text_str.split("\n")
            if len(lines_text) == 1:
                polylines = renderer.render_text_polylines(
                    lines_text[0],
                    pos_x,
                    pos_y,
                    size_x,
                    size_y,
                    angle=angle,
                    h_align=h_align,
                    v_align=v_align,
                    mirror=mirror,
                    italic=italic,
                )
            else:
                # KiCad interline pitch in Y-down space rotated by -angle (matching Rust multiline.rs)
                pitch = size_y * 1.68 * 0.9583 * line_spacing
                n_lines = len(lines_text)
                if v_align == "top":
                    y0_off = 0.0
                elif v_align == "bottom":
                    y0_off = -(n_lines - 1) * pitch
                else:
                    y0_off = -0.5 * (n_lines - 1) * pitch
                ang_rad = math.radians(-angle)
                sin_a, cos_a = math.sin(ang_rad), math.cos(ang_rad)
                polylines = []
                for li, line_s in enumerate(lines_text):
                    if not line_s:
                        continue
                    dy = y0_off + li * pitch
                    lx = pos_x - dy * sin_a
                    ly = pos_y + dy * cos_a
                    polylines.extend(
                        renderer.render_text_polylines(
                            line_s,
                            lx,
                            ly,
                            size_x,
                            size_y,
                            angle=angle,
                            h_align=h_align,
                            v_align=v_align,
                            mirror=mirror,
                            italic=italic,
                        )
                    )

            if is_knockout:
                stroke_area_kind: Literal["text_outline", "solder_mask_text", "paste_text"] = (
                    "solder_mask_text"
                    if fab_key in ("TOPSOLDER", "BOTTOMSOLDER")
                    else ("paste_text" if fab_key in ("TOPPASTE", "BOTTOMPASTE") else "text_outline")
                )
                pls_up = [[_pt_up(p[0], p[1]) for p in pl] for pl in polylines if pl]
                glyph_union = build_stroke_glyph_union_nm(pls_up, stroke_w_nm * 0.5)
                if not glyph_union.is_empty:
                    pts_down = [
                        (round(x), -round(y))
                        for g in extract_polygons(glyph_union)
                        for x, y in g.exterior.coords
                    ]
                    hull = build_knockout_hull_up_nm(
                        pts_down,
                        (_nm(pos_x), _nm(pos_y)),
                        angle,
                        scaled_knockout_font(font, fp),
                        file_version=getattr(self._pcb, "version", None),
                    )
                    emitted_span = (
                        emit_knockout_regions(
                            hull,
                            glyph_union,
                            area_kind=stroke_area_kind,
                            component=comp_val,
                            source=src_uid,
                            ring_builder=lambda pts, ccw: _ring_from_points_nm_oriented(
                                pts, ccw=ccw
                            ),
                            target_areas=self._areas[fab_key],
                        )
                        if hull is not None
                        else None
                    )
                    if emitted_span is not None:
                        self._knockout_glyphs[fab_key].append(
                            KnockoutEntry(
                                glyph=glyph_union,
                                own_start=emitted_span[0],
                                own_end=emitted_span[1],
                            )
                        )
                continue

            for pl in polylines:
                if len(pl) < 2:
                    continue
                prev = _pt_up(pl[0][0], pl[0][1])
                for pt in pl[1:]:
                    cur = _pt_up(pt[0], pt[1])
                    if cur != prev:
                        self._append_stroke_or_dot(
                            fab_key,
                            _swept_line(prev, cur, stroke_w_nm),
                            kind=stroke_kind,
                            component=comp_val,
                            source=src_uid,
                        )
                        prev = cur

    def _graphic_item_fab_keys(self, item: Any) -> list[str]:
        """Resolve one or more canonical FabLayerKeys for a graphic item.

        Handles KiCad 9+ multi-layer graphics ``(layers "F.Cu" "F.Mask")`` in
        addition to standard single ``(layer "...")`` items.
        """
        k2f = self._kicad_to_fab
        raw = getattr(item, "_raw_sexp", None)
        raw_layers: list[str] | None = None
        if isinstance(raw, list):
            for ch in raw[1:]:
                if isinstance(ch, list) and len(ch) >= 2 and str(ch[0]) == "layers":
                    raw_layers = [str(tok).strip().strip('"') for tok in ch[1:]]
                    break
        if raw_layers:
            expanded: list[str] = []
            for tok in raw_layers:
                if tok == "*.Cu":
                    expanded.extend(self._copper_stack)
                elif tok == "F&B.Cu":
                    if self._copper_stack:
                        expanded.append(self._copper_stack[0])
                        if len(self._copper_stack) > 1:
                            expanded.append(self._copper_stack[-1])
                elif tok == "*.Mask":
                    expanded.extend(("F.Mask", "B.Mask"))
                elif tok == "*.Paste":
                    expanded.extend(("F.Paste", "B.Paste"))
                elif tok in ("*.SilkS", "*.Silkscreen"):
                    expanded.extend(("F.SilkS", "B.SilkS"))
                else:
                    expanded.append(tok)
            out: list[str] = []
            seen: set[str] = set()
            for kl in expanded:
                if kl == "Edge.Cuts":
                    continue
                fk = k2f.get(kl)
                if fk is not None and fk not in seen:
                    seen.add(fk)
                    out.append(fk)
            return out
        klayer = str(getattr(item, "layer", "") or "").strip()
        if klayer == "Edge.Cuts":
            return []
        fk = k2f.get(klayer)
        return [fk] if fk is not None else []

    def _emit_graphics(
        self,
        *,
        lines: Sequence[Any],
        arcs: Sequence[Any],
        circles: Sequence[Any],
        rects: Sequence[Any],
        polys: Sequence[Any],
        curves: Sequence[Any] = (),
        ellipses: Sequence[Any] = (),
        ellipse_arcs: Sequence[Any] = (),
        fp: Footprint | None,
        comp_id: str | None,
    ) -> None:
        def board_mm(x: float, y: float) -> tuple[float, float]:
            if fp is not None:
                return _fp_local_to_board_mm(fp, x, y)
            return (x, y)

        def xform(x: float, y: float) -> tuple[int, int]:
            bx, by = board_mm(x, y)
            return _pt_up(bx, by)

        from kicad_monkey.kicad_line_ending import (
            arc_tangents_and_shortened,
            bezier_tangents_and_shortened,
            has_active_endings,
            polyline_tangents,
            segment_tangents,
            shorten_polyline_mm,
            shorten_segment_mm,
        )

        width_scale = fp.transform.linear_scale if fp is not None else 1.0
        non_uniform = fp is not None and not fp.transform.is_uniform_scale

        def scaled_width_nm(item: Any) -> int:
            raw = _stroke_width_nm(item)
            return max(0, int(round(raw * width_scale)))

        id_affine = GeomAffine2D.identity()
        comp_val = comp_id if comp_id else UNSET

        def emit_ending_fab(
            point_mm: tuple[float, float],
            tangent_rad: float,
            ending: Any,
            lw_mm: float,
            fab_keys: Sequence[str],
            src_uid: Any,
        ) -> None:
            if ending is None or not ending.is_active:
                return
            poly_mm = ending.polygon_mm(point_mm, tangent_rad, lw_mm)
            if len(poly_mm) < 2:
                return
            pts_nm = [_pt_up(px, py) for px, py in poly_mm]
            if ending.is_filled and len(pts_nm) >= 3:
                ring = _ring_from_points_nm_oriented(pts_nm[:-1] if pts_nm[0] == pts_nm[-1] else pts_nm, ccw=True)
                if ring is not None:
                    region = GeomPlanarRegion(outer=ring, holes=[])
                    for fk in fab_keys:
                        self._areas[fk].append(
                            FabArea(
                                kind="region",
                                component=comp_val,
                                source=src_uid,
                                shape=region,
                                placement=id_affine,
                            )
                        )
            plot_w_nm = _nm(ending.plot_stroke_width_mm(lw_mm))
            if plot_w_nm > 0:
                for idx in range(len(pts_nm) - 1):
                    edge = _swept_line(pts_nm[idx], pts_nm[idx + 1], plot_w_nm)
                    for fk in fab_keys:
                        self._append_stroke_or_dot(
                            fk, edge, kind="route", component=comp_val, source=src_uid
                        )

        for item in lines:
            fab_keys = self._graphic_item_fab_keys(item)
            if not fab_keys:
                continue
            w_nm = scaled_width_nm(item)
            src_uid = str(getattr(item, "uuid", "") or "") or UNSET
            s_sh = getattr(item, "start_shape", None)
            e_sh = getattr(item, "end_shape", None)
            b0 = board_mm(float(item.start_x), float(item.start_y))
            b1 = board_mm(float(item.end_x), float(item.end_y))
            if has_active_endings(s_sh, e_sh):
                lw_mm = w_nm / 1_000_000.0
                short = shorten_segment_mm(b0, b1, s_sh, e_sh, lw_mm)
                if short is not None:
                    shape = _swept_line(_pt_up(*short[0]), _pt_up(*short[1]), w_nm)
                    for fab_key in fab_keys:
                        self._append_stroke_or_dot(
                            fab_key, shape, kind="route", component=comp_val, source=src_uid
                        )
                st, et = segment_tangents(b0, b1)
                emit_ending_fab(b0, st, s_sh, lw_mm, fab_keys, src_uid)
                emit_ending_fab(b1, et, e_sh, lw_mm, fab_keys, src_uid)
                continue
            p0 = _pt_up(*b0)
            p1 = _pt_up(*b1)
            shape = _swept_line(p0, p1, w_nm)
            for fab_key in fab_keys:
                self._append_stroke_or_dot(
                    fab_key, shape, kind="route", component=comp_val, source=src_uid
                )
        for item in arcs:
            fab_keys = self._graphic_item_fab_keys(item)
            if not fab_keys:
                continue
            src_uid = str(getattr(item, "uuid", "") or "") or UNSET
            w_nm = scaled_width_nm(item)
            s_sh = getattr(item, "start_shape", None)
            e_sh = getattr(item, "end_shape", None)
            if has_active_endings(s_sh, e_sh) and not non_uniform:
                b0 = board_mm(float(item.start_x), float(item.start_y))
                bm = board_mm(float(item.mid_x), float(item.mid_y))
                b1 = board_mm(float(item.end_x), float(item.end_y))
                lw_mm = w_nm / 1_000_000.0
                short, st, et = arc_tangents_and_shortened(b0, bm, b1, s_sh, e_sh, lw_mm)
                if short is not None:
                    shape = _swept_arc(_pt_up(*short[0]), _pt_up(*short[1]), _pt_up(*short[2]), w_nm)
                    for fab_key in fab_keys:
                        self._append_stroke_or_dot(
                            fab_key, shape, kind="route", component=comp_val, source=src_uid
                        )
                emit_ending_fab(b0, st, s_sh, lw_mm, fab_keys, src_uid)
                emit_ending_fab(b1, et, e_sh, lw_mm, fab_keys, src_uid)
                continue
            if non_uniform:
                ax, ay = float(item.start_x), float(item.start_y)
                bx, by = float(item.mid_x), float(item.mid_y)
                cx, cy = float(item.end_x), float(item.end_y)
                d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by))
                if abs(d) > 1e-9:
                    a2 = ax * ax + ay * ay
                    b2 = bx * bx + by * by
                    c2 = cx * cx + cy * cy
                    ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d
                    uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d
                    rad = math.hypot(ax - ux, ay - uy)
                    a0 = math.atan2(ay - uy, ax - ux)
                    am = math.atan2(by - uy, bx - ux)
                    a1 = math.atan2(cy - uy, cx - ux)
                    ccw_m = (am - a0) % (2.0 * math.pi)
                    ccw_1 = (a1 - a0) % (2.0 * math.pi)
                    sweep = ccw_1 if ccw_m <= ccw_1 else ccw_1 - 2.0 * math.pi
                    segs = max(16, min(64, int(math.ceil(abs(sweep) / (2.0 * math.pi) * 64.0))))
                    pts_board = [
                        board_mm(
                            ux + rad * math.cos(a0 + sweep * i / segs),
                            uy + rad * math.sin(a0 + sweep * i / segs),
                        )
                        for i in range(segs + 1)
                    ]
                    if has_active_endings(s_sh, e_sh):
                        lw_mm = w_nm / 1_000_000.0
                        short_pts = shorten_polyline_mm(pts_board, s_sh, e_sh, lw_mm)
                        if short_pts is not None and len(short_pts) >= 2:
                            s_nm = [_pt_up(*p) for p in short_pts]
                            edges = [_swept_line(s_nm[i], s_nm[i + 1], w_nm) for i in range(len(s_nm) - 1)]
                            for fab_key in fab_keys:
                                for edge in edges:
                                    self._append_stroke_or_dot(
                                        fab_key, edge, kind="route", component=comp_val, source=src_uid
                                    )
                        tangents = polyline_tangents(pts_board)
                        if tangents is not None:
                            emit_ending_fab(pts_board[0], tangents[0], s_sh, lw_mm, fab_keys, src_uid)
                            emit_ending_fab(pts_board[-1], tangents[1], e_sh, lw_mm, fab_keys, src_uid)
                    else:
                        pts_arc = [_pt_up(*p) for p in pts_board]
                        edges = [_swept_line(pts_arc[i], pts_arc[i + 1], w_nm) for i in range(segs)]
                        for fab_key in fab_keys:
                            for edge in edges:
                                self._append_stroke_or_dot(
                                    fab_key, edge, kind="route", component=comp_val, source=src_uid
                                )
                    continue
            p0 = xform(float(item.start_x), float(item.start_y))
            pm = xform(float(item.mid_x), float(item.mid_y))
            p1 = xform(float(item.end_x), float(item.end_y))
            shape = _swept_arc(p0, pm, p1, w_nm)
            for fab_key in fab_keys:
                self._append_stroke_or_dot(
                    fab_key, shape, kind="route", component=comp_val, source=src_uid
                )
        for item in circles:
            fab_keys = self._graphic_item_fab_keys(item)
            if not fab_keys:
                continue
            src_uid = str(getattr(item, "uuid", "") or "") or UNSET
            if non_uniform:
                cx_l, cy_l = float(item.center_x), float(item.center_y)
                r_l = math.hypot(float(item.end_x) - cx_l, float(item.end_y) - cy_l)
                if r_l <= 1e-9:
                    continue
                segs = 48
                pts_ell = [
                    xform(
                        cx_l + r_l * math.cos(2.0 * math.pi * i / segs),
                        cy_l + r_l * math.sin(2.0 * math.pi * i / segs),
                    )
                    for i in range(segs)
                ]
                if _is_item_filled(item):
                    ring = _ring_from_points_nm_oriented(pts_ell, ccw=True)
                    if ring is not None:
                        region = GeomPlanarRegion(outer=ring, holes=[])
                        for fab_key in fab_keys:
                            self._areas[fab_key].append(
                                FabArea(
                                    kind="region",
                                    component=comp_val,
                                    source=src_uid,
                                    shape=region,
                                    placement=id_affine,
                                )
                            )
                else:
                    w_nm = scaled_width_nm(item)
                    edges = [
                        _swept_line(pts_ell[i], pts_ell[(i + 1) % segs], w_nm) for i in range(segs)
                    ]
                    for fab_key in fab_keys:
                        for edge in edges:
                            self._append_stroke_or_dot(
                                fab_key, edge, kind="route", component=comp_val, source=src_uid
                            )
                continue
            c = xform(float(item.center_x), float(item.center_y))
            e = xform(float(item.end_x), float(item.end_y))
            r_nm = int(round(math.hypot(e[0] - c[0], e[1] - c[1])))
            if r_nm <= 0:
                continue
            if _is_item_filled(item):
                disk = GeomDisk2D(center=Coordinate2D(0, 0), radius=r_nm)
                place = GeomAffine2D(a=1.0, b=0.0, c=0.0, d=1.0, tx=c[0], ty=c[1])
                for fab_key in fab_keys:
                    self._areas[fab_key].append(
                        FabArea(
                            kind="region",
                            component=comp_val,
                            source=src_uid,
                            shape=disk,
                            placement=place,
                        )
                    )
            else:
                # Full circle as a single full-turn arc segment (placed_view_item requires 1 segment per FabStroke)
                p_right = GeomPoint2D(c[0] + r_nm, c[1])
                ctr = GeomPoint2D(x=c[0], y=c[1])
                c_segs: list[GeomPathSegment2D] = [
                    GeomPathSegmentCircularArc(center=ctr, direction="ccw", major_arc=False),
                ]
                c_shape = GeomSweptPath2D(
                    path=GeomPath2D(points=[p_right, p_right], segs=c_segs),
                    width=scaled_width_nm(item),
                    cap="round",
                    join="round",
                )
                for fab_key in fab_keys:
                    self._append_stroke_or_dot(
                        fab_key,
                        c_shape,
                        kind="route",
                        component=comp_val,
                        source=src_uid,
                        full_turn=True,
                    )
        for item in rects:
            fab_keys = self._graphic_item_fab_keys(item)
            if not fab_keys:
                continue
            sx, sy = float(item.start_x), float(item.start_y)
            ex, ey = float(item.end_x), float(item.end_y)
            corners = [
                xform(sx, sy),
                xform(ex, sy),
                xform(ex, ey),
                xform(sx, ey),
            ]
            src_uid = str(getattr(item, "uuid", "") or "") or UNSET
            if _is_item_filled(item):
                ring = _ring_from_points_nm_oriented(corners, ccw=True)
                if ring is not None:
                    region = GeomPlanarRegion(outer=ring, holes=[])
                    for fab_key in fab_keys:
                        self._areas[fab_key].append(
                            FabArea(
                                kind="region",
                                component=comp_val,
                                source=src_uid,
                                shape=region,
                                placement=id_affine,
                            )
                        )
            else:
                w_nm = scaled_width_nm(item)
                edges = [_swept_line(corners[idx], corners[(idx + 1) % 4], w_nm) for idx in range(4)]
                for fab_key in fab_keys:
                    for edge in edges:
                        self._append_stroke_or_dot(
                            fab_key, edge, kind="route", component=comp_val, source=src_uid
                        )
        for item in polys:
            fab_keys = self._graphic_item_fab_keys(item)
            if not fab_keys:
                continue
            raw_pts = getattr(item, "points", ()) or ()
            pts = [xform(float(p[0]), float(p[1])) for p in raw_pts]
            if len(pts) < 3:
                continue
            src_uid = str(getattr(item, "uuid", "") or "") or UNSET
            if _is_item_filled(item):
                ring = _ring_from_points_nm_oriented(pts, ccw=True)
                if ring is not None:
                    region = GeomPlanarRegion(outer=ring, holes=[])
                    for fab_key in fab_keys:
                        self._areas[fab_key].append(
                            FabArea(
                                kind="region",
                                component=comp_val,
                                source=src_uid,
                                shape=region,
                                placement=id_affine,
                            )
                        )
            else:
                w_nm = scaled_width_nm(item)
                edges = [_swept_line(pts[idx], pts[(idx + 1) % len(pts)], w_nm) for idx in range(len(pts))]
                for fab_key in fab_keys:
                    for edge in edges:
                        self._append_stroke_or_dot(
                            fab_key, edge, kind="route", component=comp_val, source=src_uid
                        )
        for item in curves:
            fab_keys = self._graphic_item_fab_keys(item)
            if not fab_keys:
                continue
            raw_pts = getattr(item, "points", ()) or ()
            if len(raw_pts) < 4:
                continue
            w_nm = scaled_width_nm(item)
            src_uid = str(getattr(item, "uuid", "") or "") or UNSET
            bpts = [board_mm(float(p[0]), float(p[1])) for p in raw_pts[:4]]
            s_sh = getattr(item, "start_shape", None)
            e_sh = getattr(item, "end_shape", None)
            if has_active_endings(s_sh, e_sh):
                lw_mm = w_nm / 1_000_000.0
                short, st, et = bezier_tangents_and_shortened(bpts, s_sh, e_sh, lw_mm)
                if short is not None:
                    cpts = [_pt_up(*p) for p in short]
                    sampled = _flatten_cubic_bezier_nm(cpts[0], cpts[1], cpts[2], cpts[3])
                    for fab_key in fab_keys:
                        for idx in range(len(sampled) - 1):
                            self._append_stroke_or_dot(
                                fab_key,
                                _swept_line(sampled[idx], sampled[idx + 1], w_nm),
                                kind="route",
                                component=comp_val,
                                source=src_uid,
                            )
                emit_ending_fab(bpts[0], st, s_sh, lw_mm, fab_keys, src_uid)
                emit_ending_fab(bpts[3], et, e_sh, lw_mm, fab_keys, src_uid)
                continue
            cpts = [_pt_up(*p) for p in bpts]
            sampled = _flatten_cubic_bezier_nm(cpts[0], cpts[1], cpts[2], cpts[3])
            if len(sampled) < 2:
                continue
            for fab_key in fab_keys:
                for idx in range(len(sampled) - 1):
                    self._append_stroke_or_dot(
                        fab_key,
                        _swept_line(sampled[idx], sampled[idx + 1], w_nm),
                        kind="route",
                        component=comp_val,
                        source=src_uid,
                    )
        from kicad_monkey.kicad_ellipse_math import sample_ellipse_points_mm

        for item in ellipses:
            fab_keys = self._graphic_item_fab_keys(item)
            if not fab_keys:
                continue
            pts_local = sample_ellipse_points_mm(
                float(item.center_x),
                float(item.center_y),
                float(item.major_radius),
                float(item.minor_radius),
                float(item.rotation_angle),
                close=False,
            )
            if len(pts_local) < 3:
                continue
            bpts_nm = [xform(px, py) for px, py in pts_local]
            src_uid = str(getattr(item, "uuid", "") or "") or UNSET
            if _is_item_filled(item):
                ring = _ring_from_points_nm_oriented(bpts_nm, ccw=True)
                if ring is not None:
                    region = GeomPlanarRegion(outer=ring, holes=[])
                    for fab_key in fab_keys:
                        self._areas[fab_key].append(
                            FabArea(
                                kind="region",
                                component=comp_val,
                                source=src_uid,
                                shape=region,
                                placement=id_affine,
                            )
                        )
            else:
                w_nm = scaled_width_nm(item)
                n_pts = len(bpts_nm)
                edges = [_swept_line(bpts_nm[i], bpts_nm[(i + 1) % n_pts], w_nm) for i in range(n_pts)]
                for fab_key in fab_keys:
                    for edge in edges:
                        self._append_stroke_or_dot(
                            fab_key, edge, kind="route", component=comp_val, source=src_uid
                        )
        for item in ellipse_arcs:
            fab_keys = self._graphic_item_fab_keys(item)
            if not fab_keys:
                continue
            pts_local = sample_ellipse_points_mm(
                float(item.center_x),
                float(item.center_y),
                float(item.major_radius),
                float(item.minor_radius),
                float(item.rotation_angle),
                float(item.start_angle),
                float(item.end_angle),
                close=False,
            )
            if len(pts_local) < 2:
                continue
            bpts_mm = [board_mm(px, py) for px, py in pts_local]
            w_nm = scaled_width_nm(item)
            src_uid = str(getattr(item, "uuid", "") or "") or UNSET
            s_sh = getattr(item, "start_shape", None)
            e_sh = getattr(item, "end_shape", None)
            if has_active_endings(s_sh, e_sh):
                tangents = polyline_tangents(bpts_mm)
                if tangents is not None:
                    lw_mm = w_nm / 1_000_000.0
                    short = shorten_polyline_mm(bpts_mm, s_sh, e_sh, lw_mm)
                    if short is not None and len(short) >= 2:
                        snm = [_pt_up(px, py) for px, py in short]
                        for fab_key in fab_keys:
                            for idx in range(len(snm) - 1):
                                self._append_stroke_or_dot(
                                    fab_key,
                                    _swept_line(snm[idx], snm[idx + 1], w_nm),
                                    kind="route",
                                    component=comp_val,
                                    source=src_uid,
                                )
                    st, et = tangents
                    emit_ending_fab(bpts_mm[0], st, s_sh, lw_mm, fab_keys, src_uid)
                    emit_ending_fab(bpts_mm[-1], et, e_sh, lw_mm, fab_keys, src_uid)
                    continue
            bpts_nm = [_pt_up(px, py) for px, py in bpts_mm]
            for fab_key in fab_keys:
                for idx in range(len(bpts_nm) - 1):
                    self._append_stroke_or_dot(
                        fab_key,
                        _swept_line(bpts_nm[idx], bpts_nm[idx + 1], w_nm),
                        kind="route",
                        component=comp_val,
                        source=src_uid,
                    )

    def _resolve_net_name(self, net_ref: object) -> str:
        if net_ref is None:
            return ""
        name = getattr(net_ref, "name", None)
        if isinstance(name, str) and name:
            return name
        ordinal = getattr(net_ref, "ordinal", None)
        if isinstance(ordinal, int):
            return self._net_names.get(ordinal, "")
        if isinstance(net_ref, int):
            return self._net_names.get(net_ref, "")
        return ""

    def profile(self) -> FabProfile | None:
        if self._profile_built:
            return self._profile_cache
        self._profile_built = True
        rings_with_meta = self._collect_edge_cut_rings()
        if not rings_with_meta:
            self._profile_cache = None
            self._cutout_source_meta = ()
            return None
        # Compute polygon areas to identify outer boundary (largest area) and cutouts
        scored: list[tuple[float, ShapelyPolygon, GeomRing2D, tuple[tuple[str, ...], tuple[str, ...]]]] = []
        for ring, meta in rings_with_meta:
            poly = _ring_to_shapely(ring)
            if poly is None or poly.area <= 1.0:
                continue
            scored.append((float(poly.area), poly, ring, meta))
        if not scored:
            self._profile_cache = None
            self._cutout_source_meta = ()
            return None
        scored.sort(key=lambda t: t[0], reverse=True)
        outer_area, outer_poly, outer_ring, _outer_meta = scored[0]
        outer_ring = _ensure_ring_orientation(outer_ring, ccw=True)
        cutouts: list[FabCutout] = []
        cutout_meta: list[tuple[tuple[str, ...], tuple[str, ...]]] = []
        for area, poly, ring, meta in scored[1:]:
            # Guard against duplicate outer outline loops becoming full-board cutouts.
            if outer_area > 0.0 and area >= outer_area * 0.99:
                inter = outer_poly.intersection(poly).area
                if inter >= outer_area * 0.95:
                    continue
            # Include interior regions (or any secondary closed Edge.Cuts loop) as cutouts
            if outer_poly.contains(poly.representative_point()) or outer_poly.intersects(poly):
                cutouts.append(FabCutout(ring=_ensure_ring_orientation(ring, ccw=False)))
                cutout_meta.append(meta)
        self._profile_cache = FabProfile(outer=outer_ring, cutouts=tuple(cutouts))
        self._cutout_source_meta = tuple(cutout_meta)
        return self._profile_cache

    def _collect_edge_cut_rings(
        self,
    ) -> list[tuple[GeomRing2D, tuple[tuple[str, ...], tuple[str, ...]]]]:
        """Collect closed Edge.Cuts loops from both board-level and footprint-level items."""
        rings: list[tuple[GeomRing2D, tuple[tuple[str, ...], tuple[str, ...]]]] = []
        # Open segments: (start_nm, end_nm, arc_center_nm | None, arc_ccw, major_arc, kind, uuid)
        open_segs: list[
            tuple[tuple[int, int], tuple[int, int], tuple[int, int] | None, bool, bool, str, str]
        ] = []

        def collect_owner(owner: Any, fp: Footprint | None) -> None:
            def xf(x: float, y: float) -> tuple[int, int]:
                if fp is not None:
                    bx, by = _fp_local_to_board_mm(fp, x, y)
                    return _pt_up(bx, by)
                return _pt_up(x, y)

            prefix = "fp_" if fp is not None else "gr_"
            line_attr = f"{prefix}lines"
            arc_attr = f"{prefix}arcs"
            circle_attr = f"{prefix}circles"
            rect_attr = f"{prefix}rects"
            poly_attr = f"{prefix}polys"
            curve_attr = f"{prefix}curves"
            ellipse_attr = f"{prefix}ellipses"
            ellipse_arc_attr = f"{prefix}ellipse_arcs"

            for line in getattr(owner, line_attr, ()) or ():
                if str(getattr(line, "layer", "") or "") != "Edge.Cuts":
                    continue
                p0 = xf(float(line.start_x), float(line.start_y))
                p1 = xf(float(line.end_x), float(line.end_y))
                uid = str(getattr(line, "uuid", "") or "")
                # Drop sub-1 um degenerate Edge.Cuts stubs so they cannot hijack loop chaining.
                if max(abs(p1[0] - p0[0]), abs(p1[1] - p0[1])) >= 1_000:
                    open_segs.append((p0, p1, None, False, False, f"{prefix}line", uid))

            for arc in getattr(owner, arc_attr, ()) or ():
                if str(getattr(arc, "layer", "") or "") != "Edge.Cuts":
                    continue
                p0 = xf(float(arc.start_x), float(arc.start_y))
                pm = xf(float(arc.mid_x), float(arc.mid_y))
                p1 = xf(float(arc.end_x), float(arc.end_y))
                uid = str(getattr(arc, "uuid", "") or "")
                if p0 == p1:
                    continue
                circ = _circle_from_3pts(
                    (float(p0[0]), float(p0[1])),
                    (float(pm[0]), float(pm[1])),
                    (float(p1[0]), float(p1[1])),
                )
                if circ is None:
                    open_segs.append((p0, p1, None, False, False, f"{prefix}arc", uid))
                else:
                    (cx, cy), _r, ccw = circ
                    a0 = math.atan2(p0[1] - cy, p0[0] - cx)
                    am = math.atan2(pm[1] - cy, pm[0] - cx)
                    a1 = math.atan2(p1[1] - cy, p1[0] - cx)
                    if ccw:
                        sweep = ((am - a0) % math.tau) + ((a1 - am) % math.tau)
                    else:
                        sweep = -(((a0 - am) % math.tau) + ((am - a1) % math.tau))
                    major = abs(sweep) > math.pi
                    open_segs.append(
                        (p0, p1, (int(round(cx)), int(round(cy))), ccw, major, f"{prefix}arc", uid)
                    )

            for curve in getattr(owner, curve_attr, ()) or ():
                if str(getattr(curve, "layer", "") or "") != "Edge.Cuts":
                    continue
                raw_pts = getattr(curve, "points", ()) or ()
                if len(raw_pts) < 4:
                    continue
                cpts = [xf(float(p[0]), float(p[1])) for p in raw_pts[:4]]
                sampled = _flatten_cubic_bezier_nm(cpts[0], cpts[1], cpts[2], cpts[3])
                uid = str(getattr(curve, "uuid", "") or "")
                for s_idx in range(len(sampled) - 1):
                    if sampled[s_idx] != sampled[s_idx + 1]:
                        open_segs.append(
                            (
                                sampled[s_idx],
                                sampled[s_idx + 1],
                                None,
                                False,
                                False,
                                f"{prefix}curve",
                                uid,
                            )
                        )

            for circ_item in getattr(owner, circle_attr, ()) or ():
                if str(getattr(circ_item, "layer", "") or "") != "Edge.Cuts":
                    continue
                c = xf(float(circ_item.center_x), float(circ_item.center_y))
                e = xf(float(circ_item.end_x), float(circ_item.end_y))
                r_nm = int(round(math.hypot(e[0] - c[0], e[1] - c[1])))
                uid = str(getattr(circ_item, "uuid", "") or "")
                if r_nm > 0:
                    ctr = GeomPoint2D(x=c[0], y=c[1])
                    ec_segs: list[GeomPathSegment2D] = [
                        GeomPathSegmentCircularArc(center=ctr, direction="ccw", major_arc=False),
                        GeomPathSegmentCircularArc(center=ctr, direction="ccw", major_arc=False),
                    ]
                    rings.append(
                        (
                            GeomRing2D(
                                points=[
                                    GeomPoint2D(c[0] + r_nm, c[1]),
                                    GeomPoint2D(c[0] - r_nm, c[1]),
                                ],
                                segs=ec_segs,
                            ),
                            ((f"{prefix}circle",), (uid,) if uid else ()),
                        )
                    )

            for rect in getattr(owner, rect_attr, ()) or ():
                if str(getattr(rect, "layer", "") or "") != "Edge.Cuts":
                    continue
                sx, sy = float(rect.start_x), float(rect.start_y)
                ex, ey = float(rect.end_x), float(rect.end_y)
                uid = str(getattr(rect, "uuid", "") or "")
                ring = _ring_from_points_nm([xf(sx, sy), xf(ex, sy), xf(ex, ey), xf(sx, ey)])
                if ring is not None:
                    rings.append((ring, ((f"{prefix}rect",), (uid,) if uid else ())))

            for poly in getattr(owner, poly_attr, ()) or ():
                if str(getattr(poly, "layer", "") or "") != "Edge.Cuts":
                    continue
                pts = [xf(float(p[0]), float(p[1])) for p in (getattr(poly, "points", ()) or ())]
                uid = str(getattr(poly, "uuid", "") or "")
                ring = _ring_from_points_nm(pts)
                if ring is not None:
                    rings.append((ring, ((f"{prefix}poly",), (uid,) if uid else ())))

            from kicad_monkey.kicad_ellipse_math import sample_ellipse_points_mm

            for ell in getattr(owner, ellipse_attr, ()) or ():
                if str(getattr(ell, "layer", "") or "") != "Edge.Cuts":
                    continue
                pts_local = sample_ellipse_points_mm(
                    float(ell.center_x),
                    float(ell.center_y),
                    float(ell.major_radius),
                    float(ell.minor_radius),
                    float(ell.rotation_angle),
                    close=True,
                )
                if len(pts_local) >= 4:
                    pts = [xf(px, py) for px, py in pts_local[:-1]]
                    uid = str(getattr(ell, "uuid", "") or "")
                    ring = _ring_from_points_nm(pts)
                    if ring is not None:
                        rings.append((ring, ((f"{prefix}ellipse",), (uid,) if uid else ())))

            for earc in getattr(owner, ellipse_arc_attr, ()) or ():
                if str(getattr(earc, "layer", "") or "") != "Edge.Cuts":
                    continue
                pts_local = sample_ellipse_points_mm(
                    float(earc.center_x),
                    float(earc.center_y),
                    float(earc.major_radius),
                    float(earc.minor_radius),
                    float(earc.rotation_angle),
                    float(earc.start_angle),
                    float(earc.end_angle),
                    close=False,
                )
                uid = str(getattr(earc, "uuid", "") or "")
                pts_nm = [xf(px, py) for px, py in pts_local]
                for s_idx in range(len(pts_nm) - 1):
                    if pts_nm[s_idx] != pts_nm[s_idx + 1]:
                        open_segs.append(
                            (
                                pts_nm[s_idx],
                                pts_nm[s_idx + 1],
                                None,
                                False,
                                False,
                                f"{prefix}ellipse_arc",
                                uid,
                            )
                        )

        collect_owner(self._pcb, None)
        for fp in self._pcb.footprints or ():
            collect_owner(fp, fp)

        # Deduplicate exact duplicate / back-and-forth straight line segments so they
        # cannot create 2-edge zero-area foldback loops and destroy the real outline.
        dedup_segs: list[
            tuple[tuple[int, int], tuple[int, int], tuple[int, int] | None, bool, bool, str, str]
        ] = []
        seen_lines: set[tuple[tuple[int, int], tuple[int, int]]] = set()
        for seg in open_segs:
            if seg[2] is None:
                a, b = (seg[0], seg[1]) if seg[0] <= seg[1] else (seg[1], seg[0])
                if (a, b) in seen_lines:
                    continue
                seen_lines.add((a, b))
            dedup_segs.append(seg)
        open_segs = dedup_segs

        # Chain open segments into closed loops (tolerance 100 um = 100_000 nm, matching KiCad outline closure)
        tol_nm = 100_000
        cell_nm = 200_000
        used = [False] * len(open_segs)

        grid: dict[tuple[int, int], list[tuple[int, bool]]] = defaultdict(list)
        for j, seg in enumerate(open_segs):
            s0, s1 = seg[0], seg[1]
            grid[(s0[0] // cell_nm, s0[1] // cell_nm)].append((j, False))
            grid[(s1[0] // cell_nm, s1[1] // cell_nm)].append((j, True))

        def close_enough(a: tuple[int, int], b: tuple[int, int]) -> bool:
            return abs(a[0] - b[0]) <= tol_nm and abs(a[1] - b[1]) <= tol_nm

        for start_idx in range(len(open_segs)):
            if used[start_idx]:
                continue
            used[start_idx] = True
            picked = [start_idx]
            p0, p1, ctr, ccw, major, kind_s, uid_s = open_segs[start_idx]
            chain: list[
                tuple[tuple[int, int], tuple[int, int], tuple[int, int] | None, bool, bool, str, str]
            ] = [(p0, p1, ctr, ccw, major, kind_s, uid_s)]
            loop_start = p0
            cur_end = p1
            closed = False
            while True:
                has_arc = any(s[2] is not None for s in chain)
                if (len(chain) >= 3 or (len(chain) == 2 and has_arc)) and close_enough(
                    cur_end, loop_start
                ):
                    closed = True
                    break
                best_idx = -1
                best_rev = False
                best_dist = tol_nm + 1
                gx = cur_end[0] // cell_nm
                gy = cur_end[1] // cell_nm
                for dx in (-1, 0, 1):
                    for dy in (-1, 0, 1):
                        bucket = grid.get((gx + dx, gy + dy))
                        if not bucket:
                            continue
                        for j, is_end in bucket:
                            if used[j]:
                                continue
                            pt = open_segs[j][1] if is_end else open_segs[j][0]
                            dist = max(abs(cur_end[0] - pt[0]), abs(cur_end[1] - pt[1]))
                            if dist < best_dist:
                                best_dist = dist
                                best_idx = j
                                best_rev = is_end
                if best_idx < 0:
                    break
                used[best_idx] = True
                picked.append(best_idx)
                s0, s1, sc, sccw, smaj, skind, suid = open_segs[best_idx]
                if best_rev:
                    chain.append((s1, s0, sc, not sccw, smaj, skind, suid))
                    cur_end = s0
                else:
                    chain.append((s0, s1, sc, sccw, smaj, skind, suid))
                    cur_end = s1
            if not closed:
                # Roll back traversal marks on dead-end spur walks so real outline edges stay available.
                for idx_used in picked[1:]:
                    used[idx_used] = False
                continue
            if len(chain) >= 2:
                ring_pts: list[GeomPoint2D] = [
                    GeomPoint2D(seg[0][0], seg[0][1]) for seg in chain
                ]
                ring_segs: list[GeomPathSegment2D] = [
                    GeomPathSegmentCircularArc(
                        center=GeomPoint2D(x=seg[2][0], y=seg[2][1]),
                        direction="ccw" if seg[3] else "cw",
                        major_arc=seg[4],
                    )
                    if seg[2] is not None
                    else GeomPathSegmentLine()
                    for seg in chain
                ]
                kinds_sorted = tuple(sorted({seg[5] for seg in chain if seg[5]}))
                uuids_unique = tuple(dict.fromkeys(seg[6] for seg in chain if seg[6]))
                rings.append((GeomRing2D(points=ring_pts, segs=ring_segs), (kinds_sorted, uuids_unique)))
        return rings

    def _build_holes_and_pairs(self) -> None:
        if self._holes_cache is not None:
            return
        stack = self._copper_stack or ("F.Cu", "B.Cu")
        top_key = "TOP"
        bot_key = "BOTTOM"
        pair_map: dict[tuple[str, str, bool], int] = {}
        pairs: list[FabDrillPair] = []

        def ensure_pair(start_k: str, end_k: str, *, is_micro: bool = False) -> int:
            key = (start_k, end_k, is_micro)
            if key in pair_map:
                return pair_map[key]
            pid = len(pairs) + 1
            pair_map[key] = pid
            kind: Literal["regular", "microvia", "backdrill"] = (
                "microvia" if is_micro else "regular"
            )
            pairs.append(
                FabDrillPair(
                    id=pid,
                    kind=kind,
                    span=(start_k, end_k),
                    span_keys=(start_k, end_k),
                    direction="top_to_bottom",
                )
            )
            return pid

        holes: list[FabHole] = []
        # Pad drills
        for fp_idx, fp in enumerate(self._pcb.footprints or ()):
            ref = _fp_prop(fp, "Reference") or f"fp:{fp_idx}"
            for p_idx, pad in enumerate(list(getattr(fp, "pads", None) or ())):
                d_mm = float(getattr(pad, "drill", 0.0) or 0.0)
                if d_mm <= 0.0:
                    continue
                dw_mm = float(getattr(pad, "drill_width", None) or d_mm)
                dh_mm = float(getattr(pad, "drill_height", None) or d_mm)
                is_oval = bool(getattr(pad, "drill_oval", False)) or abs(dw_mm - dh_mm) > 1e-4
                pad_angle = float(pad.at_angle or 0.0)
                if not fp.transform.is_unit_scale:
                    if is_oval:
                        lsx, lsy = fp.transform.conjugate_pad_scale(
                            pad_angle - float(fp.at_angle or 0.0)
                        )
                        dw_mm *= lsx
                        dh_mm *= lsy
                    else:
                        lin = fp.transform.linear_scale
                        d_mm *= lin
                        dw_mm *= lin
                        dh_mm *= lin
                px_mm, py_mm = _fp_local_to_board_mm(
                    fp, float(pad.at_x or 0.0), float(pad.at_y or 0.0)
                )
                tx_nm, ty_nm = _pt_up(px_mm, py_mm)
                zero = Coordinate2D(0, 0)
                slot_rout: tuple[Coordinate2D, Coordinate2D] | UnsetType = UNSET
                if is_oval:
                    w_nm = max(1, _nm(dw_mm))
                    h_nm = max(1, _nm(dh_mm))
                    if w_nm >= h_nm:
                        shape: GeomArea2D = GeomCapsule2D(center=zero, length=w_nm, width=h_nm)
                        placement = _affine_translate_rotate(tx_nm, ty_nm, pad_angle)
                        half_span = (w_nm - h_nm) / 2.0
                        slot_rad = math.radians(pad_angle)
                    else:
                        shape = GeomCapsule2D(center=zero, length=h_nm, width=w_nm)
                        placement = _affine_translate_rotate(tx_nm, ty_nm, pad_angle + 90.0)
                        half_span = (h_nm - w_nm) / 2.0
                        slot_rad = math.radians(pad_angle + 90.0)
                    dx_s = int(round(half_span * math.cos(slot_rad)))
                    dy_s = int(round(half_span * math.sin(slot_rad)))
                    slot_rout = (
                        Coordinate2D(tx_nm - dx_s, ty_nm - dy_s),
                        Coordinate2D(tx_nm + dx_s, ty_nm + dy_s),
                    )
                    drill_form: Literal["round", "slot"] = "slot"
                    diameter_nm = min(w_nm, h_nm)
                else:
                    diameter_nm = max(1, _nm(d_mm))
                    shape = GeomDisk2D(center=zero, radius=diameter_nm // 2)
                    placement = GeomAffine2D(a=1.0, b=0.0, c=0.0, d=1.0, tx=tx_nm, ty=ty_nm)
                    drill_form = "round"

                pad_type = _enum_str(pad.pad_type).lower()
                plated = pad_type != "np_thru_hole"
                role: FabHoleRole = "pad"
                pair_id = ensure_pair(top_key, bot_key)
                net = self._resolve_net_name(getattr(pad, "net", None))
                holes.append(
                    FabHole(
                        id=f"pad-hole:{ref}:{pad.number or p_idx}:{p_idx}",
                        shape=shape,
                        placement=placement,
                        plated=plated,
                        drill_pair=pair_id,
                        role=role,
                        drill=FabDrill(
                            form=drill_form,
                            tool=diameter_nm,
                            rout=slot_rout,
                        ),
                        net=net if (net and plated) else UNSET,
                        source=str(getattr(pad, "uuid", "") or "") or UNSET,
                    )
                )

        # Via drills
        for v_idx, via in enumerate(self._pcb.vias or ()):
            d_mm = float(getattr(via, "drill", 0.0) or 0.0)
            if d_mm <= 0.0:
                continue
            diameter_nm = max(1, _nm(d_mm))
            tx_nm, ty_nm = _pt_up(via.at_x, via.at_y)
            span = copper_span_layers(via.layers or (), stack)
            if len(span) >= 2:
                s_key = _kicad_layer_to_fab_key(span[0], stack) or top_key
                e_key = _kicad_layer_to_fab_key(span[-1], stack) or bot_key
            else:
                s_key, e_key = top_key, bot_key
            pair_id = ensure_pair(s_key, e_key)
            net = self._resolve_net_name(getattr(via, "net", None))
            prot = _via_protection(via)
            holes.append(
                FabHole(
                    id=f"via-hole:{v_idx}",
                    shape=GeomDisk2D(center=Coordinate2D(0, 0), radius=diameter_nm // 2),
                    placement=GeomAffine2D(a=1.0, b=0.0, c=0.0, d=1.0, tx=tx_nm, ty=ty_nm),
                    plated=True,
                    drill_pair=pair_id,
                    role="via",
                    drill=FabDrill(form="round", tool=diameter_nm),
                    net=net if net else UNSET,
                    source=str(getattr(via, "uuid", "") or "") or UNSET,
                    via_protection=prot if prot is not None else UNSET,
                )
            )

        self._holes_cache = tuple(holes)
        self._drill_pairs_cache = tuple(pairs)

    def holes(self) -> tuple[FabHole, ...]:
        self._build_holes_and_pairs()
        return self._holes_cache or ()

    def drill_pairs(self) -> tuple[FabDrillPair, ...]:
        self._build_holes_and_pairs()
        return self._drill_pairs_cache or ()

    def components(self) -> tuple[FabComponent, ...]:
        if self._components_cache is not None:
            return self._components_cache
        comps: list[FabComponent] = []
        for idx, fp in enumerate(self._pcb.footprints or ()):
            comp_id = str(getattr(fp, "uuid", "") or f"fp:{idx}")
            ref = _fp_prop(fp, "Reference") or f"FP{idx + 1}"
            value = _fp_prop(fp, "Value")
            descr = _fp_prop(fp, "Description") or str(getattr(fp, "descr", "") or "")
            side: Literal["top", "bottom"] = (
                "bottom" if str(fp.layer or "").startswith("B.") else "top"
            )
            tx_nm, ty_nm = _pt_up(fp.at_x, fp.at_y)
            rot_deg = float(fp.at_angle or 0.0)
            placement = _affine_translate_rotate(tx_nm, ty_nm, rot_deg)
            rot_mdeg = int(round((rot_deg % 360.0) * 1000.0))

            pins: list[FabComponentPin] = []
            seen_pins: set[str] = set()
            has_th = False
            has_smd = False
            for pad in list(getattr(fp, "pads", None) or ()):
                pt = _enum_str(pad.pad_type).lower()
                if pt == "smd":
                    has_smd = True
                elif pt in ("thru_hole", "np_thru_hole"):
                    has_th = True
                pnum = str(pad.number or "")
                if not pnum or pnum in seen_pins:
                    continue
                seen_pins.add(pnum)
                net = self._resolve_net_name(getattr(pad, "net", None))
                pins.append(
                    FabComponentPin(
                        name=pnum,
                        package_pin=len(pins),
                        net=net if net else UNSET,
                    )
                )

            mount: FabMount = (
                "mixed"
                if (has_smd and has_th)
                else ("smd" if has_smd else ("through_hole" if has_th else "none"))
            )
            params = tuple(
                FabParameter(name=str(p.name), value=str(p.value or ""))
                for p in list(getattr(fp, "properties", None) or ())
                if str(p.name or "").strip()
            )
            comps.append(
                FabComponent(
                    id=comp_id,
                    designator=ref,
                    output_designator=ref,
                    unique_id=comp_id,
                    description=descr if descr else UNSET,
                    comment=value if value else UNSET,
                    footprint=str(fp.library_link or ""),
                    fitted=_fp_is_fitted(fp, self._variant),
                    side=side,
                    kind=_fp_kind(fp),
                    placement=placement,
                    pins=tuple(pins),
                    rotation=rot_mdeg,
                    center=Coordinate2D(tx_nm, ty_nm),
                    height=0,
                    standoff=0,
                    saved_height=0,
                    variants=(),
                    placement_layer="BOTTOM" if side == "bottom" else "TOP",
                    mount=mount,
                    parameters=params,
                )
            )
        self._components_cache = tuple(comps)
        return self._components_cache

    def _ensure_models_built(self) -> None:
        if self._models_built:
            return
        self._models_built = True
        from kicad_monkey.kicad_model_resolver import resolve_board_step_resolver

        resolver = resolve_board_step_resolver(self._pcb)
        models_by_sha: dict[str, FabModel] = {}
        bodies: list[FabBody] = []

        for fp_idx, fp in enumerate(self._pcb.footprints or ()):
            comp_id = str(getattr(fp, "uuid", "") or f"fp:{fp_idx}")
            ref = _fp_prop(fp, "Reference") or comp_id
            side: Literal["top", "bottom"] = (
                "bottom" if str(fp.layer or "").startswith("B.") else "top"
            )
            tx_nm, ty_nm = _pt_up(fp.at_x, fp.at_y)
            fp_rot = float(fp.at_angle or 0.0)
            for m_idx, model in enumerate(list(getattr(fp, "models", None) or ())):
                if getattr(model, "hidden", False):
                    continue
                resolved = resolver.resolve_model(fp, model, reference=ref)
                if resolved is None:
                    continue
                payload = resolved.data
                sha = hashlib.sha256(payload).hexdigest()
                if sha not in models_by_sha:
                    mid = f"model:{sha[:16]}"
                    models_by_sha[sha] = FabModel(
                        id=mid,
                        name=resolved.name,
                        checksum=zlib.crc32(payload),
                        sha256=sha,
                    )
                    self._model_bytes_map[mid] = payload
                fab_model = models_by_sha[sha]
                mid = fab_model.id
                off = getattr(model, "offset", (0.0, 0.0, 0.0)) or (0.0, 0.0, 0.0)
                rot = getattr(model, "rotate", (0.0, 0.0, 0.0)) or (0.0, 0.0, 0.0)
                raw_scale = getattr(model, "scale", (1.0, 1.0, 1.0)) or (1.0, 1.0, 1.0)
                scale_xyz = (
                    1.0 if float(raw_scale[0]) == 0.0 else float(raw_scale[0]),
                    1.0 if float(raw_scale[1]) == 0.0 else float(raw_scale[1]),
                    1.0 if float(raw_scale[2]) == 0.0 else float(raw_scale[2]),
                )
                # KiCad 3D world (+Y up): T(fp_x, -fp_y, 0) * Rz(fp_rot) * [Rx(pi) if bottom]
                # * T(off_x, off_y, off_z) * Rz(-rz) * Ry(-ry) * Rx(-rx) * S(scale).
                # Pulling [Rx(pi)] past T(off) flips off_y on bottom footprints, then Rz(fp_rot)
                # places the model origin into board (+Y up) coordinates without double rotation.
                rad = math.radians(fp_rot)
                cos_r, sin_r = math.cos(rad), math.sin(rad)
                off_x_mm = float(off[0])
                off_y_mm = -float(off[1]) if side == "bottom" else float(off[1])
                origin_x_nm = tx_nm + _nm(off_x_mm * cos_r - off_y_mm * sin_r)
                origin_y_nm = ty_nm + _nm(off_x_mm * sin_r + off_y_mm * cos_r)
                body_id = f"body:{comp_id}:{m_idx}"
                self._body_scales_map[body_id] = scale_xyz
                self._body_model_paths_map[body_id] = str(getattr(model, "path", "") or "")
                raw_opacity = getattr(model, "opacity", None)
                body_opacity = 1.0 if raw_opacity is None else float(raw_opacity)
                bodies.append(
                    FabBody(
                        id=body_id,
                        component=comp_id,
                        kind="generic",
                        model=mid,
                        model_name=resolved.name,
                        pose=FabBodyPose(
                            origin=Coordinate2D(origin_x_nm, origin_y_nm),
                            rotation=0,
                            rotation_x=int(round(-float(rot[0]) * 1000.0)),
                            rotation_y=int(round(-float(rot[1]) * 1000.0)),
                            rotation_z=int(round(-float(rot[2]) * 1000.0)),
                            dz=_nm(off[2]),
                            side=side,
                            resolved_rotation_z=int(round(-float(rot[2]) * 1000.0)),
                        ),
                        projection=side,
                        colour="#808080",
                        opacity=body_opacity,
                        override_colour=False,
                    )
                )
            extruded_list = list(getattr(fp, "extruded_models", None) or ())
            if extruded_list:
                from ._extruded_outline import (
                    build_extruded_outline_regions_nm,
                    extruded_color_and_opacity,
                    extruded_z_span_nm,
                )

                for e_idx, em in enumerate(extruded_list):
                    if getattr(em, "hidden", None) is True:
                        continue
                    regions = build_extruded_outline_regions_nm(fp, em)
                    if not regions:
                        continue
                    min_z_nm, max_z_nm = extruded_z_span_nm(em)
                    hex_colour, ext_opacity = extruded_color_and_opacity(em)
                    em_rot = getattr(em, "rotate", (0.0, 0.0, 0.0)) or (0.0, 0.0, 0.0)
                    rot_z_mdeg = int(round(float(em_rot[2]) * 1000.0))
                    for part_idx, region in enumerate(regions):
                        body_id = f"body:{comp_id}:ext:{e_idx}:{part_idx}"
                        bodies.append(
                            FabBody(
                                id=body_id,
                                component=comp_id,
                                kind="extruded",
                                model_name=f"extruded:{getattr(em, 'layer', 'auto')}",
                                pose=FabBodyPose(
                                    origin=Coordinate2D(tx_nm, ty_nm),
                                    rotation=0,
                                    rotation_x=0,
                                    rotation_y=0,
                                    rotation_z=rot_z_mdeg,
                                    dz=min_z_nm,
                                    side=side,
                                    resolved_rotation_z=rot_z_mdeg,
                                ),
                                projection=side,
                                outline=region,
                                min_z=min_z_nm,
                                max_z=max_z_nm,
                                colour=hex_colour,
                                opacity=ext_opacity,
                                override_colour=True,
                            )
                        )
        self._models_cache = tuple(models_by_sha.values())
        self._bodies_cache = tuple(bodies)

    def models(self) -> tuple[FabModel, ...]:
        self._ensure_models_built()
        return self._models_cache or ()

    def bodies(self) -> tuple[FabBody, ...]:
        self._ensure_models_built()
        return self._bodies_cache or ()

    def model_bytes(self, model_id: str) -> bytes | None:
        self._ensure_models_built()
        return self._model_bytes_map.get(model_id)

    def body_scale(self, body_id: str) -> tuple[float, float, float]:
        """Return ``(sx, sy, sz)`` scale for a KiCad 3D body (unit by default)."""
        self._ensure_models_built()
        return self._body_scales_map.get(body_id, (1.0, 1.0, 1.0))

    def body_model_path(self, body_id: str) -> str | None:
        """Return the raw KiCad ``(model "<path>")`` string for ``body_id``, if known."""
        self._ensure_models_built()
        return self._body_model_paths_map.get(body_id)

    def layer_key_for_kicad(self, layer_name: str) -> str | None:
        """Resolve a KiCad layer name (e.g. ``F.Cu``, ``F.SilkS``) to its canonical FabView key."""
        return self._kicad_to_fab.get(layer_name.strip())

    def is_designator_source(self, source: object) -> bool:
        """Return True when ``source`` belongs to a footprint Reference designator text item."""
        self._ensure_items_built()
        return isinstance(source, str) and source in self._designator_sources

    def custom_pad_role(self, source: object) -> str | None:
        """Return the pad role (``smd_pad``, ``plated_pad``, ``non_plated_pad``) for custom pad primitives."""
        self._ensure_items_built()
        return self._custom_pad_roles.get(source) if isinstance(source, str) else None

    def cutout_source_metadata(self) -> tuple[tuple[tuple[str, ...], tuple[str, ...]], ...]:
        """Return ``(sorted_kinds, unique_uuids)`` per profile cutout in ``profile().cutouts`` order."""
        self.profile()
        return self._cutout_source_meta

    def nets(self) -> tuple[FabNet, ...]:
        return tuple(
            FabNet(name=str(n.name), classes=())
            for n in (self._pcb.nets or ())
            if str(n.name or "").strip()
        )

    def stackup(self) -> FabStackup:
        rows: list[FabStackRow] = []
        pcb_stackup = getattr(self._pcb, "stackup", None)
        authored_layers = list(getattr(pcb_stackup, "layers", None) or ()) if pcb_stackup else []
        if authored_layers:
            diel_idx = 0
            for idx, sl in enumerate(authored_layers, start=1):
                tn = str(getattr(sl, "type_name", "") or "").strip().lower()
                name = str(getattr(sl, "name", "") or "").strip()
                sublayers = list(getattr(sl, "sublayers", None) or ())
                primary_th = float(getattr(sl, "thickness", 0.0) or 0.0)
                total_th_mm = primary_th + sum(float(getattr(sub, "thickness", 0.0) or 0.0) for sub in sublayers)
                th_nm = max(0, _nm(total_th_mm))

                # Effective dielectric parameters across multi-ply addsublayer groups
                ply_specs = [
                    (
                        primary_th,
                        getattr(sl, "epsilon_r", None),
                        getattr(sl, "loss_tangent", None),
                    ),
                    *[
                        (
                            float(getattr(sub, "thickness", 0.0) or 0.0),
                            getattr(sub, "epsilon_r", None),
                            getattr(sub, "loss_tangent", None),
                        )
                        for sub in sublayers
                    ],
                ]
                eps_vals = [(t, float(e)) for t, e, _ in ply_specs if e is not None and float(e) > 0.0]
                lt_vals = [(t, float(lt)) for t, _, lt in ply_specs if lt is not None and float(lt) >= 0.0]
                eff_eps: float | None = None
                if eps_vals:
                    w_sum = sum(t for t, _ in eps_vals if t > 0.0)
                    if w_sum > 0.0:
                        # Series-capacitor effective Dk for stacked dielectric plies: sum(t) / sum(t / eps)
                        eff_eps = w_sum / sum(t / e for t, e in eps_vals if t > 0.0)
                    else:
                        eff_eps = eps_vals[0][1]
                eff_lt: float | None = None
                if lt_vals:
                    w_sum = sum(t for t, _ in lt_vals if t > 0.0)
                    eff_lt = (
                        sum(t * lt for t, lt in lt_vals if t > 0.0) / w_sum
                        if w_sum > 0.0
                        else lt_vals[0][1]
                    )

                kind: FabStackRowKind
                layer_key: str | Any = UNSET
                dielectric: FabDielectric | Any = UNSET
                if tn == "copper":
                    kind = "copper"
                    layer_key = _kicad_layer_to_fab_key(name, self._copper_stack) or name
                    if th_nm <= 0:
                        th_nm = 35_000
                elif tn in ("core", "prepreg"):
                    kind = "dielectric"
                    diel_idx += 1
                    layer_key = f"DIELECTRIC{diel_idx}"
                    d_type: FabDielectricType = "core" if tn == "core" else "prepreg"
                    if eff_eps is not None or eff_lt is not None:
                        dielectric = FabDielectric(
                            type=d_type,
                            constant=eff_eps if eff_eps is not None else 4.5,
                            loss_tangent=eff_lt if eff_lt is not None else 0.02,
                        )
                elif "solder mask" in tn or tn == "soldermask":
                    kind = "solder_mask"
                    layer_key = _kicad_layer_to_fab_key(name, self._copper_stack) or UNSET
                    if eff_eps is not None or eff_lt is not None:
                        dielectric = FabDielectric(
                            type="surface_material",
                            constant=eff_eps if eff_eps is not None else 3.8,
                            loss_tangent=eff_lt if eff_lt is not None else 0.02,
                        )
                elif "silk" in tn:
                    kind = "overlay"
                    layer_key = _kicad_layer_to_fab_key(name, self._copper_stack) or UNSET
                elif "paste" in tn:
                    kind = "paste"
                    layer_key = _kicad_layer_to_fab_key(name, self._copper_stack) or UNSET
                else:
                    kind = "dielectric"
                    diel_idx += 1
                    layer_key = f"DIELECTRIC{diel_idx}"
                    if eff_eps is not None or eff_lt is not None:
                        dielectric = FabDielectric(
                            type="none",
                            constant=eff_eps if eff_eps is not None else 4.5,
                            loss_tangent=eff_lt if eff_lt is not None else 0.02,
                        )

                mat = getattr(sl, "material", None)
                row_colour = _normalize_kicad_stackup_colour(getattr(sl, "color", None))
                rows.append(
                    FabStackRow(
                        id=f"row-{idx}",
                        name=name or f"Row {idx}",
                        kind=kind,
                        layer_key=layer_key,
                        thickness=th_nm,
                        material=str(mat) if mat else UNSET,
                        dielectric=dielectric,
                        colour=row_colour if row_colour is not None else UNSET,
                    )
                )
        else:
            for idx, kname in enumerate(self._copper_stack):
                fab_key = _kicad_layer_to_fab_key(kname, self._copper_stack) or kname
                rows.append(
                    FabStackRow(
                        id=f"row-cu-{idx + 1}",
                        name=kname,
                        kind="copper",
                        layer_key=fab_key,
                        thickness=35_000,
                    )
                )
        total_mm = float(getattr(self._pcb, "thickness", 0.0) or 0.0)
        if total_mm <= 0.0 and rows:
            total_mm = sum(r.thickness for r in rows) / 1_000_000.0
        if total_mm <= 0.0:
            total_mm = 1.6
        return FabStackup(thickness=_nm(total_mm), rows=tuple(rows), substacks=())

    def appearance(self) -> FabAppearance:
        """Return board surface/material colours parsed from KiCad's stackup."""
        top_mask: FabColour | UnsetType = UNSET
        bot_mask: FabColour | UnsetType = UNSET
        top_silk: FabColour | UnsetType = UNSET
        bot_silk: FabColour | UnsetType = UNSET
        core_col: FabColour | UnsetType = UNSET
        prepreg_col: FabColour | UnsetType = UNSET
        for row in self.stackup().rows:
            if isinstance(row.colour, UnsetType) or not row.colour:
                continue
            key = "" if isinstance(row.layer_key, UnsetType) else str(row.layer_key)
            if row.kind == "solder_mask":
                fc = FabColour(colour=row.colour, opacity=0.85)
                if key == "TOPSOLDER" or "f.mask" in row.name.lower():
                    top_mask = fc
                elif key == "BOTTOMSOLDER" or "b.mask" in row.name.lower():
                    bot_mask = fc
            elif row.kind == "overlay":
                fc = FabColour(colour=row.colour, opacity=1.0)
                if key == "TOPOVERLAY" or "f.silk" in row.name.lower():
                    top_silk = fc
                elif key == "BOTTOMOVERLAY" or "b.silk" in row.name.lower():
                    bot_silk = fc
            elif row.kind == "dielectric":
                fc = FabColour(colour=row.colour, opacity=1.0)
                if not isinstance(row.dielectric, UnsetType) and row.dielectric.type == "prepreg":
                    if isinstance(prepreg_col, UnsetType):
                        prepreg_col = fc
                elif isinstance(core_col, UnsetType):
                    core_col = fc
        return FabAppearance(
            core=core_col,
            prepreg=prepreg_col,
            top_solder_mask=top_mask,
            bottom_solder_mask=bot_mask,
            top_silkscreen=top_silk,
            bottom_silkscreen=bot_silk,
        )

    def bom(self) -> tuple[FabBomLine, ...]:
        grouped: dict[tuple[str, str, str], list[str]] = defaultdict(list)
        for comp in self.components():
            if not comp.fitted or comp.kind in ("graphical", "standard_no_bom", "net_tie"):
                continue
            comment = "" if isinstance(comp.comment, type(UNSET)) else str(comp.comment)
            descr = "" if isinstance(comp.description, type(UNSET)) else str(comp.description)
            grouped[(comment, comp.footprint or "", descr)].append(comp.id)
        lines: list[FabBomLine] = []
        for idx, ((comment, fp_name, descr), comp_ids) in enumerate(sorted(grouped.items()), start=1):
            lines.append(
                FabBomLine(
                    id=f"bom.{idx}",
                    components=tuple(comp_ids),
                    quantity=len(comp_ids),
                    design_number=comment,
                    part_number=fp_name,
                    description=descr,
                    characteristics=(),
                    fitted=True,
                )
            )
        return tuple(lines)


def _via_tenting_open_sides(via: object, *, setup_tent: object = None) -> tuple[bool, bool]:
    """Return ``(open_front, open_back)`` solder-mask flags for a KiCad via.

    KiCad tents vias by default unless explicitly marked untented via modern
    ``FrontBackOptBool`` (``(tenting (front no) (back yes))``), inherited board
    ``(setup (tenting ...))`` defaults, or legacy token collections.
    """
    raw = getattr(via, "tenting", None)
    if isinstance(raw, (list, tuple, set, frozenset)):
        tented = {_enum_str(t).lower() for t in raw}
        return (
            "front" not in tented and "top" not in tented,
            "back" not in tented and "bottom" not in tented,
        )
    local_front = getattr(raw, "front", None) if raw is not None else None
    local_back = getattr(raw, "back", None) if raw is not None else None
    eff_front = local_front if local_front is not None else getattr(setup_tent, "front", None)
    eff_back = local_back if local_back is not None else getattr(setup_tent, "back", None)
    return (eff_front is False, eff_back is False)


def _front_back_any_true(val: object) -> bool:
    if val is None:
        return False
    if hasattr(val, "front") or hasattr(val, "back"):
        return getattr(val, "front", None) is True or getattr(val, "back", None) is True
    if isinstance(val, (list, tuple, set, frozenset)):
        tokens = {_enum_str(t).lower() for t in val} - {"", "none", "no", "false"}
        return bool(tokens)
    return bool(val)


def _via_protection(via: object) -> FabViaProtection | None:
    has_tenting = _front_back_any_true(getattr(via, "tenting", None))
    filling = bool(getattr(via, "filling", False))
    capping = bool(getattr(via, "capping", False))
    plugging = _front_back_any_true(getattr(via, "plugging", None))
    covering = _front_back_any_true(getattr(via, "covering", None))
    if not (has_tenting or filling or capping or plugging or covering):
        return None
    if capping and filling:
        ptype = "type_vii"
    elif filling:
        ptype = "type_v"
    elif plugging:
        ptype = "type_iii"
    elif covering:
        ptype = "type_ii"
    else:
        ptype = "type_i"
    return FabViaProtection(type=ptype)  # type: ignore[arg-type]


def _ring_to_shapely(ring: GeomRing2D) -> ShapelyPolygon | None:
    pts: list[tuple[float, float]] = []
    n = len(ring.points)
    if n < 2:
        return None
    for i in range(n):
        p0 = (float(ring.points[i][0]), float(ring.points[i][1]))
        p1 = (float(ring.points[(i + 1) % n][0]), float(ring.points[(i + 1) % n][1]))
        seg = ring.segs[i]
        pts.append(p0)
        if isinstance(seg, GeomPathSegmentCircularArc):
            cx, cy = float(seg.center.x), float(seg.center.y)
            r = math.hypot(p0[0] - cx, p0[1] - cy)
            if r > 1.0:
                a0 = math.atan2(p0[1] - cy, p0[0] - cx)
                a1 = math.atan2(p1[1] - cy, p1[0] - cx)
                if seg.direction == "ccw":
                    da = (a1 - a0) % math.tau
                    if da < 1e-9:
                        da = math.tau
                else:
                    da = -((a0 - a1) % math.tau)
                    if abs(da) < 1e-9:
                        da = -math.tau
                steps = max(4, int(math.ceil(abs(da) / (math.pi / 16.0))))
                for s in range(1, steps):
                    ang = a0 + da * (s / steps)
                    pts.append((cx + r * math.cos(ang), cy + r * math.sin(ang)))
    if len(pts) < 3:
        return None
    poly = ShapelyPolygon(pts)
    if not poly.is_valid:
        poly = poly.buffer(0)
    if isinstance(poly, ShapelyPolygon) and not poly.is_empty:
        return poly
    return None


__all__ = ["KiCadFabView"]
