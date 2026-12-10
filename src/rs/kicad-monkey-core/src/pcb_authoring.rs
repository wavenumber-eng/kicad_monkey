//! Typed fresh-source authoring for KiCad 9, KiCad 10, and KiCad 11 PCB and footprint files.
//!
//! Three explicit source format revisions are supported:
//!
//! - [`KICAD_SOURCE_VERSION_2024_12_29`] (`20241229`, KiCad 9) — default for
//!   [`AuthoredPcb::default`], [`AuthoredStandaloneFootprint::new`], and the
//!   unversioned fragment `canonical_text` helpers.
//! - [`KICAD_SOURCE_VERSION_2026_02_06`] (`20260206`, KiCad 10) — selected via
//!   [`AuthoredPcb::with_version`], [`AuthoredStandaloneFootprint::with_version`],
//!   or `canonical_text_for_version`.
//! - [`KICAD_SOURCE_VERSION_2026_10_31`] (`20261031`, KiCad 11) — selected the
//!   same way; enables KiCad 11 shapes, transforms, extruded 3D bodies,
//!   constraints, custom properties, `non_component` pads, linked placement rule
//!   areas, and `net_chains`.
//!
//! Version-gated features fail closed when authored against an older target
//! revision rather than emitting mismatched syntax.

mod custom_pads;
mod emit;
mod knockout;
pub use knockout::recover_board_text_knockout_cache;
mod padstacks;
mod resource;
mod rule_areas;
mod v11;
mod validate;

use std::collections::BTreeMap;
pub use v11::{
    AuthoredConstraint, AuthoredConstraintAnchor, AuthoredConstraintMember, AuthoredConstraintType,
    AuthoredExtrudedLayer, AuthoredExtrudedMaterial, AuthoredExtrudedModel, AuthoredNetChain,
    AuthoredPlacementLink,
};

pub use rule_areas::{
    AuthoredKeepout, AuthoredPlacementConstraint, AuthoredPlacementSource, AuthoredRestriction,
    AuthoredRuleArea,
};

use crate::footprint::{FootprintDocument, FootprintLimits};
use crate::pcb::{PcbDocument, PcbLimits};
use crate::sexpr::Error;
use crate::text_render_cache::TextRenderCache;
pub use custom_pads::{
    AuthoredCustomPadClearance, AuthoredPadAnchor, AuthoredPadPolygonPoint, AuthoredPadPrimitive,
    AuthoredPadPrimitiveFill, AuthoredPadPrimitiveGeometry,
};
pub use padstacks::{
    AuthoredPadstack, AuthoredPadstackLayer, AuthoredPadstackLayerSelector, AuthoredPadstackMode,
    AuthoredPadstackZoneConnection, AuthoredViaStack, AuthoredViaStackLayer,
};

/// First explicitly supported PCB and footprint source format revision (KiCad 9).
pub const KICAD_SOURCE_VERSION_2024_12_29: i64 = 20_241_229;
/// Released KiCad 10.0.x PCB and footprint source format revision.
pub const KICAD_SOURCE_VERSION_2026_02_06: i64 = 20_260_206;
/// KiCad 11 (`10.99`) PCB and footprint source format revision.
pub const KICAD_SOURCE_VERSION_2026_10_31: i64 = 20_261_031;

/// Independent ceilings for fresh typed source construction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PcbAuthoringLimits {
    pub max_objects: usize,
    pub max_points: usize,
    pub max_string_bytes: usize,
    pub max_resource_input_bytes: usize,
    /// Conservative aggregate zstd/base64 allocation bound checked before encoding.
    pub max_resource_work_bytes: usize,
    pub max_resource_encoded_bytes: usize,
    pub max_output_bytes: usize,
    pub pcb_limits: PcbLimits,
    pub footprint_limits: FootprintLimits,
}

impl Default for PcbAuthoringLimits {
    fn default() -> Self {
        Self {
            max_objects: 1_000_000,
            max_points: 16_000_000,
            max_string_bytes: 256 * 1024 * 1024,
            max_resource_input_bytes: 256 * 1024 * 1024,
            max_resource_work_bytes: 512 * 1024 * 1024,
            max_resource_encoded_bytes: 384 * 1024 * 1024,
            max_output_bytes: 256 * 1024 * 1024,
            pcb_limits: PcbLimits::default(),
            footprint_limits: FootprintLimits::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AuthoredPoint {
    pub x_mm: f64,
    pub y_mm: f64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredLayer {
    pub ordinal: i64,
    pub name: String,
    pub kind: String,
    pub user_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredStackupLayer {
    pub name: String,
    pub type_name: String,
    pub thickness_mm: Option<f64>,
    pub thickness_locked: bool,
    pub material: Option<String>,
    pub epsilon_r: Option<f64>,
    pub loss_tangent: Option<f64>,
    pub color: Option<String>,
    /// Further parameter groups of this dielectric, written as `addsublayer`.
    pub sublayers: Vec<AuthoredStackupSubLayer>,
}

/// One `addsublayer` parameter group of a dielectric stackup layer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthoredStackupSubLayer {
    pub thickness_mm: Option<f64>,
    pub thickness_locked: bool,
    pub material: Option<String>,
    pub epsilon_r: Option<f64>,
    pub loss_tangent: Option<f64>,
    pub color: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthoredStackup {
    pub layers: Vec<AuthoredStackupLayer>,
    pub copper_finish: Option<String>,
    pub dielectric_constraints: bool,
    pub edge_connector: Option<String>,
    pub edge_plating: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthoredSetup {
    pub aux_axis_origin: AuthoredPoint,
    pub grid_origin: AuthoredPoint,
    /// None keeps legacy emission; explicit intent may omit or emit zero.
    pub emit_grid_origin: Option<bool>,
    /// Board-level surface-policy fallbacks used when neither the footprint
    /// nor the pad authors a corresponding override.
    pub pad_to_mask_clearance_mm: f64,
    pub pad_to_paste_clearance_mm: f64,
    pub pad_to_paste_clearance_ratio: f64,
    pub allow_soldermask_bridges_in_footprints: bool,
    /// Effective board defaults; via-local optional overrides remain separate.
    pub tenting_front: bool,
    pub tenting_back: bool,
    /// None keeps legacy bare-side emission. Some uses exact optional sides;
    /// an empty policy omits the clause rather than manufacturing defaults.
    pub tenting_declaration: Option<AuthoredFrontBackPolicy>,
    /// Optional KiCad 10 (`>= 20260206`) board IPC-4761 via-protection defaults.
    pub covering_declaration: Option<AuthoredFrontBackPolicy>,
    pub plugging_declaration: Option<AuthoredFrontBackPolicy>,
    pub capping: Option<bool>,
    pub filling: Option<bool>,
    pub stackup: Option<AuthoredStackup>,
}

impl AuthoredSetup {
    /// Select declaration presence independently of the effective zero default.
    pub fn set_grid_origin_declaration(&mut self, point: Option<AuthoredPoint>) {
        self.emit_grid_origin = Some(point.is_some());
        self.grid_origin = point.unwrap_or_default();
    }

    /// Retain absent sides and explicit yes/no board-policy declarations.
    /// Omitting this operation preserves legacy constructor/output behavior.
    pub fn set_tenting_declaration(&mut self, policy: AuthoredFrontBackPolicy) {
        self.tenting_front = policy.front.unwrap_or(false);
        self.tenting_back = policy.back.unwrap_or(false);
        self.tenting_declaration = Some(policy);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredNet {
    pub code: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AuthoredPolygonPoint {
    Xy(AuthoredPoint),
    Arc {
        start: AuthoredPoint,
        mid: AuthoredPoint,
        end: AuthoredPoint,
    },
}

impl From<AuthoredPoint> for AuthoredPolygonPoint {
    fn from(value: AuthoredPoint) -> Self {
        Self::Xy(value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AuthoredGraphicGeometry {
    Line {
        start: AuthoredPoint,
        end: AuthoredPoint,
    },
    Arc {
        start: AuthoredPoint,
        mid: AuthoredPoint,
        end: AuthoredPoint,
    },
    /// KiCad's ordered cubic Bezier tuple: start, control 1, control 2, end.
    Curve {
        points: [AuthoredPoint; 4],
    },
    Rect {
        start: AuthoredPoint,
        end: AuthoredPoint,
    },
    /// KiCad 10 (`>= 20260206`) rounded rectangle (`gr_rect` / `fp_rect` with `radius`).
    RoundedRect {
        start: AuthoredPoint,
        end: AuthoredPoint,
        radius_mm: f64,
    },
    Circle {
        center: AuthoredPoint,
        end: AuthoredPoint,
    },
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260508`)
    /// closed ellipse (`gr_ellipse` / `fp_ellipse`).
    Ellipse {
        center: AuthoredPoint,
        major_radius_mm: f64,
        minor_radius_mm: f64,
        rotation_angle_degrees: f64,
    },
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260508`)
    /// open elliptical arc (`gr_ellipse_arc` / `fp_ellipse_arc`).
    EllipseArc {
        center: AuthoredPoint,
        major_radius_mm: f64,
        minor_radius_mm: f64,
        rotation_angle_degrees: f64,
        start_angle_degrees: f64,
        end_angle_degrees: f64,
    },
    Polygon {
        points: Vec<AuthoredPolygonPoint>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredGraphic {
    pub geometry: AuthoredGraphicGeometry,
    pub layer: String,
    /// Board connectivity for copper graphics. KiCad 10 serializes shape nets
    /// by name; the code is retained here so validation can bind the name to
    /// the authored board net table before source emission.
    pub net: Option<AuthoredNetRef>,
    pub locked: bool,
    pub stroke_width_mm: f64,
    pub stroke_kind: String,
    pub fill: Option<String>,
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260818`)
    /// optional line ending at the start of an open shape.
    pub start_ending: Option<crate::line_ending::LineEnding>,
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260818`)
    /// optional line ending at the end of an open shape.
    pub end_ending: Option<crate::line_ending::LineEnding>,
    pub uuid: String,
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260831`)
    /// arbitrary `(custom_property "<k>" "<v>")` metadata.
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredTextEffects {
    /// `None` selects KiCad's native Newstroke source font. A named face
    /// selects a TrueType/OpenType source font and permits a render cache.
    pub face: Option<String>,
    pub size_x_mm: f64,
    pub size_y_mm: f64,
    /// Stroke width in millimetres. For Newstroke (`face: None`) bold text,
    /// targets `< 20261031` (`20241229`, `20260206`) store the already-multiplied
    /// bold stroke width, whereas KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`],
    /// upstream format `20260826`) stores the unmultiplied base stroke width and
    /// applies the 1.6× bold factor at draw time.
    pub thickness_mm: Option<f64>,
    pub line_spacing: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    pub color: Option<AuthoredColor>,
    pub horizontal_justify: AuthoredTextHorizontalJustification,
    pub vertical_justify: AuthoredTextVerticalJustification,
    pub mirrored: bool,
    pub href: Option<String>,
}

impl Default for AuthoredTextEffects {
    fn default() -> Self {
        Self {
            face: None,
            size_x_mm: 1.0,
            size_y_mm: 1.0,
            thickness_mm: Some(0.15),
            line_spacing: None,
            bold: false,
            italic: false,
            color: None,
            horizontal_justify: AuthoredTextHorizontalJustification::Center,
            vertical_justify: AuthoredTextVerticalJustification::Center,
            mirrored: false,
            href: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuthoredColor {
    pub red: i64,
    pub green: i64,
    pub blue: i64,
    pub alpha: f64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredTextHorizontalJustification {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredTextVerticalJustification {
    Top,
    #[default]
    Center,
    Bottom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredFootprintText {
    /// User-authored footprint text. Reference and value source facts use
    /// `AuthoredFootprintProperty`, matching current KiCad canonical output.
    pub text: String,
    pub at: AuthoredPoint,
    pub angle_degrees: f64,
    pub layer: String,
    /// Accepted on all target revisions; note that KiCad 10 rewrites a hidden
    /// user `fp_text` as a generated property with a new identity on load.
    pub hidden: bool,
    pub unlocked: bool,
    pub knockout: bool,
    pub effects: AuthoredTextEffects,
    /// Optional realized named-font geometry. Points use the reusable
    /// footprint-local cache frame; board emission applies KiCad's
    /// carrier-anchor translation. The cache text is resolved display text.
    pub render_cache: Option<TextRenderCache>,
    pub uuid: String,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredFootprintScalarProperty {
    pub name: String,
    pub value: String,
}

/// A graphical footprint property with an explicit local presentation.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredFootprintProperty {
    pub name: String,
    pub value: String,
    pub at: AuthoredPoint,
    pub angle_degrees: f64,
    pub layer: String,
    pub knockout: bool,
    pub hidden: bool,
    pub unlocked: bool,
    pub effects: AuthoredTextEffects,
    /// Optional realized named-font geometry in the reusable footprint-local
    /// cache frame. The cache text is resolved after footprint properties.
    pub render_cache: Option<TextRenderCache>,
    pub uuid: String,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredTextBox {
    pub text: String,
    pub geometry: AuthoredTextBoxGeometry,
    /// KiCad source order: `[left, top, right, bottom]`.
    pub margins_mm: [f64; 4],
    pub angle_degrees: f64,
    pub layer: String,
    pub locked: bool,
    pub border: bool,
    pub knockout: bool,
    pub stroke_width_mm: f64,
    pub stroke_kind: String,
    pub effects: AuthoredTextEffects,
    /// Optional realized named-font geometry. Footprint text-box cache points
    /// are local in a reusable definition and become board-frame when placed.
    pub render_cache: Option<TextRenderCache>,
    pub uuid: String,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AuthoredTextBoxGeometry {
    Rectangle {
        start: AuthoredPoint,
        end: AuthoredPoint,
    },
    Polygon {
        points: Vec<AuthoredPoint>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredBoardText {
    pub text: String,
    pub at: AuthoredPoint,
    pub angle_degrees: f64,
    pub layer: String,
    pub locked: bool,
    pub knockout: bool,
    pub effects: AuthoredTextEffects,
    pub render_cache: Option<TextRenderCache>,
    pub uuid: String,
    pub custom_properties: BTreeMap<String, String>,
}

impl AuthoredBoardText {
    /// Emit one actual board text targeting [`KICAD_SOURCE_VERSION_2024_12_29`].
    /// The explicit catalogue proves local layer membership; the caller retains
    /// complete board occurrence, resource and receipt closure obligations.
    pub fn canonical_text(
        &self,
        layers: &[AuthoredLayer],
        limits: PcbAuthoringLimits,
    ) -> Result<String, Error> {
        self.canonical_text_for_version(KICAD_SOURCE_VERSION_2024_12_29, layers, limits)
    }

    /// Emit one actual board text targeting an explicit supported KiCad source
    /// revision (`20241229`, `20260206`, or `20261031`).
    pub fn canonical_text_for_version(
        &self,
        version: i64,
        layers: &[AuthoredLayer],
        limits: PcbAuthoringLimits,
    ) -> Result<String, Error> {
        emit::board_text_fragment(self, version, layers, limits)
    }
}

/// A KiCad 10 barcode symbology, by its source `type` token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredBarcodeKind {
    Code39,
    Code128,
    DataMatrix,
    Qr,
    MicroQr,
}

impl AuthoredBarcodeKind {
    pub const fn source_token(self) -> &'static str {
        match self {
            Self::Code39 => "code39",
            Self::Code128 => "code128",
            Self::DataMatrix => "datamatrix",
            Self::Qr => "qr",
            Self::MicroQr => "microqr",
        }
    }

    pub const fn has_error_correction(self) -> bool {
        matches!(self, Self::Qr | Self::MicroQr)
    }
}

/// QR and Micro QR error-correction level, by its source `ecc_level` token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredBarcodeEccLevel {
    L,
    M,
    Q,
    H,
}

impl AuthoredBarcodeEccLevel {
    pub const fn source_token(self) -> &'static str {
        match self {
            Self::L => "L",
            Self::M => "M",
            Self::Q => "Q",
            Self::H => "H",
        }
    }
}

/// One `(barcode ...)` on a board or in a footprint. A footprint barcode's
/// `at` is local to the footprint, as a footprint text's is.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredBarcode {
    pub at: AuthoredPoint,
    pub angle_degrees: f64,
    pub layer: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub text: String,
    pub text_height_mm: f64,
    pub kind: AuthoredBarcodeKind,
    /// QR and Micro QR only.
    pub ecc_level: Option<AuthoredBarcodeEccLevel>,
    pub locked: bool,
    pub show_text: bool,
    pub knockout: bool,
    /// `margins`: x for left and right, y for top and bottom. On `20241229`,
    /// written when the barcode is a knockout or either margin is nonzero; on
    /// `>= 20260206`, written only when either margin is nonzero.
    pub margins_mm: AuthoredPoint,
    pub uuid: String,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredPadKind {
    Smd,
    ThroughHole,
    NonPlatedThroughHole,
    /// KiCad 11 (`>= 20261031`) non-component pad (`non_component`), e.g. fiducial/testpoint.
    NonComponent,
}

impl AuthoredPadKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Smd => "smd",
            Self::ThroughHole => "thru_hole",
            Self::NonPlatedThroughHole => "np_thru_hole",
            Self::NonComponent => "non_component",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AuthoredPadShape {
    Circle,
    Oval,
    Rect,
    Trapezoid {
        delta_x_mm: f64,
        delta_y_mm: f64,
    },
    RoundRect {
        radius_ratio: f64,
    },
    ChamferedRoundRect {
        radius_ratio: f64,
        chamfer_ratio: f64,
        corners: Vec<AuthoredChamferCorner>,
    },
    CustomPolygon {
        points: Vec<AuthoredPoint>,
    },
    /// Complete source composition. Prefer this over the legacy single-polygon
    /// convenience when retaining an imported custom pad's policies.
    Custom {
        anchor: Option<AuthoredPadAnchor>,
        clearance: Option<AuthoredCustomPadClearance>,
        primitives: Vec<AuthoredPadPrimitive>,
    },
}

impl AuthoredPadShape {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Oval => "oval",
            Self::Rect => "rect",
            Self::Trapezoid { .. } => "trapezoid",
            Self::RoundRect { .. } | Self::ChamferedRoundRect { .. } => "roundrect",
            Self::CustomPolygon { .. } | Self::Custom { .. } => "custom",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AuthoredChamferCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl AuthoredChamferCorner {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopRight => "top_right",
            Self::BottomLeft => "bottom_left",
            Self::BottomRight => "bottom_right",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredDrill {
    pub width_mm: f64,
    pub height_mm: Option<f64>,
    pub offset: AuthoredPoint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredNetRef {
    pub code: i64,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredZoneConnection {
    NoConnection,
    ThermalRelief,
    Solid,
    ThermalReliefForThroughHole,
}

impl AuthoredZoneConnection {
    pub const fn source_code(self) -> i64 {
        match self {
            Self::NoConnection => 0,
            Self::ThermalRelief => 1,
            Self::Solid => 2,
            Self::ThermalReliefForThroughHole => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredPad {
    pub padstack: Option<AuthoredPadstack>,
    pub number: String,
    /// Board occurrence pin metadata; KiCad omits these in library footprints.
    pub pin_function: Option<String>,
    pub pin_type: Option<String>,
    /// Signed, nonzero source length. Zero is KiCad's omitted default.
    pub die_length_mm: Option<f64>,
    pub kind: AuthoredPadKind,
    pub shape: AuthoredPadShape,
    pub at: AuthoredPoint,
    pub angle_degrees: f64,
    pub size_x_mm: f64,
    pub size_y_mm: f64,
    pub drill: Option<AuthoredDrill>,
    pub layers: Vec<String>,
    pub net: Option<AuthoredNetRef>,
    pub uuid: String,
    pub solder_mask_margin_mm: Option<f64>,
    pub solder_paste_margin_mm: Option<f64>,
    pub solder_paste_margin_ratio: Option<f64>,
    pub clearance_mm: Option<f64>,
    pub thermal_bridge_width_mm: Option<f64>,
    pub thermal_bridge_angle_degrees: Option<f64>,
    pub thermal_gap_mm: Option<f64>,
    pub zone_connect: Option<AuthoredZoneConnection>,
    pub zone_layer_connections: Vec<String>,
    pub remove_unused_layers: Option<bool>,
    pub keep_end_layers: Option<bool>,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredViaKind {
    Through,
    /// Legacy KiCad 9 combined token (`blind`); at `>= 20260206` emits `"buried"`
    /// when both endpoints are inner copper layers, otherwise `"blind"`.
    BlindBuried,
    /// KiCad 10 (`>= 20260206`) blind via (outer copper to inner copper);
    /// emitted as legacy `"blind"` on `20241229`.
    Blind,
    /// KiCad 10 (`>= 20260206`) buried via (inner copper to inner copper);
    /// downgraded to legacy `"blind"` on `20241229`.
    Buried,
    Micro,
}

impl AuthoredViaKind {
    pub const fn source_token(self) -> Option<&'static str> {
        match self {
            Self::Through => None,
            Self::BlindBuried | Self::Blind => Some("blind"),
            Self::Buried => Some("buried"),
            Self::Micro => Some("micro"),
        }
    }

    pub(crate) fn source_token_for(
        self,
        version: i64,
        start_layer: &str,
        end_layer: &str,
    ) -> Option<&'static str> {
        match self {
            Self::Through => None,
            Self::Micro => Some("micro"),
            Self::Blind => Some("blind"),
            Self::Buried => Some(if version >= KICAD_SOURCE_VERSION_2026_02_06 {
                "buried"
            } else {
                "blind"
            }),
            Self::BlindBuried => {
                let buried = version >= KICAD_SOURCE_VERSION_2026_02_06
                    && !matches!(start_layer, "F.Cu" | "B.Cu")
                    && !matches!(end_layer, "F.Cu" | "B.Cu");
                Some(if buried { "buried" } else { "blind" })
            }
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AuthoredFrontBackPolicy {
    pub front: Option<bool>,
    pub back: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredBackdrill {
    pub size_mm: f64,
    /// Source drill direction, which may run from B.Cu toward an inner layer.
    pub start_layer: String,
    pub end_layer: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredVia {
    pub padstack: Option<AuthoredViaStack>,
    pub kind: AuthoredViaKind,
    pub at: AuthoredPoint,
    pub size_mm: f64,
    pub drill_mm: f64,
    pub backdrill: Option<AuthoredBackdrill>,
    pub start_layer: String,
    pub end_layer: String,
    pub free: bool,
    pub net_code: i64,
    pub uuid: String,
    pub tenting: Option<AuthoredFrontBackPolicy>,
    pub covering: Option<AuthoredFrontBackPolicy>,
    pub plugging: Option<AuthoredFrontBackPolicy>,
    pub capping: Option<bool>,
    pub filling: Option<bool>,
    pub zone_layer_connections: Vec<String>,
    pub remove_unused_layers: Option<bool>,
    pub keep_end_layers: Option<bool>,
    pub start_end_only: Option<bool>,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredModel {
    pub path: String,
    /// Written `(hide yes)` when set; KiCad shows a model by default.
    pub hidden: bool,
    /// Written `(opacity x.xxxx)` when present; KiCad writes it only when the
    /// opacity is not 1, its default.
    pub opacity: Option<f64>,
    pub offset_mm: [f64; 3],
    pub scale: [f64; 3],
    pub rotate_degrees: [f64; 3],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthoredResourceData {
    DeclarationOnly,
    Empty,
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredEmbeddedFile {
    pub name: String,
    pub file_type: String,
    pub data: AuthoredResourceData,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredFootprint {
    pub name: String,
    pub description: Option<String>,
    pub tags: Option<String>,
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20261017`)
    /// footprint body height in millimetres (`(height <mm>)`).
    pub height_mm: Option<f64>,
    pub attributes: Vec<String>,
    /// Footprint-level surface-policy defaults. A pad-local value takes
    /// precedence; otherwise these take precedence over the board setup.
    pub solder_mask_margin_mm: Option<f64>,
    pub solder_paste_margin_mm: Option<f64>,
    pub solder_paste_margin_ratio: Option<f64>,
    pub clearance_mm: Option<f64>,
    /// Absent means inherit the zone's connection policy.
    pub zone_connect: Option<AuthoredZoneConnection>,
    /// `net_tie_pad_groups`: the pad numbers of each net tie, written as one
    /// comma-separated string per group (`"1, 2"`).
    pub net_tie_pad_groups: Vec<Vec<String>>,
    /// `duplicate_pad_numbers_are_jumpers`: pads that share a number are one
    /// jumper. Written only when set (KiCad's default is no).
    pub duplicate_pad_numbers_are_jumpers: bool,
    /// `jumper_pad_groups`: the pad numbers of each jumper, one child list
    /// per group (`("1" "2")`).
    pub jumper_pad_groups: Vec<Vec<String>>,
    /// Properties with no authored presentation children. These remain
    /// distinct from hidden graphical properties: emitting default coordinates
    /// would create source geometry that did not exist.
    pub scalar_properties: Vec<AuthoredFootprintScalarProperty>,
    pub properties: Vec<AuthoredFootprintProperty>,
    pub texts: Vec<AuthoredFootprintText>,
    pub text_boxes: Vec<AuthoredTextBox>,
    pub barcodes: Vec<AuthoredBarcode>,
    pub graphics: Vec<AuthoredGraphic>,
    pub pads: Vec<AuthoredPad>,
    /// Rule areas the footprint owns, in its local frame as its graphics are.
    /// Board emission on targets `< 20261031` (`20241229`, `20260206`) transforms
    /// them into board coordinates, whereas [`KICAD_SOURCE_VERSION_2026_10_31`]
    /// (upstream format `20260616`) emits them in library-local coordinates.
    pub rule_areas: Vec<AuthoredRuleArea>,
    /// `component_classes`: the names of the classes a board occurrence
    /// belongs to (KiCad 9 static component classes).
    pub component_classes: Vec<String>,
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260410` /
    /// `20260930`) procedural extruded 3D body. At most one entry is accepted per
    /// footprint (matching KiCad 11's loader).
    pub extruded_models: Vec<AuthoredExtrudedModel>,
    pub models: Vec<AuthoredModel>,
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260624`)
    /// footprint-owned geometric constraints.
    pub constraints: Vec<AuthoredConstraint>,
    pub embedded_files: Vec<AuthoredEmbeddedFile>,
    pub custom_properties: BTreeMap<String, String>,
}

impl AuthoredFootprint {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: None,
            tags: None,
            height_mm: None,
            attributes: Vec::new(),
            solder_mask_margin_mm: None,
            solder_paste_margin_mm: None,
            solder_paste_margin_ratio: None,
            clearance_mm: None,
            zone_connect: None,
            net_tie_pad_groups: Vec::new(),
            duplicate_pad_numbers_are_jumpers: false,
            jumper_pad_groups: Vec::new(),
            scalar_properties: Vec::new(),
            properties: Vec::new(),
            texts: Vec::new(),
            text_boxes: Vec::new(),
            barcodes: Vec::new(),
            graphics: Vec::new(),
            pads: Vec::new(),
            rule_areas: Vec::new(),
            component_classes: Vec::new(),
            extruded_models: Vec::new(),
            models: Vec::new(),
            constraints: Vec::new(),
            embedded_files: Vec::new(),
            custom_properties: BTreeMap::new(),
        }
    }
}

/// A fresh standalone `.kicad_mod` envelope around one local footprint definition.
///
/// This type owns document-only revision, producer, and default-layer facts so
/// they cannot be silently ignored when the same definition is placed on a board.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredStandaloneFootprint {
    pub version: i64,
    pub generator: String,
    pub generator_version: String,
    pub layer: String,
    pub footprint: AuthoredFootprint,
}

impl AuthoredStandaloneFootprint {
    /// Create a standalone footprint targeting [`KICAD_SOURCE_VERSION_2024_12_29`].
    pub fn new(name: impl Into<String>, layer: impl Into<String>) -> Self {
        Self::with_version(name, layer, KICAD_SOURCE_VERSION_2024_12_29)
    }

    /// Create a standalone footprint targeting an explicit supported KiCad source
    /// revision (`20241229`, `20260206`, or `20261031`).
    pub fn with_version(name: impl Into<String>, layer: impl Into<String>, version: i64) -> Self {
        Self {
            version,
            generator: "kicad_monkey".to_owned(),
            generator_version: crate::ENGINE_VERSION.to_owned(),
            layer: layer.into(),
            footprint: AuthoredFootprint::new(name),
        }
    }

    pub fn canonical_text(&self, limits: PcbAuthoringLimits) -> Result<String, Error> {
        Ok(emit::footprint_text(self, limits)?.text)
    }

    /// The written footprint and the warnings about objects written as given.
    pub fn canonical_text_with_warnings(
        &self,
        limits: PcbAuthoringLimits,
    ) -> Result<PcbAuthoredText, Error> {
        emit::footprint_text(self, limits)
    }

    pub fn to_document(&self, limits: PcbAuthoringLimits) -> Result<FootprintDocument, Error> {
        FootprintDocument::parse(self.canonical_text(limits)?, limits.footprint_limits)
    }
}

/// One placed board occurrence of a footprint definition.
///
/// Occurrence identity and transform are deliberately separate from the
/// standalone document envelope. Member UUIDs inside `footprint` must also
/// be distinct across repeated occurrences.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredFootprintOccurrence {
    pub footprint: AuthoredFootprint,
    pub layer: String,
    pub at: AuthoredPoint,
    pub angle_degrees: f64,
    /// Optional KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format
    /// `20260616`) non-unit affine scale `[scale_x, scale_y]`. `None` means unit
    /// scale `(1.0, 1.0)`. Non-unit scales reject named-font `render_cache`
    /// payloads on footprint properties, texts, and text boxes.
    pub scale: Option<[f64; 2]>,
    pub uuid: String,
    pub locked: bool,
    /// Schematic UUID path, not a filesystem path. Owned by this occurrence.
    pub placement_path: Option<String>,
    pub placement_sheet_name: Option<String>,
    pub placement_sheet_file: Option<String>,
}

impl AuthoredFootprintOccurrence {
    /// Emit this actual occurrence fragment targeting [`KICAD_SOURCE_VERSION_2024_12_29`].
    /// Root pose/identity, fields and derived cache coordinates are validated.
    /// This context-free fragment cannot prove board net/resource closure;
    /// callers must separately validate actual board membership and bindings.
    pub fn canonical_text(&self, limits: PcbAuthoringLimits) -> Result<String, Error> {
        self.canonical_text_for_version(KICAD_SOURCE_VERSION_2024_12_29, limits)
    }

    /// Emit this actual occurrence fragment targeting an explicit supported KiCad
    /// source revision (`20241229`, `20260206`, or `20261031`).
    pub fn canonical_text_for_version(
        &self,
        version: i64,
        limits: PcbAuthoringLimits,
    ) -> Result<String, Error> {
        emit::occurrence_text(self, version, limits)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredSegment {
    pub start: AuthoredPoint,
    pub end: AuthoredPoint,
    pub width_mm: f64,
    pub layer: String,
    /// Same-side solder-mask layer when the route is explicitly exposed.
    pub solder_mask_layer: Option<String>,
    /// Local opening expansion. Absence uses the board setup expansion.
    pub solder_mask_margin_mm: Option<f64>,
    pub net_code: i64,
    pub uuid: String,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredRoutingArc {
    pub start: AuthoredPoint,
    pub mid: AuthoredPoint,
    pub end: AuthoredPoint,
    pub width_mm: f64,
    pub layer: String,
    /// Same-side solder-mask layer when the route is explicitly exposed.
    pub solder_mask_layer: Option<String>,
    /// Local opening expansion. Absence uses the board setup expansion.
    pub solder_mask_margin_mm: Option<f64>,
    pub net_code: i64,
    pub uuid: String,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredZoneHatch {
    None,
    Edge,
    Full,
}

impl AuthoredZoneHatch {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Edge => "edge",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredZonePadConnection {
    ThermalRelief,
    NoConnection,
    Solid,
    ThroughHoleOnly,
}

impl AuthoredZonePadConnection {
    pub const fn source_token(self) -> Option<&'static str> {
        match self {
            Self::ThermalRelief => None,
            Self::NoConnection => Some("no"),
            Self::Solid => Some("yes"),
            Self::ThroughHoleOnly => Some("thru_hole_only"),
        }
    }
}

/// KiCad's `hatch_border_algorithm`: the hatch fill's border is as wide as
/// the hatch lines or as the zone's minimum thickness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredZoneHatchBorder {
    HatchThickness,
    MinThickness,
}

impl AuthoredZoneHatchBorder {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HatchThickness => "hatch_thickness",
            Self::MinThickness => "min_thickness",
        }
    }

    pub fn from_source_token(token: &str) -> Option<Self> {
        match token {
            "hatch_thickness" => Some(Self::HatchThickness),
            "min_thickness" => Some(Self::MinThickness),
            _ => None,
        }
    }
}

/// A hatch-pattern fill (`(mode hatch)`), written as pcbnew writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredZoneHatchedFill {
    pub thickness_mm: f64,
    pub gap_mm: f64,
    pub orientation_deg: f64,
    /// `hatch_smoothing_level` (0 is none; written, with
    /// `hatch_smoothing_value`, only when positive).
    pub smoothing_level: i64,
    pub smoothing_value: f64,
    pub border: AuthoredZoneHatchBorder,
    pub min_hole_area: f64,
}

impl AuthoredZoneHatchedFill {
    /// A hatch fill with pcbnew's defaults for the refinements: no
    /// smoothing (value 0.1), hatch-thickness border, minimum hole area 0.3.
    pub fn new(thickness_mm: f64, gap_mm: f64, orientation_deg: f64) -> Self {
        Self {
            thickness_mm,
            gap_mm,
            orientation_deg,
            smoothing_level: 0,
            smoothing_value: 0.1,
            border: AuthoredZoneHatchBorder::HatchThickness,
            min_hole_area: 0.3,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredZoneFill {
    pub enabled: bool,
    pub hatch: Option<AuthoredZoneHatchedFill>,
    pub thermal_gap_mm: f64,
    pub thermal_bridge_width_mm: f64,
    pub island_removal_mode: Option<i64>,
    pub island_area_min_mm2: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredZonePolygon {
    /// One source ring in board coordinates. Winding/topology remains caller-owned.
    pub points: Vec<AuthoredPoint>,
    /// The edge from `points[i]` to the next point is an arc through
    /// `arc_mids[i]` when that is `Some`; empty means every edge is straight.
    /// An arc edge is written as KiCad's `(arc (start) (mid) (end))`.
    pub arc_mids: Vec<Option<AuthoredPoint>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredZoneFilledPolygon {
    pub layer: String,
    pub island: bool,
    /// One authoritative KiCad fill-cache point chain in board coordinates.
    /// Holes are already bridge/fracture-encoded within this chain; they are
    /// not separate `filled_polygon` records and are not inferred here.
    pub points: Vec<AuthoredPoint>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredZone {
    pub net: AuthoredNetRef,
    pub layers: Vec<String>,
    pub locked: bool,
    pub uuid: String,
    pub name: Option<String>,
    pub hatch: AuthoredZoneHatch,
    pub hatch_pitch_mm: f64,
    pub priority: i64,
    pub pad_connection: AuthoredZonePadConnection,
    pub connect_pads_clearance_mm: f64,
    pub min_thickness_mm: f64,
    /// `filled_areas_thickness`: `Some(true)` is rejected on all revisions;
    /// `Some(false)` is emitted on `20241229` and omitted at `>= 20260206`.
    pub filled_areas_thickness: Option<bool>,
    pub fill: Option<AuthoredZoneFill>,
    pub outlines: Vec<AuthoredZonePolygon>,
    pub filled_polygons: Vec<AuthoredZoneFilledPolygon>,
    pub custom_properties: BTreeMap<String, String>,
}

impl AuthoredZone {
    /// Emit one zone targeting [`KICAD_SOURCE_VERSION_2024_12_29`] with explicit
    /// actual net/layer catalogues. This proves those references and local Source
    /// fields, not other board-family closure.
    pub fn canonical_text(
        &self,
        layers: &[AuthoredLayer],
        nets: &[AuthoredNet],
        limits: PcbAuthoringLimits,
    ) -> Result<String, Error> {
        self.canonical_text_for_version(KICAD_SOURCE_VERSION_2024_12_29, layers, nets, limits)
    }

    /// Emit one zone targeting an explicit supported KiCad source revision
    /// (`20241229`, `20260206`, or `20261031`).
    pub fn canonical_text_for_version(
        &self,
        version: i64,
        layers: &[AuthoredLayer],
        nets: &[AuthoredNet],
        limits: PcbAuthoringLimits,
    ) -> Result<String, Error> {
        emit::zone_text(self, version, layers, nets, limits)
    }
}

/// A KiCad 10 board dimension kind, with the fields only that kind has.
#[derive(Clone, Debug, PartialEq)]
pub enum AuthoredDimensionKind {
    /// Measures the distance between its two points along their line.
    Aligned {
        /// Signed distance of the dimension line from the measured points.
        height_mm: f64,
        extension_height_mm: f64,
        arrow_direction: AuthoredDimensionArrowDirection,
    },
    /// Measures the horizontal or vertical distance between its two points.
    Orthogonal {
        height_mm: f64,
        extension_height_mm: f64,
        arrow_direction: AuthoredDimensionArrowDirection,
        orientation: AuthoredDimensionOrientation,
    },
    /// An arrow from its start to a text at the end of a leader line.
    Leader {
        text_frame: AuthoredDimensionTextFrame,
    },
    /// A center mark: a cross at its start, one arm reaching its end. KiCad
    /// writes no `format` and no text for it.
    Center,
    /// Measures the radius from its start (the center) to its end, with a
    /// leader of this length.
    Radial { leader_length_mm: f64 },
}

impl AuthoredDimensionKind {
    /// The `(type ...)` token KiCad writes.
    pub const fn source_token(&self) -> &'static str {
        match self {
            Self::Aligned { .. } => "aligned",
            Self::Orthogonal { .. } => "orthogonal",
            Self::Leader { .. } => "leader",
            Self::Center => "center",
            Self::Radial { .. } => "radial",
        }
    }
}

/// KiCad's `arrow_direction`, written for aligned and orthogonal dimensions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredDimensionArrowDirection {
    Inward,
    #[default]
    Outward,
}

impl AuthoredDimensionArrowDirection {
    pub const fn source_token(self) -> &'static str {
        match self {
            Self::Inward => "inward",
            Self::Outward => "outward",
        }
    }

    pub fn from_source_token(token: &str) -> Option<Self> {
        match token {
            "inward" => Some(Self::Inward),
            "outward" => Some(Self::Outward),
            _ => None,
        }
    }
}

/// An orthogonal dimension's `orientation` (KiCad's `PCB_DIM_ORTHOGONAL::DIR`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredDimensionOrientation {
    Horizontal,
    Vertical,
}

impl AuthoredDimensionOrientation {
    pub const fn source_code(self) -> i64 {
        match self {
            Self::Horizontal => 0,
            Self::Vertical => 1,
        }
    }

    pub const fn from_source_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::Horizontal),
            1 => Some(Self::Vertical),
            _ => None,
        }
    }
}

/// A leader's `text_frame` (KiCad's `DIM_TEXT_BORDER`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredDimensionTextFrame {
    #[default]
    None,
    Rectangle,
    Circle,
    RoundRect,
}

impl AuthoredDimensionTextFrame {
    pub const fn source_code(self) -> i64 {
        match self {
            Self::None => 0,
            Self::Rectangle => 1,
            Self::Circle => 2,
            Self::RoundRect => 3,
        }
    }

    pub const fn from_source_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::None),
            1 => Some(Self::Rectangle),
            2 => Some(Self::Circle),
            3 => Some(Self::RoundRect),
            _ => None,
        }
    }
}

/// The `units` of a dimension's value (KiCad's `DIM_UNITS_MODE`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredDimensionUnits {
    Inch,
    Mils,
    #[default]
    Mm,
    Automatic,
}

impl AuthoredDimensionUnits {
    pub const fn source_code(self) -> i64 {
        match self {
            Self::Inch => 0,
            Self::Mils => 1,
            Self::Mm => 2,
            Self::Automatic => 3,
        }
    }

    pub const fn from_source_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::Inch),
            1 => Some(Self::Mils),
            2 => Some(Self::Mm),
            3 => Some(Self::Automatic),
            _ => None,
        }
    }
}

/// How a dimension's value shows its unit (KiCad's `DIM_UNITS_FORMAT`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredDimensionUnitsFormat {
    /// `1234.0`
    NoSuffix,
    /// `1234.0 mm`
    #[default]
    BareSuffix,
    /// `1234.0 (mm)`
    ParenSuffix,
}

impl AuthoredDimensionUnitsFormat {
    pub const fn source_code(self) -> i64 {
        match self {
            Self::NoSuffix => 0,
            Self::BareSuffix => 1,
            Self::ParenSuffix => 2,
        }
    }

    pub const fn from_source_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::NoSuffix),
            1 => Some(Self::BareSuffix),
            2 => Some(Self::ParenSuffix),
            _ => None,
        }
    }
}

/// Where a dimension's text sits (KiCad's `DIM_TEXT_POSITION`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredDimensionTextPosition {
    #[default]
    Outside,
    Inline,
    Manual,
}

impl AuthoredDimensionTextPosition {
    pub const fn source_code(self) -> i64 {
        match self {
            Self::Outside => 0,
            Self::Inline => 1,
            Self::Manual => 2,
        }
    }

    pub const fn from_source_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::Outside),
            1 => Some(Self::Inline),
            2 => Some(Self::Manual),
            _ => None,
        }
    }
}

/// A dimension's `format`: how its value is written.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredDimensionFormat {
    pub prefix: String,
    pub suffix: String,
    pub units: AuthoredDimensionUnits,
    pub units_format: AuthoredDimensionUnitsFormat,
    /// KiCad's `DIM_PRECISION` code, written as given: 0 to 5 are fixed
    /// decimal places, 6 to 9 the unit-scaled `V_VV` forms.
    pub precision: i64,
    /// Text shown in place of the measured value.
    pub override_value: Option<String>,
    pub suppress_zeroes: bool,
}

impl Default for AuthoredDimensionFormat {
    /// KiCad's defaults, as the reader takes them when `format` is absent.
    fn default() -> Self {
        Self {
            prefix: String::new(),
            suffix: String::new(),
            units: AuthoredDimensionUnits::Mm,
            units_format: AuthoredDimensionUnitsFormat::BareSuffix,
            precision: 4,
            override_value: None,
            suppress_zeroes: false,
        }
    }
}

/// A dimension's `style`, the fields every kind writes.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredDimensionStyle {
    pub thickness_mm: f64,
    pub arrow_length_mm: f64,
    pub text_position: AuthoredDimensionTextPosition,
    pub extension_offset_mm: f64,
    pub keep_text_aligned: bool,
}

/// A dimension's `gr_text`. Its layer, lock and UUID are the dimension's:
/// KiCad writes the dimension's own as the text's
/// (pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr.cpp:994-995 and 2265-2329
/// at 10.0.8). Color and hyperlink are never written (:2318-2322).
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredDimensionText {
    /// The shown text, value with prefix and suffix, as KiCad last drew it.
    pub text: String,
    pub at: AuthoredPoint,
    pub angle_degrees: f64,
    pub knockout: bool,
    pub effects: AuthoredTextEffects,
    pub render_cache: Option<TextRenderCache>,
}

/// One board `(dimension ...)`, written as KiCad 10.0.8 saves it
/// (pcbnew/pcb_io/kicad_sexpr/pcb_io_kicad_sexpr.cpp:886-998).
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredDimension {
    pub kind: AuthoredDimensionKind,
    pub layer: String,
    pub locked: bool,
    /// Written as the dimension's and its text's UUID. A source dimension
    /// whose `gr_text` carries another UUID loads in KiCad with the text's
    /// (parseDIMENSION parses the text into the dimension,
    /// pcb_io_kicad_sexpr_parser.cpp:4715 and 4019-4024 at 10.0.8).
    pub uuid: String,
    /// The `pts` pair: KiCad's start and end.
    pub start: AuthoredPoint,
    pub end: AuthoredPoint,
    /// KiCad writes one for every kind but [`AuthoredDimensionKind::Center`],
    /// which must have `None`. `None` on another kind writes none, and KiCad
    /// loads its defaults (those of [`AuthoredDimensionFormat::default`]).
    pub format: Option<AuthoredDimensionFormat>,
    pub style: AuthoredDimensionStyle,
    /// KiCad writes one for every kind but a center mark, which must have
    /// `None`. `None` on another kind writes no `gr_text`.
    pub text: Option<AuthoredDimensionText>,
    pub custom_properties: BTreeMap<String, String>,
}

/// What the writer reports about a source it wrote.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum PcbAuthoringWarningCode {
    /// A KiCad UUID occurs more than once. It is written as given: KiCad
    /// loads and saves repeated UUIDs as they are.
    UuidRepeated,
    /// A group's own UUID, or a UUID it names as a member, is repeated. The
    /// group is written as given, but KiCad binds it through a cache that
    /// keeps only the last item loaded with a UUID, so the membership it
    /// loads is ambiguous in the source itself.
    GroupMembershipAmbiguous,
}

impl PcbAuthoringWarningCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UuidRepeated => "uuid_repeated",
            Self::GroupMembershipAmbiguous => "group_membership_ambiguous",
        }
    }
}

/// One warning about a written source; the object was written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbAuthoringWarning {
    pub code: PcbAuthoringWarningCode,
    /// The authored object kind, for example `pad` or `footprint property`.
    pub object_kind: String,
    pub uuid: Option<String>,
    pub message: String,
}

/// A written source and the warnings about it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PcbAuthoredText {
    pub text: String,
    /// One warning per reported object, in validation order.
    pub warnings: Vec<PcbAuthoringWarning>,
}

/// One board-root source property, independent of footprint graphical fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredProperty {
    pub name: String,
    pub value: String,
}

/// A board-owned editor group. Members are UUIDs of board-root items or groups,
/// not footprint children. This does not author design-block library links.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredGroup {
    pub name: String,
    pub uuid: String,
    pub locked: bool,
    pub members: Vec<String>,
    pub custom_properties: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredPcb {
    pub version: i64,
    pub generator: String,
    pub generator_version: String,
    pub thickness_mm: f64,
    pub paper: String,
    pub layers: Vec<AuthoredLayer>,
    pub setup: AuthoredSetup,
    pub properties: Vec<AuthoredProperty>,
    pub nets: Vec<AuthoredNet>,
    pub profile: Vec<AuthoredGraphic>,
    pub graphics: Vec<AuthoredGraphic>,
    pub texts: Vec<AuthoredBoardText>,
    pub text_boxes: Vec<AuthoredTextBox>,
    pub barcodes: Vec<AuthoredBarcode>,
    pub dimensions: Vec<AuthoredDimension>,
    pub footprints: Vec<AuthoredFootprintOccurrence>,
    pub vias: Vec<AuthoredVia>,
    pub segments: Vec<AuthoredSegment>,
    pub arcs: Vec<AuthoredRoutingArc>,
    pub zones: Vec<AuthoredZone>,
    pub rule_areas: Vec<AuthoredRuleArea>,
    pub groups: Vec<AuthoredGroup>,
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260624`)
    /// board-level geometric constraints.
    pub constraints: Vec<AuthoredConstraint>,
    /// KiCad 11 ([`KICAD_SOURCE_VERSION_2026_10_31`]; upstream format `20260512`)
    /// board-level net chains (`(net_chains ...)`).
    pub net_chains: Vec<AuthoredNetChain>,
    pub embedded_files: Vec<AuthoredEmbeddedFile>,
}

impl Default for AuthoredPcb {
    fn default() -> Self {
        Self {
            version: KICAD_SOURCE_VERSION_2024_12_29,
            generator: "kicad_monkey".to_owned(),
            generator_version: crate::ENGINE_VERSION.to_owned(),
            thickness_mm: 1.6,
            paper: "A4".to_owned(),
            layers: Vec::new(),
            setup: AuthoredSetup::default(),
            properties: Vec::new(),
            nets: Vec::new(),
            profile: Vec::new(),
            graphics: Vec::new(),
            texts: Vec::new(),
            text_boxes: Vec::new(),
            barcodes: Vec::new(),
            dimensions: Vec::new(),
            footprints: Vec::new(),
            vias: Vec::new(),
            segments: Vec::new(),
            arcs: Vec::new(),
            zones: Vec::new(),
            rule_areas: Vec::new(),
            groups: Vec::new(),
            constraints: Vec::new(),
            net_chains: Vec::new(),
            embedded_files: Vec::new(),
        }
    }
}

impl AuthoredPcb {
    /// Create an empty board targeting an explicit KiCad source format revision.
    pub fn with_version(version: i64) -> Self {
        Self {
            version,
            ..Self::default()
        }
    }

    /// The written board. Use [`Self::canonical_text_with_warnings`] to keep
    /// what the writer reports, such as repeated UUIDs.
    pub fn canonical_text(&self, limits: PcbAuthoringLimits) -> Result<String, Error> {
        Ok(emit::board_text(self, limits)?.text)
    }

    /// The written board and the warnings about objects written as given.
    pub fn canonical_text_with_warnings(
        &self,
        limits: PcbAuthoringLimits,
    ) -> Result<PcbAuthoredText, Error> {
        emit::board_text(self, limits)
    }

    pub fn to_document(&self, limits: PcbAuthoringLimits) -> Result<PcbDocument, Error> {
        PcbDocument::parse(self.canonical_text(limits)?, limits.pcb_limits)
    }
}
