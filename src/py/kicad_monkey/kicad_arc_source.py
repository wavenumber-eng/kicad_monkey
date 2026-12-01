"""Effective PCB arc facts following pinned KiCad integer Source geometry.

The numerical rules follow KiCad caf7377e9cb6fa1535ec3596dcb8c99bf44a996e
parseBoardUnits, CalcArcCenter and SHAPE_ARC. Inputs remain unmodified; this
operation does not construct a domain shape or change a source record.
"""

import math
import sys

from ._api_markers import public_api

_PCB_LIMIT = 2_147_483_637
_CENTER_MIN = -2_147_483_548
_CENTER_MAX = 2_147_483_547


def _div(a, b):
    if b == 0:
        if a == 0:
            return math.nan
        return math.copysign(math.inf, a * math.copysign(1.0, b))
    return a / b


def _square(value):
    return value * value


def _sqrt(value):
    # C++ IEEE arithmetic keeps an invalid uncertainty as NaN. It does not
    # replace an otherwise defined center or qualify a grid snap.
    return math.nan if value < 0 else math.sqrt(value)


def _ratio_product(numerator, denominator):
    # Keep the pinned expression's left-associative division/multiplication.
    return _div(_div(numerator, denominator) * numerator, denominator)


def _source_angle(x, y):
    if y == 0:
        return 0.0 if x >= 0 else -180.0
    if x == 0:
        return 90.0 if y >= 0 else -90.0
    if x == y:
        return 45.0 if x >= 0 else -135.0
    if x == -y:
        return -45.0 if x >= 0 else 135.0
    return math.atan2(y, x) / (math.pi / 180.0)


def _round_iu(value):
    if not math.isfinite(value):
        raise ValueError("effective PCB arc has an undefined integer coordinate")
    if isinstance(value, int) or value.is_integer():
        return int(value)
    fraction, integral = math.modf(abs(value))
    rounded = int(integral) + (fraction >= 0.5)
    return -rounded if value < 0 else rounded


def _point_iu(point):
    if not isinstance(point, (tuple, list)) or len(point) != 2:
        raise TypeError("effective PCB arc requires three source mm coordinate pairs")
    values = []
    for coordinate in point:
        if isinstance(coordinate, bool) or not isinstance(coordinate, (int, float)):
            raise TypeError("effective PCB arc coordinates must be finite numbers")
        value = float(coordinate)
        if not math.isfinite(value):
            raise ValueError("effective PCB arc coordinates must be finite")
        scaled = value * 1_000_000.0
        values.append(_round_iu(max(-_PCB_LIMIT, min(_PCB_LIMIT, scaled))))
    return tuple(values)


def _source_cross(start, mid, end):
    first = (end[0] - mid[0]) * (start[1] - mid[1])
    second = (end[1] - mid[1]) * (start[0] - mid[0])
    cross = first - second
    if any(value < -(1 << 63) or value > (1 << 63) - 1 for value in (first, second, cross)):
        raise ValueError("effective PCB arc orientation exceeds the defined source integer range")
    return cross


def _center(start, mid, end):
    sx, sy = map(float, start)
    mx, my = map(float, mid)
    ex, ey = map(float, end)
    if max(sx, mx, ex) - min(sx, mx, ex) < 5 and max(sy, my, ey) - min(sy, my, ey) < 5:
        return ((sx + mx + ex) / 3, (sy + my + ey) / 3)
    dx1, dy1, dx2, dy2 = mx - sx, my - sy, ex - mx, ey - my
    if dx1 == 0 and dy2 == 0 or dy1 == 0 and dx2 == 0:
        return ((sx + ex) / 2, (sy + ey) / 2)
    if dx1 == 0:
        dx1 = sys.float_info.epsilon
    if dx2 == 0:
        dx2 = -sys.float_info.epsilon
    slope1, slope2 = dy1 / dx1, dy2 / dx2
    error1 = slope1 * _sqrt(_square(_div(.5, dy1)) + _square(_div(.5, dx1)))
    error2 = slope2 * _sqrt(_square(_div(.5, dy2)) + _square(_div(.5, dx2)))
    if slope1 == slope2:
        if start == end:
            return ((sx + mx) / 2, (sy + my) / 2)
        slope1 += sys.float_info.epsilon
        slope2 -= sys.float_info.epsilon
    if slope1 == 0:
        slope1 = 1e-10
    if slope2 == 0:
        slope2 = 1e-10
    diagonal = math.sqrt(.5)
    term1 = slope1 * slope2 * (sy - ey)
    delta1 = term1 * _sqrt(_ratio_product(error1, slope1) + _ratio_product(error2, slope2) + _ratio_product(diagonal, sy - ey))
    term2 = slope2 * (sx + mx)
    delta2 = term2 * _sqrt(_ratio_product(error2, slope2) + _ratio_product(diagonal, sx + mx))
    term3 = slope1 * (mx + ex)
    delta3 = term3 * _sqrt(_ratio_product(error1, slope1) + _ratio_product(diagonal, mx + ex))
    denominator = 2 * (slope2 - slope1)
    delta_denominator = 2 * _sqrt(error2 * error2 + error1 * error1)
    numerator = term1 + term2 - term3
    delta_numerator = _sqrt(delta1 * delta1 + delta2 * delta2 + delta3 * delta3)
    cx = _div(numerator, denominator)
    delta_x = cx * _sqrt(_ratio_product(delta_numerator, numerator) + _ratio_product(delta_denominator, denominator))
    offset = (sx + mx) / 2 - cx
    delta_offset = _sqrt(1 / 8 + delta_x * delta_x)
    term_y = offset / slope1
    delta_term_y = term_y * _sqrt(_ratio_product(delta_offset, offset) + _ratio_product(error1, slope1))
    cy = term_y + (sy + my) / 2
    delta_y = _sqrt(delta_term_y * delta_term_y + 1 / 8)
    if math.isnan(cx) or math.isnan(cy):
        raise ValueError("effective PCB arc centre is undefined")
    if math.isfinite(cx) and math.isfinite(cy):
        for grid in (100.0, 10.0):
            snapped_x = math.floor((cx + grid / 2) / grid) * grid
            snapped_y = math.floor((cy + grid / 2) / grid) * grid
            if abs(snapped_x - cx) < delta_x and abs(snapped_y - cy) < delta_y:
                return (snapped_x, snapped_y)
    return (cx, cy)


@public_api
def effective_pcb_arc_geometry(start_mm, mid_mm, end_mm):
    """Return seven existing tuple facts in Source right/down PCB integer units.

    The result is (start, mid, end, centre, radius, start degrees, sweep degrees).
    Full circles return 360; zero radius is explicit. Nonfinite/undefined input
    refuses rather than substituting a chord or an application geometry.
    """
    start, mid, end = map(_point_iu, (start_mm, mid_mm, end_mm))
    cross = None if start == end else _source_cross(start, mid, end)
    cx, cy = _center(start, mid, end)
    center = (_round_iu(max(_CENTER_MIN, min(_CENTER_MAX, cx))),
              _round_iu(max(_CENTER_MIN, min(_CENTER_MAX, cy))))
    dx, dy = float(start[0] - center[0]), float(start[1] - center[1])
    radius = math.sqrt(dx * dx + dy * dy)
    raw_start = _source_angle(dx, dy)
    start_angle = raw_start + 360.0 if raw_start < 0 else raw_start
    if start == end:
        sweep = 360.0
    else:
        end_angle = _source_angle(end[0] - center[0], end[1] - center[1])
        sweep = end_angle - raw_start
        ccw = cross > 0
        if ccw and sweep < 0:
            sweep += 360
        elif not ccw and sweep > 0:
            sweep -= 360
    return start, mid, end, center, radius, start_angle, sweep
