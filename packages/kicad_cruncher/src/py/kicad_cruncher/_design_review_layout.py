"""SVG-space layout index (``<Sheet>.layout.json``) for KiCad schematic SVGs.

Extracts component, net, and note bounding boxes directly in the SVG's own
Y-down ``viewBox`` coordinate space so review agents can crop or highlight any
sub-circuit without parsing full schematic models or flipping axes.
"""

from __future__ import annotations

import math
import re
import xml.etree.ElementTree as ET
from collections import defaultdict
from collections.abc import Mapping, Sequence
from typing import Any

from ._design_review_summary import designator_sort_key

SCHEMATIC_LAYOUT_SCHEMA = "kicad_cruncher.schematic_page_layout.a0"

_NUMBER_RE = re.compile(r"[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?")
_PATH_TOKEN_RE = re.compile(r"[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?")


def _local_tag(tag: str) -> str:
    return tag.rsplit("}", 1)[-1] if "}" in tag else tag


def _round2(value: float) -> float:
    return round(float(value), 2)


def _float_attr(elem: ET.Element, name: str) -> float | None:
    raw = elem.get(name)
    if raw is None:
        return None
    try:
        return float(raw)
    except ValueError:
        return None


def _parse_view_box(root: ET.Element) -> list[float]:
    raw = root.get("viewBox") or ""
    nums = [float(tok) for tok in _NUMBER_RE.findall(raw)]
    if len(nums) >= 4:
        return [_round2(nums[0]), _round2(nums[1]), _round2(nums[2]), _round2(nums[3])]
    return [0.0, 0.0, 0.0, 0.0]


def _path_bbox(d: str) -> tuple[float, float, float, float] | None:
    tokens = _PATH_TOKEN_RE.findall(d)
    if not tokens:
        return None
    xs: list[float] = []
    ys: list[float] = []
    cmd = ""
    cx = 0.0
    cy = 0.0
    sx = 0.0
    sy = 0.0
    i = 0

    def next_f() -> float | None:
        nonlocal i
        if i >= len(tokens):
            return None
        try:
            val = float(tokens[i])
        except ValueError:
            return None
        i += 1
        return val

    while i < len(tokens):
        tok = tokens[i]
        if tok.isalpha():
            cmd = tok
            i += 1
            if cmd in {"Z", "z"}:
                cx, cy = sx, sy
            continue
        if not cmd:
            i += 1
            continue
        if cmd in {"M", "m", "L", "l", "T", "t"}:
            x = next_f()
            y = next_f()
            if x is None or y is None:
                break
            if cmd.islower():
                cx += x
                cy += y
            else:
                cx, cy = x, y
            if cmd in {"M", "m"}:
                sx, sy = cx, cy
                cmd = "l" if cmd == "m" else "L"
            xs.append(cx)
            ys.append(cy)
        elif cmd in {"H", "h"}:
            x = next_f()
            if x is None:
                break
            cx = cx + x if cmd == "h" else x
            xs.append(cx)
            ys.append(cy)
        elif cmd in {"V", "v"}:
            y = next_f()
            if y is None:
                break
            cy = cy + y if cmd == "v" else y
            xs.append(cx)
            ys.append(cy)
        elif cmd in {"C", "c"}:
            vals = [next_f() for _ in range(6)]
            if any(v is None for v in vals):
                break
            x1, y1, x2, y2, x, y = (float(v) for v in vals)  # type: ignore[arg-type]
            if cmd == "c":
                xs.extend((cx + x1, cx + x2, cx + x))
                ys.extend((cy + y1, cy + y2, cy + y))
                cx += x
                cy += y
            else:
                xs.extend((x1, x2, x))
                ys.extend((y1, y2, y))
                cx, cy = x, y
        elif cmd in {"S", "s", "Q", "q"}:
            vals = [next_f() for _ in range(4)]
            if any(v is None for v in vals):
                break
            x1, y1, x, y = (float(v) for v in vals)  # type: ignore[arg-type]
            if cmd.islower():
                xs.extend((cx + x1, cx + x))
                ys.extend((cy + y1, cy + y))
                cx += x
                cy += y
            else:
                xs.extend((x1, x))
                ys.extend((y1, y))
                cx, cy = x, y
        elif cmd in {"A", "a"}:
            vals = [next_f() for _ in range(7)]
            if any(v is None for v in vals):
                break
            rx, ry, _rot, _large, _sweep, x, y = (float(v) for v in vals)  # type: ignore[arg-type]
            nx = cx + x if cmd == "a" else x
            ny = cy + y if cmd == "a" else y
            xs.extend((cx, nx, (cx + nx) * 0.5 - abs(rx) * 0.25, (cx + nx) * 0.5 + abs(rx) * 0.25))
            ys.extend((cy, ny, (cy + ny) * 0.5 - abs(ry) * 0.25, (cy + ny) * 0.5 + abs(ry) * 0.25))
            cx, cy = nx, ny
        else:
            i += 1

    if not xs or not ys:
        return None
    return (min(xs), min(ys), max(xs), max(ys))


def _element_own_bbox(elem: ET.Element) -> tuple[float, float, float, float] | None:
    tag = _local_tag(elem.tag)
    if tag == "rect":
        x = _float_attr(elem, "x") or 0.0
        y = _float_attr(elem, "y") or 0.0
        w = _float_attr(elem, "width") or 0.0
        h = _float_attr(elem, "height") or 0.0
        return (min(x, x + w), min(y, y + h), max(x, x + w), max(y, y + h))
    if tag == "circle":
        cx = _float_attr(elem, "cx")
        cy = _float_attr(elem, "cy")
        r = abs(_float_attr(elem, "r") or 0.0)
        if cx is None or cy is None:
            return None
        return (cx - r, cy - r, cx + r, cy + r)
    if tag == "ellipse":
        cx = _float_attr(elem, "cx")
        cy = _float_attr(elem, "cy")
        rx = abs(_float_attr(elem, "rx") or 0.0)
        ry = abs(_float_attr(elem, "ry") or 0.0)
        if cx is None or cy is None:
            return None
        return (cx - rx, cy - ry, cx + rx, cy + ry)
    if tag == "line":
        x1 = _float_attr(elem, "x1")
        y1 = _float_attr(elem, "y1")
        x2 = _float_attr(elem, "x2")
        y2 = _float_attr(elem, "y2")
        if None in (x1, y1, x2, y2):
            return None
        return (min(x1, x2), min(y1, y2), max(x1, x2), max(y1, y2))  # type: ignore[type-var]
    if tag in {"polyline", "polygon"}:
        nums = [float(tok) for tok in _NUMBER_RE.findall(elem.get("points") or "")]
        if len(nums) < 2:
            return None
        xs = nums[0::2]
        ys = nums[1::2]
        return (min(xs), min(ys), max(xs), max(ys))
    if tag == "path":
        return _path_bbox(elem.get("d") or "")
    if tag == "text":
        x = _float_attr(elem, "x")
        y = _float_attr(elem, "y")
        if x is None or y is None:
            return None
        text_len = max(1, len((elem.text or "").strip()))
        size = _float_attr(elem, "font-size") or 1.27
        est_w = text_len * size * 0.6
        return (x, y - size, x + est_w, y)
    return None


def _merge_extents(
    a: tuple[float, float, float, float] | None,
    b: tuple[float, float, float, float] | None,
) -> tuple[float, float, float, float] | None:
    if a is None:
        return b
    if b is None:
        return a
    return (min(a[0], b[0]), min(a[1], b[1]), max(a[2], b[2]), max(a[3], b[3]))


def _extents_to_xywh(ext: tuple[float, float, float, float]) -> list[float]:
    return [_round2(ext[0]), _round2(ext[1]), _round2(max(0.0, ext[2] - ext[0])), _round2(max(0.0, ext[3] - ext[1]))]


def _union_xywh(boxes: Sequence[Sequence[float]]) -> list[float] | None:
    if not boxes:
        return None
    min_x = min(b[0] for b in boxes)
    min_y = min(b[1] for b in boxes)
    max_x = max(b[0] + b[2] for b in boxes)
    max_y = max(b[1] + b[3] for b in boxes)
    return [_round2(min_x), _round2(min_y), _round2(max_x - min_x), _round2(max_y - min_y)]


def _bbox_distance(a: Sequence[float], b: Sequence[float]) -> float:
    ax0, ay0, ax1, ay1 = a[0], a[1], a[0] + a[2], a[1] + a[3]
    bx0, by0, bx1, by1 = b[0], b[1], b[0] + b[2], b[1] + b[3]
    dx = max(0.0, bx0 - ax1, ax0 - bx1)
    dy = max(0.0, by0 - ay1, ay0 - by1)
    return math.hypot(dx, dy)


def _walk_svg_extents(
    elem: ET.Element,
    comp_boxes: dict[str, list[tuple[str, list[float]]]],
    net_boxes: dict[str, list[tuple[str, list[float]]]],
    uid_boxes: dict[str, list[float]],
) -> tuple[float, float, float, float] | None:
    ext = _element_own_bbox(elem)
    for child in elem:
        if _local_tag(child.tag) in {"defs", "metadata", "title", "desc", "style"}:
            continue
        ext = _merge_extents(ext, _walk_svg_extents(child, comp_boxes, net_boxes, uid_boxes))

    if ext is not None and _local_tag(elem.tag) == "g":
        xywh = _extents_to_xywh(ext)
        svg_id = elem.get("id") or elem.get("data-uuid") or ""
        uuid = elem.get("data-uuid") or ""
        if uuid:
            existing = uid_boxes.get(uuid)
            uid_boxes[uuid] = _union_xywh([existing, xywh]) if existing else xywh  # type: ignore[assignment]

        ref = elem.get("data-ref") or ""
        comp = (elem.get("data-component") or "").strip()
        if comp and not comp.startswith("#") and ref in {"symbol", "symbol_instance", ""}:
            comp_boxes[comp].append((svg_id or uuid or comp, xywh))

        net = (elem.get("data-net") or elem.get("data-net-name") or "").strip()
        if net:
            net_boxes[net].append((svg_id or uuid or net, xywh))
    return ext


def build_page_layout(
    *,
    sheet_name: str,
    sheet_path: str,
    page_ref: str,
    svg_relpath: str,
    svg_text: str,
    sheet_notes: Sequence[Mapping[str, Any]] = (),
) -> tuple[dict[str, Any], dict[str, dict[str, Any]]]:
    """Build SVG-space ``<Sheet>.layout.json`` and note-bbox enrichment map."""
    root = ET.fromstring(svg_text)
    view_box = _parse_view_box(root)

    comp_raw: dict[str, list[tuple[str, list[float]]]] = defaultdict(list)
    net_raw: dict[str, list[tuple[str, list[float]]]] = defaultdict(list)
    uid_boxes: dict[str, list[float]] = {}
    _walk_svg_extents(root, comp_raw, net_raw, uid_boxes)

    components: dict[str, dict[str, Any]] = {}
    for designator in sorted(comp_raw, key=designator_sort_key):
        items = comp_raw[designator]
        # Deduplicate exact (svg_id, bbox) pairs while preserving order.
        seen_ids: set[str] = set()
        parts: list[tuple[str, list[float]]] = []
        for svg_id, box in items:
            if svg_id not in seen_ids:
                seen_ids.add(svg_id)
                parts.append((svg_id, box))
        union = _union_xywh([b for _, b in parts])
        if union is None:
            continue
        entry: dict[str, Any] = {
            "svg_id": parts[0][0],
            "bbox": union,
        }
        if len(parts) > 1:
            entry["parts"] = [{"svg_id": sid, "bbox": box} for sid, box in parts]
        components[designator] = entry

    nets: dict[str, dict[str, Any]] = {}
    for net_name in sorted(net_raw, key=str.casefold):
        items = net_raw[net_name]
        nets[net_name] = {
            "svg_ids": [sid for sid, _ in items],
            "bboxes": [box for _, box in items],
        }

    notes_out: list[dict[str, Any]] = []
    note_enrichment: dict[str, dict[str, Any]] = {}
    comp_items = [(des, row["bbox"]) for des, row in components.items()]

    for note in sheet_notes:
        uid = str(note.get("uid") or "").strip()
        bbox = uid_boxes.get(uid) if uid else None
        if bbox is None:
            pos = note.get("position_mm")
            size = note.get("_size_mm")
            if isinstance(pos, Mapping):
                px = float(pos.get("x", 0.0))
                py = float(pos.get("y", 0.0))
                if isinstance(size, Sequence) and len(size) == 2:
                    bbox = [_round2(px), _round2(py), _round2(float(size[0])), _round2(float(size[1]))]
                else:
                    bbox = [_round2(px), _round2(py), 0.0, 0.0]

        nearest: list[str] = []
        if bbox is not None and comp_items:
            ranked = sorted(
                comp_items,
                key=lambda item: (_bbox_distance(bbox, item[1]), designator_sort_key(item[0])),
            )
            nearest = [des for des, _ in ranked[:3]]

        text = str(note.get("text") or "").strip()
        preview = " ".join(text.split())
        if len(preview) > 120:
            preview = preview[:117] + "..."
        row: dict[str, Any] = {
            "uid": uid,
            "kind": note.get("kind", "note"),
            "text_preview": preview,
        }
        if bbox is not None:
            row["svg_id"] = uid
            row["bbox"] = bbox
            row["nearest_components"] = nearest
            if uid:
                note_enrichment[uid] = {
                    "svg_bbox": bbox,
                    "nearest_components": nearest,
                }
        notes_out.append(row)

    payload: dict[str, Any] = {
        "schema": SCHEMATIC_LAYOUT_SCHEMA,
        "sheet": sheet_name,
        "sheet_path": sheet_path,
        "page_ref": page_ref,
        "svg": svg_relpath,
        "coordinate_space": "svg_viewbox_y_down_mm",
        "view_box": view_box,
        "components": components,
        "nets": nets,
        "notes": notes_out,
    }
    return payload, note_enrichment
