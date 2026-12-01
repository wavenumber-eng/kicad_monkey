//! Actual pinned EDA_SHAPE PCB owner state, distinct from SHAPE_ARC/boundary facts.

use crate::source_arc::{center, point_iu, source_angle};
use crate::{Error, ErrorKind, PcbPoint};

type Point = (i64, i64);

/// Original parser-unit input points only; no centre, orientation or drawing.
pub fn pcb_shape_arc_input_points(points: [PcbPoint; 3]) -> Result<[Point; 3], Error> {
    let [start, mid, end] = points.map(point_iu);
    Ok([start?, mid?, end?])
}

/// Return normalized start, returned mid, normalized end, center, integer drawing
/// radius, start/end/sweep degrees and endpoint-swap state in Source coordinates.
/// This does not claim the independently configured board-outline approximation.
#[allow(
    clippy::type_complexity,
    reason = "public shape-arc geometry tuple preserves the stable Source return shape"
)]
pub fn effective_pcb_shape_arc_geometry(
    points: [PcbPoint; 3],
) -> Result<(Point, Point, Point, Point, i64, f64, f64, f64, bool), Error> {
    let [mut start, mid, mut end] = pcb_shape_arc_input_points(points)?;
    let (cx, cy) = center(start, mid, end)?;
    let center = (round_i32(cx)?, round_i32(cy)?);
    let calculated = calculated_mid(start, end, center)?;
    let delta = radial(calculated, mid)?;
    let radius_vector = radial(calculated, center)?;
    let squared =
        |point: Point| (point.0 as f64) * (point.0 as f64) + (point.1 as f64) * (point.1 as f64);
    let swapped = squared(delta) > squared(radius_vector);
    let original = (start, end);
    if swapped {
        std::mem::swap(&mut start, &mut end);
    }
    let returned_mid = if (start, end) == original {
        mid
    } else {
        calculated_mid(start, end, center)?
    };
    let (first, last) = angles(start, end, center)?;
    let radial = radial(start, center)?;
    let radius = squared(radial).sqrt().min(i32::MAX as f64 / 2.0).round() as i64;
    Ok((
        start,
        returned_mid,
        end,
        center,
        radius.max(1),
        first,
        last,
        last - first,
        swapped,
    ))
}

fn defined_i32(value: i64) -> Result<i64, Error> {
    if value < i32::MIN as i64 || value > i32::MAX as i64 {
        return Err(invalid());
    }
    Ok(value)
}

fn round_i32(value: f64) -> Result<i64, Error> {
    let value = value.round();
    if !value.is_finite() || value < i32::MIN as f64 || value > i32::MAX as f64 {
        return Err(invalid());
    }
    Ok(value as i64)
}

fn radial(point: Point, center: Point) -> Result<Point, Error> {
    Ok((
        defined_i32(point.0 - center.0)?,
        defined_i32(point.1 - center.1)?,
    ))
}

fn angles(start: Point, end: Point, center: Point) -> Result<(f64, f64), Error> {
    let start = radial(start, center)?;
    let end = radial(end, center)?;
    let first = source_angle(start.0 as f64, start.1 as f64);
    let mut last = source_angle(end.0 as f64, end.1 as f64);
    if last == first {
        last = first + 360.0;
    }
    while last < first {
        last += 360.0;
    }
    Ok((first, last))
}

fn calculated_mid(start: Point, end: Point, center: Point) -> Result<Point, Error> {
    let (first, last) = angles(start, end, center)?;
    let mut angle = -(last - first) / 2.0;
    while angle < 0.0 {
        angle += 360.0;
    }
    while angle >= 360.0 {
        angle -= 360.0;
    }
    let (x, y) = radial(start, center)?;
    let rotated = if angle == 0.0 {
        (x, y)
    } else if angle == 90.0 {
        (y, defined_i32(-x)?)
    } else if angle == 180.0 {
        (defined_i32(-x)?, defined_i32(-y)?)
    } else if angle == 270.0 {
        (defined_i32(-y)?, x)
    } else {
        let radians = angle * (std::f64::consts::PI / 180.0);
        let (sine, cosine) = (radians.sin(), radians.cos());
        (
            round_i32(y as f64 * sine + x as f64 * cosine)?,
            round_i32(y as f64 * cosine - x as f64 * sine)?,
        )
    };
    Ok((
        defined_i32(rotated.0 + center.0)?,
        defined_i32(rotated.1 + center.1)?,
    ))
}

fn invalid() -> Error {
    Error::build(
        ErrorKind::InvalidBuildValue,
        "PCB shape arc exceeds defined Source integer arithmetic",
    )
}
