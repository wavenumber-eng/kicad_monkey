"""C0 model illustration requests, embedded models and results for pcb-svg's
ILLUSTRATION layers (and so Toon); no KiCad native delegation.

``kicad_cruncher_geometer_workers.GeometerWorkers`` runs the jobs. A result
read back from the kcr cache becomes ``Illustration``, kcr's own small view of
the C0 pair, without Geometer's validating decoders.
"""

from __future__ import annotations

import hashlib
import json
import math
from dataclasses import dataclass, field
from itertools import chain
from pathlib import Path
from types import SimpleNamespace
from typing import Any

from geometer import (
    CONTRACT_CATALOG_SHA256,
    ModelIllustrationGeometryRequestC0,
    decode_contract_json,
    encode_contract_json,
)

from .kicad_cruncher_pcb_model_pose import kicad_model_turned_pose

RELEASE = "2026.12.9"
ABI = 20261209
SOURCE = "d90eff37e4eea5b935b1c6d4f972015a294fbb05"
DEFAULT_LINE_MODE = "arcs"
DEFAULT_ARC_TOLERANCE_MM = 0.005
VALID_LINE_MODES = frozenset({"lines", "arcs", "curves"})
# Names this run's in-memory reuse; persistent entries use the kcr cache key.
CACHE_SCHEMA = "kicad_cruncher.python.toon_model_cache.c0"
ILLUSTRATION_PRODUCT = "geometer-illustration"


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def canonical(value: object) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def normalize_line_mode(value: object, default: str = DEFAULT_LINE_MODE) -> str:
    if value is None:
        return default
    if not isinstance(value, str):
        raise ValueError(
            f"curve line_mode must be a string in {sorted(VALID_LINE_MODES)}, got {value!r}"
        )
    text = value.strip().lower()
    if text not in VALID_LINE_MODES:
        raise ValueError(
            f"curve line_mode must be one of {sorted(VALID_LINE_MODES)}, got {value!r}"
        )
    return text


def normalize_arc_tolerance_mm(
    value: object, default: float = DEFAULT_ARC_TOLERANCE_MM
) -> float:
    if value is None:
        return default
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise ValueError(f"arc_tolerance_mm must be a number in [1e-6, 1.0], got {value!r}")
    tol = float(value)
    if not math.isfinite(tol) or tol < 1e-6 or tol > 1.0:
        raise ValueError(f"arc_tolerance_mm must be finite in [1e-6, 1.0], got {value!r}")
    return tol


@dataclass(frozen=True)
class ModelJob:
    """One Geometer request for one model's STEP bytes.

    The request's C0 JSON and the job's in-memory reuse key are found once,
    when the job is made.
    """

    sha256: str
    step: bytes
    request: Any
    request_json: bytes = field(init=False, repr=False, compare=False)
    key: str = field(init=False, compare=False)

    def __post_init__(self) -> None:
        payload = encode_contract_json(self.request)
        object.__setattr__(self, "request_json", payload)
        object.__setattr__(
            self,
            "key",
            digest(
                CACHE_SCHEMA.encode()
                + self.sha256.encode()
                + CONTRACT_CATALOG_SHA256.encode()
                + payload
            ),
        )


class ModelJobs:
    """A command's jobs, one per model, pose, angle, side, widths, curves and clipping.

    A request is made from the board thickness, the footprint's mount side and
    rotation, the model's own offset, scale and rotation, the view side, the
    two line widths, curve options and whether it is clipped. Copies that agree
    on these and on the STEP bytes share one job, so its request is built,
    encoded and hashed once rather than per copy. The board's embedded-file
    decoder gives copies one bytes object, whose digest is kept here.
    """

    def __init__(self) -> None:
        self._jobs: dict[tuple[object, ...], ModelJob] = {}
        self._digests: dict[bytes, str] = {}

    def job(
        self,
        pcb: Any,
        footprint: Any,
        model: Any,
        step: bytes,
        side: str,
        style: dict,
        *,
        clipped: bool = False,
    ) -> ModelJob:
        sha256 = self._digests.get(step)
        if sha256 is None:
            sha256 = self._digests[step] = digest(step)
        line_mode = normalize_line_mode(style.get("line_mode"))
        arc_tolerance_mm = normalize_arc_tolerance_mm(style.get("arc_tolerance_mm"))
        # Every input model_request reads, as it reads them.
        key = (
            sha256,
            pcb.thickness,
            str(getattr(footprint, "layer", "") or "").startswith("B."),
            float(getattr(footprint, "at_angle", 0.0) or 0.0),
            tuple(getattr(model, "offset", (0.0, 0.0, 0.0))),
            tuple(getattr(model, "scale", (1.0, 1.0, 1.0))),
            tuple(getattr(model, "rotate", (0.0, 0.0, 0.0))),
            side,
            float(style.get("outline_width_mm", 0.025)),
            float(style.get("detail_width_mm", 0.01375)),
            line_mode,
            arc_tolerance_mm,
            clipped,
        )
        job = self._jobs.get(key)
        if job is None:
            request = model_request(pcb, footprint, model, side, style, clipped=clipped)
            job = self._jobs[key] = ModelJob(sha256, step, request)
        return job


def model_request(
    pcb: Any, footprint: Any, model: Any, side: str, style: dict, *, clipped: bool = False
) -> Any:
    # Rz(footprint angle) . local pose: the key names the rotation, so a copy
    # moves by translation alone and the light stays fixed to the board.
    board: Any = SimpleNamespace(thickness=pcb.thickness, stackup=None)
    matrix = kicad_model_turned_pose(board, footprint, model).matrix
    line_mode = normalize_line_mode(style.get("line_mode"))
    arc_tolerance_mm = normalize_arc_tolerance_mm(style.get("arc_tolerance_mm"))
    payload: dict[str, Any] = {
        "schema": "geometry.model_illustration_geometry.request.c0",
        "source": {
            "kind": "model",
            "attachment": "model",
            "tessellation": {"root_placement": "preserve"},
            "transform": [matrix[r][c] for c in range(4) for r in range(4)],
        },
        "view": {
            "direction": [0.0, 0.0, 1.0 if side == "top" else -1.0],
            "up": [0.0, 1.0, 0.0],
            "mirror_x": False,
        },
        "linework": {
            "fast": {
                "include_hidden": False,
                "suppress_coplanar_seams": False,
                "crease_angle_rad": 0.4363323129985824,
            },
            "outline_width_mm": float(style.get("outline_width_mm", 0.025)),
            "detail_width_mm": float(style.get("detail_width_mm", 0.01375)),
            "line_mode": line_mode,
            "arc_tolerance_mm": arc_tolerance_mm,
        },
        "style": {
            "shading": "toon",
            "ambient": 0.28,
            "key_intensity": 0.9,
            "rim_amount": 0.12,
            "light_direction": [0.35, 0.8, 0.48] if side == "top" else [-0.35, 0.8, -0.48],
            "bands": 3,
            "source_colors": True,
            "fallback_color": [113 / 255, 166 / 255, 160 / 255],
            "transparent_background": True,
            "fuse_surfaces": True,
            "layer_coplanar_materials": True,
            "double_sided": False,
            "show_outlines": False,
            "show_creases": False,
            "show_hlr_outline": True,
            "show_hlr_detail": True,
            "outline_color": "#000000",
            "crease_color": "#000000",
        },
    }
    if clipped:
        payload["clipping"] = {
            "planes": [
                {
                    "normal": [0.0, 0.0, 1.0 if side == "top" else -1.0],
                    "distance_mm": float(pcb.thickness) / 2,
                    "tolerance_mm": 1e-6,
                }
            ],
            "cap_policy": "none",
        }
    return decode_contract_json(ModelIllustrationGeometryRequestC0, json.dumps(payload))


def embedded_models(
    pcb: Any,
    footprint: Any,
    warnings: list[str],
    *,
    project_root: Path | None = None,
    embedded_only: bool = False,
) -> list[tuple[Any, bytes]]:
    from kicad_monkey.kicad_model_resolver import resolve_board_step_resolver

    resolver = resolve_board_step_resolver(
        pcb,
        project_root=project_root,
        embedded_only=embedded_only,
    )
    reference = next((p.value for p in footprint.properties if p.name == "Reference"), "?")
    result: list[tuple[Any, bytes]] = []
    for model in footprint.models:
        if model.hidden or (model.opacity is not None and model.opacity <= 0):
            continue
        resolved = resolver.resolve_model(
            footprint,
            model,
            reference=reference,
            warnings=warnings,
        )
        if resolved is not None:
            result.append((model, resolved.data))
    return result


# kcr's view of a cached C0 pair. It holds only what kcr reads, under Geometer's
# names and with Geometer's value types (every number a float), so art drawn
# from a cached result and from Geometer's own result is the same.

Point = tuple[float, float]


@dataclass(frozen=True, slots=True)
class IllustrationSegmentLine:
    kind: str = "line"


@dataclass(frozen=True, slots=True)
class IllustrationSegmentArc:
    radius: float
    direction: str
    major_arc: bool
    kind: str = "circular_arc_by_radius"


@dataclass(frozen=True, slots=True)
class IllustrationSegmentBezier:
    control_points: tuple[Point, ...]
    kind: str = "bezier"


IllustrationSegment = IllustrationSegmentLine | IllustrationSegmentArc | IllustrationSegmentBezier


@dataclass(frozen=True, slots=True)
class IllustrationRing:
    points: tuple[Point, ...]
    segs: tuple[IllustrationSegment, ...] | None = None


@dataclass(frozen=True, slots=True)
class IllustrationRegion:
    outer: IllustrationRing
    holes: tuple[IllustrationRing, ...] | None = None


@dataclass(frozen=True, slots=True)
class IllustrationLayer:
    regions: tuple[IllustrationRegion, ...]
    fill: str
    opacity: float


@dataclass(frozen=True, slots=True)
class IllustrationSurface:
    layers: tuple[IllustrationLayer, ...]


@dataclass(frozen=True, slots=True)
class IllustrationPath:
    points: tuple[Point, ...]
    segs: tuple[IllustrationSegment, ...]
    color: str
    width: float


@dataclass(frozen=True, slots=True)
class IllustrationPresentation:
    seam_width: float
    line_join: str


@dataclass(frozen=True, slots=True)
class IllustrationGeometry:
    empty: bool
    bounds: tuple[Point, Point] | None
    surfaces: tuple[IllustrationSurface, ...]
    paths: tuple[IllustrationPath, ...]
    presentation: IllustrationPresentation
    # Compared with the metadata's only; kept as stored.
    stats: dict
    fragment: dict
    warnings: tuple[str, ...]


@dataclass(frozen=True, slots=True)
class IllustrationMetadata:
    empty: bool
    # [min_x, min_y, min_z, max_x, max_y, max_z], as Geometer's.
    bounds_mm: tuple[float, ...] | None
    stats: dict
    fragment: dict
    warnings: tuple[str, ...]


@dataclass(frozen=True, slots=True)
class Illustration:
    metadata: IllustrationMetadata
    geometry: IllustrationGeometry


_NUMBER_TYPES = frozenset({int, float})
_METADATA_SCHEMA = "geometry.model_illustration_geometry.result.c0"
_GEOMETRY_SCHEMA = "geometry.mesh_illustration.geometry.c0"


def _object(value: object) -> dict:
    if type(value) is not dict:
        raise ValueError("expected an object")
    return value


def _list(value: object) -> list:
    if type(value) is not list:
        raise ValueError("expected an array")
    return value


def _text(value: object) -> str:
    if type(value) is not str:
        raise ValueError("expected a string")
    return value


def _flag(value: object) -> bool:
    if type(value) is not bool:
        raise ValueError("expected a boolean")
    return value


def _number(value: object) -> float:
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise ValueError("expected a number")
    number = float(value)
    if not math.isfinite(number):
        raise ValueError("expected a finite number")
    return number


def _points(value: object) -> tuple[Point, ...]:
    raw = _list(value)
    points = tuple([(float(x), float(y)) for x, y in raw])
    if not all(type(v) in _NUMBER_TYPES for p in raw for v in p):
        raise ValueError("expected numeric points")
    if not math.isfinite(sum(chain.from_iterable(points))):
        raise ValueError("expected finite points")
    return points


def _warnings(value: object) -> tuple[str, ...]:
    return tuple(_text(item) for item in _list(value))


def _schema(value: dict, expected: str) -> None:
    if value.get("schema") != expected:
        raise ValueError(f"expected {expected}")


def _segment(value: object) -> IllustrationSegment:
    seg = _object(value)
    kind = _text(seg["kind"])
    if kind == "line":
        return IllustrationSegmentLine()
    if kind == "circular_arc_by_radius":
        radius = _number(seg["radius"])
        if radius <= 0.0:
            raise ValueError("arc radius must be > 0")
        direction = _text(seg["direction"])
        if direction not in {"cw", "ccw"}:
            raise ValueError(f"invalid arc direction {direction!r}")
        return IllustrationSegmentArc(radius, direction, _flag(seg["major_arc"]))
    if kind == "bezier":
        cps = _points(seg["control_points"])
        if len(cps) not in {1, 2}:
            raise ValueError("bezier control_points must have 1 or 2 points")
        return IllustrationSegmentBezier(cps)
    raise ValueError(f"unknown segment kind {kind!r}")


def _ring(value: object) -> IllustrationRing:
    ring = _object(value)
    points = _points(ring["points"])
    raw_segs = ring.get("segs")
    if raw_segs is None:
        return IllustrationRing(points, None)
    segs = tuple(_segment(item) for item in _list(raw_segs))
    if len(segs) != len(points):
        raise ValueError("ring segs length must match points length")
    return IllustrationRing(points, segs)


def _region(value: object) -> IllustrationRegion:
    region = _object(value)
    outer = _ring(region["outer"])
    raw_holes = region.get("holes")
    holes = None if raw_holes is None else tuple(_ring(item) for item in _list(raw_holes))
    return IllustrationRegion(outer, holes)


def _layer(value: object) -> IllustrationLayer:
    layer = _object(value)
    return IllustrationLayer(
        tuple(_region(region) for region in _list(layer["regions"])),
        _text(layer["fill"]),
        _number(layer["opacity"]),
    )


def _path(value: object) -> IllustrationPath:
    path = _object(value)
    points = _points(path["points"])
    segs = tuple(_segment(item) for item in _list(path["segs"]))
    if len(points) != len(segs) + 1:
        raise ValueError("path points length must be segs length + 1")
    return IllustrationPath(points, segs, _text(path["color"]), _number(path["width"]))


def decode_illustration(payload: object) -> Illustration:
    """Read a cached ``{"metadata", "geometry"}`` C0 pair: a shape check, no validation.

    The kcr cache holds what Geometer's encoders wrote, so only the shape and
    value types kcr reads are checked. A bad entry raises ValueError (or
    KeyError or TypeError), and the cache discards it.
    """
    try:
        data = _object(payload)
        meta = _object(data["metadata"])
        geo = _object(data["geometry"])
        _schema(meta, _METADATA_SCHEMA)
        _schema(geo, _GEOMETRY_SCHEMA)
        if geo.get("length_unit") != "millimeter":
            raise ValueError("expected millimeter geometry")
        bounds_mm = None
        if "bounds_mm" in meta:
            bounds_mm = tuple(_number(v) for v in _list(meta["bounds_mm"]))
            if len(bounds_mm) != 6:
                raise ValueError("expected six bounds")
        bounds = None
        if "bounds" in geo:
            extent = _object(geo["bounds"])
            low, high = _points([extent["min"], extent["max"]])
            bounds = (low, high)
        presentation = _object(geo["presentation"])
        metadata = IllustrationMetadata(
            _flag(meta["empty"]),
            bounds_mm,
            _object(meta["stats"]),
            _object(meta["fragment"]),
            _warnings(meta["warnings"]),
        )
        geometry = IllustrationGeometry(
            _flag(geo["empty"]),
            bounds,
            tuple(
                IllustrationSurface(tuple(map(_layer, _list(_object(surface)["layers"]))))
                for surface in _list(geo["surfaces"])
            ),
            tuple(map(_path, _list(geo["paths"]))),
            IllustrationPresentation(
                _number(presentation["seam_width"]), _text(presentation["line_join"])
            ),
            _object(geo["stats"]),
            _object(geo["fragment"]),
            _warnings(geo["warnings"]),
        )
    except OverflowError as error:  # A number beyond float range.
        raise ValueError(str(error)) from error
    return Illustration(metadata, geometry)
