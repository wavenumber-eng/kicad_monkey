//! Pinned 10.0.5 free-text object pose, separate from raw authored angle and
//! glyph baselines/metrics. Text-box native reconstruction is independent.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchematicDocumentationNativeTextPose {
    pub at: SchematicNativeLoadedPoint,
    pub authored_angle_degrees: Option<f64>,
    pub angle_degrees: i16,
    pub visible: bool,
    pub used_default_position: bool,
    pub used_default_angle: bool,
    pub angle_normalized: bool,
}

impl SchematicDocumentationReader<'_, '_> {
    /// Read only original free-text position/angle. A caller cannot supply pose
    /// strings or borrow a mutable authored record as native evidence.
    pub fn native_text_pose(
        &mut self,
        selector: SchematicDocumentationSelector,
    ) -> Result<Option<SchematicDocumentationNativeTextPose>, SourceBundleError> {
        if selector.kind != SchematicDocumentationKind::Text {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "native_text_pose requires an original free-text selector",
            ));
        }
        let Some(&index) = self.view.index.get(&selector) else {
            return Ok(None);
        };
        self.budget.row()?;
        let span = &self.view.rows[index].1;
        let fields = Fields::new(
            &self.view.source[span.range.clone()],
            self.view.path,
            &mut self.budget,
        )?;
        let Some(SchematicDocumentationGeometry::Text(pose)) =
            facts::geometry(&fields, selector.kind, &mut self.budget)?
        else {
            return Err(failure(
                self.view.path,
                SourceBundleErrorKind::Contract,
                "free-text geometry invariant failed",
            ));
        };
        let used_default_position = pose.at.is_none();
        let used_default_angle = pose.authored_angle_degrees.is_none();
        let authored = pose.authored_angle_degrees;
        let angle = normalize_angle(authored.unwrap_or(0.), &mut self.budget)?;
        // EDA_ANGLE::KeepUpright snaps free text to horizontal/vertical under
        // these exact inclusive/exclusive boundaries; it is not a half-turn.
        let angle_degrees = if angle <= 45. || angle >= 315. || (angle > 135. && angle <= 225.) {
            0
        } else {
            90
        };
        Ok(Some(SchematicDocumentationNativeTextPose {
            at: pose.at.unwrap_or(SchematicNativeLoadedPoint {
                at: SchematicPoint { x_iu: 0, y_iu: 0 },
                normalized: false,
                clamped: false,
            }),
            authored_angle_degrees: authored,
            angle_degrees,
            // parseSchText resets visibility after reading effects.
            visible: true,
            used_default_position,
            used_default_angle,
            angle_normalized: authored.is_some_and(|value| value != f64::from(angle_degrees)),
        }))
    }
}

pub(super) fn normalize_angle(
    mut angle: f64,
    budget: &mut Budget<'_>,
) -> Result<f64, SourceBundleError> {
    // Preserve native Normalize's repeated-addition order and aggregate cap.
    while angle < -0. {
        budget.angle_step()?;
        let next = angle + 360.;
        if next == angle {
            return Err(resource(
                budget.path,
                "native angle normalization has no floating progress",
            ));
        }
        angle = next;
    }
    while angle >= 360. {
        budget.angle_step()?;
        let next = angle - 360.;
        if next == angle {
            return Err(resource(
                budget.path,
                "native angle normalization has no floating progress",
            ));
        }
        angle = next;
    }
    Ok(angle)
}
