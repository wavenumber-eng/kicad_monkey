"""Board occlusion for model illustrations: the board's material and its two masks.

``BoardVisibility`` is built once per board per command from the closed
Edge.Cuts loops (with nesting), slots as capsules, plated pad bores cut to the
pad's mask aperture, and through vias that are open only when untented at both
ends and not filled, capped, covered or plugged. Unknown policy stays closed.

Each view's illustration layer draws its copies through two luminance masks,
as Altium Cruncher does (``pcb_board_occlusion.py``): the board-occlusion mask
is white on material and the open-space mask is its complement. Each profile
loop is one even-odd path painted in depth order, and every open bore is
painted over them. The material polygon stays for the cheap skip tests.
"""

from __future__ import annotations

import math
from collections import Counter
from dataclasses import dataclass, field
from types import SimpleNamespace
from typing import Any
from xml.etree import ElementTree as ET

from shapely import affinity
from shapely.geometry import GeometryCollection, LineString, Point, Polygon, box
from shapely.ops import unary_union

from .kicad_cruncher_model_art import svg_element, svg_number
from .kicad_cruncher_pcb_svg_compositor import (
    _board_geometry_sampling,
    _edge_segment_adjacency,
    _owner_edge_cuts,
    _walk_segment_loop,
    edge_cut_owners,
)


def tag(value: Any) -> str:
    return str(getattr(value, "value", value))


def reference(footprint: Any) -> str:
    return next((p.value for p in footprint.properties if p.name == "Reference"), "?")


def reference_value(footprint: Any) -> str:
    """The footprint's Reference value; ``""`` when it has none."""
    return str(next((p.value for p in footprint.properties if p.name == "Reference"), "") or "")


def board_designators(pcb: Any) -> frozenset[str]:
    """The designators of the board's parts: every non-empty Reference value."""
    return frozenset(value for f in pcb.footprints if (value := reference_value(f)))


def mount_side(footprint: Any) -> str:
    return "bottom" if footprint.layer.startswith("B.") else "top"


def polygon_path(geometry: Any) -> str:
    if geometry.is_empty:
        return ""
    parts = [geometry] if geometry.geom_type == "Polygon" else list(geometry.geoms)
    result = []
    for polygon in parts:
        if polygon.geom_type != "Polygon":
            continue
        for ring in [polygon.exterior, *polygon.interiors]:
            result.append("M" + "L".join(f"{x:.9f} {y:.9f}" for x, y in ring.coords) + "Z")
    return "".join(result)


def capsule(width: float, height: float) -> Any:
    radius = min(width, height) / 2
    if not math.isfinite(radius) or radius <= 0:
        return GeometryCollection()
    half = abs(width - height) / 2
    points = [(-half, 0), (half, 0)] if width >= height else [(0, -half), (0, half)]
    return LineString(points).buffer(radius, quad_segs=24)


def place_pad(
    geometry: Any, footprint: Any, pad: Any, origin: tuple[float, float], *, drill: bool
) -> Any:
    """``geometry`` in pad coordinates placed on the canvas.

    The copper shape sits at the pad position plus the drill's ``offset``,
    turned with the pad (KiCad's ``PAD::ShapePos``); a ``drill`` hole, plated
    or not, sits at the pad position.
    """
    if not drill:
        geometry = affinity.translate(
            geometry, float(pad.drill_offset_x or 0), float(pad.drill_offset_y or 0)
        )
    geometry = affinity.rotate(
        geometry, -(float(pad.at_angle) - float(footprint.at_angle or 0)), origin=(0, 0)
    )
    geometry = affinity.translate(geometry, float(pad.at_x), float(pad.at_y))
    geometry = affinity.rotate(geometry, -float(footprint.at_angle or 0), origin=(0, 0))
    return affinity.translate(geometry, footprint.at_x - origin[0], footprint.at_y - origin[1])


def _mask_aperture(pcb: Any, footprint: Any, pad: Any, origin: tuple[float, float]) -> Any | None:
    layers = set(pad.layers)
    if not all(name in layers or "*.Mask" in layers for name in ["F.Mask", "B.Mask"]):
        return GeometryCollection()
    margin = pad.solder_mask_margin
    if margin is None:
        margin = footprint.solder_mask_margin
    if margin is None:
        margin = pcb.pad_to_mask_clearance
    w, h = pad.size_x + 2 * margin, pad.size_y + 2 * margin
    if w <= 0 or h <= 0:
        return GeometryCollection()
    shape = tag(pad.shape)
    if (
        getattr(pad, "padstack", None) is not None
        or pad.chamfer_ratio is not None
        or pad.chamfer_corners
    ):
        return None
    if shape == "circle":
        area = Point(0, 0).buffer(min(w, h) / 2, quad_segs=24)
    elif shape == "oval":
        area = capsule(w, h)
    elif shape == "rect":
        area = box(-w / 2, -h / 2, w / 2, h / 2)
    elif shape == "roundrect":
        radius = max(
            0,
            min(
                min(w, h) / 2,
                min(pad.size_x, pad.size_y)
                * (pad.roundrect_rratio if pad.roundrect_rratio is not None else 0.25)
                + margin,
            ),
        )
        area = (
            LineString(
                [(-w / 2 + radius, -h / 2 + radius), (w / 2 - radius, h / 2 - radius)]
            ).buffer(radius, quad_segs=24)
            if radius and (w / 2 - radius <= 1e-12 or h / 2 - radius <= 1e-12)
            else box(-w / 2 + radius, -h / 2 + radius, w / 2 - radius, h / 2 - radius).buffer(
                radius, quad_segs=24
            )
            if radius
            else box(-w / 2, -h / 2, w / 2, h / 2)
        )
    else:
        return None
    return place_pad(area, footprint, pad, origin, drill=False)


@dataclass(frozen=True)
class MaskShape:
    """One open bore as the masks paint it: a round bore is a circle."""

    tag: str
    attrs: tuple[tuple[str, str], ...]

    @classmethod
    def circle(cls, center: tuple[float, float], radius: float) -> MaskShape:
        x, y = center
        return cls(
            "circle", (("cx", svg_number(x)), ("cy", svg_number(y)), ("r", svg_number(radius)))
        )

    @classmethod
    def region(cls, geometry: Any) -> MaskShape:
        return cls("path", (("d", _region_path(geometry)), ("fill-rule", "evenodd")))

    def element(self, fill: str) -> ET.Element:
        return svg_element(self.tag, {**dict(self.attrs), "fill": fill})


def _ring_path(coords: Any) -> str:
    points = list(coords)
    if len(points) > 1 and points[0] == points[-1]:
        points = points[:-1]
    return "M" + "L".join(f"{svg_number(x)} {svg_number(y)}" for x, y in points) + "Z"


def _region_path(geometry: Any) -> str:
    parts = [geometry] if geometry.geom_type == "Polygon" else list(getattr(geometry, "geoms", []))
    return "".join(
        _ring_path(ring.coords)
        for polygon in parts
        if polygon.geom_type == "Polygon"
        for ring in [polygon.exterior, *polygon.interiors]
    )


def _bore_shape(bore: Any, center: tuple[float, float] | None, radius: float) -> MaskShape:
    return MaskShape.circle(center, radius) if center is not None else MaskShape.region(bore)


@dataclass
class BoardVisibility:
    domain: Any
    substrate: Any
    material: Any
    qualified: bool
    warnings: list[str]
    # The profile loops on the canvas with their nesting depth, outer first,
    # and the bores that open the board; the masks paint these.
    loops: list[tuple[list[tuple[float, float]], int]] = field(default_factory=list)
    open_bores: list[MaskShape] = field(default_factory=list)

    @classmethod
    def build(cls, pcb: Any, origin: tuple[float, float]) -> BoardVisibility:
        warnings: list[str] = []
        qualified = True
        loops: list[tuple[list[tuple[float, float]], int]] = []
        try:
            sampling = _board_geometry_sampling({})
            segments = []
            rings = []
            # The board's and every footprint's Edge.Cuts, as pcb-svg's board regions.
            for source, transform in edge_cut_owners(pcb):
                local, *closed = _owner_edge_cuts(source, transform, sampling=sampling)
                expected = sum(
                    1
                    for kind in [
                        "lines",
                        "arcs",
                        "curves",
                        "rects",
                        "circles",
                        "polys",
                        "ellipses",
                        "ellipse_arcs",
                    ]
                    for g in (getattr(source, "gr_" + kind, ()) or ())
                    if g.layer == "Edge.Cuts"
                    and not (
                        kind == "lines"
                        and math.hypot(
                            float(getattr(g, "end_x", 0.0)) - float(getattr(g, "start_x", 0.0)),
                            float(getattr(g, "end_y", 0.0)) - float(getattr(g, "start_y", 0.0)),
                        )
                        < 1.0e-3
                    )
                )
                if expected != len(local) + sum(len(regions) for regions in closed):
                    raise ValueError("unsupported/degenerate Edge.Cuts primitive")
                segments.extend(local)
                rings.extend(region for regions in closed for region in regions)
            degrees = Counter(
                key for segment in segments for key in [segment.start_key, segment.end_key]
            )
            if any(n != 2 for n in degrees.values()):
                raise ValueError("open/branching Edge.Cuts")
            adjacency = _edge_segment_adjacency(segments)
            visited = set()
            for index, segment in enumerate(segments):
                if index in visited:
                    continue
                points, _ids, _kinds, current, seen = _walk_segment_loop(
                    index, segment, segments, adjacency
                )
                visited.update(seen)
                if current != segment.start_key or len(points) < 3:
                    raise ValueError("incomplete Edge.Cuts loop")
                rings.append(SimpleNamespace(points=points))
            if not rings:
                raise ValueError("no closed Edge.Cuts")
            polygons = [
                Polygon([(x - origin[0], y - origin[1]) for x, y in r.points]) for r in rings
            ]
            if any(not p.is_valid or p.is_empty or p.area <= 0 for p in polygons):
                raise ValueError("invalid Edge.Cuts topology")
            def _loops_overlap(a: Polygon, b: Polygon) -> bool:
                return bool(
                    a.boundary.intersects(b.boundary)
                    or (a.intersects(b) and not a.contains(b) and not b.contains(a))
                )

            def _strictly_contains(outer_p: Polygon, inner_p: Polygon) -> bool:
                return bool(
                    outer_p.contains(inner_p)
                    and not outer_p.boundary.intersects(inner_p.boundary)
                )

            outer_indices = [
                i
                for i, poly in enumerate(polygons)
                if not any(
                    j != i and _strictly_contains(other, poly)
                    for j, other in enumerate(polygons)
                )
            ]
            outer_set = set(outer_indices)
            # Outermost contours must not touch or cross each other, and no interior
            # cutout may touch or cross an outermost boundary.
            for idx_pos, i in enumerate(outer_indices):
                for j in outer_indices[idx_pos + 1 :]:
                    if _loops_overlap(polygons[i], polygons[j]):
                        raise ValueError("intersecting Edge.Cuts")
            for i in range(len(polygons)):
                if i in outer_set:
                    continue
                for oi in outer_indices:
                    if _loops_overlap(polygons[i], polygons[oi]):
                        raise ValueError("intersecting Edge.Cuts")

            has_interior_overlap = any(
                _loops_overlap(polygons[i], polygons[j])
                for i in range(len(polygons))
                if i not in outer_set
                for j in range(i + 1, len(polygons))
                if j not in outer_set
            )
            if not has_interior_overlap:
                domain = GeometryCollection()
                for polygon in polygons:
                    domain = domain.symmetric_difference(polygon)
                depths = [
                    sum(1 for j, other in enumerate(polygons) if j != i and other.contains(polygon))
                    for i, polygon in enumerate(polygons)
                ]
                loops = [
                    ([(x, y) for x, y in polygons[i].exterior.coords], depths[i])
                    for i in sorted(range(len(polygons)), key=lambda i: depths[i])
                ]
            else:
                # Overlapping interior cutouts (e.g. crossing slot cutouts) cut their union
                # from their enclosing outer profile rather than toggling back to material.
                parts = []
                for oi in outer_indices:
                    outer_poly = polygons[oi]
                    interior = [
                        polygons[k]
                        for k in range(len(polygons))
                        if k not in outer_set and outer_poly.contains(polygons[k])
                    ]
                    cut = outer_poly.difference(unary_union(interior)) if interior else outer_poly
                    if not cut.is_empty:
                        parts.append(cut)
                domain = unary_union(parts) if parts else GeometryCollection()
                geoms = (
                    list(domain.geoms)
                    if hasattr(domain, "geoms")
                    else ([domain] if not domain.is_empty else [])
                )
                loops = []
                for geom in geoms:
                    if isinstance(geom, Polygon) and not geom.is_empty:
                        loops.append(([(x, y) for x, y in geom.exterior.coords], 0))
                        for hole in geom.interiors:
                            loops.append(([(x, y) for x, y in hole.coords], 1))
        except ValueError as exc:
            warnings.append(
                f"Physical visibility unqualified: {exc}; retain authored-side artwork only"
            )
            qualified = False
            domain = GeometryCollection()
            loops = []
        physical = []
        openings = []
        shapes: list[MaskShape] = []
        unknown_pad = False
        for f in pcb.footprints:
            for pad in f.pads:
                if tag(pad.pad_type) not in {"thru_hole", "np_thru_hole"} or pad.drill is None:
                    continue
                width = float(pad.drill_width or pad.drill)
                height = float(pad.drill_height or pad.drill)
                bore = place_pad(capsule(width, height), f, pad, origin, drill=True)
                center = None
                if width == height:
                    placed = place_pad(Point(0, 0), f, pad, origin, drill=True)
                    center = (placed.x, placed.y)
                physical.append(bore)
                if any(
                    getattr(pad, n, None) is not None
                    for n in [
                        "backdrill",
                        "tertiary_drill",
                        "front_post_machining",
                        "back_post_machining",
                    ]
                ):
                    unknown_pad = True
                    continue
                if tag(pad.pad_type) == "np_thru_hole":
                    openings.append(bore)
                    shapes.append(_bore_shape(bore, center, width / 2))
                    continue
                aperture = _mask_aperture(pcb, f, pad, origin)
                if aperture is None:
                    unknown_pad = True
                elif not aperture.is_empty:
                    opening = bore.intersection(aperture)
                    openings.append(opening)
                    if not opening.is_empty:
                        whole = center is not None and aperture.covers(bore)
                        shapes.append(_bore_shape(opening, center if whole else None, width / 2))
        from kicad_monkey import pcb_setup_tenting

        try:
            setup_tent = pcb_setup_tenting(pcb)
        except ValueError as exc:
            warnings.append(f"Unqualified via setup tenting: {exc}")
            setup_tent = None
        # Effective treatment setup facts come from the public source setup model.
        from kicad_monkey import pcb_setup_policy

        def setup_policy(name, side=None):
            try:
                return pcb_setup_policy(pcb, name, side)
            except ValueError as exc:
                warnings.append(f"Unqualified via setup {name}: {exc}")
                return True  # Unknown inherited closure cannot prove an opening.

        unknown_via = False
        for via in pcb.vias:
            center = (via.at_x - origin[0], via.at_y - origin[1])
            bore = Point(*center).buffer(via.drill / 2, quad_segs=24)
            if not all(n in via.layers or "*.Cu" in via.layers for n in ["F.Cu", "B.Cu"]):
                continue
            physical.append(bore)
            tent = []
            for side in ["front", "back"]:
                local = getattr(via.tenting, side, None)
                tent.append(local if local is not None else getattr(setup_tent, side, None))
            if any(v is None for v in tent):
                unknown_via = True
                continue
            if any(tent):
                continue
            closed = False
            for name in ["filling", "capping"]:
                local = getattr(via, name, None)
                closed |= bool(local if local is not None else setup_policy(name))
            for name in ["covering", "plugging"]:
                for side in ["front", "back"]:
                    local = getattr(getattr(via, name, None), side, None)
                    closed |= bool(local if local is not None else setup_policy(name, side))
            if closed or any(
                getattr(via, n, None) is not None
                for n in [
                    "backdrill",
                    "tertiary_drill",
                    "front_post_machining",
                    "back_post_machining",
                ]
            ):
                continue
            openings.append(bore)
            shapes.append(MaskShape.circle(center, via.drill / 2))
        if unknown_pad:
            warnings.append(
                "Unsupported pad mask/drilling policy: "
                "unqualified through-view openings remain closed"
            )
        if unknown_via:
            warnings.append(
                "Unspecified effective via tenting: unqualified through-view openings remain closed"
            )
        return cls(
            domain,
            domain.difference(unary_union(physical)),
            domain.difference(unary_union(openings)),
            qualified,
            warnings,
            loops,
            shapes,
        )

    def masks(
        self, side: str, extent: tuple[float, float, float, float]
    ) -> tuple[ET.Element, ET.Element]:
        """The view's ``board-occlusion`` mask and its ``open-space`` complement.

        ``extent`` is ``(x, y, width, height)`` on the canvas, the frame the
        copies are drawn in (before a bottom view's outer reflection).
        """
        x, y, width, height = (svg_number(value) for value in extent)
        frame = {
            "maskUnits": "userSpaceOnUse",
            "maskContentUnits": "userSpaceOnUse",
            "x": x,
            "y": y,
            "width": width,
            "height": height,
            "style": "mask-type:luminance",
            "color-interpolation": "sRGB",
        }
        board = svg_element("mask", {"id": f"illustration-{side}-board-occlusion", **frame})
        space = svg_element("mask", {"id": f"illustration-{side}-open-space", **frame})
        space.append(
            svg_element("rect", {"x": x, "y": y, "width": width, "height": height, "fill": "white"})
        )
        for points, depth in self.loops:
            path = _ring_path(points)
            even = depth % 2 == 0
            for mask, fill in ((board, even), (space, not even)):
                mask.append(
                    svg_element(
                        "path",
                        {"d": path, "fill": "white" if fill else "black", "fill-rule": "evenodd"},
                    )
                )
        for shape in self.open_bores:
            board.append(shape.element("black"))
            space.append(shape.element("white"))
        return board, space


__all__ = [
    "BoardVisibility",
    "MaskShape",
    "capsule",
    "mount_side",
    "place_pad",
    "polygon_path",
    "reference",
    "tag",
]
