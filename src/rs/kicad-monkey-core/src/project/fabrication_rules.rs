//! Exact authored minimum-rule observations; no application fabrication policy.

use super::{ProjectError, ProjectErrorKind, ProjectView};
use serde::Serialize;
use serde_json::{Map, Value};

/// Authored rule values in millimetres; absent and explicit zero remain distinct.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ProjectFabricationRules {
    pub min_clearance: Option<f64>,
    pub min_track_width: Option<f64>,
    pub min_through_hole_diameter: Option<f64>,
    pub min_via_diameter: Option<f64>,
    pub min_via_drill: Option<f64>,
    pub min_via_annular_width: Option<f64>,
    pub min_annular_width: Option<f64>,
    pub min_annular_ring: Option<f64>,
}

impl ProjectView<'_> {
    /// Read only declared minimum rules. This does not measure board geometry.
    pub fn fabrication_design_rules(&self) -> Result<ProjectFabricationRules, ProjectError> {
        let Some(rules) = rules_object(self.root)? else {
            return Ok(ProjectFabricationRules::default());
        };
        Ok(ProjectFabricationRules {
            min_clearance: minimum(rules, "min_clearance")?,
            min_track_width: minimum(rules, "min_track_width")?,
            min_through_hole_diameter: minimum(rules, "min_through_hole_diameter")?,
            min_via_diameter: minimum(rules, "min_via_diameter")?,
            min_via_drill: minimum(rules, "min_via_drill")?,
            min_via_annular_width: minimum(rules, "min_via_annular_width")?,
            min_annular_width: minimum(rules, "min_annular_width")?,
            min_annular_ring: minimum(rules, "min_annular_ring")?,
        })
    }
}

fn rules_object(root: &Map<String, Value>) -> Result<Option<&Map<String, Value>>, ProjectError> {
    let mut current = root;
    let mut location = String::new();
    for key in ["board", "design_settings", "rules"] {
        if !location.is_empty() {
            location.push('.');
        }
        location.push_str(key);
        let Some(value) = current.get(key) else {
            return Ok(None);
        };
        current = value.as_object().ok_or_else(|| {
            ProjectError::new(
                ProjectErrorKind::Conflict,
                format!("{location} must be an object"),
            )
        })?;
    }
    Ok(Some(current))
}

fn minimum(rules: &Map<String, Value>, name: &str) -> Result<Option<f64>, ProjectError> {
    let Some(value) = rules.get(name) else {
        return Ok(None);
    };
    value.as_f64().filter(|number|number.is_finite() && *number>=0.0).map(Some)
        .ok_or_else(||ProjectError::new(ProjectErrorKind::Conflict,
            format!("board.design_settings.rules.{name} must be a finite nonnegative millimetre value")))
}
