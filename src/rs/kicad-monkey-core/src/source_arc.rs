//! Effective PCB arc facts, following pinned KiCad parseBoardUnits,
//! CalcArcCenter and SHAPE_ARC at caf7377e9cb6fa1535ec3596dcb8c99bf44a996e.
//! This numerical Source operation does not mutate DTOs or create domain shapes.

use crate::{Error, ErrorKind, PcbPoint};

type Point = (i64, i64);
const PCB_LIMIT: f64 = 2_147_483_637.0;
const CENTER_MIN: f64 = -2_147_483_548.0;
const CENTER_MAX: f64 = 2_147_483_547.0;

/// Return (start IU, mid IU, end IU, centre IU, radius IU, start degrees,
/// sweep degrees) in Source right/down coordinates. Full circles return 360;
/// zero radius stays explicit. Nonfinite input or an undefined centre refuses.
#[allow(
    clippy::type_complexity,
    reason = "public arc geometry tuple preserves the stable Source return shape"
)]
pub fn effective_pcb_arc_geometry(
    points: [PcbPoint; 3],
) -> Result<(Point, Point, Point, Point, f64, f64, f64), Error> {
    let [start, mid, end] = points.map(point_iu);
    let (start, mid, end) = (start?, mid?, end?);
    let cross = if start == end {
        None
    } else {
        Some(source_cross(start, mid, end)?)
    };
    let (cx, cy) = center(start, mid, end)?;
    let center = (
        cx.clamp(CENTER_MIN, CENTER_MAX).round() as i64,
        cy.clamp(CENTER_MIN, CENTER_MAX).round() as i64,
    );
    let (dx, dy) = ((start.0 - center.0) as f64, (start.1 - center.1) as f64);
    let radius = (dx * dx + dy * dy).sqrt();
    let raw_start = source_angle(dx, dy);
    let start_angle = if raw_start < 0.0 {
        raw_start + 360.0
    } else {
        raw_start
    };
    let sweep = if start == end {
        360.0
    } else {
        let mut angle =
            source_angle((end.0 - center.0) as f64, (end.1 - center.1) as f64) - raw_start;
        if cross.unwrap() > 0 {
            if angle < 0.0 {
                angle += 360.0;
            }
        } else if angle > 0.0 {
            angle -= 360.0;
        }
        angle
    };
    Ok((start, mid, end, center, radius, start_angle, sweep))
}

pub(crate) fn point_iu(point: PcbPoint) -> Result<Point, Error> {
    let coordinate = |value: f64| {
        if !value.is_finite() {
            return Err(invalid("effective PCB arc coordinates must be finite"));
        }
        Ok((value * 1_000_000.0).clamp(-PCB_LIMIT, PCB_LIMIT).round() as i64)
    };
    Ok((coordinate(point.x)?, coordinate(point.y)?))
}

fn source_cross(start: Point, mid: Point, end: Point) -> Result<i64, Error> {
    let first = (end.0 - mid.0).checked_mul(start.1 - mid.1);
    let second = (end.1 - mid.1).checked_mul(start.0 - mid.0);
    first
        .zip(second)
        .and_then(|(first, second)| first.checked_sub(second))
        .ok_or_else(|| {
            invalid("effective PCB arc orientation exceeds the defined source integer range")
        })
}

pub(crate) fn source_angle(x: f64, y: f64) -> f64 {
    if y == 0.0 {
        return if x >= 0.0 { 0.0 } else { -180.0 };
    }
    if x == 0.0 {
        return if y >= 0.0 { 90.0 } else { -90.0 };
    }
    if x == y {
        return if x >= 0.0 { 45.0 } else { -135.0 };
    }
    if x == -y {
        return if x >= 0.0 { -45.0 } else { 135.0 };
    }
    y.atan2(x) / (std::f64::consts::PI / 180.0)
}

pub(crate) fn center(start: Point, mid: Point, end: Point) -> Result<(f64, f64), Error> {
    let (sx, sy, mx, my, ex, ey) = (
        start.0 as f64,
        start.1 as f64,
        mid.0 as f64,
        mid.1 as f64,
        end.0 as f64,
        end.1 as f64,
    );
    if sx.max(mx).max(ex) - sx.min(mx).min(ex) < 5.0
        && sy.max(my).max(ey) - sy.min(my).min(ey) < 5.0
    {
        return Ok(((sx + mx + ex) / 3.0, (sy + my + ey) / 3.0));
    }
    let (mut dx1, dy1, mut dx2, dy2) = (mx - sx, my - sy, ex - mx, ey - my);
    if (dx1 == 0.0 && dy2 == 0.0) || (dy1 == 0.0 && dx2 == 0.0) {
        return Ok(((sx + ex) / 2.0, (sy + ey) / 2.0));
    }
    if dx1 == 0.0 {
        dx1 = f64::EPSILON;
    }
    if dx2 == 0.0 {
        dx2 = -f64::EPSILON;
    }
    let (mut slope1, mut slope2) = (dy1 / dx1, dy2 / dx2);
    let square = |value: f64| value * value;
    let ratio_product =
        |numerator: f64, denominator: f64| numerator / denominator * numerator / denominator;
    let error1 = slope1 * (square(0.5 / dy1) + square(0.5 / dx1)).sqrt();
    let error2 = slope2 * (square(0.5 / dy2) + square(0.5 / dx2)).sqrt();
    if slope1 == slope2 {
        if start == end {
            return Ok(((sx + mx) / 2.0, (sy + my) / 2.0));
        }
        slope1 += f64::EPSILON;
        slope2 -= f64::EPSILON;
    }
    if slope1 == 0.0 {
        slope1 = 1e-10;
    }
    if slope2 == 0.0 {
        slope2 = 1e-10;
    }
    let diagonal = std::f64::consts::FRAC_1_SQRT_2;
    let term1 = slope1 * slope2 * (sy - ey);
    let delta1 = term1
        * (ratio_product(error1, slope1)
            + ratio_product(error2, slope2)
            + ratio_product(diagonal, sy - ey))
        .sqrt();
    let term2 = slope2 * (sx + mx);
    let delta2 = term2 * (ratio_product(error2, slope2) + ratio_product(diagonal, sx + mx)).sqrt();
    let term3 = slope1 * (mx + ex);
    let delta3 = term3 * (ratio_product(error1, slope1) + ratio_product(diagonal, mx + ex)).sqrt();
    let denominator = 2.0 * (slope2 - slope1);
    let delta_denominator = 2.0 * (error2 * error2 + error1 * error1).sqrt();
    let numerator = term1 + term2 - term3;
    let delta_numerator = (delta1 * delta1 + delta2 * delta2 + delta3 * delta3).sqrt();
    let cx = numerator / denominator;
    let delta_x = cx
        * (ratio_product(delta_numerator, numerator)
            + ratio_product(delta_denominator, denominator))
        .sqrt();
    let offset = (sx + mx) / 2.0 - cx;
    let delta_offset = (1.0 / 8.0 + delta_x * delta_x).sqrt();
    let term_y = offset / slope1;
    let delta_term_y =
        term_y * (ratio_product(delta_offset, offset) + ratio_product(error1, slope1)).sqrt();
    let cy = term_y + (sy + my) / 2.0;
    let delta_y = (delta_term_y * delta_term_y + 1.0 / 8.0).sqrt();
    if cx.is_nan() || cy.is_nan() {
        return Err(invalid("effective PCB arc centre is undefined"));
    }
    if cx.is_finite() && cy.is_finite() {
        for grid in [100.0, 10.0] {
            let snap_x = ((cx + grid / 2.0) / grid).floor() * grid;
            let snap_y = ((cy + grid / 2.0) / grid).floor() * grid;
            if (snap_x - cx).abs() < delta_x && (snap_y - cy).abs() < delta_y {
                return Ok((snap_x, snap_y));
            }
        }
    }
    Ok((cx, cy))
}

fn invalid(message: &'static str) -> Error {
    Error::build(ErrorKind::InvalidBuildValue, message)
}
