"""PCB dimension measurements from pinned KiCad integer source geometry."""

import math

from ._api_markers import public_api
from .kicad_arc_source import _point_iu, _round_iu


@public_api
def resolved_dimension_points_iu(dimension) -> tuple[tuple[int, int], ...]:
    """Read witness points through KiCad parseBoardUnits, preserving raw records."""
    return tuple(_point_iu(point) for point in dimension.points)


@public_api
def resolved_dimension_measurement_mm(dimension) -> float | None:
    """Resolve aligned/orthogonal measurement; center/leader marks measure nothing.

    Uses parseBoardUnits and PCB_DIM_*::updateGeometry at KiCad
    caf7377e9cb6fa1535ec3596dcb8c99bf44a996e. Source records are untouched.
    Other dimension families remain outside this bounded operation.
    """
    kind = dimension.dimension_type
    if kind not in {"aligned", "orthogonal", "center", "leader"}:
        raise ValueError("unsupported source dimension measurement family")
    points = resolved_dimension_points_iu(dimension)
    if len(points) != 2:
        raise ValueError("source dimension measurement requires two witness points")
    if kind in {"center", "leader"}:
        return None
    (sx, sy), (ex, ey) = points
    dx, dy = ex - sx, ey - sy
    if abs(dx) > 2_147_483_647 or abs(dy) > 2_147_483_647:
        raise ValueError("source dimension delta exceeds defined integer range")
    if kind == "orthogonal":
        effective_orientation = dimension.effective_orientation()
        measured = abs(ey - sy) if effective_orientation == 1 else abs(ex - sx)
    else:
        # VECTOR2I::EuclideanNorm rounds before PCB_DIM_ALIGNED stores it.
        if abs(dx) == abs(dy):
            norm = abs(dx) * math.sqrt(2.0)
        elif dx == 0:
            norm = abs(dy)
        elif dy == 0:
            norm = abs(dx)
        else:
            norm = math.hypot(dx, dy)
        measured = _round_iu(norm)
    if measured > 2_147_483_647:
        raise ValueError("source dimension measurement exceeds defined integer range")
    return measured / 1_000_000.0
