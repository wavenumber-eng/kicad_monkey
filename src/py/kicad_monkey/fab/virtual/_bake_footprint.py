"""Bake virtual FabView layers into standalone KiCad ``.kicad_mod`` footprints.

Routes every footprint through the exact same ``KiCadFabView`` + virtual-layer
geometry pipeline as board ``vdoc`` by wrapping the ``KiCadFootprint`` in a
transient 1-footprint ``KiCadPcb`` at ``(0, 0, 0)`` on ``F.Cu``, then converting
emitted ``PlacedStroke`` / ``PlacedArea`` / ``PlacedLand`` geometry into native
footprint-local ``FpLine``, ``FpArc``, ``FpCircle``, and ``FpPoly`` primitives.

Default layer assignments mirror board ``vdoc``:
- ``ASSEMBLY_OUTLINES_TOP`` -> ``F.Fab`` (or ``User.6`` under ``user_only``)
- ``PIN1_TOP`` -> ``User.2``
- ``DIODES_TOP`` / ``CAPACITORS_TOP`` / ``INDUCTORS_TOP`` / ``RESISTORS_TOP`` -> ``User.4``
- ``PAD_LABELS_TOP`` -> ``Eco1.User`` (opt-in via ``layers``)

All mappings remain fully configurable via ``layer_map`` / ``preset`` / ``vdoc.jsonc``.
"""

from __future__ import annotations

import copy
import math
import re
import uuid
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING

from kicad_monkey.fab.geometry.placed import (
    PlacedArc,
    PlacedArea,
    PlacedCapsule,
    PlacedDisk,
    PlacedItem,
    PlacedLand,
    PlacedOutline,
    PlacedPoint,
    PlacedRect,
    PlacedStroke,
)
from kicad_monkey.kicad_base import FillType, StrokeType
from kicad_monkey.kicad_fp_arc import FpArc
from kicad_monkey.kicad_fp_circle import FpCircle
from kicad_monkey.kicad_fp_line import FpLine
from kicad_monkey.kicad_fp_poly import FpPoly
from kicad_monkey.kicad_model_resolver import PcbStepModelResolver
from kicad_monkey.kicad_pcb import KiCadPcb
from kicad_monkey.kicad_pcb_footprint import Footprint
from kicad_monkey.kicad_primitives import Stroke
from kicad_monkey.kicad_property import Property

from ._bake import (
    BakeLayerReport,
    UserLayerCollision,
    resolve_kicad_layer_map,
)
from ._types import VirtualLayerOptions, canonical_virtual_layer_key, virtual_layer_spec

if TYPE_CHECKING:
    from kicad_monkey.kicad_footprint import KiCadFootprint

_NM_TO_MM = 1e-6

# Footprint-applicable canonical virtual layers (top-side authored in .kicad_mod).
DEFAULT_FOOTPRINT_VIRTUAL_LAYERS: tuple[str, ...] = (
    "ASSEMBLY_OUTLINES_TOP",
    "PIN1_TOP",
    "DIODES_TOP",
    "CAPACITORS_TOP",
    "INDUCTORS_TOP",
    "RESISTORS_TOP",
)

FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS: frozenset[str] = frozenset(
    {
        "ASSEMBLY_OUTLINES_TOP",
        "PIN1_TOP",
        "DIODES_TOP",
        "CAPACITORS_TOP",
        "INDUCTORS_TOP",
        "RESISTORS_TOP",
        "PAD_LABELS_TOP",
    }
)

# Convenience side-agnostic aliases for footprint library invocations
# (e.g. --layers ASSEMBLY_OUTLINES,DIODES,PIN1).
_FOOTPRINT_SHORT_ALIASES: Mapping[str, str] = {
    "ASSEMBLY_OUTLINES": "ASSEMBLY_OUTLINES_TOP",
    "OUTLINES": "ASSEMBLY_OUTLINES_TOP",
    "FAB": "ASSEMBLY_OUTLINES_TOP",
    "PIN1": "PIN1_TOP",
    "POLARITY": "PIN1_TOP",
    "DIODES": "DIODES_TOP",
    "DIODE": "DIODES_TOP",
    "CAPACITORS": "CAPACITORS_TOP",
    "CAPACITOR": "CAPACITORS_TOP",
    "INDUCTORS": "INDUCTORS_TOP",
    "INDUCTOR": "INDUCTORS_TOP",
    "RESISTORS": "RESISTORS_TOP",
    "RESISTOR": "RESISTORS_TOP",
    "PAD_LABELS": "PAD_LABELS_TOP",
}


def canonical_footprint_virtual_layer_key(raw_key: str) -> str | None:
    """Resolve a footprint virtual layer key (including side-agnostic aliases)."""
    token = raw_key.strip().upper().replace("-", "_")
    if token in _FOOTPRINT_SHORT_ALIASES:
        return _FOOTPRINT_SHORT_ALIASES[token]
    canon = canonical_virtual_layer_key(token)
    if canon in FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS:
        return canon
    return None


def _resolve_footprint_kicad_layer_map(
    custom: Mapping[str, str] | None = None,
) -> dict[str, str]:
    """Canonicalize footprint aliases in ``custom`` before delegating to ``resolve_kicad_layer_map``."""
    if not custom:
        return resolve_kicad_layer_map(None)
    normalized: dict[str, str] = {}
    for raw_key, klayer in custom.items():
        fp_canon = canonical_footprint_virtual_layer_key(raw_key)
        canon = fp_canon if fp_canon is not None else canonical_virtual_layer_key(raw_key)
        if canon is None:
            raise ValueError(f"Unknown virtual layer key: {raw_key!r}")
        normalized[canon] = str(klayer).strip()
    return resolve_kicad_layer_map(normalized)


@dataclass(frozen=True)
class BakeFootprintVirtualLayersOptions:
    """Options controlling ``bake_virtual_layers_to_footprint``."""

    layers: tuple[str, ...] = DEFAULT_FOOTPRINT_VIRTUAL_LAYERS
    layer_map: Mapping[str, str] | None = None
    virtual_options: VirtualLayerOptions | None = None
    force: bool = False
    library_name: str | None = None
    source_path: Path | None = None
    search_dirs: tuple[Path, ...] = ()
    embedded_only: bool = False
    include_installed_kicad: bool = True
    synthetic_designator: str | None = None
    extra_parameters: Mapping[str, str] = field(default_factory=dict)


@dataclass(frozen=True)
class BakeFootprintVirtualLayersReport:
    """Result summary for baking virtual layers into one ``KiCadFootprint``."""

    footprint_name: str
    layers: tuple[BakeLayerReport, ...]
    collisions: tuple[UserLayerCollision, ...] = ()
    synthetic_designator: str = ""
    model_source: str = "none"  # "embedded" | "external" | "wrl_sibling" | "wrl_only" | "unresolved" | "not_evaluated" | "none"
    warnings: tuple[str, ...] = ()

    @property
    def total_items_written(self) -> int:
        return sum(lr.items_written for lr in self.layers)


_PLACEHOLDER_PREFIX_RE = re.compile(r"^([A-Za-z]+)[*?]+$")
_DIODE_WORD_RE = re.compile(r"(?<![A-Z0-9])(?:DIODE|SCHOTTKY|ZENER|TVS)(?![A-Z])")
_CONNECTOR_WORD_RE = re.compile(
    r"(?<![A-Z0-9])(?:CONNECTOR|HEADER|SOCKET|RECEPTACLE|TERMINAL|PLUG|JACK|USB|DSUB)(?![A-Z])"
)


def _unique_electrical_pad_count(footprint: KiCadFootprint) -> int:
    names = {
        str(getattr(pad, "number", "") or "").strip()
        for pad in (getattr(footprint, "pads", None) or ())
        if str(getattr(pad, "number", "") or "").strip()
    }
    return len(names)


def _infer_synthetic_designator(
    footprint: KiCadFootprint,
    *,
    library_name: str | None = None,
    explicit: str | None = None,
) -> str:
    """Choose a transient designator for FabView classification when Reference is ``REF**``."""
    if explicit and explicit.strip():
        return explicit.strip()

    raw_ref = ""
    for prop in getattr(footprint, "properties", None) or ():
        if str(getattr(prop, "name", "") or "") == "Reference":
            raw_ref = str(getattr(prop, "value", "") or "").strip()
            break
    if not raw_ref:
        for fpt in getattr(footprint, "fp_texts", None) or ():
            if str(getattr(fpt, "text_type", "") or "").lower() == "reference":
                raw_ref = str(getattr(fpt, "text", "") or "").strip()
                break
    if raw_ref:
        m = _PLACEHOLDER_PREFIX_RE.match(raw_ref)
        if m:
            prefix = m.group(1).upper()
            if prefix != "REF":
                return f"{prefix}1"
        elif not raw_ref.upper().startswith("REF") and "*" not in raw_ref and "?" not in raw_ref:
            return raw_ref

    fp_name = str(getattr(footprint, "name", "") or "").strip()
    fp_upper = fp_name.upper()
    lib_upper = (library_name or "").strip().upper()
    blob = f"{lib_upper} {fp_upper} {str(getattr(footprint, 'descr', '') or '').upper()} {str(getattr(footprint, 'tags', '') or '').upper()}"
    pad_count = _unique_electrical_pad_count(footprint)

    if fp_upper.startswith(("TESTPOINT", "TP_", "TP-")) or lib_upper.startswith("TESTPOINT"):
        return "TP1"
    if fp_upper.startswith(("FIDUCIAL", "FID_", "FID-")) or lib_upper.startswith("FIDUCIAL"):
        return "FID1"
    if fp_upper.startswith(("MOUNTINGHOLE", "MH_", "MH-")) or lib_upper.startswith("MOUNTINGHOLE"):
        return "MH1"
    if (
        fp_upper.startswith(
            ("D-SUB", "D_SUB", "DSUB", "J_", "J-", "PINHEADER", "PINSOCKET", "USB_", "USB-", "CONN")
        )
        or lib_upper.startswith("CONNECTOR")
    ):
        return "J1"
    if pad_count == 2:
        if fp_upper.startswith(("LED_", "LED-")) or lib_upper.startswith("LED"):
            return "LED1"
        if fp_upper.startswith(("D_", "D-")) or lib_upper.startswith("DIODE"):
            return "D1"
        if fp_upper.startswith(("CP_", "CP-", "C_", "C-")) or lib_upper.startswith("CAPACITOR"):
            return "C1"
        if fp_upper.startswith(("R_", "R-")) or lib_upper.startswith("RESISTOR"):
            return "R1"
        if fp_upper.startswith(("L_", "L-", "FB_", "FB-")) or lib_upper.startswith("INDUCTOR"):
            return "L1"
        if _DIODE_WORD_RE.search(blob) and not _CONNECTOR_WORD_RE.search(blob):
            return "D1"
    return "U1"


def _to_kicad_mm(pt: PlacedPoint) -> tuple[float, float]:
    """Convert FabView whole nanometres (+Y up) to KiCad footprint mm (+Y down)."""
    return (round(pt[0] * _NM_TO_MM, 6), round(-pt[1] * _NM_TO_MM, 6))


def _sample_outline_points(outline: PlacedOutline) -> list[tuple[float, float]]:
    pts: list[tuple[float, float]] = []
    for piece in outline.pieces:
        if isinstance(piece, PlacedArc):
            steps = max(6, math.ceil(abs(piece.sweep) / (math.pi / 16.0)))
            for s in range(steps):
                pts.append(_to_kicad_mm(piece.point_at(s / steps)))
        else:
            pts.append(_to_kicad_mm(piece))
    return pts


def _shape_to_fp_primitives(
    footprint: KiCadFootprint,
    shape: object,
    klayer: str,
    *,
    filled: bool,
    stroke_width_mm: float = 0.08,
) -> int:
    if isinstance(shape, PlacedDisk):
        cx, cy = _to_kicad_mm(shape.center)
        r_mm = round(shape.radius * _NM_TO_MM, 6)
        footprint.fp_circles.append(
            FpCircle(
                center_x=cx,
                center_y=cy,
                end_x=round(cx + r_mm, 6),
                end_y=cy,
                layer=klayer,
                stroke=Stroke(width=0.0 if filled else stroke_width_mm, type=StrokeType.SOLID),
                fill=FillType.SOLID if filled else FillType.NONE,
                uuid=str(uuid.uuid4()),
            )
        )
        return 1
    if isinstance(shape, PlacedRect):
        pts = [_to_kicad_mm(pt) for pt in shape.corners]
        footprint.fp_polys.append(
            FpPoly(
                points=pts,
                layer=klayer,
                stroke=Stroke(width=0.0 if filled else stroke_width_mm, type=StrokeType.SOLID),
                fill=FillType.SOLID if filled else FillType.NONE,
                uuid=str(uuid.uuid4()),
            )
        )
        return 1
    if isinstance(shape, PlacedCapsule):
        ax, ay = shape.start
        bx, by = shape.end
        r = shape.radius
        dx, dy = bx - ax, by - ay
        length = math.hypot(dx, dy)
        ang = math.atan2(dy, dx) if length > 1e-6 else 0.0
        pts_nm: list[PlacedPoint] = []
        steps = 12
        for i in range(steps + 1):
            a = ang - math.pi / 2.0 + math.pi * (i / steps)
            pts_nm.append((bx + r * math.cos(a), by + r * math.sin(a)))
        for i in range(steps + 1):
            a = ang + math.pi / 2.0 + math.pi * (i / steps)
            pts_nm.append((ax + r * math.cos(a), ay + r * math.sin(a)))
        pts = [_to_kicad_mm(pt) for pt in pts_nm]
        footprint.fp_polys.append(
            FpPoly(
                points=pts,
                layer=klayer,
                stroke=Stroke(width=0.0 if filled else stroke_width_mm, type=StrokeType.SOLID),
                fill=FillType.SOLID if filled else FillType.NONE,
                uuid=str(uuid.uuid4()),
            )
        )
        return 1
    if isinstance(shape, PlacedOutline):
        pts = _sample_outline_points(shape)
        if len(pts) >= 3:
            footprint.fp_polys.append(
                FpPoly(
                    points=pts,
                    layer=klayer,
                    stroke=Stroke(width=0.0 if filled else stroke_width_mm, type=StrokeType.SOLID),
                    fill=FillType.SOLID if filled else FillType.NONE,
                    uuid=str(uuid.uuid4()),
                )
            )
            return 1
    return 0


def _emit_placed_item_to_footprint(
    footprint: KiCadFootprint,
    item: PlacedItem,
    klayer: str,
) -> int:
    if isinstance(item, PlacedStroke):
        w_mm = max(0.015, round(item.width * _NM_TO_MM, 6))
        uid = str(uuid.uuid4())
        if item.center is not None:
            cx, cy = item.center
            r = math.hypot(item.start[0] - cx, item.start[1] - cy)
            if r <= 1.0:
                return 0
            if math.dist(item.start, item.end) <= 10.0:
                c_mm = _to_kicad_mm(item.center)
                r_mm = round(r * _NM_TO_MM, 6)
                footprint.fp_circles.append(
                    FpCircle(
                        center_x=c_mm[0],
                        center_y=c_mm[1],
                        end_x=round(c_mm[0] + r_mm, 6),
                        end_y=c_mm[1],
                        layer=klayer,
                        stroke=Stroke(width=w_mm, type=StrokeType.SOLID),
                        fill=FillType.NONE,
                        uuid=uid,
                    )
                )
                return 1
            a0 = math.atan2(item.start[1] - cy, item.start[0] - cx)
            a1 = math.atan2(item.end[1] - cy, item.end[0] - cx)
            if item.clockwise:
                da = -((a0 - a1) % math.tau)
            else:
                da = (a1 - a0) % math.tau
            mid_ang = a0 + 0.5 * da
            mid_nm = (cx + r * math.cos(mid_ang), cy + r * math.sin(mid_ang))
            s_mm = _to_kicad_mm(item.start)
            m_mm = _to_kicad_mm(mid_nm)
            e_mm = _to_kicad_mm(item.end)
            footprint.fp_arcs.append(
                FpArc(
                    start_x=s_mm[0],
                    start_y=s_mm[1],
                    mid_x=m_mm[0],
                    mid_y=m_mm[1],
                    end_x=e_mm[0],
                    end_y=e_mm[1],
                    layer=klayer,
                    stroke=Stroke(width=w_mm, type=StrokeType.SOLID),
                    uuid=uid,
                )
            )
            return 1
        s_mm = _to_kicad_mm(item.start)
        e_mm = _to_kicad_mm(item.end)
        footprint.fp_lines.append(
            FpLine(
                start_x=s_mm[0],
                start_y=s_mm[1],
                end_x=e_mm[0],
                end_y=e_mm[1],
                layer=klayer,
                stroke=Stroke(width=w_mm, type=StrokeType.SOLID),
                uuid=uid,
            )
        )
        return 1
    if isinstance(item, (PlacedArea, PlacedLand)):
        return _shape_to_fp_primitives(footprint, item.shape, klayer, filled=True)
    return 0


def detect_footprint_layer_collisions(
    footprint: KiCadFootprint,
    layers: Sequence[str],
    layer_map: Mapping[str, str] | None = None,
) -> tuple[UserLayerCollision, ...]:
    """Detect existing graphics sitting on any target layer of ``footprint``."""
    resolved = _resolve_footprint_kicad_layer_map(layer_map)
    counts_by_layer: dict[str, int] = {}
    for attr in ("fp_lines", "fp_arcs", "fp_circles", "fp_polys", "fp_rects", "fp_texts", "fp_text_boxes"):
        for item in getattr(footprint, attr, ()) or ():
            if attr == "fp_texts" and str(getattr(item, "text_type", "") or "") in {"reference", "value"}:
                continue
            item_layers = getattr(item, "layers", None)
            if isinstance(item_layers, list) and item_layers:
                for klayer in item_layers:
                    name = str(klayer or "").strip()
                    if name:
                        counts_by_layer[name] = counts_by_layer.get(name, 0) + 1
            else:
                klayer = str(getattr(item, "layer", "") or "").strip()
                if klayer:
                    counts_by_layer[klayer] = counts_by_layer.get(klayer, 0) + 1

    collisions: list[UserLayerCollision] = []
    seen: set[tuple[str, str]] = set()
    for raw_key in layers:
        canon = canonical_footprint_virtual_layer_key(raw_key)
        if canon is None:
            continue
        klayer = resolved[canon]
        cnt = counts_by_layer.get(klayer, 0)
        if cnt > 0 and (canon, klayer) not in seen:
            seen.add((canon, klayer))
            collisions.append(UserLayerCollision(canon, klayer, cnt))
    return tuple(collisions)


def _footprint_to_transient_pcb(
    footprint: KiCadFootprint,
    *,
    library_name: str | None = None,
    source_path: Path | None = None,
    synthetic_designator: str = "U1",
    extra_parameters: Mapping[str, str] | None = None,
) -> KiCadPcb:
    """Wrap one ``KiCadFootprint`` in a transient 1-footprint ``KiCadPcb`` at ``(0, 0, 0)``."""
    pcb = KiCadPcb.new()
    if source_path is not None:
        pcb.source_path = source_path

    lib_link = f"{library_name}:{footprint.name}" if library_name else str(footprint.name or "")
    # Copy properties while normalizing legacy KiCad 6/7 ``ki_description``
    # (which would otherwise require board-parsed _raw_sexp version context in FabView).
    raw_props = [copy.copy(p) for p in (getattr(footprint, "properties", None) or ())]
    legacy_ki_descr = ""
    props: list[Property] = []
    for prop in raw_props:
        pname = str(getattr(prop, "name", "") or "")
        if pname == "ki_description":
            val = str(getattr(prop, "value", "") or "").strip()
            if val and not legacy_ki_descr:
                legacy_ki_descr = val
            continue
        props.append(prop)
    ref_updated = False
    for prop in props:
        if str(getattr(prop, "name", "") or "") == "Reference":
            prop.value = synthetic_designator
            ref_updated = True
            break
    if not ref_updated:
        props.insert(0, Property(name="Reference", value=synthetic_designator, hide=True))
    existing_prop_names = {str(getattr(p, "name", "") or "").casefold() for p in props}

    effective_descr = str(footprint.descr or "").strip() or legacy_ki_descr
    # Feed footprint tags into FabComponent.parameters so keyword-based diode /
    # polarized-capacitor detection works cleanly when Reference is "REF**".
    if footprint.tags and "keywords" not in existing_prop_names:
        props.append(Property(name="Keywords", value=str(footprint.tags), hide=True))
        existing_prop_names.add("keywords")
    if effective_descr and "description" not in existing_prop_names:
        props.append(Property(name="Description", value=effective_descr, hide=True))
        existing_prop_names.add("description")

    # Normalize any legacy KiCad 6/7 fp_text reference/value fields into Property
    # objects so the transient Footprint never mixes properties + fp_texts without
    # a board-parsed _raw_sexp (which kicad_footprint_primary_fields rejects).
    for fpt in getattr(footprint, "fp_texts", None) or ():
        ttype = str(getattr(fpt, "text_type", "") or "").lower()
        tval = str(getattr(fpt, "text", "") or "").strip()
        if ttype == "value" and "value" not in existing_prop_names and tval:
            props.append(Property(name="Value", value=tval, hide=True))
            existing_prop_names.add("value")

    if extra_parameters:
        for k, v in extra_parameters.items():
            key = str(k).strip()
            if not key:
                continue
            # Override any existing property of the same name (case-insensitive)
            props = [p for p in props if str(getattr(p, "name", "") or "").casefold() != key.casefold()]
            props.append(Property(name=key, value=str(v), hide=True))

    # Strip 'dnp' on the transient copy so library footprints always evaluate as fitted.
    transient_attr = [a for a in (getattr(footprint, "attr", None) or ()) if str(a).lower() != "dnp"]

    board_fp = Footprint(
        library_link=lib_link,
        layer="F.Cu",
        at_x=0.0,
        at_y=0.0,
        at_angle=0.0,
        uuid=footprint.uuid or str(uuid.uuid4()),
        descr=effective_descr or footprint.descr,
        tags=footprint.tags,
        attr=transient_attr,
        properties=props,
        pads=list(getattr(footprint, "pads", None) or ()),
        fp_lines=list(getattr(footprint, "fp_lines", None) or ()),
        fp_arcs=list(getattr(footprint, "fp_arcs", None) or ()),
        fp_circles=list(getattr(footprint, "fp_circles", None) or ()),
        fp_rects=list(getattr(footprint, "fp_rects", None) or ()),
        fp_polys=list(getattr(footprint, "fp_polys", None) or ()),
        fp_texts=[],
        fp_text_boxes=[],
        models=list(getattr(footprint, "models", None) or ()),
        embedded_files=list(getattr(footprint, "embedded_files", None) or ()),
        net_tie_pad_groups=list(getattr(footprint, "net_tie_pad_groups", None) or ()),
    )
    pcb.footprints.append(board_fp)
    return pcb


def _attach_footprint_model_resolver(
    pcb: KiCadPcb,
    *,
    source_path: Path | None,
    search_dirs: Sequence[Path],
    embedded_only: bool,
    include_installed_kicad: bool,
) -> PcbStepModelResolver:
    """Attach a pre-configured ``PcbStepModelResolver`` to the transient PCB."""
    project_root: Path | None = None
    extra_dirs: list[Path] = []
    seen_dirs: set[Path] = set()
    for d in search_dirs:
        resolved_d = Path(d).resolve()
        if resolved_d not in seen_dirs:
            seen_dirs.add(resolved_d)
            extra_dirs.append(resolved_d)
    if source_path is not None:
        resolved_src = Path(source_path).resolve()
        mod_dir = resolved_src.parent
        if mod_dir.suffix.lower() == ".pretty":
            project_root = mod_dir.parent
            if mod_dir not in seen_dirs:
                seen_dirs.add(mod_dir)
                extra_dirs.append(mod_dir)
        else:
            project_root = mod_dir
    resolver = PcbStepModelResolver(
        pcb,
        project_root=project_root,
        embedded_only=embedded_only,
        search_dirs=tuple(extra_dirs),
        include_installed_kicad=include_installed_kicad,
    )
    from kicad_monkey.kicad_model_resolver import register_board_step_resolver

    root_key = str(project_root.resolve()) if project_root is not None else ""
    src_key = str(Path(source_path).resolve().parent) if source_path is not None else ""
    register_board_step_resolver(
        pcb,
        resolver,
        keys=(
            (root_key, bool(embedded_only)),
            (src_key, bool(embedded_only)),
            ("", bool(embedded_only)),
        ),
        embedded_only=bool(embedded_only),
    )
    return resolver


def _summarize_model_source(
    footprint: KiCadFootprint,
    resolver: PcbStepModelResolver,
    *,
    models_evaluated: bool,
) -> tuple[str, tuple[str, ...]]:
    has_models = any(
        not getattr(m, "hidden", False) and str(getattr(m, "path", "") or "").strip()
        for m in (getattr(footprint, "models", None) or ())
    )
    if not models_evaluated:
        return ("not_evaluated" if has_models else "none"), ()
    summary = resolver.summary
    warnings: list[str] = []
    for _ref, mpath in summary.wrl_only:
        warnings.append(f"WRL-only model {mpath} (no .step/.stp sibling; pad-outline fallback)")
    for _ref, mpath, reason in summary.unresolved:
        warnings.append(f"Unresolved model {mpath}: {reason} (pad-outline fallback)")

    if summary.embedded > 0:
        return "embedded", tuple(warnings)
    if summary.external > 0:
        return "external", tuple(warnings)
    if summary.wrl_sibling > 0:
        return "wrl_sibling", tuple(warnings)
    if summary.wrl_only:
        return "wrl_only", tuple(warnings)
    if summary.unresolved:
        return "unresolved", tuple(warnings)
    return ("none" if not has_models else "unresolved"), tuple(warnings)


def bake_virtual_layers_to_footprint(
    footprint: KiCadFootprint,
    options: BakeFootprintVirtualLayersOptions | None = None,
    *,
    source_footprint: KiCadFootprint | None = None,
) -> BakeFootprintVirtualLayersReport:
    """Bake selected virtual FabView layers into ``footprint`` in place.

    Pass ``source_footprint`` (the pre-clean snapshot) when calling clean before
    bake so ``KiCadFabView`` evaluates the footprint's untouched source metadata.
    """
    from . import build_virtual_layer

    opts = options if options is not None else BakeFootprintVirtualLayersOptions()
    resolved_map = _resolve_footprint_kicad_layer_map(opts.layer_map)

    selected_keys: list[str] = []
    for raw_key in opts.layers:
        canon = canonical_footprint_virtual_layer_key(raw_key)
        if canon is None:
            raise ValueError(
                f"Unknown or unsupported footprint virtual layer key: {raw_key!r}"
            )
        if canon not in selected_keys:
            selected_keys.append(canon)

    collisions = detect_footprint_layer_collisions(footprint, selected_keys, resolved_map)
    if collisions and not opts.force:
        names = ", ".join(f"{c.kicad_layer} ({c.existing_count} items)" for c in collisions)
        raise ValueError(
            f"Refusing to bake virtual layers onto occupied footprint layer(s): {names}. "
            "Enable clean, remap target layers, or pass force=True."
        )

    snapshot_fp = source_footprint if source_footprint is not None else footprint
    raw_source_path = opts.source_path or getattr(snapshot_fp, "source_path", None)
    source_path = Path(raw_source_path).resolve() if raw_source_path is not None else None
    library_name = opts.library_name
    if library_name is None and source_path is not None and source_path.parent.suffix.lower() == ".pretty":
        library_name = source_path.parent.stem

    synth_ref = _infer_synthetic_designator(
        snapshot_fp,
        library_name=library_name,
        explicit=opts.synthetic_designator,
    )
    transient_pcb = _footprint_to_transient_pcb(
        snapshot_fp,
        library_name=library_name,
        source_path=source_path,
        synthetic_designator=synth_ref,
        extra_parameters=opts.extra_parameters or None,
    )
    resolver = _attach_footprint_model_resolver(
        transient_pcb,
        source_path=source_path,
        search_dirs=opts.search_dirs,
        embedded_only=opts.embedded_only,
        include_installed_kicad=opts.include_installed_kicad,
    )
    fab_view = transient_pcb.fab().view()
    fab_view.layers()

    reports: list[BakeLayerReport] = []
    for key in selected_keys:
        spec = virtual_layer_spec(key)
        klayer = resolved_map[spec.key]
        result = build_virtual_layer(fab_view, spec.key, opts.virtual_options)
        written = 0
        for item in result.placed:
            written += _emit_placed_item_to_footprint(footprint, item, klayer)
        reports.append(
            BakeLayerReport(
                virtual_key=spec.key,
                kicad_layer=klayer,
                group_name=f"Virtual_{spec.key}",
                items_written=written,
                removed_previous=0,
            )
        )

    model_source, warnings = _summarize_model_source(
        snapshot_fp,
        resolver,
        models_evaluated=("ASSEMBLY_OUTLINES_TOP" in selected_keys),
    )
    return BakeFootprintVirtualLayersReport(
        footprint_name=str(footprint.name or ""),
        layers=tuple(reports),
        collisions=collisions,
        synthetic_designator=synth_ref,
        model_source=model_source,
        warnings=warnings,
    )


__all__ = [
    "DEFAULT_FOOTPRINT_VIRTUAL_LAYERS",
    "FOOTPRINT_SUPPORTED_VIRTUAL_LAYERS",
    "BakeFootprintVirtualLayersOptions",
    "BakeFootprintVirtualLayersReport",
    "bake_virtual_layers_to_footprint",
    "canonical_footprint_virtual_layer_key",
    "detect_footprint_layer_collisions",
]
