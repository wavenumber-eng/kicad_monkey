"""KiCad v11 procedural extruded 3D body outline derivation (``GetExtrusionOutline``).

Mirrors KiCad's ``3d-viewer/3d_rendering/3d_placeholder_utils.cpp``:
- ``auto`` priority: ``CrtYd -> Fab -> SilkS -> pad_bbox``
- Explicit layer selection with automatic front/back flip for bottom footprints
- Closed shapes (rect, circle, poly, ellipse) + chained open shapes (0.02 mm epsilon)
  with stroked fallback when chaining does not close
- Courtyard ``-0.005 mm`` deflation
- ``ApplyExtrusionTransform``: ``rotate.z -> scale.x/y -> offset.x/y`` around footprint origin
"""

from __future__ import annotations

import math
from typing import Any, Sequence

from shapely.geometry import LineString, Polygon
from shapely.ops import unary_union

from kicad_monkey.geom.generated import (
    GeomPathSegmentLine,
    GeomPlanarRegion,
    GeomPoint2D,
    GeomRing2D,
)
from kicad_monkey.kicad_ellipse_math import sample_ellipse_points_mm

_MM_TO_NM = 1_000_000.0
_CHAIN_EPSILON_MM = 0.02
_CRTYD_DEFLATE_MM = 0.005

_DEFAULT_MATERIAL_COLORS: dict[str, tuple[float, float, float, float]] = {
    "plastic": (0.2, 0.2, 0.2, 1.0),
    "matte": (0.4, 0.4, 0.4, 1.0),
    "metal": (0.7, 0.7, 0.7, 1.0),
    "copper": (0.72, 0.45, 0.2, 1.0),
}


def extruded_color_and_opacity(em: Any) -> tuple[str, float]:
    """Return ``('#rrggbb', opacity)`` matching KiCad ``EXTRUDED_3D_BODY::GetDefaultColor``."""
    color = getattr(em, "color", None)
    if color is None:
        mat = str(getattr(em, "material", "plastic") or "plastic").lower()
        r, g, b, a = _DEFAULT_MATERIAL_COLORS.get(mat, _DEFAULT_MATERIAL_COLORS["plastic"])
    else:
        r, g, b, a = (float(color[0]), float(color[1]), float(color[2]), float(color[3]))
    ri = max(0, min(255, int(round(r * 255.0))))
    gi = max(0, min(255, int(round(g * 255.0))))
    bi = max(0, min(255, int(round(b * 255.0))))
    alpha = max(0.0, min(1.0, a))
    return (f"#{ri:02x}{gi:02x}{bi:02x}", alpha)


def extruded_z_span_nm(em: Any) -> tuple[int, int]:
    """Return ``(min_z_nm, max_z_nm)`` matching KiCad STEP/3D viewer extrusion heights."""
    off = getattr(em, "offset", (0.0, 0.0, 0.0)) or (0.0, 0.0, 0.0)
    scale = getattr(em, "scale", (1.0, 1.0, 1.0)) or (1.0, 1.0, 1.0)
    standoff_mm = float(getattr(em, "body_pcb_gap", 0.0) or 0.0) + float(off[2])
    overall_mm = float(getattr(em, "overall_height", 0.0) or 0.0)
    sz = float(scale[2]) if float(scale[2]) != 0.0 else 1.0
    thickness_mm = max(0.0, (overall_mm - float(getattr(em, "body_pcb_gap", 0.0) or 0.0)) * sz)
    min_z = int(round(standoff_mm * _MM_TO_NM))
    max_z = int(round((standoff_mm + thickness_mm) * _MM_TO_NM))
    return (min_z, max(min_z, max_z))


def _canonical_layer_name(name: str) -> str:
    if name == "F.Silkscreen":
        return "F.SilkS"
    if name == "B.Silkscreen":
        return "B.SilkS"
    return name


def _flip_fb_layer(name: str) -> str:
    if name.startswith("F."):
        return "B." + name[2:]
    if name.startswith("B."):
        return "F." + name[2:]
    return name


def _layer_matches(item_layer: Any, target: str) -> bool:
    if not item_layer:
        return False
    return _canonical_layer_name(str(item_layer)) == target


def _sample_three_point_arc_mm(
    sx: float,
    sy: float,
    mx: float,
    my: float,
    ex: float,
    ey: float,
    steps: int = 24,
) -> list[tuple[float, float]]:
    d = 2.0 * (sx * (my - ey) + mx * (ey - sy) + ex * (sy - my))
    if abs(d) < 1e-12:
        return [(sx, sy), (mx, my), (ex, ey)]
    s2 = sx * sx + sy * sy
    m2 = mx * mx + my * my
    e2 = ex * ex + ey * ey
    cx = (s2 * (my - ey) + m2 * (ey - sy) + e2 * (sy - my)) / d
    cy = (s2 * (ex - mx) + m2 * (sx - ex) + e2 * (mx - sx)) / d
    r = math.hypot(sx - cx, sy - cy)
    if r < 1e-9:
        return [(sx, sy), (ex, ey)]
    a0 = math.atan2(sy - cy, sx - cx)
    am = math.atan2(my - cy, mx - cx)
    a1 = math.atan2(ey - cy, ex - cx)

    def _norm(ang: float) -> float:
        while ang < 0.0:
            ang += math.tau
        while ang >= math.tau:
            ang -= math.tau
        return ang

    ccw_m = _norm(am - a0)
    ccw_1 = _norm(a1 - a0)
    sweep = ccw_1 if ccw_m <= ccw_1 else -(math.tau - ccw_1)
    n = max(4, min(steps, int(math.ceil(abs(sweep) / (math.pi / 16.0)))))
    pts: list[tuple[float, float]] = [(sx, sy)]
    for i in range(1, n):
        a = a0 + sweep * (i / n)
        pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    pts.append((ex, ey))
    return pts


def _sample_bezier_mm(pts: Sequence[tuple[float, float]], steps: int = 24) -> list[tuple[float, float]]:
    if len(pts) != 4:
        return list(pts)
    p0, p1, p2, p3 = pts
    out: list[tuple[float, float]] = [p0]
    for i in range(1, steps):
        t = i / steps
        mt = 1.0 - t
        b0 = mt * mt * mt
        b1 = 3.0 * mt * mt * t
        b2 = 3.0 * mt * t * t
        b3 = t * t * t
        out.append(
            (
                b0 * p0[0] + b1 * p1[0] + b2 * p2[0] + b3 * p3[0],
                b0 * p0[1] + b1 * p1[1] + b2 * p2[1] + b3 * p3[1],
            )
        )
    out.append(p3)
    return out


def _stroke_width_mm(item: Any) -> float:
    stroke = getattr(item, "stroke", None)
    if stroke is not None and getattr(stroke, "width", None) is not None:
        return max(0.01, float(stroke.width))
    w = getattr(item, "width", None)
    if w is not None:
        return max(0.01, float(w))
    return 0.1


def _chain_open_polylines(
    segments: list[list[tuple[float, float]]],
    epsilon: float = _CHAIN_EPSILON_MM,
) -> list[Polygon]:
    remaining = [list(seg) for seg in segments if len(seg) >= 2]
    polys: list[Polygon] = []
    while remaining:
        chain = remaining.pop(0)
        progressed = True
        while progressed:
            progressed = False
            if len(chain) >= 3 and math.hypot(chain[0][0] - chain[-1][0], chain[0][1] - chain[-1][1]) <= epsilon:
                break
            best_idx = -1
            best_rev = False
            best_dist = epsilon
            end_pt = chain[-1]
            for idx, cand in enumerate(remaining):
                d_start = math.hypot(cand[0][0] - end_pt[0], cand[0][1] - end_pt[1])
                if d_start <= best_dist:
                    best_dist = d_start
                    best_idx = idx
                    best_rev = False
                d_end = math.hypot(cand[-1][0] - end_pt[0], cand[-1][1] - end_pt[1])
                if d_end <= best_dist:
                    best_dist = d_end
                    best_idx = idx
                    best_rev = True
            if best_idx >= 0:
                nxt = remaining.pop(best_idx)
                if best_rev:
                    nxt.reverse()
                chain.extend(nxt[1:])
                progressed = True
        if len(chain) >= 3 and math.hypot(chain[0][0] - chain[-1][0], chain[0][1] - chain[-1][1]) <= epsilon:
            ring = list(chain)
            if ring[0] != ring[-1]:
                ring.append(ring[0])
            poly = Polygon(ring)
            if not poly.is_valid:
                poly = poly.buffer(0.0)
            if not poly.is_empty and poly.area > 1e-9:
                if isinstance(poly, Polygon):
                    polys.append(poly)
                else:
                    polys.extend(
                        g for g in getattr(poly, "geoms", ()) if isinstance(g, Polygon) and g.area > 1e-9
                    )
    return polys


def _extract_layer_polygons_local_mm(fp: Any, target_layer: str) -> list[Polygon]:
    closed_polys: list[Polygon] = []
    open_segs: list[tuple[list[tuple[float, float]], float]] = []

    for r in getattr(fp, "fp_rects", None) or ():
        if not _layer_matches(getattr(r, "layer", None), target_layer):
            continue
        x0, y0 = float(r.start_x), float(r.start_y)
        x1, y1 = float(r.end_x), float(r.end_y)
        poly = Polygon([(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)])
        if poly.area > 1e-9:
            closed_polys.append(poly)

    for c in getattr(fp, "fp_circles", None) or ():
        if not _layer_matches(getattr(c, "layer", None), target_layer):
            continue
        cx, cy = float(c.center_x), float(c.center_y)
        rad = math.hypot(float(c.end_x) - cx, float(c.end_y) - cy)
        if rad > 1e-6:
            pts = [
                (cx + rad * math.cos(math.tau * i / 48), cy + rad * math.sin(math.tau * i / 48))
                for i in range(48)
            ]
            pts.append(pts[0])
            closed_polys.append(Polygon(pts))

    for p in getattr(fp, "fp_polys", None) or ():
        if not _layer_matches(getattr(p, "layer", None), target_layer):
            continue
        raw_pts = [(float(pt[0]), float(pt[1])) for pt in (getattr(p, "pts", None) or ())]
        if len(raw_pts) >= 3:
            if raw_pts[0] != raw_pts[-1]:
                raw_pts.append(raw_pts[0])
            poly = Polygon(raw_pts)
            if not poly.is_valid:
                poly = poly.buffer(0.0)
            if not poly.is_empty and poly.area > 1e-9:
                if isinstance(poly, Polygon):
                    closed_polys.append(poly)
                else:
                    closed_polys.extend(
                        g for g in getattr(poly, "geoms", ()) if isinstance(g, Polygon) and g.area > 1e-9
                    )

    for el in getattr(fp, "fp_ellipses", None) or ():
        if not _layer_matches(getattr(el, "layer", None), target_layer):
            continue
        pts = sample_ellipse_points_mm(
            el.center_x,
            el.center_y,
            el.major_radius,
            el.minor_radius,
            el.rotation_angle,
        )
        if len(pts) >= 3:
            poly = Polygon(pts)
            if not poly.is_valid:
                poly = poly.buffer(0.0)
            if not poly.is_empty and poly.area > 1e-9 and isinstance(poly, Polygon):
                closed_polys.append(poly)

    for ln in getattr(fp, "fp_lines", None) or ():
        if not _layer_matches(getattr(ln, "layer", None), target_layer):
            continue
        open_segs.append(
            ([(float(ln.start_x), float(ln.start_y)), (float(ln.end_x), float(ln.end_y))], _stroke_width_mm(ln))
        )

    for arc in getattr(fp, "fp_arcs", None) or ():
        if not _layer_matches(getattr(arc, "layer", None), target_layer):
            continue
        pts = _sample_three_point_arc_mm(
            float(arc.start_x),
            float(arc.start_y),
            float(arc.mid_x),
            float(arc.mid_y),
            float(arc.end_x),
            float(arc.end_y),
        )
        open_segs.append((pts, _stroke_width_mm(arc)))

    for cv in getattr(fp, "fp_curves", None) or ():
        if not _layer_matches(getattr(cv, "layer", None), target_layer):
            continue
        raw_pts = [(float(pt[0]), float(pt[1])) for pt in (getattr(cv, "pts", None) or ())]
        if len(raw_pts) >= 2:
            open_segs.append((_sample_bezier_mm(raw_pts), _stroke_width_mm(cv)))

    for ea in getattr(fp, "fp_ellipse_arcs", None) or ():
        if not _layer_matches(getattr(ea, "layer", None), target_layer):
            continue
        pts = sample_ellipse_points_mm(
            ea.center_x,
            ea.center_y,
            ea.major_radius,
            ea.minor_radius,
            ea.rotation_angle,
            start_deg=ea.start_angle,
            end_deg=ea.end_angle,
            close=False,
        )
        if len(pts) >= 2:
            open_segs.append((pts, _stroke_width_mm(ea)))

    if open_segs:
        chained = _chain_open_polylines([seg for seg, _ in open_segs])
        if chained:
            closed_polys.extend(chained)
        elif target_layer not in ("F.CrtYd", "B.CrtYd"):
            for seg, width in open_segs:
                buf = LineString(seg).buffer(max(width, 0.05) * 0.5, resolution=4)
                if not buf.is_empty and buf.area > 1e-9:
                    if isinstance(buf, Polygon):
                        closed_polys.append(buf)
                    else:
                        closed_polys.extend(
                            g for g in getattr(buf, "geoms", ()) if isinstance(g, Polygon) and g.area > 1e-9
                        )

    if not closed_polys:
        return []

    merged = unary_union(closed_polys)
    if target_layer in ("F.CrtYd", "B.CrtYd"):
        deflated = merged.buffer(-_CRTYD_DEFLATE_MM)
        if not deflated.is_empty and deflated.area > 1e-9:
            merged = deflated
    if isinstance(merged, Polygon):
        return [merged] if merged.area > 1e-9 else []
    return [g for g in getattr(merged, "geoms", ()) if isinstance(g, Polygon) and g.area > 1e-9]


def _build_pad_bbox_local_mm(fp: Any) -> list[Polygon]:
    min_x = math.inf
    min_y = math.inf
    max_x = -math.inf
    max_y = -math.inf

    for pad in getattr(fp, "pads", None) or ():
        px = float(getattr(pad, "at_x", 0.0) or 0.0)
        py = float(getattr(pad, "at_y", 0.0) or 0.0)
        sx = abs(float(getattr(pad, "size_x", 0.0) or 0.0)) * 0.5
        sy = abs(float(getattr(pad, "size_y", 0.0) or 0.0)) * 0.5
        min_x = min(min_x, px - sx)
        min_y = min(min_y, py - sy)
        max_x = max(max_x, px + sx)
        max_y = max(max_y, py + sy)

    if not math.isfinite(min_x) or max_x <= min_x or max_y <= min_y:
        for layer_name in ("F.Fab", "B.Fab", "F.CrtYd", "B.CrtYd", "F.SilkS", "B.SilkS"):
            for poly in _extract_layer_polygons_local_mm(fp, layer_name):
                x0, y0, x1, y1 = poly.bounds
                min_x = min(min_x, x0)
                min_y = min(min_y, y0)
                max_x = max(max_x, x1)
                max_y = max(max_y, y1)

    if not math.isfinite(min_x) or max_x <= min_x or max_y <= min_y:
        return []
    return [Polygon([(min_x, min_y), (max_x, min_y), (max_x, max_y), (min_x, max_y), (min_x, min_y)])]


def _transform_local_to_board_up_nm(
    lx: float,
    ly: float,
    fp_x: float,
    fp_y: float,
    fp_angle_deg: float,
    ext_rot_z_deg: float,
    ext_scale_x: float,
    ext_scale_y: float,
    ext_off_x: float,
    ext_off_y: float,
) -> tuple[float, float]:
    # Step 1: footprint-local Y-down -> board Y-down relative to fp origin
    rad_fp = math.radians(fp_angle_deg)
    c_fp, s_fp = math.cos(rad_fp), math.sin(rad_fp)
    dx = lx * c_fp + ly * s_fp
    dy = -lx * s_fp + ly * c_fp
    # Step 2: ApplyExtrusionTransform rotate.z around fp origin (Y-down CCW = same as RotatePoint)
    if ext_rot_z_deg != 0.0:
        rad_rz = math.radians(ext_rot_z_deg)
        c_rz, s_rz = math.cos(rad_rz), math.sin(rad_rz)
        dx, dy = (dx * c_rz + dy * s_rz, -dx * s_rz + dy * c_rz)
    # Step 3: scale.x / scale.y around fp origin
    dx *= ext_scale_x
    dy *= ext_scale_y
    # Step 4: translate by fp origin + offset.x/y, then convert Y-down mm -> Y-up nm
    bx = fp_x + dx + ext_off_x
    by = fp_y + dy + ext_off_y
    return (bx * _MM_TO_NM, -by * _MM_TO_NM)


def _ring_coords_to_geom_ring(coords: Sequence[tuple[float, float]], *, ccw: bool) -> GeomRing2D | None:
    pts: list[tuple[int, int]] = []
    for x, y in coords:
        pt = (int(round(x)), int(round(y)))
        if not pts or pts[-1] != pt:
            pts.append(pt)
    if len(pts) > 1 and pts[0] == pts[-1]:
        pts.pop()
    if len(pts) < 3:
        return None
    area2 = 0.0
    prev = pts[-1]
    for cur in pts:
        area2 += prev[0] * cur[1] - cur[0] * prev[1]
        prev = cur
    if abs(area2) < 1.0:
        return None
    if (area2 > 0.0) != ccw:
        pts.reverse()
    return GeomRing2D(
        points=[GeomPoint2D(x=p[0], y=p[1]) for p in pts],
        segs=[GeomPathSegmentLine() for _ in pts],
    )


def build_extruded_outline_regions_nm(fp: Any, em: Any) -> list[GeomPlanarRegion]:
    """Derive board-space (+Y up, nm) ``GeomPlanarRegion`` islands for a KiCad v11 ``ExtrudedModel``."""
    is_back = str(getattr(fp, "layer", "") or "").startswith("B.")
    raw_layer = str(getattr(em, "layer", "auto") or "auto").strip()

    local_polys: list[Polygon] = []
    if raw_layer == "pad_bbox":
        local_polys = _build_pad_bbox_local_mm(fp)
    elif raw_layer in ("", "auto"):
        candidates = (
            ("B.CrtYd", "B.Fab", "B.SilkS") if is_back else ("F.CrtYd", "F.Fab", "F.SilkS")
        )
        for cand in candidates:
            local_polys = _extract_layer_polygons_local_mm(fp, cand)
            if local_polys:
                break
        if not local_polys:
            local_polys = _build_pad_bbox_local_mm(fp)
    else:
        canon = _canonical_layer_name(raw_layer)
        if is_back and canon in ("F.CrtYd", "F.Fab", "F.SilkS"):
            canon = _flip_fb_layer(canon)
        elif not is_back and canon in ("B.CrtYd", "B.Fab", "B.SilkS"):
            canon = _flip_fb_layer(canon)
        local_polys = _extract_layer_polygons_local_mm(fp, canon)

    if not local_polys:
        return []

    fp_x = float(getattr(fp, "at_x", 0.0) or 0.0)
    fp_y = float(getattr(fp, "at_y", 0.0) or 0.0)
    fp_angle = float(getattr(fp, "at_angle", 0.0) or 0.0)
    off = getattr(em, "offset", (0.0, 0.0, 0.0)) or (0.0, 0.0, 0.0)
    rot = getattr(em, "rotate", (0.0, 0.0, 0.0)) or (0.0, 0.0, 0.0)
    scale = getattr(em, "scale", (1.0, 1.0, 1.0)) or (1.0, 1.0, 1.0)
    sx = 1.0 if float(scale[0]) == 0.0 else float(scale[0])
    sy = 1.0 if float(scale[1]) == 0.0 else float(scale[1])
    rz = float(rot[2])
    ox, oy = float(off[0]), float(off[1])

    def _xform_ring(ring_coords: Sequence[tuple[float, float]]) -> list[tuple[float, float]]:
        return [
            _transform_local_to_board_up_nm(lx, ly, fp_x, fp_y, fp_angle, rz, sx, sy, ox, oy)
            for lx, ly in ring_coords
        ]

    board_polys: list[Polygon] = []
    for lp in local_polys:
        ext = _xform_ring(lp.exterior.coords)
        holes = [_xform_ring(h.coords) for h in lp.interiors]
        bp = Polygon(ext, holes)
        if not bp.is_valid:
            bp = bp.buffer(0.0)
        if not bp.is_empty and bp.area > 1.0:
            if isinstance(bp, Polygon):
                board_polys.append(bp)
            else:
                board_polys.extend(
                    g for g in getattr(bp, "geoms", ()) if isinstance(g, Polygon) and g.area > 1.0
                )

    if not board_polys:
        return []

    merged = unary_union(board_polys)
    final_polys = (
        [merged]
        if isinstance(merged, Polygon)
        else [g for g in getattr(merged, "geoms", ()) if isinstance(g, Polygon) and g.area > 1.0]
    )

    regions: list[GeomPlanarRegion] = []
    for poly in final_polys:
        outer = _ring_coords_to_geom_ring(poly.exterior.coords, ccw=True)
        if outer is None:
            continue
        hole_rings: list[GeomRing2D] = []
        for interior in poly.interiors:
            hr = _ring_coords_to_geom_ring(interior.coords, ccw=False)
            if hr is not None:
                hole_rings.append(hr)
        regions.append(
            GeomPlanarRegion(outer=outer, holes=hole_rings) if hole_rings else GeomPlanarRegion(outer=outer)
        )
    return regions
