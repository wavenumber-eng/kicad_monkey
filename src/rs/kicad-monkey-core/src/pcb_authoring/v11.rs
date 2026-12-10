//! KiCad 11 ([`super::KICAD_SOURCE_VERSION_2026_10_31`]) source-authored types
//! for boards and footprints. All types in this module require target version
//! `20261031`; dates in individual item docs note the upstream KiCad format
//! milestone that introduced each construct.

use std::collections::BTreeMap;

/// Source-layer selection for a KiCad 11 (`20260410` / `20260930`) procedural extruded 3D body.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum AuthoredExtrudedLayer {
    /// Let KiCad choose the body outline layer automatically (`(layer auto)`).
    #[default]
    Auto,
    /// Extrude from the footprint pad bounding box (`(layer pad_bbox)`).
    PadBbox,
    /// Extrude from a specific named KiCad layer (`(layer "<name>")`).
    Named(String),
}

/// Surface material preset for a KiCad 11 procedural extruded 3D body.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AuthoredExtrudedMaterial {
    #[default]
    Plastic,
    Matte,
    Metal,
    Copper,
}

impl AuthoredExtrudedMaterial {
    pub const fn source_token(self) -> &'static str {
        match self {
            Self::Plastic => "plastic",
            Self::Matte => "matte",
            Self::Metal => "metal",
            Self::Copper => "copper",
        }
    }
}

/// One KiCad 11 (`20261031`; upstream `20260410` / `20260930`) procedural
/// extruded 3D body: `(model (type extruded) ...)`. At most one extruded body
/// is permitted per footprint.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredExtrudedModel {
    pub uuid: String,
    pub hidden: bool,
    pub overall_height_mm: f64,
    pub body_pcb_gap_mm: f64,
    pub layer: AuthoredExtrudedLayer,
    pub material: AuthoredExtrudedMaterial,
    /// Optional linear RGBA color (`0.0..=1.0` per channel). `None` emits `(color unspecified)`.
    pub color: Option<[f64; 4]>,
    pub offset_mm: [f64; 3],
    pub scale: [f64; 3],
    pub rotate_degrees: [f64; 3],
}

/// KiCad 11 (`20260624`) geometric constraint kind (`PCB_CONSTRAINT_TYPE`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum AuthoredConstraintType {
    Coincident = 0,
    Horizontal = 1,
    Vertical = 2,
    Parallel = 3,
    Perpendicular = 4,
    Collinear = 5,
    Symmetric = 6,
    EqualLength = 7,
    EqualRadius = 8,
    PointOnLine = 9,
    Midpoint = 10,
    FixedPosition = 11,
    FixedLength = 12,
    Concentric = 13,
    FixedRadius = 14,
    AngularDimension = 15,
    Tangent = 16,
    ArcAngle = 17,
}

const CONSTRAINT_TYPE_TOKENS: [&str; 18] = [
    "coincident",
    "horizontal",
    "vertical",
    "parallel",
    "perpendicular",
    "collinear",
    "symmetric",
    "equal_length",
    "equal_radius",
    "point_on_line",
    "midpoint",
    "fixed_position",
    "fixed_length",
    "concentric",
    "fixed_radius",
    "angular_dimension",
    "tangent",
    "arc_angle",
];

impl AuthoredConstraintType {
    pub const fn source_token(self) -> &'static str {
        CONSTRAINT_TYPE_TOKENS[self as usize]
    }
}

/// KiCad 11 (`20260624`) constraint member anchor (`CONSTRAINT_ANCHOR`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthoredConstraintAnchor {
    Whole,
    Start,
    End,
    Mid,
    Center,
    Radius,
    /// Polygon/shape vertex by non-negative zero-based index.
    Vertex(i64),
}

impl AuthoredConstraintAnchor {
    pub const fn source_token(self) -> &'static str {
        match self {
            Self::Whole => "whole",
            Self::Start => "start",
            Self::End => "end",
            Self::Mid => "mid",
            Self::Center => "center",
            Self::Radius => "radius",
            Self::Vertex(_) => "vertex",
        }
    }
}

/// One participant inside a KiCad 11 (`20260624`) `(constraint ...)` block.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredConstraintMember {
    pub item_uuid: String,
    pub anchor: AuthoredConstraintAnchor,
}

/// A KiCad 11 (`20260624`) geometric `(constraint ...)` on a board or footprint.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredConstraint {
    pub kind: AuthoredConstraintType,
    pub uuid: String,
    pub members: Vec<AuthoredConstraintMember>,
    /// Optional numeric parameter (mm for length/radius types, degrees for angular types).
    pub value: Option<f64>,
    /// Whether the constraint drives geometry (KiCad omits `(driving ...)` when `true`).
    pub driving: bool,
    pub custom_properties: BTreeMap<String, String>,
}

/// KiCad 11 (`20261018`) linked placement rule-area settings: `(link "<uuid>" ...)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredPlacementLink {
    pub uuid: String,
    pub placement: bool,
    pub routing: bool,
    pub connected_routing: bool,
    pub other_items: bool,
    pub group_items: bool,
    pub locked_items: bool,
    pub anchor: Option<String>,
}

/// One KiCad 11 (`20260512`) board-level `(net_chain ...)` entry under `(net_chains ...)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthoredNetChain {
    pub name: String,
    pub members: Vec<String>,
    /// Zero, one, or two pad UUIDs serving as net-chain terminal pads.
    pub terminal_pads: Vec<String>,
}
