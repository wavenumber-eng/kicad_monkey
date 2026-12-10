//! KiCad 11 (`20261031`) validators for affine transforms, ellipses, line endings,
//! extruded 3D bodies, custom properties, geometric constraints, linked placement
//! rule areas, and board net chains.

use super::*;
use crate::line_ending::LineEnding;

const STROKE_KINDS: &[&str] = &[
    "default",
    "solid",
    "dash",
    "dot",
    "dash_dot",
    "dash_dot_dot",
];

impl Validation {
    pub(super) fn occurrence_scale(
        &mut self,
        occurrence: &AuthoredFootprintOccurrence,
    ) -> Result<(), Error> {
        let Some([sx, sy]) = occurrence.scale else {
            return Ok(());
        };
        positive(sx, "footprint scale X")?;
        positive(sy, "footprint scale Y")?;
        if sx != 1.0 || sy != 1.0 {
            self.require_min_version(
                KICAD_SOURCE_VERSION_2026_10_31,
                "non-unit footprint affine scale",
            )?;
            let has_render_cache = occurrence
                .footprint
                .properties
                .iter()
                .any(|p| p.render_cache.is_some())
                || occurrence
                    .footprint
                    .texts
                    .iter()
                    .any(|t| t.render_cache.is_some())
                || occurrence
                    .footprint
                    .text_boxes
                    .iter()
                    .any(|b| b.render_cache.is_some());
            if has_render_cache {
                return Err(invalid(
                    "authored text render caches are not supported on non-unit-scaled footprints; omit render_cache so KiCad regenerates scaled glyphs",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn ellipse_geometry(
        &mut self,
        center: AuthoredPoint,
        major_radius_mm: f64,
        minor_radius_mm: f64,
        rotation_angle_degrees: f64,
        arc_angles: Option<(f64, f64)>,
    ) -> Result<(), Error> {
        self.require_min_version(
            KICAD_SOURCE_VERSION_2026_10_31,
            "ellipse and elliptical arc graphics",
        )?;
        self.point(center)?;
        positive(major_radius_mm, "ellipse major radius")?;
        positive(minor_radius_mm, "ellipse minor radius")?;
        finite(rotation_angle_degrees, "ellipse rotation angle")?;
        if let Some((start_angle, end_angle)) = arc_angles {
            finite(start_angle, "ellipse arc start angle")?;
            finite(end_angle, "ellipse arc end angle")?;
        }
        Ok(())
    }

    pub(super) fn graphic_line_endings(&mut self, graphic: &AuthoredGraphic) -> Result<(), Error> {
        let has_active = graphic
            .start_ending
            .as_ref()
            .is_some_and(LineEnding::is_active)
            || graphic
                .end_ending
                .as_ref()
                .is_some_and(LineEnding::is_active);
        if has_active {
            self.require_min_version(KICAD_SOURCE_VERSION_2026_10_31, "graphic line endings")?;
            let supports_endings = match &graphic.geometry {
                AuthoredGraphicGeometry::Line { .. }
                | AuthoredGraphicGeometry::Arc { .. }
                | AuthoredGraphicGeometry::Curve { .. }
                | AuthoredGraphicGeometry::EllipseArc { .. } => true,
                AuthoredGraphicGeometry::Polygon { .. } => {
                    matches!(graphic.fill.as_deref(), None | Some("no" | "none"))
                }
                AuthoredGraphicGeometry::Rect { .. }
                | AuthoredGraphicGeometry::RoundedRect { .. }
                | AuthoredGraphicGeometry::Circle { .. }
                | AuthoredGraphicGeometry::Ellipse { .. } => false,
            };
            if !supports_endings {
                return Err(invalid(
                    "line endings are only valid on open graphic shapes",
                ));
            }
        }
        for (label, ending) in [
            ("start_shape", &graphic.start_ending),
            ("end_shape", &graphic.end_ending),
        ] {
            if let Some(ending) = ending {
                self.line_ending(label, ending)?;
            }
        }
        Ok(())
    }

    fn line_ending(&mut self, label: &str, value: &LineEnding) -> Result<(), Error> {
        if let Some(length) = value.length_mm {
            positive(length, &format!("{label} length"))?;
        }
        if let Some(width) = value.width_mm {
            positive(width, &format!("{label} width"))?;
        }
        if let Some(stroke_width) = value.stroke_width_mm {
            nonnegative(stroke_width, &format!("{label} stroke width"))?;
        }
        if let Some(stroke_kind) = &value.stroke_kind {
            if !value.stroke_width_mm.is_some_and(|w| w > 0.0) {
                return Err(invalid(format!(
                    "{label} stroke kind requires a positive stroke width because KiCad omits stroke without one"
                )));
            }
            self.text(stroke_kind)?;
            supported_token(stroke_kind, &format!("{label} stroke kind"), STROKE_KINDS)?;
        }
        Ok(())
    }

    pub(super) fn extruded_model(
        &mut self,
        value: &AuthoredExtrudedModel,
        board_layers: Option<&BTreeMap<String, String>>,
    ) -> Result<(), Error> {
        self.object()?;
        self.require_min_version(KICAD_SOURCE_VERSION_2026_10_31, "extruded 3D models")?;
        self.identity(&value.uuid, "extruded 3D model")?;
        positive(value.overall_height_mm, "extruded model overall height")?;
        finite(value.body_pcb_gap_mm, "extruded model body PCB gap")?;
        if let AuthoredExtrudedLayer::Named(name) = &value.layer {
            self.text(name)?;
            require_footprint_layer(name, board_layers, false)?;
        }
        if let Some(rgba) = value.color {
            for channel in rgba {
                finite(channel, "extruded model color channel")?;
                if !(0.0..=1.0).contains(&channel) {
                    return Err(invalid(
                        "extruded model color channels must be within 0.0..=1.0",
                    ));
                }
            }
        }
        for (label, triple) in [
            ("extruded model offset", value.offset_mm),
            ("extruded model scale", value.scale),
            ("extruded model rotate", value.rotate_degrees),
        ] {
            for component in triple {
                finite(component, label)?;
            }
        }
        Ok(())
    }

    pub(super) fn custom_properties(
        &mut self,
        properties: &BTreeMap<String, String>,
    ) -> Result<(), Error> {
        if properties.is_empty() {
            return Ok(());
        }
        self.require_min_version(KICAD_SOURCE_VERSION_2026_10_31, "item custom properties")?;
        for (key, value) in properties {
            self.object()?;
            self.text(key)?;
            self.text(value)?;
            if key.is_empty() {
                return Err(invalid("custom_property keys must be nonempty"));
            }
        }
        Ok(())
    }

    pub(super) fn constraint(&mut self, value: &AuthoredConstraint) -> Result<(), Error> {
        self.object()?;
        self.require_min_version(KICAD_SOURCE_VERSION_2026_10_31, "geometric constraints")?;
        self.identity(&value.uuid, "constraint")?;
        if value.members.is_empty() {
            return Err(invalid(
                "geometric constraints require at least one member because KiCad drops empty constraints",
            ));
        }
        for member in &value.members {
            self.object()?;
            self.text(&member.item_uuid)?;
            if !is_uuid(&member.item_uuid) {
                return Err(invalid(
                    "constraint member item_uuid must be a canonical UUID",
                ));
            }
            if let AuthoredConstraintAnchor::Vertex(index) = member.anchor
                && !(0..=i64::from(i32::MAX)).contains(&index)
            {
                return Err(invalid(
                    "constraint vertex anchor index must be within 0..=i32::MAX",
                ));
            }
        }
        optional_finite(value.value, "constraint value")?;
        self.custom_properties(&value.custom_properties)
    }

    pub(super) fn placement_link(&mut self, value: &AuthoredPlacementLink) -> Result<(), Error> {
        self.require_min_version(
            KICAD_SOURCE_VERSION_2026_10_31,
            "linked placement rule areas",
        )?;
        self.text(&value.uuid)?;
        if !is_non_nil_uuid(&value.uuid) {
            return Err(invalid(
                "placement link UUID must be a non-nil canonical UUID",
            ));
        }
        if let Some(anchor) = &value.anchor {
            self.text(anchor)?;
            if !is_non_nil_uuid(anchor) {
                return Err(invalid(
                    "placement link anchor UUID must be a non-nil canonical UUID",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn net_chains(
        &mut self,
        chains: &[AuthoredNetChain],
        board_nets: &BTreeMap<i64, String>,
    ) -> Result<(), Error> {
        if chains.is_empty() {
            return Ok(());
        }
        self.require_min_version(KICAD_SOURCE_VERSION_2026_10_31, "board net chains")?;
        let known_nets: BTreeSet<&str> = board_nets.values().map(String::as_str).collect();
        for chain in chains {
            self.net_chain(chain, &known_nets)?;
        }
        Ok(())
    }

    fn net_chain(
        &mut self,
        chain: &AuthoredNetChain,
        known_nets: &BTreeSet<&str>,
    ) -> Result<(), Error> {
        self.object()?;
        self.text(&chain.name)?;
        if chain.members.is_empty() {
            return Err(invalid("net_chain requires at least one member net"));
        }
        if chain.name.is_empty() && chain.terminal_pads.is_empty() {
            return Err(invalid(
                "unnamed net_chain without terminal pads is discarded by KiCad",
            ));
        }
        for member in &chain.members {
            self.object()?;
            self.text(member)?;
            if member.is_empty() || !known_nets.contains(member.as_str()) {
                return Err(invalid(
                    "net_chain member net must name a declared board net",
                ));
            }
        }
        require_unique_strings(&chain.members, "net_chain member nets")?;
        self.net_chain_terminal_pads(&chain.terminal_pads)
    }

    fn net_chain_terminal_pads(&mut self, terminal_pads: &[String]) -> Result<(), Error> {
        if terminal_pads.len() > 2 {
            return Err(invalid("net_chain supports at most two terminal pads"));
        }
        let mut seen = BTreeSet::new();
        for pad_uuid in terminal_pads {
            self.text(pad_uuid)?;
            if !is_non_nil_uuid(pad_uuid) {
                return Err(invalid(
                    "net_chain terminal_pad must be a non-nil canonical UUID",
                ));
            }
            if !seen.insert(pad_uuid.to_ascii_lowercase()) {
                return Err(invalid("net_chain terminal_pads must be unique"));
            }
        }
        Ok(())
    }
}

fn is_non_nil_uuid(value: &str) -> bool {
    is_uuid(value) && value != "00000000-0000-0000-0000-000000000000"
}
