"""Geometer-backed STEP projection helpers for KiCad assembly overlays."""

from __future__ import annotations

import hashlib
import json
import logging
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any, Literal

from geometer import ModelHlrProjectionRequestC0, decode_contract_json

from .kicad_cruncher_geometer_workers import GeometerWorkers, HlrJob
from .kicad_cruncher_pcb_illustration import (
    DEFAULT_ARC_TOLERANCE_MM,
    DEFAULT_LINE_MODE,
    IllustrationSegment,
    IllustrationSegmentArc,
    IllustrationSegmentBezier,
    IllustrationSegmentLine,
    normalize_arc_tolerance_mm,
    normalize_line_mode,
)

if TYPE_CHECKING:
    from collections.abc import Iterable

log = logging.getLogger(__name__)

_ProjectionSide = Literal["top", "bottom"]
_CacheKey = tuple[object, ...]


@dataclass(frozen=True)
class _AssemblyProjectionOptions:
    side: _ProjectionSide
    projection_algorithm: str | None = None
    outline_algorithm: str | None = None
    fast: Mapping[str, object] | None = None
    curves: Mapping[str, object] | None = None
    round_digits: int = 3
    include_visible: bool = True
    include_outline: bool = True
    mesh_linear_deflection: float | None = None
    mesh_angular_deflection: float | None = None
    mesh_relative: bool | None = None
    edge_flags: Mapping[str, bool] | None = None

    def __post_init__(self) -> None:
        # Validate before the caller's recoverable per-model error handling.
        _apply_backend_options({}, self)


@dataclass(frozen=True)
class _AssemblyProjectedArc:
    start: tuple[float, float]
    end: tuple[float, float]
    center: tuple[float, float]
    radius: float
    extent_rad: float
    ccw: bool
    full_circle: bool


@dataclass(frozen=True)
class _AssemblyProjectedPath:
    points: tuple[tuple[float, float], ...]
    segs: tuple[IllustrationSegment, ...]


@dataclass(frozen=True)
class _AssemblyProjectedGeometry:
    outline_line_segments: tuple[tuple[tuple[float, float], tuple[float, float]], ...]
    outline_arcs: tuple[_AssemblyProjectedArc, ...]
    detail_line_segments: tuple[tuple[tuple[float, float], tuple[float, float]], ...]
    detail_arcs: tuple[_AssemblyProjectedArc, ...]
    outline_paths: tuple[_AssemblyProjectedPath, ...] = ()
    detail_paths: tuple[_AssemblyProjectedPath, ...] = ()

    @property
    def is_empty(self) -> bool:
        return (
            not self.outline_paths
            and not self.detail_paths
            and not self.outline_line_segments
            and not self.outline_arcs
            and not self.detail_line_segments
            and not self.detail_arcs
        )


@dataclass(frozen=True)
class _ProjectionRequest:
    """One footprint model's projection, as ``_AssemblyProjectionCache.project`` takes it."""

    model_hash: str
    step_bytes: bytes
    pose_signature: tuple[float, ...]
    transform_matrix: object
    options: _AssemblyProjectionOptions
    model_label: str | None = None


class _AssemblyProjectionCache:
    """Caches Geometer HLR results for repeated component model projections.

    Results are reused within a process. Projections run on the command's
    Geometer worker pool (``workers``), which keeps A0 results in the kcr cache
    as product ``geometer-hlr``, shared with Rust pcb-svg.
    """

    def __init__(self) -> None:
        self._projection_by_key: dict[_CacheKey, _AssemblyProjectedGeometry] = {}
        self._failures: dict[_CacheKey, Exception] = {}
        self.workers: GeometerWorkers | None = None

    def build_cache_key(
        self,
        *,
        model_hash: str,
        pose_signature: tuple[float, ...],
        options: _AssemblyProjectionOptions,
    ) -> _CacheKey:
        return (
            str(model_hash),
            str(options.side),
            str(options.projection_algorithm or ""),
            str(options.outline_algorithm or ""),
            json.dumps(dict(options.fast or {}), sort_keys=True, allow_nan=False),
            json.dumps(_resolved_curves(options.curves), sort_keys=True, allow_nan=False),
            int(max(0, options.round_digits)),
            bool(options.include_visible),
            bool(options.include_outline),
            None
            if options.mesh_linear_deflection is None
            else float(options.mesh_linear_deflection),
            None
            if options.mesh_angular_deflection is None
            else float(options.mesh_angular_deflection),
            None if options.mesh_relative is None else bool(options.mesh_relative),
            tuple(sorted((str(k), bool(v)) for k, v in (options.edge_flags or {}).items())),
            tuple(float(value) for value in pose_signature),
        )

    def project(
        self,
        *,
        model_hash: str,
        step_bytes: bytes,
        pose_signature: tuple[float, ...],
        transform_matrix: object,
        options: _AssemblyProjectionOptions,
        model_label: str | None = None,
    ) -> tuple[_CacheKey, _AssemblyProjectedGeometry]:
        cache_key = self.build_cache_key(
            model_hash=model_hash,
            pose_signature=pose_signature,
            options=options,
        )
        cached = self._projection_by_key.get(cache_key)
        if cached is not None:
            return cache_key, cached
        failure = self._failures.get(cache_key)
        if failure is not None:
            raise failure

        label = str(model_label or "").strip() or f"hash:{str(model_hash)[:12]}"
        projected = self._project_with_geometer(
            step_bytes=bytes(step_bytes),
            transform_matrix=transform_matrix,
            options=options,
            model_hash=str(model_hash),
            model_label=label,
        )
        self._projection_by_key[cache_key] = projected
        return cache_key, projected

    def prefetch(self, requests: Iterable[_ProjectionRequest]) -> None:
        """A view's first pass: each unique projection once, all misses together.

        Hits load from the kcr cache first; the misses then go to the worker
        pool at once. A failed projection is remembered and raised again by
        ``project``, whose caller warns and draws the footprint's fallback.
        """
        jobs: dict[_CacheKey, tuple[_ProjectionRequest, HlrJob]] = {}
        for request in requests:
            key = self.build_cache_key(
                model_hash=request.model_hash,
                pose_signature=request.pose_signature,
                options=request.options,
            )
            if key in self._projection_by_key or key in self._failures or key in jobs:
                continue
            try:
                job = _hlr_job(request)
            except (TypeError, ValueError) as exc:
                self._failures[key] = exc
                continue
            jobs[key] = (request, job)
        if not jobs:
            return
        results = self._run([job for _request, job in jobs.values()])
        for key, (request, job) in jobs.items():
            result = results[job.key]
            if isinstance(result, Exception):
                self._failures[key] = result
                continue
            self._projection_by_key[key] = _projected_geometry(result, request.options)

    def _run(self, jobs: list[HlrJob]) -> dict[str, Any]:
        if self.workers is not None:
            return self.workers.project(jobs, _announce)
        with GeometerWorkers(1, None) as workers:
            return workers.project(jobs, _announce)

    def _project_with_geometer(
        self,
        *,
        step_bytes: bytes,
        transform_matrix: object,
        options: _AssemblyProjectionOptions,
        model_hash: str | None = None,
        model_label: str | None = None,
    ) -> _AssemblyProjectedGeometry:
        request = _ProjectionRequest(
            model_hash=model_hash or hashlib.sha256(step_bytes).hexdigest(),
            step_bytes=step_bytes,
            pose_signature=(),
            transform_matrix=transform_matrix,
            options=options,
            model_label=model_label,
        )
        job = _hlr_job(request)
        result = self._run([job])[job.key]
        if isinstance(result, Exception):
            raise result
        return _projected_geometry(result, options)

    def _hlr_options_for_geometer(
        self,
        options: _AssemblyProjectionOptions,
        *,
        round_digits: int,
    ) -> dict[str, object]:
        return hlr_option_controls(options, round_digits=round_digits)

    @staticmethod
    def _dedupe_segments(
        segments: list[tuple[tuple[float, float], tuple[float, float]]],
        *,
        round_digits: int,
    ) -> tuple[tuple[tuple[float, float], tuple[float, float]], ...]:
        deduped: list[tuple[tuple[float, float], tuple[float, float]]] = []
        seen: set[tuple[float, float, float, float]] = set()
        for (x1, y1), (x2, y2) in segments:
            rx1 = round(float(x1), round_digits)
            ry1 = round(float(y1), round_digits)
            rx2 = round(float(x2), round_digits)
            ry2 = round(float(y2), round_digits)
            if rx1 == rx2 and ry1 == ry2:
                continue
            if rx1 > rx2 or (rx1 == rx2 and ry1 > ry2):
                rx1, ry1, rx2, ry2 = rx2, ry2, rx1, ry1
            key = (rx1, ry1, rx2, ry2)
            if key in seen:
                continue
            seen.add(key)
            deduped.append(((rx1, ry1), (rx2, ry2)))
        return tuple(deduped)

    @staticmethod
    def _dedupe_arcs(
        arcs: list[_AssemblyProjectedArc],
        *,
        round_digits: int,
    ) -> tuple[_AssemblyProjectedArc, ...]:
        deduped: list[_AssemblyProjectedArc] = []
        seen: set[_CacheKey] = set()
        for arc in arcs:
            start = (
                round(float(arc.start[0]), round_digits),
                round(float(arc.start[1]), round_digits),
            )
            end = (
                round(float(arc.end[0]), round_digits),
                round(float(arc.end[1]), round_digits),
            )
            center = (
                round(float(arc.center[0]), round_digits),
                round(float(arc.center[1]), round_digits),
            )
            radius = round(float(arc.radius), round_digits)
            if arc.full_circle:
                key = ("full", center[0], center[1], radius)
            else:
                key = (
                    "arc",
                    start[0],
                    start[1],
                    end[0],
                    end[1],
                    center[0],
                    center[1],
                    radius,
                    round(float(arc.extent_rad), max(round_digits, 3)),
                    bool(arc.ccw),
                )
            if key in seen:
                continue
            seen.add(key)
            deduped.append(
                _AssemblyProjectedArc(
                    start=start,
                    end=end,
                    center=center,
                    radius=radius,
                    extent_rad=float(arc.extent_rad),
                    ccw=bool(arc.ccw),
                    full_circle=bool(arc.full_circle),
                )
            )
        return tuple(deduped)


def _resolved_curves(raw: Mapping[str, object] | None) -> dict[str, object]:
    if raw is None:
        return {
            "line_mode": DEFAULT_LINE_MODE,
            "arc_tolerance_mm": DEFAULT_ARC_TOLERANCE_MM,
        }
    return {
        "line_mode": normalize_line_mode(raw.get("line_mode"), DEFAULT_LINE_MODE),
        "arc_tolerance_mm": normalize_arc_tolerance_mm(
            raw.get("arc_tolerance_mm"), DEFAULT_ARC_TOLERANCE_MM
        ),
    }


def hlr_option_controls(
    options: _AssemblyProjectionOptions, *, round_digits: int
) -> dict[str, object]:
    """The C0 request's options apart from views and transform, as Rust's.

    Only controls the style sets are sent; omission selects Geometer's
    defaults, Fast detail and Fast Mesh Shadow outlines.
    """
    controls: dict[str, object] = {
        "output_outline": bool(options.include_outline),
        "output_detail": True,
        "output_bbox": True,
        "strip_root_placement": False,
        "round_digits": round_digits,
        "curves": _resolved_curves(options.curves),
    }
    for name in (
        "projection_algorithm",
        "outline_algorithm",
        "mesh_linear_deflection",
        "mesh_angular_deflection",
        "mesh_relative",
    ):
        value = getattr(options, name)
        if value is not None:
            controls[name] = value
    if options.fast is not None:
        controls["fast"] = dict(options.fast)
    return controls


def _announce(job: HlrJob) -> None:
    log.info(
        "Computing Geometer HLR STEP projection: %s (hash=%s, side=%s)",
        job.label or f"hash:{job.sha256[:12]}",
        job.sha256[:12],
        job.side,
    )


def hlr_request_options(transform_matrix: object, options: _AssemblyProjectionOptions) -> Any:
    """The ``geometer-hlr/c0`` request, equal to Rust's ``hlr_request_options``.

    One view ``"view"`` along the side's normal with +Y up; the row-major
    ``model_transform`` is the rotation-free local pose (the footprint turn
    stays a 2D placement, exact for lines/curves under the vertical camera).
    """
    bottom = str(options.side).strip().lower() == "bottom"
    direction = [0.0, 0.0, -1.0 if bottom else 1.0]
    payload: dict[str, object] = {
        "schema": "geometry.model_hlr_projection.request.c0",
        "views": [{"id": "view", "direction": direction, "up": [0.0, 1.0, 0.0]}],
        "model_transform": [
            value for row in _matrix4_for_geometer(transform_matrix) for value in row
        ],
        **hlr_option_controls(options, round_digits=int(max(0, options.round_digits))),
    }
    return decode_contract_json(
        ModelHlrProjectionRequestC0, json.dumps(payload, allow_nan=False)
    )


def _hlr_job(request: _ProjectionRequest) -> HlrJob:
    return HlrJob(
        request.model_hash,
        bytes(request.step_bytes),
        hlr_request_options(request.transform_matrix, request.options),
        label=str(request.model_label or ""),
        side=str(request.options.side),
    )


def _projected_geometry(
    result: Any, options: _AssemblyProjectionOptions
) -> _AssemblyProjectedGeometry:
    """Model-local projected geometry from one C0 result's single view."""
    round_digits = int(max(0, options.round_digits))
    view = result.views[0] if result.views else None
    outline = view.modes.outline if view is not None else None
    detail = view.modes.detail if view is not None else None
    dedupe_segments = _AssemblyProjectionCache._dedupe_segments
    dedupe_arcs = _AssemblyProjectionCache._dedupe_arcs
    projected = _AssemblyProjectedGeometry(
        outline_line_segments=dedupe_segments(_segments(outline), round_digits=round_digits),
        outline_arcs=dedupe_arcs(_arcs(outline), round_digits=round_digits),
        detail_line_segments=dedupe_segments(_segments(detail), round_digits=round_digits),
        detail_arcs=dedupe_arcs(_arcs(detail), round_digits=round_digits),
        outline_paths=_paths(outline),
        detail_paths=_paths(detail),
    )
    return _normalize_projected_geometry(
        projected, flip_x=str(options.side).strip().lower() == "bottom"
    )


def _convert_segment(seg: Any) -> IllustrationSegment:
    kind = str(getattr(getattr(seg, "kind", None), "value", getattr(seg, "kind", "line")))
    if kind == "circular_arc_by_radius":
        direction = str(getattr(seg.direction, "value", seg.direction))
        return IllustrationSegmentArc(float(seg.radius), direction, bool(seg.major_arc))
    if kind == "bezier":
        cps = tuple((float(p[0]), float(p[1])) for p in seg.control_points)
        return IllustrationSegmentBezier(cps)
    return IllustrationSegmentLine()


def _paths(mode: Any) -> tuple[_AssemblyProjectedPath, ...]:
    if mode is None:
        return ()
    raw_paths = getattr(mode, "paths", None)
    if not raw_paths:
        return ()
    out: list[_AssemblyProjectedPath] = []
    for path in raw_paths:
        pts = tuple((float(p[0]), float(p[1])) for p in path.points)
        segs = tuple(_convert_segment(seg) for seg in path.segs)
        if len(pts) >= 2 and len(segs) == len(pts) - 1:
            out.append(_AssemblyProjectedPath(points=pts, segs=segs))
    return tuple(out)


def _segments(mode: Any) -> list[tuple[tuple[float, float], tuple[float, float]]]:
    if mode is None:
        return []
    return [((float(x1), float(y1)), (float(x2), float(y2))) for x1, y1, x2, y2 in mode.segments]


def _arcs(mode: Any) -> list[_AssemblyProjectedArc]:
    if mode is None:
        return []
    return [
        _AssemblyProjectedArc(
            start=(float(arc.start[0]), float(arc.start[1])),
            end=(float(arc.end[0]), float(arc.end[1])),
            center=(float(arc.center[0]), float(arc.center[1])),
            radius=float(arc.radius),
            extent_rad=float(arc.extent_rad),
            ccw=bool(arc.ccw),
            full_circle=bool(arc.full_circle),
        )
        for arc in mode.arcs
    ]


def _apply_backend_options(
    target: dict[str, object], options: _AssemblyProjectionOptions,
) -> None:
    algorithm = str(options.projection_algorithm or "fast").strip().lower()
    if algorithm != "fast":
        raise ValueError("assembly_hlr.projection_algorithm must be fast")
    outline = options.outline_algorithm or "fast-mesh-shadow"
    if outline not in {"fast-mesh-shadow", "mesh-shadow"}:
        raise ValueError("assembly_hlr.outline_algorithm must be mesh-shadow or fast-mesh-shadow")
    if not options.include_visible or not options.include_outline or options.edge_flags:
        raise ValueError("Use assembly_hlr.fast to control Fast HLR edge candidates.")
    target["projection_algorithm"] = algorithm
    target["outline_algorithm"] = outline
    if options.fast is not None:
        target["fast"] = dict(options.fast)
    target["curves"] = _resolved_curves(options.curves)


def _matrix4_for_geometer(matrix: object) -> list[list[float]]:
    to_list = getattr(matrix, "tolist", None)
    if callable(to_list):
        matrix = to_list()
    values = _sequence_values(matrix)
    if values is None:
        raise ValueError("transform_matrix must be a 4x4 matrix or flat 16-value sequence")
    if len(values) == 16 and not _is_nested_sequence(values):
        flat = [_float_value(value) for value in values]
        return [flat[idx : idx + 4] for idx in range(0, 16, 4)]
    if len(values) != 4:
        raise ValueError("transform_matrix must be a 4x4 matrix or flat 16-value sequence")
    rows: list[list[float]] = []
    for row in values:
        row_values = _sequence_values(row)
        if row_values is None or len(row_values) != 4:
            raise ValueError("transform_matrix rows must contain 4 values")
        rows.append([_float_value(value) for value in row_values])
    return rows


def _float_value(raw: object) -> float:
    if not isinstance(raw, int | float | str):
        raise TypeError(f"Expected numeric value, got {type(raw).__name__}")
    return float(raw)


def _sequence_values(raw: object) -> list[object] | None:
    if not isinstance(raw, Sequence) or isinstance(raw, str | bytes | bytearray):
        return None
    return list(raw)


def _is_nested_sequence(values: Sequence[object]) -> bool:
    return any(
        isinstance(value, Sequence) and not isinstance(value, str | bytes | bytearray)
        for value in values
    )


def _flip_segment_x(seg: IllustrationSegment) -> IllustrationSegment:
    if isinstance(seg, IllustrationSegmentArc):
        return IllustrationSegmentArc(
            radius=seg.radius,
            direction="ccw" if seg.direction == "cw" else "cw",
            major_arc=seg.major_arc,
        )
    if isinstance(seg, IllustrationSegmentBezier):
        return IllustrationSegmentBezier(
            control_points=tuple(_flip_point_x(cp) for cp in seg.control_points)
        )
    return seg


def _flip_path_x(path: _AssemblyProjectedPath) -> _AssemblyProjectedPath:
    return _AssemblyProjectedPath(
        points=tuple(_flip_point_x(p) for p in path.points),
        segs=tuple(_flip_segment_x(s) for s in path.segs),
    )


def _normalize_projected_geometry(
    geometry: _AssemblyProjectedGeometry,
    *,
    flip_x: bool,
) -> _AssemblyProjectedGeometry:
    if not flip_x:
        return geometry
    return _AssemblyProjectedGeometry(
        outline_line_segments=tuple(
            (_flip_point_x(start), _flip_point_x(end))
            for start, end in geometry.outline_line_segments
        ),
        outline_arcs=tuple(_flip_arc_x(arc) for arc in geometry.outline_arcs),
        detail_line_segments=tuple(
            (_flip_point_x(start), _flip_point_x(end))
            for start, end in geometry.detail_line_segments
        ),
        detail_arcs=tuple(_flip_arc_x(arc) for arc in geometry.detail_arcs),
        outline_paths=tuple(_flip_path_x(path) for path in geometry.outline_paths),
        detail_paths=tuple(_flip_path_x(path) for path in geometry.detail_paths),
    )


def _flip_point_x(point: tuple[float, float]) -> tuple[float, float]:
    return -float(point[0]), float(point[1])


def _flip_arc_x(arc: _AssemblyProjectedArc) -> _AssemblyProjectedArc:
    return _AssemblyProjectedArc(
        start=_flip_point_x(arc.start),
        end=_flip_point_x(arc.end),
        center=_flip_point_x(arc.center),
        radius=arc.radius,
        extent_rad=arc.extent_rad,
        ccw=bool(arc.ccw) if arc.full_circle else not bool(arc.ccw),
        full_circle=arc.full_circle,
    )


_GLOBAL_ASSEMBLY_PROJECTION_CACHE = _AssemblyProjectionCache()


def _get_assembly_projection_cache() -> _AssemblyProjectionCache:
    return _GLOBAL_ASSEMBLY_PROJECTION_CACHE


__all__ = [
    "_AssemblyProjectedArc",
    "_AssemblyProjectedGeometry",
    "_AssemblyProjectedPath",
    "_AssemblyProjectionOptions",
    "_get_assembly_projection_cache",
]
