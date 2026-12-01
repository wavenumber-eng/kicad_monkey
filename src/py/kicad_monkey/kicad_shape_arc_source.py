"""PCB arc owner facts from pinned EDA_SHAPE, distinct from SHAPE_ARC facts."""

import math

from ._api_markers import public_api
from .kicad_arc_source import _center, _point_iu, _round_iu, _source_angle


def _defined_i32(value):
    if not -(1 << 31) <= value <= (1 << 31) - 1:
        raise ValueError("PCB shape arc exceeds defined Source integer arithmetic")
    return value


def _radial(point, center):
    return tuple(_defined_i32(a - b) for a, b in zip(point, center, strict=True))


def _angles(start, end, center):
    first = _source_angle(*_radial(start, center))
    last = _source_angle(*_radial(end, center))
    if last == first:
        last = first + 360.0
    while last < first:
        last += 360.0
    return first, last


def _calculated_mid(start, end, center):
    first, last = _angles(start, end, center)
    angle = -(last - first) / 2.0
    while angle < 0.0:
        angle += 360.0
    while angle >= 360.0:
        angle -= 360.0
    x, y = _radial(start, center)
    if angle == 0.0:
        rotated = x, y
    elif angle == 90.0:
        rotated = y, _defined_i32(-x)
    elif angle == 180.0:
        rotated = _defined_i32(-x), _defined_i32(-y)
    elif angle == 270.0:
        rotated = _defined_i32(-y), x
    else:
        radians = angle * (math.pi / 180.0)
        sine, cosine = math.sin(radians), math.cos(radians)
        rotated = (_defined_i32(_round_iu(y * sine + x * cosine)),
                   _defined_i32(_round_iu(y * cosine - x * sine)))
    return tuple(_defined_i32(a + b) for a, b in zip(rotated, center, strict=True))


@public_api
def pcb_shape_arc_input_points(start_mm, mid_mm, end_mm):
    """Return original parser-unit points without resolving any arc geometry."""
    return tuple(map(_point_iu, (start_mm, mid_mm, end_mm)))


@public_api
def effective_pcb_shape_arc_geometry(start_mm, mid_mm, end_mm):
    """Return actual PCB owner state in Source right/down integer units.

    Tuple: (normalized start, returned mid, normalized end, center, integer
    drawing radius, start degrees, end degrees, sweep degrees, ends swapped).
    This mirrors pinned EDA_SHAPE acquisition/cache/winding and PCB drawing;
    it does not claim the separately configured board-outline construction.
    Undefined integer arithmetic refuses rather than changing Source geometry.
    """
    start, mid, end = map(_point_iu, (start_mm, mid_mm, end_mm))
    center = tuple(_defined_i32(_round_iu(value)) for value in _center(start, mid, end))
    calculated_mid = _calculated_mid(start, end, center)
    delta = _radial(calculated_mid, mid)
    radial = _radial(calculated_mid, center)
    swapped = sum(float(value) * float(value) for value in delta) > sum(
        float(value) * float(value) for value in radial
    )
    original_start, original_end = start, end
    if swapped:
        start, end = end, start
    returned_mid = (mid if (start, end) == (original_start, original_end)
                    else _calculated_mid(start, end, center))
    first, last = _angles(start, end, center)
    x, y = _radial(start, center)
    radius = max(1, _round_iu(min(math.sqrt(float(x) * x + float(y) * y),
                                ((1 << 31) - 1) / 2.0)))
    return start, returned_mid, end, center, radius, first, last, last - first, swapped
