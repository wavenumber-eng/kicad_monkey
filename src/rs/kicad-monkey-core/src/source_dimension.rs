//! Integer source measurement at pinned KiCad caf7377e9cb6fa1535ec3596dcb8c99bf44a996e.
use crate::{Error, ErrorKind, PcbDimension};

/// Source integer witness points, without modifying source coordinates.
pub fn resolved_dimension_points_iu(source: &PcbDimension) -> Result<Vec<(i64, i64)>, Error> {
    source
        .points
        .iter()
        .copied()
        .map(crate::source_arc::point_iu)
        .collect()
}

/// Portable measurement in mm. Center/leader drawing marks have no measurement.
/// A radial dimension measures its center-to-point distance, as an aligned
/// one measures its two points.
/// This operation does not alter source witness points, styles or authored text.
pub fn resolved_dimension_measurement_mm(source: &PcbDimension) -> Result<Option<f64>, Error> {
    let invalid = |message| Error::build(ErrorKind::UnexpectedToken, message);
    if !matches!(
        source.kind.as_str(),
        "aligned" | "orthogonal" | "radial" | "center" | "leader"
    ) {
        return Err(invalid("unsupported source dimension measurement family"));
    }
    let points = resolved_dimension_points_iu(source)?;
    let [start, end] = points.as_slice() else {
        return Err(invalid(
            "source dimension measurement requires two witness points",
        ));
    };
    let (sx, sy) = *start;
    let (ex, ey) = *end;
    if matches!(source.kind.as_str(), "center" | "leader") {
        return Ok(None);
    }
    let dx = ex - sx;
    let dy = ey - sy;
    if dx.abs() > i32::MAX as i64 || dy.abs() > i32::MAX as i64 {
        return Err(invalid(
            "source dimension delta exceeds defined integer range",
        ));
    }
    let measurement = if source.kind == "orthogonal" {
        if source.effective_orientation() == 1 {
            dy.abs() as f64
        } else {
            dx.abs() as f64
        }
    } else {
        let norm = if dx.abs() == dy.abs() {
            dx.abs() as f64 * std::f64::consts::SQRT_2
        } else if dx == 0 {
            dy.abs() as f64
        } else if dy == 0 {
            dx.abs() as f64
        } else {
            (dx as f64).hypot(dy as f64)
        };
        norm.round()
    };
    if measurement > i32::MAX as f64 {
        return Err(invalid(
            "source dimension measurement exceeds defined integer range",
        ));
    }
    Ok(Some(measurement / 1_000_000.0))
}

impl PcbDimension {
    pub fn resolved_points_iu(&self) -> Result<Vec<(i64, i64)>, Error> {
        resolved_dimension_points_iu(self)
    }
    /// Pinned parsePCB_DIMENSION clamps the authored integer to horizontal/vertical.
    pub fn effective_orientation(&self) -> i64 {
        self.orientation.unwrap_or(0).clamp(0, 1)
    }

    pub fn resolved_measurement_mm(&self) -> Result<Option<f64>, Error> {
        resolved_dimension_measurement_mm(self)
    }
}

#[cfg(test)]
mod tests {
    use crate::{PcbLimits, PcbView};

    #[test]
    fn radial_measures_its_center_to_point_distance() {
        let source = r#"(kicad_pcb (dimension (type radial) (layer "Cmts.User")
          (pts (xy 15 15) (xy 18 19)) (leader_length 3)))"#;
        let view = PcbView::parse(source, PcbLimits::default()).unwrap();
        let row = view.dimensions().next().unwrap().unwrap();
        assert_eq!(row.resolved_measurement_mm().unwrap(), Some(5.0));
        assert_eq!(row.leader_length, Some(3.0));
    }
}
