//! Observed fabrication dimensions over current source records, not design-rule minima.

use super::*;

/// Scalar pad/via envelope statistic in millimetres; not a copper-union clearance proof.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PcbAnnularRingStats {
    /// Minimum eligible source envelope ring, rounded to six decimal millimetres.
    pub minimum_mm: Option<f64>,
    /// Eligible nonnegative pad/via rings, including zero and overlapping authored pads.
    pub sample_count: usize,
}

impl PcbView<'_> {
    /// Observe through-hole pad and via rings using authored size/drill dimensions.
    /// Pads are visited before vias. NPTH/SMD pads and negative isolated helper-pad
    /// rings are excluded; zero survives. Drill offsets, custom copper unions and
    /// layer-dependent padstacks do not alter this source-envelope statistic.
    /// The existing reader limits apply; both selected families are required.
    pub fn annular_ring_stats(&self) -> Result<PcbAnnularRingStats, Error> {
        if !self.selection.contains(PcbFamily::Pads) || !self.selection.contains(PcbFamily::Vias) {
            return Err(Error::build(
                ErrorKind::InvalidBuildValue,
                "Annular-ring observation requires selected pad and via families",
            ));
        }
        let mut stats = PcbAnnularRingStats::default();
        for pad in self.pads() {
            let pad = pad?;
            if let Some(ring) = pad_ring(&pad) {
                stats.include(ring);
            }
        }
        for via in self.vias() {
            let via = via?;
            if via.size > 0.0 && via.drill > 0.0 {
                stats.include((via.size - via.drill) / 2.0);
            }
        }
        Ok(stats)
    }
}

fn pad_ring(pad: &PcbPad) -> Option<f64> {
    if !pad.kind.eq_ignore_ascii_case("thru_hole") || pad.size_x <= 0.0 || pad.size_y <= 0.0 {
        return None;
    }
    let drill = pad.drill.as_ref()?;
    let height = drill.height.unwrap_or(drill.width);
    if drill.width <= 0.0 || height <= 0.0 {
        return None;
    }
    Some((pad.size_x - drill.width).min(pad.size_y - height) / 2.0)
}

impl PcbAnnularRingStats {
    fn include(&mut self, ring: f64) {
        if ring < 0.0 {
            return;
        }
        // Correctly rounded decimal conversion matches Python round(value, 6),
        // without a scale/multiply step that can move binary half boundaries.
        let rounded = format!("{ring:.6}").parse::<f64>().unwrap_or(ring);
        self.minimum_mm = Some(self.minimum_mm.map_or(rounded, |value| value.min(rounded)));
        self.sample_count += 1;
    }
}
